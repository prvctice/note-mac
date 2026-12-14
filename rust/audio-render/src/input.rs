//! Borrowed host buses. Empty slices mean silence; populated slices cover the
//! entire output pull. Admission precedes commands and clock advancement.
#[derive(Clone, Copy, Default)]
pub struct InputBuses<'a> {
    /// Audio-file/pad music: after the instrument room, before master EQ/guard.
    pub external: &'a [[f32; 2]],
    /// Live-input monitoring: never enters music capture, meters or room tails.
    pub monitor: &'a [[f32; 2]],
    /// Audio tracks: each track's recorded takes and monitored input enter
    /// that track's strip on its audio-input bus (`note_dsp::instrument::
    /// input_bus`), after `MixerControl::Input` routed it.
    pub tracks: [&'a [[f32; 2]]; crate::TRACKS as usize],
}
impl InputBuses<'_> {
    /// Every bus covers `frames` (or is empty), and the external and
    /// monitor buses are finite. Audio-track samples are not a fault: a
    /// non-finite one (a damaged take, a misbehaving input device) plays
    /// as silence and a wild one is held to [`SAMPLE_LIMIT`], so one bad
    /// sample never stops the renderer.
    pub fn valid(&self, frames: usize) -> bool {
        [self.external, self.monitor]
            .into_iter()
            .chain(self.tracks)
            .all(|bus| bus.is_empty() || bus.len() == frames)
            && [self.external, self.monitor]
                .into_iter()
                .all(|bus| bus.iter().flatten().all(|sample| sample.is_finite()))
    }
    pub(crate) fn external(&self, frame: usize) -> [f32; 2] {
        self.external.get(frame).copied().unwrap_or([0.0; 2])
    }
    pub(crate) fn track(&self, track: usize, frame: usize) -> Option<[f32; 2]> {
        self.tracks[track].get(frame).copied().map(sanitized)
    }
    pub(crate) fn monitor(&self, frame: usize) -> [f32; 2] {
        self.monitor.get(frame).copied().unwrap_or([0.0; 2])
    }
}
/// The largest audio-track sample the renderer takes (about +24 dBFS).
pub const SAMPLE_LIMIT: f32 = 16.0;
fn sanitized(x: [f32; 2]) -> [f32; 2] {
    x.map(|v| {
        if v.is_finite() {
            v.clamp(-SAMPLE_LIMIT, SAMPLE_LIMIT)
        } else {
            0.0
        }
    })
}
