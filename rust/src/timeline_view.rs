//! Timeline viewport/navigation authority shared by browser and native editors.
//! Note/region edits, input gestures and platform callbacks remain with their
//! existing owners. Values are committed only at the host's original stages.
use crate::timeline_edit::{clamp, max, min, round};

pub const RULER: f64 = 36.0;
pub const GAP: f64 = 8.0;
const FOLLOW: f64 = 0.75;
const BACK: f64 = 0.08;
const MIN_PPB: f64 = 36.0;
const VIEW_BARS: f64 = 4.0;
/// The least zoom-out every song gets (VIEW_BARS / ZOOM_MIN = 16 bars across).
const ZOOM_MIN: f64 = 0.25;
const ZOOM_MAX: f64 = 4.0;
/// Zoomed all the way out, the song fills this share of the width (a longer
/// song zooms further out than ZOOM_MIN: the whole song always fits).
const FIT_SHARE: f64 = 0.9;
/// The floor for very long songs: at 1/1024 a wide band shows over an hour at
/// any common tempo (16 bars × 1024 = 16,384 bars), a narrow one still 4,096.
pub const ZOOM_FLOOR: f64 = 1.0 / 1024.0;
const SPLIT_MIN: f64 = 0.2;
const SPLIT_MAX: f64 = 0.8;

// The 20% divider limit protects a two-track split. A larger arrangement
// must also be able to give every track its equal share (1/6 < 20%).
fn split_min(lanes: usize) -> f64 {
    min(SPLIT_MIN, 1.0 / lanes as f64)
}

fn truthy(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}
fn default(value: f64, fallback: f64) -> f64 {
    if truthy(value) {
        value
    } else {
        fallback
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Lane {
    pub height: f64,
    pub top: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub zoom: f64,
    pub scroll: f64,
    pub follow: bool,
    pub paused: bool,
    pub last_play: Option<f64>,
    pub pinned: bool,
    pub was_running: bool,
    pub split: f64,
    pub meter: f64,
    pub pixels_per_beat: f64,
    pub width: f64,
    pub height: f64,
    pub easing: bool,
    /// The song's extent (beats): its length or its last part's end, as last
    /// observed (advance, fit). It sets how far out the zoom goes (zoom_min).
    pub extent: f64,
}
/// Already observed inputs, in the original browser evaluation order. The
/// region maximum starts at -Infinity so empty/negative regions stay faithful.
#[derive(Clone, Copy, Debug)]
pub struct Advance {
    pub dt: f64,
    pub length: f64,
    pub play: f64,
    pub running: bool,
    pub region_end: f64,
    pub dragging: bool,
    pub reduced_motion: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    LaneCount,
    Allocation,
}
pub struct TimelineViewport {
    state: State,
    lanes: Vec<Lane>,
}
impl TimelineViewport {
    pub fn new(lanes: usize, follow: bool, split: f64) -> Result<Self, Error> {
        if lanes == 0 || lanes > u32::MAX as usize {
            return Err(Error::LaneCount);
        }
        let mut storage = Vec::new();
        storage
            .try_reserve_exact(lanes)
            .map_err(|_| Error::Allocation)?;
        storage.resize(
            lanes,
            Lane {
                height: 0.0,
                top: RULER,
            },
        );
        let mut this = Self {
            state: State {
                zoom: 1.0,
                scroll: 0.0,
                follow,
                paused: false,
                last_play: None,
                pinned: false,
                was_running: false,
                split: clamp(default(split, 0.5), split_min(lanes), SPLIT_MAX),
                meter: 4.0,
                pixels_per_beat: 0.0,
                width: 0.0,
                height: 0.0,
                easing: false,
                extent: 0.0,
            },
            lanes: storage,
        };
        this.layout();
        Ok(this)
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }
    pub fn pixels_per_beat_at(&self, zoom: f64) -> f64 {
        max(
            MIN_PPB,
            (self.state.width - 4.0) / (VIEW_BARS * self.state.meter),
        ) * zoom
    }
    /// How far out the zoom goes now: until the song fills FIT_SHARE of the
    /// width, never less far than ZOOM_MIN, never past ZOOM_FLOOR.
    pub fn zoom_min(&self) -> f64 {
        let extent = self.state.extent;
        let base = self.pixels_per_beat_at(1.0);
        let want = (self.state.width - 4.0) * FIT_SHARE / extent / base;
        if !(extent > 0.0 && extent.is_finite() && want > 0.0 && want.is_finite()) {
            return ZOOM_MIN;
        }
        clamp(want, ZOOM_FLOOR, ZOOM_MIN)
    }
    pub fn x_of(&self, beat: f64) -> f64 {
        2.0 + (beat - self.state.scroll) * self.state.pixels_per_beat
    }
    pub fn beat_of(&self, x: f64) -> f64 {
        self.state.scroll + (x - 2.0) / self.state.pixels_per_beat
    }
    fn layout(&mut self) {
        let count = self.lanes.len();
        let total = max(0.0, self.state.height - RULER - GAP * (count - 1) as f64);
        if count == 1 {
            self.lanes[0] = Lane {
                height: total,
                top: RULER,
            };
            return;
        }
        let h0 = round(total * self.state.split);
        let rest = total - h0;
        self.lanes[0] = Lane {
            height: h0,
            top: RULER,
        };
        let mut y = RULER + h0 + GAP;
        let mut used = 0.0;
        for (index, lane) in self.lanes.iter_mut().enumerate().skip(1) {
            let height = if index == count - 1 {
                rest - used
            } else {
                round(rest / (count - 1) as f64)
            };
            *lane = Lane { height, top: y };
            y += height + GAP;
            used += height;
        }
    }
    pub fn resize(&mut self, width: f64, height: f64) -> bool {
        let changed = width != self.state.width || height != self.state.height;
        self.state.width = width;
        self.state.height = height;
        self.layout();
        changed
    }
    pub fn set_meter(&mut self, raw: f64) -> bool {
        let value = min(16.0, max(1.0, round(default(raw, 4.0) * 2.0) / 2.0));
        let changed = value != self.state.meter;
        self.state.meter = value;
        changed
    }
    // Unlike !RangeInclusive::contains, the original two comparisons are both false for NaN.
    #[allow(clippy::manual_range_contains)]
    pub fn advance(&mut self, frame: Advance) {
        self.state.pixels_per_beat = self.pixels_per_beat_at(self.state.zoom);
        self.state.extent = max(frame.length, frame.region_end);
        let s = &mut self.state;
        let view_beats = (s.width - 4.0) / s.pixels_per_beat;
        let end = max(max(frame.length, frame.play), frame.region_end);
        let max_scroll = max(
            0.0,
            (end / s.meter).ceil() * s.meter + max(s.meter, view_beats * (1.0 - FOLLOW))
                - view_beats,
        );
        s.easing = false;
        if frame.running && !s.was_running {
            s.paused = false;
        }
        s.was_running = frame.running;
        let moved = s
            .last_play
            .is_none_or(|previous| (frame.play - previous).abs() > 1e-6);
        if !s.follow || s.paused || frame.dragging {
            s.pinned = false;
        } else if frame.running || moved {
            let at = (frame.play - s.scroll) / view_beats;
            let goal = if frame.running && at > FOLLOW {
                Some(frame.play - FOLLOW * view_beats)
            } else if at < 0.0 || at > 1.0 {
                Some(frame.play - BACK * view_beats)
            } else {
                s.pinned = false;
                None
            };
            if let Some(goal) = goal {
                let goal = clamp(goal, 0.0, max_scroll);
                if s.pinned
                    || frame.reduced_motion
                    || !truthy(frame.dt)
                    || (goal - s.scroll).abs() * s.pixels_per_beat < 1.5
                {
                    s.scroll = goal;
                    s.pinned = frame.running && at > FOLLOW - 0.01;
                } else {
                    s.scroll += (goal - s.scroll) * (1.0 - (-frame.dt / 0.09).exp());
                    s.easing = true;
                }
            }
        }
        s.scroll = clamp(s.scroll, 0.0, max_scroll);
        s.last_play = Some(frame.play);
    }
    pub fn zoom_to(&mut self, zoom: f64, anchor: Option<f64>, play: f64) -> bool {
        if !truthy(self.state.width) {
            return false;
        }
        let old = self.pixels_per_beat_at(self.state.zoom);
        if !truthy(old) {
            return false;
        }
        self.zoom_from_scale(zoom, anchor, play, old)
    }
    /// The scale is captured before host looper reads. Do not repeat the early
    /// width/scale guards after those reads; they may resize or navigate.
    pub fn zoom_from_scale(&mut self, zoom: f64, anchor: Option<f64>, play: f64, old: f64) -> bool {
        let x = anchor.unwrap_or_else(|| {
            let xp = 2.0 + (play - self.state.scroll) * old;
            if (0.0..=self.state.width).contains(&xp) {
                xp
            } else {
                self.state.width / 2.0
            }
        });
        let at = self.state.scroll + (x - 2.0) / old;
        let next = clamp(zoom, self.zoom_min(), ZOOM_MAX);
        if next == self.state.zoom {
            return false;
        }
        self.state.zoom = next;
        self.state.scroll = max(0.0, at - (x - 2.0) / self.pixels_per_beat_at(next));
        self.state.paused = true;
        true
    }
    /// Empty fit stays two host stages: zoom_to(1,Some(0),...) and, after its
    /// original callbacks, reset_scroll(). This method is the nonempty branch.
    pub fn fit(&mut self, end: f64) -> bool {
        if !truthy(end) {
            return false;
        }
        self.state.extent = max(self.state.extent, end);
        let want = (self.state.width - 4.0) / (end + self.state.meter);
        self.state.zoom = clamp(
            want / self.pixels_per_beat_at(1.0),
            self.zoom_min(),
            ZOOM_MAX,
        );
        self.state.scroll = 0.0;
        self.state.paused = true;
        true
    }
    pub fn pan(&mut self, pixels: f64) -> bool {
        if !truthy(self.state.pixels_per_beat) {
            return false;
        }
        self.state.scroll = max(0.0, self.state.scroll + pixels / self.state.pixels_per_beat);
        self.state.paused = true;
        true
    }
    pub fn set_follow(&mut self, follow: bool) -> bool {
        if follow == self.state.follow {
            return false;
        }
        self.state.follow = follow;
        self.state.paused = false;
        true
    }
    pub fn set_split(&mut self, split: f64) -> bool {
        self.preview_split(default(split, 0.5))
    }
    pub fn preview_split(&mut self, split: f64) -> bool {
        let next = clamp(split, split_min(self.lanes.len()), SPLIT_MAX);
        let changed = next != self.state.split;
        self.state.split = next;
        self.layout();
        changed
    }
    pub fn reset_scroll(&mut self) {
        self.state.scroll = 0.0;
    }
    /// The band shows again: its clock restarts, and a transport already
    /// running counts as starting, so a pan made before it was hidden no
    /// longer holds follow off (rust-recording #12).
    pub fn activate(&mut self) {
        self.state.last_play = None;
        self.state.was_running = false;
    }
}

mod abi {
    use super::*;
    use std::{cell::RefCell, collections::BTreeMap};
    struct Owner {
        view: TimelineViewport,
        input: [f64; 7],
        output: [f64; 15],
    }
    impl Owner {
        fn publish(&mut self, changed: bool) {
            let s = self.view.state();
            let flag = |value| f64::from(u8::from(value));
            self.output = [
                s.zoom,
                s.scroll,
                flag(s.follow),
                flag(s.paused),
                s.last_play.unwrap_or(f64::NAN),
                flag(s.pinned),
                flag(s.was_running),
                s.split,
                s.meter,
                s.pixels_per_beat,
                s.width,
                s.height,
                flag(s.easing),
                flag(changed),
                self.view.zoom_min(),
            ];
        }
    }
    struct Registry {
        next: u32,
        owners: BTreeMap<u32, Box<Owner>>,
    }
    thread_local! { static REGISTRY: RefCell<Registry> = const { RefCell::new(Registry {next:1,owners:BTreeMap::new()}) }; }
    fn flag(value: f64) -> Result<bool, i32> {
        match value {
            0.0 => Ok(false),
            1.0 => Ok(true),
            _ => Err(-3),
        }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_version() -> u32 {
        2
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_new(lanes: f64, follow: f64, split: f64) -> u32 {
        if !lanes.is_finite() || lanes < 1.0 || lanes > u32::MAX as f64 || lanes.fract() != 0.0 {
            return 0;
        }
        let Ok(follow) = flag(follow) else {
            return 0;
        };
        let Ok(view) = TimelineViewport::new(lanes as usize, follow, split) else {
            return 0;
        };
        REGISTRY.with_borrow_mut(|registry| {
            let id = registry.next;
            let Some(next) = id.checked_add(1) else {
                return 0;
            };
            let mut owner = Box::new(Owner {
                view,
                input: [0.0; 7],
                output: [0.0; 15],
            });
            owner.publish(false);
            registry.next = next;
            registry.owners.insert(id, owner);
            id
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_free(id: u32) {
        REGISTRY.with_borrow_mut(|r| {
            r.owners.remove(&id);
        });
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_live() -> u32 {
        REGISTRY.with_borrow(|r| r.owners.len() as u32)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_input(id: u32) -> *mut f64 {
        REGISTRY.with_borrow_mut(|r| {
            r.owners
                .get_mut(&id)
                .map_or(std::ptr::null_mut(), |o| o.input.as_mut_ptr())
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_output(id: u32) -> *const f64 {
        REGISTRY.with_borrow(|r| {
            r.owners
                .get(&id)
                .map_or(std::ptr::null(), |o| o.output.as_ptr())
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_lanes(id: u32) -> *const f64 {
        REGISTRY.with_borrow(|r| {
            r.owners
                .get(&id)
                .map_or(std::ptr::null(), |o| o.view.lanes().as_ptr().cast())
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_lane_count(id: u32) -> u32 {
        REGISTRY.with_borrow(|r| r.owners.get(&id).map_or(0, |o| o.view.lanes().len() as u32))
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_scale(id: u32, zoom: f64) -> f64 {
        REGISTRY.with_borrow(|r| {
            r.owners
                .get(&id)
                .map_or(f64::NAN, |o| o.view.pixels_per_beat_at(zoom))
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_timeline_view_command(id: u32, operation: u32) -> i32 {
        REGISTRY.with_borrow_mut(|r| {
            let Some(o) = r.owners.get_mut(&id) else {
                return -1;
            };
            let a = o.input;
            let changed = match operation {
                1 => o.view.resize(a[0], a[1]),
                2 => o.view.set_meter(a[0]),
                3 => {
                    let (Ok(running), Ok(dragging), Ok(reduced_motion)) =
                        (flag(a[3]), flag(a[5]), flag(a[6]))
                    else {
                        return -3;
                    };
                    o.view.advance(Advance {
                        dt: a[0],
                        length: a[1],
                        play: a[2],
                        running,
                        region_end: a[4],
                        dragging,
                        reduced_motion,
                    });
                    true
                }
                4 => {
                    let Ok(has_anchor) = flag(a[2]) else {
                        return -3;
                    };
                    o.view
                        .zoom_from_scale(a[0], has_anchor.then_some(a[1]), a[3], a[4])
                }
                5 => o.view.fit(a[0]),
                6 => o.view.pan(a[0]),
                7 => {
                    let Ok(follow) = flag(a[0]) else {
                        return -3;
                    };
                    o.view.set_follow(follow)
                }
                8 => o.view.set_split(a[0]),
                9 => o.view.preview_split(a[0]),
                10 => {
                    o.view.reset_scroll();
                    true
                }
                11 => {
                    o.view.activate();
                    true
                }
                _ => return -2,
            };
            o.publish(changed);
            1
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn call(id: u32, op: u32, values: &[f64]) -> i32 {
            let ptr = note_timeline_view_input(id);
            assert!(!ptr.is_null());
            unsafe {
                std::slice::from_raw_parts_mut(ptr, 7)[..values.len()].copy_from_slice(values);
            }
            note_timeline_view_command(id, op)
        }
        fn output(id: u32) -> [f64; 15] {
            unsafe { *note_timeline_view_output(id).cast::<[f64; 15]>() }
        }
        #[test]
        fn exact_structural_validation_and_nonreused_lifetimes() {
            assert_eq!(note_timeline_view_new(1.5, 1.0, 0.5), 0);
            assert_eq!(note_timeline_view_new(4294967297.0, 1.0, 0.5), 0);
            assert_eq!(note_timeline_view_new(2.0, f64::NAN, 0.5), 0);
            let a = note_timeline_view_new(2.0, 1.0, 0.5);
            assert_ne!(a, 0);
            note_timeline_view_free(a);
            note_timeline_view_free(a);
            assert!(note_timeline_view_input(a).is_null());
            assert_eq!(note_timeline_view_command(a, 1), -1);
            let b = note_timeline_view_new(2.0, 1.0, 0.5);
            assert!(b > a);
            note_timeline_view_free(b);
            assert_eq!(note_timeline_view_live(), 0);
        }
        #[test]
        fn refused_commands_do_not_mutate_a_view() {
            let id = note_timeline_view_new(2.0, 1.0, 0.5);
            call(id, 1, &[804.0, 200.0]);
            call(id, 3, &[0.0, 32.0, 20.0, 1.0, f64::NEG_INFINITY, 0.0, 0.0]);
            let before = output(id);
            assert_eq!(call(id, 7, &[0.5]), -3);
            assert_eq!(output(id), before);
            assert_eq!(call(id, 3, &[0.1, 80.0, 50.0, 1.0, 0.0, 2.0, 0.0]), -3);
            assert_eq!(output(id), before);
            assert_eq!(note_timeline_view_command(id, 99), -2);
            assert_eq!(output(id), before);
            note_timeline_view_free(id);
        }
        #[test]
        fn fixed_packets_and_lanes_stay_owner_local() {
            let a = note_timeline_view_new(3.0, 1.0, 0.5);
            let b = note_timeline_view_new(1.0, 0.0, 0.5);
            let input = note_timeline_view_input(a);
            let lanes = note_timeline_view_lanes(a);
            call(a, 1, &[804.0, 203.0]);
            call(a, 3, &[0.0, 32.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            assert_eq!(note_timeline_view_lane_count(a), 3);
            assert_eq!(note_timeline_view_input(a), input);
            assert_eq!(note_timeline_view_lanes(a), lanes);
            assert_eq!(
                unsafe { std::slice::from_raw_parts(lanes, 6) },
                &[76.0, 36.0, 38.0, 120.0, 37.0, 166.0]
            );
            assert_eq!(output(b)[10], 0.0);
            assert_eq!(output(a)[9], 50.0);
            note_timeline_view_free(a);
            note_timeline_view_free(b);
        }
        #[test]
        fn nan_default_and_raw_nan_have_distinct_commands() {
            let id = note_timeline_view_new(2.0, 1.0, f64::NAN);
            assert_eq!(output(id)[7], 0.5);
            call(id, 9, &[f64::NAN]);
            assert!(output(id)[7].is_nan());
            call(id, 8, &[f64::NAN]);
            assert_eq!(output(id)[7], 0.5);
            call(id, 2, &[f64::INFINITY]);
            assert_eq!(output(id)[8], 16.0);
            note_timeline_view_free(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view() -> TimelineViewport {
        let mut v = TimelineViewport::new(2, true, 0.5).unwrap();
        v.resize(804.0, 200.0);
        v
    }
    fn frame(play: f64, running: bool, dt: f64) -> Advance {
        Advance {
            dt,
            length: 32.0,
            play,
            running,
            region_end: f64::NEG_INFINITY,
            dragging: false,
            reduced_motion: false,
        }
    }
    #[test]
    fn follow_pin_wrap_and_reduced_motion() {
        let mut v = view();
        v.advance(frame(20.0, true, 0.0));
        assert_eq!(v.state().scroll, 8.0);
        assert!(v.state().pinned);
        v.advance(frame(21.0, true, 0.01));
        assert_eq!(v.state().scroll, 9.0);
        assert!(!v.state().easing);
        v.advance(frame(0.0, true, 0.01));
        assert_eq!(v.state().scroll, 0.0);
        assert!(!v.state().pinned);
        v.advance(frame(20.0, true, 0.01));
        assert!(v.state().easing);
        assert!(v.state().scroll > 0.0 && v.state().scroll < 8.0);
        let mut f = frame(25.0, true, 0.01);
        f.reduced_motion = true;
        v.advance(f);
        assert_eq!(v.state().scroll, 13.0);
        assert!(!v.state().easing);
    }
    #[test]
    fn pan_pauses_until_a_new_running_edge_and_drag_suppresses_pin() {
        let mut v = view();
        v.advance(frame(0.0, false, 0.0));
        assert!(v.pan(100.0));
        assert_eq!(v.state().scroll, 2.0);
        assert!(v.state().paused);
        v.advance(frame(20.0, false, 0.0));
        assert_eq!(v.state().scroll, 2.0);
        v.advance(frame(20.0, true, 0.0));
        assert!(!v.state().paused);
        assert_eq!(v.state().scroll, 8.0);
        let mut f = frame(24.0, true, 0.1);
        f.dragging = true;
        v.advance(f);
        assert_eq!(v.state().scroll, 8.0);
        assert!(!v.state().pinned);
    }
    #[test]
    fn showing_the_band_again_while_running_resumes_follow_after_a_pan() {
        let mut v = view();
        v.advance(frame(0.0, true, 0.0));
        assert!(v.pan(100.0));
        v.advance(frame(4.0, true, 0.0));
        assert!(v.state().paused, "a pan holds follow off while it runs");
        // Hidden and shown again, still running: before, no running edge came
        // and the pan held follow off until the next Stop and Play.
        v.activate();
        v.advance(frame(20.0, true, 0.0));
        assert!(!v.state().paused);
    }
    #[test]
    fn zoom_anchor_and_cached_axis_are_separate_stages() {
        let mut v = view();
        v.advance(frame(0.0, false, 0.0));
        assert!(v.zoom_to(2.0, Some(402.0), 0.0));
        assert_eq!(v.state().scroll, 4.0);
        assert_eq!(v.state().pixels_per_beat, 50.0);
        v.advance(frame(0.0, false, 0.0));
        assert_eq!(v.state().pixels_per_beat, 100.0);
        assert_eq!(v.x_of(8.0), 402.0);
        assert_eq!(v.beat_of(402.0), 8.0);
        assert!(!v.zoom_to(2.0, Some(0.0), 0.0));
        assert!(v.zoom_to(f64::INFINITY, None, 1000.0));
        assert_eq!(v.state().zoom, 4.0);
    }
    #[test]
    fn lane_remainder_default_and_single_lane_are_exact() {
        let mut v = TimelineViewport::new(3, true, 0.5).unwrap();
        v.resize(1.0, 203.0);
        assert_eq!(
            v.lanes(),
            &[
                Lane {
                    height: 76.0,
                    top: 36.0
                },
                Lane {
                    height: 38.0,
                    top: 120.0
                },
                Lane {
                    height: 37.0,
                    top: 166.0
                }
            ]
        );
        v.set_split(0.0);
        assert_eq!(v.state().split, 0.5);
        v.set_split(f64::NEG_INFINITY);
        assert_eq!(v.state().split, 0.2);
        let mut six = TimelineViewport::new(6, false, 1.0 / 6.0).unwrap();
        six.resize(680.0, RULER + 6.0 * 64.0 + 5.0 * GAP);
        assert!(six.lanes().iter().all(|lane| lane.height == 64.0));
        six.preview_split(0.5);
        six.preview_split(1.0 / 6.0);
        assert!(six.lanes().iter().all(|lane| lane.height == 64.0));
        let mut one = TimelineViewport::new(1, false, 0.8).unwrap();
        one.resize(100.0, 20.0);
        assert_eq!(
            one.lanes(),
            &[Lane {
                height: 0.0,
                top: 36.0
            }]
        );
    }
    #[test]
    fn empty_fit_reset_is_deliberately_a_later_stage() {
        let mut v = view();
        v.advance(frame(0.0, false, 0.0));
        v.zoom_to(2.0, Some(402.0), 0.0);
        assert!(!v.fit(0.0));
        assert!(v.zoom_to(1.0, Some(0.0), 0.0));
        assert!(v.state().scroll > 0.0);
        v.reset_scroll();
        assert_eq!(v.state().scroll, 0.0);
        assert!(v.fit(32.0));
        assert_eq!(v.state().zoom, 800.0 / 36.0 / 50.0);
        assert!(v.state().paused);
        v.activate();
        assert_eq!(v.state().last_play, None);
        assert!(v.state().paused);
    }
    #[test]
    fn declared_number_inputs_keep_js_nan_and_infinity_semantics() {
        let mut v = view();
        v.set_meter(f64::NAN);
        assert_eq!(v.state().meter, 4.0);
        v.set_meter(f64::NEG_INFINITY);
        assert_eq!(v.state().meter, 1.0);
        // Halves are bars too (7/8), nothing finer.
        v.set_meter(2.6);
        assert_eq!(v.state().meter, 2.5);
        v.advance(frame(0.0, false, 0.0));
        v.pan(f64::NAN);
        assert!(v.state().scroll.is_nan());
        assert!(v.zoom_to(f64::NAN, Some(2.0), 0.0));
        assert!(v.state().zoom.is_nan());
    }
    #[test]
    fn late_zoom_and_fit_keep_pre_callback_scale_but_current_viewport() {
        let mut v = view();
        v.advance(frame(0.0, false, 0.0));
        let old = v.pixels_per_beat_at(v.state().zoom);
        // Models a looper getter entering another navigation/resize operation.
        v.zoom_to(2.0, Some(402.0), 0.0);
        v.resize(0.0, 200.0);
        v.set_meter(8.0);
        assert!(v.zoom_from_scale(3.0, None, 10.0, old));
        assert_eq!(v.state().scroll, (4.0 - 2.0 / 50.0) + 2.0 / 108.0);
        assert_eq!(v.state().zoom, 3.0);
        // Nonempty fit also already passed its original width guard.
        assert!(v.fit(32.0));
        assert_eq!(v.state().zoom, 0.25);
        assert_eq!(v.state().scroll, 0.0);
    }
    #[test]
    fn zoom_out_reaches_the_whole_song_and_a_floor_for_very_long_ones() {
        // 804 px wide, 4/4: 50 px a beat at zoom 1 (4 bars across).
        let mut v = view();
        let mut f = frame(0.0, false, 0.0);
        // A 12-bar song: the least zoom-out stays 16 bars across, as before.
        f.length = 48.0;
        v.advance(f);
        assert_eq!(v.zoom_min(), ZOOM_MIN);
        v.zoom_to(0.0, Some(2.0), 0.0);
        assert_eq!(v.state().zoom, ZOOM_MIN);
        // A 3-minute song at 120 (90 bars, 360 beats): all the way out, it
        // fills 90% of the width; fit shows it all, inside that range.
        f.length = 360.0;
        v.advance(f);
        assert!((v.zoom_min() - 800.0 * 0.9 / 360.0 / 50.0).abs() < 1e-12);
        v.zoom_to(0.0, Some(2.0), 0.0);
        v.advance(f);
        assert!((v.state().pixels_per_beat * 360.0 - 720.0).abs() < 1e-9);
        assert!(v.fit(360.0));
        assert!(v.state().zoom >= v.zoom_min() && v.state().zoom <= ZOOM_MAX);
        v.advance(f);
        assert!(v.x_of(360.0) <= 804.0);
        // The last part past the length counts too (region_end), and fit
        // widens the range at once for a song longer than last observed.
        f.region_end = 720.0;
        v.advance(f);
        assert!((v.zoom_min() - 800.0 * 0.9 / 720.0 / 50.0).abs() < 1e-12);
        let mut w = view();
        assert!(w.fit(720.0));
        assert!(w.state().zoom < ZOOM_MIN);
        // An hour at 240 bpm (14,400 beats) still fits; a pathological end
        // stops at the floor.
        f.region_end = 14_400.0;
        v.advance(f);
        v.zoom_to(0.0, Some(2.0), 0.0);
        v.advance(f);
        assert!(v.x_of(14_400.0) <= 804.0);
        assert!(v.state().zoom > ZOOM_FLOOR);
        f.region_end = 1e9;
        v.advance(f);
        assert_eq!(v.zoom_min(), ZOOM_FLOOR);
        // Zoom in keeps its maximum.
        assert!(v.zoom_to(1e9, Some(2.0), 0.0));
        assert_eq!(v.state().zoom, ZOOM_MAX);
    }
    #[test]
    fn small_follow_snap_and_unchanged_follow_preserve_pause() {
        let mut near = view();
        near.advance(frame(12.029, true, 0.01));
        assert!(!near.state().easing);
        let mut far = view();
        far.advance(frame(12.031, true, 0.01));
        assert!(far.state().easing);
        far.pan(0.0);
        assert!(far.state().paused);
        assert!(!far.set_follow(true));
        assert!(far.state().paused);
        assert!(far.set_follow(false));
        assert!(!far.state().paused);
    }
    #[test]
    fn negative_region_maximum_is_not_silently_seeded_with_zero() {
        let mut v = TimelineViewport::new(2, false, 0.5).unwrap();
        v.resize(5.0, 200.0);
        let f = Advance {
            dt: 0.0,
            length: -12.0,
            play: -10.0,
            running: false,
            region_end: -8.0,
            dragging: false,
            reduced_motion: false,
        };
        v.advance(f);
        v.pan(72.0);
        assert_eq!(v.state().scroll, 2.0);
        v.advance(f);
        assert_eq!(v.state().scroll, 0.0);
        // A mistaken max(...,0) leaves enough synthetic space to retain 2.
        v.pan(72.0);
        v.advance(Advance {
            region_end: 0.0,
            ..f
        });
        assert_eq!(v.state().scroll, 2.0);
    }
    #[test]
    fn signed_zero_survives_observation_and_max_returns_positive_zero() {
        let mut v = view();
        v.advance(frame(-0.0, false, 0.0));
        assert_eq!(v.state().last_play.unwrap().to_bits(), (-0.0_f64).to_bits());
        assert!(v.pan(-0.0));
        assert_eq!(v.state().scroll.to_bits(), 0.0_f64.to_bits());
        assert!(!v.set_split(-0.0));
        assert_eq!(v.state().split, 0.5);
        v.resize(-0.0, -0.0);
        assert_eq!(v.state().width.to_bits(), (-0.0_f64).to_bits());
        assert_eq!(v.state().height.to_bits(), (-0.0_f64).to_bits());
        assert!(!v.zoom_to(2.0, None, 0.0));
    }
}
