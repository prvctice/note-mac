//! The bass that follows the chords (Play → Chords, Bass). One note sounds at
//! a time, only while a chord sounds, between E1 and G2.
//!
//! It is as pure as the performer it listens to. The host asks for its notes
//! after everything the performer does and as it pumps
//! ([`super::Performer::bass`]), and runs them on the same clock. The line is
//! decided by the chord, the beat of the bar and the key alone, so the same
//! playing always gives the same line.
use super::{Chord, Clock, Key, HORIZON, SETTLE};
use serde::{Deserialize, Serialize};

/// How hard it plays beside the hands: at their own strength either bass is
/// louder than the chords it stands under.
const SUPPORT: f64 = 0.7;
/// The lowest and highest notes it plays: E1 and G2.
pub const LOWEST: i32 = 28;
pub const HIGHEST: i32 = 43;
/// Every root sits as near A1 as it can, so a chord always has the same one.
const HOME: i32 = 33;
/// A chord this close to a strong beat (seconds, either side) falls on it. A
/// note replaced this soon was the last chord's, struck on the beat before
/// the new one arrived.
pub const NEAR: f64 = 0.08;
/// A chord this soon after any other beat falls on that one.
const ON_BEAT: f64 = 0.03;
/// Beats closer than this are the same beat.
const SAME: f64 = 1e-6;
/// A recorded bass coming in this soon (beats) keeps this one from starting.
const SOON: f64 = 0.5;
/// How closely (beats) it stops where a recorded one comes in.
const FINE: f64 = 1.0 / 64.0;
/// A beat this far (in beats) from where the clock should be is a jump: the
/// transport was moved.
const JUMP: f64 = 0.1;

/// What the bass plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "BassMode"))]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Off,
    /// The root, struck on each bar and held.
    Root,
    /// The root on 1, the fifth on 3.
    Fifth,
    /// A note on every beat, the last a step from the root.
    Walking,
}
/// The instrument it plays on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "BassSound"))]
#[serde(rename_all = "camelCase")]
pub enum Sound {
    #[default]
    Bass,
    PocketBass,
}
impl Sound {
    /// The stock instrument's id.
    pub fn instrument(self) -> &'static str {
        match self {
            Sound::Bass => "note-bass",
            Sound::PocketBass => "note-pocket-bass",
        }
    }
}

/// Where the bars are: the beats in one, and the loop as its first beat and
/// its length. The clock's beat counts on through the loop's repeats.
#[derive(Clone, Copy, Debug)]
pub struct Meter<'a> {
    pub bar: f64,
    /// The beats of one step of it, what the line walks
    /// ([`crate::signature::TimeSignature::felt`]).
    pub unit: f64,
    pub cycle: Option<(f64, f64)>,
    /// The notes of a bass already recorded, as the ruler's beats from and
    /// to: this one is silent under them.
    pub recorded: &'a [(f64, f64)],
}
/// A beat the line can play on: where it is (the clock's count), which beat
/// of the bar, and how many the bar has.
#[derive(Clone, Copy, Debug)]
struct Step {
    beat: f64,
    index: usize,
    count: usize,
}
impl Step {
    fn strong(&self) -> bool {
        self.index == 0 || (self.count > 2 && self.count % 2 == 0 && self.index == self.count / 2)
    }
    /// The beat the fifth answers the root on: the third, or halfway through
    /// a bar of two or six.
    fn fifth(&self) -> usize {
        match self.count {
            2 => 1,
            6 => 3,
            _ => 2,
        }
    }
}
impl Meter<'_> {
    fn bar(&self) -> f64 {
        if self.bar.is_finite() && self.bar >= 1.0 {
            self.bar
        } else {
            4.0
        }
    }
    fn unit(&self) -> f64 {
        if self.unit.is_finite() && self.unit >= 0.5 {
            self.unit
        } else {
            1.0
        }
    }
    /// How far into its bar the clock's `beat` is.
    fn into_bar(&self, beat: f64) -> f64 {
        self.place(beat).rem_euclid(self.bar())
    }
    /// Where on the ruler the clock's `beat` is.
    fn place(&self, beat: f64) -> f64 {
        match self.cycle {
            Some((start, length)) if length > SAME => start + beat.rem_euclid(length),
            _ => beat,
        }
    }
    /// The step at or just before `beat`.
    fn step(&self, beat: f64) -> Step {
        Step {
            beat,
            index: (self.into_bar(beat + SAME) / self.unit()).floor() as usize,
            count: (self.bar() / self.unit() - SAME).ceil() as usize,
        }
    }
    /// The next beat of a bar after `beat`, or the loop coming round if that
    /// is sooner.
    fn next(&self, beat: f64) -> Step {
        let from = beat + SAME;
        let into = self.into_bar(from);
        let mut ahead = (((into / self.unit()).floor() + 1.0) * self.unit()).min(self.bar()) - into;
        if let Some((start, length)) = self.cycle.filter(|c| c.1 > SAME) {
            ahead = ahead.min(start + length - self.place(from));
        }
        self.step(from + ahead)
    }
    /// Whether the recorded bass sounds at `beat`, or comes in within `soon`.
    fn taken(&self, beat: f64, soon: f64) -> bool {
        if self.recorded.is_empty() {
            return false;
        }
        let at = self.place(beat + SAME);
        // Just before the loop comes round, its first notes come next.
        let round = self.cycle.map_or(at, |c| at - c.1);
        self.recorded
            .iter()
            .any(|(from, to)| [at, round].iter().any(|at| *at < *to && at + soon > *from))
    }
}

/// What the line needs of a chord: pitch classes, and the key when the keys
/// play chords in one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Harmony {
    /// The lowest note of the chord as voiced: its root, or a slash chord's bass.
    bass: i32,
    root: i32,
    third: i32,
    fifth: i32,
    key: Option<Key>,
}
fn class(midi: i32) -> i32 {
    midi.rem_euclid(12)
}
fn range() -> std::ops::RangeInclusive<i32> {
    LOWEST..=HIGHEST
}
impl Harmony {
    pub(super) fn of(chord: &Chord, key: Option<Key>) -> Self {
        let root = chord.root_pc();
        let tone = |among: std::ops::RangeInclusive<i32>, or: i32| {
            class(root + chord.intervals.iter().copied().find(|i| among.contains(i)).unwrap_or(or))
        };
        Self {
            bass: chord.bass_pc(),
            root,
            third: tone(2..=5, 4),
            fifth: tone(6..=8, 7),
            key,
        }
    }
    /// The root as the bass plays it.
    fn low(&self) -> i32 {
        range()
            .filter(|m| class(*m) == self.bass)
            .min_by_key(|m| (m - HOME).abs())
            .unwrap_or(HOME)
    }
    /// The fifth above when it stays out of the top of the range, else below.
    /// A chord on its fifth alternates with its root.
    fn other(&self) -> i32 {
        let low = self.low();
        let wanted = if self.fifth == self.bass { self.root } else { self.fifth };
        let above = (low + 1..=HIGHEST - 3).find(|m| class(*m) == wanted);
        let below = (LOWEST..low).rev().find(|m| class(*m) == wanted);
        above.or(below).unwrap_or(low)
    }
    fn tone(&self, midi: i32) -> bool {
        [self.root, self.third, self.fifth].contains(&class(midi))
    }
    fn scale(&self, midi: i32) -> bool {
        self.key
            .is_some_and(|k| k.steps().contains(&class(midi - i32::from(k.root))))
    }
    /// A walking line's note for beat `index` of a bar of `count`. A low root
    /// jumps up to the fifth and comes down; a high one drops and climbs
    /// back. The last beat is a step from the root: a note of the key, or a
    /// semitone when there is none.
    fn walk(&self, index: usize, count: usize) -> i32 {
        let low = self.low();
        if index == 0 {
            return low;
        }
        let falls = low <= HOME + 2;
        if index + 1 == count {
            let step = if self.key.is_none() {
                low - 1
            } else if falls {
                (low + 1..=HIGHEST).find(|m| self.scale(*m)).unwrap_or(low + 1)
            } else {
                (LOWEST..low).rev().find(|m| self.scale(*m)).unwrap_or(low - 1)
            };
            return if step < LOWEST { low + 1 } else { step };
        }
        let tones: Vec<i32> = if falls {
            (low + 1..=(low + 10).min(HIGHEST)).rev().filter(|m| self.tone(*m)).take(2).collect()
        } else {
            // In a key the climb is the scale from the fifth below.
            let run: Vec<i32> = (LOWEST..low).rev().filter(|m| self.scale(*m)).take(3).collect();
            if count > 3 && run.len() == 3 && self.tone(run[2]) {
                vec![run[2], run[1]]
            } else {
                (LOWEST.max(low - 10)..low).filter(|m| self.tone(*m)).take(2).collect()
            }
        };
        // Counted back from the last beat, so a short bar keeps the note
        // nearest its end and a long one goes round the two.
        match (tones.first(), tones.last()) {
            (Some(first), Some(last)) => if (count - 2 - index) % 2 == 0 { *last } else { *first },
            _ => low,
        }
    }
}

/// The chord sounding: when its first note does, where a recording puts that,
/// and how hard it was played.
#[derive(Clone, Copy, Debug)]
pub(super) struct Heard {
    pub harmony: Harmony,
    pub velocity: f64,
    pub at: f64,
    pub record: f64,
}

/// What the host runs. `at` is when it happens (audio clock), `record` where
/// a recording puts it (the same clock).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    /// A note starts, and the one before it ends there.
    On {
        midi: u8,
        velocity: f64,
        at: f64,
        record: f64,
    },
    /// The note sounding then ends.
    Off { at: f64, record: f64 },
    /// Everything given for later than now is withdrawn. The note sounding
    /// goes on.
    Withdraw,
}

/// A note, or a rest: the recorded bass plays there.
#[derive(Clone, Copy, Debug)]
struct Note {
    midi: i32,
    rest: bool,
    velocity: f64,
    at: f64,
    record: f64,
    /// The beat the line had reached before this note.
    prior: f64,
    /// The new root landing with its chord, not a beat of the line.
    landing: bool,
}
/// The chord followed, and how far the line has been planned.
#[derive(Clone, Copy, Debug)]
struct Line {
    harmony: Harmony,
    mode: Mode,
    sound: Sound,
    /// When the chord's own first note was, to tell a strike that moved.
    chord_at: f64,
    /// The last beat played or passed over.
    reached: f64,
    /// The next note is the root, wherever it falls in the bar.
    owed: bool,
    /// The clock and beat last seen (`None`: stopped).
    seen: Option<(f64, f64)>,
}
#[derive(Clone, Debug, Default)]
pub(super) struct Bassist {
    line: Option<Line>,
    /// The note sounding.
    note: Option<Note>,
    /// Silent under a recorded bass.
    resting: bool,
    /// The notes given to the host that have not started.
    planned: Vec<Note>,
    /// The key was tapped and let go before its chord struck: the chord still
    /// sounds, ending here (and where a recording ends it).
    tapped: Option<(f64, f64)>,
    /// When that short note ends, given to the host with no chord left.
    tail: f64,
}

impl Bassist {
    pub(super) fn playing(&self) -> bool {
        self.line.is_some()
    }
    pub(super) fn tapped(&mut self, end: f64, record: f64) {
        self.tapped = Some((end, record));
    }
    fn strike(&mut self, note: Note, clock: &Clock, out: &mut Vec<Out>) {
        let Note { at, record, .. } = note;
        if !note.rest {
            let midi = note.midi.clamp(LOWEST, HIGHEST) as u8;
            out.push(Out::On { midi, velocity: (note.velocity * SUPPORT).clamp(0.02, 1.0), at, record });
        } else if self.planned.last().map_or(self.note.is_some(), |n| !n.rest) {
            out.push(Out::Off { at, record });
        }
        // One due with the call itself has started: it cannot be withdrawn.
        if at <= clock.now + clock.lead + 1e-6 {
            self.planned.clear();
            self.sounds(note);
        } else {
            self.planned.push(note);
        }
    }
    fn sounds(&mut self, note: Note) {
        self.resting = note.rest;
        self.note = Some(note).filter(|n| !n.rest);
    }
    /// Take back what was planned: the beat to plan again from, and whether a
    /// landing went with it.
    fn withdraw(&mut self, out: &mut Vec<Out>) -> Option<(f64, bool)> {
        let first = self.planned.first().copied()?;
        let landing = self.planned.iter().any(|n| n.landing);
        self.planned.clear();
        out.push(Out::Withdraw);
        Some((first.prior, landing))
    }
    /// The note sounding ends now, never before it began.
    fn let_go(&mut self, clock: &Clock, out: &mut Vec<Out>) {
        let (at, record) = (clock.now, clock.strike.unwrap_or(clock.now));
        let (at, record) = self.note.map_or((at, record), |n| (at.max(n.at), record.max(n.record)));
        out.push(Out::Off { at, record });
    }
    /// The chord ended.
    fn finish(&mut self, clock: &Clock, out: &mut Vec<Out>) {
        let tapped = self.tapped.take();
        if self.line.take().is_none() {
            return;
        }
        let landing = self.planned.first().copied().filter(|n| n.landing && !n.rest);
        out.push(Out::Withdraw);
        self.planned.clear();
        if let (Some(note), Some((end, record))) = (landing, tapped) {
            // The chord it was to land with still sounds, short.
            self.strike(note, clock, out);
            self.planned.clear();
            self.tail = end;
            out.push(Out::Off { at: end, record });
        } else {
            self.let_go(clock, out);
        }
        self.note = None;
        self.resting = false;
    }
    /// The notes due before `clock.now +` [`HORIZON`] with `heard` sounding.
    pub(super) fn follow(
        &mut self,
        heard: Option<Heard>,
        mode: Mode,
        sound: Sound,
        clock: &Clock,
        meter: &Meter,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        while self.planned.first().is_some_and(|n| n.at <= clock.now) {
            let note = self.planned.remove(0);
            self.sounds(note);
        }
        let Some(heard) = heard.filter(|_| mode != Mode::Off) else {
            self.finish(clock, &mut out);
            return out;
        };
        self.tapped = None;
        let spb = clock.spb();
        let harmony = heard.harmony;
        // Where a note played now lands: with the chord, if it is still to
        // sound or has only just.
        let at = heard.at.max(clock.now + clock.lead);
        let record = if at - heard.at <= SETTLE { heard.record } else { clock.strike.unwrap_or(clock.now) };
        let on = clock.beat.map(|b| b + (at - clock.now) / spb);
        let rest = on.is_some_and(|on| meter.taken(on, SOON));
        let root = |prior: f64| Note {
            midi: harmony.low(),
            rest,
            velocity: heard.velocity,
            at,
            record,
            prior,
            landing: true,
        };

        let mut line = match self.line.filter(|l| l.sound == sound) {
            Some(line) => line,
            None => {
                if self.line.take().is_some() || !self.planned.is_empty() {
                    // Another instrument takes over: the first one lets go.
                    out.push(Out::Withdraw);
                    self.let_go(clock, &mut out);
                } else if self.tail > clock.now {
                    // The end of a tapped chord's note is not this one's.
                    out.push(Out::Withdraw);
                }
                self.tail = 0.0;
                self.planned.clear();
                self.note = None;
                self.resting = false;
                Line {
                    harmony,
                    mode,
                    sound,
                    chord_at: heard.at,
                    reached: on.unwrap_or(0.0),
                    owed: false,
                    seen: clock.beat.map(|b| (clock.now, b)),
                }
            }
        };
        let started = clock.beat.is_some() && line.seen.is_none();
        let stopped = clock.beat.is_none() && line.seen.is_some();
        let jumped = match (line.seen, clock.beat) {
            (Some((now, was)), Some(beat)) => (beat - was - (clock.now - now) / spb).abs() > JUMP,
            _ => false,
        };
        line.seen = clock.beat.map(|b| (clock.now, b));
        let rooted = line.harmony.bass != harmony.bass;
        let restruck = (line.chord_at - heard.at).abs() > 1e-9;
        let another = line.mode != mode;
        let mut land = self.note.is_none() && self.planned.is_empty() && !self.resting;
        if rooted
            || another
            || started
            || stopped
            || jumped
            || line.harmony != harmony
            || (restruck && self.planned.iter().any(|n| n.landing))
        {
            if let Some((prior, landing)) = self.withdraw(&mut out) {
                line.reached = prior;
                land |= landing || (self.note.is_none() && !self.resting);
            }
        }
        line.harmony = harmony;
        line.mode = mode;
        line.chord_at = heard.at;
        if let Some(beat) = clock.beat.filter(|_| started || jumped) {
            // A note just struck is the beat the transport starts on.
            let struck = self.note.is_some_and(|n| clock.now - n.at < NEAR);
            line.reached = if struck { beat } else { beat - NEAR / spb };
        }
        if land || rooted {
            let Some(on) = on else {
                self.strike(root(0.0), clock, &mut out);
                line.owed = false;
                self.line = Some(line);
                return out;
            };
            // On its beat (a strong one from a little before to a little
            // after, any other just after), or from silence: with the chord.
            let next = meter.next(on);
            let last = meter.step(on);
            let early = (next.beat - on) * spb;
            let late = (meter.into_bar(on + SAME) % meter.unit()) * spb;
            let counts = early <= NEAR && (next.strong() || self.note.is_none());
            if counts || self.note.is_none() || late <= if last.strong() { NEAR } else { ON_BEAT } {
                self.strike(root(line.reached), clock, &mut out);
                line.reached = if counts { next.beat } else { on };
                line.owed = rest;
            } else {
                line.reached = on;
                line.owed = true;
            }
        } else if clock.beat.is_none() {
            // Stopped: every mode holds the root.
            if self.note.is_none_or(|n| n.midi != harmony.low()) && self.planned.is_empty() {
                self.strike(root(0.0), clock, &mut out);
            }
        } else if another {
            line.owed = self.note.is_some_and(|n| n.midi != harmony.low());
        }
        if let Some(beat) = clock.beat {
            loop {
                let step = meter.next(line.reached);
                // The recorded bass comes in under a note held: it rests.
                let from = line.reached.max(beat);
                let until = step.beat.min(beat + HORIZON / spb);
                if !self.planned.last().map_or(self.note.is_none(), |n| n.rest) && meter.taken(from, until - from) {
                    let mut to = from;
                    while !meter.taken(to, FINE) && to < until {
                        to += FINE;
                    }
                    let at = (clock.now + (to - beat) * spb).max(clock.now);
                    let note = Note { midi: 0, rest: true, velocity: 0.0, at, record: at, prior: line.reached, landing: false };
                    self.strike(note, clock, &mut out);
                    line.owed = true;
                }
                let at = clock.now + (step.beat - beat) * spb;
                if at >= clock.now + HORIZON {
                    break;
                }
                let prior = std::mem::replace(&mut line.reached, step.beat);
                // A host held up goes on from the beat it is at.
                if at < clock.now - NEAR {
                    continue;
                }
                let at = if at < clock.now { clock.now + clock.lead } else { at };
                let midi = match mode {
                    _ if line.owed || step.index == 0 => harmony.low(),
                    Mode::Walking => harmony.walk(step.index, step.count),
                    Mode::Fifth if step.index == step.fifth() => harmony.other(),
                    _ => continue,
                };
                let rest = meter.taken(step.beat, SOON);
                line.owed = rest;
                // The first beat leans, the ones between sit back.
                let touch = if step.index == 0 {
                    1.0
                } else if step.strong() {
                    0.94
                } else {
                    0.88
                };
                self.strike(
                    Note { midi, rest, velocity: heard.velocity * touch, at, record: at, prior, landing: false },
                    clock,
                    &mut out,
                );
            }
        }
        self.line = Some(line);
        out
    }
}

#[cfg(test)]
#[path = "bass_tests.rs"]
mod tests;
