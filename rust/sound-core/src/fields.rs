//! The Sound square: a track's **attitude** and **environment** (a shipped
//! or library character, or the instrument's own section) and the song's
//! shared environment, each compiled into one chain (the chain builder's
//! `Chain`) with one control model (`ChainControls`). A MIDI track's chain
//! is led by its instrument's body (an organ's drive and cabinet) at the
//! track's player controls, so the chain runs after the instrument exactly
//! as the definition's own chain would.
//!
//! Live changes (the square's axes, a parameter set directly, a reset, a
//! pad or knob move reaching the body) never rebuild a chain: the controls
//! emit parameter batches ([`FieldChain::take_updates`]). Choosing another
//! character or instrument builds a new chain here.
use note_core::loop_format::{FieldSound, TrackSound};
use note_instrument::chain::{self, ChainControls, CompiledChain, Field};
use note_instrument::{CompiledInstrument, MAX_MACROS};

/// A character document in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterInfo {
    pub id: String,
    pub field: Field,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    pub axes: [f64; 2],
    /// Shipped with NOTE (else from the library).
    pub builtin: bool,
}
/// A character: its description and its `note.character/1` document.
#[derive(Clone, Debug)]
pub struct Character {
    pub info: CharacterInfo,
    pub document: serde_json::Value,
}

/// The characters a field can choose: the shipped ones, then the library's
/// (a shipped id wins). The default is none.
#[derive(Clone, Debug, Default)]
pub struct Characters {
    list: Vec<Character>,
}
impl Characters {
    /// The shipped characters, then `library`'s documents.
    pub fn new(library: Vec<serde_json::Value>) -> Result<Self, String> {
        let mut list = Vec::new();
        let builtins = chain::CHARACTERS.iter().map(|(_, text)| {
            (
                serde_json::from_str::<serde_json::Value>(text).expect("shipped character JSON"),
                true,
            )
        });
        for (document, builtin) in builtins.chain(library.into_iter().map(|d| (d, false))) {
            let compiled =
                chain::compile_character_value(&document).map_err(|e| format!("Character: {e}"))?;
            if list.iter().any(|c: &Character| c.info.id == compiled.id) {
                if builtin {
                    return Err(format!("Character {} is listed twice.", compiled.id));
                }
                continue;
            }
            let info = compiled.info();
            list.push(Character {
                info: CharacterInfo {
                    id: compiled.id.clone(),
                    field: compiled.field,
                    name: info.name.clone().unwrap_or_default(),
                    description: info.description.clone(),
                    words: info.words.clone(),
                    axes: info.axes,
                    builtin,
                },
                document,
            });
        }
        Ok(Self { list })
    }
    /// The shipped characters alone.
    pub fn shipped() -> Self {
        Self::new(Vec::new()).expect("the shipped characters compile")
    }
    pub fn infos(&self) -> impl Iterator<Item = &CharacterInfo> {
        self.list.iter().map(|c| &c.info)
    }
    /// Character `id`, which must be a `field`.
    pub fn get(&self, id: &str, field: Field) -> Result<&Character, String> {
        let c = self
            .list
            .iter()
            .find(|c| c.info.id == id)
            .ok_or_else(|| format!("There is no character called {id}."))?;
        if c.info.field != field {
            return Err(format!(
                "{} is {}, not {}.",
                c.info.name,
                article(c.info.field),
                article(field)
            ));
        }
        Ok(c)
    }
    /// A song environment's chain (`None`: the song's room).
    pub fn environment_chain(
        &self,
        choice: Option<&FieldSound>,
    ) -> Result<Option<CompiledChain>, String> {
        let Some(choice) = choice else {
            return Ok(None);
        };
        let c = self.get(&choice.character, Field::Environment)?;
        let compiled =
            chain::compile_character_value(&c.document).map_err(|e| format!("Character: {e}"))?;
        Ok(Some(compiled.chain().clone()))
    }
}
fn article(field: Field) -> &'static str {
    match field {
        Field::Attitude => "an attitude",
        Field::Environment => "an environment",
    }
}
/// A definition section for a chosen character (its own axes stay the
/// section's defaults; the chosen axes are the controls').
pub fn section(document: &serde_json::Value) -> Result<serde_json::Value, String> {
    chain::character_section(document).ok_or_else(|| "Invalid character.".to_owned())
}

/// What a MIDI track's notes play, when it is a definition: its body leads
/// the track's chain, and its own sections are what an `own` field plays.
#[derive(Clone, Copy)]
pub struct TrackInstrument<'a> {
    pub id: &'a str,
    pub compiled: &'a CompiledInstrument,
    /// The definition's JSON (read for its own sections).
    pub source: &'a str,
}
/// A track's fields compiled into one chain ([`track_chain`]), before its
/// controls are made.
pub struct TrackChainParts {
    pub chain: CompiledChain,
    /// A chosen field is the instrument's own section.
    pub own: bool,
    /// The instrument whose body leads the chain (and gives an own section
    /// its macros).
    pub body: Option<String>,
}

/// Compile a track's chosen fields (`sound`) into one chain (`None`: no
/// chain). `instrument` is what the track's notes play when it is a
/// definition; its body leads the chain when it has one and `with_body`,
/// or when a field is its own. A field that is the instrument's own while
/// the track plays another instrument is left out (the instrument plays as
/// it was made).
pub fn track_chain(
    sound: &TrackSound,
    instrument: Option<TrackInstrument>,
    characters: &Characters,
    with_body: bool,
) -> Result<Option<TrackChainParts>, String> {
    let wants_own = [&sound.attitude, &sound.environment]
        .into_iter()
        .flatten()
        .any(|c| c.own);
    let definition: Option<serde_json::Value> = instrument
        .as_ref()
        .filter(|_| wants_own)
        .and_then(|i| serde_json::from_str(i.source).ok());
    let mut own = false;
    let mut doc = serde_json::Map::new();
    for (field, choice) in [
        (Field::Attitude, &sound.attitude),
        (Field::Environment, &sound.environment),
    ] {
        let Some(choice) = choice else { continue };
        if choice.own {
            let section = instrument
                .as_ref()
                .filter(|i| i.id == choice.character)
                .and(definition.as_ref())
                .and_then(|d| d.get(field.name()))
                .cloned();
            if let Some(section) = section {
                doc.insert(field.name().into(), section);
                own = true;
            }
            continue;
        }
        let c = characters.get(&choice.character, field)?;
        doc.insert(field.name().into(), section(&c.document)?);
    }
    let body = instrument.filter(|i| own || (with_body && i.compiled.body().is_some()));
    let compiled =
        chain::compile_track_sound_for(&serde_json::Value::Object(doc), body.map(|i| i.compiled))
            .map_err(|e| format!("This sound does not fit together: {e}"))?;
    Ok(compiled.map(|chain| TrackChainParts {
        chain,
        own,
        body: body.map(|i| i.id.to_owned()),
    }))
}

/// A prepared chain's live control state: a track's fields, the song's
/// environment, or a track's own copy of its instrument's chain.
pub struct FieldChain {
    pub chain: CompiledChain,
    pub controls: ChainControls,
    /// The host's name for this chain: parameter batches apply only to the
    /// chain of this layout.
    pub layout: u64,
    /// The instrument whose body leads the chain (a MIDI track's sound
    /// slot) and the macros its controls were last given.
    pub body: Option<(String, [f64; MAX_MACROS])>,
    /// The track's own copy of its instrument's chain, not chosen fields.
    pub copy: bool,
    /// A chosen field is the instrument's own section: its impulse files
    /// load from the instrument's folder.
    pub own: bool,
}
impl FieldChain {
    /// `chain`'s controls at the chosen fields' axes and overrides (a
    /// parameter the chain no longer has is dropped).
    pub fn new<'a>(
        chain: CompiledChain,
        fields: impl Iterator<Item = (Field, &'a FieldSound)>,
        rate: f64,
        layout: u64,
    ) -> Self {
        let mut controls = ChainControls::new(&chain, rate);
        for (field, choice) in fields {
            controls.set_axes(&chain, field, choice.axes[0], choice.axes[1]);
            for (id, value) in &choice.parameters {
                let _ = controls.set_parameter(&chain, id, *value);
            }
        }
        Self {
            chain,
            controls,
            layout,
            body: None,
            copy: false,
            own: false,
        }
    }
    /// A track's fields ([`track_chain`]) at the track's controls: its
    /// chosen axes and overrides, and the body's macros (`macros`, the
    /// track's player controls on the body's instrument).
    pub fn for_track(
        parts: TrackChainParts,
        sound: &TrackSound,
        macros: Option<[f64; MAX_MACROS]>,
        rate: f64,
        layout: u64,
    ) -> Self {
        let mut live = Self::new(
            parts.chain,
            sound
                .attitude
                .iter()
                .map(|c| (Field::Attitude, c))
                .chain(sound.environment.iter().map(|c| (Field::Environment, c))),
            rate,
            layout,
        );
        live.own = parts.own;
        if let (Some(id), Some(macros)) = (parts.body, macros) {
            live.controls.set_macros(&live.chain, macros);
            live.body = Some((id, macros));
        }
        live
    }
    /// A track's own copy of its definition `id`'s chain at the track's
    /// player controls (`macros`).
    pub fn copy_of(
        id: &str,
        compiled: &CompiledInstrument,
        macros: [f64; MAX_MACROS],
        rate: f64,
        layout: u64,
    ) -> Option<Self> {
        let chain = compiled.chain()?.clone();
        let mut controls = ChainControls::new(&chain, rate);
        controls.set_macros(&chain, macros);
        Some(Self {
            chain,
            controls,
            layout,
            body: Some((id.to_owned(), macros)),
            copy: true,
            own: false,
        })
    }
    /// Move a field's 2D control (each axis 0..1).
    pub fn set_axes(&mut self, field: Field, x: f64, y: f64) {
        self.controls.set_axes(&self.chain, field, x, y);
    }
    /// The body's instrument's macros moved (its track's pad or knobs).
    /// Whether anything changed.
    pub fn set_body_macros(&mut self, macros: [f64; MAX_MACROS]) -> bool {
        let Some((_, last)) = self.body.as_mut() else {
            return false;
        };
        if *last == macros {
            return false;
        }
        *last = macros;
        self.controls.set_macros(&self.chain, macros);
        true
    }
    /// The parameter batches for what changed since the last call.
    pub fn take_updates(&mut self, emit: impl FnMut(note_dsp::chain::ParamSet)) -> usize {
        self.controls.take_updates(emit)
    }
}
