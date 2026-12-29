//! Automation of what is not a strip's volume: pan, low cut, what a strip
//! sends the room and each shared channel, and an effect's parameters. The
//! curves come with the volume's ([`VolumeProgram::lanes`]) and are read on
//! the same frame clock.
//!
//! A lane does not multiply its control, it moves it: every [`LANE_STEP`]
//! frames of the song the control heads for where its curve will be when it
//! gets there ([`LANE_GLIDE`]), so a curve is followed on time and an edit, a
//! jump and the loop's seam glide too. An effect's parameter takes its
//! values with the effect's own glide.
//!
//! While a lane holds a control its own setting is only kept, and it goes
//! back there when the lane does.
use super::*;

/// How often a lane moves its control. Counted from the song's origin, so
/// a passage falls on the same steps live, looped, bounced and in stems.
pub const LANE_STEP: u64 = 16;
/// The time constant it gets there with.
const LANE_GLIDE: f64 = 0.004;

/// What a lane moves. Strips are numbered as their racks are
/// ([`RackPlace::index`]), sends as [`Mixer::set_room_send`] numbers them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LaneTarget {
    Pan(usize),
    LowCut(usize),
    /// What a strip sends the song's room.
    Room(usize),
    /// What a strip sends shared channel `key`.
    Send { slot: usize, key: u32 },
    SharedPan(u32),
    SharedLowCut(u32),
    /// A parameter (its place in the chain) of the rack published as
    /// `layout`.
    Effect { place: RackPlace, layout: u64, index: usize },
}
/// What a curve's 0 to 1 is on its control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LaneScale {
    Linear { from: f64, to: f64 },
    Log { from: f64, to: f64 },
    /// Off at the bottom, then its corners evenly in octaves.
    LowCut,
}
/// Where a low cut's curve leaves off: under it there is no low cut.
pub const LOW_CUT_OFF: f64 = 0.02;
impl LaneScale {
    pub fn value(self, at: f64) -> f64 {
        let at = at.clamp(0.0, 1.0);
        match self {
            Self::Linear { from, to } => from + (to - from) * at,
            Self::Log { from, to } => from * (to / from).powf(at),
            Self::LowCut if at < LOW_CUT_OFF => 0.0,
            Self::LowCut => {
                let (from, to) = crate::strip::LOW_CUT;
                let at = (at - LOW_CUT_OFF) / (1.0 - LOW_CUT_OFF);
                (from * (to / from).powf(at)).clamp(from, to)
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub target: LaneTarget,
    pub scale: LaneScale,
    /// `[beat, 0 to 1]`, in order; never empty.
    pub points: Vec<[f64; 2]>,
    /// An effect's parameter as it is set: where it goes when the lane goes.
    pub rest: f64,
}
/// What the controls are set to under the lanes that hold them.
#[derive(Clone, Copy, Default)]
pub(super) struct Rests {
    pub(super) fader_pan: f64,
    pub(super) fader_cut: f64,
    pub(super) rooms: [Option<[f64; 2]>; ROOM_SENDS],
}

impl VolumeProgram {
    pub(super) fn holds(&self, target: LaneTarget) -> bool {
        self.lanes.iter().any(|l| l.target == target)
    }
    /// The control's value for `lane` at `frame`, or a little after it: where
    /// the glide takes it in time.
    fn lane_value(&self, lane: &Lane, frame: u64, rate: f64) -> f64 {
        let ahead = (LANE_GLIDE * rate) as u64;
        lane.scale.value(f64::from(Self::at(&lane.points, self.beat(frame + ahead))))
    }
    /// The song's beat at `frame`.
    fn beat(&self, frame: u64) -> f64 {
        let b = (frame as f64 - self.origin as f64).max(0.0) * self.beats_per_frame;
        self.offset + if self.repeat > 0.0 && b >= self.repeat { b % self.repeat } else { b }
    }
}
impl StripVolumes {
    pub(super) fn holds(&self, target: LaneTarget) -> bool {
        self.program.as_ref().is_some_and(|p| p.holds(target))
    }
    /// The program, when its lanes move their controls at `frame`.
    #[inline]
    fn moving(&self, frame: u64) -> Option<&VolumeProgram> {
        self.program.as_deref().filter(|p| {
            !p.lanes.is_empty()
                && (frame == self.since || (frame as i64 - p.origin).rem_euclid(LANE_STEP as i64) == 0)
        })
    }
    /// Track `dest`'s strip on one bus.
    #[inline]
    pub(super) fn ride_strip(&self, dest: usize, strip: &mut Strip, frame: u64, jump: bool) {
        let Some(p) = self.moving(frame) else { return };
        for lane in &p.lanes {
            let field = match lane.target {
                LaneTarget::Pan(s) if s == dest => Field::Pan,
                LaneTarget::LowCut(s) if s == dest => Field::LowCut,
                _ => continue,
            };
            strip.ride(field, p.lane_value(lane, frame, strip.rate()), LANE_GLIDE, jump);
        }
    }
    /// The rack at `place`.
    #[inline]
    pub(super) fn ride_rack(&self, place: RackPlace, rack: &mut Rack, frame: u64, rate: f64) {
        let Some(p) = self.moving(frame) else { return };
        for lane in &p.lanes {
            if let LaneTarget::Effect { place: on, layout, index } = lane.target {
                if on == place && layout == rack.layout {
                    move_effect(rack, index, p.lane_value(lane, frame, rate));
                }
            }
        }
    }
    /// A strip that starts now starts where its lanes are.
    pub(super) fn starting(&self, dest: usize, mut values: Parameters, frame: u64, rate: f64) -> Parameters {
        if let Some(p) = self.program.as_deref() {
            for lane in &p.lanes {
                match lane.target {
                    LaneTarget::Pan(s) if s == dest => values.pan = p.lane_value(lane, frame, rate),
                    LaneTarget::LowCut(s) if s == dest => values.cut = p.lane_value(lane, frame, rate),
                    _ => {}
                }
            }
        }
        values
    }
}
fn move_effect(rack: &mut Rack, index: usize, value: f64) {
    if let Some(chain) = rack.chain.as_mut() {
        // At rest it is left alone: a sleeping rack sleeps on.
        if chain.value(index).is_some_and(|now| now != value) && chain.set(index, value).is_ok() {
            rack.idle = 0;
        }
    }
}
/// Head for `value`, unless it is on its way there.
fn glide(target: &mut Target, value: f64, frame: u64, tau: f64, rate: f64, jump: bool) {
    if jump {
        *target = Target::constant(value);
    } else if target.target != value as f32 {
        target.set_current(value, frame, tau, rate);
    }
}
impl BusFader {
    fn cut_to(&mut self, value: f64, frame: u64, tau: f64, rate: f64, jump: bool) {
        self.cut.ride(value, frame, tau, rate, jump);
    }
}
impl Mixer {
    /// Before each frame: move what the frame itself runs. The tracks'
    /// strips and racks move where they are run ([`StripVolumes::ride_strip`],
    /// [`StripVolumes::ride_rack`]), which may be a block ahead of it.
    #[inline]
    pub(super) fn ride_lanes(&mut self) {
        if self.volume_lanes.moving(self.frame).is_some() {
            self.move_controls();
        }
    }
    fn move_controls(&mut self) {
        let (frame, rate, jump) = (self.frame, self.rate, !self.received_music);
        let Some(p) = self.volume_lanes.program.take() else { return };
        for lane in &p.lanes {
            let value = p.lane_value(lane, frame, rate);
            self.move_control(lane.target, value, LANE_GLIDE, jump);
        }
        self.volume_lanes.program = Some(p);
    }
    /// Move one of the controls the frame path runs.
    fn move_control(&mut self, target: LaneTarget, value: f64, tau: f64, jump: bool) {
        let (frame, rate) = (self.frame, self.rate);
        match target {
            LaneTarget::Pan(FADER_RACK) => glide(&mut self.fader.pan, value, frame, tau, rate, jump),
            LaneTarget::LowCut(FADER_RACK) => self.fader.cut_to(value, frame, tau, rate, jump),
            LaneTarget::LowCut(MASTER_RACK) => self.master.ride(Field::LowCut, value, tau, jump),
            LaneTarget::Room(slot) => self.move_room(slot, [value; 2], tau, jump),
            LaneTarget::Send { slot, key } => {
                if let Some(send) = self.shared_channel_mut(key).and_then(|c| c.send_mut(slot)) {
                    glide(send, value, frame, tau, rate, jump);
                }
            }
            LaneTarget::SharedPan(key) => {
                if let Some(c) = self.shared_channel_mut(key) {
                    glide(&mut c.fader().pan, value, frame, tau, rate, jump);
                }
            }
            LaneTarget::SharedLowCut(key) => {
                if let Some(c) = self.shared_channel_mut(key) {
                    c.fader().cut_to(value, frame, tau, rate, jump);
                }
            }
            LaneTarget::Effect { place: place @ (RackPlace::Master | RackPlace::Shared(_)), layout, index } => {
                if let Some(rack) = self.rack_at(place).filter(|r| r.layout == layout) {
                    move_effect(rack, index, value);
                }
            }
            LaneTarget::Pan(_) | LaneTarget::LowCut(_) | LaneTarget::Effect { .. } => {}
        }
    }
    pub(super) fn move_room(&mut self, slot: usize, amounts: [f64; 2], tau: f64, jump: bool) {
        let (now, frame, rate) = (self.wet, self.frame, self.rate);
        let Some(send) = self.sends.get_mut(slot) else { return };
        // From here on every strip is sent on its own ([`Self::set_room_send`]).
        self.per_send = true;
        for (target, value) in send.get_or_insert([now, Target::constant(0.0)]).iter_mut().zip(amounts) {
            glide(target, value, frame, tau, rate, jump);
        }
    }
    /// The lanes `old` had and the program now has not let their controls go
    /// back to how they are set.
    pub(super) fn let_go(&mut self, old: &VolumeProgram) {
        const TAU: f64 = 0.01;
        let jump = !self.received_music;
        for lane in &old.lanes {
            if self.volume_lanes.holds(lane.target) {
                continue;
            }
            match lane.target {
                LaneTarget::Pan(s) | LaneTarget::LowCut(s) if s < self.tracks.len() => {
                    let track = &mut self.tracks[s];
                    let field = if matches!(lane.target, LaneTarget::Pan(_)) { Field::Pan } else { Field::LowCut };
                    let to = value(track.values, field);
                    for strip in track.instances.iter_mut().flatten() {
                        strip.ride(field, to, TAU, jump);
                    }
                }
                LaneTarget::Pan(FADER_RACK) => self.move_control(lane.target, self.rests.fader_pan, TAU, jump),
                LaneTarget::LowCut(FADER_RACK) => self.move_control(lane.target, self.rests.fader_cut, TAU, jump),
                LaneTarget::LowCut(MASTER_RACK) => self.move_control(lane.target, self.master_values.cut, TAU, jump),
                LaneTarget::Pan(_) | LaneTarget::LowCut(_) => {}
                LaneTarget::Room(slot) => {
                    // A strip that has no amount of its own follows the song's.
                    let rest = self.rests.rooms.get(slot).copied().flatten().unwrap_or([self.reverb, 0.0]);
                    self.move_room(slot, rest, TAU, jump);
                }
                LaneTarget::Send { .. } | LaneTarget::SharedPan(_) | LaneTarget::SharedLowCut(_) => {
                    if let Some(rest) = self.shared_rest(lane.target) {
                        self.move_control(lane.target, rest, TAU, jump);
                    }
                }
                LaneTarget::Effect { place, layout, index } => {
                    if let Some(rack) = self.rack_at(place).filter(|r| r.layout == layout) {
                        move_effect(rack, index, lane.rest);
                    }
                }
            }
        }
    }
    /// The layout the rack at `place` was published as, by the host: the
    /// effects' lanes and later parameter moves name it.
    pub fn rack_layout(&self, place: RackPlace) -> Option<u64> {
        match place {
            RackPlace::Shared(key) => Some(self.shared_channel(key)?.rack_ref().layout),
            _ => Some(self.racks.get(place.index()?)?.layout),
        }
    }
    pub fn set_rack_layout(&mut self, place: RackPlace, layout: u64) {
        if let Some(rack) = self.rack_at(place) {
            rack.layout = layout;
        }
    }
}
