//! Portable metronome cursor. The host supplies audio time and current musical
//! settings, then executes each click before advancing. This lets host callbacks
//! stop or restart the clock without a Rust borrow crossing the boundary.
use crate::transport::TIMING;
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const JOIN_LEAD: f64 = 0.01;

#[derive(Clone, Copy, Debug)]
pub struct GridOrigin {
    pub start: f64,
    pub bpm: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cursor {
    pub next: f64,
    pub beat: f64,
}

#[derive(Debug, Default)]
pub struct Metronome {
    cursor: Cursor,
    free: bool,
    running: bool,
}

impl Metronome {
    pub fn running(&self) -> bool {
        self.running
    }
    pub fn free(&self) -> bool {
        self.running && self.free
    }
    pub fn cursor(&self) -> Cursor {
        self.cursor
    }
    /// A host first reads its grid and checks device availability. Free running
    /// requires an explicit request; a playing grid always provides a clock.
    pub fn can_start(&self, has_grid: bool, request_free: bool) -> bool {
        !self.running && requested(has_grid, request_free)
    }
    /// The mode becomes selected before the host reads the audio clock. The
    /// scheduler is not running until the host successfully creates its timer.
    pub fn select_mode(&mut self, has_grid: bool) {
        self.free = !has_grid;
    }
    pub fn position_start(&mut self, now: f64, grid: Option<GridOrigin>) {
        self.position_start_by(now, grid, 1.0);
    }
    /// The same, clicking every `unit` beats ([`TimeSignature::click`](crate::signature::TimeSignature::click)).
    pub fn position_start_by(&mut self, now: f64, grid: Option<GridOrigin>, unit: f64) {
        if let Some(grid) = grid {
            let beat = ((now + JOIN_LEAD - grid.start) / (60.0 / grid.bpm) / unit).ceil() * unit;
            self.cursor.beat = if beat.is_nan() { beat } else { beat.max(0.0) };
            self.cursor.next = grid.start + self.cursor.beat * 60.0 / grid.bpm;
        } else {
            self.cursor.beat = 0.0;
            self.cursor.next = now + TIMING[5];
        }
    }
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
    }
    /// The host clears its timer first, then commits stop, then cancels pending
    /// metronome effects. Stopping does not discard the last cursor position.
    pub fn stop(&mut self) {
        self.running = false;
        self.free = false;
    }
    pub fn due(&self, until: f64) -> bool {
        self.cursor.next < until
    }
    /// Capture `next` before consulting host tempo: that callback can restart
    /// the metronome. The beat increment observes state after the callback.
    pub fn advance_from(&mut self, next: f64, bpm: f64) {
        self.advance_by(next, bpm, 1.0);
    }
    pub fn advance_by(&mut self, next: f64, bpm: f64, unit: f64) {
        self.cursor.next = next + 60.0 / bpm * unit;
        self.cursor.beat += unit;
    }
}

pub fn horizon(now: f64, ahead: f64) -> f64 {
    now + ahead
}

pub fn requested(has_grid: bool, request_free: bool) -> bool {
    has_grid || request_free
}

pub fn accent(beat: f64, meter: f64, follows_grid: bool) -> bool {
    let meter = if follows_grid {
        meter
    } else {
        let value = if meter == 0.0 || meter.is_nan() {
            4.0
        } else {
            meter
        };
        value.max(1.0)
    };
    beat % meter == 0.0
}

// Numeric WebAssembly adapter. Native hosts use the types and methods above.
#[derive(Default)]
struct Registry {
    next: u32,
    clocks: BTreeMap<u32, Metronome>,
}
thread_local! { static CLOCKS: RefCell<Registry> = RefCell::new(Registry::default()); }
fn with_clock<R: Default>(handle: u32, f: impl FnOnce(&mut Metronome) -> R) -> R {
    CLOCKS.with(|clocks| {
        clocks
            .borrow_mut()
            .clocks
            .get_mut(&handle)
            .map(f)
            .unwrap_or_default()
    })
}
#[no_mangle]
pub extern "C" fn note_metronome_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_metronome_new() -> u32 {
    CLOCKS.with(|clocks| {
        let mut clocks = clocks.borrow_mut();
        clocks.next = clocks.next.checked_add(1).expect("metronome IDs exhausted");
        let id = clocks.next;
        clocks.clocks.insert(id, Metronome::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_metronome_free(handle: u32) {
    CLOCKS.with(|clocks| {
        clocks.borrow_mut().clocks.remove(&handle);
    });
}
#[no_mangle]
pub extern "C" fn note_metronome_live() -> u32 {
    CLOCKS.with(|clocks| clocks.borrow().clocks.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_metronome_running(handle: u32) -> u32 {
    with_clock(handle, |clock| u32::from(clock.running()))
}
#[no_mangle]
pub extern "C" fn note_metronome_is_free(handle: u32) -> u32 {
    with_clock(handle, |clock| u32::from(clock.free()))
}
#[no_mangle]
pub extern "C" fn note_metronome_next(handle: u32) -> f64 {
    with_clock(handle, |clock| clock.cursor().next)
}
#[no_mangle]
pub extern "C" fn note_metronome_beat(handle: u32) -> f64 {
    with_clock(handle, |clock| clock.cursor().beat)
}
#[no_mangle]
pub extern "C" fn note_metronome_requested(grid: u32, free: u32) -> u32 {
    u32::from(requested(grid != 0, free != 0))
}
#[no_mangle]
pub extern "C" fn note_metronome_mode(handle: u32, grid: u32) {
    with_clock(handle, |clock| clock.select_mode(grid != 0));
}
#[no_mangle]
pub extern "C" fn note_metronome_position(handle: u32, now: f64, grid: u32, start: f64, bpm: f64) {
    with_clock(handle, |clock| {
        clock.position_start(now, (grid != 0).then_some(GridOrigin { start, bpm }))
    });
}
#[no_mangle]
pub extern "C" fn note_metronome_set_running(handle: u32, running: u32) {
    with_clock(handle, |clock| clock.set_running(running != 0));
}
#[no_mangle]
pub extern "C" fn note_metronome_stop(handle: u32) {
    with_clock(handle, Metronome::stop);
}
#[no_mangle]
pub extern "C" fn note_metronome_due(handle: u32, until: f64) -> u32 {
    with_clock(handle, |clock| u32::from(clock.due(until)))
}
#[no_mangle]
pub extern "C" fn note_metronome_horizon(now: f64, ahead: f64) -> f64 {
    horizon(now, ahead)
}
#[no_mangle]
pub extern "C" fn note_metronome_accent(beat: f64, meter: f64, grid: u32) -> u32 {
    u32::from(accent(beat, meter, grid != 0))
}
#[no_mangle]
pub extern "C" fn note_metronome_advance(handle: u32, next: f64, bpm: f64) {
    with_clock(handle, |clock| clock.advance_from(next, bpm));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joins_grid_and_keeps_phase() {
        let mut clock = Metronome::default();
        let grid = GridOrigin {
            start: 10.05,
            bpm: 120.0,
        };
        clock.select_mode(true);
        clock.position_start(12.1, Some(grid));
        assert_eq!(
            clock.cursor(),
            Cursor {
                next: 12.55,
                beat: 5.0
            }
        );
        clock.set_running(true);
        assert!(!clock.free());
        assert!(!clock.can_start(true, true));
        let until = horizon(12.5, TIMING[6]);
        assert!(clock.due(until));
        clock.advance_from(clock.cursor().next, grid.bpm);
        assert_eq!(
            clock.cursor(),
            Cursor {
                next: 13.05,
                beat: 6.0
            }
        );
        clock.stop();
        assert!(!clock.running());
        assert_eq!(clock.cursor().beat, 6.0);
    }
    #[test]
    fn free_clock_uses_live_tempo_and_meter() {
        let mut clock = Metronome::default();
        assert!(!clock.can_start(false, false));
        assert!(clock.can_start(false, true));
        clock.select_mode(false);
        clock.position_start(3.0, None);
        assert!(!clock.free());
        clock.set_running(true);
        assert!(clock.free());
        assert_eq!(clock.cursor().next, 3.05);
        clock.advance_from(clock.cursor().next, 100.0);
        clock.advance_from(clock.cursor().next, 150.0);
        assert!((clock.cursor().next - 4.05).abs() < 1e-12);
        assert!(accent(4.0, 0.0, false));
        assert!(accent(4.0, f64::NAN, false));
        assert!(!accent(4.0, 0.0, true));
        assert!(accent(3.0, -2.0, false));
    }
    #[test]
    fn advance_preserves_callback_boundary() {
        let mut clock = Metronome::default();
        clock.select_mode(false);
        clock.position_start(0.0, None);
        let captured = clock.cursor().next;
        clock.position_start(9.0, None);
        clock.advance_from(captured, 120.0);
        assert_eq!(
            clock.cursor(),
            Cursor {
                next: 0.55,
                beat: 1.0
            }
        );
    }
}
