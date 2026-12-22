//! Strip racks on the native host (desktop): each Mixer strip's own chain
//! of effect units (tracks 1–6, the drums, the master), as the song keeps
//! them (`loop_format::SongRacks`, the looper's document and history).
//!
//! - **Edits** ([`Host::rack`]) build the strip's next rack here, check it
//!   (`note_instrument::rack::compile_rack`: at most eight units, the
//!   strip's budget; and every rack together within the session's), and
//!   hand it to the looper (`Command::Rack`): the song changes and the edit
//!   is an undo step (a knob's drag, one gesture, is one step).
//! - **Playing** ([`Host::sync_racks`], every pump and after each edit):
//!   what the song holds is compared with what runs. Only values or on/off
//!   changed: parameter batches (`MixerControl::RackParams`, gliding with
//!   each block's own glide) and switches (`MixerControl::RackEnabled`, a
//!   crossfade; a reverb or echo rings out). Anything else (a unit added,
//!   removed, moved, an option): a new chain is prepared here, settled on
//!   silence, and published (`CommandPort::set_rack`); the old one
//!   crossfades out and rings out its tail. Undo, redo and a song opening
//!   play the same way.
//! - **A track with a rack** plays through its sound slot (its input bus,
//!   its own: `Host::track_plays`), so the rack hears that track alone.
//! - **Saved chains**: the shipped ones and the player's own
//!   (`<library>/chains/<id>.json`, `note.chain/1`).
use super::*;
use note_core::loop_format::{Rack, RackStrip, RackUnit};
use note_core::rack::*;
use note_dsp::mixer::RackPlace;
use note_instrument::rack as format;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

const TRACKS: usize = crate::render::TRACKS as usize;
/// Track 1–6, the drums, the master.
const STRIPS: usize = TRACKS + 2;
/// How long a freshly prepared rack runs on silence before it is published
/// (its tape wanders and modulations leave their rest).
const SETTLE_SECONDS: f64 = 0.25;

fn index(strip: RackStrip) -> Option<usize> {
    match strip {
        RackStrip::Track(t) if t < TRACKS => Some(t),
        RackStrip::Track(_) => None,
        RackStrip::Drums => Some(TRACKS),
        RackStrip::Master => Some(TRACKS + 1),
    }
}
fn strip_of(i: usize) -> RackStrip {
    match i {
        t if t < TRACKS => RackStrip::Track(t),
        t if t == TRACKS => RackStrip::Drums,
        _ => RackStrip::Master,
    }
}
fn place(i: usize) -> RackPlace {
    match strip_of(i) {
        RackStrip::Track(t) => RackPlace::Track(t),
        RackStrip::Drums => RackPlace::Fader,
        RackStrip::Master => RackPlace::Master,
    }
}
fn to_format(u: &RackUnit) -> format::Unit {
    format::Unit {
        kind: u.kind.clone(),
        id: u.id.clone(),
        on: u.on,
        options: u.options.clone(),
        values: u.values.clone(),
    }
}
fn from_format(u: &format::Unit) -> RackUnit {
    RackUnit {
        kind: u.kind.clone(),
        id: u.id.clone(),
        on: u.on,
        options: u.options.clone(),
        values: u.values.clone(),
    }
}
fn display(d: format::Display) -> RackDisplay {
    match d {
        format::Display::Hz => RackDisplay::Hz,
        format::Display::Seconds => RackDisplay::Seconds,
        format::Display::Milliseconds { scale } => RackDisplay::Ms { scale },
        format::Display::Db => RackDisplay::Db,
        format::Display::Ratio => RackDisplay::Ratio,
        format::Display::Percent { from, to } => RackDisplay::Percent { from, to },
        format::Display::Plain { suffix } => RackDisplay::Plain {
            suffix: suffix.into(),
        },
    }
}
/// Whether two racks differ only in values and on/off (the same units, in
/// the same order, with the same options).
fn same_structure(a: &Rack, b: &Rack) -> bool {
    a.units.len() == b.units.len()
        && a.units
            .iter()
            .zip(&b.units)
            .all(|(x, y)| x.kind == y.kind && x.id == y.id && x.options == y.options)
}

/// What runs on one strip.
struct Running {
    rack: Rack,
    compiled: format::CompiledRack,
    layout: u64,
}
pub(super) struct RackHost {
    lane_gains: [f32; STRIPS],
    volume_clock: Option<note_core::looper::VolumeClock>,
    pub(super) audition: bool,
    curves: std::collections::BTreeMap<String, Vec<[f64; 2]>>,
    running: [Option<Running>; STRIPS],
    /// A rack the song holds that was refused for good (its reason in
    /// `notice`; not retried until the song's rack changes). A rack that
    /// only met a full command queue is not here: it stays wanted.
    refused: [Option<Rack>; STRIPS],
    layouts: u64,
    folder: Option<PathBuf>,
    own: Vec<format::ChainDocument>,
    notice: Option<String>,
    revision: u64,
    state: OnceLock<Arc<RackState>>,
    // Costs depend on the catalogue, not on the position of a live knob.
    catalog: OnceLock<(Vec<RackMenuGroup>, Vec<RackChainInfo>)>,
}
impl RackHost {
    pub(super) fn new() -> Self {
        Self {
            lane_gains: [1.; STRIPS],
            volume_clock: None,
            audition: true,
            curves: Default::default(),
            running: Default::default(),
            refused: Default::default(),
            layouts: 0,
            folder: None,
            own: Vec::new(),
            notice: None,
            revision: 1,
            state: OnceLock::new(),
            catalog: OnceLock::new(),
        }
    }
    fn changed(&mut self) {
        self.revision += 1;
        self.state.take();
    }
    fn cost(&self, i: usize) -> u32 {
        self.running[i].as_ref().map_or(0, |r| r.compiled.cost)
    }
    /// Every saved chain: the shipped ones, then the player's.
    fn chains(&self) -> impl Iterator<Item = &format::ChainDocument> {
        format::shipped_chains().iter().chain(self.own.iter())
    }
    /// Read the player's chains from the folder.
    fn read_folder(&mut self) {
        self.catalog.take();
        self.own.clear();
        let Some(dir) = &self.folder else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut names: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        names.sort();
        for path in names {
            let Some(doc) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| format::compile_chain_document(&v).ok())
            else {
                continue;
            };
            let shipped = format::shipped_chains().iter().any(|c| c.id == doc.id);
            if !shipped && !self.own.iter().any(|c| c.id == doc.id) {
                self.own.push(doc);
            }
        }
    }
}

impl Host {
    /// The folder the player's saved chains live in (`<library>/chains`);
    /// read now.
    pub fn set_rack_folder(&mut self, folder: Option<PathBuf>) {
        self.racks.folder = folder;
        self.racks.read_folder();
        self.racks.changed();
    }
    /// The saved chains' folder changed on disk (the library watcher): read
    /// it again. A strip keeps its own copy of the chain it loaded.
    pub fn reread_chains(&mut self) {
        self.racks.read_folder();
        self.racks.changed();
    }
    // This runs on every control pump. Borrow the published rack until an
    // actual edit needs an owned copy for the renderer.
    fn wanted_rack(&self, strip: RackStrip) -> Option<&Rack> {
        self.looping.as_ref()?.publication.as_ref()?.racks.as_ref()?
            .get(strip).filter(|rack| !rack.units.is_empty())
    }
    // Check the document, including edits the renderer has yet to receive.
    pub(super) fn duplicate_rack_fits(&self, track: usize) -> Result<bool> {
        let mut cost = 0;
        for i in 0..STRIPS {
            let strip = strip_of(i);
            if let Some(rack) = self.wanted_rack(strip) {
                let units: Vec<_> = rack.units.iter().map(to_format).collect();
                let compiled = format::compile_rack(&units).map_err(|e| e.to_string())?;
                cost += compiled.cost * if strip == RackStrip::Track(track) { 2 } else { 1 };
            }
        }
        Ok(cost <= format::SESSION_BUDGET)
    }
    pub(super) fn track_racked(&self, track: usize) -> bool {
        self.wanted_rack(RackStrip::Track(track)).is_some()
    }
    /// Whether every strip runs the rack the song holds (or refused it): a
    /// bounce waits for it before its first note.
    pub fn racks_settled(&self) -> bool {
        (0..STRIPS).all(|i| {
            let want = self.played_rack(strip_of(i));
            want.as_deref() == self.racks.running[i].as_ref().map(|r| &r.rack)
                || (want.is_some() && want.as_deref() == self.racks.refused[i].as_ref())
        })
    }
    /// The rack strip `strip` should run: the song's, at the values movement
    /// or a hand holds now.
    fn played_rack(&self, strip: RackStrip) -> Option<std::borrow::Cow<'_, Rack>> {
        let stored = self.wanted_rack(strip)?;
        Some(match strip {
            RackStrip::Track(t) => self.heard_rack(t, stored),
            _ => std::borrow::Cow::Borrowed(stored),
        })
    }
    /// Native playback and offline renders share the looper clock. Never send
    /// automation through set_mixer: a fade must not rewrite a saved fader.
    pub(super) fn sync_volume_lanes(&mut self) -> Result<()> {
        let live = self.looping.as_ref().filter(|l| !l.disposed);
        let curves = live.and_then(|l| l.publication.as_ref()?.racks.as_ref())
            .map(|r| &r.volume).filter(|v| !v.is_empty());
        // Hold the final gain through release tails, including silence at
        // the end of a fade. A deliberate live key at rest can audition.
        let clock = live.filter(|_| curves.is_some())
            .and_then(|l| l.core().volume_clock(self.rate, l.tempo, self.racks.audition));
        if clock.is_some_and(|c| c.beats_per_frame > 0.) {
            self.racks.audition = false;
        }
        if clock != self.racks.volume_clock || (clock.is_some() && curves != Some(&self.racks.curves)) {
            // The renderer interpolates every sample, even when an entire
            // dip falls between two host pumps. Publish only on edits and
            // transport changes. Retry the latest state if the queue fills.
            let program = clock.map(|timing| {
                let note_core::looper::VolumeClock { origin, beats_per_frame, offset, repeat } = timing;
                let mut points = std::array::from_fn(|_| Vec::new());
                for (key, curve) in curves.into_iter().flatten() {
                    let i = match key.as_str() {
                        "master" => TRACKS + 1,
                        "drums" => TRACKS,
                        _ => match key.strip_prefix("track").and_then(|n| n.parse::<usize>().ok()) {
                            Some(t) if t < TRACKS => t,
                            _ => continue,
                        },
                    };
                    points[i] = curve.clone();
                }
                Box::new(note_dsp::mixer::VolumeProgram {
                    origin, beats_per_frame, offset, repeat,
                    glide_beats: beats_per_frame * f64::from(self.rate) * 0.008, points,
                })
            });
            if self.port.commands.volume_program(program) {
                self.racks.volume_clock = clock;
                self.racks.curves = curves.cloned().unwrap_or_default();
            }
        }
        let mut gains = [1.; STRIPS];
        if let Some(l) = self.looping.as_ref().filter(|l| !l.disposed) {
            let (muted, drums) = l.core().mixer_mutes();
            for (gain, off) in gains.iter_mut().zip(muted.into_iter().chain([drums])) {
                if off { *gain = 0.; }
            }
        }
        // One bounded command for the whole mix. On pressure retry the latest
        // position next pump, never queue a backlog or interrupt the session.
        if self.racks.lane_gains != gains && self.send_mixer(crate::render::MixerControl::VolumeLanes(gains)).is_ok() {
            self.racks.lane_gains = gains;
        }
        Ok(())
    }
    /// Play what the song holds (each pump, and after an edit).
    pub(super) fn sync_racks(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        for i in 0..STRIPS {
            let want = self.played_rack(strip_of(i));
            let have = self.racks.running[i].as_ref().map(|r| &r.rack);
            if want.as_deref() == have {
                continue;
            }
            if want.is_some() && want.as_deref() == self.racks.refused[i].as_ref() {
                continue;
            }
            let want = want.map(std::borrow::Cow::into_owned);
            self.racks.refused[i] = None;
            match self.apply_rack(i, want.clone()) {
                Ok(Publish::Sent) => {}
                // Still wanted: the next pump tries again.
                Ok(Publish::Busy) => {}
                Err(e) => {
                    self.racks.notice = Some(e);
                    self.racks.refused[i] = want;
                    self.racks.changed();
                }
            }
        }
        Ok(())
    }
    /// Make strip `i` play `want`: sent, or [`Publish::Busy`] (the command
    /// queue has no room; nothing changed, the next pump tries again), or
    /// an `Err` (refused for good, with its reason).
    fn apply_rack(&mut self, i: usize, want: Option<Rack>) -> Result<Publish> {
        let Some(rack) = want else {
            if self.racks.running[i].is_some() {
                if self.port.commands.room() == 0 {
                    return Ok(Publish::Busy);
                }
                self.publish_rack(i, None, 0)?;
                self.racks.running[i] = None;
                self.racks.changed();
            }
            return Ok(Publish::Sent);
        };
        // Values and switches only: glide there. Every packet is worked out
        // first and the running record moves only once they are all sent
        // so that a busy queue leaves the change wanted, not half-made.
        if let Some(running) = self.racks.running[i].as_ref() {
            if same_structure(&running.rack, &rack) {
                let layout = running.layout;
                let mut moved = Vec::new();
                let mut sets = Vec::new();
                let mut set = note_dsp::chain::ParamSet::default();
                let mut switches = Vec::new();
                for (u, (old, new)) in running.rack.units.iter().zip(&rack.units).enumerate() {
                    let info = &running.compiled.units[u];
                    for (k, p) in info.params.iter().enumerate() {
                        // A value only movement had goes back to the
                        // effect's own when the movement ends.
                        let value = match new.values.get(&p.key) {
                            Some(&value) => value,
                            None if old.values.contains_key(&p.key) => p.default,
                            None => continue,
                        };
                        let value = value.clamp(p.min, p.max);
                        if old.values.get(&p.key) != Some(&value) || p.value != value {
                            moved.push((u, k, value));
                            if !set.push(p.index, value) {
                                sets.push(set);
                                set = note_dsp::chain::ParamSet::default();
                                set.push(p.index, value);
                            }
                        }
                    }
                    if old.on != new.on {
                        switches.push((info.block, new.on));
                    }
                }
                if !set.is_empty() {
                    sets.push(set);
                }
                if self.port.commands.room() < sets.len() + switches.len() {
                    return Ok(Publish::Busy);
                }
                let place = place(i);
                for set in sets {
                    self.send_mixer(crate::render::MixerControl::RackParams { place, layout, set })?;
                }
                for (block, on) in switches {
                    self.send_mixer(crate::render::MixerControl::RackEnabled {
                        place,
                        layout,
                        block: block as u8,
                        on,
                    })?;
                }
                let running = self.racks.running[i].as_mut().expect("checked above");
                for (u, k, value) in moved {
                    running.compiled.units[u].params[k].value = value;
                }
                running.rack = rack;
                self.racks.changed();
                return Ok(Publish::Sent);
            }
        }
        // A new chain (prepared only when it can be sent).
        if self.port.commands.room() == 0 {
            return Ok(Publish::Busy);
        }
        let units: Vec<format::Unit> = rack.units.iter().map(to_format).collect();
        let compiled = format::compile_rack(&units)
            .map_err(|e| format!("{}: {e}", strip_name(strip_of(i))))?;
        let others: u32 = (0..STRIPS).filter(|&k| k != i).map(|k| self.racks.cost(k)).sum();
        if others + compiled.cost > format::SESSION_BUDGET {
            return Err(format!("{}: {TOO_MANY}", strip_name(strip_of(i))));
        }
        let rate = f64::from(self.rate);
        let chain = match &compiled.chain {
            Some(c) => {
                let mut chain = c
                    .prepare_values(rate, &compiled.values(), &note_instrument::chain::NoFiles)
                    .map_err(|e| format!("Prepare the rack: {e}"))?;
                for (unit, info) in rack.units.iter().zip(&compiled.units) {
                    if !unit.on {
                        let _ = chain.set_enabled_now(info.block, false);
                    }
                }
                for _ in 0..(SETTLE_SECONDS * rate) as usize {
                    chain.process([0.0; 2], &note_dsp::chain::Keys::NONE);
                }
                Some(chain)
            }
            None => None,
        };
        self.racks.layouts += 1;
        let layout = self.racks.layouts;
        self.publish_rack(i, chain, layout)?;
        self.racks.running[i] = Some(Running {
            rack,
            compiled,
            layout,
        });
        self.racks.changed();
        Ok(Publish::Sent)
    }
    fn publish_rack(
        &mut self,
        i: usize,
        chain: Option<Box<note_dsp::chain::Chain>>,
        layout: u64,
    ) -> Result<()> {
        self.port.collect_retired_plans();
        self.port
            .commands
            .set_rack(place(i), layout, chain)
            .map_err(|_| "Control queue full; the rack was not changed.".to_owned())?;
        self.sent += 1;
        Ok(())
    }
    /// One rack edit from the page (or a test): the song's next rack for
    /// the strip, checked, then the looper's (an undo step; edits sharing
    /// `gesture` are one). The reply is the racks afterwards.
    pub fn rack(&mut self, action: RackAction, gesture: Option<u64>) -> Result<Arc<RackState>> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if matches!(action, RackAction::LetGo) {
            if let Some(gesture) = gesture {
                self.release_hands(gesture);
            }
            return Ok(self.rack_state());
        }
        let Some(strip) = action.strip() else {
            // Only the saved chains change (read again from the folder).
            self.racks.read_folder();
            self.racks.changed();
            return Ok(self.rack_state());
        };
        if self.looping.is_none() {
            return Err("There is no song to put effects on yet.".into());
        }
        let i = index(strip).ok_or("There is no such strip.")?;
        let current = self.wanted_rack(strip).cloned();
        let mut rack = current.clone().unwrap_or_default();
        let find = |rack: &Rack, id: &str| {
            rack.units
                .iter()
                .position(|u| u.id == id)
                .ok_or_else(|| format!("There is no effect called {id} on this strip."))
        };
        // A value edit on an installed layout already has validated ranges
        // and fixed resource costs. Structural edits and pending layouts
        // still pass through the complete compiler and budget checks.
        let mut installed_value = false;
        let mut edit = true;
        match action {
            RackAction::Volume { points, revision, .. } => {
                if revision != self.loop_revision() {
                    return Err("The song changed. Try the volume edit again.".into());
                }
                if !note_core::loop_format::valid_volume(&points) {
                    return Err("Use up to 512 ordered volume points between silence and unity.".into());
                }
                if !matches!(self.loop_command(note_core::looper::Command::Volume { strip, points })?,
                    note_core::looper::Response::Bool(true)) {
                    return Err("Volume unchanged. Use a recorded track and finish recording first.".into());
                }
                self.sync_volume_lanes()?;
                return Ok(self.rack_state());
            }
            RackAction::Add { unit_type, at, .. } => {
                if !format::in_menu(&unit_type) {
                    return Err(format!("The Add menu has no {unit_type}."));
                }
                if rack.units.len() >= format::MAX_UNITS {
                    return Err(format!(
                        "A strip holds {} effects. Remove one to add another.",
                        format::MAX_UNITS
                    ));
                }
                let unit = format::new_unit(&unit_type, rack.units.iter().map(|u| u.id.as_str()))?;
                let at = at.unwrap_or(rack.units.len()).min(rack.units.len());
                rack.units.insert(at, from_format(&unit));
            }
            RackAction::Remove { unit, .. } => {
                let k = find(&rack, &unit)?;
                rack.units.remove(k);
            }
            RackAction::Move { from, to, .. } => {
                if from >= rack.units.len() || to >= rack.units.len() {
                    return Err("There is no effect there.".into());
                }
                let unit = rack.units.remove(from);
                rack.units.insert(to, unit);
            }
            RackAction::SetOn { unit, on, .. } => {
                let k = find(&rack, &unit)?;
                rack.units[k].on = on;
            }
            RackAction::Set {
                unit, param, value, ..
            } => {
                let k = find(&rack, &unit)?;
                if !value.is_finite() {
                    return Err("That value is not a number.".into());
                }
                let fallback;
                let info = if let Some(running) = self.racks.running[i].as_ref()
                    .filter(|r| r.rack == rack)
                {
                    installed_value = true;
                    &running.compiled.units[k]
                } else {
                    fallback = format::compile_rack(&[to_format(&rack.units[k])])?;
                    &fallback.units[0]
                };
                let p = info.params.iter()
                    .find(|p| p.key == param)
                    .ok_or_else(|| format!("{} has no {param}.", rack.units[k].kind))?;
                let value = value.clamp(p.min, p.max);
                if let note_core::loop_format::RackStrip::Track(t) = strip {
                    // What is heard now, for a pass to move from.
                    let before = self.racks.running[i]
                        .as_ref()
                        .and_then(|r| {
                            let k = r.rack.units.iter().position(|u| u.id == unit)?;
                            r.compiled.units[k].params.iter().find(|p| p.key == param)
                        })
                        .map_or(value, |p| p.value);
                    let to = format!("fx:{unit}.{param}");
                    if self.hand_on(t, "", &to, before, value, gesture) {
                        self.sync_racks()?;
                        return Ok(self.rack_state());
                    }
                }
                rack.units[k].values.insert(param, value);
            }
            RackAction::SetOption {
                unit,
                option,
                value,
                ..
            } => {
                let k = find(&rack, &unit)?;
                let choices = format::option_choices(&rack.units[k].kind);
                let Some((_, allowed)) = choices.iter().find(|(name, _)| *name == option) else {
                    return Err(format!("{} has no option {option}.", rack.units[k].kind));
                };
                if !allowed.contains(&value) {
                    return Err(format!("{option} cannot be {value}."));
                }
                rack.units[k].options.insert(option, value);
            }
            RackAction::Load { chain, .. } => {
                let doc = self
                    .racks
                    .chains()
                    .find(|c| c.id == chain)
                    .cloned()
                    .ok_or_else(|| format!("There is no saved chain called {chain}."))?;
                rack = Rack {
                    chain: Some(doc.id.clone()),
                    name: Some(doc.name.clone()),
                    edited: false,
                    units: doc.units.iter().map(from_format).collect(),
                };
                edit = false;
            }
            RackAction::SaveAs { name, .. } => {
                if rack.units.is_empty() {
                    return Err("There are no effects on this strip to save.".into());
                }
                let doc = self.save_chain(&name, &rack)?;
                rack.chain = Some(doc.id);
                rack.name = Some(doc.name);
                rack.edited = false;
                edit = false;
            }
            RackAction::Clear { .. } => {
                rack = Rack::default();
                edit = false;
            }
            RackAction::ReadChains | RackAction::LetGo => unreachable!("answered above"),
        }
        if edit && rack.chain.is_some() {
            rack.edited = true;
        }
        let next = (!rack.units.is_empty()).then_some(rack);
        if let Some(r) = next.as_ref().filter(|_| !installed_value) {
            let units: Vec<format::Unit> = r.units.iter().map(to_format).collect();
            let compiled = format::compile_rack(&units)?;
            let others: u32 = (0..STRIPS).filter(|&k| k != i).map(|k| self.racks.cost(k)).sum();
            if others + compiled.cost > format::SESSION_BUDGET {
                return Err(TOO_MANY.into());
            }
        }
        if next != current {
            let set = self.loop_command(note_core::looper::Command::Rack {
                strip,
                rack: next,
                gesture,
            })?;
            if !matches!(set, note_core::looper::Response::Bool(true)) {
                return Err("The song did not take that change. Its effects are as they were.".into());
            }
        }
        self.racks.notice = None;
        self.racks.changed();
        self.sync_racks()?;
        // A track that gains or loses its rack moves to or from its slot.
        if self.interactive {
            self.sync_sound()?;
        }
        Ok(self.rack_state())
    }
    /// Write `rack` as a new chain of the player's, called `name`, or
    /// `name 2` … when a saved chain has that name (`note.chain/1`).
    fn save_chain(&mut self, name: &str, rack: &Rack) -> Result<format::ChainDocument> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 48 {
            return Err("A saved chain needs a name of at most 48 characters.".into());
        }
        let dir = self
            .racks
            .folder
            .clone()
            .ok_or("There is no library folder to save chains in.")?;
        // The folder as it is now: an assistant may have added to it.
        self.racks.read_folder();
        let name = std::iter::once(name.to_owned())
            .chain((2..1000).map(|n| {
                let suffix = format!(" {n}");
                let kept: String = name.chars().take(48 - suffix.len()).collect();
                format!("{}{suffix}", kept.trim_end())
            }))
            .find(|n| self.racks.chains().all(|c| c.name != *n))
            .ok_or("You have too many chains with this name already.")?;
        // Its file is always a new one.
        let base = format::id_from_name(&name);
        let id = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| format::shipped_chains().iter().all(|c| c.id != *id) && !dir.join(format!("{id}.json")).exists())
            .expect("a free id");
        let doc = format::ChainDocument {
            id: id.clone(),
            name,
            description: String::new(),
            builtin: false,
            units: rack.units.iter().map(to_format).collect(),
        };
        // Checked as any library chain is.
        format::compile_chain_document(&doc.json())?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("The chains folder: {e}"))?;
        let text = serde_json::to_string_pretty(&doc.json()).expect("a chain document");
        let path = dir.join(format!("{id}.json"));
        let partial = dir.join(format!(".{id}.json.partial"));
        std::fs::write(&partial, text.as_bytes())
            .and_then(|_| std::fs::rename(&partial, &path))
            .map_err(|e| format!("The chain was not saved: {e}"))?;
        self.racks.read_folder();
        Ok(doc)
    }
    /// The racks as the page draws them.
    pub fn rack_state(&self) -> Arc<RackState> {
        self.racks.state.get_or_init(|| Arc::new(self.build_rack_state())).clone()
    }
    fn build_rack_catalog(&self) -> (Vec<RackMenuGroup>, Vec<RackChainInfo>) {
        let menu = format::MENU
            .iter()
            .map(|(name, types)| RackMenuGroup {
                name: (*name).to_owned(),
                units: types
                    .iter()
                    .map(|t| RackMenuItem {
                        unit_type: (*t).to_owned(),
                        name: format::face(t).map_or(*t, |f| f.name).to_owned(),
                        cost: format::unit_cost(t).unwrap_or(0),
                    })
                    .collect(),
            })
            .collect();
        let chains = self
            .racks
            .chains()
            .map(|c| RackChainInfo {
                id: c.id.clone(),
                name: c.name.clone(),
                description: c.description.clone(),
                builtin: c.builtin,
                units: c.units.len(),
                cost: format::compile_rack(&c.units).map_or(0, |r| r.cost),
            })
            .collect();
        (menu, chains)
    }
    fn build_rack_state(&self) -> RackState {
        let strips = (0..STRIPS)
            .map(|i| {
                let strip = strip_of(i);
                match &self.racks.running[i] {
                    Some(r) => RackStripView {
                        strip,
                        chain: r.rack.chain.clone(),
                        name: r.rack.name.clone(),
                        changed: r.rack.edited,
                        cost: r.compiled.cost,
                        units: r
                            .rack
                            .units
                            .iter()
                            .zip(&r.compiled.units)
                            .map(|(u, info)| unit_view(u, info))
                            .collect(),
                    },
                    None => RackStripView {
                        strip,
                        chain: None,
                        name: None,
                        changed: false,
                        cost: 0,
                        units: Vec::new(),
                    },
                }
            })
            .collect();
        let (menu, chains) = self.racks.catalog.get_or_init(|| self.build_rack_catalog());
        RackState {
            revision: self.racks.revision,
            strips,
            menu: menu.clone(),
            chains: chains.clone(),
            max_units: format::MAX_UNITS,
            strip_budget: format::STRIP_BUDGET,
            session_budget: format::SESSION_BUDGET,
            session_cost: (0..STRIPS).map(|i| self.racks.cost(i)).sum(),
            notice: self.racks.notice.clone(),
        }
    }
    /// The running rack chain of a strip (tests, meters).
    pub fn rack_layout(&self, strip: RackStrip) -> Option<u64> {
        self.racks.running[index(strip)?].as_ref().map(|r| r.layout)
    }
}
/// Every rack together is over [`format::SESSION_BUDGET`]. An effect that is
/// off still counts (it may be switched back on), so one has to go.
const TOO_MANY: &str = "That is more effects than this song can run at once. Remove one first.";
fn strip_name(strip: RackStrip) -> String {
    match strip {
        RackStrip::Track(t) => format!("Track {}", t + 1),
        RackStrip::Drums => "Drums".into(),
        RackStrip::Master => "Master".into(),
    }
}
fn unit_view(u: &RackUnit, info: &format::UnitInfo) -> RackUnitView {
    let mut params: Vec<RackParam> = info
        .params
        .iter()
        .map(|p| {
            let value = u.values.get(&p.key).copied().unwrap_or(p.value);
            RackParam {
                key: p.key.clone(),
                id: p.id.clone(),
                label: p.label.clone(),
                unit: p.unit.to_owned(),
                min: p.min,
                max: p.max,
                default: p.default,
                value,
                text: p.display.text(value),
                display: display(p.display),
                front: p.front,
                glide: p.smoothing,
            }
        })
        .collect();
    params.sort_by_key(|p| p.front.unwrap_or(usize::MAX));
    RackUnitView {
        id: u.id.clone(),
        unit_type: u.kind.clone(),
        name: info.name.to_owned(),
        on: u.on,
        cost: info.cost,
        options: format::option_choices(&u.kind)
            .into_iter()
            .map(|(name, choices)| RackOption {
                name: name.to_owned(),
                value: u.options.get(name).cloned().unwrap_or(serde_json::Value::Null),
                choices,
            })
            .collect(),
        params,
    }
}

#[cfg(test)]
#[path = "rack_tests.rs"]
mod tests;
