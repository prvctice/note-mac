//! Application settings and scene-switch policy. Catalog data, object access,
//! serialization and platform callbacks are host effects; defaults, acceptance,
//! projection, saved-look transitions and ordered application rules live here.
use crate::take::FieldValue;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentDefaults {
    pub reverb: f64,
    pub volume: f64,
    pub accompaniment_volume: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
    pub brightness: f64,
    pub rotary: &'static str,
    pub organ_registration: &'static str,
    pub organ_chorus: &'static str,
    pub instrument: &'static str,
    pub scale: &'static str,
    pub root: f64,
    pub scale_mode: &'static str,
    pub octave_base: f64,
    pub keyboard_min: bool,
    pub keyboard_layout: &'static str,
    pub metronome_on: bool,
    pub metronome_volume: u8,
    pub count_in: f64,
    pub bpm: f64,
    pub show_stats: bool,
    pub world: &'static str,
    pub ground: &'static str,
}
impl Default for InstrumentDefaults {
    fn default() -> Self {
        Self {
            reverb: 0.35,
            volume: 0.85,
            accompaniment_volume: 1.5,
            attack_ms: 16.0,
            release_ms: 700.0,
            brightness: 8500.0,
            rotary: "slow",
            organ_registration: "original",
            organ_chorus: "off",
            instrument: "piano",
            scale: "chromatic",
            root: 0.0,
            scale_mode: "chromatic",
            octave_base: 48.0,
            keyboard_min: false,
            keyboard_layout: "standard",
            metronome_on: false,
            metronome_volume: crate::music_settings::DEFAULT_METRONOME_VOLUME,
            count_in: 1.0,
            bpm: 100.0,
            show_stats: false,
            world: "murmuration",
            ground: "murmuration",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Defaults,
    CreateModel,
    Ground(FieldValue),
    Load(FieldValue),
    Snapshot(FieldValue),
    ProjectField {
        source: FieldValue,
        result: FieldValue,
        key: FieldValue,
    },
    Switch {
        world: FieldValue,
        automatic: FieldValue,
    },
    GetScene(FieldValue),
    Apply {
        world: FieldValue,
        draft: FieldValue,
    },
    ApplyField {
        settings: FieldValue,
        draft: FieldValue,
        key: FieldValue,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    CatalogDefaults,
    InstrumentDefaults,
    CatalogKeys,
    Concat {
        keys: FieldValue,
        suffix: FieldValue,
    },
    ById(FieldValue),
    NewObject,
    Get {
        object: FieldValue,
        key: FieldValue,
    },
    Set {
        object: FieldValue,
        key: FieldValue,
        value: FieldValue,
    },
    Assign {
        target: FieldValue,
        sources: Vec<FieldValue>,
    },
    RoundTripSnapshot(FieldValue),
    StorageRead,
    SchemaLoad(FieldValue),
    ForEachProjection {
        source: FieldValue,
        result: FieldValue,
    },
    CatalogFixed,
    Welcome,
    StopWelcome(FieldValue),
    Settings,
    VisualWorld,
    ModelSnapshot(FieldValue),
    ModelDefaultsSnapshot,
    CaptureSnapshot,
    ModelDefaults,
    InvokeSnapshot {
        method: FieldValue,
        source: FieldValue,
    },
    ForEachDraft {
        settings: FieldValue,
        draft: FieldValue,
    },
    SettingSpec(FieldValue),
    Clamp {
        key: FieldValue,
        draft: FieldValue,
    },
    Save,
    ApplyGround,
    EnsureDucks,
    Refresh,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Value(FieldValue),
    Thrown(FieldValue),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    /// Another scene switch is applying; the host runs this one after it.
    Busy,
    Bool(bool),
    Value(FieldValue),
    Defaults(Box<InstrumentDefaults>),
    Model {
        defaults: FieldValue,
        #[serde(rename = "visualKeys")]
        visual_keys: FieldValue,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    InvalidReply,
    Host(FieldValue),
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct Await {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for Await {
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
        let mut c = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut c) {
            Poll::Ready(result) => {
                self.complete = true;
                match result {
                    Ok(value) => Advance::Complete(value),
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
/// Native hosts supply catalog/object operations and existing settings-schema
/// loading. There are no browser globals or JSON dispatch requirements here.
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
pub fn run<H: Host>(command: Command, host: &mut H) -> Result<Outcome, Failure> {
    let mut op = Operation::new(command);
    let mut reply = None;
    loop {
        match op.advance(reply.take()) {
            Advance::Effect(effect) => reply = Some(host.effect(effect)),
            Advance::Complete(out) => return Ok(out),
            Advance::Failed(error) => return Err(error),
            Advance::Waiting => return Err(Failure::InvalidReply),
        }
    }
}
struct Worker {
    mailbox: Rc<RefCell<Mailbox>>,
}
/// Whether a scene switch is applying. One switch runs at a time: a switch or
/// apply asked for from inside another's host effects (a save or refresh
/// callback) is answered `Busy`, and the host runs it once the first finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Switching {
    Idle,
    Applying,
}
thread_local! {
    static SWITCHING: std::cell::Cell<Switching> = const { std::cell::Cell::new(Switching::Idle) };
}
/// Holds the switch phase for one operation; dropping it (finished, failed or
/// abandoned) always returns the phase to Idle.
struct SwitchTurn;
impl SwitchTurn {
    fn take() -> Option<Self> {
        SWITCHING.with(|phase| {
            (phase.get() == Switching::Idle).then(|| {
                phase.set(Switching::Applying);
                SwitchTurn
            })
        })
    }
}
impl Drop for SwitchTurn {
    fn drop(&mut self) {
        SWITCHING.with(|phase| phase.set(Switching::Idle));
    }
}
/// What a scene choice means for the settings that name it. `ground` and
/// `walkMode` follow from `world` by this one rule and are never chosen apart.
struct Selection {
    world: FieldValue,
    ground: FieldValue,
    walk_mode: FieldValue,
}
impl Selection {
    fn of(world: &FieldValue) -> Self {
        Self {
            world: world.clone(),
            ground: if text_is(world, "cloud") {
                text("dark")
            } else {
                world.clone()
            },
            walk_mode: text(if text_is(world, "overflow") {
                "overflow"
            } else {
                "nature"
            }),
        }
    }
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Result<Reply, Failure> {
        match (Await {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        })
        .await
        {
            Reply::Thrown(value) => Err(Failure::Host(value)),
            reply => Ok(reply),
        }
    }
    async fn unit(&self, effect: Effect) -> Result<(), Failure> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn value(&self, effect: Effect) -> Result<FieldValue, Failure> {
        match self.ask(effect).await? {
            Reply::Value(value) => Ok(value),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn get(&self, object: FieldValue, key: FieldValue) -> Result<FieldValue, Failure> {
        self.value(Effect::Get { object, key }).await
    }
    async fn set(
        &self,
        object: FieldValue,
        key: FieldValue,
        value: FieldValue,
    ) -> Result<(), Failure> {
        self.unit(Effect::Set { object, key, value }).await
    }
    async fn assign(&self, target: FieldValue, sources: Vec<FieldValue>) -> Result<(), Failure> {
        self.unit(Effect::Assign { target, sources }).await
    }
    /// One scene switch as a transaction: every read that can fail comes first,
    /// then the writes, rolled back if one fails, then the host's save, ground
    /// and refresh, which see a settings record that is wholly one scene.
    async fn switch_world(&self, world: FieldValue, automatic: FieldValue) -> Result<(), Failure> {
        let welcome = self.value(Effect::Welcome).await?;
        if !automatic.truthy() && welcome.truthy() {
            self.unit(Effect::StopWelcome(welcome)).await?;
        }
        let settings = self.value(Effect::Settings).await?;
        let current = self.value(Effect::VisualWorld).await?;
        if strict_equal(&world, &current) {
            return Ok(());
        }
        // Compute: the outgoing look, the incoming look and what to restore.
        let worlds = self.get(settings.clone(), text("worlds")).await?;
        let created = !worlds.truthy();
        let worlds = if created {
            self.value(Effect::NewObject).await?
        } else {
            worlds
        };
        let outgoing = self.value(Effect::ModelSnapshot(settings.clone())).await?;
        // The incoming look is read from the record as it stands after the
        // snapshot callback, which may have replaced it; the outgoing look still
        // goes to the record captured first.
        let latest = self.get(settings.clone(), text("worlds")).await?;
        let looks = if latest.truthy() {
            latest
        } else {
            worlds.clone()
        };
        let saved = self.get(looks, world.clone()).await?;
        let incoming = if saved.truthy() {
            saved
        } else {
            self.value(Effect::ModelDefaultsSnapshot).await?
        };
        let mut previous = vec![];
        for key in ["ground", "world", "walkMode"] {
            previous.push((key, self.get(settings.clone(), text(key)).await?));
        }
        // Commit.
        let target = Selection::of(&world);
        let committed = async {
            if created {
                self.set(settings.clone(), text("worlds"), worlds.clone())
                    .await?;
            }
            self.set(worlds.clone(), current.clone(), outgoing.clone())
                .await?;
            self.assign(settings.clone(), vec![incoming]).await?;
            self.set(settings.clone(), text("ground"), target.ground)
                .await?;
            self.set(settings.clone(), text("world"), target.world)
                .await?;
            self.set(settings.clone(), text("walkMode"), target.walk_mode)
                .await
        }
        .await;
        if let Err(error) = committed {
            // Roll back to the scene that was showing; the stashed outgoing look is
            // that scene's own values, so keeping it is harmless.
            let _ = self.assign(settings.clone(), vec![outgoing]).await;
            for (key, value) in previous {
                let _ = self.set(settings.clone(), text(key), value).await;
            }
            return Err(error);
        }
        self.unit(Effect::Save).await?;
        self.unit(Effect::ApplyGround).await?;
        self.unit(Effect::Refresh).await
    }
    async fn apply_field(
        &self,
        settings: FieldValue,
        draft: FieldValue,
        key: FieldValue,
    ) -> Result<(), Failure> {
        let spec = self.value(Effect::SettingSpec(key.clone())).await?;
        if text_is(&key, "ground")
            || (spec.truthy() && self.get(spec, text("world")).await?.truthy())
        {
            return Ok(());
        }
        let value = self
            .value(Effect::Clamp {
                key: key.clone(),
                draft,
            })
            .await?;
        if !matches!(value, FieldValue::Undefined) {
            self.set(settings, key, value).await?;
        }
        Ok(())
    }
    async fn execute(self, command: Command) -> Result<Outcome, Failure> {
        match command {
            Command::Defaults => Ok(Outcome::Defaults(Box::default())),
            Command::CreateModel => {
                let defaults = self.value(Effect::CatalogDefaults).await?;
                let instrument = self.value(Effect::InstrumentDefaults).await?;
                self.assign(defaults.clone(), vec![instrument]).await?;
                let keys = self.value(Effect::CatalogKeys).await?;
                let visual_keys = self
                    .value(Effect::Concat {
                        keys,
                        suffix: text("ground"),
                    })
                    .await?;
                Ok(Outcome::Model {
                    defaults,
                    visual_keys,
                })
            }
            Command::Ground(ground) => {
                let accepted = if matches!(ground, FieldValue::Text(_)) {
                    text_is(&ground, "dark")
                        || text_is(&ground, "light")
                        || self.value(Effect::ById(ground)).await?.truthy()
                } else {
                    false
                };
                Ok(Outcome::Bool(accepted))
            }
            Command::Load(snapshot) => {
                let saved = if snapshot.truthy() {
                    self.value(Effect::RoundTripSnapshot(snapshot)).await
                } else {
                    self.value(Effect::StorageRead).await
                };
                let saved = match saved {
                    Ok(value) => value,
                    Err(Failure::Host(_)) => self.value(Effect::NewObject).await?,
                    Err(error) => return Err(error),
                };
                self.value(Effect::SchemaLoad(saved))
                    .await
                    .map(Outcome::Value)
            }
            Command::Snapshot(source) => {
                let result = self.value(Effect::NewObject).await?;
                self.unit(Effect::ForEachProjection {
                    source,
                    result: result.clone(),
                })
                .await?;
                let fixed = self.value(Effect::CatalogFixed).await?;
                self.assign(result.clone(), vec![fixed]).await?;
                Ok(Outcome::Value(result))
            }
            Command::ProjectField {
                source,
                result,
                key,
            } => {
                let value = self.get(source, key.clone()).await?;
                self.set(result, key, value).await?;
                Ok(Outcome::None)
            }
            Command::Switch { world, automatic } => {
                let Some(_turn) = SwitchTurn::take() else {
                    return Ok(Outcome::Busy);
                };
                self.switch_world(world, automatic).await?;
                Ok(Outcome::None)
            }
            Command::GetScene(world) => {
                let settings = self.value(Effect::Settings).await?;
                let method = self.value(Effect::CaptureSnapshot).await?;
                let target = self.value(Effect::NewObject).await?;
                let defaults = self.value(Effect::ModelDefaults).await?;
                let current = self.value(Effect::VisualWorld).await?;
                let source = if strict_equal(&world, &current) {
                    settings
                } else {
                    let worlds = self.get(settings.clone(), text("worlds")).await?;
                    if worlds.truthy() {
                        let worlds = self.get(settings, text("worlds")).await?;
                        self.get(worlds, world).await?
                    } else {
                        worlds
                    }
                };
                self.assign(target.clone(), vec![defaults, source]).await?;
                self.value(Effect::InvokeSnapshot {
                    method,
                    source: target,
                })
                .await
                .map(Outcome::Value)
            }
            Command::Apply { world, draft } => {
                let Some(_turn) = SwitchTurn::take() else {
                    return Ok(Outcome::Busy);
                };
                if !self.value(Effect::ById(world.clone())).await?.truthy() {
                    return Ok(Outcome::None);
                }
                self.switch_world(world, FieldValue::Undefined).await?;
                let settings = self.value(Effect::Settings).await?;
                self.unit(Effect::ForEachDraft {
                    settings: settings.clone(),
                    draft,
                })
                .await?;
                let fixed = self.value(Effect::CatalogFixed).await?;
                self.assign(settings, vec![fixed]).await?;
                self.unit(Effect::Save).await?;
                self.unit(Effect::ApplyGround).await?;
                self.unit(Effect::EnsureDucks).await?;
                self.unit(Effect::Refresh).await?;
                Ok(Outcome::None)
            }
            Command::ApplyField {
                settings,
                draft,
                key,
            } => {
                self.apply_field(settings, draft, key).await?;
                Ok(Outcome::None)
            }
        }
    }
}
fn text(value: &str) -> FieldValue {
    FieldValue::text(value)
}
fn text_is(value: &FieldValue, text: &str) -> bool {
    matches!(value,FieldValue::Text(units) if units.iter().copied().eq(text.encode_utf16()))
}
fn strict_equal(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(a), FieldValue::Number(b)) => a == b,
        (FieldValue::Reference(a), FieldValue::Reference(b)) => a.id == b.id,
        _ => a == b,
    }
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
pub extern "C" fn note_app_settings_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_app_settings_request() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.next = r
            .next
            .checked_add(1)
            .expect("application settings handles exhausted");
        let id = r.next;
        r.buffers.insert(id, Buffer::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_app_settings_input(id: u32, len: u32) -> usize {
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
pub extern "C" fn note_app_settings_step(id: u32) -> u32 {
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
pub extern "C" fn note_app_settings_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_app_settings_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_app_settings_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_app_settings_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    type Object = Vec<(String, FieldValue)>;
    struct NativeHost {
        objects: Vec<Object>,
        settings: FieldValue,
        defaults: FieldValue,
        instrument: FieldValue,
        keys: Vec<String>,
        visible: FieldValue,
        calls: Vec<String>,
        fail_read: bool,
        fail_schema: bool,
        /// A settings key whose write throws, once.
        fail_set: Option<&'static str>,
        /// A switch to start from inside the next save, as a host callback would.
        nested: Option<FieldValue>,
        nested_outcome: Option<Outcome>,
    }
    impl NativeHost {
        fn new() -> Self {
            let mut h = Self {
                objects: vec![],
                settings: FieldValue::Undefined,
                defaults: FieldValue::Undefined,
                instrument: FieldValue::Undefined,
                keys: vec!["tone".into(), "protected".into()],
                visible: text("cloud"),
                calls: vec![],
                fail_read: false,
                fail_schema: false,
                fail_set: None,
                nested: None,
                nested_outcome: None,
            };
            h.settings = h.object(vec![
                ("world".into(), text("cloud")),
                ("ground".into(), text("dark")),
                ("tone".into(), FieldValue::Number(0.4)),
                ("instrument".into(), text("organ")),
            ]);
            h.defaults = h.object(vec![("tone".into(), FieldValue::Number(0.1))]);
            let value = serde_json::to_value(InstrumentDefaults::default()).unwrap();
            h.instrument = h.import(value);
            h
        }
        fn import(&mut self, value: serde_json::Value) -> FieldValue {
            match value {
                serde_json::Value::Null => FieldValue::Null,
                serde_json::Value::Bool(v) => FieldValue::Bool(v),
                serde_json::Value::Number(v) => FieldValue::Number(v.as_f64().unwrap()),
                serde_json::Value::String(v) => text(&v),
                serde_json::Value::Array(values) => {
                    FieldValue::List(values.into_iter().map(|v| self.import(v)).collect())
                }
                serde_json::Value::Object(fields) => {
                    let values = fields
                        .into_iter()
                        .map(|(k, v)| (k, self.import(v)))
                        .collect();
                    self.object(values)
                }
            }
        }
        fn object(&mut self, fields: Object) -> FieldValue {
            let id = self.objects.len() as u32;
            self.objects.push(fields);
            FieldValue::Reference(HostReference { id, truthy: true })
        }
        fn id(value: &FieldValue) -> usize {
            match value {
                FieldValue::Reference(v) => v.id as usize,
                _ => panic!("native object reference required"),
            }
        }
        fn key(value: &FieldValue) -> String {
            match value {
                FieldValue::Text(v) => String::from_utf16_lossy(v),
                _ => panic!("native key must be text"),
            }
        }
        fn get(&self, object: &FieldValue, key: &str) -> FieldValue {
            self.objects[Self::id(object)]
                .iter()
                .find(|(name, _)| name == key)
                .map_or(FieldValue::Undefined, |(_, value)| value.clone())
        }
        fn set(&mut self, object: &FieldValue, key: String, value: FieldValue) {
            let fields = &mut self.objects[Self::id(object)];
            if let Some((_, current)) = fields.iter_mut().find(|(name, _)| *name == key) {
                *current = value;
            } else {
                fields.push((key, value));
            }
        }
        fn snapshot(&mut self, source: FieldValue) -> Reply {
            Self::result(run(Command::Snapshot(source), self))
        }
        fn result(result: Result<Outcome, Failure>) -> Reply {
            match result {
                Ok(Outcome::Value(value)) => Reply::Value(value),
                Ok(Outcome::None) => Reply::None,
                Err(Failure::Host(error)) => Reply::Thrown(error),
                _ => panic!("unexpected nested operation result"),
            }
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            match effect {
                Effect::CatalogDefaults => {
                    self.calls.push("catalog-defaults".into());
                    Reply::Value(self.defaults.clone())
                }
                Effect::InstrumentDefaults => Reply::Value(self.instrument.clone()),
                Effect::CatalogKeys => Reply::Value(FieldValue::List(
                    self.keys.iter().map(|key| text(key)).collect(),
                )),
                Effect::Concat {
                    keys: FieldValue::List(mut keys),
                    suffix,
                } => {
                    keys.push(suffix);
                    self.keys = keys.iter().map(Self::key).collect();
                    Reply::Value(FieldValue::List(keys))
                }
                Effect::Concat { .. } => panic!("keys must be a list"),
                Effect::ById(world) => {
                    self.calls.push(format!("by-id:{}", Self::key(&world)));
                    Reply::Value(FieldValue::Bool(
                        ["cloud", "pool", "ink", "overflow"]
                            .iter()
                            .any(|s| text_is(&world, s)),
                    ))
                }
                Effect::NewObject => Reply::Value(self.object(vec![])),
                Effect::Get { object, key } => Reply::Value(self.get(&object, &Self::key(&key))),
                Effect::Set { object, key, value } => {
                    if self.fail_set.is_some_and(|k| text_is(&key, k)) {
                        self.fail_set = None;
                        return Reply::Thrown(text("write failed"));
                    }
                    self.set(&object, Self::key(&key), value);
                    Reply::None
                }
                Effect::Assign { target, sources } => {
                    for source in sources {
                        if matches!(
                            source,
                            FieldValue::Undefined | FieldValue::Null | FieldValue::Bool(false)
                        ) {
                            continue;
                        }
                        for (key, value) in self.objects[Self::id(&source)].clone() {
                            self.set(&target, key, value);
                        }
                    }
                    Reply::None
                }
                Effect::StorageRead | Effect::RoundTripSnapshot(_) => {
                    self.calls.push("read".into());
                    if self.fail_read {
                        Reply::Thrown(text("read failed"))
                    } else {
                        Reply::Value(self.settings.clone())
                    }
                }
                Effect::SchemaLoad(saved) => {
                    self.calls.push("schema".into());
                    if self.fail_schema {
                        Reply::Thrown(text("schema failed"))
                    } else {
                        Reply::Value(saved)
                    }
                }
                Effect::ForEachProjection { source, result } => {
                    for key in self.keys.clone() {
                        if let Err(error) = run(
                            Command::ProjectField {
                                source: source.clone(),
                                result: result.clone(),
                                key: text(&key),
                            },
                            self,
                        ) {
                            return Self::result(Err(error));
                        }
                    }
                    Reply::None
                }
                Effect::CatalogFixed => {
                    self.calls.push("fixed".into());
                    Reply::Value(self.object(vec![("fixed".into(), FieldValue::Bool(true))]))
                }
                Effect::Welcome => {
                    self.calls.push("welcome".into());
                    Reply::Value(FieldValue::Bool(true))
                }
                Effect::StopWelcome(_) => {
                    self.calls.push("stop-welcome".into());
                    Reply::None
                }
                Effect::Settings => {
                    self.calls.push("settings".into());
                    Reply::Value(self.settings.clone())
                }
                Effect::VisualWorld => {
                    self.calls.push("visual-world".into());
                    Reply::Value(self.visible.clone())
                }
                Effect::ModelSnapshot(source) => {
                    self.calls.push("snapshot".into());
                    self.snapshot(source)
                }
                Effect::ModelDefaultsSnapshot => {
                    self.calls.push("snapshot-defaults".into());
                    self.snapshot(self.defaults.clone())
                }
                Effect::CaptureSnapshot => {
                    self.calls.push("capture-snapshot".into());
                    Reply::Value(FieldValue::Number(1.0))
                }
                Effect::ModelDefaults => {
                    self.calls.push("model-defaults".into());
                    Reply::Value(self.defaults.clone())
                }
                Effect::InvokeSnapshot { method, source } => {
                    assert_eq!(method, FieldValue::Number(1.0));
                    self.calls.push("invoke-snapshot".into());
                    self.snapshot(source)
                }
                Effect::ForEachDraft { settings, draft } => {
                    for key in self.keys.clone() {
                        if let Err(error) = run(
                            Command::ApplyField {
                                settings: settings.clone(),
                                draft: draft.clone(),
                                key: text(&key),
                            },
                            self,
                        ) {
                            return Self::result(Err(error));
                        }
                    }
                    Reply::None
                }
                Effect::SettingSpec(key) => {
                    self.calls.push(format!("spec:{}", Self::key(&key)));
                    Reply::Value(self.object(if text_is(&key, "protected") {
                        vec![("world".into(), text("pool"))]
                    } else {
                        vec![]
                    }))
                }
                Effect::Clamp { key, draft } => {
                    let key = Self::key(&key);
                    self.calls.push(format!("clamp:{key}"));
                    let value = self.get(&draft, &key);
                    Reply::Value(match value {
                        FieldValue::Number(v) => FieldValue::Number(v.clamp(0.0, 1.0)),
                        v => v,
                    })
                }
                Effect::Save => {
                    self.calls.push("save".into());
                    if let Some(world) = self.nested.take() {
                        let outcome = run(
                            Command::Switch {
                                world,
                                automatic: FieldValue::Bool(true),
                            },
                            self,
                        )
                        .unwrap();
                        self.nested_outcome = Some(outcome);
                    }
                    Reply::None
                }
                Effect::ApplyGround => {
                    self.calls.push("apply-ground".into());
                    self.visible = self.get(&self.settings, "world");
                    Reply::None
                }
                Effect::EnsureDucks => {
                    self.calls.push("ensure-ducks".into());
                    Reply::None
                }
                Effect::Refresh => {
                    self.calls.push("refresh".into());
                    Reply::None
                }
            }
        }
    }
    #[test]
    fn defaults_have_the_original_field_order_and_values() {
        let value = serde_json::to_value(InstrumentDefaults::default()).unwrap();
        assert_eq!(value["world"], "murmuration");
        assert_eq!(value["ground"], value["world"]);
        assert_eq!(value["instrument"], "piano");
        assert_eq!(value["attackMs"], 16.0);
        assert_eq!(
            value
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec![
                "reverb",
                "volume",
                "accompanimentVolume",
                "attackMs",
                "releaseMs",
                "brightness",
                "rotary",
                "organRegistration",
                "organChorus",
                "instrument",
                "scale",
                "root",
                "scaleMode",
                "octaveBase",
                "keyboardMin",
                "keyboardLayout",
                "metronomeOn",
                "metronomeVolume",
                "countIn",
                "bpm",
                "showStats",
                "world",
                "ground"
            ]
        );
    }
    #[test]
    fn native_model_construction_mutates_the_catalog_default_object() {
        let mut h = NativeHost::new();
        let original = h.defaults.clone();
        assert!(
            matches!(run(Command::CreateModel,&mut h),Ok(Outcome::Model{defaults,..}) if defaults==original)
        );
        assert_eq!(h.get(&original, "instrument"), text("piano"));
        assert_eq!(h.keys.last().unwrap(), "ground");
    }
    #[test]
    fn same_scene_still_stops_welcome_before_the_early_return() {
        let mut h = NativeHost::new();
        run(
            Command::Switch {
                world: text("cloud"),
                automatic: FieldValue::Undefined,
            },
            &mut h,
        )
        .unwrap();
        assert_eq!(
            h.calls,
            vec!["welcome", "stop-welcome", "settings", "visual-world"]
        );
    }
    #[test]
    fn native_switch_saves_old_look_and_preserves_audio_settings() {
        let mut h = NativeHost::new();
        run(
            Command::Switch {
                world: text("pool"),
                automatic: FieldValue::Bool(true),
            },
            &mut h,
        )
        .unwrap();
        let worlds = h.get(&h.settings, "worlds");
        let cloud = h.get(&worlds, "cloud");
        assert_eq!(h.get(&cloud, "tone"), FieldValue::Number(0.4));
        assert_eq!(h.get(&h.settings, "tone"), FieldValue::Number(0.1));
        assert_eq!(h.get(&h.settings, "instrument"), text("organ"));
        assert_eq!(h.get(&h.settings, "ground"), text("pool"));
        assert!(!h.calls.contains(&"stop-welcome".into()));
        assert_eq!(
            &h.calls[h.calls.len() - 3..],
            ["save", "apply-ground", "refresh"]
        );
    }
    #[test]
    fn a_switch_that_fails_while_writing_leaves_the_scene_that_was_showing() {
        for key in ["ground", "world", "walkMode"] {
            let mut h = NativeHost::new();
            h.fail_set = Some(key);
            let result = run(
                Command::Switch {
                    world: text("pool"),
                    automatic: FieldValue::Bool(true),
                },
                &mut h,
            );
            assert!(matches!(result, Err(Failure::Host(_))), "{key}");
            assert_eq!(h.get(&h.settings, "world"), text("cloud"), "{key}");
            assert_eq!(h.get(&h.settings, "ground"), text("dark"), "{key}");
            assert_eq!(h.get(&h.settings, "tone"), FieldValue::Number(0.4), "{key}");
            assert!(!h.calls.contains(&"save".into()), "{key}");
            // The next switch is not refused and applies whole.
            run(
                Command::Switch {
                    world: text("pool"),
                    automatic: FieldValue::Bool(true),
                },
                &mut h,
            )
            .unwrap();
            assert_eq!(h.get(&h.settings, "world"), text("pool"));
            assert_eq!(h.get(&h.settings, "ground"), text("pool"));
            assert_eq!(h.get(&h.settings, "walkMode"), text("nature"));
        }
    }
    #[test]
    fn a_switch_asked_for_while_another_applies_waits_its_turn() {
        let mut h = NativeHost::new();
        h.nested = Some(text("ink"));
        run(
            Command::Switch {
                world: text("pool"),
                automatic: FieldValue::Bool(true),
            },
            &mut h,
        )
        .unwrap();
        assert!(matches!(h.nested_outcome, Some(Outcome::Busy)));
        // The first switch finished whole; the second ran nothing.
        assert_eq!(h.get(&h.settings, "world"), text("pool"));
        assert_eq!(h.visible, text("pool"));
        assert_eq!(h.calls.iter().filter(|c| *c == "save").count(), 1);
        // Its turn comes once the first is done.
        assert!(matches!(
            run(
                Command::Switch {
                    world: text("ink"),
                    automatic: FieldValue::Bool(true),
                },
                &mut h,
            ),
            Ok(Outcome::None)
        ));
        assert_eq!(h.get(&h.settings, "world"), text("ink"));
        let worlds = h.get(&h.settings, "worlds");
        assert_eq!(
            h.get(&h.get(&worlds, "pool"), "tone"),
            FieldValue::Number(0.1)
        );
        assert_eq!(
            h.get(&h.get(&worlds, "cloud"), "tone"),
            FieldValue::Number(0.4)
        );
    }
    #[test]
    fn an_abandoned_switch_gives_its_turn_back() {
        let mut op = Operation::new(Command::Switch {
            world: text("pool"),
            automatic: FieldValue::Bool(true),
        });
        assert!(matches!(op.advance(None), Advance::Effect(Effect::Welcome)));
        drop(op);
        let mut h = NativeHost::new();
        assert!(matches!(
            run(
                Command::Switch {
                    world: text("pool"),
                    automatic: FieldValue::Bool(true),
                },
                &mut h,
            ),
            Ok(Outcome::None)
        ));
    }
    #[test]
    fn native_apply_ignores_unknown_scenes_and_filters_draft_fields() {
        let mut h = NativeHost::new();
        h.keys.push("ground".into());
        let draft = h.object(vec![
            ("tone".into(), FieldValue::Number(2.0)),
            ("protected".into(), text("changed")),
            ("ground".into(), text("bad")),
        ]);
        run(
            Command::Apply {
                world: text("unknown"),
                draft: draft.clone(),
            },
            &mut h,
        )
        .unwrap();
        assert_eq!(h.calls, vec!["by-id:unknown"]);
        h.calls.clear();
        run(
            Command::Apply {
                world: text("cloud"),
                draft,
            },
            &mut h,
        )
        .unwrap();
        assert_eq!(h.get(&h.settings, "tone"), FieldValue::Number(1.0));
        assert_eq!(h.get(&h.settings, "protected"), FieldValue::Undefined);
        assert_eq!(h.get(&h.settings, "ground"), text("dark"));
        assert!(h.calls.contains(&"spec:ground".into()));
        assert!(!h.calls.contains(&"clamp:ground".into()));
        assert!(!h.calls.contains(&"clamp:protected".into()));
        assert_eq!(
            &h.calls[h.calls.len() - 4..],
            ["save", "apply-ground", "ensure-ducks", "refresh"]
        );
    }
    #[test]
    fn native_load_catches_read_failures_but_propagates_schema_failure() {
        let mut h = NativeHost::new();
        h.fail_read = true;
        let Outcome::Value(saved) = run(Command::Load(FieldValue::Undefined), &mut h).unwrap()
        else {
            panic!("loaded object required")
        };
        assert!(h.objects[NativeHost::id(&saved)].is_empty());
        h.fail_schema = true;
        assert!(
            matches!(run(Command::Load(FieldValue::Undefined),&mut h),Err(Failure::Host(error)) if error==text("schema failed"))
        );
    }
    #[test]
    fn native_get_scene_captures_snapshot_before_defaults_and_world() {
        let mut h = NativeHost::new();
        run(Command::GetScene(text("cloud")), &mut h).unwrap();
        assert_eq!(
            &h.calls[..5],
            [
                "settings",
                "capture-snapshot",
                "model-defaults",
                "visual-world",
                "invoke-snapshot"
            ]
        );
    }
}
