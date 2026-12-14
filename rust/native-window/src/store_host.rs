//! Native value/scheduling boundary for NOTE's shared application Store.
//!
//! Keep this object on the control thread. Only the owned SessionSnapshot crosses
//! to the window thread; no Rc, browser handle, callback or WASM value does.
use note_core::store::{self, Command, Container, Effect, Host, Outcome, Reply, Store};
use note_core::take::{FieldValue, HostReference};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct ReadoutPatch {
    pub note: String,
    pub bpm: Option<f64>,
    pub key: String,
    pub sound: String,
}
#[derive(Clone, Debug, Default)]
pub struct SessionPatch {
    pub readout: Option<ReadoutPatch>,
    pub input_ready: Option<bool>,
    pub loading: Option<bool>,
    pub played: Option<bool>,
    pub record_status: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct SessionSnapshot {
    pub readout: ReadoutPatch,
    pub input_ready: bool,
    pub loading: bool,
    pub played: bool,
    pub record_status: String,
}
#[derive(Clone, Debug)]
pub struct StoreHostError(pub String);
impl fmt::Display for StoreHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for StoreHostError {}

type Fields = Vec<(String, FieldValue)>;
struct Object {
    fields: Fields,
    array: bool,
}
#[derive(Default)]
struct Arena {
    next: u32,
    objects: BTreeMap<u32, Object>,
}
impl Arena {
    fn object(&mut self, fields: Fields) -> FieldValue {
        self.allocate(fields, false)
    }
    fn array(&mut self, values: Vec<FieldValue>) -> FieldValue {
        let len = values.len();
        let mut fields: Fields = values
            .into_iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect();
        fields.push(("length".into(), FieldValue::Number(len as f64)));
        self.allocate(fields, true)
    }
    fn allocate(&mut self, fields: Fields, array: bool) -> FieldValue {
        self.next = self
            .next
            .checked_add(1)
            .expect("native store object IDs exhausted");
        self.objects.insert(self.next, Object { fields, array });
        FieldValue::Reference(HostReference {
            id: self.next,
            truthy: true,
        })
    }
    fn id(value: &FieldValue) -> Option<u32> {
        match value {
            FieldValue::Reference(r) => Some(r.id),
            _ => None,
        }
    }
    fn get(&self, value: &FieldValue, key: &str) -> FieldValue {
        Self::id(value)
            .and_then(|id| self.objects.get(&id))
            .and_then(|object| object.fields.iter().find(|(name, _)| name == key))
            .map_or(FieldValue::Undefined, |(_, value)| value.clone())
    }
    fn has(&self, value: &FieldValue, key: &str) -> bool {
        Self::id(value)
            .and_then(|id| self.objects.get(&id))
            .is_some_and(|object| object.fields.iter().any(|(name, _)| name == key))
    }
    fn keys(&self, value: &FieldValue) -> Vec<String> {
        Self::id(value)
            .and_then(|id| self.objects.get(&id))
            .map_or_else(Vec::new, |object| {
                object
                    .fields
                    .iter()
                    .filter(|(key, _)| !object.array || key != "length")
                    .map(|(key, _)| key.clone())
                    .collect()
            })
    }
    fn fields(&self, value: &FieldValue) -> Fields {
        Self::id(value)
            .and_then(|id| self.objects.get(&id))
            .map_or_else(Vec::new, |object| object.fields.clone())
    }
    fn assign(&mut self, target: &FieldValue, source: &FieldValue) {
        let fields = self.fields(source);
        let id = Self::id(target).expect("native store assignment target");
        let target = &mut self
            .objects
            .get_mut(&id)
            .expect("native store target exists")
            .fields;
        for (key, value) in fields {
            if let Some((_, existing)) = target.iter_mut().find(|(name, _)| *name == key) {
                *existing = value;
            } else {
                target.push((key, value));
            }
        }
    }
    fn collect(&mut self, roots: impl IntoIterator<Item = FieldValue>) {
        fn visit(
            value: &FieldValue,
            objects: &BTreeMap<u32, Object>,
            reachable: &mut BTreeSet<u32>,
        ) {
            match value {
                FieldValue::Reference(r) => {
                    if reachable.insert(r.id) {
                        if let Some(object) = objects.get(&r.id) {
                            for (_, value) in &object.fields {
                                visit(value, objects, reachable);
                            }
                        }
                    }
                }
                FieldValue::Object(fields) => {
                    for (_, value) in fields {
                        visit(value, objects, reachable);
                    }
                }
                FieldValue::List(values) => {
                    for value in values {
                        visit(value, objects, reachable);
                    }
                }
                _ => {}
            }
        }
        let mut reachable = BTreeSet::new();
        for value in roots {
            visit(&value, &self.objects, &mut reachable);
        }
        self.objects.retain(|id, _| reachable.contains(id));
    }
}
struct Subscription {
    paths: FieldValue,
    since: f64,
}
struct NativeObjects {
    arena: Arena,
    settings: FieldValue,
    session: FieldValue,
    state: FieldValue,
    subscribers: BTreeMap<u32, Subscription>,
    tasks: VecDeque<()>,
    notifications: Vec<SessionSnapshot>,
}
impl NativeObjects {
    fn new() -> Self {
        let mut arena = Arena::default();
        let initial = store::initial_session();
        let readout = arena.object(vec![
            ("note".into(), text(&initial.readout.note)),
            ("bpm".into(), number(initial.readout.bpm)),
            ("key".into(), text(&initial.readout.key)),
            ("sound".into(), text(&initial.readout.sound)),
        ]);
        let recording = arena.object(vec![
            ("state".into(), text(initial.recording.state)),
            (
                "mode".into(),
                optional_text(initial.recording.mode.as_deref()),
            ),
        ]);
        let midi = arena.object(vec![
            ("status".into(), text(&initial.midi.status)),
            (
                "device".into(),
                optional_text(initial.midi.device.as_deref()),
            ),
        ]);
        let settings = arena.object(vec![]);
        let session = arena.object(vec![
            ("scene".into(), optional_text(initial.scene.as_deref())),
            ("look".into(), optional_text(initial.look.as_deref())),
            ("readout".into(), readout),
            ("muted".into(), FieldValue::Bool(initial.muted)),
            ("metronomeOn".into(), FieldValue::Bool(initial.metronome_on)),
            ("recording".into(), recording),
            ("midi".into(), midi),
            ("panel".into(), optional_text(initial.panel.as_deref())),
            ("inputReady".into(), FieldValue::Bool(initial.input_ready)),
            ("loading".into(), FieldValue::Bool(initial.loading)),
            ("played".into(), FieldValue::Bool(initial.played)),
            ("recordStatus".into(), text(&initial.record_status)),
        ]);
        let state = arena.object(vec![
            ("settings".into(), settings.clone()),
            ("session".into(), session.clone()),
        ]);
        Self {
            arena,
            settings,
            session,
            state,
            subscribers: BTreeMap::new(),
            tasks: VecDeque::new(),
            notifications: vec![],
        }
    }
    fn refresh_state(&mut self) {
        self.state = self.arena.object(vec![
            ("settings".into(), self.settings.clone()),
            ("session".into(), self.session.clone()),
        ]);
    }
    fn patch(&mut self, patch: SessionPatch) -> FieldValue {
        let mut fields = Vec::new();
        if let Some(readout) = patch.readout {
            let value = self.arena.object(vec![
                ("note".into(), text(&readout.note)),
                ("bpm".into(), number(readout.bpm)),
                ("key".into(), text(&readout.key)),
                ("sound".into(), text(&readout.sound)),
            ]);
            fields.push(("readout".into(), value));
        }
        for (key, value) in [
            ("inputReady", patch.input_ready),
            ("loading", patch.loading),
            ("played", patch.played),
        ] {
            if let Some(value) = value {
                fields.push((key.into(), FieldValue::Bool(value)));
            }
        }
        if let Some(value) = patch.record_status {
            fields.push(("recordStatus".into(), text(&value)));
        }
        self.arena.object(fields)
    }
    fn snapshot(&self) -> SessionSnapshot {
        let field = |key| self.arena.get(&self.session, key);
        let readout = field("readout");
        let bpm = match self.arena.get(&readout, "bpm") {
            FieldValue::Number(v) => Some(v),
            _ => None,
        };
        SessionSnapshot {
            readout: ReadoutPatch {
                note: read_text(&self.arena.get(&readout, "note")),
                bpm,
                key: read_text(&self.arena.get(&readout, "key")),
                sound: read_text(&self.arena.get(&readout, "sound")),
            },
            input_ready: matches!(field("inputReady"), FieldValue::Bool(true)),
            loading: matches!(field("loading"), FieldValue::Bool(true)),
            played: matches!(field("played"), FieldValue::Bool(true)),
            record_status: read_text(&field("recordStatus")),
        }
    }
    fn collect(&mut self) {
        let roots = [
            self.settings.clone(),
            self.session.clone(),
            self.state.clone(),
        ]
        .into_iter()
        .chain(self.subscribers.values().map(|entry| entry.paths.clone()))
        .collect::<Vec<_>>();
        self.arena.collect(roots);
    }
    fn unsupported(name: &str) -> Reply {
        Reply::Thrown(text(&format!(
            "Unsupported native session host effect: {name}"
        )))
    }
}
impl Host for NativeObjects {
    fn effect(&mut self, effect: Effect) -> Reply {
        match effect {
            Effect::Fetch(container) => Reply::Value(match container {
                Container::Settings => self.settings.clone(),
                Container::Session => self.session.clone(),
                Container::State => self.state.clone(),
            }),
            Effect::Keys(value) => Reply::Keys(self.arena.keys(&value)),
            Effect::Read { object, key } => Reply::Value(self.arena.get(&object, &key)),
            Effect::HasOwn { object, key } => Reply::Bool(self.arena.has(&object, &key)),
            Effect::IsObject(value) => Reply::Bool(
                Arena::id(&value).is_some_and(|id| self.arena.objects.contains_key(&id)),
            ),
            Effect::IsArray(value) => Reply::Bool(
                Arena::id(&value)
                    .and_then(|id| self.arena.objects.get(&id))
                    .is_some_and(|value| value.array),
            ),
            Effect::MergeSession(patch) => {
                let next = self.arena.object(self.arena.fields(&self.session));
                self.arena.assign(&next, &patch);
                self.session = next;
                self.refresh_state();
                Reply::None
            }
            Effect::AssignSettings { target, patch } => {
                self.arena.assign(&target, &patch);
                Reply::None
            }
            Effect::ReplaceSettings(next) => {
                self.settings = next;
                self.refresh_state();
                Reply::None
            }
            Effect::Schedule => {
                self.tasks.push_back(());
                Reply::None
            }
            Effect::PrepareKeys(id) => {
                let paths = self.arena.array(vec![text("session")]);
                self.subscribers
                    .insert(id, Subscription { paths, since: 0.0 });
                Reply::Keys(vec!["session".into()])
            }
            Effect::SetSince { id, version } => {
                if let Some(entry) = self.subscribers.get_mut(&id) {
                    entry.since = version;
                }
                Reply::None
            }
            Effect::CaptureEntry(_) => Reply::None,
            Effect::EntryKind(_) => Reply::Value(text("keys")),
            Effect::EntrySince(id) => Reply::Value(FieldValue::Number(self.subscribers[&id].since)),
            Effect::EntryPaths(id) => Reply::Value(self.subscribers[&id].paths.clone()),
            Effect::PathLength(paths) => Reply::Value(self.arena.get(&paths, "length")),
            Effect::PathHas { paths, index } => {
                Reply::Bool(self.arena.has(&paths, &index.to_string()))
            }
            Effect::PathGet { paths, index } => {
                Reply::Value(self.arena.get(&paths, &index.to_string()))
            }
            Effect::NotifyKeys { .. } => {
                self.notifications.push(self.snapshot());
                Reply::None
            }
            Effect::Remove(id) => {
                self.subscribers.remove(&id);
                Reply::None
            }
            Effect::Persist(_) => {
                Self::unsupported("persistence is not part of this native session host")
            }
            Effect::Fingerprint(_) => {
                Self::unsupported("settings fingerprints are not subscribed by this host")
            }
            Effect::PrepareSelect(_)
            | Effect::Select(_)
            | Effect::Last(_)
            | Effect::Equals { .. }
            | Effect::SetLast { .. }
            | Effect::NotifySelect { .. } => {
                Self::unsupported("selector subscriptions are not exposed by this host")
            }
            Effect::PathStarts { .. } | Effect::PathPrefix { .. } => {
                Self::unsupported("native paths are typed strings")
            }
            Effect::Rethrow(error) => Reply::Thrown(error),
        }
    }
}

pub struct NativeSessionStore {
    store: Store,
    objects: NativeObjects,
    disposed: bool,
}
impl NativeSessionStore {
    pub fn new() -> Result<Self, StoreHostError> {
        let mut host = Self {
            store: Store::new(),
            objects: NativeObjects::new(),
            disposed: false,
        };
        host.execute(Command::SubscribeKeys)?;
        Ok(host)
    }
    fn execute(&mut self, command: Command) -> Result<Outcome, StoreHostError> {
        if self.disposed {
            return Err(StoreHostError(
                "Native session store has been disposed".into(),
            ));
        }
        let result = store::run(&self.store, command, &mut self.objects)
            .map_err(|error| StoreHostError(format!("Native application store: {error:?}")));
        // Commands complete synchronously. Roots retain current objects and
        // subscription metadata; superseded records/patches can now be released.
        self.objects.collect();
        result
    }
    pub fn update(&mut self, patch: SessionPatch) -> Result<(), StoreHostError> {
        if self.disposed {
            return Err(StoreHostError(
                "Native session store has been disposed".into(),
            ));
        }
        let patch = self.objects.patch(patch);
        self.execute(Command::SetSession(patch))?;
        Ok(())
    }
    pub fn snapshot(&self) -> SessionSnapshot {
        self.objects.snapshot()
    }
    /// Execute only tasks requested by shared Store::Schedule, then return the
    /// owned snapshots from its actual subscription notifications.
    pub fn flush_notifications(&mut self) -> Result<Vec<SessionSnapshot>, StoreHostError> {
        if self.disposed {
            return Ok(vec![]);
        }
        while self.objects.tasks.pop_front().is_some() {
            self.execute(Command::Notify)?;
        }
        Ok(std::mem::take(&mut self.objects.notifications))
    }
    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        self.store.dispose();
        self.objects.tasks.clear();
        self.objects.notifications.clear();
        self.objects.subscribers.clear();
        self.objects.arena.objects.clear();
    }
}
impl Drop for NativeSessionStore {
    fn drop(&mut self) {
        self.dispose();
    }
}
fn text(value: &str) -> FieldValue {
    FieldValue::text(value)
}
fn optional_text(value: Option<&str>) -> FieldValue {
    value.map_or(FieldValue::Null, text)
}
fn number(value: Option<f64>) -> FieldValue {
    value.map_or(FieldValue::Null, FieldValue::Number)
}
fn read_text(value: &FieldValue) -> String {
    if let FieldValue::Text(units) = value {
        String::from_utf16_lossy(units)
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn readout(note: &str) -> ReadoutPatch {
        ReadoutPatch {
            note: note.into(),
            bpm: Some(100.0),
            key: "C".into(),
            sound: "Glass".into(),
        }
    }
    #[test]
    fn snapshots_are_owned_and_sendable() {
        fn assert_send<T: Send>() {}
        assert_send::<SessionSnapshot>();
        let mut host = NativeSessionStore::new().unwrap();
        let initial = host.snapshot();
        assert!(!initial.input_ready);
        host.update(SessionPatch {
            input_ready: Some(true),
            readout: Some(readout("C4")),
            ..SessionPatch::default()
        })
        .unwrap();
        let latest = host.snapshot();
        assert!(latest.input_ready);
        assert_eq!(latest.readout.note, "C4");
        assert_eq!(initial.readout.note, "");
    }
    #[test]
    fn shared_store_batches_updates_into_one_subscription_snapshot() {
        let mut host = NativeSessionStore::new().unwrap();
        host.update(SessionPatch {
            loading: Some(true),
            ..SessionPatch::default()
        })
        .unwrap();
        host.update(SessionPatch {
            played: Some(true),
            ..SessionPatch::default()
        })
        .unwrap();
        assert_eq!(host.objects.tasks.len(), 1);
        assert!(host.objects.notifications.is_empty());
        let events = host.flush_notifications().unwrap();
        assert_eq!(events.len(), 1);
        assert!(events[0].loading && events[0].played);
        assert!(host.flush_notifications().unwrap().is_empty());
    }
    #[test]
    fn shared_shallow_comparison_suppresses_equal_fresh_readouts() {
        let mut host = NativeSessionStore::new().unwrap();
        host.update(SessionPatch {
            readout: Some(readout("C4")),
            ..SessionPatch::default()
        })
        .unwrap();
        assert_eq!(host.flush_notifications().unwrap().len(), 1);
        let current = host.objects.session.clone();
        host.update(SessionPatch {
            readout: Some(readout("C4")),
            ..SessionPatch::default()
        })
        .unwrap();
        assert_eq!(host.objects.session, current);
        assert!(host.objects.tasks.is_empty());
        assert!(host.flush_notifications().unwrap().is_empty());
    }
    #[test]
    fn repeated_native_updates_release_superseded_records() {
        let mut host = NativeSessionStore::new().unwrap();
        for index in 0..500 {
            host.update(SessionPatch {
                readout: Some(readout(&format!("note-{index}"))),
                ..SessionPatch::default()
            })
            .unwrap();
            host.flush_notifications().unwrap();
            assert!(
                host.objects.arena.objects.len() <= 12,
                "old records retained"
            );
        }
        assert_eq!(host.snapshot().readout.note, "note-499");
    }
    #[test]
    fn dispose_clears_pending_tasks_and_native_record_ownership() {
        let mut host = NativeSessionStore::new().unwrap();
        host.update(SessionPatch {
            record_status: Some("device stopped".into()),
            ..SessionPatch::default()
        })
        .unwrap();
        host.dispose();
        host.dispose();
        assert!(host.flush_notifications().unwrap().is_empty());
        assert!(host.objects.arena.objects.is_empty());
        assert!(host
            .update(SessionPatch::default())
            .unwrap_err()
            .0
            .contains("disposed"));
    }
}
