//! The Master strip's loudness reading (ITU-R BS.1770): the finished music as
//! the renderer hands it back (what an export writes, before the monitor level
//! and the click), measured on the control thread. A reading only. It starts
//! over each time the song starts to play, and when another song opens.
use note_dsp::loudness::{Loudness, TruePeak};

/// What the meter reads; `None` where there is nothing to say yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessReading {
    pub integrated: Option<f32>,
    pub short_term: Option<f32>,
    pub true_peak: Option<f32>,
}

pub(super) struct LoudnessMeter {
    rate: f64,
    loudness: Loudness,
    peak: TruePeak,
    playing: bool,
    /// The loudness so far and the frames since it was worked out: it reads
    /// every block again, so a song left looping for hours asks for it twice
    /// a second at most, however often the screen does.
    integrated: Option<f32>,
    since: usize,
}
impl LoudnessMeter {
    pub(super) fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        Self {
            rate,
            loudness: Loudness::new(rate),
            peak: TruePeak::new(),
            playing: false,
            integrated: None,
            since: 0,
        }
    }
    pub(super) fn start_over(&mut self) {
        self.loudness = Loudness::new(self.rate);
        self.peak = TruePeak::new();
        self.integrated = None;
        self.since = 0;
    }
    pub(super) fn follow(&mut self, playing: bool) {
        if playing && !self.playing {
            self.start_over();
        }
        self.playing = playing;
    }
    pub(super) fn push(&mut self, left: &[f32], right: &[f32]) {
        for (&l, &r) in left.iter().zip(right) {
            self.loudness.push(l, r);
            self.peak.push(l, r);
        }
        self.since += left.len();
        if self.since as f64 >= self.rate / 2.0 {
            self.since = 0;
            self.integrated = self.loudness.integrated().map(|v| v as f32);
        }
    }
    pub(super) fn reading(&self) -> LoudnessReading {
        let peak = self.peak.db();
        LoudnessReading {
            integrated: self.integrated,
            short_term: self.loudness.short_term().map(|v| v as f32),
            true_peak: (peak > -100.0).then_some(peak as f32),
        }
    }
}
