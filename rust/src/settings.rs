//! Shared settings schema and ordered migrations. Host effects perform object
//! access, JSON syntax and the existing scene/mixer/instrument integrations; every
//! acceptance, version, flag and migration rule is defined here once.
use crate::take::FieldValue;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Scenes,
    KnownGround,
    MetronomeOff,
    CountIn,
    BackingVolume,
    RetiredLayer,
    Organ,
    Mixer,
    ChromaticDefault,
    Keyboard,
    InstrumentMinimums,
    CloudRhodes,
    PoolOpening,
    FeltTape,
    IceVoice,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Descriptor {
    pub step: Step,
    pub id: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag: Option<&'static str>,
}
const fn normalization(step: Step, id: &'static str) -> Descriptor {
    Descriptor {
        step,
        id,
        version: None,
        flag: None,
    }
}
const fn migration(step: Step, id: &'static str, version: u32, flag: &'static str) -> Descriptor {
    Descriptor {
        step,
        id,
        version: Some(version),
        flag: Some(flag),
    }
}
/// Append new migrations; shipped IDs, numbers, flags and order are stable.
pub const STEPS: [Descriptor; 15] = [
    normalization(Step::Scenes, "scenes"),
    normalization(Step::KnownGround, "known-ground"),
    normalization(Step::MetronomeOff, "metronome-off"),
    normalization(Step::CountIn, "count-in"),
    normalization(Step::BackingVolume, "backing-volume"),
    normalization(Step::RetiredLayer, "retired-layer"),
    normalization(Step::Organ, "organ"),
    normalization(Step::Mixer, "mixer"),
    migration(
        Step::ChromaticDefault,
        "chromatic-default",
        1,
        "chromaticDefaultV1",
    ),
    normalization(Step::Keyboard, "keyboard"),
    normalization(Step::InstrumentMinimums, "instrument-minimums"),
    migration(Step::CloudRhodes, "cloud-rhodes", 2, "cloudRhodesV1"),
    migration(Step::PoolOpening, "pool-opening", 3, "poolOpeningV1"),
    migration(Step::FeltTape, "felt-tape", 4, "feltTapeV1"),
    migration(Step::IceVoice, "ice-voice", 5, "iceVoiceV1"),
];
pub fn schema_version() -> u32 {
    STEPS
        .iter()
        .filter_map(|step| step.version)
        .max()
        .unwrap_or(0)
}
pub fn valid_count_in(bars: f64) -> bool {
    [0.0, 1.0, 2.0].contains(&bars)
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Target {
    Saved,
    Merged,
    Defaults,
    Value(FieldValue),
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Metadata,
    Parse,
    Fingerprint,
    Split,
    Load,
    Run(Step),
    Pending(Step),
    Encode(FieldValue),
    EncodeLegacy,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    Parse,
    IsObject(FieldValue),
    SavedIsArray,
    /// Read a StepContext object once, retaining it across later host callbacks.
    Capture(Target),
    Get {
        target: Target,
        key: String,
    },
    Set {
        target: Target,
        key: String,
        value: FieldValue,
    },
    Delete {
        target: Target,
        key: String,
    },
    StripVersion,
    Merge,
    NewObject(Vec<(String, FieldValue)>),
    CloneObject(FieldValue),
    Assign {
        target: Target,
        source: FieldValue,
    },
    MigrateScenes,
    HasGround,
    Ground,
    NormalizeMixer,
    ApplyMinimums,
    EncodeEnvelope(Vec<(String, FieldValue)>),
    EncodeLegacy,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Bool(bool),
    Value(FieldValue),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Bool(bool),
    Value(FieldValue),
    Split(f64),
    Merged,
    Metadata {
        steps: Vec<Descriptor>,
        version: u32,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    InvalidReply,
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct AwaitEffect {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for AwaitEffect {
    type Output = Reply;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Reply> {
        if let Some(effect) = self.effect.take() {
            self.mailbox.borrow_mut().effect = Some(effect);
            return Poll::Pending;
        }
        self.mailbox
            .borrow_mut()
            .reply
            .take()
            .map(Poll::Ready)
            .unwrap_or(Poll::Pending)
    }
}
#[derive(Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Advance {
    Effect(Effect),
    Complete(Outcome),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    future: Pin<Box<dyn Future<Output = Result<Outcome, Failure>>>>,
    mailbox: Rc<RefCell<Mailbox>>,
    complete: bool,
}
impl Operation {
    pub fn new(command: Command) -> Self {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            mailbox: mailbox.clone(),
        };
        Self {
            future: Box::pin(async move { worker.execute(command).await }),
            mailbox,
            complete: false,
        }
    }
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        let mut context = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut context) {
            Poll::Ready(result) => {
                self.complete = true;
                match result {
                    Ok(out) => Advance::Complete(out),
                    Err(error) => Advance::Failed(error),
                }
            }
            Poll::Pending => self
                .mailbox
                .borrow_mut()
                .effect
                .take()
                .map(Advance::Effect)
                .unwrap_or(Advance::Waiting),
        }
    }
}
/// Native hosts own their object storage and the three integration callbacks.
/// These typed effects can be driven synchronously without a browser or JSON ABI.
pub trait Host {
    type Error;
    fn effect(&mut self, effect: Effect) -> Result<Reply, Self::Error>;
}
#[derive(Debug)]
pub enum RunError<E> {
    Host(E),
    Schema(Failure),
    Waiting,
}
pub fn run<H: Host>(command: Command, host: &mut H) -> Result<Outcome, RunError<H::Error>> {
    let mut op = Operation::new(command);
    let mut reply = None;
    loop {
        match op.advance(reply.take()) {
            Advance::Effect(effect) => reply = Some(host.effect(effect).map_err(RunError::Host)?),
            Advance::Complete(out) => return Ok(out),
            Advance::Failed(error) => return Err(RunError::Schema(error)),
            Advance::Waiting => return Err(RunError::Waiting),
        }
    }
}
struct Worker {
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Reply {
        AwaitEffect {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await
    }
    async fn unit(&self, effect: Effect) -> Result<(), Failure> {
        match self.ask(effect).await {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn boolean(&self, effect: Effect) -> Result<bool, Failure> {
        match self.ask(effect).await {
            Reply::Bool(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn value(&self, effect: Effect) -> Result<FieldValue, Failure> {
        match self.ask(effect).await {
            Reply::Value(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn get(&self, target: Target, key: &str) -> Result<FieldValue, Failure> {
        self.value(Effect::Get {
            target,
            key: key.into(),
        })
        .await
    }
    async fn set(&self, target: Target, key: &str, value: FieldValue) -> Result<(), Failure> {
        self.unit(Effect::Set {
            target,
            key: key.into(),
            value,
        })
        .await
    }
    async fn delete(&self, target: Target, key: &str) -> Result<(), Failure> {
        self.unit(Effect::Delete {
            target,
            key: key.into(),
        })
        .await
    }
    async fn object(&self, fields: Vec<(String, FieldValue)>) -> Result<FieldValue, Failure> {
        self.value(Effect::NewObject(fields)).await
    }
    async fn split(&self) -> Result<f64, Failure> {
        if self.boolean(Effect::SavedIsArray).await? {
            return Ok(0.0);
        }
        let value = self.get(Target::Saved, "schemaVersion").await?;
        if let FieldValue::Number(version) = value {
            if version.is_finite()
                && version.fract() == 0.0
                && (1.0..=9_007_199_254_740_991.0).contains(&version)
            {
                self.unit(Effect::StripVersion).await?;
                return Ok(version);
            }
        }
        Ok(0.0)
    }
    async fn pending(&self, step: Step) -> Result<bool, Failure> {
        let Some(descriptor) = STEPS.iter().find(|d| d.step == step) else {
            return Err(Failure::InvalidReply);
        };
        let Some(flag) = descriptor.flag else {
            return Ok(false);
        };
        let target = if matches!(step, Step::FeltTape | Step::IceVoice) {
            Target::Merged
        } else {
            Target::Saved
        };
        Ok(!self.get(target, flag).await?.truthy())
    }
    async fn capture(&self, target: Target) -> Result<Target, Failure> {
        self.value(Effect::Capture(target)).await.map(Target::Value)
    }
    async fn pool(&self, merged: Target) -> Result<FieldValue, Failure> {
        let worlds = self.get(merged.clone(), "worlds").await?;
        if !self.boolean(Effect::IsObject(worlds)).await? {
            return Ok(FieldValue::Undefined);
        }
        let worlds = self.get(merged, "worlds").await?;
        if matches!(worlds, FieldValue::Undefined | FieldValue::Null) {
            return Ok(FieldValue::Undefined);
        }
        self.get(Target::Value(worlds), "pool").await
    }
    async fn step(&self, step: Step) -> Result<(), Failure> {
        match step {
            Step::Scenes => self.unit(Effect::MigrateScenes).await?,
            Step::KnownGround => {
                if self.boolean(Effect::HasGround).await? && !self.boolean(Effect::Ground).await? {
                    self.set(Target::Merged, "world", text("cloud")).await?;
                    self.set(Target::Merged, "ground", text("dark")).await?;
                }
            }
            Step::MetronomeOff => {
                self.set(Target::Merged, "metronomeOn", FieldValue::Bool(false))
                    .await?;
                // Keep the player's monitor level across sessions, including zero.
                let level = self.get(Target::Merged, "metronomeVolume").await?;
                if !matches!(level, FieldValue::Number(n) if n.fract() == 0.0 && (0.0..=100.0).contains(&n)) {
                    self.set(
                        Target::Merged,
                        "metronomeVolume",
                        FieldValue::Number(crate::music_settings::DEFAULT_METRONOME_VOLUME.into()),
                    )
                    .await?;
                }
            }
            Step::CountIn => {
                let assignment = self.capture(Target::Merged).await?;
                let count = self.get(Target::Merged, "countIn").await?;
                let value = if matches!(count,FieldValue::Number(n) if valid_count_in(n)) {
                    self.get(Target::Merged, "countIn").await?
                } else {
                    FieldValue::Number(1.0)
                };
                self.set(assignment, "countIn", value).await?;
            }
            Step::BackingVolume => {
                let value = self.get(Target::Merged, "accompanimentVolume").await?;
                let volume = match value {
                    FieldValue::Number(v) if v.is_finite() => {
                        // JS Math.max turns -0 into +0; clamp alone retains -0.
                        if v == 0.0 {
                            0.0
                        } else {
                            v.clamp(0.0, 3.0)
                        }
                    }
                    _ => 1.5,
                };
                self.set(
                    Target::Merged,
                    "accompanimentVolume",
                    FieldValue::Number(volume),
                )
                .await?;
            }
            Step::RetiredLayer => {
                self.delete(Target::Merged, "layerInstrument").await?;
                self.delete(Target::Merged, "layerBlend").await?;
            }
            Step::Organ => {
                let registration = self.get(Target::Merged, "organRegistration").await?;
                if !crate::music_settings::ORGAN_REGISTRATIONS
                    .iter()
                    .any(|s| text_is(&registration, s.0))
                {
                    self.set(Target::Merged, "organRegistration", text("original"))
                        .await?;
                }
                let chorus = self.get(Target::Merged, "organChorus").await?;
                if !crate::music_settings::ORGAN_CHORUSES
                    .iter()
                    .any(|s| text_is(&chorus, s.0))
                {
                    self.set(Target::Merged, "organChorus", text("off")).await?;
                }
            }
            Step::Mixer => {
                if !matches!(
                    self.get(Target::Merged, "mixer").await?,
                    FieldValue::Undefined
                ) {
                    self.unit(Effect::NormalizeMixer).await?;
                }
            }
            Step::ChromaticDefault => {
                let merged = self.capture(Target::Merged).await?;
                if number_is(&self.get(merged.clone(), "root").await?, 0.0)
                    && text_is(&self.get(merged.clone(), "scale").await?, "minorPentatonic")
                    && text_is(&self.get(merged.clone(), "scaleMode").await?, "chromatic")
                {
                    self.set(merged.clone(), "scale", text("chromatic")).await?;
                }
                self.set(merged.clone(), "chromaticDefaultV1", FieldValue::Bool(true))
                    .await?;
            }
            Step::Keyboard => {
                self.set(Target::Merged, "keyboardLayout", text("standard"))
                    .await?;
                self.set(Target::Merged, "showStats", FieldValue::Bool(false))
                    .await?;
            }
            Step::InstrumentMinimums => self.unit(Effect::ApplyMinimums).await?,
            Step::CloudRhodes => {
                // Keep the merged instrument: either the player's saved choice or the current opening sound.
                let merged = self.capture(Target::Merged).await?;
                let saved = self.capture(Target::Saved).await?;
                if !self.get(saved.clone(), "world").await?.truthy()
                    && !self.get(saved.clone(), "ground").await?.truthy()
                {
                    let world = self.get(Target::Defaults, "world").await?;
                    self.set(merged.clone(), "world", world).await?;
                    let ground = self.get(Target::Defaults, "ground").await?;
                    self.set(merged.clone(), "ground", ground).await?;
                }
                for (key, value) in [
                    ("preset", text("flow")),
                    ("colorMode", text("primary")),
                    ("pet", text("beams")),
                    ("ducks", FieldValue::Bool(true)),
                ] {
                    self.set(merged.clone(), key, value).await?;
                }
                let pool = self.pool(merged.clone()).await?;
                if pool.truthy() {
                    self.set(Target::Value(pool.clone()), "pet", text("beams"))
                        .await?;
                    self.set(Target::Value(pool), "ducks", FieldValue::Bool(true))
                        .await?;
                }
                self.set(merged.clone(), "cloudRhodesV1", FieldValue::Bool(true))
                    .await?;
            }
            Step::PoolOpening => {
                let merged = self.capture(Target::Merged).await?;
                let saved = self.capture(Target::Saved).await?;
                if !self.get(saved.clone(), "world").await?.truthy()
                    && !self.get(saved.clone(), "ground").await?.truthy()
                    && text_is(&self.get(merged.clone(), "world").await?, "cloud")
                    && text_is(&self.get(merged.clone(), "ground").await?, "dark")
                {
                    let pool = self.pool(merged.clone()).await?;
                    if pool.truthy() {
                        self.unit(Effect::Assign {
                            target: merged.clone(),
                            source: pool,
                        })
                        .await?;
                    }
                    for (key, value) in [
                        ("world", text("pool")),
                        ("ground", text("pool")),
                        ("pet", text("beams")),
                        ("ducks", FieldValue::Bool(true)),
                    ] {
                        self.set(merged.clone(), key, value).await?;
                    }
                }
                self.set(merged.clone(), "poolOpeningV1", FieldValue::Bool(true))
                    .await?;
            }
            Step::FeltTape => {
                let merged = self.capture(Target::Merged).await?;
                if text_is(&self.get(merged.clone(), "instrument").await?, "lofi") {
                    let values = self
                        .object(vec![
                            ("attackMs".into(), FieldValue::Number(8.0)),
                            ("releaseMs".into(), FieldValue::Number(900.0)),
                            ("brightness".into(), FieldValue::Number(6200.0)),
                            ("reverb".into(), FieldValue::Number(0.52)),
                        ])
                        .await?;
                    self.unit(Effect::Assign {
                        target: merged.clone(),
                        source: values,
                    })
                    .await?;
                }
                self.set(merged.clone(), "feltTapeV1", FieldValue::Bool(true))
                    .await?;
            }
            Step::IceVoice => {
                let merged = self.capture(Target::Merged).await?;
                let sounds = self.get(merged.clone(), "instrumentSounds").await?;
                let sounds = if sounds.truthy() {
                    sounds
                } else {
                    self.object(vec![]).await?
                };
                self.set(merged.clone(), "instrumentSounds", sounds).await?;
                let sounds = self.get(merged.clone(), "instrumentSounds").await?;
                if text_is(&self.get(merged.clone(), "instrument").await?, "lofi")
                    && self.get(Target::Saved, "feltTapeV1").await?.truthy()
                {
                    let mut fields = Vec::new();
                    for key in ["attackMs", "releaseMs", "brightness", "reverb"] {
                        fields.push((key.into(), self.get(merged.clone(), key).await?));
                    }
                    let ice = self.object(fields).await?;
                    self.set(Target::Value(sounds.clone()), "ice", ice).await?;
                    self.set(merged.clone(), "instrument", text("ice")).await?;
                } else if self
                    .get(Target::Value(sounds.clone()), "lofi")
                    .await?
                    .truthy()
                    && self.get(Target::Saved, "feltTapeV1").await?.truthy()
                {
                    let lofi = self.get(Target::Value(sounds.clone()), "lofi").await?;
                    let ice = self.value(Effect::CloneObject(lofi)).await?;
                    self.set(Target::Value(sounds.clone()), "ice", ice).await?;
                }
                self.delete(Target::Value(sounds), "lofi").await?;
                self.set(merged.clone(), "iceVoiceV1", FieldValue::Bool(true))
                    .await?;
            }
        }
        Ok(())
    }
    async fn execute(self, command: Command) -> Result<Outcome, Failure> {
        match command {
            Command::Metadata => Ok(Outcome::Metadata {
                steps: STEPS.to_vec(),
                version: schema_version(),
            }),
            Command::Parse => {
                let value = self.value(Effect::Parse).await?;
                let out = if self.boolean(Effect::IsObject(value.clone())).await? {
                    value
                } else {
                    self.object(vec![]).await?
                };
                Ok(Outcome::Value(out))
            }
            Command::Fingerprint => {
                let value = self.value(Effect::Parse).await?;
                let value = if self.boolean(Effect::IsObject(value.clone())).await? {
                    self.get(Target::Value(value), "legacyPrint").await?
                } else {
                    FieldValue::Null
                };
                Ok(Outcome::Value(if matches!(value, FieldValue::Text(_)) {
                    value
                } else {
                    FieldValue::Null
                }))
            }
            Command::Split => self.split().await.map(Outcome::Split),
            Command::Load => {
                let version = self.split().await?;
                self.unit(Effect::Merge).await?;
                for descriptor in STEPS {
                    if let Some(number) = descriptor.version {
                        if version >= number as f64 || !self.pending(descriptor.step).await? {
                            continue;
                        }
                    }
                    self.step(descriptor.step).await?;
                }
                Ok(Outcome::Merged)
            }
            Command::Run(step) => {
                self.step(step).await?;
                Ok(Outcome::None)
            }
            Command::Pending(step) => self.pending(step).await.map(Outcome::Bool),
            Command::Encode(print) => {
                let mut fields = vec![(
                    "schemaVersion".into(),
                    FieldValue::Number(schema_version() as f64),
                )];
                if print.truthy() {
                    fields.push(("legacyPrint".into(), print));
                }
                self.value(Effect::EncodeEnvelope(fields))
                    .await
                    .map(Outcome::Value)
            }
            Command::EncodeLegacy => self.value(Effect::EncodeLegacy).await.map(Outcome::Value),
        }
    }
}
fn text(value: &str) -> FieldValue {
    FieldValue::text(value)
}
fn text_is(value: &FieldValue, text: &str) -> bool {
    matches!(value,FieldValue::Text(units) if units.iter().copied().eq(text.encode_utf16()))
}
fn number_is(value: &FieldValue, number: f64) -> bool {
    matches!(value,FieldValue::Number(v) if *v==number)
}
#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    buffers: BTreeMap<u32, Buffer>,
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[derive(Deserialize)]
struct Request {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_settings_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_settings_is_migration(number_type: u32) -> u32 {
    u32::from(number_type != 0)
}
#[no_mangle]
pub extern "C" fn note_settings_request() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.next = r.next.checked_add(1).expect("settings handles exhausted");
        let id = r.next;
        r.buffers.insert(id, Buffer::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_settings_input(id: u32, len: u32) -> usize {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.buffers.get_mut(&id) else {
            return 0;
        };
        b.input.resize(len as usize, 0);
        b.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_settings_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.buffers.get_mut(&id) else {
            return 0;
        };
        let Ok(request) = serde_json::from_slice::<Request>(&b.input) else {
            return 0;
        };
        if let Some(command) = request.command {
            b.operation = Some(Operation::new(command));
        }
        let Some(operation) = b.operation.as_mut() else {
            return 0;
        };
        let out = operation.advance(request.reply);
        let Ok(output) = serde_json::to_vec(&out) else {
            return 0;
        };
        b.output = output;
        1
    })
}
#[no_mangle]
pub extern "C" fn note_settings_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_settings_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_settings_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_settings_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    type Object = Vec<(String, FieldValue)>;
    // A native object host exercises the public typed API without WASM, JSON,
    // browser globals or copied settings algorithms.
    struct MemoryHost {
        objects: Vec<Object>,
        saved: usize,
        merged: usize,
        defaults: usize,
        calls: Vec<String>,
        fail: Option<&'static str>,
    }
    impl MemoryHost {
        fn new(saved: Object) -> Self {
            Self {
                objects: vec![
                    saved,
                    vec![],
                    vec![
                        ("world".into(), text("cloud")),
                        ("ground".into(), text("dark")),
                    ],
                ],
                saved: 0,
                merged: 1,
                defaults: 2,
                calls: vec![],
                fail: None,
            }
        }
        fn object(&mut self, fields: Object) -> FieldValue {
            let id = self.objects.len() as u32;
            self.objects.push(fields);
            FieldValue::Reference(HostReference { id, truthy: true })
        }
        fn id(&self, target: Target) -> usize {
            match target {
                Target::Saved => self.saved,
                Target::Merged => self.merged,
                Target::Defaults => self.defaults,
                Target::Value(FieldValue::Reference(r)) => r.id as usize,
                _ => panic!("not an object"),
            }
        }
        fn field(&self, id: usize, key: &str) -> FieldValue {
            self.objects[id]
                .iter()
                .find(|(name, _)| name == key)
                .map_or(FieldValue::Undefined, |(_, v)| v.clone())
        }
        fn set(&mut self, id: usize, key: String, value: FieldValue) {
            if let Some((_, v)) = self.objects[id].iter_mut().find(|(name, _)| *name == key) {
                *v = value;
            } else {
                self.objects[id].push((key, value));
            }
        }
        fn assign(&mut self, id: usize, fields: Object) {
            for (key, value) in fields {
                self.set(id, key, value);
            }
        }
    }
    impl Host for MemoryHost {
        type Error = &'static str;
        fn effect(&mut self, effect: Effect) -> Result<Reply, Self::Error> {
            let unit = Reply::None;
            Ok(match effect {
                Effect::SavedIsArray => Reply::Bool(false),
                Effect::Capture(target) => Reply::Value(FieldValue::Reference(HostReference {
                    id: self.id(target) as u32,
                    truthy: true,
                })),
                Effect::IsObject(value) => Reply::Bool(matches!(
                    value,
                    FieldValue::Reference(_) | FieldValue::Object(_) | FieldValue::List(_)
                )),
                Effect::Get { target, key } => {
                    let id = self.id(target);
                    self.calls.push(format!("get:{id}:{key}"));
                    Reply::Value(self.field(id, &key))
                }
                Effect::Set { target, key, value } => {
                    let id = self.id(target);
                    self.set(id, key, value);
                    unit
                }
                Effect::Delete { target, key } => {
                    let id = self.id(target);
                    self.objects[id].retain(|(name, _)| *name != key);
                    unit
                }
                Effect::StripVersion => {
                    let mut fields = self.objects[self.saved].clone();
                    fields.retain(|(key, _)| key != "schemaVersion" && key != "legacyPrint");
                    self.saved = self.objects.len();
                    self.objects.push(fields);
                    unit
                }
                Effect::Merge => {
                    self.objects[self.merged] = self.objects[self.defaults].clone();
                    self.assign(self.merged, self.objects[self.saved].clone());
                    unit
                }
                Effect::NewObject(fields) => Reply::Value(self.object(fields)),
                Effect::CloneObject(value) => {
                    let id = self.id(Target::Value(value));
                    Reply::Value(self.object(self.objects[id].clone()))
                }
                Effect::Assign { target, source } => {
                    let id = self.id(target);
                    let source = self.id(Target::Value(source));
                    self.assign(id, self.objects[source].clone());
                    unit
                }
                Effect::HasGround => Reply::Bool(true),
                Effect::Ground => {
                    self.calls.push("ground".into());
                    Reply::Bool(true)
                }
                Effect::MigrateScenes => {
                    self.calls.push("scenes".into());
                    if self.fail == Some("scenes") {
                        return Err("scenes");
                    }
                    unit
                }
                Effect::NormalizeMixer => {
                    self.calls.push("mixer".into());
                    if self.fail == Some("mixer") {
                        return Err("mixer");
                    }
                    unit
                }
                Effect::ApplyMinimums => {
                    self.calls.push("minimums".into());
                    if self.fail == Some("minimums") {
                        return Err("minimums");
                    }
                    unit
                }
                _ => panic!("unexpected effect in native load fixture"),
            })
        }
    }
    #[test]
    fn schema_is_append_only_and_migration_metadata_is_shared() {
        assert_eq!(schema_version(), 5);
        let migrations: Vec<_> = STEPS
            .iter()
            .filter_map(|d| d.version.map(|v| (v, d.id, d.flag.unwrap())))
            .collect();
        assert_eq!(
            migrations,
            vec![
                (1, "chromatic-default", "chromaticDefaultV1"),
                (2, "cloud-rhodes", "cloudRhodesV1"),
                (3, "pool-opening", "poolOpeningV1"),
                (4, "felt-tape", "feltTapeV1"),
                (5, "ice-voice", "iceVoiceV1")
            ]
        );
        let mut host = MemoryHost::new(vec![]);
        assert!(matches!(
            run(Command::Metadata, &mut host),
            Ok(Outcome::Metadata { version: 5, .. })
        ));
        assert!(host.calls.is_empty());
    }
    #[test]
    fn native_load_preserves_nested_objects_and_effect_order() {
        let mut host = MemoryHost::new(vec![
            ("root".into(), FieldValue::Number(0.0)),
            ("scale".into(), text("minorPentatonic")),
            ("scaleMode".into(), text("chromatic")),
            ("mixer".into(), FieldValue::Null),
        ]);
        let pool = host.object(vec![("custom".into(), text("retained"))]);
        let worlds = host.object(vec![("pool".into(), pool.clone())]);
        host.set(host.saved, "worlds".into(), worlds.clone());
        assert!(matches!(run(Command::Load, &mut host), Ok(Outcome::Merged)));
        assert_eq!(host.field(host.merged, "worlds"), worlds);
        assert_eq!(host.field(host.merged, "world"), text("pool"));
        assert_eq!(host.field(host.merged, "custom"), text("retained"));
        assert_eq!(host.field(host.merged, "scale"), text("chromatic"));
        assert_eq!(
            host.field(host.id(Target::Value(pool)), "pet"),
            text("beams")
        );
        assert_eq!(
            host.calls
                .iter()
                .filter(|s| !s.starts_with("get:"))
                .cloned()
                .collect::<Vec<_>>(),
            vec!["scenes", "ground", "mixer", "minimums"]
        );
    }
    #[test]
    fn native_version_skips_migrations_but_not_normalizations() {
        let mut host = MemoryHost::new(vec![
            ("schemaVersion".into(), FieldValue::Number(5.0)),
            ("instrument".into(), text("lofi")),
            ("metronomeOn".into(), FieldValue::Bool(true)),
            ("countIn".into(), FieldValue::Number(7.0)),
            ("accompanimentVolume".into(), FieldValue::Number(-0.0)),
        ]);
        run(Command::Load, &mut host).unwrap();
        assert_eq!(host.field(host.merged, "instrument"), text("lofi"));
        assert_eq!(host.field(host.merged, "countIn"), FieldValue::Number(1.0));
        assert_eq!(
            host.field(host.merged, "metronomeOn"),
            FieldValue::Bool(false)
        );
        assert!(
            matches!(host.field(host.merged,"accompanimentVolume"),FieldValue::Number(v) if v.to_bits()==0)
        );
        assert_eq!(host.field(host.merged, "iceVoiceV1"), FieldValue::Undefined);
        assert!(!host.calls.iter().any(|s| s.ends_with("V1")));
    }
    #[test]
    fn native_ice_migration_copies_stash_and_preserves_shared_map() {
        let mut host = MemoryHost::new(vec![
            ("instrument".into(), text("piano")),
            ("feltTapeV1".into(), FieldValue::Bool(true)),
        ]);
        let lofi = host.object(vec![
            ("attackMs".into(), FieldValue::Number(17.0)),
            ("custom".into(), FieldValue::Null),
        ]);
        let sounds = host.object(vec![("lofi".into(), lofi.clone())]);
        host.set(host.merged, "instrumentSounds".into(), sounds.clone());
        host.set(host.merged, "instrument".into(), text("piano"));
        run(Command::Run(Step::IceVoice), &mut host).unwrap();
        assert_eq!(host.field(host.merged, "instrumentSounds"), sounds);
        let sounds_id = host.id(Target::Value(sounds));
        assert_eq!(host.field(sounds_id, "lofi"), FieldValue::Undefined);
        let ice = host.field(sounds_id, "ice");
        assert_ne!(ice, lofi);
        assert_eq!(
            host.objects[host.id(Target::Value(ice))],
            host.objects[host.id(Target::Value(lofi))]
        );
    }
    #[test]
    fn native_failure_stops_pipeline_at_the_callback() {
        let mut host = MemoryHost::new(vec![("mixer".into(), FieldValue::Null)]);
        host.fail = Some("mixer");
        assert!(matches!(
            run(Command::Load, &mut host),
            Err(RunError::Host("mixer"))
        ));
        assert!(!host.calls.contains(&"minimums".into()));
        assert_eq!(
            host.field(host.merged, "chromaticDefaultV1"),
            FieldValue::Undefined
        );
    }
    #[test]
    fn native_version_accepts_only_positive_safe_integers() {
        for version in [
            f64::NAN,
            f64::INFINITY,
            -1.0,
            -0.0,
            0.5,
            1.0,
            5.0,
            9_007_199_254_740_991.0,
            9_007_199_254_740_992.0,
        ] {
            let mut host =
                MemoryHost::new(vec![("schemaVersion".into(), FieldValue::Number(version))]);
            let valid = version.is_finite()
                && version.fract() == 0.0
                && (1.0..=9_007_199_254_740_991.0).contains(&version);
            assert!(
                matches!(run(Command::Split,&mut host),Ok(Outcome::Split(v)) if v==if valid{version}else{0.0})
            );
            assert_eq!(host.saved == 0, !valid);
        }
    }
}
