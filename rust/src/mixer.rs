//! Shared mixer shape, normalization and application change ordering. Audio nodes,
//! persistence, UI events and the browser settings object's identity are host effects.
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

pub const RAMP: f64 = 0.007;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Key {
    Level,
    Pan,
    Low,
    Mid,
    High,
    /// How much of the song's room the track takes, 0…1 (a track's strip
    /// only). Not in [`KEYS`]: it is kept, read and sent beside them.
    Reverb,
    /// The low cut's corner in Hz; 0: off. Not in [`KEYS`] either.
    LowCut,
}
/// A strip's fader, pan and EQ: what goes to the renderer's strip and what
/// every saved strip has. The room amount ([`Key::Reverb`]) and the low cut
/// ([`Key::LowCut`]) are apart.
pub const KEYS: [Key; 5] = [Key::Level, Key::Pan, Key::Low, Key::Mid, Key::High];
impl Key {
    pub fn range(self) -> (f64, f64) {
        match self {
            Self::Level => (-60.0, 6.0),
            Self::Pan => (-1.0, 1.0),
            Self::Reverb => (0.0, 1.0),
            Self::LowCut => (0.0, LOW_CUT.1),
            _ => (-12.0, 12.0),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Level => "level",
            Self::Pan => "pan",
            Self::Low => "low",
            Self::Mid => "mid",
            Self::High => "high",
            Self::Reverb => "reverb",
            Self::LowCut => "lowCut",
        }
    }
}
/// The corners a low cut takes (Hz; `note_dsp::strip::LOW_CUT`).
pub const LOW_CUT: (f64, f64) = (20.0, 400.0);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub kind: &'static str,
    pub frequency: f64,
    pub q: Option<f64>,
}
pub const BANDS: [Band; 3] = [
    Band {
        kind: "lowshelf",
        frequency: 120.0,
        q: None,
    },
    Band {
        kind: "peaking",
        frequency: 1000.0,
        q: Some(0.8),
    },
    Band {
        kind: "highshelf",
        frequency: 6000.0,
        q: None,
    },
];
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strip {
    pub level: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pan: Option<f64>,
    pub low: f64,
    pub mid: f64,
    pub high: f64,
    /// The track's amount of the song's room, 0…1. `None`: not yet the
    /// track's own (the master, and a track before its host has settled
    /// it): the room of the instrument being played.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<f64>,
    /// The amount was set by hand on the track: it also sends a track whose
    /// instrument brings its own room into the song's.
    #[serde(default, rename = "reverbAdded", skip_serializing_if = "std::ops::Not::not")]
    pub reverb_added: bool,
    /// The low cut's corner in Hz; 0: off, as every song saved before it.
    #[serde(default, rename = "lowCut", skip_serializing_if = "is_off")]
    pub low_cut: f64,
}
fn is_off(hz: &f64) -> bool {
    *hz == 0.0
}
impl Strip {
    pub fn defaults(master: bool) -> Self {
        Self {
            level: 0.0,
            pan: if master { None } else { Some(0.0) },
            low: 0.0,
            mid: 0.0,
            high: 0.0,
            reverb: None,
            reverb_added: false,
            low_cut: 0.0,
        }
    }
    /// What the track sends into the song's room: from a bus that takes the
    /// room, and from one with an environment of its own. `None`: not yet
    /// the track's own.
    pub fn room_send(&self) -> Option<(f64, f64)> {
        self.reverb
            .map(|r| (r, if self.reverb_added { r } else { 0.0 }))
    }
    pub fn apply(&mut self, key: Key, value: Option<f64>) {
        let Some(value) = value.filter(|v| !v.is_nan()) else {
            return;
        };
        let (low, high) = key.range();
        // Comparisons retain -0 exactly, unlike some platform min/max intrinsics.
        let value = if value < low {
            low
        } else if value > high {
            high
        } else {
            value
        };
        match key {
            Key::Level => self.level = value,
            Key::Pan => {
                if let Some(pan) = self.pan.as_mut() {
                    *pan = value;
                }
            }
            Key::Low => self.low = value,
            Key::Mid => self.mid = value,
            Key::High => self.high = value,
            // The master has no send (it has no pan either).
            Key::Reverb => {
                if self.pan.is_some() {
                    self.reverb = Some(value);
                    self.reverb_added = true;
                }
            }
            // Under the lowest corner it is off.
            Key::LowCut => self.low_cut = if value < LOW_CUT.0 { 0.0 } else { value },
        }
    }
    pub fn value(&self, key: Key) -> Option<f64> {
        match key {
            Key::Level => Some(self.level),
            Key::Pan => self.pan,
            Key::Low => Some(self.low),
            Key::Mid => Some(self.mid),
            Key::High => Some(self.high),
            Key::Reverb => self.reverb,
            Key::LowCut => Some(self.low_cut),
        }
    }
}
/// A track's strip at its defaults (a track place that takes a new track's:
/// `song_control::TrackPlaces`).
impl Default for Strip {
    fn default() -> Self {
        Self::defaults(false)
    }
}
/// An omitted patch field leaves its previous value unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Patch {
    pub level: Option<f64>,
    pub pan: Option<f64>,
    pub low: Option<f64>,
    pub mid: Option<f64>,
    pub high: Option<f64>,
}
impl Patch {
    pub fn value(&self, key: Key) -> Option<f64> {
        match key {
            Key::Level => self.level,
            Key::Pan => self.pan,
            Key::Low => self.low,
            Key::Mid => self.mid,
            Key::High => self.high,
            // A patch is the fader, pan and EQ.
            Key::Reverb | Key::LowCut => None,
        }
    }
}
impl From<Strip> for Patch {
    fn from(strip: Strip) -> Self {
        Self {
            level: Some(strip.level),
            pan: strip.pan,
            low: Some(strip.low),
            mid: Some(strip.mid),
            high: Some(strip.high),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Shape {
    pub tracks: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Channel {
    Track(u32),
    Backing,
}
impl Shape {
    pub fn new(tracks: u32) -> Self {
        Self {
            tracks: tracks.max(1),
        }
    }
    pub fn strip(&self, channel: &str) -> Option<usize> {
        if channel == "master" {
            return Some(self.tracks as usize);
        }
        let track = channel.strip_prefix("track")?.parse::<u32>().ok()?;
        (track < self.tracks && channel == format!("track{track}")).then_some(track as usize)
    }
    pub fn name(&self, index: u32) -> String {
        if index == self.tracks {
            "master".into()
        } else {
            format!("track{index}")
        }
    }
    pub fn strips(&self) -> Vec<String> {
        (0..=self.tracks).map(|t| self.name(t)).collect()
    }
    pub fn channels(&self) -> Vec<String> {
        let mut channels = (0..self.tracks).map(|t| self.name(t)).collect::<Vec<_>>();
        channels.push("backing".into());
        channels
    }
    pub fn values(
        &self,
        channel: &str,
        patch: Option<&Patch>,
        base: Option<&Patch>,
    ) -> Result<Strip, Failure> {
        self.strip(channel)
            .ok_or_else(|| Failure::UnknownChannel(channel.into()))?;
        let mut out = Strip::defaults(channel == "master");
        for from in [base, patch].into_iter().flatten() {
            for key in KEYS {
                out.apply(key, from.value(key));
            }
        }
        Ok(out)
    }
    pub fn channel_for(&self, kind: &str, track: Option<f64>, armed: Option<f64>) -> Channel {
        if kind == "demo" {
            return Channel::Backing;
        }
        let t = if kind == "loop" { track } else { armed }.unwrap_or(f64::NAN);
        Channel::Track(
            if t.is_finite() && t.fract() == 0.0 && t > 0.0 && t < (self.tracks as f64) {
                t as u32
            } else {
                0
            },
        )
    }
}
pub fn gain(db: f64) -> f64 {
    if db <= Key::Level.range().0 {
        0.0
    } else {
        10.0_f64.powf(db / 20.0)
    }
}
/// A native application can own this typed store directly. Browser compatibility
/// operations below instead borrow the existing settings object's values.
#[derive(Clone, Debug, PartialEq)]
pub struct MixerState {
    shape: Shape,
    strips: Vec<Strip>,
}
impl MixerState {
    /// A detached description; changing it cannot invalidate the stored strips.
    pub fn shape(&self) -> Shape {
        self.shape
    }
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            strips: (0..=shape.tracks)
                .map(|t| Strip::defaults(t == shape.tracks))
                .collect(),
        }
    }
    pub fn get(&self, channel: &str) -> Result<Strip, Failure> {
        self.shape
            .strip(channel)
            .map(|i| self.strips[i])
            .ok_or_else(|| Failure::UnknownChannel(channel.into()))
    }
    pub fn strips(&self) -> &[Strip] {
        &self.strips
    }
    /// Strip `index` takes `strip`'s values (a track moved to its place).
    pub fn set_strip(&mut self, index: usize, strip: Strip) {
        if let Some(s) = self.strips.get_mut(index) {
            *s = strip;
        }
    }
    /// Apply the browser's numeric-field normalization to an ordinary native
    /// settings object. Missing/invalid fields use flat defaults, not old state.
    pub fn load_json(&mut self, value: &serde_json::Value) {
        for (index, strip) in self.strips.iter_mut().enumerate() {
            *strip = Strip::defaults(index == self.shape.tracks as usize);
            let name = self.shape.name(index as u32);
            for key in KEYS {
                strip.apply(
                    key,
                    value
                        .get(&name)
                        .and_then(|s| s.get(key.name()))
                        .and_then(|v| v.as_f64()),
                );
            }
            if let Some(stored) = value.get(&name).filter(|_| strip.pan.is_some()) {
                strip.reverb = stored["reverb"].as_f64().filter(|r| (0.0..=1.0).contains(r));
                strip.reverb_added = strip.reverb.is_some() && stored["reverbAdded"] == true;
            }
            if let Some(hz) = value.get(&name).and_then(|s| s["lowCut"].as_f64()) {
                if (LOW_CUT.0..=LOW_CUT.1).contains(&hz) {
                    strip.low_cut = hz;
                }
            }
        }
    }
    /// Update represented controls while retaining another host's channels and
    /// future fields. The existing settings key and strip schema stay intact.
    pub fn merge_json(&self, mut value: serde_json::Value) -> serde_json::Value {
        if !value.is_object() {
            value = serde_json::json!({});
        }
        for (index, strip) in self.strips.iter().enumerate() {
            let name = self.shape.name(index as u32);
            if !value[&name].is_object() {
                value[&name] = serde_json::json!({});
            }
            for key in KEYS {
                if let Some(amount) = strip.value(key) {
                    value[&name][key.name()] = serde_json::json!(amount);
                }
            }
            if let Some(amount) = strip.reverb {
                value[&name]["reverb"] = serde_json::json!(amount);
                value[&name]["reverbAdded"] = serde_json::json!(strip.reverb_added);
            } else if let Some(stored) = value[&name].as_object_mut() {
                stored.remove("reverb");
                stored.remove("reverbAdded");
            }
            if strip.low_cut > 0.0 {
                value[&name]["lowCut"] = serde_json::json!(strip.low_cut);
            } else if let Some(stored) = value[&name].as_object_mut() {
                stored.remove("lowCut");
            }
        }
        value
    }
    pub fn set(&mut self, channel: &str, patch: &Patch) -> Result<Strip, Failure> {
        let index = self
            .shape
            .strip(channel)
            .ok_or_else(|| Failure::UnknownChannel(channel.into()))?;
        let mut values =
            self.shape
                .values(channel, Some(patch), Some(&Patch::from(self.strips[index])))?;
        values.reverb = self.strips[index].reverb;
        values.reverb_added = self.strips[index].reverb_added;
        values.low_cut = self.strips[index].low_cut;
        self.strips[index] = values;
        Ok(values)
    }
    /// Keep a [`StripChange`] (the host's renderer took it).
    pub fn keep(&mut self, change: &StripChange) -> Result<Strip, Failure> {
        self.set(&change.name, &Patch::from(change.next))?;
        self.strips[change.strip] = change.next;
        Ok(change.next)
    }
    /// Track `track`'s room amount: its instrument's (`added`: false) or one
    /// set by hand on the track. `None`: not the track's own yet. Returns
    /// whether it changed.
    pub fn set_room(&mut self, track: usize, reverb: Option<f64>, added: bool) -> bool {
        if track >= self.shape.tracks as usize {
            return false;
        }
        let strip = &mut self.strips[track];
        let next = reverb.map(|r| if r.is_nan() { 0.0 } else { r.clamp(0.0, 1.0) });
        let added = added && next.is_some();
        let changed = strip.reverb != next || strip.reverb_added != added;
        strip.reverb = next;
        strip.reverb_added = added;
        changed
    }
    pub fn reset(&mut self, channel: Option<&str>) -> Result<(), Failure> {
        if let Some(channel) = channel {
            let index = self
                .shape
                .strip(channel)
                .ok_or_else(|| Failure::UnknownChannel(channel.into()))?;
            self.strips[index] = Strip::defaults(channel == "master");
        } else {
            for (index, strip) in self.strips.iter_mut().enumerate() {
                *strip = Strip::defaults(index == self.shape.tracks as usize);
            }
        }
        Ok(())
    }
}
/// One control of one strip, as a host's mixer takes it (the Mixer's
/// knobs and faders: the page's `mixer` message): what changes, for the host
/// to send its renderer and then keep ([`MixerState::keep`]). Both hosts'
/// one rule (the desktop host's `set_mixer`, the web control's `mixer`).
#[derive(Clone, Debug, PartialEq)]
pub struct StripChange {
    /// The strip (a track, or the master after the tracks).
    pub strip: usize,
    pub key: Key,
    /// The value now kept (dB, or pan −1…1), clamped to the key's range.
    pub value: f64,
    /// The strip's channel name and its values after the change.
    pub name: String,
    pub next: Strip,
}
/// Why a strip control was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum StripRefusal {
    /// No such strip, not a number, or the master's pan (it has none).
    Invalid,
    Mixer(Failure),
}
/// Strip `strip`'s `key` set to `amount` in `state`: refused (no such
/// strip, NaN, the master's pan), unchanged (`None`: the value it has, or
/// clamped to it), or the change to make.
pub fn strip_change(
    state: &MixerState,
    strip: usize,
    key: Key,
    amount: f64,
) -> Result<Option<StripChange>, StripRefusal> {
    let tracks = state.shape().tracks as usize;
    if strip > tracks || amount.is_nan() || (strip == tracks && matches!(key, Key::Pan | Key::Reverb)) {
        return Err(StripRefusal::Invalid);
    }
    let name = state.shape().name(strip as u32);
    let before = state.get(&name).map_err(StripRefusal::Mixer)?;
    let mut next = before;
    next.apply(key, Some(amount));
    if next == before {
        return Ok(None);
    }
    Ok(Some(StripChange {
        strip,
        key,
        value: next.value(key).unwrap(),
        name,
        next,
    }))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ValueRef(pub u32);
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Defaults(String),
    Values {
        shape: Shape,
        channel: String,
        patch: ValueRef,
        base: ValueRef,
    },
    Normalize {
        shape: Shape,
        mixer: ValueRef,
    },
    Get(String),
    Set {
        channel: String,
        patch: ValueRef,
    },
    Reset(Option<String>),
    Publish(Option<String>),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    Object(ValueRef),
    Number {
        object: ValueRef,
        key: Key,
    },
    Property {
        object: ValueRef,
        channel: String,
    },
    CaptureValues,
    CaptureEmit,
    CaptureSet,
    Stored(String),
    Get(String),
    Values {
        channel: String,
        patch: ValueRef,
        base: ValueRef,
    },
    CaptureSettings,
    NormalizeSettings,
    Store {
        channel: String,
        values: ValueRef,
    },
    Save,
    Engine {
        channel: String,
        values: ValueRef,
    },
    Publish(String),
    Set {
        channel: String,
        patch: ValueRef,
    },
    Defaults(String),
    Channels,
    Emit {
        channel: String,
        values: ValueRef,
    },
}
mod float {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Bool(bool),
    Ignore,
    Number(#[serde(with = "float")] f64),
    Value(ValueRef),
    Channels(Vec<String>),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Strip(Strip),
    Normalized(Vec<(String, Strip)>),
    Value(ValueRef),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    UnknownChannel(String),
    InvalidReply,
    Disposed,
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
    disposed: Rc<Cell<bool>>,
    complete: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if self.disposed.get() {
            self.complete = true;
            return Advance::Failed(Failure::Disposed);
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
#[derive(Clone, Default)]
pub struct Controller {
    disposed: Rc<Cell<bool>>,
}
impl Controller {
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            mailbox: mailbox.clone(),
        };
        Operation {
            future: Box::pin(async move { worker.execute(command).await }),
            mailbox,
            disposed: self.disposed.clone(),
            complete: false,
        }
    }
    pub fn dispose(&self) {
        self.disposed.set(true);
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
    async fn reference(&self, effect: Effect) -> Result<ValueRef, Failure> {
        match self.ask(effect).await {
            Reply::Value(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn values(
        &self,
        shape: Shape,
        channel: &str,
        patch: ValueRef,
        base: ValueRef,
    ) -> Result<Strip, Failure> {
        shape
            .strip(channel)
            .ok_or_else(|| Failure::UnknownChannel(channel.into()))?;
        let mut out = Strip::defaults(channel == "master");
        for from in [base, patch] {
            let object = match self.ask(Effect::Object(from)).await {
                Reply::Bool(v) => v,
                _ => return Err(Failure::InvalidReply),
            };
            if !object {
                continue;
            }
            for key in KEYS {
                if key == Key::Pan && out.pan.is_none() {
                    continue;
                }
                match self.ask(Effect::Number { object: from, key }).await {
                    Reply::Number(value) => out.apply(key, Some(value)),
                    Reply::Ignore => {}
                    _ => return Err(Failure::InvalidReply),
                }
            }
        }
        Ok(out)
    }
    async fn get(&self, channel: String) -> Result<ValueRef, Failure> {
        self.unit(Effect::CaptureValues).await?;
        let patch = self.reference(Effect::Stored(channel.clone())).await?;
        self.reference(Effect::Values {
            channel,
            patch,
            base: ValueRef(0),
        })
        .await
    }
    async fn channels(&self, channel: Option<String>) -> Result<Vec<String>, Failure> {
        if let Some(channel) = channel.filter(|c| !c.is_empty()) {
            Ok(vec![channel])
        } else {
            match self.ask(Effect::Channels).await {
                Reply::Channels(v) => Ok(v),
                _ => Err(Failure::InvalidReply),
            }
        }
    }
    async fn execute(self, command: Command) -> Result<Outcome, Failure> {
        match command {
            Command::Defaults(channel) => Ok(Outcome::Strip(Strip::defaults(channel == "master"))),
            Command::Values {
                shape,
                channel,
                patch,
                base,
            } => self
                .values(shape, &channel, patch, base)
                .await
                .map(Outcome::Strip),
            Command::Normalize { shape, mixer } => {
                let mut out = Vec::new();
                for i in 0..=shape.tracks {
                    let channel = shape.name(i);
                    let patch = self
                        .reference(Effect::Property {
                            object: mixer,
                            channel: channel.clone(),
                        })
                        .await?;
                    let values = self.values(shape, &channel, patch, ValueRef(0)).await?;
                    out.push((channel, values));
                }
                Ok(Outcome::Normalized(out))
            }
            Command::Get(channel) => self.get(channel).await.map(Outcome::Value),
            Command::Set { channel, patch } => {
                self.unit(Effect::CaptureValues).await?;
                let base = self.reference(Effect::Get(channel.clone())).await?;
                let values = self
                    .reference(Effect::Values {
                        channel: channel.clone(),
                        patch,
                        base,
                    })
                    .await?;
                self.unit(Effect::CaptureSettings).await?;
                self.unit(Effect::NormalizeSettings).await?;
                self.unit(Effect::Store {
                    channel: channel.clone(),
                    values,
                })
                .await?;
                self.unit(Effect::Save).await?;
                self.unit(Effect::Engine {
                    channel: channel.clone(),
                    values,
                })
                .await?;
                self.unit(Effect::Publish(channel.clone())).await?;
                self.reference(Effect::Get(channel))
                    .await
                    .map(Outcome::Value)
            }
            Command::Reset(channel) => {
                for channel in self.channels(channel).await? {
                    self.unit(Effect::CaptureSet).await?;
                    let patch = self.reference(Effect::Defaults(channel.clone())).await?;
                    self.unit(Effect::Set { channel, patch }).await?;
                }
                Ok(Outcome::None)
            }
            Command::Publish(channel) => {
                for channel in self.channels(channel).await? {
                    self.unit(Effect::CaptureEmit).await?;
                    let values = self.reference(Effect::Get(channel.clone())).await?;
                    self.unit(Effect::Emit { channel, values }).await?;
                }
                Ok(Outcome::None)
            }
        }
    }
}
#[derive(Default)]
struct Buffer {
    owner: u32,
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    controllers: BTreeMap<u32, Controller>,
    buffers: BTreeMap<u32, Buffer>,
    pure: Controller,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next = self.next.checked_add(1).expect("mixer handles exhausted");
        self.next
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[derive(Deserialize)]
struct Request {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_mixer_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_mixer_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        r.controllers.insert(id, Controller::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_mixer_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(c) = r.controllers.remove(&id) {
            c.dispose();
        }
        r.buffers.retain(|_, b| b.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_mixer_request(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if owner != 0 && !r.controllers.contains_key(&owner) {
            return 0;
        }
        let id = r.id();
        r.buffers.insert(
            id,
            Buffer {
                owner,
                ..Buffer::default()
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_mixer_input(id: u32, len: u32) -> usize {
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
pub extern "C" fn note_mixer_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut b) = r.buffers.remove(&id) else {
            return 0;
        };
        let status = if let Ok(request) = serde_json::from_slice::<Request>(&b.input) {
            let controller = if b.owner == 0 {
                Some(&r.pure)
            } else {
                r.controllers.get(&b.owner)
            };
            let action = if let Some(controller) = controller {
                if let Some(command) = request.command {
                    b.operation = Some(controller.start(command));
                }
                b.operation.as_mut().map(|op| op.advance(request.reply))
            } else {
                Some(Advance::Failed(Failure::Disposed))
            };
            if let Some(action) = action {
                if let Ok(bytes) = serde_json::to_vec(&action) {
                    b.output = bytes;
                    1
                } else {
                    0
                }
            } else {
                0
            }
        } else {
            0
        };
        r.buffers.insert(id, b);
        status
    })
}
#[no_mangle]
pub extern "C" fn note_mixer_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_mixer_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_mixer_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_mixer_gain(db: f64) -> f64 {
    gain(db)
}
#[no_mangle]
pub extern "C" fn note_mixer_range(key: u32, upper: u32) -> f64 {
    KEYS.get(key as usize).map_or(f64::NAN, |k| {
        let (low, high) = k.range();
        if upper == 0 {
            low
        } else {
            high
        }
    })
}
#[no_mangle]
pub extern "C" fn note_mixer_band(band: u32, field: u32) -> f64 {
    BANDS.get(band as usize).map_or(f64::NAN, |b| match field {
        0 => b.frequency,
        1 => b.q.unwrap_or(f64::NAN),
        2 => match b.kind {
            "lowshelf" => 0.0,
            "peaking" => 1.0,
            "highshelf" => 2.0,
            _ => f64::NAN,
        },
        _ => f64::NAN,
    })
}
#[no_mangle]
pub extern "C" fn note_mixer_ramp() -> f64 {
    RAMP
}
#[no_mangle]
pub extern "C" fn note_mixer_route(
    tracks: u32,
    kind: u32,
    track: f64,
    track_number: u32,
    armed: f64,
    armed_number: u32,
) -> f64 {
    match Shape::new(tracks).channel_for(
        match kind {
            1 => "loop",
            2 => "demo",
            _ => "player",
        },
        (track_number != 0).then_some(track),
        (armed_number != 0).then_some(armed),
    ) {
        Channel::Backing => -1.0,
        Channel::Track(t) => t as f64,
    }
}
#[no_mangle]
pub extern "C" fn note_mixer_live_states() -> usize {
    REGISTRY.with(|r| r.borrow().controllers.len())
}
#[no_mangle]
pub extern "C" fn note_mixer_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_settings_normalize_controls_and_keep_other_host_fields() {
        let saved = serde_json::json!({"track0":{"level":99,"pan":-3,"low":-22,"mid":"4","high":3,"future":"keep"},
            "master":{"level":-99,"pan":0.4,"mid":6},"track7":{"level":-9}});
        let mut state = MixerState::new(Shape::new(2));
        state.load_json(&saved);
        assert_eq!(
            state.get("track0").unwrap(),
            Strip {
                level: 6.0,
                pan: Some(-1.0),
                low: -12.0,
                mid: 0.0,
                high: 3.0,
                ..Strip::defaults(false)
            }
        );
        assert_eq!(state.get("track1").unwrap(), Strip::defaults(false));
        assert_eq!(state.get("master").unwrap().level, -60.0);
        assert_eq!(state.get("master").unwrap().pan, None);
        let merged = state.merge_json(saved.clone());
        assert_eq!(merged["track0"]["future"], saved["track0"]["future"]);
        assert_eq!(merged["track7"], saved["track7"]);
        state.load_json(&serde_json::Value::Null);
        assert!(state.strips().iter().all(|s| s.level == 0.0));
    }
    #[test]
    fn typed_store_clamps_partial_patches_and_preserves_signed_zero() {
        let mut state = MixerState::new(Shape::new(3));
        let v = state
            .set(
                "track1",
                &Patch {
                    level: Some(99.0),
                    pan: Some(-2.0),
                    low: Some(f64::NEG_INFINITY),
                    mid: Some(-0.0),
                    ..Patch::default()
                },
            )
            .unwrap();
        assert_eq!(v.level, 6.0);
        assert_eq!(v.pan, Some(-1.0));
        assert_eq!(v.low, -12.0);
        assert!(v.mid.is_sign_negative());
        let v = state
            .set(
                "track1",
                &Patch {
                    level: Some(f64::NAN),
                    high: Some(4.0),
                    ..Patch::default()
                },
            )
            .unwrap();
        assert_eq!(v.level, 6.0);
        assert_eq!(v.high, 4.0);
        assert_eq!(v.low, -12.0);
        assert!(state.set("track3", &Patch::default()).is_err());
        assert!(state.set("track01", &Patch::default()).is_err());
        assert_eq!(
            state
                .set(
                    "master",
                    &Patch {
                        pan: Some(0.5),
                        ..Patch::default()
                    }
                )
                .unwrap()
                .pan,
            None
        );
        state.reset(None).unwrap();
        assert_eq!(state.get("track1").unwrap(), Strip::defaults(false));
    }
    #[test]
    fn stored_layout_cannot_be_changed_through_its_public_description() {
        let state = MixerState::new(Shape::new(2));
        let mut description = state.shape();
        description.tracks = 20;
        assert_eq!(description.channels().len(), 21);
        assert_eq!(state.shape().tracks, 2);
        assert_eq!(state.get("master").unwrap(), Strip::defaults(true));
        assert_eq!(state.get("track1").unwrap(), Strip::defaults(false));
        assert!(matches!(
            state.get("track2"),
            Err(Failure::UnknownChannel(_))
        ));
    }

    #[test]
    fn routing_and_gain_are_shared_with_native_audio_hosts() {
        let shape = Shape::new(4);
        for t in [f64::NAN, f64::INFINITY, -1.0, 0.0, 0.5, 4.0] {
            assert_eq!(
                shape.channel_for("loop", Some(t), Some(2.0)),
                Channel::Track(0)
            );
        }
        assert_eq!(
            shape.channel_for("loop", Some(3.0), Some(2.0)),
            Channel::Track(3)
        );
        assert_eq!(
            shape.channel_for("player", None, Some(2.0)),
            Channel::Track(2)
        );
        assert_eq!(shape.channel_for("demo", None, None), Channel::Backing);
        assert_eq!(gain(-60.0), 0.0);
        assert_eq!(gain(f64::NEG_INFINITY), 0.0);
        assert_eq!(gain(0.0), 1.0);
        assert!(gain(f64::NAN).is_nan());
        assert!((gain(6.0) - 1.9952623149688795).abs() < 1e-14);
        assert_eq!(
            shape.strips(),
            vec!["track0", "track1", "track2", "track3", "master"]
        );
        assert_eq!(
            shape.channels(),
            vec!["track0", "track1", "track2", "track3", "backing"]
        );
    }
    #[test]
    fn host_properties_are_read_in_base_then_patch_key_order() {
        let controller = Controller::default();
        let mut op = controller.start(Command::Values {
            shape: Shape::new(2),
            channel: "master".into(),
            base: ValueRef(1),
            patch: ValueRef(2),
        });
        let mut reply = None;
        let mut reads = vec![];
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(Effect::Object(_)) => reply = Some(Reply::Bool(true)),
                Advance::Effect(Effect::Number { object, key }) => {
                    reads.push((object.0, key));
                    reply = Some(if object.0 == 1 {
                        Reply::Number(3.0)
                    } else if key == Key::Level {
                        Reply::Number(-100.0)
                    } else {
                        Reply::Ignore
                    });
                }
                Advance::Complete(Outcome::Strip(v)) => {
                    assert_eq!(v.level, -60.0);
                    assert_eq!(v.pan, None);
                    assert_eq!(v.low, 3.0);
                    break;
                }
                _ => panic!("unexpected shape effect"),
            }
        }
        assert_eq!(
            reads,
            vec![
                (1, Key::Level),
                (1, Key::Low),
                (1, Key::Mid),
                (1, Key::High),
                (2, Key::Level),
                (2, Key::Low),
                (2, Key::Mid),
                (2, Key::High)
            ]
        );
    }
    #[test]
    fn application_change_orders_commit_audio_publish_and_final_read() {
        let controller = Controller::default();
        let mut op = controller.start(Command::Set {
            channel: "track0".into(),
            patch: ValueRef(1),
        });
        let mut reply = None;
        let mut order = vec![];
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(effect) => match effect {
                    Effect::CaptureValues => {
                        order.push("capture");
                        reply = Some(Reply::None);
                    }
                    Effect::Get(_) => {
                        order.push("get");
                        reply = Some(Reply::Value(ValueRef(2)));
                    }
                    Effect::Values { .. } => {
                        order.push("values");
                        reply = Some(Reply::Value(ValueRef(3)));
                    }
                    Effect::CaptureSettings => {
                        order.push("settings");
                        reply = Some(Reply::None);
                    }
                    Effect::NormalizeSettings => {
                        order.push("normalize");
                        reply = Some(Reply::None);
                    }
                    Effect::Store { values, .. } => {
                        assert_eq!(values, ValueRef(3));
                        order.push("store");
                        reply = Some(Reply::None);
                    }
                    Effect::Save => {
                        order.push("save");
                        reply = Some(Reply::None);
                    }
                    Effect::Engine { values, .. } => {
                        assert_eq!(values, ValueRef(3));
                        order.push("engine");
                        reply = Some(Reply::None);
                    }
                    Effect::Publish(_) => {
                        order.push("publish");
                        reply = Some(Reply::None);
                    }
                    _ => panic!("unexpected application effect"),
                },
                Advance::Complete(Outcome::Value(value)) => {
                    assert_eq!(value, ValueRef(2));
                    break;
                }
                _ => panic!("unexpected application result"),
            }
        }
        assert_eq!(
            order,
            vec![
                "capture",
                "get",
                "values",
                "settings",
                "normalize",
                "store",
                "save",
                "engine",
                "publish",
                "get"
            ]
        );
        let mut pending = controller.start(Command::Get("track0".into()));
        assert!(matches!(pending.advance(None), Advance::Effect(_)));
        controller.dispose();
        assert!(matches!(
            pending.advance(Some(Reply::None)),
            Advance::Failed(Failure::Disposed)
        ));
    }
}
