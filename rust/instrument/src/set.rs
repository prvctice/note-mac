//! A host's instrument set (ordinary thread, desktop): the nine bundled
//! built-ins plus custom definitions installed, replaced and removed by id.
//!
//! Installing validates and compiles here, never on the audio thread. The
//! set holds any number of custom definitions; only the ones a host plays
//! now hold a plan slot (`live::SLOTS`): a definition is *loaded*
//! ([`InstrumentSet::stage`], [`InstrumentSet::stage_load`]) while a host uses it
//! and *parked* ([`InstrumentSet::stage_parked`], [`InstrumentSet::park`])
//! otherwise, its slot given back. Every install, replacement or load gets
//! a new generation, and
//! [`InstrumentSet::plan`] builds the [`Plan`] a host moves to its audio
//! thread (`live::Plans::install`). Built-in ids are never written over.
//!
//! A host that publishes plans installs in two steps:
//! [`InstrumentSet::stage`] validates, compiles and picks the slot and
//! generation without changing the set; the host builds and publishes the
//! [`Staged`] plan, and only then [`InstrumentSet::commit`]s it. A
//! publication that fails leaves the set exactly as it was.
//! [`InstrumentSet::put`] is both steps at once.
use crate::compile::{compile, CompiledInstrument, Family};
use crate::error::DefinitionError;
use crate::live::{Plan, PlanError, SLOTS, TONEWHEEL_UNSUPPORTED};

/// Why the set refused a request.
#[derive(Clone, Debug, PartialEq)]
pub enum SetError {
    /// The id is a built-in's; built-ins are never written over or removed.
    Builtin(String),
    /// The id is not 1-64 characters of a-z, 0-9, `_` and `-` starting with
    /// a letter.
    InvalidId(String),
    /// The definition's own `id` field names another id.
    IdMismatch { id: String, definition: String },
    /// The definition failed validation or compilation.
    Definition(DefinitionError),
    /// The definition compiles but cannot play in the live host.
    Unsupported { id: String, reason: &'static str },
    /// Every plan slot holds a loaded custom definition (a host loads only
    /// what it plays, so this is far past ordinary use).
    Full,
    /// The definition is parked: it holds no plan slot (load it first).
    Parked(String),
    /// The set changed after this definition was staged; stage it again.
    Stale(String),
    /// No custom definition has this id.
    Unknown(String),
    /// The plan could not be prepared (rate, host noise).
    Plan(PlanError),
}
impl std::fmt::Display for SetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Builtin(id) => write!(
                f,
                "'{id}' is a built-in instrument; built-ins cannot be replaced or removed \
                 (choose another id)"
            ),
            Self::InvalidId(id) => write!(
                f,
                "'{id}' is not a valid instrument id: use 1-64 characters of a-z, 0-9, _ and -, \
                 starting with a letter"
            ),
            Self::IdMismatch { id, definition } => {
                write!(f, "the definition's id is '{definition}', not '{id}'")
            }
            Self::Definition(error) => write!(f, "{error}"),
            Self::Unsupported { id, reason } => write!(f, "'{id}': {reason}"),
            Self::Full => write!(
                f,
                "{SLOTS} instruments are already playing at once; stop using one first"
            ),
            Self::Parked(id) => write!(f, "'{id}' is not loaded"),
            Self::Unknown(id) => write!(f, "no custom instrument has the id '{id}'"),
            Self::Stale(id) => write!(
                f,
                "the instrument set changed after '{id}' was staged; stage it again"
            ),
            Self::Plan(error) => write!(f, "{error}"),
        }
    }
}
impl std::error::Error for SetError {}

/// The instrument id rule (the format's `id` rule).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}
/// True for the nine bundled ids.
pub fn is_builtin(id: &str) -> bool {
    crate::bundled(id).is_some()
}

/// One installed custom definition.
#[derive(Clone, Debug)]
pub struct Custom {
    id: String,
    source: String,
    compiled: CompiledInstrument,
    /// Its plan slot while loaded; `None` while parked.
    slot: Option<usize>,
    generation: u64,
}
impl Custom {
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The JSON as it was installed.
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn compiled(&self) -> &CompiledInstrument {
        &self.compiled
    }
    /// Its plan slot while loaded (`None`: parked).
    pub fn slot(&self) -> Option<usize> {
        self.slot
    }
    /// Whether it holds a plan slot.
    pub fn loaded(&self) -> bool {
        self.slot.is_some()
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    /// The plan of this definition for an engine at `rate`; `uniforms` as
    /// `compiled.noise_frames(rate)` counts them. Ordinary-thread work.
    pub fn plan(&self, rate: f64, uniforms: &[f64]) -> Result<Box<Plan>, SetError> {
        self.plan_with(rate, uniforms, &crate::chain::NoFiles)
    }
    /// [`Self::plan`], loading the bus chain's impulse files through
    /// `resolver` (a library host resolves them in the instrument's folder).
    pub fn plan_with(
        &self,
        rate: f64,
        uniforms: &[f64],
        resolver: &dyn crate::chain::ImpulseResolver,
    ) -> Result<Box<Plan>, SetError> {
        let slot = self.slot.ok_or_else(|| SetError::Parked(self.id.clone()))?;
        Plan::with_chain(
            slot,
            self.generation,
            self.compiled.clone(),
            rate,
            uniforms,
            None,
            resolver,
        )
        .map(Box::new)
        .map_err(SetError::Plan)
    }
}

/// A validated, compiled definition with its slot and generation chosen,
/// not yet in the set ([`InstrumentSet::stage`]).
#[derive(Clone, Debug)]
pub struct Staged {
    custom: Custom,
    replaced: bool,
    revision: u64,
}
impl Staged {
    /// The definition as it will be installed.
    pub fn custom(&self) -> &Custom {
        &self.custom
    }
    /// What committing it will do.
    pub fn put(&self) -> Put {
        Put {
            slot: self.custom.slot,
            generation: self.custom.generation,
            replaced: self.replaced,
            cost: self.custom.compiled.cost(),
        }
    }
    /// Its plan for an engine at `rate` ([`Custom::plan`]).
    pub fn plan(&self, rate: f64, uniforms: &[f64]) -> Result<Box<Plan>, SetError> {
        self.custom.plan(rate, uniforms)
    }
    /// Its plan, with impulse files from `resolver` ([`Custom::plan_with`]).
    pub fn plan_with(
        &self,
        rate: f64,
        uniforms: &[f64],
        resolver: &dyn crate::chain::ImpulseResolver,
    ) -> Result<Box<Plan>, SetError> {
        self.custom.plan_with(rate, uniforms, resolver)
    }
}

/// What [`InstrumentSet::put`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Put {
    /// Its plan slot (`None`: parked).
    pub slot: Option<usize>,
    pub generation: u64,
    /// An earlier definition with this id was replaced.
    pub replaced: bool,
    /// Estimated per-voice cost in budget units.
    pub cost: u32,
}

/// A definition the set can name: a built-in's bundled JSON, or a custom one.
#[derive(Clone, Copy, Debug)]
pub enum Entry<'a> {
    Builtin {
        id: &'static str,
        source: &'static str,
    },
    Custom(&'a Custom),
}
impl Entry<'_> {
    pub fn id(&self) -> &str {
        match self {
            Self::Builtin { id, .. } => id,
            Self::Custom(custom) => &custom.id,
        }
    }
    pub fn source(&self) -> &str {
        match self {
            Self::Builtin { source, .. } => source,
            Self::Custom(custom) => &custom.source,
        }
    }
    pub fn builtin(&self) -> bool {
        matches!(self, Self::Builtin { .. })
    }
}

/// The built-ins plus any number of custom definitions, up to [`SLOTS`] of
/// them loaded.
#[derive(Clone, Debug, Default)]
pub struct InstrumentSet {
    custom: Vec<Custom>,
    generation: u64,
    /// Counts committed changes, so a stale [`Staged`] is refused.
    revision: u64,
}
impl InstrumentSet {
    pub fn new() -> Self {
        Self::default()
    }
    /// Install or replace the custom definition `id` from its JSON
    /// ([`Self::stage`], then [`Self::commit`]). A refused request changes
    /// nothing.
    pub fn put(&mut self, id: &str, json: &str) -> Result<Put, SetError> {
        let staged = self.stage(id, json)?;
        self.commit(staged)
    }
    /// Validate and compile the custom definition `id` from its JSON and
    /// choose its slot and generation, without changing the set: the id
    /// rule, no built-in id, the definition's own `id` equal to `id`, full
    /// validation and compilation (ordinary-thread work), a family the live
    /// host plays. A replacement keeps its slot; every staged definition
    /// takes the next generation.
    pub fn stage(&self, id: &str, json: &str) -> Result<Staged, SetError> {
        self.stage_as(id, json, true)
    }
    /// [`Self::stage`] without taking a slot: a new definition is parked,
    /// a replacement keeps whatever its id holds (loaded or parked).
    pub fn stage_parked(&self, id: &str, json: &str) -> Result<Staged, SetError> {
        self.stage_as(id, json, false)
    }
    fn stage_as(&self, id: &str, json: &str, load: bool) -> Result<Staged, SetError> {
        if is_builtin(id) {
            return Err(SetError::Builtin(id.into()));
        }
        if !valid_id(id) {
            return Err(SetError::InvalidId(id.into()));
        }
        let compiled = compile(json).map_err(SetError::Definition)?;
        if compiled.id() != id {
            return Err(SetError::IdMismatch {
                id: id.into(),
                definition: compiled.id().into(),
            });
        }
        if compiled.family() == Family::Tonewheel && compiled.cabinet_profile().is_some() {
            return Err(SetError::Unsupported {
                id: id.into(),
                reason: TONEWHEEL_UNSUPPORTED,
            });
        }
        let existing = self.custom(id);
        let slot = match existing.and_then(|c| c.slot) {
            Some(slot) => Some(slot),
            None if load => Some(self.free_slot().ok_or(SetError::Full)?),
            None => None,
        };
        Ok(Staged {
            custom: Custom {
                id: id.into(),
                source: json.into(),
                compiled,
                slot,
                generation: self.generation + 1,
            },
            replaced: existing.is_some(),
            revision: self.revision,
        })
    }
    /// Install a staged definition (after its plan was published). Refused
    /// ([`SetError::Stale`]) if the set changed since it was staged.
    pub fn commit(&mut self, staged: Staged) -> Result<Put, SetError> {
        if staged.revision != self.revision {
            return Err(SetError::Stale(staged.custom.id));
        }
        let put = staged.put();
        self.generation = put.generation;
        self.revision += 1;
        match self.custom.iter().position(|c| c.id == staged.custom.id) {
            Some(index) => self.custom[index] = staged.custom,
            None => self.custom.push(staged.custom),
        }
        Ok(put)
    }
    /// A plan slot no loaded definition holds.
    fn free_slot(&self) -> Option<usize> {
        (0..SLOTS).find(|slot| self.custom.iter().all(|c| c.slot != Some(*slot)))
    }
    /// How many definitions are loaded (hold a slot).
    pub fn loaded_count(&self) -> usize {
        self.custom.iter().filter(|c| c.slot.is_some()).count()
    }
    /// Load parked definition `id` without changing the set: it is staged
    /// in a free slot at a new generation (a host publishes its plan, then
    /// commits). A loaded one is refused ([`SetError::Stale`] is not
    /// right: it already plays), as is an unknown id.
    pub fn stage_load(&self, id: &str) -> Result<Staged, SetError> {
        let custom = self.custom(id).ok_or_else(|| SetError::Unknown(id.into()))?;
        let slot = match custom.slot {
            Some(slot) => slot,
            None => self.free_slot().ok_or(SetError::Full)?,
        };
        Ok(Staged {
            custom: Custom {
                slot: Some(slot),
                generation: self.generation + 1,
                ..custom.clone()
            },
            replaced: true,
            revision: self.revision,
        })
    }
    /// Park loaded definition `id`: it keeps its definition and gives its
    /// slot back; the slot and generation it held (`None`: already
    /// parked). A host removes the slot's plan first.
    pub fn park(&mut self, id: &str) -> Result<Option<(usize, u64)>, SetError> {
        if is_builtin(id) {
            return Err(SetError::Builtin(id.into()));
        }
        let custom = self
            .custom
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| SetError::Unknown(id.into()))?;
        let held = custom.slot.take().map(|slot| (slot, custom.generation));
        if held.is_some() {
            self.revision += 1;
        }
        Ok(held)
    }
    /// The slot and generation [`Self::remove`] would remove, without
    /// changing the set (a host publishes the removal first; `None` slot: it
    /// was parked, there is no plan to remove).
    pub fn removal(&self, id: &str) -> Result<(Option<usize>, u64), SetError> {
        if is_builtin(id) {
            return Err(SetError::Builtin(id.into()));
        }
        self.custom(id)
            .map(|c| (c.slot, c.generation))
            .ok_or_else(|| SetError::Unknown(id.into()))
    }
    /// Remove a custom definition; returns its slot and generation (the
    /// host removes the slot's plan on the audio thread).
    pub fn remove(&mut self, id: &str) -> Result<(Option<usize>, u64), SetError> {
        let removed = self.removal(id)?;
        self.custom.retain(|c| c.id != id);
        self.revision += 1;
        Ok(removed)
    }
    /// A built-in or custom definition by id.
    pub fn get(&self, id: &str) -> Option<Entry<'_>> {
        if let Some((id, source)) = crate::BUNDLED.iter().find(|(i, _)| *i == id) {
            return Some(Entry::Builtin { id, source });
        }
        self.custom(id).map(Entry::Custom)
    }
    /// An installed custom definition by id.
    pub fn custom(&self, id: &str) -> Option<&Custom> {
        self.custom.iter().find(|c| c.id == id)
    }
    /// Every definition: the nine built-ins, then the custom ones in
    /// install order.
    pub fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        crate::BUNDLED
            .iter()
            .map(|(id, source)| Entry::Builtin { id, source })
            .chain(self.custom.iter().map(Entry::Custom))
    }
    /// The plan of custom definition `id`'s current generation for an
    /// engine at `rate`; `uniforms` as `compiled.noise_frames(rate)` counts
    /// them. Ordinary-thread work.
    pub fn plan(&self, id: &str, rate: f64, uniforms: &[f64]) -> Result<Box<Plan>, SetError> {
        if is_builtin(id) {
            return Err(SetError::Builtin(id.into()));
        }
        self.custom(id)
            .ok_or_else(|| SetError::Unknown(id.into()))?
            .plan(rate, uniforms)
    }
}
