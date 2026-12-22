//! Chords: the chord plate's types and extensions,
//! chords in a key, voicing, the names a chord is shown by, and the chord
//! performer that every player note goes through while chords play.
//!
//! The performer is pure. A host hands it the player's notes and plate keys
//! with its clock ([`Clock`]: the audio clock now, the lead a live note keeps,
//! the tempo and, while the transport runs, its beat) and runs the notes it
//! plans ([`Out`]) on that clock, scheduled ahead like recorded playback. The
//! desktop engine and the website's engine session both drive this one
//! implementation, so the sound, the Display, the scenes and a recording all
//! see the same expanded notes.
use serde::{Deserialize, Serialize};

pub mod bass;

pub const SHARPS: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];
pub const FLATS: [&str; 12] = [
    "C", "D♭", "D", "E♭", "E", "F", "G♭", "G", "A♭", "A", "B♭", "B",
];
/// The name of pitch class `pc`, with sharps or flats.
pub fn pc_name(pc: i32, flats: bool) -> &'static str {
    let pc = pc.rem_euclid(12) as usize;
    if flats {
        FLATS[pc]
    } else {
        SHARPS[pc]
    }
}

/// A chord's quality: the plate's four types, and the augmented triad only
/// a key can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Maj,
    Min,
    Sus,
    Dim,
    Aug,
}
impl Kind {
    fn tones(self) -> [i32; 3] {
        match self {
            Kind::Maj => [0, 4, 7],
            Kind::Min => [0, 3, 7],
            Kind::Sus => [0, 5, 7],
            Kind::Dim => [0, 3, 6],
            Kind::Aug => [0, 4, 8],
        }
    }
    fn number(self) -> u8 {
        self as u8
    }
    fn from_number(n: u8) -> Self {
        match n {
            1 => Kind::Min,
            2 => Kind::Sus,
            3 => Kind::Dim,
            4 => Kind::Aug,
            _ => Kind::Maj,
        }
    }
}
/// The extensions, as bits: the major sixth, the minor seventh, the major
/// seventh and the ninth.
pub const SIX: u8 = 1;
pub const SEVEN: u8 = 2;
pub const MAJ7: u8 = 4;
pub const NINE: u8 = 8;
const EXTENSIONS: [(u8, i32); 4] = [(SIX, 9), (SEVEN, 10), (MAJ7, 11), (NINE, 14)];

/// The plate's keys, in its order: the four types (top row), the four
/// extensions (bottom row), then voicing down and up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "ChordButton"))]
pub enum Button {
    #[serde(rename = "maj")]
    Maj,
    #[serde(rename = "min")]
    Min,
    #[serde(rename = "sus")]
    Sus,
    #[serde(rename = "dim")]
    Dim,
    #[serde(rename = "6")]
    Six,
    #[serde(rename = "7")]
    Seven,
    #[serde(rename = "M7")]
    Maj7,
    #[serde(rename = "9")]
    Nine,
    #[serde(rename = "down")]
    Down,
    #[serde(rename = "up")]
    Up,
}
impl Button {
    pub const ALL: [Button; 10] = [
        Button::Maj,
        Button::Min,
        Button::Sus,
        Button::Dim,
        Button::Six,
        Button::Seven,
        Button::Maj7,
        Button::Nine,
        Button::Down,
        Button::Up,
    ];
    /// Its bit among the eight that light (types 0–3, extensions 4–7).
    fn bit(self) -> u16 {
        1 << (self as u16)
    }
    fn is_type(self) -> bool {
        (self as u8) < 4
    }
    fn is_step(self) -> bool {
        matches!(self, Button::Down | Button::Up)
    }
    pub fn id(self) -> &'static str {
        ["maj", "min", "sus", "dim", "6", "7", "M7", "9", "down", "up"][self as usize]
    }
}
const TYPE_BITS: u16 = 0b1111;
const EXT_BITS: u16 = 0b1111_0000;
const TYPES: [Kind; 4] = [Kind::Maj, Kind::Min, Kind::Sus, Kind::Dim];
fn exts_of(bits: u16) -> u8 {
    ((bits & EXT_BITS) >> 4) as u8
}

/// A key: its root (0–11) and whether it is minor (natural minor) or major.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Key {
    pub root: u8,
    pub minor: bool,
}
impl Key {
    /// Flat keys spell with flats: F, B♭, E♭, A♭ and D♭ major; D, G, C, F,
    /// B♭ and E♭ minor. Every other key spells with sharps.
    pub fn flats(self) -> bool {
        if self.minor {
            matches!(self.root, 0 | 2 | 3 | 5 | 7 | 10)
        } else {
            matches!(self.root, 1 | 3 | 5 | 8 | 10)
        }
    }
    fn steps(self) -> [i32; 7] {
        if self.minor {
            [0, 2, 3, 5, 7, 8, 10]
        } else {
            [0, 2, 4, 5, 7, 9, 11]
        }
    }
}

/// How far the voicing steps: four inversions down or up.
pub const VOICING_MAX: i32 = 4;
/// The playable range a voiced chord is kept inside (the piano's keys).
const LOWEST: i32 = 21;
const HIGHEST: i32 = 108;

/// A chord: its notes as played, its root (the key pressed, or the key's
/// degree it bent to), its quality and intervals above the root, and how
/// its notes are spelled.
#[derive(Clone, Debug, PartialEq)]
pub struct Chord {
    pub midis: Vec<u8>,
    pub root: i32,
    pub kind: Kind,
    pub intervals: Vec<i32>,
    pub flats: bool,
}
/// What decides a chord besides its key: the type and extensions held, the
/// voicing step, the key when every key plays its chord in it (Chords mode),
/// and the spelling.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spec {
    pub kind: Option<Kind>,
    pub exts: u8,
    pub voicing: i32,
    pub key: Option<Key>,
    pub flats: bool,
}

/// The chord a key stacks in a key: the triad in thirds on the scale degree
/// the key bends down to, the 6, 7 and 9 from the scale too (M7 is always a
/// major seventh).
fn in_key(root: i32, key: Key, exts: u8) -> (i32, Kind, Vec<i32>) {
    let steps = key.steps();
    let rel = (root - i32::from(key.root)).rem_euclid(12);
    let mut degree = 6;
    while degree > 0 && steps[degree] > rel {
        degree -= 1;
    }
    let bent = root - (rel - steps[degree]);
    let at = |n: usize| {
        let d = degree + n;
        steps[d % 7] + 12 * (d / 7) as i32 - steps[degree]
    };
    let (third, fifth) = (at(2), at(4));
    let kind = match (third, fifth) {
        (4, 8) => Kind::Aug,
        (4, _) => Kind::Maj,
        (_, 6) => Kind::Dim,
        _ => Kind::Min,
    };
    let mut intervals = vec![0, third, fifth];
    if exts & SIX != 0 {
        intervals.push(at(5));
    }
    if exts & SEVEN != 0 {
        intervals.push(at(6));
    }
    if exts & MAJ7 != 0 {
        intervals.push(11);
    }
    if exts & NINE != 0 {
        intervals.push(at(8));
    }
    (bent, kind, intervals)
}

/// The chord `root` plays under `spec`, or `None` when it plays its one
/// note (no type or extension held, and not Chords mode).
pub fn chord(root: i32, spec: &Spec) -> Option<Chord> {
    let (base, kind, mut intervals) = if let Some(kind) = spec.kind {
        let mut i = kind.tones().to_vec();
        for (bit, interval) in EXTENSIONS {
            if spec.exts & bit != 0 {
                i.push(interval);
            }
        }
        (root, kind, i)
    } else if let Some(key) = spec.key {
        in_key(root, key, spec.exts)
    } else if spec.exts != 0 {
        // An extension alone colours a major triad.
        let mut i = Kind::Maj.tones().to_vec();
        for (bit, interval) in EXTENSIONS {
            if spec.exts & bit != 0 {
                i.push(interval);
            }
        }
        (root, Kind::Maj, i)
    } else {
        return None;
    };
    intervals.sort_unstable();
    intervals.dedup();
    // Close position from the root, then walked one note at a time through
    // the inversions: up moves the lowest note an octave up, down the highest
    // an octave down.
    let mut midis: Vec<i32> = intervals.iter().map(|i| base + i).collect();
    let voicing = spec.voicing.clamp(-VOICING_MAX, VOICING_MAX);
    for _ in 0..voicing.max(0) {
        let low = midis.remove(0);
        let top = *midis.last().unwrap_or(&low);
        midis.push(low + 12 * ((top - low + 1) as f64 / 12.0).ceil().max(1.0) as i32);
    }
    for _ in 0..(-voicing).max(0) {
        let high = midis.pop().unwrap();
        let bottom = *midis.first().unwrap_or(&high);
        midis.insert(0, high - 12 * ((high - bottom + 1) as f64 / 12.0).ceil().max(1.0) as i32);
    }
    // Kept to the playable keys: the whole chord moves by octaves.
    while midis.iter().any(|m| *m < LOWEST) && midis.iter().all(|m| *m + 12 <= HIGHEST) {
        midis.iter_mut().for_each(|m| *m += 12);
    }
    while midis.iter().any(|m| *m > HIGHEST) && midis.iter().all(|m| *m - 12 >= LOWEST) {
        midis.iter_mut().for_each(|m| *m -= 12);
    }
    let midis = midis.into_iter().filter(|m| (0..=127).contains(m)).map(|m| m as u8).collect();
    Some(Chord {
        midis,
        root: base,
        kind,
        intervals,
        flats: spec.flats,
    })
}

impl Chord {
    pub fn root_pc(&self) -> i32 {
        self.root.rem_euclid(12)
    }
    pub fn bass_pc(&self) -> i32 {
        self.midis.first().map_or(self.root_pc(), |m| i32::from(*m) % 12)
    }
    /// Its names, longest first: "Dm7/A", then shorter ones for a narrow
    /// window ("Cmaj7" → "CM7"), the last without the bass.
    pub fn forms(&self) -> Vec<String> {
        names(self.root_pc(), self.kind, &self.intervals, self.bass_pc(), self.flats)
    }
    pub fn name(&self) -> String {
        self.forms().remove(0)
    }
    /// The shortest name, without the bass (a key's label: "B°", "CM7").
    pub fn short(&self) -> String {
        self.forms().pop().unwrap_or_default()
    }
    /// Its notes' names, lowest first.
    pub fn notes(&self) -> Vec<&'static str> {
        self.midis.iter().map(|m| pc_name(i32::from(*m), self.flats)).collect()
    }
}

fn names(root: i32, kind: Kind, intervals: &[i32], bass: i32, flats: bool) -> Vec<String> {
    let has = |n: i32| intervals.iter().any(|i| *i != 0 && i % 12 == n % 12);
    let six = has(9) && kind != Kind::Dim;
    let seven = has(10);
    let maj7 = has(11);
    let nine = has(2);
    let (q, short): (&str, &str) = match kind {
        Kind::Maj => match () {
            _ if seven && maj7 => ("7(M7)", "7(M7)"),
            _ if nine && seven => if six { ("13", "13") } else { ("9", "9") },
            _ if nine && maj7 => if six { ("maj13", "M13") } else { ("maj9", "M9") },
            _ if six && nine => ("6/9", "6/9"),
            _ if six && seven => ("7(13)", "7(13)"),
            _ if six && maj7 => ("maj7(13)", "M7(13)"),
            _ if seven => ("7", "7"),
            _ if maj7 => ("maj7", "M7"),
            _ if six => ("6", "6"),
            _ if nine => ("add9", "add9"),
            _ => ("", ""),
        },
        Kind::Min => match () {
            _ if nine && seven => if six { ("m13", "m13") } else { ("m9", "m9") },
            _ if nine && maj7 => ("m(maj9)", "mM9"),
            _ if six && nine => ("m6/9", "m6/9"),
            _ if seven => if six { ("m7(13)", "m7(13)") } else { ("m7", "m7") },
            _ if maj7 => ("m(maj7)", "mM7"),
            _ if six => ("m6", "m6"),
            _ if nine => ("m(add9)", "madd9"),
            _ => ("m", "m"),
        },
        Kind::Sus => match () {
            _ if nine && seven => ("9sus4", "9sus4"),
            _ if seven => ("7sus4", "7sus4"),
            _ if maj7 => ("maj7sus4", "M7sus4"),
            _ if six => ("6sus4", "6sus4"),
            _ if nine => ("sus4(add9)", "sus4add9"),
            _ => ("sus4", "sus4"),
        },
        // Dim with 6: the sixth a diminished seventh above the root makes the
        // full diminished seventh.
        Kind::Dim => match () {
            _ if has(9) => if nine { ("°9", "°9") } else { ("°7", "°7") },
            _ if seven => if nine { ("ø9", "ø9") } else { ("ø7", "ø7") },
            _ if maj7 => ("°(maj7)", "°M7"),
            _ if nine => ("°(add9)", "°add9"),
            _ => ("°", "°"),
        },
        Kind::Aug => match () {
            _ if seven => ("+7", "+7"),
            _ if maj7 => ("+(maj7)", "+M7"),
            _ => ("+", "+"),
        },
    };
    // Tones a key adds that the names above do not say (a ♭9 or ♭13 in a mode).
    let mut colour = String::new();
    if has(1) {
        colour.push_str("(♭9)");
    }
    if has(8) && kind != Kind::Aug {
        colour.push_str("(♭13)");
    }
    let r = pc_name(root, flats);
    let slash = if bass != root {
        format!("/{}", pc_name(bass, flats))
    } else {
        String::new()
    };
    let mut forms = vec![
        format!("{r}{q}{colour}{slash}"),
        format!("{r}{short}{colour}{slash}"),
        format!("{r}{short}{colour}"),
    ];
    forms.dedup();
    let mut seen = Vec::new();
    forms.retain(|f| {
        if seen.contains(f) {
            false
        } else {
            seen.push(f.clone());
            true
        }
    });
    forms
}

/// The chord each degree of a key plays (Chords mode), as the keys show it:
/// C major → C Dm Em F G Am B°. `(pitch class, name)` in scale order.
pub fn key_chords(key: Key, exts: u8) -> Vec<(u8, String)> {
    key.steps()
        .iter()
        .map(|step| {
            let root = 60 + i32::from(key.root) + step;
            let spec = Spec {
                key: Some(key),
                exts,
                flats: key.flats(),
                ..Spec::default()
            };
            let c = chord(root, &spec).expect("a key's degree has a chord");
            (root.rem_euclid(12) as u8, c.short())
        })
        .collect()
}

// ===== The performer.

/// How a held chord plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "ChordPerformance"))]
#[serde(rename_all = "camelCase")]
pub enum Performance {
    /// Every note at once.
    #[default]
    Chord,
    /// Low to high, a few milliseconds apart.
    Strum,
    /// A strum with a human's uneven timing and touch.
    Slop,
    /// One note after another on the tempo grid, up and round while held.
    Arp,
    /// The whole chord in one of the fixed rhythms, on the grid.
    Pattern,
    /// A fast sweep up through the chord's tones over two or three octaves.
    Harp,
}
impl Performance {
    fn cycles(self) -> bool {
        matches!(self, Performance::Arp | Performance::Pattern)
    }
}
/// The performance's rate: the grid step of Arp and Pattern, and how fast
/// Strum, Slop and Harp run (1/8 the slowest).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "ChordRate"))]
pub enum Rate {
    #[serde(rename = "1/8")]
    Eighth,
    #[serde(rename = "1/8T")]
    EighthTriplet,
    #[default]
    #[serde(rename = "1/16")]
    Sixteenth,
    #[serde(rename = "1/16T")]
    SixteenthTriplet,
    #[serde(rename = "1/32")]
    ThirtySecond,
}
impl Rate {
    /// The grid step in beats.
    pub fn beats(self) -> f64 {
        match self {
            Rate::Eighth => 0.5,
            Rate::EighthTriplet => 1.0 / 3.0,
            Rate::Sixteenth => 0.25,
            Rate::SixteenthTriplet => 1.0 / 6.0,
            Rate::ThirtySecond => 0.125,
        }
    }
    /// Seconds between a strum's notes (a strum is fast at any tempo).
    pub fn strum(self) -> f64 {
        match self {
            Rate::Eighth => 0.040,
            Rate::EighthTriplet => 0.032,
            Rate::Sixteenth => 0.025,
            Rate::SixteenthTriplet => 0.020,
            Rate::ThirtySecond => 0.015,
        }
    }
    /// Seconds between a harp sweep's notes.
    pub fn sweep(self) -> f64 {
        match self {
            Rate::Eighth => 0.045,
            Rate::EighthTriplet => 0.038,
            Rate::Sixteenth => 0.030,
            Rate::SixteenthTriplet => 0.024,
            Rate::ThirtySecond => 0.018,
        }
    }
}
/// The fixed rhythms of Pattern: each a bar of sixteen steps of the rate
/// (sixteenths at 1/16), as `(step, length in steps, accent)`. Every hit
/// plays the whole chord, whatever its size.
pub const PATTERNS: [(&str, &[(u8, f64, bool)]); 8] = [
    ("Eighths", &[(0, 1.6, true), (2, 1.6, false), (4, 1.6, false), (6, 1.6, false), (8, 1.6, true), (10, 1.6, false), (12, 1.6, false), (14, 1.6, false)]),
    ("Offbeats", &[(2, 1.2, true), (6, 1.2, false), (10, 1.2, true), (14, 1.2, false)]),
    ("Charleston", &[(0, 2.5, true), (3, 2.0, false), (8, 2.5, true), (11, 2.0, false)]),
    ("Tresillo", &[(0, 2.6, true), (3, 2.6, false), (6, 1.6, false), (8, 2.6, true), (11, 2.6, false), (14, 1.6, false)]),
    ("Stabs", &[(0, 0.8, true), (4, 0.8, false), (8, 0.8, true), (12, 0.8, false)]),
    ("Ballad", &[(0, 7.6, true), (8, 3.6, false), (12, 3.6, false)]),
    ("Bossa", &[(0, 1.5, true), (3, 1.5, false), (6, 1.5, false), (10, 1.5, true), (13, 1.5, false)]),
    ("Push", &[(0, 1.6, true), (3, 0.8, false), (6, 1.6, false), (7, 0.8, false), (10, 1.6, true), (14, 1.6, false)]),
];

/// The page's settings (Play → Chords and Key mode), as the page sends and
/// keeps them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "ChordSettings"))]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The plate is shown (it shows with the keys: the rail's keys key): its
    /// keys, the number row and the MIDI keyboard's low octave play it.
    pub shown: bool,
    /// Key mode Chords: every key plays its chord in the key.
    pub key_mode: bool,
    /// The key (Play → Key & tempo): root 0–11 and scale id.
    pub root: u8,
    pub scale: String,
    pub performance: Performance,
    pub rate: Rate,
    /// 1 or 2 octaves (Strum and Arp add the chord an octave up; Harp
    /// sweeps three octaves instead of two).
    pub range: u8,
    /// Pattern's rhythm, 0–7 ([`PATTERNS`]).
    pub pattern: u8,
    /// Play style Latch: a tap of a type or extension keeps it on until it
    /// is tapped again (or another type is).
    pub latch: bool,
    /// The MIDI keyboard's lowest octave plays the plate.
    pub low_octave: bool,
    /// The bass under the chords, and the instrument it plays on.
    pub bass: bass::Mode,
    pub bass_sound: bass::Sound,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            shown: false,
            key_mode: false,
            root: 0,
            scale: "chromatic".into(),
            performance: Performance::Chord,
            rate: Rate::Sixteenth,
            range: 1,
            pattern: 0,
            latch: false,
            low_octave: false,
            bass: bass::Mode::Off,
            bass_sound: bass::Sound::Bass,
        }
    }
}
impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.root %= 12;
        self.range = self.range.clamp(1, 2);
        self.pattern = self.pattern.min(PATTERNS.len() as u8 - 1);
        self
    }
    pub fn key(&self) -> Key {
        Key {
            root: self.root % 12,
            minor: self.scale.to_ascii_lowercase().contains("minor"),
        }
    }
}

/// The MIDI keyboard's low octave, C2–B2 (MIDI 36–47: the lowest octave of
/// a 49- or 61-key keyboard): its white keys are the plate's in order (C D E
/// F = Maj Min Sus Dim, G A B = 6 7 M7), A♯ is 9, C♯ and D♯ step the
/// voicing down and up. F♯ and G♯ play nothing.
pub const LOW_OCTAVE: std::ops::RangeInclusive<u8> = 36..=47;
fn low_button(midi: u8) -> Option<Button> {
    match midi % 12 {
        0 => Some(Button::Maj),
        2 => Some(Button::Min),
        4 => Some(Button::Sus),
        5 => Some(Button::Dim),
        7 => Some(Button::Six),
        9 => Some(Button::Seven),
        11 => Some(Button::Maj7),
        10 => Some(Button::Nine),
        1 => Some(Button::Down),
        3 => Some(Button::Up),
        _ => None,
    }
}

/// The host's clock for one call: the audio clock now (seconds), the lead a
/// live note keeps, the tempo, and the transport's beat now while it runs.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub now: f64,
    pub lead: f64,
    pub bpm: f64,
    pub beat: Option<f64>,
    /// Where the press was heard, for a recording (the host's strike); the
    /// clock now when it has none.
    pub strike: Option<f64>,
}
impl Clock {
    fn spb(&self) -> f64 {
        60.0 / self.bpm.clamp(20.0, 400.0)
    }
}
/// How far ahead a cycling performance plans its notes.
pub const HORIZON: f64 = 0.12;
/// How long the last type stays current after the plate and the keys are
/// all let go (seconds): a hand moving to its next chord is still playing
/// the last one's type.
pub const TYPE_GRACE: f64 = 0.25;
/// Two fingers landing this close together (seconds) are one gesture: a type
/// just after a key's strike reshapes that strike instead of striking again,
/// and a key struck mid-change on the remembered type waits this long for
/// its new type.
pub const SETTLE: f64 = 0.035;
/// How long a key sounds when it was tapped and let go while its strike
/// waited (seconds): a short note, never silence.
pub const TAP: f64 = 0.1;

/// A note the host runs. `at` is when it sounds (audio clock); `record`
/// where a recording puts it (the same clock).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    On {
        chord: u32,
        midi: u8,
        velocity: f64,
        at: f64,
        record: f64,
    },
    Off {
        chord: u32,
        midi: u8,
        at: f64,
        record: f64,
    },
    /// The chord ends: its notes still to come are withdrawn, and the ones
    /// it is sounding let go now.
    End { chord: u32 },
    /// The key's own note, which the host's path played (the performer gave
    /// it back: no plate key held), lets go now: a chord took the key over.
    /// The host leaves the pitch alone while a chord sounds it.
    Lift { midi: u8 },
}

#[derive(Clone, Debug)]
struct Active {
    id: u32,
    input: u8,
    velocity: f64,
    chord: Option<Chord>,
    /// The notes the performance walks (the chord, with its octave for 2 oct).
    notes: Vec<u8>,
    performance: Performance,
    /// The next grid step's sound time, and which step it is.
    next: f64,
    step: u64,
    /// When it struck (the clock's now, plus any settle wait) and when its
    /// first note sounds: later than the live lead while it waits.
    struck: f64,
    start: f64,
    /// The key's own note the host is still sounding as this chord's (a
    /// chord that took a bare key over keeps its pitch rather than strike
    /// it twice).
    own: Option<u8>,
    /// The key's first sound (a re-strike's key has already sounded): let go
    /// while it waits, it still plays, short.
    fresh: bool,
    /// When its last planned note starts.
    until: f64,
    /// The chord this re-strike replaces: it sounds on until this one
    /// starts, and ends with it if this one is withdrawn.
    retire: Option<u32>,
    /// When its first note sounds, and where a recording puts it.
    heard: (f64, f64),
}

/// A key the host plays as its own note (nothing on the plate), still held.
#[derive(Clone, Copy, Debug)]
struct Bare {
    input: u8,
    velocity: f64,
    at: f64,
}

/// The chord performer: the plate's state, the settings, and the chords
/// sounding.
#[derive(Clone, Debug, Default)]
pub struct Performer {
    settings: Settings,
    /// How many sources hold each plate key (computer keys, the MIDI low
    /// octave).
    held: [u8; 8],
    latched: u16,
    voicing: i32,
    active: Vec<Active>,
    /// The MIDI low-octave keys down as plate keys (so a release ends what
    /// its press began, even if the settings changed between).
    low_down: u16,
    /// Low-octave keys lifted under the pedal: their later release is the
    /// plate's too.
    low_up: u16,
    next_id: u32,
    seed: u64,
    revision: u64,
    /// When each type last went down: the most recent one lit plays.
    stamps: [u64; 4],
    stamp: u64,
    /// The type played last: it stays current with no type held while a
    /// key is held, and for [`TYPE_GRACE`] after everything is let go.
    remembered: Option<Kind>,
    /// When the plate's types and the keys were last all let go.
    idle_since: f64,
    /// Keys the host plays as their own notes, held.
    bare: Vec<Bare>,
    /// Keys held whose chord a newer key replaced: they sound nothing, and
    /// their release does nothing.
    quiet: Vec<u8>,
    bass: bass::Bassist,
}

/// What the Display and the plate show: the chord sounding last, the plate
/// keys lit and the voicing step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub chord: Option<FaceChord>,
    pub plate: u16,
    pub voicing: i8,
}
/// A chord in a copyable form (the native visual lane's events are `Copy`):
/// enough to name it again ([`Face::readout`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceChord {
    pub root: i8,
    pub kind: u8,
    pub intervals: u32,
    pub flats: bool,
    pub notes: [u8; 16],
    pub count: u8,
}
impl FaceChord {
    fn of(c: &Chord) -> Self {
        let mut notes = [0u8; 16];
        let count = c.midis.len().min(16);
        notes[..count].copy_from_slice(&c.midis[..count]);
        Self {
            root: c.root_pc() as i8,
            kind: c.kind.number(),
            intervals: c.intervals.iter().filter(|i| (0..32).contains(*i)).fold(0, |m, i| m | 1 << i),
            flats: c.flats,
            notes,
            count: count as u8,
        }
    }
    pub fn chord(&self) -> Chord {
        Chord {
            midis: self.notes[..usize::from(self.count)].to_vec(),
            root: i32::from(self.root),
            kind: Kind::from_number(self.kind),
            intervals: (0..32).filter(|i| self.intervals & (1 << i) != 0).collect(),
            flats: self.flats,
        }
    }
}
/// The face as the page reads it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "ChordReadout"))]
#[serde(rename_all = "camelCase")]
pub struct Readout {
    /// The chord's names, longest first (empty: no chord sounds).
    pub forms: Vec<String>,
    /// Its notes' names, lowest first.
    pub notes: Vec<String>,
    /// Its notes.
    pub midis: Vec<u8>,
    /// The plate keys lit (held or latched), by id ("maj" … "9").
    pub plate: Vec<String>,
    pub voicing: i8,
}
impl Face {
    pub fn readout(&self) -> Readout {
        let chord = self.chord.map(|c| c.chord());
        Readout {
            forms: chord.as_ref().map_or_else(Vec::new, |c| c.forms()),
            notes: chord.as_ref().map_or_else(Vec::new, |c| c.notes().into_iter().map(str::to_owned).collect()),
            midis: chord.as_ref().map_or_else(Vec::new, |c| c.midis.clone()),
            plate: Button::ALL[..8].iter().filter(|b| self.plate & b.bit() != 0).map(|b| b.id().to_owned()).collect(),
            voicing: self.voicing,
        }
    }
}

impl Performer {
    pub fn new() -> Self {
        Self {
            seed: 0x9E37_79B9_7F4A_7C15,
            ..Self::default()
        }
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    /// Changes with every change the face could show.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    fn lit(&self) -> u16 {
        let held = (0..8).filter(|i| self.held[*i] > 0).fold(0u16, |m, i| m | 1 << i);
        if self.settings.shown {
            held | self.latched
        } else {
            0
        }
    }
    /// The most recent type lit (held or latched).
    fn kind_lit(&self) -> Option<Kind> {
        let bits = self.lit();
        (0..4)
            .filter(|i| bits & (1 << i) != 0)
            .max_by_key(|i| self.stamps[*i])
            .map(|i| TYPES[i])
    }
    /// Whether any key is held (sounding, replaced, or the host's own).
    fn letters_held(&self) -> bool {
        !self.active.is_empty() || !self.bare.is_empty() || !self.quiet.is_empty()
    }
    /// The remembered type goes once everything has been let go for
    /// [`TYPE_GRACE`].
    fn expire(&mut self, now: f64) {
        if self.kind_lit().is_none() && !self.letters_held() && now - self.idle_since >= TYPE_GRACE {
            self.remembered = None;
        }
    }
    /// Something was let go: when nothing is held any more, the grace starts.
    fn went_idle(&mut self, now: f64) {
        if self.kind_lit().is_none() && !self.letters_held() {
            self.idle_since = now;
        }
    }
    /// What a key pressed now plays, and whether its type is the remembered
    /// one (no type held: the hand is changing chords).
    fn spec_at(&self, now: f64) -> (Spec, bool) {
        let bits = self.lit();
        let key = self.settings.key();
        let mut kind = self.kind_lit();
        let mut remembered = false;
        if kind.is_none()
            && self.settings.shown
            && (self.letters_held() || now - self.idle_since < TYPE_GRACE)
        {
            kind = self.remembered;
            remembered = kind.is_some();
        }
        let spec = Spec {
            kind,
            exts: exts_of(bits),
            voicing: if self.settings.shown { self.voicing } else { 0 },
            key: self.settings.key_mode.then_some(key),
            flats: key.flats(),
        };
        (spec, remembered)
    }
    /// Whether the player's keys go through the performer (the plate is
    /// shown, or Chords mode): the host hands it every key then.
    pub fn listens(&self) -> bool {
        self.settings.shown || self.settings.key_mode
    }
    pub fn face(&self) -> Face {
        let chord = self
            .active
            .iter()
            .rev()
            .find_map(|a| a.chord.as_ref())
            .map(FaceChord::of);
        Face {
            chord,
            plate: self.lit(),
            voicing: if self.settings.shown { self.voicing as i8 } else { 0 },
        }
    }
    /// New settings. The plate's latches go when it is hidden or Hold is
    /// chosen; a change re-voices the chords held.
    pub fn configure(&mut self, settings: Settings, clock: &Clock) -> Vec<Out> {
        let settings = settings.sanitized();
        if settings == self.settings {
            return Vec::new();
        }
        if !settings.latch || !settings.shown {
            self.latched = 0;
        }
        if !settings.shown {
            self.held = [0; 8];
            self.remembered = None;
            self.bare.clear();
        }
        let changed_play = settings.performance != self.settings.performance
            || settings.range != self.settings.range
            || settings.rate != self.settings.rate;
        self.settings = settings;
        self.revision += 1;
        if !changed_play {
            return self.revoice(clock, false);
        }
        // A new performance starts the held keys again in it.
        let (spec, _) = self.spec_at(clock.now);
        let mut out = Vec::new();
        for a in std::mem::take(&mut self.active) {
            out.extend(self.end(&a));
            let chord = chord(i32::from(a.input), &spec);
            out.extend(self.strike(a.input, a.velocity, chord, clock, 0.0, None, false));
        }
        out
    }
    /// Whether `midi` from the MIDI keyboard plays the plate now (the low
    /// octave, while the plate is shown and Low octave plays chords is on).
    pub fn low_key(&self, midi: u8) -> bool {
        self.settings.shown && self.settings.low_octave && LOW_OCTAVE.contains(&midi)
    }
    /// Whether `midi` went down as a plate key and is still down (its
    /// release is the plate's, whatever the settings now).
    pub fn low_held(&self, midi: u8) -> bool {
        LOW_OCTAVE.contains(&midi) && (self.low_down | self.low_up) & (1 << (midi - 36)) != 0
    }
    /// A MIDI low-octave key down or up, as the plate's key.
    pub fn low(&mut self, midi: u8, down: bool, clock: &Clock) -> Vec<Out> {
        if !LOW_OCTAVE.contains(&midi) {
            return Vec::new();
        }
        let bit = 1u16 << (midi - 36);
        if down {
            self.low_down |= bit;
        } else if self.low_down & bit == 0 {
            return Vec::new();
        } else {
            self.low_down &= !bit;
            self.low_up |= bit;
        }
        match low_button(midi) {
            Some(button) => self.plate(button, down, false, clock),
            None => Vec::new(),
        }
    }
    /// A low-octave key's release (after its lift, or with it): `None` when it
    /// was not a plate key.
    pub fn low_end(&mut self, midi: u8, clock: &Clock) -> Option<Vec<Out>> {
        if !self.low_held(midi) {
            return None;
        }
        let out = self.low(midi, false, clock);
        self.low_up &= !(1u16 << (midi - 36));
        Some(out)
    }
    /// A plate key: down or up from a key held (the number row, the MIDI low
    /// octave), or `tap` (a pointer: it latches, one hand on the mouse).
    ///
    /// A key going down changes the chord held (the most recent type wins);
    /// a key let go never strikes: what is still held plays the next key.
    pub fn plate(&mut self, button: Button, down: bool, tap: bool, clock: &Clock) -> Vec<Out> {
        if !self.settings.shown {
            return Vec::new();
        }
        self.expire(clock.now);
        if button.is_step() {
            if !down {
                return Vec::new();
            }
            let step = if button == Button::Up { 1 } else { -1 };
            let next = (self.voicing + step).clamp(-VOICING_MAX, VOICING_MAX);
            if next == self.voicing {
                return Vec::new();
            }
            self.voicing = next;
            self.revision += 1;
            return self.revoice(clock, false);
        }
        let index = button as usize;
        let before = self.lit();
        if tap || self.settings.latch {
            if down {
                if self.latched & button.bit() != 0 {
                    self.latched &= !button.bit();
                } else {
                    if button.is_type() {
                        self.latched &= !TYPE_BITS;
                    }
                    self.latched |= button.bit();
                }
            }
        } else if down {
            self.held[index] = self.held[index].saturating_add(1);
        } else {
            self.held[index] = self.held[index].saturating_sub(1);
        }
        if down && button.is_type() {
            self.stamp += 1;
            self.stamps[index] = self.stamp;
        }
        let after = self.lit();
        if after == before {
            return Vec::new();
        }
        self.revision += 1;
        if let Some(kind) = self.kind_lit() {
            self.remembered = Some(kind);
        }
        if after & !before == 0 {
            // Only let go: nothing strikes.
            self.went_idle(clock.now);
            return Vec::new();
        }
        if self.active.is_empty() {
            return self.take_bare(clock);
        }
        self.revoice(clock, true)
    }
    /// A type or extension down with no chord sounding: the key the host is
    /// playing as its own note (the newest) becomes the chord. Just after
    /// the key (the two fingers landing together, either first) it keeps its
    /// note and the chord's others join it; later it strikes as the chord
    /// after [`SETTLE`] (a new key landing first takes the type instead).
    fn take_bare(&mut self, clock: &Clock) -> Vec<Out> {
        let Some(bare) = self.bare.last().copied() else {
            return Vec::new();
        };
        let (spec, _) = self.spec_at(clock.now);
        let Some(chord) = chord(i32::from(bare.input), &spec) else {
            return Vec::new();
        };
        self.bare.pop();
        let keep = self.settings.performance == Performance::Chord
            && clock.now - bare.at <= SETTLE
            && chord.midis.contains(&bare.input);
        let mut out = Vec::new();
        let (own, wait) = if keep {
            (Some(bare.input), 0.0)
        } else {
            out.push(Out::Lift { midi: bare.input });
            (None, SETTLE)
        };
        out.extend(self.strike(bare.input, bare.velocity, Some(chord), clock, wait, own, false));
        out
    }
    /// Every plate key and chord let go (the player's release: focus lost, a
    /// new instrument). The latches stay.
    pub fn release_all(&mut self) -> Vec<Out> {
        self.held = [0; 8];
        self.low_down = 0;
        self.low_up = 0;
        let mut out = Vec::new();
        for a in std::mem::take(&mut self.active) {
            out.extend(self.end(&a));
        }
        self.bare.clear();
        self.quiet.clear();
        self.remembered = None;
        self.revision += 1;
        out
    }
    fn uniform(&mut self) -> f64 {
        // xorshift64*: the same slop for the same presses (renders repeat).
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn walk(&self, chord: &Option<Chord>, input: u8, performance: Performance) -> Vec<u8> {
        let base: Vec<u8> = chord.as_ref().map_or_else(|| vec![input], |c| c.midis.clone());
        let octaves = match performance {
            Performance::Harp => 1 + self.settings.range,
            Performance::Strum | Performance::Slop | Performance::Arp | Performance::Pattern => self.settings.range,
            Performance::Chord => 1,
        };
        let mut notes = Vec::new();
        for o in 0..octaves {
            for m in &base {
                let n = u16::from(*m) + 12 * u16::from(o);
                if n <= HIGHEST as u16 && !notes.contains(&(n as u8)) {
                    notes.push(n as u8);
                }
            }
        }
        notes.sort_unstable();
        notes
    }
    /// A key pressed (`input`, its MIDI note, as normalized). `None`: it
    /// plays its own note as it always has (the host's own path).
    ///
    /// One chord sounds from the keys at a time: a new key's chord replaces
    /// the one sounding, and the older key, still held, stays quiet. With no
    /// type held but one remembered (the hand changing chords), the strike
    /// waits up to [`SETTLE`] for the new type before it plays the old.
    pub fn press(&mut self, input: u8, velocity: f64, clock: &Clock) -> Option<Vec<Out>> {
        if !self.listens() {
            return None;
        }
        self.expire(clock.now);
        let mut out = self.forget(input);
        let velocity = velocity.clamp(0.0, 1.0);
        let (spec, remembered) = self.spec_at(clock.now);
        let chord = chord(i32::from(input), &spec);
        if chord.is_none() && out.is_empty() {
            if self.settings.shown {
                self.bare.push(Bare { input, velocity, at: clock.now });
            }
            return None;
        }
        for a in std::mem::take(&mut self.active) {
            out.extend(self.end(&a));
            self.quiet.push(a.input);
        }
        let wait = if remembered { SETTLE } else { 0.0 };
        out.extend(self.strike(input, velocity, chord, clock, wait, None, true));
        Some(out)
    }
    /// A key starts its chord (`None`: its one note) `wait` after the live
    /// lead. `own`: the key's note the host already sounds, kept (not struck
    /// again). `fresh`: the key's first sound (not a re-strike).
    fn strike(
        &mut self,
        input: u8,
        velocity: f64,
        chord: Option<Chord>,
        clock: &Clock,
        wait: f64,
        own: Option<u8>,
        fresh: bool,
    ) -> Vec<Out> {
        let performance = if chord.is_some() { self.settings.performance } else { Performance::Chord };
        let notes = self.walk(&chord, input, performance);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        let start = clock.now + clock.lead + wait;
        let record = clock.strike.unwrap_or(clock.now) + wait;
        let mut active = Active {
            id,
            input,
            velocity,
            chord,
            notes: notes.clone(),
            performance,
            next: start,
            step: 0,
            struck: clock.now + wait,
            start,
            own,
            fresh,
            until: start,
            retire: None,
            heard: (start, record),
        };
        let mut out = Vec::new();
        let on = |out: &mut Vec<Out>, midi: u8, velocity: f64, offset: f64| {
            out.push(Out::On {
                chord: id,
                midi,
                velocity: velocity.clamp(0.02, 1.0),
                at: start + offset,
                record: record + offset,
            })
        };
        match performance {
            Performance::Chord => {
                for m in notes.iter().filter(|m| Some(**m) != own) {
                    on(&mut out, *m, velocity, 0.0);
                }
            }
            Performance::Strum | Performance::Harp => {
                let gap = if performance == Performance::Harp {
                    self.settings.rate.sweep()
                } else {
                    self.settings.rate.strum()
                };
                for (i, m) in notes.iter().enumerate() {
                    // A sweep's notes soften a little as they climb.
                    let v = if performance == Performance::Harp {
                        velocity * (1.0 - 0.25 * i as f64 / notes.len().max(1) as f64)
                    } else {
                        velocity
                    };
                    on(&mut out, *m, v, gap * i as f64);
                }
            }
            Performance::Slop => {
                let gap = self.settings.rate.strum();
                let mut offset = 0.006 * self.uniform();
                for m in &notes {
                    let touch = 1.0 + 0.24 * (self.uniform() - 0.6);
                    on(&mut out, *m, velocity * touch, offset);
                    offset += gap * (0.55 + 0.9 * self.uniform());
                }
            }
            Performance::Arp | Performance::Pattern => {
                // On the next grid step while the transport runs (at once
                // within 30 ms of the last); immediately when it is stopped.
                if let Some(beat) = clock.beat {
                    let step = self.step_beats(performance);
                    let spb = clock.spb();
                    let at_beat = beat + (clock.lead + wait) / spb;
                    let mut index = (at_beat / step).ceil();
                    if (at_beat - (index - 1.0) * step) * spb < 0.03 {
                        index -= 1.0;
                    }
                    active.next = (clock.now + (index * step - beat) * spb).max(start);
                    active.heard = (active.next, active.next);
                    // A pattern keeps its place in the bar; an arp starts
                    // from its lowest note.
                    if performance == Performance::Pattern {
                        active.step = index.max(0.0) as u64;
                    }
                }
            }
        }
        active.until = out
            .iter()
            .filter_map(|o| match o {
                Out::On { at, .. } => Some(*at),
                _ => None,
            })
            .fold(start, f64::max);
        self.active.push(active);
        self.revision += 1;
        out.extend(self.tick(clock));
        out
    }
    /// A chord ends, and the key's own note it kept with it (and the chord
    /// it was to replace).
    fn end(&self, a: &Active) -> Vec<Out> {
        let mut out = vec![Out::End { chord: a.id }];
        if let Some(chord) = a.retire {
            out.push(Out::End { chord });
        }
        if let Some(midi) = a.own {
            out.push(Out::Lift { midi });
        }
        out
    }
    /// A key pressed again before its release: whatever it played ends.
    fn forget(&mut self, input: u8) -> Vec<Out> {
        self.quiet.retain(|i| *i != input);
        self.bare.retain(|b| b.input != input);
        match self.active.iter().position(|a| a.input == input) {
            Some(at) => {
                let a = self.active.remove(at);
                self.revision += 1;
                self.end(&a)
            }
            None => Vec::new(),
        }
    }
    fn step_beats(&self, _performance: Performance) -> f64 {
        self.settings.rate.beats()
    }
    /// A key let go. `None`: not a key the performer plays (the host's own
    /// path ends it). A key whose chord a newer key replaced ends nothing
    /// (`Some` and empty): the newer chord sounds on. A key tapped while its
    /// first strike waited still plays it, [`TAP`] long; a re-strike still
    /// waiting is withdrawn (the key has sounded already).
    pub fn release(&mut self, input: u8, clock: &Clock) -> Option<Vec<Out>> {
        let out = if let Some(at) = self.active.iter().position(|a| a.input == input) {
            let a = self.active.remove(at);
            self.revision += 1;
            let waiting = a.start > clock.now + clock.lead + 1e-9;
            Some(if waiting && a.fresh {
                // Its planned notes stand (an arp's first step carries its
                // own end); the struck ones end short.
                let end = a.until + TAP;
                let record = clock.strike.unwrap_or(clock.now) + (end - clock.now - clock.lead);
                self.bass.tapped(end, record);
                if a.performance.cycles() {
                    Vec::new()
                } else {
                    a.notes
                        .iter()
                        .filter(|m| Some(**m) != a.own)
                        .map(|m| Out::Off { chord: a.id, midi: *m, at: end, record })
                        .collect()
                }
            } else {
                self.end(&a)
            })
        } else if let Some(at) = self.quiet.iter().position(|i| *i == input) {
            self.quiet.remove(at);
            Some(Vec::new())
        } else if let Some(at) = self.bare.iter().position(|b| b.input == input) {
            self.bare.remove(at);
            None
        } else {
            return None;
        };
        self.went_idle(clock.now);
        out
    }
    /// The plate, voicing or settings changed: each chord held takes its new
    /// shape. A struck chord (Chord, Strum, Slop, Harp) plays again in it; a
    /// cycling one goes on with the new notes from its next step. `settle`: a
    /// plate key went down, so a chord struck within [`SETTLE`] (one gesture)
    /// is reshaped in place, its shared notes kept, rather than struck twice;
    /// a later one re-strikes [`SETTLE`] ahead, so a new key landing in time
    /// takes the type instead and only it is heard. A key's first strike
    /// still waiting strikes now in the new shape; a re-strike still waiting
    /// keeps its moment.
    fn revoice(&mut self, clock: &Clock, settle: bool) -> Vec<Out> {
        let (spec, _) = self.spec_at(clock.now);
        let mut out = Vec::new();
        let mut again = Vec::new();
        let range = self.settings.range;
        for a in &mut self.active {
            let chord = chord(i32::from(a.input), &spec);
            let waiting = a.start - (clock.now + clock.lead);
            if waiting > 1e-9 {
                again.push((a.id, if a.fresh { 0.0 } else { waiting }));
                continue;
            }
            if chord == a.chord {
                continue;
            }
            if a.performance.cycles() {
                a.notes = {
                    let base: Vec<u8> = chord.as_ref().map_or_else(|| vec![a.input], |c| c.midis.clone());
                    let mut notes = Vec::new();
                    for o in 0..range {
                        for m in &base {
                            let n = u16::from(*m) + 12 * u16::from(o);
                            if n <= HIGHEST as u16 && !notes.contains(&(n as u8)) {
                                notes.push(n as u8);
                            }
                        }
                    }
                    notes.sort_unstable();
                    notes
                };
                a.chord = chord;
            } else if settle && a.performance == Performance::Chord && clock.now - a.struck <= SETTLE {
                // One gesture: the notes it drops let go, the new ones join.
                let notes: Vec<u8> = chord.as_ref().map_or_else(|| vec![a.input], |c| c.midis.clone());
                let at = clock.now + clock.lead;
                let record = clock.strike.unwrap_or(clock.now);
                for m in a.notes.iter().filter(|m| !notes.contains(m) && Some(**m) != a.own) {
                    out.push(Out::Off { chord: a.id, midi: *m, at, record });
                }
                if let Some(own) = a.own.filter(|o| !notes.contains(o)) {
                    out.push(Out::Lift { midi: own });
                    a.own = None;
                }
                for m in notes.iter().filter(|m| !a.notes.contains(m) && Some(**m) != a.own) {
                    out.push(Out::On {
                        chord: a.id,
                        midi: *m,
                        velocity: a.velocity.clamp(0.02, 1.0),
                        at,
                        record,
                    });
                }
                a.notes = notes;
                a.chord = chord;
                a.struck = clock.now;
            } else {
                again.push((a.id, if settle { SETTLE } else { 0.0 }));
            }
        }
        for (id, wait) in again {
            let Some(at) = self.active.iter().position(|a| a.id == id) else {
                continue;
            };
            let a = self.active.remove(at);
            let start = clock.now + clock.lead + wait;
            let retire = if a.start > clock.now + clock.lead + 1e-9 {
                // Still waiting: withdrawn, and what it replaces sounds on.
                out.push(Out::End { chord: a.id });
                a.retire
            } else if wait > 0.0 && a.own.is_none() && a.until + 1e-9 < start {
                // Sounding: it lets go as the re-strike starts, so the held
                // chord never drops out while it waits.
                let record = clock.strike.unwrap_or(clock.now) + wait;
                out.extend(a.notes.iter().map(|m| Out::Off { chord: a.id, midi: *m, at: start, record }));
                Some(a.id)
            } else {
                out.extend(self.end(&a));
                None
            };
            let chord = chord(i32::from(a.input), &spec);
            out.extend(self.strike(a.input, a.velocity, chord, clock, wait, None, false));
            if let Some(new) = self.active.last_mut() {
                new.retire = retire;
            }
        }
        self.revision += 1;
        out
    }
    /// The notes of the cycling performances due before `clock.now +`
    /// [`HORIZON`]. A host calls this as it pumps.
    pub fn tick(&mut self, clock: &Clock) -> Vec<Out> {
        let until = clock.now + HORIZON;
        let spb = clock.spb();
        let pattern = PATTERNS[usize::from(self.settings.pattern) % PATTERNS.len()].1;
        let rate = self.settings.rate.beats();
        let mut out = Vec::new();
        for a in &mut self.active {
            if !a.performance.cycles() || a.notes.is_empty() {
                continue;
            }
            let step_seconds = rate * spb;
            // Never plan behind the clock (a host held up still plays on).
            if a.next < clock.now {
                a.next = clock.now + clock.lead;
            }
            while a.next < until {
                let at = a.next;
                match a.performance {
                    Performance::Arp => {
                        let len = a.notes.len() as u64;
                        let midi = a.notes[(a.step % len) as usize];
                        let accent = if a.step % len == 0 { 1.08 } else { 1.0 };
                        out.push(Out::On { chord: a.id, midi, velocity: (a.velocity * accent).min(1.0), at, record: at });
                        let end = at + step_seconds * 0.85;
                        out.push(Out::Off { chord: a.id, midi, at: end, record: end });
                    }
                    Performance::Pattern => {
                        let position = (a.step % 16) as u8;
                        if let Some((_, length, accent)) = pattern.iter().find(|(s, _, _)| *s == position) {
                            let v = a.velocity * if *accent { 1.0 } else { 0.86 };
                            let end = at + step_seconds * length;
                            for m in &a.notes {
                                out.push(Out::On { chord: a.id, midi: *m, velocity: v, at, record: at });
                            }
                            for m in &a.notes {
                                out.push(Out::Off { chord: a.id, midi: *m, at: end, record: end });
                            }
                        }
                    }
                    _ => {}
                }
                a.step += 1;
                a.next = match clock.beat {
                    // Kept on the transport's grid: the next step's beat,
                    // rounded to the grid, at the tempo now.
                    Some(beat) => {
                        let b = beat + (at - clock.now) / spb + rate;
                        let grid = (b / rate).round() * rate;
                        clock.now + (grid - beat) * spb
                    }
                    None => at + step_seconds,
                };
                if a.next <= at {
                    a.next = at + step_seconds;
                }
            }
        }
        out
    }
    /// Whether a cycling performance is playing (the host keeps pumping it).
    pub fn cycling(&self) -> bool {
        self.active.iter().any(|a| a.performance.cycles())
    }
    /// The bass's notes under the chord sounding ([`bass`]), due before
    /// `clock.now +` [`HORIZON`]. A host asks after everything else the
    /// performer does, and as it pumps while [`Performer::bass_follows`].
    pub fn bass(&mut self, clock: &Clock, meter: &bass::Meter) -> Vec<bass::Out> {
        let key = self.settings.key_mode.then(|| self.settings.key());
        let heard = self.active.iter().rev().find_map(|a| {
            Some(bass::Heard {
                harmony: bass::Harmony::of(a.chord.as_ref()?, key),
                velocity: a.velocity,
                at: a.heard.0,
                record: a.heard.1,
            })
        });
        self.bass.follow(heard, self.settings.bass, self.settings.bass_sound, clock, meter)
    }
    /// Whether the bass has a chord to follow, or one to end.
    pub fn bass_follows(&self) -> bool {
        self.settings.bass != bass::Mode::Off || self.bass.playing()
    }
}

// ===== WebAssembly: the page asks for names (the keys' chord labels in
// Chords mode); `music.rs` exports the request lanes.

/// The chords of a key as JSON `[[pc, name], …]` (`music.rs` request kind 5).
pub fn key_chords_json(root: u8, minor: bool, exts: u8) -> String {
    serde_json::to_string(&key_chords(Key { root: root % 12, minor }, exts)).unwrap_or_else(|_| "[]".into())
}

/// What the page's screen shows (Play → Chords): the notes these settings
/// play from Dm7 held on D3 for one bar of four beats, stopped, at `bpm`, as
/// `(midi, from, to)` in beats. The performer itself plays it on a fake
/// clock, so the picture is what the keys will do.
pub fn preview(settings: &Settings, bpm: f64) -> Vec<(u8, f64, f64)> {
    const BAR: f64 = 4.0;
    let bpm = bpm.clamp(20.0, 400.0);
    let spb = 60.0 / bpm;
    let mut performer = Performer::new();
    let mut clock = Clock { now: 0.0, lead: 0.0, bpm, beat: None, strike: None };
    performer.configure(Settings { shown: true, key_mode: false, latch: false, ..settings.clone() }, &clock);
    let mut outs = performer.plate(Button::Min, true, false, &clock);
    outs.extend(performer.plate(Button::Seven, true, false, &clock));
    outs.extend(performer.press(50, 0.8, &clock).unwrap_or_default());
    let mut t = 0.0;
    while t < BAR * spb {
        t += 0.005;
        clock.now = t;
        outs.extend(performer.tick(&clock));
    }
    let mut open: Vec<(u8, f64)> = Vec::new();
    let mut notes = Vec::new();
    for out in outs {
        match out {
            Out::On { midi, at, .. } if at < BAR * spb => open.push((midi, at / spb)),
            Out::Off { midi, at, .. } => {
                if let Some(i) = open.iter().position(|(m, _)| *m == midi) {
                    let (m, from) = open.remove(i);
                    notes.push((m, from, (at / spb).min(BAR)));
                }
            }
            _ => {}
        }
    }
    notes.extend(open.into_iter().map(|(m, from)| (m, from, BAR)));
    notes.sort_by(|a, b| a.1.total_cmp(&b.1));
    notes
}
/// [`preview`] as JSON `[[midi, from, to], …]` (`music.rs` request kind 6:
/// the settings' JSON in the text lane, the tempo as the value).
pub fn preview_json(settings: &str, bpm: f64) -> String {
    let settings: Settings = serde_json::from_str(settings).unwrap_or_default();
    serde_json::to_string(&preview(&settings.sanitized(), bpm)).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec(kind: Option<Kind>, exts: u8, voicing: i32) -> Spec {
        Spec { kind, exts, voicing, key: None, flats: false }
    }
    fn names(c: &Chord) -> Vec<&'static str> {
        c.notes()
    }
    const D3: i32 = 50;
    #[test]
    fn the_preview_is_what_the_performer_plays() {
        let at = |performance, rate, range| Settings { performance, rate, range, ..Settings::default() };
        let chord = preview(&at(Performance::Chord, Rate::Sixteenth, 1), 120.0);
        assert_eq!(chord.iter().map(|n| n.0).collect::<Vec<_>>().len(), 4);
        assert!(chord.iter().all(|n| n.1 < 0.01 && n.2 == 4.0));
        let arp = preview(&at(Performance::Arp, Rate::Sixteenth, 2), 120.0);
        assert_eq!(arp.len(), 16);
        assert_eq!(arp.iter().take(8).map(|n| n.0).collect::<Vec<_>>(), [50, 53, 57, 60, 62, 65, 69, 72]);
        assert!((arp[1].1 - 0.25).abs() < 0.03);
    }
    #[test]
    fn chords_have_their_notes_names_and_voicings() {
        let dm7 = chord(D3, &spec(Some(Kind::Min), SEVEN, 0)).unwrap();
        assert_eq!(names(&dm7), ["D", "F", "A", "C"]);
        assert_eq!(dm7.name(), "Dm7");
        let v2 = chord(D3, &spec(Some(Kind::Min), SEVEN, 2)).unwrap();
        assert_eq!(v2.midis, [57, 60, 62, 65]);
        assert_eq!(v2.name(), "Dm7/A");
        assert_eq!(chord(D3, &spec(Some(Kind::Min), SEVEN, 1)).unwrap().name(), "Dm7/F");
        assert_eq!(chord(D3, &spec(Some(Kind::Min), SEVEN, -1)).unwrap().midis, [48, 50, 53, 57]);
        assert_eq!(names(&chord(48, &spec(Some(Kind::Sus), 0, 0)).unwrap()), ["C", "F", "G"]);
        assert_eq!(chord(48, &spec(Some(Kind::Dim), 0, 0)).unwrap().name(), "C°");
        assert_eq!(chord(48, &spec(Some(Kind::Dim), SIX, 0)).unwrap().name(), "C°7");
        assert_eq!(chord(48, &spec(Some(Kind::Dim), SEVEN, 0)).unwrap().name(), "Cø7");
        assert_eq!(chord(48, &spec(Some(Kind::Maj), MAJ7, 0)).unwrap().name(), "Cmaj7");
        assert_eq!(names(&chord(48, &spec(Some(Kind::Maj), SEVEN | NINE, 0)).unwrap()), ["C", "E", "G", "A♯", "D"]);
        assert_eq!(chord(48, &spec(Some(Kind::Maj), NINE, 0)).unwrap().name(), "Cadd9");
        assert_eq!(chord(48, &spec(Some(Kind::Min), MAJ7, 0)).unwrap().name(), "Cm(maj7)");
        // An extension alone colours a major triad.
        assert_eq!(chord(48, &spec(None, SEVEN, 0)).unwrap().name(), "C7");
        assert_eq!(chord(48, &spec(None, 0, 0)), None);
        let c = |k: Key, e: u8| key_chords(k, e).into_iter().map(|(_, n)| n).collect::<Vec<_>>();
        assert_eq!(c(Key { root: 0, minor: false }, 0), ["C", "Dm", "Em", "F", "G", "Am", "B°"]);
        assert_eq!(c(Key { root: 0, minor: false }, SEVEN), ["CM7", "Dm7", "Em7", "FM7", "G7", "Am7", "Bø7"]);
        // Flat keys spell with flats (owner-agreed).
        assert_eq!(c(Key { root: 2, minor: true }, 0), ["Dm", "E°", "F", "Gm", "Am", "B♭", "C"]);
        assert_eq!(c(Key { root: 5, minor: false }, 0), ["F", "Gm", "Am", "B♭", "C", "Dm", "E°"]);
        let key = Some(Key { root: 0, minor: false });
        let in_c = |root| chord(root, &Spec { key, ..Spec::default() }).unwrap();
        assert_eq!(names(&in_c(55)), ["G", "B", "D"]);
        // An out-of-key key bends down to the nearest key note.
        assert_eq!(in_c(54).name(), "F");
    }
    #[test]
    fn voicing_stays_on_the_keys() {
        let high = chord(105, &spec(Some(Kind::Maj), SEVEN | NINE, 4)).unwrap();
        assert!(high.midis.iter().all(|m| (21..=108).contains(m)), "{:?}", high.midis);
        let low = chord(22, &spec(Some(Kind::Min), 0, -4)).unwrap();
        assert!(low.midis.iter().all(|m| (21..=108).contains(m)), "{:?}", low.midis);
        let face = FaceChord::of(&high);
        assert_eq!(face.chord().forms(), high.forms());
        assert_eq!(face.chord().midis, high.midis);
    }
    fn clock(now: f64, beat: Option<f64>) -> Clock {
        Clock { now, lead: 0.01, bpm: 120.0, beat, strike: None }
    }
    fn settings(performance: Performance) -> Settings {
        Settings { shown: true, performance, ..Settings::default() }
    }
    fn ons(out: &[Out]) -> Vec<(u8, f64)> {
        out.iter()
            .filter_map(|o| match o {
                Out::On { midi, at, .. } => Some((*midi, *at)),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn a_plate_type_and_a_key_play_the_chord_and_letting_go_ends_it() {
        let mut p = Performer::new();
        let c = clock(1.0, None);
        p.configure(settings(Performance::Chord), &c);
        assert!(p.press(62, 0.8, &c).is_none(), "no type held: the key's own note");
        assert!(p.release(62, &c).is_none(), "the host ends its own note");
        assert!(p.plate(Button::Min, true, false, &c).is_empty());
        assert!(p.plate(Button::Seven, true, false, &c).is_empty());
        let out = p.press(62, 0.8, &c).unwrap();
        assert_eq!(ons(&out), [(62, 1.01), (65, 1.01), (69, 1.01), (72, 1.01)]);
        assert_eq!(p.face().readout().forms[0], "Dm7");
        assert_eq!(p.face().readout().plate, ["min", "7"]);
        // Voicing up re-voices the held chord: D F A C → F A C D.
        let out = p.plate(Button::Up, true, false, &c);
        assert!(matches!(out[0], Out::End { .. }));
        assert_eq!(ons(&out).iter().map(|o| o.0).collect::<Vec<_>>(), [65, 69, 72, 74]);
        assert_eq!(p.face().readout().forms[0], "Dm7/F");
        let out = p.release(62, &c).unwrap();
        assert!(matches!(out[..], [Out::End { .. }]));
        assert!(p.release(62, &c).is_none());
        // Latch: a tap keeps a type; another type replaces it.
        p.plate(Button::Maj, true, true, &c);
        p.plate(Button::Min, false, false, &c);
        p.plate(Button::Seven, false, false, &c);
        assert_eq!(p.face().readout().plate, ["maj"]);
        p.plate(Button::Sus, true, true, &c);
        assert_eq!(p.face().readout().plate, ["sus"]);
    }
    /// What a host makes of the performer's notes, by the clock: the notes
    /// heard (one planned later and withdrawn first is never heard), the
    /// pitches sounding, and the keys the host played as their own notes.
    #[derive(Default)]
    struct Sim {
        p: Performer,
        /// (chord, midi, at, on)
        planned: Vec<(u32, u8, f64, bool)>,
        /// Notes heard in order: `None` is the host's own note for a key.
        heard: Vec<(Option<u32>, u8)>,
        sounding: Vec<(Option<u32>, u8)>,
    }
    const LEAD: f64 = 0.01;
    impl Sim {
        fn new(performance: Performance) -> Self {
            let mut p = Performer::new();
            p.configure(settings(performance), &clock(0.0, None));
            Self { p, ..Self::default() }
        }
        fn advance(&mut self, t: f64) {
            let due = t + LEAD + 1e-9;
            self.planned.sort_by(|a, b| a.2.total_cmp(&b.2).then(b.3.cmp(&a.3)));
            let (now, later): (Vec<_>, Vec<_>) = self.planned.drain(..).partition(|n| n.2 <= due);
            self.planned = later;
            for (chord, midi, _, on) in now {
                if on {
                    self.heard.push((Some(chord), midi));
                    self.sounding.push((Some(chord), midi));
                } else if let Some(i) = self.sounding.iter().position(|s| *s == (Some(chord), midi)) {
                    self.sounding.remove(i);
                }
            }
        }
        fn run(&mut self, t: f64, out: &[Out]) {
            for o in out {
                match *o {
                    Out::On { chord, midi, at, .. } => self.planned.push((chord, midi, at, true)),
                    Out::Off { chord, midi, at, .. } => self.planned.push((chord, midi, at, false)),
                    Out::End { chord } => {
                        self.advance(t);
                        self.planned.retain(|n| n.0 != chord);
                        self.sounding.retain(|s| s.0 != Some(chord));
                    }
                    Out::Lift { midi } => self.sounding.retain(|s| *s != (None, midi)),
                }
            }
        }
        fn key(&mut self, t: f64, input: u8, down: bool) -> Option<Vec<Out>> {
            self.advance(t);
            let c = clock(t, None);
            let out = if down { self.p.press(input, 0.8, &c) } else { self.p.release(input, &c) };
            match &out {
                Some(out) => self.run(t, out),
                None if down => {
                    self.heard.push((None, input));
                    self.sounding.push((None, input));
                }
                None => self.sounding.retain(|s| *s != (None, input)),
            }
            out
        }
        fn plate(&mut self, t: f64, button: Button, down: bool) -> Vec<Out> {
            self.advance(t);
            let out = self.p.plate(button, down, false, &clock(t, None));
            self.run(t, &out);
            out
        }
        /// The pitches sounding at `t`, lowest first.
        fn pitches(&mut self, t: f64) -> Vec<u8> {
            self.advance(t);
            let mut v: Vec<u8> = self.sounding.iter().map(|s| s.1).collect();
            v.sort_unstable();
            v.dedup();
            v
        }
        /// The strikes heard: each chord's notes in the order heard (a key's
        /// own note is a strike of its own).
        fn strikes(&self) -> Vec<Vec<u8>> {
            let mut groups: Vec<(Option<u32>, Vec<u8>)> = Vec::new();
            for (chord, midi) in &self.heard {
                match groups.iter_mut().find(|g| chord.is_some() && g.0 == *chord) {
                    Some(g) => g.1.push(*midi),
                    None => groups.push((*chord, vec![*midi])),
                }
            }
            groups.into_iter().map(|g| g.1).collect()
        }
        fn bare_heard(&self) -> bool {
            self.heard.iter().any(|h| h.0.is_none())
        }
    }
    const C4: u8 = 60;
    const E4: u8 = 64;
    const A4: u8 = 69;
    const C_MAJ: [u8; 3] = [60, 64, 67];
    const C_SUS: [u8; 3] = [60, 65, 67];
    const E_MAJ: [u8; 3] = [64, 68, 71];
    const A_MAJ: [u8; 3] = [69, 73, 76];
    const A_SUS: [u8; 3] = [69, 74, 76];
    #[test]
    fn lifting_maj_then_pressing_sus_within_the_grace_strikes_c_sus_once() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        assert!(s.plate(1.3, Button::Maj, false).is_empty(), "letting the type go strikes nothing");
        assert_eq!(s.pitches(1.3), C_MAJ);
        s.plate(1.4, Button::Sus, true);
        assert_eq!(s.pitches(1.5), C_SUS);
        assert_eq!(s.strikes(), [C_MAJ.to_vec(), C_SUS.to_vec()]);
        assert!(!s.bare_heard(), "no bare note");
        s.key(2.0, C4, false);
        s.plate(2.0, Button::Sus, false);
        assert!(s.pitches(3.0).is_empty());
    }
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Key(u8, bool),
        Type(Button, bool),
    }
    /// C major (1 held, then C) changed to A sus by the steps; ends on A sus
    /// with no bare note and, when it is all let go, nothing sounding.
    fn change(steps: &[(f64, Step)]) -> Sim {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        for (t, step) in steps {
            match *step {
                Step::Key(k, down) => {
                    s.key(*t, k, down);
                }
                Step::Type(b, down) => {
                    s.plate(*t, b, down);
                }
            }
        }
        assert_eq!(s.pitches(2.0), A_SUS, "{steps:?}");
        assert!(!s.bare_heard(), "{steps:?}: {:?}", s.heard);
        s.key(2.0, A4, false);
        s.plate(2.0, Button::Sus, false);
        assert!(s.pitches(3.0).is_empty(), "{steps:?}");
        assert!(s.planned.is_empty(), "{steps:?}");
        s
    }
    #[test]
    fn a_two_finger_change_lands_on_a_sus_in_every_order() {
        use Step::*;
        let one = |steps: &[(f64, Step)]| change(steps).strikes();
        let (c, a_sus) = (C_MAJ.to_vec(), A_SUS.to_vec());
        // Lift the type, lift the key, land the key, land the type: the key
        // waits for its type, so one strike.
        let s = one(&[(1.30, Type(Button::Maj, false)), (1.32, Key(C4, false)), (1.35, Key(A4, true)), (1.37, Type(Button::Sus, true))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        // Lift the key, lift the type, land the type, land the key.
        let s = one(&[(1.30, Key(C4, false)), (1.32, Type(Button::Maj, false)), (1.35, Type(Button::Sus, true)), (1.37, Key(A4, true))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        // Both lifted together, both landing together, either first.
        let s = one(&[(1.30, Key(C4, false)), (1.30, Type(Button::Maj, false)), (1.35, Key(A4, true)), (1.355, Type(Button::Sus, true))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        let s = one(&[(1.30, Type(Button::Maj, false)), (1.30, Key(C4, false)), (1.35, Type(Button::Sus, true)), (1.355, Key(A4, true))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        // The new key lands before the old one lifts, the type just after:
        // A strikes on the old type and its type reshapes it (C♯ lets go, D
        // joins); no second strike.
        let s = one(&[(1.30, Key(A4, true)), (1.31, Key(C4, false)), (1.32, Type(Button::Sus, true)), (1.33, Type(Button::Maj, false))]);
        assert_eq!(s, [c.clone(), vec![69, 73, 76, 74]]);
        let s = one(&[(1.30, Key(A4, true)), (1.31, Type(Button::Sus, true)), (1.32, Type(Button::Maj, false)), (1.33, Key(C4, false))]);
        assert_eq!(s, [c.clone(), vec![69, 73, 76, 74]]);
        // The new type lands while the old key is still down, the new key
        // within the settle (or the old key lifts first): the held key's
        // re-strike is withdrawn unheard, and A sus is the one strike.
        let no_c_sus = |steps: &[(f64, Step)]| {
            let s = change(steps);
            assert!(!s.heard.iter().any(|h| h.1 == 65), "{steps:?}: C sus heard {:?}", s.heard);
            s.strikes()
        };
        let s = no_c_sus(&[(1.30, Type(Button::Sus, true)), (1.32, Key(A4, true)), (1.33, Key(C4, false)), (1.34, Type(Button::Maj, false))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        let s = no_c_sus(&[(1.30, Type(Button::Sus, true)), (1.305, Key(A4, true)), (1.31, Type(Button::Maj, false)), (1.31, Key(C4, false))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        let s = no_c_sus(&[(1.30, Type(Button::Sus, true)), (1.31, Key(C4, false)), (1.32, Type(Button::Maj, false)), (1.40, Key(A4, true))]);
        assert_eq!(s, [c.clone(), a_sus.clone()]);
        // The old key stays down past the settle: that is a colour change
        // under it (C sus), then the key moves.
        let s = one(&[(1.30, Type(Button::Sus, true)), (1.32, Type(Button::Maj, false)), (1.38, Key(C4, false)), (1.40, Key(A4, true))]);
        assert_eq!(s, [c.clone(), C_SUS.to_vec(), a_sus.clone()]);
        // Slow hands: the old type lifted long before the key moves; the
        // key held keeps the type current, and the grace runs from the key's
        // release.
        let s = one(&[(1.30, Type(Button::Maj, false)), (1.80, Key(C4, false)), (1.90, Key(A4, true)), (1.92, Type(Button::Sus, true))]);
        assert_eq!(s, [c, a_sus]);
    }
    #[test]
    fn a_key_struck_mid_change_with_no_new_type_plays_the_old_one_after_the_settle() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        s.key(1.3, C4, false);
        s.plate(1.3, Button::Maj, false);
        let out = s.key(1.4, A4, true).unwrap();
        // Only this strike waits, and only for the settle window.
        assert_eq!(ons(&out).iter().map(|o| o.1).collect::<Vec<_>>(), [1.4 + LEAD + SETTLE; 3]);
        assert_eq!(s.pitches(1.4 + SETTLE + 0.001), A_MAJ);
        assert_eq!(s.strikes(), [C_MAJ.to_vec(), A_MAJ.to_vec()]);
    }
    #[test]
    fn a_key_tapped_while_its_strike_waits_still_sounds_short() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        s.key(1.3, C4, false);
        s.plate(1.3, Button::Maj, false);
        // A tap inside the grace: its strike waits, and the key is up first.
        s.key(1.4, A4, true);
        let out = s.key(1.41, A4, false).unwrap();
        assert!(!out.iter().any(|o| matches!(o, Out::End { .. })), "never withdrawn: {out:?}");
        let at = 1.4 + LEAD + SETTLE;
        assert_eq!(s.pitches(at - LEAD + 0.001), A_MAJ, "it sounds at the end of the window");
        assert!(s.pitches(at + TAP + 0.001 - LEAD).is_empty(), "short");
        assert!(s.planned.is_empty());
        assert_eq!(s.strikes(), [C_MAJ.to_vec(), A_MAJ.to_vec()]);
    }
    #[test]
    fn a_type_pressed_while_another_is_held_changes_the_chord_after_the_settle() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        let out = s.plate(1.3, Button::Sus, true);
        assert!(!out.iter().any(|o| matches!(o, Out::End { .. })), "{out:?}");
        let at = 1.3 + LEAD + SETTLE;
        assert_eq!(ons(&out), [(60, at), (65, at), (67, at)]);
        assert_eq!(s.pitches(1.32), C_MAJ, "the held chord sounds on while the re-strike waits");
        assert_eq!(s.pitches(at - LEAD), C_SUS);
        // Letting either go changes nothing sounding.
        assert!(s.plate(1.4, Button::Maj, false).is_empty());
        assert_eq!(s.strikes(), [C_MAJ.to_vec(), C_SUS.to_vec()]);
    }
    #[test]
    fn letting_go_of_a_type_never_strikes() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.plate(1.0, Button::Sus, true);
        s.key(1.1, C4, true);
        assert_eq!(s.pitches(1.2), C_SUS, "the most recent type plays");
        assert!(s.plate(1.3, Button::Sus, false).is_empty());
        assert_eq!(s.pitches(1.3), C_SUS);
        // Maj, still held, plays the next key.
        s.key(1.4, E4, true);
        assert_eq!(s.pitches(1.5), E_MAJ);
        assert!(s.plate(1.6, Button::Maj, false).is_empty());
        assert!(s.p.plate(Button::Seven, false, false, &clock(1.7, None)).is_empty());
        assert_eq!(s.strikes(), [C_SUS.to_vec(), E_MAJ.to_vec()]);
    }
    #[test]
    fn a_second_key_replaces_the_first_and_letting_it_go_does_not_bring_it_back() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        s.key(1.2, E4, true);
        assert_eq!(s.pitches(1.25), E_MAJ, "one chord at a time");
        assert_eq!(s.key(1.3, E4, false).unwrap().len(), 1, "it ends; nothing strikes");
        assert!(s.pitches(1.35).is_empty(), "the first does not come back");
        assert_eq!(s.key(1.4, C4, false), Some(Vec::new()), "its release does nothing");
        assert_eq!(s.strikes(), [C_MAJ.to_vec(), E_MAJ.to_vec()]);
        assert!(s.pitches(2.0).is_empty());
    }
    #[test]
    fn a_key_with_nothing_held_and_no_grace_is_its_own_note() {
        let mut s = Sim::new(Performance::Chord);
        assert!(s.key(1.0, C4, true).is_none(), "nothing ever held");
        s.key(1.1, C4, false);
        s.plate(1.2, Button::Maj, true);
        s.plate(1.3, Button::Maj, false);
        assert!(s.key(1.3 + TYPE_GRACE + 0.01, A4, true).is_none(), "the grace is over");
        s.key(1.7, A4, false);
        // And a key down while its own note sounds keeps the type out.
        assert!(s.key(1.8, E4, true).is_none());
        assert!(s.key(1.9, C4, true).is_none());
        assert_eq!(s.strikes(), [vec![C4], vec![A4], vec![E4], vec![C4]]);
    }
    #[test]
    fn a_type_just_after_a_bare_key_makes_it_the_chord_without_striking_it_twice() {
        let mut s = Sim::new(Performance::Chord);
        assert!(s.key(1.0, A4, true).is_none());
        let out = s.plate(1.02, Button::Sus, true);
        assert!(!out.iter().any(|o| matches!(o, Out::Lift { .. } | Out::End { .. })), "{out:?}");
        assert_eq!(ons(&out).iter().map(|o| o.0).collect::<Vec<_>>(), [74, 76]);
        assert_eq!(s.pitches(1.1), A_SUS);
        // Letting the key go ends the chord and the key's own note.
        let out = s.key(1.5, A4, false).unwrap();
        assert!(out.contains(&Out::Lift { midi: A4 }));
        assert!(s.pitches(1.6).is_empty());
        // Later than the settle, the held key strikes as the chord.
        s.plate(2.0, Button::Sus, false);
        assert!(s.key(3.0, C4, true).is_none());
        let out = s.plate(3.2, Button::Maj, true);
        assert_eq!(out[0], Out::Lift { midi: C4 });
        assert_eq!(ons(&out).iter().map(|o| o.0).collect::<Vec<_>>(), C_MAJ);
        assert_eq!(s.pitches(3.3), C_MAJ);
    }
    #[test]
    fn a_type_just_after_a_strike_reshapes_it_without_striking_twice() {
        let mut s = Sim::new(Performance::Chord);
        s.plate(1.0, Button::Maj, true);
        s.key(1.1, C4, true);
        let out = s.plate(1.1 + SETTLE * 0.5, Button::Sus, true);
        assert!(!out.iter().any(|o| matches!(o, Out::End { .. })), "{out:?}");
        assert_eq!(s.pitches(1.2), C_SUS);
        assert_eq!(s.strikes(), [vec![60, 64, 67, 65]]);
    }
    #[test]
    fn arp_swaps_its_notes_in_place_when_the_type_changes() {
        let mut p = Performer::new();
        p.configure(settings(Performance::Arp), &clock(0.0, None));
        p.plate(Button::Maj, true, false, &clock(0.0, None));
        let mut all = ons(&p.press(60, 0.8, &clock(0.0, None)).unwrap());
        let mut now = 0.0;
        while now < 0.5 {
            now += 0.005;
            all.extend(ons(&p.tick(&clock(now, None))));
        }
        let out = p.plate(Button::Min, true, false, &clock(now, None));
        assert!(out.is_empty(), "{out:?}");
        assert!(p.plate(Button::Min, false, false, &clock(now, None)).is_empty());
        let before = all.len();
        while now < 1.5 {
            now += 0.005;
            all.extend(ons(&p.tick(&clock(now, None))));
        }
        assert!(all[..before].iter().all(|o| C_MAJ.contains(&o.0)), "{all:?}");
        let later = &all[before..];
        assert!(later.iter().any(|o| o.0 == 63) && !later.iter().any(|o| o.0 == 64), "{later:?}");
        assert!(all.windows(2).all(|w| (w[1].1 - w[0].1 - 0.125).abs() < 1e-6), "{all:?}");
    }
    #[test]
    fn strum_and_slop_are_fast_and_harp_sweeps_octaves() {
        let mut p = Performer::new();
        let c = clock(0.0, None);
        p.configure(Settings { key_mode: true, ..settings(Performance::Strum) }, &c);
        let out = ons(&p.press(60, 0.8, &c).unwrap());
        let gaps: Vec<f64> = out.windows(2).map(|w| w[1].1 - w[0].1).collect();
        assert!(gaps.iter().all(|g| (g - 0.025).abs() < 1e-9), "{gaps:?}");
        p.release(60, &c);
        p.configure(Settings { key_mode: true, ..settings(Performance::Slop) }, &c);
        let out = ons(&p.press(60, 0.8, &c).unwrap());
        assert!(out.windows(2).all(|w| w[1].1 > w[0].1 && w[1].1 - w[0].1 < 0.05));
        p.release(60, &c);
        p.configure(Settings { key_mode: true, range: 2, ..settings(Performance::Harp) }, &c);
        let out = ons(&p.press(60, 0.8, &c).unwrap());
        assert_eq!(out.len(), 9, "C E G over three octaves");
        assert_eq!(out.last().unwrap().0, 91);
    }
    #[test]
    fn arp_follows_the_grid_and_keeps_going_while_held() {
        let mut p = Performer::new();
        // Running at 120 bpm (a beat is 0.5 s), beat 3.1 now: the next 1/16
        // is beat 3.25, 0.075 s on.
        let c = clock(10.0, Some(3.1));
        p.configure(Settings { key_mode: true, range: 2, ..settings(Performance::Arp) }, &c);
        let out = ons(&p.press(60, 0.8, &c).unwrap());
        assert_eq!(out.len(), 1);
        assert!((out[0].1 - 10.075).abs() < 1e-9, "{out:?}");
        let mut all = out;
        let mut now = 10.0;
        while now < 11.0 {
            now += 0.005;
            all.extend(ons(&p.tick(&clock(now, Some(3.1 + (now - 10.0) * 2.0)))));
        }
        let gaps: Vec<f64> = all.windows(2).map(|w| w[1].1 - w[0].1).collect();
        assert!(gaps.iter().all(|g| (g - 0.125).abs() < 1e-6), "{gaps:?}");
        // Up through two octaves: C E G C E G, then round again.
        assert_eq!(all.iter().take(7).map(|o| o.0).collect::<Vec<_>>(), [60, 64, 67, 72, 76, 79, 60]);
        assert!(matches!(p.release(60, &c).unwrap()[..], [Out::End { .. }]));
        assert!(p.tick(&clock(11.0, None)).is_empty());
    }
    #[test]
    fn patterns_keep_their_rhythm_whatever_the_chord() {
        let mut p = Performer::new();
        let c = clock(0.0, None);
        p.configure(Settings { key_mode: true, pattern: 4, ..settings(Performance::Pattern) }, &c);
        let mut all = ons(&p.press(60, 0.8, &c).unwrap());
        let mut now = 0.0;
        while now < 2.0 {
            now += 0.01;
            all.extend(ons(&p.tick(&clock(now, None))));
        }
        let mut starts: Vec<f64> = all.iter().map(|o| (o.1 * 1000.0).round()).collect();
        starts.dedup();
        // Stabs: every beat (0.5 s at 120), three notes each.
        assert_eq!(starts, [10.0, 510.0, 1010.0, 1510.0, 2010.0]);
        assert_eq!(all.len(), 15);
        assert!(PATTERNS.len() >= 6);
    }
    #[test]
    fn the_low_octave_is_playable_until_the_player_opts_into_the_plate() {
        let mut p = Performer::new();
        let c = clock(0.0, None);
        p.configure(settings(Performance::Chord), &c);
        assert!((36..=47).all(|m| !p.low_key(m)));
        p.configure(Settings { low_octave: true, ..settings(Performance::Chord) }, &c);
        assert!(p.low_key(38));
        p.low(38, true, &c);
        assert_eq!(p.face().readout().plate, ["min"]);
        p.low(38, false, &c);
        assert!(p.face().readout().plate.is_empty());
        p.configure(Settings { low_octave: false, ..settings(Performance::Chord) }, &c);
        assert!(!p.low_key(38));
    }
}
