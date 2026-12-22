//! A piano voice synthesized from fitted tables, with no samples.
//!
//! Every partial of a key is one to three damped complex resonators
//! ("modes"): `z <- p z` with the pole `p = r e^(i w)`, the output the
//! imaginary part, so each mode starts at zero in sine phase. Two modes on
//! one partial with different decays give the two-stage decay (prompt
//! sound, then aftersound after a knee); a third detuned by a fraction of a
//! hertz gives the beating of mistuned unison strings. Nothing is faked:
//! the envelope the listener hears is the sum of the modes.
//!
//! The tables (`note.piano-tables/2`; version 1 still reads) say, per key: the partials'
//! frequencies, their level at a
//! reference velocity, the key's excitation (how the strike's spectrum
//! changes with velocity, continuously: a broadband gain in velocity plus a
//! brightness that grows with frequency, as a harder strike's shorter
//! contact reaches higher partials), and
//! per partial the modes' detune, T60, relative gain and starting phase
//! (the coupled unison modes, fitted from the recordings); the body
//! (soundboard) ring as a few more modes per third-octave band, struck
//! with the strings; plus the attack ramp. They are built off the audio
//! thread ([`Tables::new`] validates them); the voice only reads them.
//!
//! [`Voice::start`] turns a key's table into poles and initial states in
//! fixed arrays; [`Voice::render_add`] runs them. Neither allocates, frees
//! or locks. Modes are laid out as structure-of-arrays and run eight at a
//! time, so the compiler keeps them in SIMD registers; a mode that falls
//! under the floor (-140 dBFS) is dropped by swapping the last live mode
//! into its place. Coefficients are computed with `libm`, so a render is
//! the same bits natively and in WebAssembly.
//!
//! **The attack.** A key may carry a [`Knock`]: the hammer's force
//! pulse (a raised cosine as long as the felt's contact, which a harder
//! strike shortens) drives a bank of body modes (the soundboard's low modes,
//! the same frequencies for every key: one board), and shaped noise (bands
//! of noise whose envelopes rise with the pulse and fall at the board's
//! decay) stands for the board where its modes are too dense to list. The
//! pulse filters both, so a harder strike is brighter. Nothing is stored
//! audio: every number is a mode, a band or the pulse.
//!
//! The strings (and their body ring) start a key's `string_delay_seconds`
//! after the strike, when the hammer's wave reaches the bridge, and rise
//! over a raised cosine; the knock starts at the strike.
//!
//! **The key up.** A key may carry a [`Damper`]. When the key comes
//! up the felt reaches the strings after a short delay and lands over a
//! few milliseconds: every string mode's decay rate grows, linearly
//! through the landing, by its own felt rate (fitted as a law over the
//! keyboard: the felt damps high partials fast and a bass string's low
//! ones slowly), so the strings go from free to damped with no step; the
//! felt meeting a swinging bass string buzzes while it lands; and every
//! key thumps (its own knock's board modes and bands, driven by a softer,
//! longer pulse). The top keys have no damper and ring on. The thump
//! waits armed in a second knock bank, and the poles move in place, so a
//! key up allocates nothing. Without one, [`Voice::release`] is the plain
//! damper it was.
//!
//! **The image.** A key may carry an [`Image`]: the spaced pair's two
//! microphones. Each mode of a string partial or the ring reaches each
//! channel with its own gain and phase (the mode's state is shared:
//! `L = g_l Im(e^(i phi_l) z)`, the same for the right).
//! The knock reaches each channel with its own gain per mode and band; each
//! band's right channel is partly its own noise (the board is a large,
//! spread source, so the two mics' noise is only partly coherent); and the
//! later channel's knock arrives `lag` after the other. [`Voice::render_add_stereo`]
//! plays it; a key without an image plays the same mono signal in both
//! channels, bit for bit what [`Voice::render_add`] writes.
//!
//! **The longitudinal motion.** A key may carry a
//! [`Longitudinal`]. A string's stretch follows the square of its
//! transverse motion: longitudinal mode `n` is driven by the products of
//! transverse modes `k` and `k + n` at their sum frequency (and the uniform
//! tension by each mode squared). Near a longitudinal resonance `f_L` the
//! pairs that ring it are the ones near `f_L / 2` and close to each other.
//! So the voice weights every string mode by how near it sits to each
//! resonance's half (a Gaussian `spread_hz` wide), squares the weighted
//! sum and rings the resonances with it. The response holds the sums of
//! neighbouring transverse frequencies round each resonance: the phantom
//! partials that give a loud bass note its metallic growl. They grow twice
//! as fast in dB as the strings, beat and decay with the partials they
//! come from, and are no stored sound: the strings' own modes, a square
//! and a few resonators. Without one, the voice plays exactly as before.
//!
//! **The arrival.** A key may carry an [`Arrival`]: how its
//! strings reach the bridge. A stiff string's high partials travel faster
//! than its low ones, so each string mode starts at its group delay's share
//! of the fundamental's delay (high partials first, the fundamental and the
//! body ring last) and rises linearly on its own, with no click, to the
//! state it would have had had it started whole. The knock's board modes
//! take part of their drive as a swell over that lead-in and the rest as
//! the hammer's pulse when the fundamental arrives; its noise bands start
//! at the strike. The modes wait in fixed arrays, in order of arrival; none
//! is culled until all have risen. Without one, the voice plays exactly as
//! before.
//!
//! **In the app.** The engine plays the voice a frame at a time
//! ([`Voice::next_frame`], bit for bit the block render in blocks of
//! [`FRAME_CULL`] from the strike), strikes it with a voicing and a seed
//! ([`Voice::start_with`]: the hammer's hardness, and noise that depends
//! only on the strike, not on what the voice played before), bends it
//! ([`Voice::bend`]: the strings' and ring's poles turn; the knock does not),
//! lifts its damper with the pedal ([`Voice::release_lifted`]) and may drop
//! its modes at a higher floor ([`Voice::set_floor`]). Each is neutral by
//! default: [`Voice::start`], [`Voice::release`] and the block render are
//! exactly as before.
use crate::Error;

/// The table format this voice's tables are written in.
pub const FORMAT: &str = "note.piano-tables/2";
/// The earlier format, still read: no phases, no excitation.
pub const FORMAT_V1: &str = "note.piano-tables/1";
/// The softest velocity the excitation law is evaluated at (it falls
/// without end towards zero velocity).
pub const MIN_VELOCITY: f32 = 1.0 / 128.0;
/// Modes per partial: prompt, aftersound, beat partner.
pub const MODES_PER_PARTIAL: usize = 3;
/// Partials per key.
pub const MAX_PARTIALS: usize = 96;
/// Body modes per key.
pub const MAX_BODY: usize = 72;
/// Modes per voice (lanes are padded to a multiple of [`LANES`]).
pub const MAX_MODES: usize = 320;
/// Modes processed together.
pub const LANES: usize = 8;
/// Body modes the force pulse drives, per key.
pub const MAX_KNOCK_MODES: usize = 64;
/// Shaped noise bands, per key.
pub const MAX_NOISE_BANDS: usize = 32;
/// The longest force pulse, seconds.
pub const MAX_PULSE_SECONDS: f32 = 0.02;
/// A mode quieter than this (amplitude, re full scale) is dropped: -140
/// dBFS, far under hearing, and under the recordings' own noise so a weak
/// partial is not cut off while an analysis still reads its decay.
pub const FLOOR: f32 = 1.0e-7;
const FLOOR_SQ: f32 = FLOOR * FLOOR;
/// The longest knock lag between the channels, seconds.
pub const MAX_LAG_SECONDS: f32 = 0.005;
/// The knock's lag line, samples (a power of two; a lag is held under it).
const LAG_LINE: usize = 1024;
/// Longitudinal resonances per key.
pub const MAX_LONGITUDINAL: usize = 4;

/// One longitudinal resonance of a key's strings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LongitudinalMode {
    /// Its frequency, Hz.
    pub hz: f32,
    /// The gain from the squared slope's component at `hz` to the output,
    /// dB (-60 to +80): a sinusoid of amplitude A in the squared slope at
    /// `hz` comes out with amplitude `A 10^(level_db/20)`.
    pub level_db: f32,
    /// Seconds to fall 60 dB (0-10): sets the resonance's width,
    /// `6.91 / (pi t60)` Hz.
    pub t60: f32,
}

/// A key's longitudinal motion: `s = sum w(f) y` over every
/// string mode's output `y` (the body ring is not a string), with
/// `w(f) = sum_m exp(-((f - hz_m / 2) / spread_hz)^2 / 2)`, squared, drives
/// each resonance through its first difference (which keeps the square's
/// constant part and its low differences out). With an image, each
/// channel's own string states make its sum. Empty is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Longitudinal {
    pub modes: Vec<LongitudinalMode>,
    /// How far from each resonance's half a string mode still drives it,
    /// Hz (a Gaussian's standard deviation, 0-4000).
    pub spread_hz: f32,
    /// Each channel's gain on the response, dB (-60 to +12).
    pub left_db: f32,
    pub right_db: f32,
}

impl Longitudinal {
    pub fn is_empty(&self) -> bool {
        self.modes.is_empty()
    }
}

/// The lab only (feature `fold-stats`): what the restruck-string fold did
/// ([`Voice::absorb`]): modes matched, carried over, folded into another
/// mode's decay (no room), and of the last, the largest share of the
/// destination's energy that came from a mode with another decay, with the
/// two poles' T60 ratio (the folded mode's over the destination's).
#[cfg(feature = "fold-stats")]
pub mod fold_stats {
    use core::sync::atomic::{AtomicU64, Ordering};
    static FALLBACKS: AtomicU64 = AtomicU64::new(0);
    static WORST_SHARE: AtomicU64 = AtomicU64::new(0);
    static WORST_RATIO: AtomicU64 = AtomicU64::new(0);
    static SUM_SHARE_BIG: AtomicU64 = AtomicU64::new(0);
    static FOLDS: AtomicU64 = AtomicU64::new(0);
    static WORST_T60: AtomicU64 = AtomicU64::new(0);
    static WORST_T60_SHARE: AtomicU64 = AtomicU64::new(0);
    /// Of the fallbacks over 10 % of the destination's energy, the largest
    /// T60 change (old over new, as a factor) and that fallback's share.
    pub fn worst_decay() -> (f64, f64) {
        (f64::from_bits(WORST_T60.load(Ordering::Relaxed)).exp(), f64::from_bits(WORST_T60_SHARE.load(Ordering::Relaxed)))
    }
    static MATCHED: AtomicU64 = AtomicU64::new(0);
    static CARRIED: AtomicU64 = AtomicU64::new(0);
    /// One fold: modes matched and carried over.
    pub fn fold(matched: usize, carried: usize) {
        FOLDS.fetch_add(1, Ordering::Relaxed);
        MATCHED.fetch_add(matched as u64, Ordering::Relaxed);
        CARRIED.fetch_add(carried as u64, Ordering::Relaxed);
    }
    /// (folds, modes matched, modes carried over)
    pub fn totals() -> (u64, u64, u64) {
        (FOLDS.load(Ordering::Relaxed), MATCHED.load(Ordering::Relaxed), CARRIED.load(Ordering::Relaxed))
    }
    /// One fallback: `e_old` folded into a mode holding `e_new`, poles of
    /// radius `r_old` and `r_new` per sample.
    pub fn fallback(e_old: f64, e_new: f64, r_old: f64, r_new: f64) {
        FALLBACKS.fetch_add(1, Ordering::Relaxed);
        let share = e_old / (e_old + e_new).max(1e-300);
        if share > 0.1 {
            SUM_SHARE_BIG.fetch_add(1, Ordering::Relaxed);
            // the decay it takes: T60 ratio new / old, as dB per second-of-T60 (|ln|)
            let t = (r_old.ln() / r_new.ln().min(-1e-300)).ln().abs();
            if t > f64::from_bits(WORST_T60.load(Ordering::Relaxed)) {
                WORST_T60.store(t.to_bits(), Ordering::Relaxed);
                WORST_T60_SHARE.store(share.to_bits(), Ordering::Relaxed);
            }
        }
        if share > f64::from_bits(WORST_SHARE.load(Ordering::Relaxed)) {
            WORST_SHARE.store(share.to_bits(), Ordering::Relaxed);
            // T60 ratio from the radii: ln r_new / ln r_old
            WORST_RATIO.store((r_new.ln() / r_old.ln().min(-1e-300)).to_bits(), Ordering::Relaxed);
        }
    }
    /// (fallbacks, of them with over 10 % of the destination's energy,
    /// the largest share, its T60 ratio old / new)
    pub fn read() -> (u64, u64, f64, f64) {
        (
            FALLBACKS.load(Ordering::Relaxed),
            SUM_SHARE_BIG.load(Ordering::Relaxed),
            f64::from_bits(WORST_SHARE.load(Ordering::Relaxed)),
            f64::from_bits(WORST_RATIO.load(Ordering::Relaxed)),
        )
    }
    pub fn reset() {
        for a in [&FALLBACKS, &WORST_SHARE, &WORST_RATIO, &SUM_SHARE_BIG, &FOLDS, &MATCHED, &CARRIED, &WORST_T60, &WORST_T60_SHARE] {
            a.store(0, Ordering::Relaxed);
        }
    }
}

/// The largest pole radius a decaying mode may have: the f32 just under 1.
pub const MAX_RADIUS: f32 = 1.0 - f32::EPSILON / 2.0;

/// A pole `(re, im)` held inside the circle of radius `r` (and so inside
/// the unit circle, `r` capped at [`MAX_RADIUS`]): f32 rounding of its
/// components can carry its length past `r`, and a slow mode's past 1
/// (a held note would grow), so it is shortened, toward zero, until its
/// length (in f64) is at most `r`. The angle is kept. No allocation.
#[inline]
pub fn inside(re: f32, im: f32, r: f64) -> (f32, f32) {
    let r = r.min(f64::from(MAX_RADIUS));
    let length = |a: f32, b: f32| (f64::from(a) * f64::from(a) + f64::from(b) * f64::from(b)).sqrt();
    let (mut a, mut b) = (re, im);
    let m = length(a, b);
    if m <= r {
        return (a, b);
    }
    let k = (r / m) as f32;
    a *= k;
    b *= k;
    let down = |x: f32| {
        if x == 0.0 || !x.is_finite() {
            x
        } else {
            f32::from_bits(x.to_bits() - 1)
        }
    };
    while length(a, b) > r {
        a = down(a);
        b = down(b);
    }
    (a, b)
}

/// The longest a damper may take to reach the strings after the key comes
/// up, or to land on them, seconds.
pub const MAX_DAMPER_SECONDS: f32 = 0.1;
/// The damper's landing moves the poles every this many samples.
const DAMPER_STEP: u32 = 16;

/// A foot pedal's travel taken up before the dampers begin to rise
/// ([I]: its free play, regulated so a resting foot
/// does not lift the dampers). The Pedal knob has none: it states the
/// felts' height ([`felt_grip`]); a pedal's travel becomes a height
/// through [`pedal_rise`].
pub const PEDAL_TAKE_UP: f32 = 0.2;
/// How far the felts rise off the strings at full pedal, mm ([I]).
pub const PEDAL_RISE_MM: f32 = 4.0;
/// How deep a resting felt presses into its string, mm ([I]): through this
/// depth of the string's excursion into the felt its grip goes from nothing
/// to full.
pub const FELT_GRIP_MM: f32 = 0.6;
/// A string's displacement amplitude at the damper when struck at the
/// tables' reference velocity, mm, at C4 ([I]), and its fall per octave up.
pub const STRING_MM_C4: f32 = 1.0;
pub const STRING_MM_PER_OCTAVE: f32 = 0.6;

/// The felts' rise (0..1 of [`PEDAL_RISE_MM`]) for a foot pedal at
/// `travel` (0..1): nothing through its free play, then in proportion.
pub fn pedal_rise(travel: f32) -> f32 {
    if !(travel > PEDAL_TAKE_UP) {
        return 0.0;
    }
    ((travel - PEDAL_TAKE_UP) / (1.0 - PEDAL_TAKE_UP)).min(1.0)
}

/// How much of the damper's full grip a string vibrating with amplitude
/// `amp_mm` (at the damper) feels with the felts raised `lift` (0..1 of
/// [`PEDAL_RISE_MM`]; the Pedal knob's value, or [`pedal_rise`] of a foot
/// pedal), against a resting felt's grip on the same string. A string presses the felt only while its excursion reaches past the
/// felt's face, and a felt pressed `x` deep grips as `min(x / grip, 1)`.
/// The dashpot's loss is its grip times the string's velocity squared,
/// averaged over a cycle: a quiet string under a raised felt is free, a
/// loud one is damped only while it swings into the felt, so it falls to
/// about the felt's height and rings on there. 1 with the felt resting
/// (no lift), 0 clear of the string. No allocation.
pub fn felt_grip(lift: f32, amp_mm: f32) -> f32 {
    felt_grip_at(PEDAL_RISE_MM, FELT_GRIP_MM, lift, amp_mm)
}

/// [`felt_grip`] for a felt that rises `rise_mm` at full lift and grips
/// over `grip_mm` of compression (the tine's damper uses its own,
/// `rhodes::TINE_RISE_MM` and `rhodes::TINE_GRIP_MM`). No allocation.
pub fn felt_grip_at(rise_mm: f32, grip_mm: f32, lift: f32, amp_mm: f32) -> f32 {
    if !(lift > 0.0) {
        return 1.0;
    }
    if lift >= 1.0 {
        return 0.0;
    }
    let face = lift * rise_mm - grip_mm;
    let amp = if amp_mm.is_finite() { amp_mm.max(0.0) } else { 0.0 };
    // Over one cycle (32 phases): x = amp sin(t), the velocity's square
    // cos(t)^2; against the resting felt's face at -grip.
    const N: usize = 32;
    let (mut num, mut den) = (0.0f32, 0.0f32);
    for j in 0..N {
        let t = (j as f32 + 0.5) * core::f32::consts::TAU / N as f32;
        let x = amp * libm::sinf(t);
        let v = libm::cosf(t);
        let v2 = v * v;
        num += ((x - face) / grip_mm).clamp(0.0, 1.0) * v2;
        den += ((x + grip_mm) / grip_mm).clamp(0.0, 1.0) * v2;
    }
    if den > 0.0 {
        (num / den).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A key's string displacement at the damper at the reference velocity's
/// strike, mm ([I], see [`STRING_MM_C4`]).
pub fn string_mm(midi: u8) -> f32 {
    STRING_MM_C4 * libm::powf(STRING_MM_PER_OCTAVE, (f32::from(midi) - 60.0) / 12.0)
}

/// Frames between the raised felt's re-reading of the strings' amplitude.
const GRIP_FRAMES: u32 = 256;

/// The key's damper: what happens when the key
/// comes up.
///
/// A damped key's felt reaches the strings `delay_seconds` after the key
/// comes up and lands over `landing_seconds`: through the landing each
/// string mode's decay rate grows linearly by its own felt rate (from
/// `partials`, one per partial, and `body`, one per body-ring entry; 1/s,
/// the amplitude's `exp(-rate t)` added to the mode's own losses), so the
/// strings go from their free decay to the damped one with no step. While
/// it lands, the felt meets the vibrating strings: the part of each
/// channel's string signal above the felt's falling height (the strings'
/// amplitude at key-up, times one minus the landing's progress) presses
/// the felt, whose force grows as that excursion squared over the
/// amplitude, and the force's first difference, `buzz` times an envelope
/// that rises and falls over the landing, is the felt's buzz (the bass's
/// wound strings, which swing furthest). Before the strings have arrived,
/// their full strike amplitude stands in for the key-up amplitude. Only
/// the buzz is bounded, relative to that amplitude. A key above the dampers
/// (`damped` false) rings on.
///
/// Every key also thumps when it comes up (the damper's felt, the key's
/// back on its cloth, the hammer onto its rest): the key's own knock
/// ([`Knock`]: the same board modes, noise bands and image) driven by a
/// raised-cosine pulse `thump_pulse_seconds` long, `thump_db` against the
/// strike's knock at the reference velocity, at the damper's contact.
///
/// Empty (the default: no table): the key up is the plain damper of
/// [`Voice::release`], exactly as before. A key above the dampers with no
/// knock to thump still has a table (its delay), and rings on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Damper {
    /// Whether the key has a damper (the top keys have none).
    pub damped: bool,
    /// From the key coming up to the felt reaching the strings, seconds.
    pub delay_seconds: f32,
    /// How long the felt takes to land and grip, seconds.
    pub landing_seconds: f32,
    /// The felt's damping rate per string partial, 1/s (empty when not
    /// damped).
    pub partials: Vec<f32>,
    /// The felt's damping rate per body-ring entry, 1/s.
    pub body: Vec<f32>,
    /// The landing's buzz, linear gain on the contact's first difference
    /// (0: none).
    pub buzz: f32,
    /// The thump's level against the strike's knock, dB.
    pub thump_db: f32,
    /// The thump's pulse, seconds (0: no thump).
    pub thump_pulse_seconds: f32,
}

impl Damper {
    /// The default: no damper table (the plain damper).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// How the strings arrive: a stiff string's high partials
/// travel faster than its low ones, so they reach the bridge first.
///
/// With an arrival, the key's `string_delay_seconds` is when the
/// fundamental's wave reaches the bridge, and each string mode starts
/// `delay * sqrt(1 + x) / (1 + 2 x)` after the strike, `x = B n^2` its
/// partial's stiffness term (`n` read from the mode's frequency against
/// `f0` and `b`: `x = (sqrt(1 + 4 b (f / f0)^2) - 1) / 2`): the group delay
/// of a stiff string's wave against the flexible string's. The body ring
/// starts with the fundamental. Each mode rises linearly over the key's
/// `rise_seconds` from its own arrival (the hammer's contact smooths every
/// wave it launches), in place of the strings' shared ramp. The knock's
/// board modes take `board` of their drive over the lead-in, one raised
/// cosine from the strike to the fundamental's arrival (the string's
/// stretch reaches the bridge at once through its fast longitudinal wave
/// and grows as the hammer's wave runs out along it), and the rest as the
/// hammer's pulse when the fundamental's wave reaches the bridge; the
/// knock's noise bands start at the strike (the bright front: the string's
/// fastest waves and its longitudinal precursor). Empty (`f0` zero): every mode starts
/// together, as before.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Arrival {
    /// The strings' fundamental, Hz (0: no arrival).
    pub f0: f32,
    /// The strings' inharmonicity coefficient.
    pub b: f32,
    /// The share of the board's drive spread over the lead-in (0-1); the
    /// rest comes with the fundamental's wave.
    pub board: f32,
}

impl Arrival {
    pub fn is_empty(&self) -> bool {
        self.f0 == 0.0
    }
    /// The share of the delay after which a mode at `hz` arrives (1 for
    /// the fundamental of a flexible string, less for stiff partials).
    pub fn share(&self, hz: f64) -> f64 {
        let f0 = f64::from(self.f0);
        let b = f64::from(self.b);
        if f0 <= 0.0 || b <= 0.0 {
            return 1.0;
        }
        let y = b * (hz / f0) * (hz / f0);
        let x = 0.5 * (libm::sqrt(1.0 + 4.0 * y) - 1.0);
        (libm::sqrt(1.0 + x) / (1.0 + 2.0 * x)).clamp(0.0, 1.0)
    }
}

/// Where one mode (of a partial, the ring or the knock) sits in the image: `L = 10^(left_db/20) Im(e^(i left_phase) z)`, and the same for the
/// right, where `z` is the mode's mono state.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pan {
    /// Each channel's gain against the mono level, dB (-60 to +12). Fitted
    /// images keep the channels' mean power at the mono level.
    pub left_db: f32,
    /// Each channel's phase against the mono mode's, radians (within +-8;
    /// positive: that channel leads).
    pub left_phase: f32,
    pub right_db: f32,
    pub right_phase: f32,
}

/// A partial's (or ring entry's) pans: one for all of its modes
/// (`count` 1), or one per mode (`count` its mode count).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PartialPan {
    pub pans: [Pan; MODES_PER_PARTIAL],
    pub count: u8,
}

impl PartialPan {
    /// One pan for every mode.
    pub fn all(pan: Pan) -> Self {
        Self {
            pans: [pan; MODES_PER_PARTIAL],
            count: 1,
        }
    }
    /// The pan of mode `m`.
    pub fn of(&self, m: usize) -> &Pan {
        &self.pans[if self.count <= 1 {
            0
        } else {
            m.min(MODES_PER_PARTIAL - 1)
        }]
    }
}

/// Where one band of the knock's shaped noise sits in the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandPan {
    pub left_db: f32,
    pub right_db: f32,
    /// How much of the right channel's noise is the left's (0-1): the rest
    /// is its own, through the same filter and envelope.
    pub coherence: f32,
}

impl Default for BandPan {
    fn default() -> Self {
        Self {
            left_db: 0.0,
            right_db: 0.0,
            coherence: 1.0,
        }
    }
}

/// A key's stereo image: the spaced pair. Every list is empty (that
/// part plays the same in both channels) or as long as the list it pans.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Image {
    /// One per string partial.
    pub partials: Vec<PartialPan>,
    /// One per body-ring entry.
    pub body: Vec<PartialPan>,
    /// One per knock mode.
    pub knock_modes: Vec<Pan>,
    /// One per knock noise band.
    pub knock_noise: Vec<BandPan>,
    /// How much later the knock reaches the right channel than the left,
    /// seconds (negative: the left is later), at most [`MAX_LAG_SECONDS`].
    pub knock_lag_seconds: f32,
}

impl Image {
    pub fn is_empty(&self) -> bool {
        self.partials.is_empty()
            && self.body.is_empty()
            && self.knock_modes.is_empty()
            && self.knock_noise.is_empty()
            && self.knock_lag_seconds == 0.0
    }
    /// Whether the knock has an image of its own.
    fn knock_is_empty(&self) -> bool {
        self.knock_modes.is_empty() && self.knock_noise.is_empty() && self.knock_lag_seconds == 0.0
    }
}

fn pan_ok(p: &Pan) -> bool {
    (-60.0..=12.0).contains(&p.left_db)
        && (-60.0..=12.0).contains(&p.right_db)
        && p.left_phase.is_finite()
        && p.left_phase.abs() <= 8.0
        && p.right_phase.is_finite()
        && p.right_phase.abs() <= 8.0
}

fn partial_pan_ok(pp: &PartialPan, p: &Partial) -> bool {
    (pp.count == 1 || pp.count == p.mode_count)
        && pp.pans[..usize::from(pp.count)].iter().all(pan_ok)
}

fn amp(db: f32) -> f64 {
    libm::pow(10.0, f64::from(db) / 20.0)
}

/// A pan's coefficients: `L = lr Re z + li Im z`, `R = rr Re z + ri Im z`.
fn coefficients(p: &Pan) -> [f32; 4] {
    let (l, r) = (amp(p.left_db), amp(p.right_db));
    let (pl, pr) = (f64::from(p.left_phase), f64::from(p.right_phase));
    [
        (l * libm::sin(pl)) as f32,
        (l * libm::cos(pl)) as f32,
        (r * libm::sin(pr)) as f32,
        (r * libm::cos(pr)) as f32,
    ]
}

/// A mono mode's coefficients.
const MONO: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// `p` drawn to the middle for a mode at `hz`: at or under `centre`
/// Hz both channels play it at their mean power and mean phase (in phase,
/// so a mono fold-down keeps all of it); over `2 centre` it is as fitted;
/// between, it moves linearly in octaves.
fn centred(p: &Pan, hz: f64, centre: f64) -> Pan {
    let k = (1.0 - libm::log2(hz.max(1e-3) / centre).clamp(0.0, 1.0)) as f32;
    let (l, r) = (amp(p.left_db), amp(p.right_db));
    let m = libm::sqrt(0.5 * (l * l + r * r));
    let gain_db = |a: f64| (20.0 * libm::log10(a.max(1e-9))) as f32;
    let mid = 0.5 * (p.left_phase + p.right_phase);
    let towards = |a: f32, b: f32| a + k * (b - a);
    Pan {
        left_db: towards(p.left_db, gain_db(m)),
        left_phase: towards(p.left_phase, mid),
        right_db: towards(p.right_db, gain_db(m)),
        right_phase: towards(p.right_phase, mid),
    }
}

/// One damped resonator of a partial.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mode {
    /// Offset from the partial's frequency, Hz.
    pub detune_hz: f32,
    /// Seconds to fall 60 dB.
    pub t60: f32,
    /// Initial amplitude relative to the partial's level (linear).
    pub gain: f32,
    /// Starting phase, radians: 0 starts in sine phase.
    pub phase: f32,
}

/// How a key's strike spectrum follows velocity: every string partial
/// (not the body ring, whose `velocity_db` is its own) gains
/// `slope_db * (v - v_ref) + bright_db * (hz / 1000)^bright_power * log2(v / v_ref)`
/// dB on top of its own terms: a broadband gain (the velocity map) and a
/// brightness that grows with frequency as the hammer's contact shortens.
/// Zero is no change (version 1 tables).
///
/// **The hammer's contact.** With `contact_s > 0` the
/// brightness term is replaced by the hammer itself. The strike's force
/// pulse has a spectrum `H(f T) = (1 + (2 pi f T)^2)^(-rolloff / 2)` with
/// a contact time constant `T`; the string's initial partial amplitudes are
/// that spectrum times the strike-position comb and the string's response,
/// and only the spectrum depends on velocity. The strike's impulse (the
/// spectrum's low-frequency limit) grows by `G = slope_db (v - v_ref)` dB,
/// and the felt, a hardening spring, shortens the contact as it grows:
/// `T = contact_s 10^(-contact_exponent G / 20)`. So every string partial
/// gains `G + 20 log10(H(f T) / H(f contact_s))` dB: below the contact's
/// corner a harder strike is only louder; above it, brighter, by an amount
/// set by the partial's frequency against the corner, not by its index.
/// The knock is the same hammer's force: its modes and bands change with
/// velocity as this spectrum does at their frequencies ([`Knock`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Excitation {
    /// Broadband gain per unit of velocity, dB.
    pub slope_db: f32,
    /// The extra gain per octave of velocity at 1 kHz, dB.
    pub bright_db: f32,
    /// How the extra gain grows with frequency.
    pub bright_power: f32,
    /// The hammer's contact time constant at the reference velocity,
    /// seconds; 0 is the brightness law above.
    pub contact_s: f32,
    /// How the contact shortens with the impulse: `T` falls as the
    /// impulse's amplitude to this power.
    pub contact_exponent: f32,
    /// The pulse spectrum's roll-off: `H` falls `6 rolloff` dB per octave
    /// far above its corner.
    pub rolloff: f32,
}

/// The longest hammer contact time constant, seconds.
pub const MAX_CONTACT_SECONDS: f32 = 0.01;

impl Excitation {
    /// Whether the hammer's contact law is in use.
    pub fn has_contact(&self) -> bool {
        self.contact_s > 0.0
    }
    /// The contact time constant when the impulse is `g_db` over the
    /// reference strike's, seconds.
    pub fn contact_at(&self, g_db: f64) -> f64 {
        f64::from(self.contact_s)
            * libm::pow(10.0, -f64::from(self.contact_exponent) * g_db / 20.0)
    }
    /// The pulse spectrum at `hz` for a contact `t` seconds, dB (0 at 0 Hz).
    pub fn spectrum_db(&self, hz: f64, t: f64) -> f64 {
        let x = core::f64::consts::TAU * hz * t;
        -10.0 * f64::from(self.rolloff) * libm::log10(1.0 + x * x)
    }
}

/// The velocities of a hammer grid's nodes: the reference's sixteen layers,
/// node `i` at velocity `(i + 1) / 16`.
pub const HAMMER_NODES: usize = 16;

/// **The hammer meeting the string.** Per string partial,
/// how its level changes with the strike, dB re the reference velocity, at
/// [`HAMMER_NODES`] velocities: baked offline by simulating a felt hammer
/// (mass, hardening and lossy felt) striking the key's own stiff string at
/// its strike point, with the hammer speed each layer of the reference was
/// played at (`data/piano-study/live/hammer-*.mjs`). The contact's length,
/// its shape and the string's reflections back to the hammer all follow
/// from the strike, so the grid holds what no closed-form pulse did: the
/// bass's long soft contact, the treble's hard short one, and how the upper
/// partials grow against the fundamental. Empty: the [`Excitation`] law.
/// When present it replaces the excitation for the strings. The knock keeps
/// what it had (its modes and bands move with the excitation's
/// contact law, if the key has one): its own velocity law is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HammerGrid {
    /// Partial `j`'s gain at node `i` is `gains_db[j * HAMMER_NODES + i]`.
    pub gains_db: Vec<f32>,
}

/// Octaves of hammer speed per unit of velocity in a baked hammer grid's
/// speeds (the layers' speeds are close to geometric in velocity): a
/// voicing's hardness (octaves of hammer speed) moves the grid's reading by
/// `hardness / this` in velocity for the spectrum's shape.
pub const HAMMER_SPEED_OCTAVES_PER_VELOCITY: f64 = 3.9;

impl HammerGrid {
    pub fn is_empty(&self) -> bool {
        self.gains_db.is_empty()
    }
    /// Partial `j`'s gain at velocity `v`, dB: linear between the nodes;
    /// under the first node, the first two nodes' slope carried on.
    pub fn gain(&self, j: usize, v: f64) -> f64 {
        let g = &self.gains_db[j * HAMMER_NODES..(j + 1) * HAMMER_NODES];
        let x = (v * HAMMER_NODES as f64 - 1.0).clamp(-1.0, (HAMMER_NODES - 1) as f64);
        let i = (x.floor().max(0.0) as usize).min(HAMMER_NODES - 2);
        let t = x - i as f64;
        f64::from(g[i]) + t * f64::from(g[i + 1] - g[i])
    }
}

/// A felt strip's grid per partial: 4 thicknesses x 4 velocities.
pub const STRIP_NODES: usize = 16;
const STRIP_THICK: [f64; 4] = [0.25, 0.5, 0.75, 1.0];
const STRIP_VEL: [f64; 4] = [5.0 / 16.0, 9.0 / 16.0, 13.0 / 16.0, 1.0];

/// A strip grid's value at thickness `felt` (0..1, 0 is no strip: 0) and
/// velocity `v`: linear in thickness from 0 through the four nodes, linear
/// in velocity between its nodes (held outside them).
pub fn strip_at(g: &[f32], felt: f64, v: f64) -> f64 {
    if felt <= 0.0 || g.len() < STRIP_NODES {
        return 0.0;
    }
    let vi = |row: usize| -> f64 {
        let r = &g[row * 4..row * 4 + 4];
        if v <= STRIP_VEL[0] {
            return f64::from(r[0]);
        }
        for i in 1..4 {
            if v <= STRIP_VEL[i] {
                let t = (v - STRIP_VEL[i - 1]) / (STRIP_VEL[i] - STRIP_VEL[i - 1]);
                return f64::from(r[i - 1]) + t * f64::from(r[i] - r[i - 1]);
            }
        }
        f64::from(r[3])
    };
    let f = felt.min(1.0);
    if f <= STRIP_THICK[0] {
        return vi(0) * f / STRIP_THICK[0];
    }
    for i in 1..4 {
        if f <= STRIP_THICK[i] {
            let t = (f - STRIP_THICK[i - 1]) / (STRIP_THICK[i] - STRIP_THICK[i - 1]);
            return vi(i - 1) + t * (vi(i) - vi(i - 1));
        }
    }
    vi(3)
}

/// One body mode of the knock, or one band of its shaped noise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnockMode {
    /// The mode's frequency, or the band's centre (third-octave wide), Hz.
    pub hz: f32,
    /// A mode: its amplitude after a force pulse of unit area and no width,
    /// dB re full scale. A band: its level when its envelope peaks, for a
    /// pulse of no width, dB re a full-scale sinusoid (RMS times root 2).
    pub level_db: f32,
    /// Seconds to fall 60 dB (the band's envelope after the pulse).
    pub t60: f32,
    /// A mode's polarity, +1 or -1: the sign of its shape where the
    /// string drives the board times where it is heard. A pulse into modes
    /// of one sign starts them all in step, a click no board makes. Bands
    /// ignore it.
    pub polarity: f32,
}

impl Default for KnockMode {
    fn default() -> Self {
        Self {
            hz: 0.0,
            level_db: 0.0,
            t60: 0.0,
            polarity: 1.0,
        }
    }
}

/// The attack: a force pulse into body modes, plus shaped noise.
///
/// The pulse is a raised cosine of unit area lasting
/// `pulse_seconds * (max(v, MIN_VELOCITY) / v_ref)^-pulse_exponent` (the
/// felt's contact: a harder strike compresses it further, where it is
/// stiffer, so the contact is shorter and its spectrum reaches higher).
/// Every mode is driven by it sample by sample; every band's level is
/// scaled by the pulse's spectrum at its centre. Both gain
/// `slope_db * (v - v_ref)` dB. Empty (no modes, no bands) is no knock.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knock {
    pub pulse_seconds: f32,
    pub pulse_exponent: f32,
    pub slope_db: f32,
    pub modes: Vec<KnockMode>,
    pub noise: Vec<KnockMode>,
    /// The knock's own velocity law (`knock-bake.mjs`):
    /// per mode `[s, q]`, its level at velocity `v` the table's plus
    /// `s x + q x^2` dB, `x = v - v_ref`, measured 20-150 ms after the
    /// strike (the knock's ring and its noise's tail). Empty: the broadband
    /// `slope_db` and the strings' contact tilt, as before. When present it
    /// replaces both for the modes and bands it covers.
    pub law_modes: Vec<[f32; 2]>,
    /// The same per noise band.
    pub law_noise: Vec<[f32; 2]>,
}

impl Knock {
    pub fn is_empty(&self) -> bool {
        self.modes.is_empty() && self.noise.is_empty()
    }
    /// The pulse's length at velocity `v` (reference `v_ref`), seconds.
    pub fn pulse_at(&self, v: f32, v_ref: f32) -> f32 {
        let ratio = v.max(MIN_VELOCITY) / v_ref.max(MIN_VELOCITY);
        (self.pulse_seconds * libm::powf(ratio, -self.pulse_exponent))
            .clamp(1.0e-4, MAX_PULSE_SECONDS)
    }
}

/// A string mode's share of its key's rise: in the
/// recordings a key's low partials (under about 700 Hz) build over the
/// whole rise while its upper ones reach half their attack peak in 2-6 ms,
/// so the hammer's bright first milliseconds lead. One law in frequency:
/// `(f / RISE_KNEE_HZ)^-RISE_POWER`, at most 1, at least [`RISE_MIN_SHARE`].
pub fn rise_share(hz: f64) -> f64 {
    libm::pow(hz.max(1.0) / RISE_KNEE_HZ, -RISE_POWER).clamp(RISE_MIN_SHARE, 1.0)
}
/// The frequency under which a mode takes its key's whole rise (Hz).
pub const RISE_KNEE_HZ: f64 = 700.0;
/// How fast the rise shortens above the knee.
pub const RISE_POWER: f64 = 1.5;
/// The shortest share of the key's rise.
pub const RISE_MIN_SHARE: f64 = 0.2;

/// The next uniform noise sample in [-1, 1) (xorshift32).
fn xorshift(seed: &mut u32) -> f32 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *seed = x;
    (x >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
}

/// The magnitude of a unit-area raised-cosine pulse `seconds` long at `hz`
/// (1 at 0 Hz): `sinc(f T) / (1 - (f T)^2)`.
pub fn pulse_gain(hz: f64, seconds: f64) -> f64 {
    let x = hz * seconds;
    if x < 1e-9 {
        return 1.0;
    }
    if (x - 1.0).abs() < 1e-6 {
        return 0.5;
    }
    let sinc = libm::sin(core::f64::consts::PI * x) / (core::f64::consts::PI * x);
    (sinc / (1.0 - x * x)).abs()
}

/// [`pulse_gain`] as a third-octave band centred on `hz` hears it: the
/// power mean over five points across the band, so the pulse's nulls do
/// not empty a band they only cross.
pub fn band_pulse_gain(hz: f64, seconds: f64) -> f64 {
    let mut acc = 0.0;
    for i in 0..5 {
        let f = hz * libm::exp2((f64::from(i) - 2.0) / 15.0);
        let g = pulse_gain(f, seconds);
        acc += g * g;
    }
    libm::sqrt(acc / 5.0)
}

/// One partial of a key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Partial {
    pub hz: f32,
    /// Initial level at the reference velocity, dB re a full-scale sinusoid.
    pub level_db: f32,
    /// Level change per unit of velocity, dB (linear in velocity).
    pub velocity_db: f32,
    pub modes: [Mode; MODES_PER_PARTIAL],
    pub mode_count: u8,
}

/// One key's table.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub midi: u8,
    /// The attack ramp (raised cosine), seconds.
    pub rise_seconds: f32,
    /// How long after the strike the strings (and their body ring) start,
    /// seconds (0-0.05): the hammer's wave travels from the strike point to
    /// the bridge before the board hears the string, while the knock is
    /// heard at once. Zero in earlier tables.
    pub string_delay_seconds: f32,
    /// The key's shared velocity curvature: every partial's level gains
    /// `velocity_curve_db * (v - v_ref)^2` dB.
    pub velocity_curve_db: f32,
    /// Decay against velocity: every mode's T60 is scaled by
    /// `2^(decay_velocity_oct * (v - v_ref))` (louder strikes die faster).
    pub decay_velocity_oct: f32,
    pub excitation: Excitation,
    /// The hammer meeting the string, baked; empty in
    /// earlier tables.
    pub hammer: HammerGrid,
    /// The hammer felt's voicing: per partial, its change
    /// in dB per octave of the felt's stiffness at fixed loudness, softer
    /// and harder; empty in earlier tables.
    pub voicing: Vec<[f32; 2]>,
    /// A felt strip between hammer and strings: per
    /// partial, its change in dB at [`STRIP_NODES`] (thickness 1/4, 1/2,
    /// 3/4, 1 of the full strip, each at velocities 5, 9, 13, 16 of 16),
    /// `strip[j * STRIP_NODES + t * 4 + v]`; empty in earlier tables. Read
    /// bilinearly ([`strip_at`]): no strip is 0 dB, so the felt axis comes
    /// in from nothing, and a hard blow bottoming the strip out comes
    /// through brighter, as the simulation gives.
    pub strip: Vec<f32>,
    /// The strip's lengthening of the contact, octaves, at the same nodes
    /// (the knock's pulse follows it: the same blow); empty without a strip.
    pub strip_contact: Vec<f32>,
    /// The voicing's change of the contact's length (octaves per octave of
    /// the felt's stiffness), [softer, harder]: the knock's pulse follows
    /// it; empty without a baked voicing.
    pub voicing_contact: Vec<f32>,
    pub partials: Vec<Partial>,
    /// The body ring: modes not tied to a string partial (same layout, a
    /// partial's frequency being the mode's), struck with the strings.
    pub body: Vec<Partial>,
    /// The attack; empty in earlier tables.
    pub knock: Knock,
    /// The spaced pair's image; empty (mono) in earlier tables.
    pub image: Image,
    /// The strings' longitudinal motion; empty in earlier tables.
    pub longitudinal: Longitudinal,
    /// How the strings arrive; empty in earlier tables.
    pub arrival: Arrival,
    /// What the key up does; empty in earlier tables (the plain
    /// damper).
    pub damper: Damper,
}

/// A whole keyboard's tables.
#[derive(Clone, Debug, PartialEq)]
pub struct Tables {
    /// Use Overtone's impact predictor, shared soundboard and two-way bridge.
    /// Other table sets retain the original one-way open strings.
    pub overtone: bool,
    reference_velocity: f32,
    keys: Vec<Key>,
    index: [u16; 128],
    /// Each key's [`Derived`] values (as `keys`).
    derived: Vec<Derived>,
}

/// What a key's strike would otherwise compute the same way at every
/// strike, whatever the velocity, voicing, seed or sample rate: derived
/// once, off the audio thread, by [`Tables::new`] with exactly the
/// expressions [`Voice::start_with`] used, so a strike reads the same bits
/// it used to compute (a strike's setup is otherwise 25-50 µs, most of it these transcendentals).
#[derive(Clone, Debug, Default, PartialEq)]
struct Derived {
    /// Per mode, in strike order (every partial's modes, then the body
    /// ring's), before any is skipped: its longitudinal drive weight, the
    /// share of the string delay after which it arrives (arrival tables),
    /// the share of the key's rise it takes (tables without an arrival),
    /// its starting phase's cosine and sine, and its image's coefficients
    /// as fitted (not drawn to the middle; a voicing's centre still draws
    /// them at the strike).
    long_w: Vec<f32>,
    arrival: Vec<f64>,
    rise: Vec<f64>,
    phase: Vec<(f64, f64)>,
    pan: Vec<[f32; 4]>,
    /// The strings' power at the reference strike (the damper's mm per
    /// unit of amplitude).
    power: f64,
    /// The knock's modes' image coefficients, and its bands' channel gains
    /// and right-channel shares (`ngl`, `ngr`, `rho`, `sigma`).
    knock_modes: Vec<[f32; 4]>,
    knock_noise: Vec<[f32; 4]>,
}

impl Derived {
    fn new(key: &Key) -> Self {
        let mut d = Self::default();
        for (j, p) in key.partials.iter().chain(&key.body).enumerate() {
            let pan = if j < key.partials.len() {
                key.image.partials.get(j)
            } else {
                key.image.body.get(j - key.partials.len())
            };
            for (q, mode) in p.modes[..usize::from(p.mode_count)].iter().enumerate() {
                let hz = f64::from(p.hz) + f64::from(mode.detune_hz);
                d.long_w.push(if j < key.partials.len() {
                    let lg = &key.longitudinal;
                    let spread = f64::from(lg.spread_hz).max(1e-3);
                    lg.modes
                        .iter()
                        .map(|m| {
                            let x = (hz - 0.5 * f64::from(m.hz)) / spread;
                            libm::exp(-0.5 * x * x)
                        })
                        .sum::<f64>() as f32
                } else {
                    0.0
                });
                d.arrival.push(if j < key.partials.len() {
                    key.arrival.share(hz)
                } else {
                    1.0
                });
                d.rise.push(if j == 0 { 1.0 } else { rise_share(hz) });
                let ph = f64::from(mode.phase);
                d.phase.push((libm::cos(ph), libm::sin(ph)));
                d.pan.push(pan.map_or(MONO, |pp| coefficients(pp.of(q))));
            }
        }
        for p in key.partials.iter().chain(&key.body) {
            let g2: f64 = p.modes[..usize::from(p.mode_count)]
                .iter()
                .map(|m| f64::from(m.gain) * f64::from(m.gain))
                .sum();
            d.power += libm::pow(10.0, f64::from(p.level_db) / 10.0) * g2;
        }
        let image = &key.image;
        d.knock_modes = (0..key.knock.modes.len())
            .map(|j| image.knock_modes.get(j).map_or(MONO, coefficients))
            .collect();
        d.knock_noise = (0..key.knock.noise.len())
            .map(|j| {
                let pan = image.knock_noise.get(j).copied().unwrap_or_default();
                let rho = f64::from(pan.coherence.clamp(0.0, 1.0));
                [
                    amp(pan.left_db) as f32,
                    amp(pan.right_db) as f32,
                    rho as f32,
                    libm::sqrt(1.0 - rho * rho) as f32,
                ]
            })
            .collect();
        d
    }
}

const NONE: u16 = u16::MAX;

fn finite(v: f32) -> bool {
    v.is_finite()
}

impl Tables {
    /// Validate and index a keyboard's tables (off the audio thread).
    pub fn new(reference_velocity: f32, keys: Vec<Key>) -> Result<Self, Error> {
        if !(0.0..=1.0).contains(&reference_velocity) {
            return Err(Error::InvalidParameter);
        }
        let mut index = [NONE; 128];
        for (i, key) in keys.iter().enumerate() {
            let m = usize::from(key.midi);
            if m >= 128 || index[m] != NONE {
                return Err(Error::InvalidParameter);
            }
            if !finite(key.rise_seconds)
                || !(0.0..=0.5).contains(&key.rise_seconds)
                || !(0.0..=0.05).contains(&key.string_delay_seconds)
                || !finite(key.velocity_curve_db)
                || !(key.decay_velocity_oct.is_finite() && key.decay_velocity_oct.abs() <= 4.0)
                || !(key.excitation.slope_db.is_finite() && key.excitation.slope_db.abs() <= 120.0)
                || !(key.excitation.bright_db.is_finite() && key.excitation.bright_db.abs() <= 60.0)
                || !(0.0..=4.0).contains(&key.excitation.bright_power)
                || !(0.0..=MAX_CONTACT_SECONDS).contains(&key.excitation.contact_s)
                || !(0.0..=4.0).contains(&key.excitation.contact_exponent)
                || !(0.0..=16.0).contains(&key.excitation.rolloff)
                || key.partials.len() > MAX_PARTIALS
                || key.body.len() > MAX_BODY
                || !(key.hammer.is_empty()
                    || key.hammer.gains_db.len() == key.partials.len() * HAMMER_NODES)
                || !key.hammer.gains_db.iter().all(|g| g.is_finite() && g.abs() <= 160.0)
                || !(key.voicing.is_empty() || key.voicing.len() == key.partials.len())
                || !key.voicing.iter().flatten().all(|g| g.is_finite() && g.abs() <= 80.0)
                || !(key.strip.is_empty() || key.strip.len() == key.partials.len() * STRIP_NODES)
                || !key.strip.iter().all(|g| g.is_finite() && g.abs() <= 160.0)
                || !(key.strip_contact.is_empty() || key.strip_contact.len() == STRIP_NODES)
                || !key.strip_contact.iter().all(|g| g.is_finite() && g.abs() <= 8.0)
                || !(key.voicing_contact.is_empty() || key.voicing_contact.len() == 2)
                || !key.voicing_contact.iter().all(|g| g.is_finite() && g.abs() <= 4.0)
            {
                return Err(Error::InvalidParameter);
            }
            for p in key.partials.iter().chain(&key.body) {
                let count = usize::from(p.mode_count);
                if !(p.hz.is_finite() && p.hz > 0.0)
                    || !finite(p.level_db)
                    || !finite(p.velocity_db)
                    || count == 0
                    || count > MODES_PER_PARTIAL
                {
                    return Err(Error::InvalidParameter);
                }
                for mode in &p.modes[..count] {
                    if !finite(mode.detune_hz)
                        || !(mode.phase.is_finite() && mode.phase.abs() <= 8.0)
                        || !(mode.t60.is_finite() && mode.t60 > 0.0)
                        || !(mode.gain.is_finite() && mode.gain >= 0.0)
                    {
                        return Err(Error::InvalidParameter);
                    }
                }
            }
            let k = &key.knock;
            if !k.is_empty()
                && (!(k.pulse_seconds.is_finite()
                    && k.pulse_seconds > 0.0
                    && k.pulse_seconds <= MAX_PULSE_SECONDS)
                    || !(0.0..=2.0).contains(&k.pulse_exponent)
                    || !(k.slope_db.is_finite() && k.slope_db.abs() <= 120.0)
                    || !(k.law_modes.is_empty() || k.law_modes.len() == k.modes.len())
                    || !(k.law_noise.is_empty() || k.law_noise.len() == k.noise.len())
                    || !k.law_modes.iter().chain(&k.law_noise).flatten().all(|g| g.is_finite() && g.abs() <= 200.0))
            {
                return Err(Error::InvalidParameter);
            }
            if k.modes.len() > MAX_KNOCK_MODES || k.noise.len() > MAX_NOISE_BANDS {
                return Err(Error::InvalidParameter);
            }
            for km in k.modes.iter().chain(&k.noise) {
                if !(km.hz.is_finite() && km.hz > 0.0)
                    || !(km.level_db.is_finite() && km.level_db <= 40.0)
                    || !(km.t60.is_finite() && km.t60 > 0.0 && km.t60 <= 60.0)
                    || !(km.polarity == 1.0 || km.polarity == -1.0)
                {
                    return Err(Error::InvalidParameter);
                }
            }
            let im = &key.image;
            let fits = |len: usize, of: usize| len == 0 || len == of;
            if !fits(im.partials.len(), key.partials.len())
                || !fits(im.body.len(), key.body.len())
                || !fits(im.knock_modes.len(), k.modes.len())
                || !fits(im.knock_noise.len(), k.noise.len())
                || !(im.knock_lag_seconds.is_finite()
                    && im.knock_lag_seconds.abs() <= MAX_LAG_SECONDS)
                || !im
                    .partials
                    .iter()
                    .zip(&key.partials)
                    .chain(im.body.iter().zip(&key.body))
                    .all(|(pp, p)| partial_pan_ok(pp, p))
                || !im.knock_modes.iter().all(pan_ok)
                || !im.knock_noise.iter().all(|b| {
                    (-60.0..=12.0).contains(&b.left_db)
                        && (-60.0..=12.0).contains(&b.right_db)
                        && (0.0..=1.0).contains(&b.coherence)
                })
            {
                return Err(Error::InvalidParameter);
            }
            let lg = &key.longitudinal;
            if lg.modes.len() > MAX_LONGITUDINAL
                || !(lg.modes.is_empty()
                    || ((-60.0..=12.0).contains(&lg.left_db)
                        && (-60.0..=12.0).contains(&lg.right_db)
                        && lg.spread_hz.is_finite()
                        && lg.spread_hz > 0.0
                        && lg.spread_hz <= 4000.0))
                || !lg.modes.iter().all(|m| {
                    m.hz.is_finite()
                        && m.hz > 0.0
                        && (-60.0..=80.0).contains(&m.level_db)
                        && m.t60.is_finite()
                        && m.t60 > 0.0
                        && m.t60 <= 10.0
                })
            {
                return Err(Error::InvalidParameter);
            }
            let ar = &key.arrival;
            if !(ar.f0 == 0.0
                || (ar.f0.is_finite()
                    && (4.0..=10000.0).contains(&ar.f0)
                    && (0.0..=0.1).contains(&ar.b)
                    && (0.0..=1.0).contains(&ar.board)))
            {
                return Err(Error::InvalidParameter);
            }
            let d = &key.damper;
            let rate_ok = |r: &f32| r.is_finite() && (0.0..=10000.0).contains(r);
            let lists_ok = if d.damped {
                d.partials.len() == key.partials.len()
                    && d.body.len() == key.body.len()
                    && d.partials.iter().chain(&d.body).all(rate_ok)
                    && d.landing_seconds > 0.0
            } else {
                d.partials.is_empty() && d.body.is_empty()
            };
            if !lists_ok
                || !(0.0..=MAX_DAMPER_SECONDS).contains(&d.delay_seconds)
                || !(0.0..=MAX_DAMPER_SECONDS).contains(&d.landing_seconds)
                || !(0.0..=100.0).contains(&d.buzz)
                || !(-120.0..=40.0).contains(&d.thump_db)
                || !(0.0..=MAX_PULSE_SECONDS).contains(&d.thump_pulse_seconds)
            {
                return Err(Error::InvalidParameter);
            }
            index[m] = i as u16;
        }
        let derived = keys.iter().map(Derived::new).collect();
        Ok(Self {
            overtone: false,
            reference_velocity,
            keys,
            index,
            derived,
        })
    }
    /// Key `midi`'s table and its derived values.
    fn entry(&self, midi: u8) -> Option<(&Key, &Derived)> {
        let i = *self.index.get(usize::from(midi))?;
        (i != NONE).then(|| (&self.keys[usize::from(i)], &self.derived[usize::from(i)]))
    }
    pub fn reference_velocity(&self) -> f32 {
        self.reference_velocity
    }
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }
    pub fn key(&self, midi: u8) -> Option<&Key> {
        let i = *self.index.get(usize::from(midi))?;
        (i != NONE).then(|| &self.keys[usize::from(i)])
    }
    /// Modes a voice runs for `midi` (before culling), at most [`MAX_MODES`].
    pub fn mode_count(&self, midi: u8) -> usize {
        self.key(midi).map_or(0, |k| {
            k.partials
                .iter()
                .chain(&k.body)
                .map(|p| usize::from(p.mode_count))
                .sum::<usize>()
                .min(MAX_MODES)
        })
    }
}

/// One step of a bank of modes, eight at a time: the sum of their outputs
/// (`Im z`), then `z <- p z`.
#[inline(always)]
fn run(
    re: &mut [[f32; LANES]],
    im: &mut [[f32; LANES]],
    pr: &[[f32; LANES]],
    pi: &[[f32; LANES]],
) -> f32 {
    let mut acc = [0.0f32; LANES];
    for (((re, im), pr), pi) in re.iter_mut().zip(im.iter_mut()).zip(pr).zip(pi) {
        for l in 0..LANES {
            let (a, b) = (re[l], im[l]);
            acc[l] += b;
            re[l] = a * pr[l] - b * pi[l];
            im[l] = a * pi[l] + b * pr[l];
        }
    }
    ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7]))
}

/// One step of a knock's noise bands' cascades, eight to a lane: each
/// band's three resonators on its pole, the first driven by `drive` times
/// `noise` (`states`: the first, second and third resonators' real and
/// imaginary parts, in that order).
#[inline(always)]
fn cascade(
    drive: &[[f32; LANES]],
    noise: &[[f32; LANES]],
    (npr, npi): (&[[f32; LANES]], &[[f32; LANES]]),
    states: [&mut [f32; MAX_NOISE_BANDS]; 6],
    lanes: usize,
) {
    let [nre, nim, mre, mim, ore, oim] = states;
    let it = nre.as_chunks_mut::<LANES>().0[..lanes]
        .iter_mut()
        .zip(&mut nim.as_chunks_mut::<LANES>().0[..lanes])
        .zip(&mut mre.as_chunks_mut::<LANES>().0[..lanes])
        .zip(&mut mim.as_chunks_mut::<LANES>().0[..lanes])
        .zip(&mut ore.as_chunks_mut::<LANES>().0[..lanes])
        .zip(&mut oim.as_chunks_mut::<LANES>().0[..lanes])
        .zip(drive.iter().zip(noise))
        .zip(npr.iter().zip(npi));
    for (((((((nre, nim), mre), mim), ore), oim), (dr, no)), (pr, pi)) in it {
        for l in 0..LANES {
            let (a, b) = (nre[l], nim[l]);
            let (c, d) = (mre[l], mim[l]);
            let (e, f) = (ore[l], oim[l]);
            let (pr, pi) = (pr[l], pi[l]);
            ore[l] = e * pr - f * pi + c;
            oim[l] = e * pi + f * pr + d;
            mre[l] = c * pr - d * pi + a;
            mim[l] = c * pi + d * pr + b;
            nre[l] = a * pr - b * pi + dr[l] * no[l];
            nim[l] = a * pi + b * pr;
        }
    }
}

/// The outputs of a bank of modes (`Im z`) weighted by `w` and summed,
/// read before [`run`] steps them: the longitudinal motion's drive. A pass
/// of its own, so both loops vectorise.
#[inline(always)]
fn weighted(im: &[[f32; LANES]], w: &[[f32; LANES]]) -> f32 {
    let mut acc = [0.0f32; LANES];
    for (im, w) in im.iter().zip(w) {
        for l in 0..LANES {
            acc[l] += w[l] * im[l];
        }
    }
    ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7]))
}

/// The longitudinal resonances' running state: each channel's own states
/// on the same poles, and the last squared slope (the drive is its first
/// difference).
#[derive(Clone, Debug)]
struct LongBank {
    pr: [f32; MAX_LONGITUDINAL],
    pi: [f32; MAX_LONGITUDINAL],
    /// The input gain: the level, the first difference's gain and the
    /// resonance's peak taken out.
    gain: [f32; MAX_LONGITUDINAL],
    lre: [f32; MAX_LONGITUDINAL],
    lim: [f32; MAX_LONGITUDINAL],
    rre: [f32; MAX_LONGITUDINAL],
    rim: [f32; MAX_LONGITUDINAL],
    last_l: f32,
    last_r: f32,
    gl: f32,
    gr: f32,
    count: usize,
}

impl LongBank {
    fn new() -> Self {
        Self {
            pr: [0.0; MAX_LONGITUDINAL],
            pi: [0.0; MAX_LONGITUDINAL],
            gain: [0.0; MAX_LONGITUDINAL],
            lre: [0.0; MAX_LONGITUDINAL],
            lim: [0.0; MAX_LONGITUDINAL],
            rre: [0.0; MAX_LONGITUDINAL],
            rim: [0.0; MAX_LONGITUDINAL],
            last_l: 0.0,
            last_r: 0.0,
            gl: 1.0,
            gr: 1.0,
            count: 0,
        }
    }

    fn start(&mut self, lg: &Longitudinal, rate: f64) {
        self.count = 0;
        self.last_l = 0.0;
        self.last_r = 0.0;
        if lg.is_empty() {
            return;
        }
        let nyquist = 0.47 * rate;
        for m in &lg.modes {
            let hz = f64::from(m.hz);
            if self.count == MAX_LONGITUDINAL || hz >= nyquist {
                continue;
            }
            let w = core::f64::consts::TAU * hz / rate;
            let r = libm::exp(-core::f64::consts::LN_10 * 3.0 / (f64::from(m.t60) * rate));
            let i = self.count;
            (self.pr[i], self.pi[i]) =
                inside((r * libm::cos(w)) as f32, (r * libm::sin(w)) as f32, r);
            // A sinusoid of amplitude A at `hz` in the squared slope: its
            // first difference has amplitude 2 A sin(w / 2), and the
            // resonance's imaginary part answers a real sinusoid at its
            // peak with half the input over (1 - r).
            self.gain[i] = (amp(m.level_db) * (1.0 - r) / libm::sin(0.5 * w)) as f32;
            self.lre[i] = 0.0;
            self.lim[i] = 0.0;
            self.rre[i] = 0.0;
            self.rim[i] = 0.0;
            self.count += 1;
        }
        self.gl = amp(lg.left_db) as f32;
        self.gr = amp(lg.right_db) as f32;
    }

    /// The left (or mono) channel's next sample from its slope `s`.
    #[inline(always)]
    fn left(&mut self, s: f32) -> f32 {
        let u = s * s;
        let d = u - self.last_l;
        self.last_l = u;
        let mut out = 0.0;
        for i in 0..self.count {
            let (a, b) = (self.lre[i], self.lim[i]);
            out += b;
            self.lre[i] = a * self.pr[i] - b * self.pi[i] + self.gain[i] * d;
            self.lim[i] = a * self.pi[i] + b * self.pr[i];
        }
        out
    }

    /// The right channel's next sample from its slope `s`.
    #[inline(always)]
    fn right(&mut self, s: f32) -> f32 {
        let u = s * s;
        let d = u - self.last_r;
        self.last_r = u;
        let mut out = 0.0;
        for i in 0..self.count {
            let (a, b) = (self.rre[i], self.rim[i]);
            out += b;
            self.rre[i] = a * self.pr[i] - b * self.pi[i] + self.gain[i] * d;
            self.rim[i] = a * self.pi[i] + b * self.pr[i];
        }
        out
    }

    /// Damp every resonance to at most `target` per sample.
    fn damp(&mut self, target: f32) {
        for i in 0..self.count {
            let r = libm::sqrtf(self.pr[i] * self.pr[i] + self.pi[i] * self.pi[i]);
            if r > target {
                let k = target / r;
                self.pr[i] *= k;
                self.pi[i] *= k;
            }
        }
    }
}

/// The hammer's voicing at a strike. `hardness` is in octaves of
/// velocity: a hammer `h` harder strikes with the brightness (the
/// excitation's brightness law) and the contact (the knock's pulse) of a
/// strike `2^h` times as hard, without its loudness. Keys without an
/// excitation law tilt their partials by [`HARD_TILT_DB_PER_OCTAVE`] per
/// octave above the fundamental instead. Zero is the fitted hammer.
///
/// `felt` (0..1) is a strip of felt between the hammer and the
/// strings, as an upright's practice rail lowers: the knock's contact
/// lasts as long as a strike [`FELT_CONTACT_OCTAVES`] octaves softer
/// (its pulse longer, so its spectrum stops lower) and the knock sounds
/// [`FELT_KNOCK_DB`] dB quieter, at 1. The strings' tone is the hammer's
/// (`hardness`) and the voice chain's; the dampers are untouched. Zero is
/// no strip.
///
/// On tables with a baked strip ([`Key::strip`]) `felt` is the
/// strip's thickness (0..1 of the baked one) and none of the above is
/// set by hand: each partial takes the simulated strip's change at the
/// strike's velocity (a hard blow bottoms the strip out), the knock's
/// contact lengthens as the simulated contact does ([`Key::strip_contact`])
/// and the knock falls as the fundamental does. On tables with a baked
/// voicing ([`Key::voicing`]) `hardness` is octaves of the felt's static
/// stiffness at fixed loudness, not of hammer speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voicing {
    pub hardness: f32,
    pub felt: f32,
    /// Modes under this (Hz) are imaged in the middle, in phase, at their
    /// channels' mean power, fading to the fitted image an octave up (the recordings' spaced pair puts a key's low partials far
    /// out of
    /// phase, which swims on headphones and empties a mono fold-down). 0
    /// is the fitted image.
    pub centre_hz: f32,
}
impl Voicing {
    /// The fitted hammer.
    pub const NEUTRAL: Self = Self {
        hardness: 0.0,
        felt: 0.0,
        centre_hz: 0.0,
    };
}
/// The highest [`Voicing::centre_hz`].
pub const MAX_CENTRE_HZ: f64 = 500.0;
/// How much softer the knock's contact is through a full felt strip, in
/// octaves of velocity.
pub const FELT_CONTACT_OCTAVES: f64 = 1.5;
/// How much quieter the knock is through a full felt strip, dB.
pub const FELT_KNOCK_DB: f64 = 9.0;
/// A unit of hardness, in the hammer's impulse (dB): an octave of hammer
/// speed, for keys with a contact law ([`Excitation::contact_s`]).
pub const HARD_IMPULSE_DB: f64 = 6.020_599_913_279_624;
/// The tilt of a unit of hardness on a key without an excitation law (dB
/// per octave above its first partial).
pub const HARD_TILT_DB_PER_OCTAVE: f64 = 3.0;
/// A knock's noise band's cost in mode units ([`Voice::work`]), roughly:
/// two cascades of three resonators against a mode's two channels of one.
pub const BAND_UNITS: usize = 4;

/// [`Voice::next_frame`] culls every this many frames from the strike, as
/// a block render in blocks of this many does.
pub const FRAME_CULL: u32 = 128;

/// One sounding key: its modes' states and poles in fixed arrays.
#[derive(Clone, Debug)]
pub struct Voice {
    pub(crate) overtone: bool,
    ports: bridge::Ports,
    re: [f32; MAX_MODES],
    im: [f32; MAX_MODES],
    pr: [f32; MAX_MODES],
    pi: [f32; MAX_MODES],
    /// The image: with one, `re`/`im` hold each mode's left channel
    /// (`c_l z`) and these its right (`c_r z`): the same pole twice, so
    /// each channel runs the mono loop. Zero without an image.
    re2: [f32; MAX_MODES],
    im2: [f32; MAX_MODES],
    /// Whether the strings have an image (else both channels are mono).
    stereo: bool,
    /// Each mode's weight in the longitudinal drive (how near it sits to a
    /// resonance's half; zero for the body ring), read only with a
    /// longitudinal motion.
    w: [f32; MAX_MODES],
    long: LongBank,
    live: usize,
    rate: f32,
    ramp: u32,
    ramp_len: u32,
    /// Samples before the strings start.
    wait: u32,
    knock: KnockBank,
    /// The arrival: every mode in `order` by `due` (samples
    /// after the strings start), its state held in `z0` (`re`, `im`,
    /// `re2`, `im2`) and zero in the bank till then. `next` of `pending`
    /// have arrived and those from `rising` on are still rising (over
    /// `rise` samples); `clock` counts the strings' samples. Culling waits
    /// until every mode has risen.
    due: [u32; MAX_MODES],
    contact_id: [u8; MAX_MODES],
    z0: [[f32; 4]; MAX_MODES],
    order: [u16; MAX_MODES],
    pending: usize,
    next: usize,
    rising: usize,
    rise: u32,
    /// Each mode's own rise, samples: a key without
    /// an arrival rises per mode by [`rise_share`], low modes over the
    /// key's whole rise and high ones faster; an arrival's modes share
    /// `rise`.
    rise_len: [u32; MAX_MODES],
    clock: u32,
    /// The damper: each mode's pole factor per landing step (its felt
    /// rate spread over the landing), the key-up thump, and the damper's
    /// state.
    dstep: [f32; MAX_MODES],
    /// Each mode's full felt rate as the log of its per-sample pole factor
    /// (0 undamped), for a grip below full and a relift.
    felt: [f32; MAX_MODES],
    /// Each mode's free pole radius (its own losses only), so a grip is
    /// set absolutely, never by accumulated factors.
    rad_free: [f32; MAX_MODES],
    thump: KnockBank,
    damper: DamperState,
    /// The bend: each mode's unbent angle per sample and its cosine
    /// and sine, its pole's radius (kept through the damper and release,
    /// so a bend never rounds it), and the frequency ratio now.
    w0: [f32; MAX_MODES],
    c0: [f32; MAX_MODES],
    s0: [f32; MAX_MODES],
    rad: [f32; MAX_MODES],
    bend: f32,
    /// The strings' cull floor, squared ([`FLOOR`] unless set).
    floor_sq: f32,
    /// While [`Voice::next_frame`] renders: culling waits for the block's
    /// end, `cull_clock` frames in.
    deferred: bool,
    cull_clock: u32,
}

/// Where a voice's damper is.
#[derive(Clone, Copy, Debug, Default)]
struct DamperState {
    /// The key has a damper table (else the plain damper).
    present: bool,
    /// The key has a damper (else its strings ring on).
    damped: bool,
    /// The key has come up.
    released: bool,
    /// The damper is on its way down or landing.
    active: bool,
    /// Fitted decay time relative to the table, for the felt only.
    time: f32,
    /// Effective felt compression when settled against the string.
    grip_mm: f32,
    /// Samples from the key up to the felt's contact.
    delay: u32,
    /// Landing steps of [`DAMPER_STEP`] samples.
    steps: u32,
    /// Samples left before the contact, steps left, samples since it.
    wait: u32,
    left: u32,
    clock: u32,
    /// The buzz's gain, each channel's string amplitude at the key up and
    /// its last contact.
    buzz: f32,
    amp_l: f32,
    amp_r: f32,
    inv_l: f32,
    inv_r: f32,
    last_l: f32,
    last_r: f32,
    /// The felt's grip applied to the poles (1 resting; see
    /// [`felt_grip`]), the pedal's travel at the key up, whether the grip
    /// follows the strings' amplitude (a raised felt), mm of string per
    /// unit of the strings' amplitude, and frames to the next reading.
    grip: f32,
    lift: f32,
    follow: bool,
    /// The grip the buzz and thump were scaled by at the key up (1: none),
    /// so a relift restores exactly that.
    scaled: f32,
    mm: f32,
    grip_clock: u32,
}

/// The attack's running state: the body modes the pulse drives, the noise
/// bands, the pulse itself and the noise generator.
#[derive(Clone, Debug)]
struct KnockBank {
    re: [f32; MAX_KNOCK_MODES],
    im: [f32; MAX_KNOCK_MODES],
    pr: [f32; MAX_KNOCK_MODES],
    pi: [f32; MAX_KNOCK_MODES],
    /// Each mode's gain on the force.
    gain: [f32; MAX_KNOCK_MODES],
    modes: usize,
    nre: [f32; MAX_NOISE_BANDS],
    nim: [f32; MAX_NOISE_BANDS],
    /// Each band is three resonators in cascade (a skirt falling 36 dB per
    /// octave, as the knock's own does over its top), the second's and the
    /// third's states here.
    mre: [f32; MAX_NOISE_BANDS],
    mim: [f32; MAX_NOISE_BANDS],
    ore: [f32; MAX_NOISE_BANDS],
    oim: [f32; MAX_NOISE_BANDS],
    npr: [f32; MAX_NOISE_BANDS],
    npi: [f32; MAX_NOISE_BANDS],
    /// Each band's envelope peak (output amplitude), its envelope now, its
    /// decay per sample and the input scale that gives that amplitude.
    peak: [f32; MAX_NOISE_BANDS],
    env: [f32; MAX_NOISE_BANDS],
    decay: [f32; MAX_NOISE_BANDS],
    scale: [f32; MAX_NOISE_BANDS],
    bands: usize,
    pulse: u32,
    pulse_len: u32,
    seed: u32,
    /// The image. Modes: `L = klr Re z + kli Im z`, `R = krr Re z + kri Im z`.
    klr: [f32; MAX_KNOCK_MODES],
    kli: [f32; MAX_KNOCK_MODES],
    krr: [f32; MAX_KNOCK_MODES],
    kri: [f32; MAX_KNOCK_MODES],
    /// Bands: each channel's gain, and the right channel's share of the
    /// left's noise (`rho`) and of its own (`sigma`, root of `1 - rho^2`),
    /// which runs through a second cascade of the same band.
    ngl: [f32; MAX_NOISE_BANDS],
    ngr: [f32; MAX_NOISE_BANDS],
    rho: [f32; MAX_NOISE_BANDS],
    sigma: [f32; MAX_NOISE_BANDS],
    n2re: [f32; MAX_NOISE_BANDS],
    n2im: [f32; MAX_NOISE_BANDS],
    m2re: [f32; MAX_NOISE_BANDS],
    m2im: [f32; MAX_NOISE_BANDS],
    o2re: [f32; MAX_NOISE_BANDS],
    o2im: [f32; MAX_NOISE_BANDS],
    seed2: u32,
    /// The later channel's knock waits here `lag` samples.
    line: [f32; LAG_LINE],
    line_at: usize,
    lag: usize,
    /// Which channel is later: the right (true) or the left.
    lag_right: bool,
    stereo: bool,
    /// The arrival: the board modes take `early` of their
    /// drive over the `board_lag` samples before the fundamental arrives
    /// and the rest as the pulse then (the noise bands at the strike);
    /// `bclock` counts samples for it. Zero lag: one pulse at the strike,
    /// as before.
    board_lag: u32,
    early: f32,
    bclock: u32,
    /// Samples before the bank starts ([`ARMED`]: waiting for its cue, as
    /// the key-up thump does until the key comes up). Zero for the strike.
    hold: u32,
    /// Culling waits for the voice's block end ([`Voice::next_frame`]).
    deferred: bool,
}

/// A [`KnockBank`] set but waiting for its cue.
const ARMED: u32 = u32::MAX;

impl KnockBank {
    fn new() -> Self {
        Self {
            re: [0.0; MAX_KNOCK_MODES],
            im: [0.0; MAX_KNOCK_MODES],
            pr: [0.0; MAX_KNOCK_MODES],
            pi: [0.0; MAX_KNOCK_MODES],
            gain: [0.0; MAX_KNOCK_MODES],
            modes: 0,
            nre: [0.0; MAX_NOISE_BANDS],
            nim: [0.0; MAX_NOISE_BANDS],
            mre: [0.0; MAX_NOISE_BANDS],
            mim: [0.0; MAX_NOISE_BANDS],
            ore: [0.0; MAX_NOISE_BANDS],
            oim: [0.0; MAX_NOISE_BANDS],
            npr: [0.0; MAX_NOISE_BANDS],
            npi: [0.0; MAX_NOISE_BANDS],
            peak: [0.0; MAX_NOISE_BANDS],
            env: [0.0; MAX_NOISE_BANDS],
            decay: [0.0; MAX_NOISE_BANDS],
            scale: [0.0; MAX_NOISE_BANDS],
            bands: 0,
            pulse: 0,
            pulse_len: 0,
            seed: 0x9e37_79b9,
            klr: [0.0; MAX_KNOCK_MODES],
            kli: [0.0; MAX_KNOCK_MODES],
            krr: [0.0; MAX_KNOCK_MODES],
            kri: [0.0; MAX_KNOCK_MODES],
            ngl: [0.0; MAX_NOISE_BANDS],
            ngr: [0.0; MAX_NOISE_BANDS],
            rho: [0.0; MAX_NOISE_BANDS],
            sigma: [0.0; MAX_NOISE_BANDS],
            n2re: [0.0; MAX_NOISE_BANDS],
            n2im: [0.0; MAX_NOISE_BANDS],
            m2re: [0.0; MAX_NOISE_BANDS],
            m2im: [0.0; MAX_NOISE_BANDS],
            o2re: [0.0; MAX_NOISE_BANDS],
            o2im: [0.0; MAX_NOISE_BANDS],
            seed2: 0x3c6e_f372,
            line: [0.0; LAG_LINE],
            line_at: 0,
            lag: 0,
            lag_right: true,
            stereo: false,
            board_lag: 0,
            early: 1.0,
            bclock: 0,
            hold: 0,
            deferred: false,
        }
    }

    fn is_active(&self) -> bool {
        (self.modes > 0 || self.bands > 0) && self.hold != ARMED
    }

    fn stop(&mut self) {
        self.modes = 0;
        self.bands = 0;
        self.pulse = 0;
        self.pulse_len = 0;
        self.stereo = false;
        self.board_lag = 0;
        self.early = 1.0;
        self.bclock = 0;
        self.hold = 0;
    }

    /// The board modes' force this sample with the arrival:
    /// `early` of it spread over the lead-in as one raised cosine from the
    /// strike to the fundamental's arrival (the string's stretch, pulled
    /// through to the bridge at once by its fast longitudinal wave, grows
    /// as the hammer's wave runs out along it), and the rest the hammer's
    /// pulse when the fundamental arrives. Unit area either way.
    #[inline(always)]
    fn board_force(&mut self) -> f32 {
        let len = self.pulse_len.max(1);
        let lag = self.board_lag.max(1);
        let t = self.bclock;
        self.bclock = t.saturating_add(1);
        if t < lag {
            let x = (t as f32 + 0.5) / lag as f32;
            self.early * (1.0 - libm::cosf(core::f32::consts::TAU * x)) / lag as f32
        } else if t - lag < len {
            let x = ((t - lag) as f32 + 0.5) / len as f32;
            (1.0 - self.early) * (1.0 - libm::cosf(core::f32::consts::TAU * x)) / len as f32
        } else {
            0.0
        }
    }

    /// Whether every pulse has been delivered (culling may start).
    fn delivered(&self) -> bool {
        let len = self.pulse_len.max(1);
        self.pulse >= len && (self.board_lag == 0 || self.bclock >= self.board_lag + len)
    }

    /// Set the bank for `knock` struck at `v`: the pulse, every mode's pole
    /// and force gain, every band's pole, peak, decay and input scale.
    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        knock: &Knock,
        image: &Image,
        derived: &Derived,
        v: f32,
        contact: f32,
        v_ref: f32,
        rate: f64,
        midi: u8,
        tilt: Option<(Excitation, f64, f64)>,
    ) {
        let seconds = f64::from(knock.pulse_at(contact, v_ref));
        // The knock's own law, where the tables carry it, in place of the
        // broadband slope and the contact tilt for the modes or bands it
        // covers (each at its frequency); the rest as before.
        let broadband = f64::from(knock.slope_db) * f64::from(v - v_ref);
        self.set(knock, image, derived, seconds, broadband, rate, midi, tilt, Some(f64::from(v - v_ref)));
    }

    /// Set the bank for the key-up thump: `knock`'s modes and bands
    /// driven by a pulse `seconds` long, `offset_db` against the strike's
    /// knock at the reference velocity, armed until [`Self::fire`].
    #[allow(clippy::too_many_arguments)]
    fn arm(
        &mut self,
        knock: &Knock,
        image: &Image,
        derived: &Derived,
        seconds: f32,
        offset_db: f32,
        rate: f64,
        midi: u8,
    ) {
        self.set(
            knock,
            image,
            derived,
            f64::from(seconds),
            f64::from(offset_db),
            rate,
            midi,
            None,
            None,
        );
        if self.modes > 0 || self.bands > 0 {
            self.hold = ARMED;
        }
    }

    /// Every mode's and band's level times `k` (a lifted damper's softer
    /// thump).
    fn scale_level(&mut self, k: f32) {
        for g in &mut self.gain[..self.modes] {
            *g *= k;
        }
        for p in &mut self.peak[..self.bands] {
            *p *= k;
        }
    }

    /// Start an armed bank `after` samples from now.
    fn fire(&mut self, after: u32) {
        if self.hold == ARMED {
            self.hold = after.min(ARMED - 1);
        }
    }

    /// Set the bank for `knock` driven by a pulse `seconds` long, every
    /// level `broadband` dB up, and, given a hammer `tilt` (its law, the
    /// strike's contact and the reference contact), each mode and band by
    /// the hammer spectrum's change at its frequency; given `law_x` (the
    /// strike's velocity less the reference), each by the knock's own law.
    #[allow(clippy::too_many_arguments)]
    fn set(
        &mut self,
        knock: &Knock,
        image: &Image,
        derived: &Derived,
        seconds: f64,
        broadband: f64,
        rate: f64,
        midi: u8,
        tilt: Option<(Excitation, f64, f64)>,
        law_x: Option<f64>,
    ) {
        let tilt_db = |hz: f64| {
            tilt.map_or(0.0, |(e, t, t0)| e.spectrum_db(hz, t) - e.spectrum_db(hz, t0))
        };
        // A mode's or band's velocity term: the knock's own law where the
        // tables give one for it, else the broadband slope and the tilt.
        // (the old sum's order kept exactly where no law applies)
        let law = |l: &[[f32; 2]], j: usize, level: f64, hz: f64| -> f64 {
            match (law_x, l.get(j)) {
                (Some(x), Some(sq)) => level + (f64::from(sq[0]) * x + f64::from(sq[1]) * x * x),
                _ => level + broadband + tilt_db(hz),
            }
        };
        self.stop();
        if knock.is_empty() {
            return;
        }
        self.stereo = !image.knock_is_empty();
        let nyquist = 0.47 * rate;
        self.pulse_len = ((seconds * rate).round() as u32).max(1);
        let decay = |t60: f32| libm::exp(-core::f64::consts::LN_10 * 3.0 / (f64::from(t60) * rate));
        // A third of an octave, in octaves either side of the centre.
        let third = libm::exp2(1.0 / 6.0) - libm::exp2(-1.0 / 6.0);
        for (j, m) in knock.modes.iter().enumerate() {
            if self.modes == MAX_KNOCK_MODES || f64::from(m.hz) >= nyquist {
                continue;
            }
            let w = core::f64::consts::TAU * f64::from(m.hz) / rate;
            let r = decay(m.t60);
            let i = self.modes;
            (self.pr[i], self.pi[i]) =
                inside((r * libm::cos(w)) as f32, (r * libm::sin(w)) as f32, f64::from(r));
            self.re[i] = 0.0;
            self.im[i] = 0.0;
            self.gain[i] = (libm::pow(
                10.0,
                law(&knock.law_modes, j, f64::from(m.level_db), f64::from(m.hz)) / 20.0,
            ) * f64::from(m.polarity)) as f32;
            // (`image.knock_modes`' coefficients, derived)
            let c = derived.knock_modes[j];
            self.klr[i] = c[0];
            self.kli[i] = c[1];
            self.krr[i] = c[2];
            self.kri[i] = c[3];
            self.modes += 1;
        }
        for (j, b) in knock.noise.iter().enumerate() {
            let hz = f64::from(b.hz);
            if self.bands == MAX_NOISE_BANDS || hz >= nyquist {
                continue;
            }
            // Three resonators in cascade, a third of an octave wide
            // together (each 1 / 0.51 of that).
            let bw = hz * third / 0.51;
            let r = libm::exp(-core::f64::consts::PI * bw / rate).min(0.9999);
            let w = core::f64::consts::TAU * hz / rate;
            let level = law(&knock.law_noise, j, f64::from(b.level_db), hz)
                + 20.0 * libm::log10(band_pulse_gain(hz, seconds).max(1e-6));
            let i = self.bands;
            self.npr[i] = (r * libm::cos(w)) as f32;
            self.npi[i] = (r * libm::sin(w)) as f32;
            self.nre[i] = 0.0;
            self.nim[i] = 0.0;
            self.mre[i] = 0.0;
            self.mim[i] = 0.0;
            self.ore[i] = 0.0;
            self.oim[i] = 0.0;
            self.peak[i] = libm::pow(10.0, level / 20.0) as f32;
            self.env[i] = 0.0;
            self.decay[i] = decay(b.t60) as f32;
            // Uniform noise in [-1, 1) has variance 1/3; the cascade's
            // output (its imaginary part) has variance
            // var (1 + 4 x + x^2) / (2 (1 - x)^5), x = r^2.
            let x = r * r;
            let q = 1.0 - x;
            self.scale[i] = libm::sqrt(3.0 * q * q * q * q * q / (1.0 + 4.0 * x + x * x)) as f32;
            // (`image.knock_noise`' gains and shares, derived)
            [self.ngl[i], self.ngr[i], self.rho[i], self.sigma[i]] = derived.knock_noise[j];
            self.n2re[i] = 0.0;
            self.n2im[i] = 0.0;
            self.m2re[i] = 0.0;
            self.m2im[i] = 0.0;
            self.o2re[i] = 0.0;
            self.o2im[i] = 0.0;
            self.bands += 1;
        }
        self.clear_padding();
        self.pulse = 0;
        // The noise differs from key to key and strike to strike, the
        // same bits every run.
        self.seed = self
            .seed
            .wrapping_mul(0x2c1b_3c6d)
            .wrapping_add(0x297a_2d39 ^ u32::from(midi));
        if self.stereo {
            // The right channel's own noise, as reproducible as the left's.
            self.seed2 = self
                .seed2
                .wrapping_mul(0x2c1b_3c6d)
                .wrapping_add(0x5851_f42d ^ u32::from(midi));
            let lag = (f64::from(image.knock_lag_seconds) * rate).round();
            self.lag = (lag.abs() as usize).min(LAG_LINE - 1);
            self.lag_right = lag >= 0.0;
            self.line.fill(0.0);
            self.line_at = 0;
        }
    }

    fn clear_padding(&mut self) {
        let end = self.modes.div_ceil(LANES) * LANES;
        for i in self.modes..end.min(MAX_KNOCK_MODES) {
            self.re[i] = 0.0;
            self.im[i] = 0.0;
            self.pr[i] = 0.0;
            self.pi[i] = 0.0;
            self.gain[i] = 0.0;
            self.klr[i] = 0.0;
            self.kli[i] = 0.0;
            self.krr[i] = 0.0;
            self.kri[i] = 0.0;
        }
    }

    /// Add the knock's next samples into `out`.
    fn render_add(&mut self, out: &mut [f32]) {
        if self.stereo {
            // A mono output of an imaged knock: its mid channel.
            self.render_image(out.len(), |i, l, r| out[i] += 0.5 * (l + r));
        } else {
            self.render_mono(out.len(), |i, v| out[i] += v);
        }
    }

    /// The mono knock's next `count` samples, each handed to `emit`.
    #[inline(always)]
    fn render_mono(&mut self, count: usize, mut emit: impl FnMut(usize, f32)) {
        if !self.is_active() {
            return;
        }
        let skip = (self.hold as usize).min(count);
        self.hold -= skip as u32;
        let lanes = self.modes.div_ceil(LANES) * LANES;
        let len = self.pulse_len.max(1);
        for o in skip..count {
            // The force: a unit-area raised cosine, and how much of it has
            // been delivered (the noise envelope's rise).
            let (force, delivered) = if self.pulse < len {
                let x = (self.pulse as f32 + 0.5) / len as f32;
                let c = libm::cosf(core::f32::consts::TAU * x);
                let done = x - libm::sinf(core::f32::consts::TAU * x) / core::f32::consts::TAU;
                self.pulse += 1;
                ((1.0 - c) / len as f32, Some(done))
            } else {
                (0.0, None)
            };
            let mforce = if self.board_lag == 0 {
                force
            } else {
                self.board_force()
            };
            let mut acc = [0.0f32; LANES];
            let (re, _) = self.re[..lanes].as_chunks_mut::<LANES>();
            let (im, _) = self.im[..lanes].as_chunks_mut::<LANES>();
            let (pr, _) = self.pr[..lanes].as_chunks::<LANES>();
            let (pi, _) = self.pi[..lanes].as_chunks::<LANES>();
            let (g, _) = self.gain[..lanes].as_chunks::<LANES>();
            for ((((re, im), pr), pi), g) in re.iter_mut().zip(im.iter_mut()).zip(pr).zip(pi).zip(g)
            {
                for l in 0..LANES {
                    let (a, b) = (re[l], im[l]);
                    acc[l] += b;
                    re[l] = a * pr[l] - b * pi[l] + g[l] * mforce;
                    im[l] = a * pi[l] + b * pr[l];
                }
            }
            let mut sum =
                ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7]));
            if self.bands > 0 {
                // Each band its own noise (xorshift32, uniform in [-1, 1)):
                // bands sharing one would cancel where their skirts
                // overlap, out of phase. Drawn first, in band order, so the
                // bands then run side by side (bit for bit as one by one).
                let n = self.bands;
                let mut noise = [0.0f32; MAX_NOISE_BANDS];
                for v in &mut noise[..n] {
                    *v = xorshift(&mut self.seed);
                }
                for i in 0..n {
                    sum += self.oim[i];
                }
                self.bands_step(delivered, &noise, None);
            }
            emit(o, sum);
        }
        if self.delivered() && !self.deferred {
            self.cull();
        }
    }

    /// The force and how much of it has been delivered, this sample.
    fn force(&mut self) -> (f32, Option<f32>) {
        let len = self.pulse_len.max(1);
        if self.pulse < len {
            let x = (self.pulse as f32 + 0.5) / len as f32;
            let c = libm::cosf(core::f32::consts::TAU * x);
            let done = x - libm::sinf(core::f32::consts::TAU * x) / core::f32::consts::TAU;
            self.pulse += 1;
            ((1.0 - c) / len as f32, Some(done))
        } else {
            (0.0, None)
        }
    }

    /// Add the knock's next samples into both channels. Without an
    /// image, the mono knock in both, bit for bit [`Self::render_add`]'s.
    fn render_add_stereo(&mut self, left: &mut [f32], right: &mut [f32]) {
        if !self.stereo {
            self.render_mono(left.len(), |i, v| {
                left[i] += v;
                right[i] += v;
            });
            return;
        }
        self.render_image(left.len(), |i, l, r| {
            left[i] += l;
            right[i] += r;
        });
    }

    /// The imaged knock's next `count` samples, each pair handed to `emit`.
    #[inline(always)]
    fn render_image(&mut self, count: usize, mut emit: impl FnMut(usize, f32, f32)) {
        if !self.is_active() {
            return;
        }
        let skip = (self.hold as usize).min(count);
        self.hold -= skip as u32;
        let lanes = self.modes.div_ceil(LANES) * LANES;
        for o in skip..count {
            let (force, delivered) = self.force();
            let mforce = if self.board_lag == 0 {
                force
            } else {
                self.board_force()
            };
            let mut al = [0.0f32; LANES];
            let mut ar = [0.0f32; LANES];
            let (re, _) = self.re[..lanes].as_chunks_mut::<LANES>();
            let (im, _) = self.im[..lanes].as_chunks_mut::<LANES>();
            let (pr, _) = self.pr[..lanes].as_chunks::<LANES>();
            let (pi, _) = self.pi[..lanes].as_chunks::<LANES>();
            let (g, _) = self.gain[..lanes].as_chunks::<LANES>();
            let (lr, _) = self.klr[..lanes].as_chunks::<LANES>();
            let (li, _) = self.kli[..lanes].as_chunks::<LANES>();
            let (rr, _) = self.krr[..lanes].as_chunks::<LANES>();
            let (ri, _) = self.kri[..lanes].as_chunks::<LANES>();
            for ((((((((re, im), pr), pi), g), lr), li), rr), ri) in re
                .iter_mut()
                .zip(im.iter_mut())
                .zip(pr)
                .zip(pi)
                .zip(g)
                .zip(lr)
                .zip(li)
                .zip(rr)
                .zip(ri)
            {
                for l in 0..LANES {
                    let (a, b) = (re[l], im[l]);
                    al[l] += lr[l] * a + li[l] * b;
                    ar[l] += rr[l] * a + ri[l] * b;
                    re[l] = a * pr[l] - b * pi[l] + g[l] * mforce;
                    im[l] = a * pi[l] + b * pr[l];
                }
            }
            let mut sl = ((al[0] + al[1]) + (al[2] + al[3])) + ((al[4] + al[5]) + (al[6] + al[7]));
            let mut sr = ((ar[0] + ar[1]) + (ar[2] + ar[3])) + ((ar[4] + ar[5]) + (ar[6] + ar[7]));
            if self.bands > 0 {
                // Each band's noise and, where the right channel has its own
                // share, that cascade's own noise, drawn first in band order
                // (two streams), so the bands then run side by side, bit for
                // bit as one by one; the channels sum in band order.
                let n = self.bands;
                let mut noise = [0.0f32; MAX_NOISE_BANDS];
                let mut own = [0.0f32; MAX_NOISE_BANDS];
                for i in 0..n {
                    noise[i] = xorshift(&mut self.seed);
                    if self.sigma[i] > 0.0 {
                        own[i] = xorshift(&mut self.seed2);
                    }
                }
                // The channels hear the cascades' outputs before this step.
                for i in 0..n {
                    let f = self.oim[i];
                    sl += self.ngl[i] * f;
                    let mut right = self.rho[i] * f;
                    if self.sigma[i] > 0.0 {
                        right += self.sigma[i] * self.o2im[i];
                    }
                    sr += self.ngr[i] * right;
                }
                self.bands_step(delivered, &noise, Some(&own));
            }
            // The later channel waits on the line.
            if self.lag > 0 {
                let at = self.line_at;
                let late = if self.lag_right { &mut sr } else { &mut sl };
                self.line[at] = *late;
                *late = self.line[(at + LAG_LINE - self.lag) & (LAG_LINE - 1)];
                self.line_at = (at + 1) & (LAG_LINE - 1);
            }
            emit(o, sl, sr);
        }
        if self.delivered() && !self.deferred {
            self.cull();
        }
    }

    /// One step of every noise band's envelope and cascade, driven by
    /// `noise` (and, given `own`, the right channel's own cascade): each
    /// band alone, so the loop runs them eight to a lane. The arithmetic is
    /// each band's as written one by one. A band without a right-channel
    /// share of its own runs its own cascade too: undriven from rest it
    /// stays at zero, and nothing reads it.
    #[inline(always)]
    fn bands_step(
        &mut self,
        delivered: Option<f32>,
        noise: &[f32; MAX_NOISE_BANDS],
        own: Option<&[f32; MAX_NOISE_BANDS]>,
    ) {
        // Whole lanes of eight: the bands past the last are spare storage
        // (never read: a strike sets every band it uses), so running them
        // too costs nothing and keeps the loop in vector registers.
        let lanes = self.bands.div_ceil(LANES);
        match delivered {
            Some(x) => {
                for (e, p) in self.env.as_chunks_mut::<LANES>().0[..lanes].iter_mut().zip(self.peak.as_chunks::<LANES>().0) {
                    for l in 0..LANES {
                        e[l] = p[l] * x;
                    }
                }
            }
            None => {
                for (e, d) in self.env.as_chunks_mut::<LANES>().0[..lanes].iter_mut().zip(self.decay.as_chunks::<LANES>().0) {
                    for l in 0..LANES {
                        e[l] *= d[l];
                    }
                }
            }
        }
        let mut drive = [[0.0f32; LANES]; MAX_NOISE_BANDS / LANES];
        for ((d, e), s) in drive[..lanes].iter_mut().zip(self.env.as_chunks::<LANES>().0).zip(self.scale.as_chunks::<LANES>().0) {
            for l in 0..LANES {
                d[l] = e[l] * s[l];
            }
        }
        let p = (&self.npr.as_chunks::<LANES>().0[..lanes], &self.npi.as_chunks::<LANES>().0[..lanes]);
        cascade(
            &drive[..lanes],
            &noise.as_chunks::<LANES>().0[..lanes],
            p,
            [&mut self.nre, &mut self.nim, &mut self.mre, &mut self.mim, &mut self.ore, &mut self.oim],
            lanes,
        );
        if let Some(own) = own {
            cascade(
                &drive[..lanes],
                &own.as_chunks::<LANES>().0[..lanes],
                p,
                [&mut self.n2re, &mut self.n2im, &mut self.m2re, &mut self.m2im, &mut self.o2re, &mut self.o2im],
                lanes,
            );
        }
    }

    /// Drop modes under the floor and bands whose envelope and ring have.
    fn cull(&mut self) {
        let mut i = 0;
        let before = self.modes;
        while i < self.modes {
            if self.re[i] * self.re[i] + self.im[i] * self.im[i] < FLOOR_SQ {
                let last = self.modes - 1;
                self.re[i] = self.re[last];
                self.im[i] = self.im[last];
                self.pr[i] = self.pr[last];
                self.pi[i] = self.pi[last];
                self.gain[i] = self.gain[last];
                self.klr[i] = self.klr[last];
                self.kli[i] = self.kli[last];
                self.krr[i] = self.krr[last];
                self.kri[i] = self.kri[last];
                self.modes = last;
            } else {
                i += 1;
            }
        }
        if self.modes != before {
            self.clear_padding();
        }
        let mut i = 0;
        while i < self.bands {
            let fsq = FLOOR_SQ;
            if self.env[i] < FLOOR
                && self.nre[i] * self.nre[i] + self.nim[i] * self.nim[i] < fsq
                && self.mre[i] * self.mre[i] + self.mim[i] * self.mim[i] < fsq
                && self.ore[i] * self.ore[i] + self.oim[i] * self.oim[i] < fsq
                && self.n2re[i] * self.n2re[i] + self.n2im[i] * self.n2im[i] < fsq
                && self.m2re[i] * self.m2re[i] + self.m2im[i] * self.m2im[i] < fsq
                && self.o2re[i] * self.o2re[i] + self.o2im[i] * self.o2im[i] < fsq
            {
                let last = self.bands - 1;
                self.nre[i] = self.nre[last];
                self.nim[i] = self.nim[last];
                self.mre[i] = self.mre[last];
                self.mim[i] = self.mim[last];
                self.ore[i] = self.ore[last];
                self.oim[i] = self.oim[last];
                self.npr[i] = self.npr[last];
                self.npi[i] = self.npi[last];
                self.peak[i] = self.peak[last];
                self.env[i] = self.env[last];
                self.decay[i] = self.decay[last];
                self.scale[i] = self.scale[last];
                self.ngl[i] = self.ngl[last];
                self.ngr[i] = self.ngr[last];
                self.rho[i] = self.rho[last];
                self.sigma[i] = self.sigma[last];
                self.n2re[i] = self.n2re[last];
                self.n2im[i] = self.n2im[last];
                self.m2re[i] = self.m2re[last];
                self.m2im[i] = self.m2im[last];
                self.o2re[i] = self.o2re[last];
                self.o2im[i] = self.o2im[last];
                self.bands = last;
            } else {
                i += 1;
            }
        }
    }
}

impl Voice {
    pub(crate) fn damper_time(&self) -> f64 {
        if self.damper.damped {
            f64::from(self.damper.time)
        } else {
            1.0
        }
    }

    pub(crate) fn contact_delay(&self) -> u64 {
        u64::from(self.damper.delay + self.damper.steps * DAMPER_STEP / 2)
    }

    // Mic phase, stereo image and group delay belong to the stock voice.
    // Scale only its newly seeded string modes, before any have hatched.
    pub(crate) fn adjust_attack(&mut self, hit: &crate::contact::Impact, blend: f32) {
        if !hit.active || blend == 0.0 {
            return;
        }
        for i in 0..self.pending {
            let p = self.contact_id[i];
            if p == u8::MAX {
                continue;
            }
            let [x, y] = hit.ratio(p as usize);
            let (a, b) = (1.0 + blend * (x - 1.0), blend * y);
            let [l, m, r, n] = self.z0[i];
            self.z0[i] = [a * l - b * m, b * l + a * m, a * r - b * n, b * r + a * n];
        }
    }

    /// A silent voice at `rate` Hz.
    pub fn new(rate: f32) -> Result<Self, Error> {
        if !(rate.is_finite() && (8000.0..=384000.0).contains(&rate)) {
            return Err(Error::InvalidSampleRate);
        }
        Ok(Self {
            re: [0.0; MAX_MODES],
            im: [0.0; MAX_MODES],
            pr: [0.0; MAX_MODES],
            pi: [0.0; MAX_MODES],
            re2: [0.0; MAX_MODES],
            im2: [0.0; MAX_MODES],
            stereo: false,
            w: [0.0; MAX_MODES],
            long: LongBank::new(),
            live: 0,
            rate,
            ramp: 0,
            ramp_len: 0,
            wait: 0,
            knock: KnockBank::new(),
            due: [0; MAX_MODES],
            overtone: false,
            ports: bridge::Ports::default(),
            contact_id: [u8::MAX; MAX_MODES],
            z0: [[0.0; 4]; MAX_MODES],
            order: [0; MAX_MODES],
            pending: 0,
            next: 0,
            rising: 0,
            rise: 1,
            rise_len: [1; MAX_MODES],
            clock: 0,
            dstep: [1.0; MAX_MODES],
            felt: [0.0; MAX_MODES],
            rad_free: [0.0; MAX_MODES],
            w0: [0.0; MAX_MODES],
            c0: [1.0; MAX_MODES],
            s0: [0.0; MAX_MODES],
            rad: [0.0; MAX_MODES],
            bend: 1.0,
            floor_sq: FLOOR_SQ,
            deferred: false,
            cull_clock: 0,
            thump: {
                let mut t = KnockBank::new();
                // Its own noise, not the strike's.
                t.seed = 0x6a09_e667;
                t.seed2 = 0xbb67_ae85;
                t
            },
            damper: DamperState::default(),
        })
    }

    /// Strike `midi` at `velocity` (0..1), replacing whatever was sounding.
    /// False when the tables have no such key. No allocation.
    pub fn start(&mut self, tables: &Tables, midi: u8, velocity: f32) -> bool {
        self.start_with(tables, midi, velocity, Voicing::NEUTRAL, None)
    }

    /// [`Self::start`] with the hammer's `voicing` and, if given, the
    /// strike's noise `seed` (the knock's and the key-up thump's noise then
    /// depend on it alone, not on the voice's history). A neutral voicing
    /// and no seed are exactly [`Self::start`]. No allocation.
    pub fn start_with(
        &mut self,
        tables: &Tables,
        midi: u8,
        velocity: f32,
        voicing: Voicing,
        seed: Option<u32>,
    ) -> bool {
        self.start_with_return(tables, midi, velocity, voicing, seed, 1.0)
    }

    pub(crate) fn start_with_return(
        &mut self,
        tables: &Tables,
        midi: u8,
        velocity: f32,
        voicing: Voicing,
        seed: Option<u32>,
        damper_time: f64,
    ) -> bool {
        self.bend = 1.0;
        self.cull_clock = 0;
        if let Some(seed) = seed {
            let mix = |s: u32, salt: u32| {
                let x = (s ^ salt).wrapping_mul(0x9e37_79b9);
                let x = x ^ (x >> 16);
                if x == 0 {
                    salt
                } else {
                    x
                }
            };
            self.knock.seed = mix(seed, 0x9e37_79b9);
            self.knock.seed2 = mix(seed, 0x3c6e_f372);
            self.thump.seed = mix(seed, 0x6a09_e667);
            self.thump.seed2 = mix(seed, 0xbb67_ae85);
        }
        let centre = if voicing.centre_hz.is_finite() {
            f64::from(voicing.centre_hz).clamp(0.0, MAX_CENTRE_HZ)
        } else {
            0.0
        };
        let hard = if voicing.hardness.is_finite() {
            f64::from(voicing.hardness.clamp(-4.0, 4.0))
        } else {
            0.0
        };
        if self.overtone {
            self.ports = bridge::Ports::default();
        }
        self.live = 0;
        self.pending = 0;
        self.next = 0;
        self.rising = 0;
        self.clock = 0;
        self.knock.stop();
        self.thump.stop();
        self.damper = DamperState::default();
        self.overtone = tables.overtone;
        let Some((key, derived)) = tables.entry(midi) else {
            return false;
        };
        let v = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dv = f64::from(v - tables.reference_velocity);
        let rate = f64::from(self.rate);
        let nyquist = 0.47 * rate;
        let curve = f64::from(key.velocity_curve_db) * dv * dv;
        let stretch = libm::exp2(f64::from(key.decay_velocity_oct) * dv);
        let e = key.excitation;
        let octaves = libm::log2(f64::from(
            v.max(MIN_VELOCITY) / tables.reference_velocity.max(MIN_VELOCITY),
        ));
        // The hammer's contact: the impulse's gain over
        // the reference strike, the contact it makes, and the contact a
        // harder hammer (`hard` octaves of hammer speed) makes without the
        // loudness.
        let impulse_db = f64::from(e.slope_db) * dv;
        // Pass 10: with a baked voicing (`Key::voicing`) the hardness is
        // the hammer felt's stiffness, octaves about rest, and it moves the
        // strings' partials only by their own baked slopes at fixed
        // loudness; the contact law, the grid and the tilt then see none.
        // With a baked strip (`Key::strip`) the felt strip between hammer
        // and strings moves each partial by its own baked change times
        // `felt`.
        let felt_strip = if voicing.felt.is_finite() {
            f64::from(voicing.felt.clamp(0.0, 1.0))
        } else {
            0.0
        };
        let hard = if key.voicing.is_empty() { hard } else { 0.0 };
        let stiffness = if voicing.hardness.is_finite() {
            f64::from(voicing.hardness.clamp(-4.0, 4.0))
        } else {
            0.0
        };
        let contact = if e.has_contact() {
            e.contact_at(impulse_db + HARD_IMPULSE_DB * hard)
        } else {
            0.0
        };
        let contact_ref = f64::from(e.contact_s);
        let image = &key.image;
        self.stereo = !(image.partials.is_empty() && image.body.is_empty());
        // The damper: its landing in steps, and each mode's share of
        // its felt rate per step.
        let dm = &key.damper;
        // A gentler return takes a little longer to reach the strings
        // and settle. Keep this travel less variable than the decay, so
        // detached notes still speak distinctly. No damper above the break.
        let travel = if dm.damped { libm::sqrt(damper_time) } else { 1.0 };
        let steps = if dm.damped {
            ((f64::from(dm.landing_seconds) * rate * travel / f64::from(DAMPER_STEP)).round() as u32)
                .max(1)
        } else {
            1
        };
        // The strike's power before and after the image (each channel), for
        // the strings' displacement under the damper.
        let (mut pow_z, mut pow_l, mut pow_r) = (0.0f64, 0.0f64, 0.0f64);
        // Each mode's place in strike order (`Derived`'s index).
        let mut flat = 0usize;
        for (j, p) in key.partials.iter().chain(&key.body).enumerate() {
            let pan = if j < key.partials.len() {
                image.partials.get(j)
            } else {
                image.body.get(j - key.partials.len())
            };
            let mut level = f64::from(p.level_db) + f64::from(p.velocity_db) * dv + curve;
            // The excitation is the strings' (the body ring has its own slope).
            if j < key.partials.len() && !key.hammer.is_empty() {
                // The hammer grid: the strike's level from the
                // velocity, a harder voicing's spectrum from a faster
                // hammer's at the same fundamental.
                let g = &key.hammer;
                level += g.gain(j, f64::from(v));
                if hard != 0.0 {
                    let vh = (f64::from(v) + hard / HAMMER_SPEED_OCTAVES_PER_VELOCITY).clamp(0.0, 1.0);
                    level += g.gain(j, vh) - g.gain(0, vh) - (g.gain(j, f64::from(v)) - g.gain(0, f64::from(v)));
                }
            } else if j < key.partials.len() && e.has_contact() {
                let hz = f64::from(p.hz);
                level += impulse_db + e.spectrum_db(hz, contact) - e.spectrum_db(hz, contact_ref);
            } else if j < key.partials.len() && e != Excitation::default() {
                let bright = f64::from(e.bright_db)
                    * libm::pow(f64::from(p.hz) / 1000.0, f64::from(e.bright_power));
                level += f64::from(e.slope_db) * dv + bright * octaves;
                // The voicing: a harder strike's brightness, not its level.
                if hard != 0.0 {
                    level += bright * hard;
                }
            } else if j < key.partials.len() && hard != 0.0 {
                let f1 = f64::from(key.partials[0].hz).max(1.0);
                level += HARD_TILT_DB_PER_OCTAVE * hard * libm::log2(f64::from(p.hz) / f1);
            }
            if j < key.partials.len() {
                if let Some(vs) = key.voicing.get(j) {
                    level += f64::from(if stiffness < 0.0 { vs[0] } else { vs[1] }) * stiffness;
                }
                if !key.strip.is_empty() {
                    level += strip_at(&key.strip[j * STRIP_NODES..(j + 1) * STRIP_NODES], felt_strip, f64::from(v));
                }
            }
            let amp = libm::pow(10.0, level / 20.0);
            let base = flat;
            flat += usize::from(p.mode_count);
            let mut damp = None;
            for (q, mode) in p.modes[..usize::from(p.mode_count)].iter().enumerate() {
                let m = base + q;
                if self.live == MAX_MODES {
                    break;
                }
                let a = amp * f64::from(mode.gain);
                let hz = f64::from(p.hz) + f64::from(mode.detune_hz);
                if a < f64::from(FLOOR) || !(hz > 0.0 && hz < nyquist) {
                    continue;
                }
                // The drive's weight: string modes by how near they sit to
                // each resonance's half (derived).
                self.w[self.live] = derived.long_w[m];
                let w = core::f64::consts::TAU * hz / rate;
                // 60 dB (a factor 1000) in t60 seconds.
                let t60 = f64::from(mode.t60) * stretch;
                let r = libm::exp(-core::f64::consts::LN_10 * 3.0 / (t60 * rate));
                let i = self.live;
                if self.overtone {
                    self.contact_id[i] = if j < key.partials.len() {
                        self.ports
                            .select(key.midi, j, i, mode.gain, hz as f32, a as f32);
                        j as u8
                    } else {
                        u8::MAX
                    };
                }
                // When it arrives, in samples after the strike:
                // a string mode by its group delay, the ring with the
                // fundamental (the share derived).
                self.due[i] = if key.arrival.is_empty() {
                    0
                } else {
                    let share = derived.arrival[m];
                    (f64::from(key.string_delay_seconds) * share * rate).round() as u32
                };
                self.rise_len[i] = if key.arrival.is_empty() {
                    // The fundamental rises over the whole rise at any
                    // pitch (the recordings' fundamentals reach half their
                    // attack peak a median 8 ms after the strike, treble
                    // too); the other modes by their frequency (derived).
                    let share = derived.rise[m];
                    ((f64::from(key.rise_seconds) * share * rate).round() as u32).max(1)
                } else {
                    // set below to the arrival's shared rise
                    1
                };
                // The angle's cosine and sine once, for the pole and the
                // bend's unbent pole alike.
                let (cw, sw) = (libm::cos(w), libm::sin(w));
                (self.pr[i], self.pi[i]) = inside((r * cw) as f32, (r * sw) as f32, r);
                self.w0[i] = w as f32;
                self.c0[i] = cw as f32;
                self.s0[i] = sw as f32;
                self.rad[i] = (r as f32).min(MAX_RADIUS);
                self.rad_free[i] = self.rad[i];
                // The partial's damper step, once for its modes.
                let (dstep, felt) = *damp.get_or_insert_with(|| {
                    if dm.damped {
                        let felt = if j < key.partials.len() {
                            dm.partials[j]
                        } else {
                            dm.body[j - key.partials.len()]
                        };
                        // Scale only the fitted extra loss. Preserve the
                        // relative losses of all partials and the body.
                        let loss = f64::from(felt) / damper_time;
                        (
                            libm::exp(-loss / (rate * f64::from(steps))) as f32,
                            (-loss / rate) as f32,
                        )
                    } else {
                        (1.0, 0.0)
                    }
                });
                (self.dstep[i], self.felt[i]) = (dstep, felt);
                if mode.phase == 0.0 {
                    self.re[i] = a as f32;
                    self.im[i] = 0.0;
                } else {
                    let (cos, sin) = derived.phase[m];
                    self.re[i] = (a * cos) as f32;
                    self.im[i] = (a * sin) as f32;
                }
                if self.stereo {
                    // Each channel's state: the mode's times its pan (as
                    // fitted, derived; drawn to the middle here).
                    let c = pan.map_or(MONO, |pp| {
                        if centre > 0.0 && hz < 2.0 * centre {
                            coefficients(&centred(pp.of(q), hz, centre))
                        } else {
                            derived.pan[m]
                        }
                    });
                    let (zr, zi) = (self.re[i], self.im[i]);
                    // Im(c z) = c.re Im z + c.im Re z, with c = (li, lr):
                    // L = lr Re z + li Im z.
                    let (lr, li, rr, ri) = (c[0], c[1], c[2], c[3]);
                    self.re[i] = li * zr - lr * zi;
                    self.im[i] = li * zi + lr * zr;
                    self.re2[i] = ri * zr - rr * zi;
                    self.im2[i] = ri * zi + rr * zr;
                } else {
                    self.re2[i] = 0.0;
                    self.im2[i] = 0.0;
                }
                pow_z += a * a;
                pow_l += f64::from(self.re[i]).powi(2) + f64::from(self.im[i]).powi(2);
                pow_r += f64::from(self.re2[i]).powi(2) + f64::from(self.im2[i]).powi(2);
                self.live += 1;
            }
        }
        self.clear_padding();
        self.ramp = 0;
        self.ramp_len = (f64::from(key.rise_seconds) * rate).round() as u32;
        self.wait = (f64::from(key.string_delay_seconds) * rate).round() as u32;
        let mut board = 0;
        if self.live > 0 {
            // The strings open with the first mode to arrive; every mode
            // is held till its time, in order of arrival, and then rises
            // on its own (the shared ramp is not used): an arrival's modes
            // over the key's rise, a key without one's each over its own
            // share of it, all at the string delay.
            if key.arrival.is_empty() {
                self.due[..self.live].fill(self.wait);
                self.rise = self.rise_len[..self.live].iter().copied().max().unwrap_or(1);
            } else {
                self.rise = self.ramp_len.max(1);
                self.rise_len[..self.live].fill(self.rise);
            }
            let first = self.due[..self.live].iter().copied().min().unwrap_or(0);
            self.wait = first;
            self.ramp_len = 0;
            for i in 0..self.live {
                self.due[i] -= first;
                self.z0[i] = [self.re[i], self.im[i], self.re2[i], self.im2[i]];
                self.re[i] = 0.0;
                self.im[i] = 0.0;
                self.re2[i] = 0.0;
                self.im2[i] = 0.0;
                self.order[self.pending] = i as u16;
                self.pending += 1;
            }
            let due = &self.due;
            self.order[..self.pending].sort_unstable_by_key(|&i| (due[usize::from(i)], i));
        }
        if !key.arrival.is_empty() {
            board = (f64::from(key.string_delay_seconds) * rate).round() as u32;
        }
        // A harder hammer's contact is a harder strike's: shorter. A felt
        // strip's is a softer one's: longer.
        let felt = if voicing.felt.is_finite() {
            f64::from(voicing.felt.clamp(0.0, 1.0))
        } else {
            0.0
        };
        // The knock is the same hammer's force: with a contact law its pulse keeps the reference
        // strike's length (a felt strip still lengthens it) and every mode
        // and band changes with velocity as the hammer's spectrum does at
        // its frequency. (Its own raised cosine shortened by the strings'
        // law instead grew the top bands 15-20 dB too much from layer 3 to
        // 15: A4, 6-12 kHz.)
        // With a baked strip the knock's pulse lengthens as the simulated
        // contact does and the knock falls as the strings' fundamental
        // does: the same blow.
        // A baked voicing's contact the same way (a softer felt's is longer).
        let strip_knock = !key.strip.is_empty() && key.strip_contact.len() == STRIP_NODES;
        let voiced = if key.voicing_contact.len() == 2 {
            f64::from(key.voicing_contact[usize::from(stiffness >= 0.0)]) * stiffness
        } else {
            0.0
        };
        let pulse = f64::from(key.knock.pulse_exponent.max(0.05));
        let felt_octaves = if strip_knock {
            strip_at(&key.strip_contact, felt, f64::from(v)) / pulse
        } else {
            FELT_CONTACT_OCTAVES * felt
        } + voiced / pulse;
        let (contact_v, tilt) = if e.has_contact() {
            (
                tables.reference_velocity.max(MIN_VELOCITY)
                    * libm::exp2(-felt_octaves) as f32,
                Some((e, contact, contact_ref)),
            )
        } else if hard != 0.0 || felt_octaves != 0.0 {
            (
                v.max(MIN_VELOCITY) * libm::exp2(hard - felt_octaves) as f32,
                None,
            )
        } else {
            (v, None)
        };
        self.knock.start(
            &key.knock,
            &key.image,
            derived,
            v,
            contact_v,
            tables.reference_velocity,
            rate,
            midi,
            tilt,
        );
        if felt > 0.0 {
            let knock_db = if strip_knock {
                strip_at(&key.strip[..STRIP_NODES], felt, f64::from(v))
            } else {
                -FELT_KNOCK_DB * felt
            };
            self.knock.scale_level(libm::pow(10.0, knock_db / 20.0) as f32);
        }
        self.knock.board_lag = board;
        self.knock.early = if key.arrival.is_empty() {
            1.0
        } else {
            key.arrival.board
        };
        self.long.start(&key.longitudinal, rate);
        if !dm.is_empty() {
            // The strings' amplitude (as `key_up` reads it) at the
            // reference velocity's strike, for mm per unit of it (derived).
            let power = derived.power;
            // mm per unit of the voice's state amplitude: the key's swing at
            // the reference strike, times this strike's level against it,
            // over this strike's state amplitude (its image's gain).
            let state = libm::sqrt(2.0 * pow_l.max(pow_r));
            let amp_ref = if state > 0.0 {
                (libm::sqrt(2.0 * power) * state / libm::sqrt(2.0 * pow_z)) as f32
            } else {
                0.0
            };
            self.damper = DamperState {
                present: true,
                damped: dm.damped,
                time: damper_time as f32,
                // Firmer pressure compresses a deeper layer of felt. This
                // matters most at partial lift, where a quiet string can
                // pass entirely under the felt. Keep free and fully down
                // endpoints, the pedal curve and the default depth exact.
                grip_mm: FELT_GRIP_MM / travel as f32,
                delay: (f64::from(dm.delay_seconds) * rate * travel).round() as u32,
                steps,
                buzz: dm.buzz,
                grip: 1.0,
                scaled: 1.0,
                mm: if amp_ref > FLOOR {
                    string_mm(midi) / amp_ref
                } else {
                    0.0
                },
                ..DamperState::default()
            };
            if dm.thump_pulse_seconds > 0.0 {
                self.thump.arm(
                    &key.knock,
                    &key.image,
                    derived,
                    dm.thump_pulse_seconds,
                    dm.thump_db,
                    rate,
                    midi,
                );
            }
        }
        self.live > 0 || self.knock.is_active()
    }

    /// The key comes up. A key with a damper table lands its damper
    /// and thumps (`t60` is not used); a key without one damps every mode
    /// to at most `t60` seconds (a plain damper), as before. No allocation.
    pub fn release(&mut self, t60: f32) {
        self.release_lifted(t60, 0.0);
    }

    /// [`Self::release`] with the felts raised `lift` (0..1 of their rise:
    /// the Pedal knob, or [`pedal_rise`] of a foot pedal). A damper table's felt ([`felt_grip`]): a string grips it only as far
    /// as it swings into it, so its felt rates, buzz and thump scale by that
    /// grip, read from the strings' amplitude at the key up and again as
    /// they fall (a loud string falls to about the felt's height and rings
    /// on there; a quiet one under a raised felt is free). A plain damper's
    /// T60 scales by `1 / (1 - lift)`. Fully lifted, the key up does
    /// nothing and the strings ring on. Zero is exactly [`Self::release`].
    /// No allocation.
    pub fn release_lifted(&mut self, t60: f32, lift: f32) {
        let lift = if lift.is_finite() {
            lift.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if lift >= 1.0 {
            // The felt never lands; a later key up is the same.
            self.damper.released = true;
            return;
        }
        if self.damper.present {
            if lift > 0.0 && !self.damper.released {
                let k = felt_grip_at(
                    PEDAL_RISE_MM,
                    self.damper.grip_mm,
                    lift,
                    self.amplitude() * self.damper.mm,
                );
                if k != 1.0 {
                    let steps = self.damper.steps.max(1) as f32;
                    for i in 0..self.live {
                        self.dstep[i] = libm::expf(k * self.felt[i] / steps);
                    }
                    self.damper.buzz *= k;
                    self.thump.scale_level(k);
                }
                self.damper.scaled = k;
                self.damper.grip = k;
                self.damper.lift = lift;
                self.damper.follow = self.damper.damped;
                self.damper.grip_clock = 0;
            }
            self.key_up();
            return;
        }
        if !(t60.is_finite() && t60 > 0.0) {
            return;
        }
        let t60 = if lift > 0.0 { t60 / (1.0 - lift) } else { t60 };
        let target = libm::expf(-core::f32::consts::LN_10 * 3.0 / (t60 * self.rate));
        for i in 0..self.live {
            let r = libm::sqrtf(self.pr[i] * self.pr[i] + self.pi[i] * self.pi[i]);
            if r > target {
                let k = target / r;
                self.pr[i] *= k;
                self.pi[i] *= k;
                self.rad[i] *= k;
            }
        }
        let k = &mut self.knock;
        for i in 0..k.modes {
            let r = libm::sqrtf(k.pr[i] * k.pr[i] + k.pi[i] * k.pi[i]);
            if r > target {
                let s = target / r;
                k.pr[i] *= s;
                k.pi[i] *= s;
            }
        }
        for i in 0..k.bands {
            k.decay[i] = k.decay[i].min(target);
        }
        self.long.damp(target);
    }

    /// The key goes down again while the strings still sound (a restrike): the damper lifts off them. Whatever of its
    /// landing it had done is undone from here on: every mode's pole goes
    /// back to its free rate (the motion the felt already took stays
    /// taken), and a later key up lands the damper again. A key without a
    /// damper table (the plain damper) cannot lift: no change. No
    /// allocation.
    pub fn relift(&mut self) {
        if !self.damper.present || !self.damper.released {
            return;
        }
        let k = self.damper.grip;
        if self.damper.damped {
            // Every pole back to its free radius; the full felt per step
            // for the next key up.
            self.set_felt_share(0.0);
            if k != 1.0 {
                let steps = self.damper.steps.max(1) as f32;
                for i in 0..self.live {
                    self.dstep[i] = libm::expf(self.felt[i] / steps);
                }
            }
        }
        let scaled = self.damper.scaled;
        if scaled != 1.0 && scaled > 0.0 {
            self.damper.buzz /= scaled;
            self.thump.scale_level(1.0 / scaled);
        }
        self.damper.scaled = 1.0;
        self.damper.grip = 1.0;
        self.damper.lift = 0.0;
        self.damper.follow = false;
        self.damper.released = false;
        self.damper.active = false;
        self.damper.wait = 0;
        self.damper.left = 0;
        self.damper.clock = 0;
    }

    /// Every mode's pole to its free radius times `share` of its full felt
    /// (0: free), set absolutely (the bend's angle kept). No allocation.
    fn set_felt_share(&mut self, share: f32) {
        for i in 0..self.live {
            let r = self.rad_free[i] * libm::expf(share * self.felt[i]);
            // The pole's angle kept, its length set from its own length (not
            // `rad`, which f32 rounding over many landings and lifts lets
            // drift from it): a slow mode's pole must never pass 1.
            let m = libm::sqrtf(self.pr[i] * self.pr[i] + self.pi[i] * self.pi[i]);
            if m > 0.0 {
                let f = r / m;
                (self.pr[i], self.pi[i]) = inside(self.pr[i] * f, self.pi[i] * f, f64::from(r));
            }
            self.rad[i] = r;
        }
    }

    /// The strings' amplitude now (mono, or the louder channel): root 2 of
    /// the summed modes' power, about the peak of their sum.
    fn amplitude(&self) -> f32 {
        let (mut pl, mut pr) = (0.0f32, 0.0f32);
        for i in 0..self.live {
            pl += self.re[i] * self.re[i] + self.im[i] * self.im[i];
            pr += self.re2[i] * self.re2[i] + self.im2[i] * self.im2[i];
        }
        libm::sqrtf(2.0 * pl.max(pr))
    }

    /// A raised felt's grip follows the strings as they fall: every [`GRIP_FRAMES`] after the landing, the grip for
    /// their amplitude now, and every pole moves to its free rate plus that
    /// share of its felt rate. No allocation.
    fn follow_grip(&mut self) {
        let d = &mut self.damper;
        if !d.follow || d.active || !d.released {
            return;
        }
        d.grip_clock += 1;
        if d.grip_clock < GRIP_FRAMES / FRAME_CULL.min(GRIP_FRAMES) {
            return;
        }
        d.grip_clock = 0;
        let (lift, mm, old, depth) = (d.lift, d.mm, d.grip, d.grip_mm);
        let k = felt_grip_at(PEDAL_RISE_MM, depth, lift, self.amplitude() * mm);
        if (k - old).abs() < 0.005 {
            return;
        }
        self.set_felt_share(k);
        self.damper.grip = k;
    }

    /// The key up with a damper table: the thump at the felt's
    /// contact and, on a damped key, the damper's fall and landing. Once
    /// per strike.
    fn key_up(&mut self) {
        if self.damper.released {
            return;
        }
        self.damper.released = true;
        self.thump.fire(self.damper.delay);
        if !self.damper.damped {
            return;
        }
        // A quick tap can end before the strings have arrived. Normalising
        // the felt's contact by that near-silence amplifies the attack as
        // it arrives. Until the strike settles, use its full per-channel
        // amplitudes (z0), before the arrival ramps, for the buzz only.
        let (mut pl, mut pr) = (0.0f32, 0.0f32);
        if self.settled() {
            for i in 0..self.live {
                pl += self.re[i] * self.re[i] + self.im[i] * self.im[i];
                pr += self.re2[i] * self.re2[i] + self.im2[i] * self.im2[i];
            }
        } else {
            for &[lr, li, rr, ri] in &self.z0[..self.live] {
                pl += lr * lr + li * li;
                pr += rr * rr + ri * ri;
            }
        }
        let d = &mut self.damper;
        d.amp_l = libm::sqrtf(2.0 * pl);
        d.amp_r = libm::sqrtf(2.0 * pr);
        d.inv_l = 1.0 / d.amp_l.max(FLOOR);
        d.inv_r = 1.0 / d.amp_r.max(FLOOR);
        d.last_l = 0.0;
        d.last_r = 0.0;
        d.wait = d.delay;
        d.left = d.steps;
        d.clock = 0;
        d.active = true;
    }

    /// The damper's work this sample: wait for the contact, then move
    /// every pole one step towards its damped rate every
    /// [`DAMPER_STEP`] samples. Returns the buzz's weight now and the
    /// felt's height (as a share of the strings' amplitude at the key up).
    #[inline(always)]
    fn damper_tick(&mut self) -> (f32, f32) {
        if self.damper.wait > 0 {
            self.damper.wait -= 1;
            return (0.0, 1.0);
        }
        let t = self.damper.clock;
        self.damper.clock = t + 1;
        if t.is_multiple_of(DAMPER_STEP) && self.damper.left > 0 {
            self.damper.left -= 1;
            for i in 0..self.live {
                self.pr[i] *= self.dstep[i];
                self.pi[i] *= self.dstep[i];
                self.rad[i] *= self.dstep[i];
            }
        }
        let landing = self.damper.steps * DAMPER_STEP;
        if t + 1 >= landing {
            self.damper.active = false;
            // Landed: every pole exactly at its free radius times the grip's
            // share of its felt (the steps' f32 products drift).
            let grip = self.damper.grip;
            self.set_felt_share(grip);
        }
        if self.damper.buzz == 0.0 {
            return (0.0, 0.0);
        }
        let x = (t as f32 + 0.5) / landing as f32;
        (self.damper.buzz * 4.0 * x * (1.0 - x), 1.0 - x)
    }

    /// The felt stiffens as the string compresses it. The board hears
    /// the first difference of that quadratic force. A strong bass
    /// transient (or another strike folded in during contact) can make
    /// the buzz alone many times louder than the strings. Keep ordinary
    /// contact linear, easing the buzz towards half the string amplitude
    /// with matching value and slope at the knee.
    #[inline(always)]
    fn buzz(s: f32, weight: f32, height: f32, amp: f32, inv: f32, last: &mut f32) -> f32 {
        let e = (s - height * amp).max(0.0);
        let c = e * e * inv;
        let sound = weight * (c - *last);
        *last = c;
        let knee = 0.25 * amp;
        if sound.abs() <= knee {
            sound
        } else {
            (knee * (2.0 - knee / sound.abs())).copysign(sound)
        }
    }

    #[inline(always)]
    fn buzz_l(&mut self, s: f32, weight: f32, height: f32) -> f32 {
        let d = &mut self.damper;
        Self::buzz(s, weight, height, d.amp_l, d.inv_l, &mut d.last_l)
    }

    #[inline(always)]
    fn buzz_r(&mut self, s: f32, weight: f32, height: f32) -> f32 {
        let d = &mut self.damper;
        Self::buzz(s, weight, height, d.amp_r, d.inv_r, &mut d.last_r)
    }

    /// Stop at once.
    pub fn stop(&mut self) {
        self.cull_clock = 0;
        if self.overtone {
            self.ports = bridge::Ports::default();
        }
        self.live = 0;
        self.pending = 0;
        self.next = 0;
        self.rising = 0;
        self.clear_padding();
        self.knock.stop();
        self.thump.stop();
        self.damper = DamperState::default();
    }

    /// The arrival's work this sample, then count it. A mode
    /// `k` samples into its rise (of `L`) holds `(k + 1) / L` of its free
    /// state, `z0 p^k`: it arrives at `z0 / L` and each sample after is
    /// scaled by `(k + 1) / k`, so it reaches `z0 p^(L - 1)` exactly, as if
    /// it had started whole, with no click.
    #[inline(always)]
    fn arrive(&mut self) {
        let t = self.clock;
        while self.rising < self.next {
            let i = usize::from(self.order[self.rising]);
            if t - self.due[i] < self.rise_len[i] {
                break;
            }
            self.rising += 1;
        }
        for j in self.rising..self.next {
            let i = usize::from(self.order[j]);
            let k = t - self.due[i];
            if k >= self.rise_len[i] {
                continue;
            }
            let s = 1.0 + 1.0 / k as f32;
            self.re[i] *= s;
            self.im[i] *= s;
            self.re2[i] *= s;
            self.im2[i] *= s;
        }
        while self.next < self.pending {
            let i = usize::from(self.order[self.next]);
            if self.due[i] > t {
                break;
            }
            let first = 1.0 / self.rise_len[i] as f32;
            let z = self.z0[i];
            self.re[i] = z[0] * first;
            self.im[i] = z[1] * first;
            self.re2[i] = z[2] * first;
            self.im2[i] = z[3] * first;
            self.next += 1;
        }
        self.clock = t.saturating_add(1);
    }

    pub fn is_active(&self) -> bool {
        self.live > 0 || self.knock.is_active() || self.thump.is_active()
    }

    /// Tests only: the strings without their longitudinal motion (its
    /// drive is the square of the strings' motion, so two strikes summed
    /// and one string struck twice differ there by the cross term).
    #[doc(hidden)]
    pub fn without_longitudinal(&mut self) {
        self.long.count = 0;
    }

    /// Every mode has arrived and risen: the strike is complete.
    pub fn settled(&self) -> bool {
        self.next >= self.pending && self.rising >= self.pending
    }

    /// A restruck string: `older` is an earlier strike of this
    /// same key still sounding. A string is one oscillator per mode, so its
    /// motion is folded into this voice's, `scale` times (the two voices'
    /// envelope and volume ratio): each of its modes is added to this
    /// voice's mode of the same unbent angle, or carried over as its own
    /// mode where this voice has culled it. `older` is then silent. Both
    /// voices must play the same bend; this voice must have settled. The
    /// older strike's knock, thump and longitudinal motion (spent or
    /// nearly so by a restrike) are not carried. No allocation.
    /// Returns the older voice's modes matched (the same pole), carried over
    /// as their own, and folded into the same partial at this voice's decay
    /// (no room for its own).
    pub fn absorb(&mut self, older: &mut Voice, scale: f32) -> [usize; 5] {
        debug_assert!(self.settled());
        let mut counts = [0usize; 5];
        for m in 0..older.live {
            // The same mode: the same unbent angle and the same pole now.
            let (angle, pr, pi) = (older.w0[m].to_bits(), older.pr[m].to_bits(), older.pi[m].to_bits());
            let found = (0..self.live).find(|&k| {
                self.w0[k].to_bits() == angle && self.pr[k].to_bits() == pr && self.pi[k].to_bits() == pi
            });
            let k = match found {
                Some(k) => k,
                None if self.live < MAX_MODES => {
                    let k = self.live;
                    if self.overtone {
                        self.contact_id[k] = older.contact_id[m];
                    }
                    self.w0[k] = older.w0[m];
                    self.c0[k] = older.c0[m];
                    self.s0[k] = older.s0[m];
                    self.rad[k] = older.rad[m];
                    self.pr[k] = older.pr[m];
                    self.pi[k] = older.pi[m];
                    self.w[k] = older.w[m];
                    // A restrike can change Pedal. Extra modes carried
                    // across the fold now share the new strike's damper.
                    if self.damper.damped && older.damper.damped
                        && self.damper.time != older.damper.time
                    {
                        self.felt[k] = older.felt[m] * (older.damper.time / self.damper.time);
                        self.dstep[k] = libm::expf(self.felt[k] / self.damper.steps as f32);
                    } else {
                        self.dstep[k] = older.dstep[m];
                        self.felt[k] = older.felt[m];
                    }
                    self.rad_free[k] = older.rad_free[m];
                    self.re[k] = 0.0;
                    self.im[k] = 0.0;
                    self.re2[k] = 0.0;
                    self.im2[k] = 0.0;
                    self.live += 1;
                    counts[1] += 1;
                    k
                }
                // No room: into this voice's mode at the same angle (the
                // same partial; its decay this voice's), else dropped.
                None => match (0..self.live).find(|&k| self.w0[k].to_bits() == angle) {
                    Some(k) => {
                        counts[2] += 1;
                        #[cfg(feature = "fold-stats")]
                        fold_stats::fallback(
                            f64::from(scale) * f64::from(scale)
                                * f64::from(older.re[m] * older.re[m] + older.im[m] * older.im[m] + older.re2[m] * older.re2[m] + older.im2[m] * older.im2[m]),
                            f64::from(self.re[k] * self.re[k] + self.im[k] * self.im[k] + self.re2[k] * self.re2[k] + self.im2[k] * self.im2[k]),
                            f64::from(older.pr[m]).hypot(f64::from(older.pi[m])),
                            f64::from(self.pr[k]).hypot(f64::from(self.pi[k])),
                        );
                        k
                    }
                    None => continue,
                },
            };
            if found.is_some() {
                counts[0] += 1;
            }
            self.re[k] += scale * older.re[m];
            self.im[k] += scale * older.im[m];
            self.re2[k] += scale * older.re2[m];
            self.im2[k] += scale * older.im2[m];
        }
        // The longitudinal resonances ring on in this voice's bank (the same
        // key's, so the same poles); from here the string's whole motion
        // drives them.
        let (lb, ob) = (&mut self.long, &older.long);
        if lb.count == ob.count && (0..lb.count).all(|n| lb.pr[n].to_bits() == ob.pr[n].to_bits()) {
            counts[3] = lb.count;
            for n in 0..lb.count {
                lb.lre[n] += scale * ob.lre[n];
                lb.lim[n] += scale * ob.lim[n];
                lb.rre[n] += scale * ob.rre[n];
                lb.rim[n] += scale * ob.rim[n];
            }
        }
        // The body modes the hammer's knock set ringing ring on here too,
        // where they are the same modes radiating alike.
        // (the same pole radiating alike: added; else carried over as its
        // own mode, undriven, while there is room).
        let (kb, ok) = (&mut self.knock, &older.knock);
        for n in 0..ok.modes {
            let same = (0..kb.modes).find(|&k| {
                kb.pr[k].to_bits() == ok.pr[n].to_bits()
                    && kb.pi[k].to_bits() == ok.pi[n].to_bits()
                    && kb.klr[k].to_bits() == ok.klr[n].to_bits()
                    && kb.kli[k].to_bits() == ok.kli[n].to_bits()
                    && kb.krr[k].to_bits() == ok.krr[n].to_bits()
                    && kb.kri[k].to_bits() == ok.kri[n].to_bits()
            });
            let k = match same {
                Some(k) => k,
                None if kb.modes < MAX_KNOCK_MODES => {
                    let k = kb.modes;
                    kb.pr[k] = ok.pr[n];
                    kb.pi[k] = ok.pi[n];
                    kb.klr[k] = ok.klr[n];
                    kb.kli[k] = ok.kli[n];
                    kb.krr[k] = ok.krr[n];
                    kb.kri[k] = ok.kri[n];
                    kb.gain[k] = 0.0;
                    kb.re[k] = 0.0;
                    kb.im[k] = 0.0;
                    kb.modes += 1;
                    k
                }
                None => continue,
            };
            counts[4] += 1;
            kb.re[k] += scale * ok.re[n];
            kb.im[k] += scale * ok.im[n];
        }
        // Carrying modes can grow either bank into a new vector. Its
        // unused lanes may still hold a previous strike in this slot.
        kb.clear_padding();
        self.clear_padding();
        older.stop();
        #[cfg(feature = "fold-stats")]
        fold_stats::fold(counts[0], counts[1]);
        counts
    }

    /// The voice's next frame, both channels: one frame of
    /// [`Self::render_add_stereo`], culling every [`FRAME_CULL`] frames from
    /// the strike, so the frames are bit for bit a block render's in blocks
    /// of [`FRAME_CULL`] (events between those blocks). No allocation.
    #[inline]
    pub fn next_frame(&mut self) -> [f32; 2] {
        let (mut l, mut r) = ([0.0f32], [0.0f32]);
        // Whether each part would render this block (as a block render
        // asks at its start; nothing changes it within a block but a cull).
        let (knock, thump, strings) = (
            self.knock.is_active(),
            self.thump.is_active(),
            self.live > 0,
        );
        self.deferred = true;
        self.knock.deferred = true;
        self.thump.deferred = true;
        self.render_add_stereo(&mut l, &mut r);
        self.deferred = false;
        self.knock.deferred = false;
        self.thump.deferred = false;
        self.cull_clock += 1;
        if self.cull_clock >= FRAME_CULL {
            self.cull_clock = 0;
            if knock && self.knock.delivered() {
                self.knock.cull();
            }
            if thump && self.thump.delivered() {
                self.thump.cull();
            }
            if strings {
                self.cull();
            }
        }
        [l[0], r[0]]
    }

    /// Frames until [`Self::next_frame`] next culls (1..=[`FRAME_CULL`]):
    /// the most [`Self::next_frames`] renders at once.
    pub fn frames_to_cull(&self) -> usize {
        (FRAME_CULL - self.cull_clock) as usize
    }

    /// The voice's next `left.len()` frames (at most
    /// [`Self::frames_to_cull`]), written into `left` and `right`: bit for
    /// bit as many calls of [`Self::next_frame`], rendered as one block (the
    /// voice's state stays in cache and the per-frame overhead is paid once). Within a block nothing
    /// but a cull changes which parts render, and the block ends at most
    /// where `next_frame` would cull, so it culls exactly then. No
    /// allocation.
    pub fn next_frames(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        debug_assert!(n >= 1 && n <= self.frames_to_cull());
        let (left, right) = (&mut left[..n], &mut right[..n]);
        left.fill(0.0);
        right.fill(0.0);
        let (knock, thump, strings) = (
            self.knock.is_active(),
            self.thump.is_active(),
            self.live > 0,
        );
        self.deferred = true;
        self.knock.deferred = true;
        self.thump.deferred = true;
        self.render_add_stereo(left, right);
        self.deferred = false;
        self.knock.deferred = false;
        self.thump.deferred = false;
        self.cull_clock += n as u32;
        if self.cull_clock >= FRAME_CULL {
            self.cull_clock = 0;
            if knock && self.knock.delivered() {
                self.knock.cull();
            }
            if thump && self.thump.delivered() {
                self.thump.cull();
            }
            if strings {
                self.cull();
            }
        }
    }

    /// Bend the strings and their ring by `semitones` from the key's pitch
    /// (the knock's board modes stay): every live mode's pole turns to its
    /// unbent angle times the ratio, keeping its radius. Control-rate work
    /// (a few flops per mode); no allocation. A bend of zero restores the
    /// unbent poles.
    pub fn bend(&mut self, semitones: f32) {
        if !semitones.is_finite() {
            return;
        }
        let k = libm::exp2f(semitones.clamp(-48.0, 48.0) / 12.0);
        if k == self.bend {
            return;
        }
        self.bend = k;
        let d = k - 1.0;
        let small = d.abs() <= 0.15;
        for i in 0..self.live {
            let (c0, s0, m) = (self.c0[i], self.s0[i], self.rad[i]);
            if d == 0.0 {
                (self.pr[i], self.pi[i]) = inside(m * c0, m * s0, f64::from(m));
                continue;
            }
            let x = self.w0[i] * d;
            let (s, c) = if small {
                // |x| < 0.45 (the unbent angle is under pi): Taylor to the
                // 9th and 8th powers, within 1e-11.
                let x2 = x * x;
                let s = x
                    * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0))));
                let c = 1.0 - x2 / 2.0 * (1.0 - x2 / 12.0 * (1.0 - x2 / 30.0 * (1.0 - x2 / 56.0)));
                (s, c)
            } else {
                (libm::sinf(x), libm::cosf(x))
            };
            (self.pr[i], self.pi[i]) =
                inside(m * (c0 * c - s0 * s), m * (s0 * c + c0 * s), f64::from(m));
        }
    }

    /// Drop string modes once they fall under `dbfs` (from -160 to -60 dB
    /// full scale; the default is the floor, -140). Kept across strikes.
    pub fn set_floor(&mut self, dbfs: f32) {
        let a = if dbfs.is_finite() {
            libm::powf(10.0, dbfs.clamp(-160.0, -60.0) / 20.0)
        } else {
            FLOOR
        };
        self.floor_sq = a * a;
    }

    /// Modes still sounding.
    pub fn live_modes(&self) -> usize {
        self.live
    }

    /// What a frame of this voice costs, in mode units:
    /// the strings' live modes, the knock's and the key-up thump's board
    /// modes, and each of their noise bands at [`BAND_UNITS`] (a band is a
    /// cascade of three resonators, two for an imaged band, run one at a
    /// time with its own noise; a mode is one resonator run eight to a
    /// lane). An armed thump costs nothing until the key comes up.
    pub fn work(&self) -> u32 {
        let bank = |k: &KnockBank| {
            if k.is_active() {
                (k.modes + BAND_UNITS * k.bands) as u32
            } else {
                0
            }
        };
        self.live as u32 + bank(&self.knock) + bank(&self.thump)
    }

    /// The longest pole of the voice's string and ring modes, its knock's
    /// board modes and its longitudinal resonances, in f64 (a decaying mode
    /// must be under 1). No allocation.
    pub fn max_pole_radius(&self) -> f64 {
        let len = |a: f32, b: f32| (f64::from(a) * f64::from(a) + f64::from(b) * f64::from(b)).sqrt();
        let mut m = 0.0f64;
        for i in 0..self.live {
            m = m.max(len(self.pr[i], self.pi[i]));
        }
        for i in 0..self.knock.modes {
            m = m.max(len(self.knock.pr[i], self.knock.pi[i]));
        }
        for i in 0..self.long.count {
            m = m.max(len(self.long.pr[i], self.long.pi[i]));
        }
        m
    }

    fn clear_padding(&mut self) {
        let end = self.live.div_ceil(LANES) * LANES;
        for i in self.live..end.min(MAX_MODES) {
            self.re[i] = 0.0;
            self.im[i] = 0.0;
            self.pr[i] = 0.0;
            self.pi[i] = 0.0;
            self.re2[i] = 0.0;
            self.im2[i] = 0.0;
            self.w[i] = 0.0;
        }
    }

    /// Add the voice's next `out.len()` samples (mono) into `out`. A key
    /// with an image plays its mid channel, `(L + R) / 2`, the mono
    /// a stereo voice folds down to.
    pub fn render_add(&mut self, out: &mut [f32]) {
        self.knock.render_add(out);
        if self.thump.is_active() {
            self.thump.render_add(out);
        }
        if self.stereo {
            self.strings_image(out.len(), |i, l, r| out[i] += 0.5 * (l + r));
        } else {
            self.strings_mono(out.len(), |i, v| out[i] += v);
        }
    }

    /// Add the voice's next samples into both channels: the key's
    /// image if it has one, else the mono voice in both, bit for bit what
    /// [`Self::render_add`] writes. No allocation.
    pub fn render_add_stereo(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        let (left, right) = (&mut left[..n], &mut right[..n]);
        self.knock.render_add_stereo(left, right);
        if self.thump.is_active() {
            self.thump.render_add_stereo(left, right);
        }
        if self.stereo {
            self.strings_image(n, |i, l, r| {
                left[i] += l;
                right[i] += r;
            });
        } else {
            self.strings_mono(n, |i, v| {
                left[i] += v;
                right[i] += v;
            });
        }
    }

    /// The imaged strings' next `count` samples, each pair handed to `emit`:
    /// each channel's states through the mono loop.
    #[inline(always)]
    fn strings_image(&mut self, count: usize, mut emit: impl FnMut(usize, f32, f32)) {
        if self.live == 0 {
            return;
        }
        let skip = (self.wait as usize).min(count);
        self.wait -= skip as u32;
        let lanes = self.live.div_ceil(LANES) * LANES;
        if self.long.count > 0 {
            // With the longitudinal motion: each channel's slope too.
            for o in skip..count {
                if self.rising < self.pending {
                    self.arrive();
                }
                let (bw, bh) = if self.damper.active {
                    self.damper_tick()
                } else {
                    (0.0, 0.0)
                };
                let (pr, _) = self.pr[..lanes].as_chunks::<LANES>();
                let (pi, _) = self.pi[..lanes].as_chunks::<LANES>();
                let (w, _) = self.w[..lanes].as_chunks::<LANES>();
                let (re, _) = self.re[..lanes].as_chunks_mut::<LANES>();
                let (im, _) = self.im[..lanes].as_chunks_mut::<LANES>();
                let wl = weighted(im, w);
                let sl = run(re, im, pr, pi);
                let (re, _) = self.re2[..lanes].as_chunks_mut::<LANES>();
                let (im, _) = self.im2[..lanes].as_chunks_mut::<LANES>();
                let wr = weighted(im, w);
                let sr = run(re, im, pr, pi);
                let gain = self.ramp_gain();
                let pl = self.long.gl * self.long.left(wl * gain);
                let pr = self.long.gr * self.long.right(wr * gain);
                let (mut l, mut r) = (sl * gain + pl, sr * gain + pr);
                if bw != 0.0 {
                    l += self.buzz_l(l, bw, bh);
                    r += self.buzz_r(r, bw, bh);
                }
                emit(o, l, r);
            }
            self.end_block();
            return;
        }
        for o in skip..count {
            if self.rising < self.pending {
                self.arrive();
            }
            let (bw, bh) = if self.damper.active {
                self.damper_tick()
            } else {
                (0.0, 0.0)
            };
            let (pr, _) = self.pr[..lanes].as_chunks::<LANES>();
            let (pi, _) = self.pi[..lanes].as_chunks::<LANES>();
            let (re, _) = self.re[..lanes].as_chunks_mut::<LANES>();
            let (im, _) = self.im[..lanes].as_chunks_mut::<LANES>();
            let sl = run(re, im, pr, pi);
            let (re, _) = self.re2[..lanes].as_chunks_mut::<LANES>();
            let (im, _) = self.im2[..lanes].as_chunks_mut::<LANES>();
            let sr = run(re, im, pr, pi);
            let gain = self.ramp_gain();
            let (mut l, mut r) = (sl * gain, sr * gain);
            if bw != 0.0 {
                l += self.buzz_l(l, bw, bh);
                r += self.buzz_r(r, bw, bh);
            }
            emit(o, l, r);
        }
        self.end_block();
    }

    /// The strings' ramp this sample.
    #[inline(always)]
    fn ramp_gain(&mut self) -> f32 {
        if self.ramp < self.ramp_len {
            let x = self.ramp as f32 / self.ramp_len as f32;
            self.ramp += 1;
            0.5 - 0.5 * libm::cosf(core::f32::consts::PI * x)
        } else {
            1.0
        }
    }

    /// The mono strings' next `count` samples, each handed to `emit`.
    #[inline(always)]
    fn strings_mono(&mut self, count: usize, mut emit: impl FnMut(usize, f32)) {
        if self.live == 0 {
            return;
        }
        // The strings wait for the hammer's wave to reach the bridge.
        let skip = (self.wait as usize).min(count);
        self.wait -= skip as u32;
        let lanes = self.live.div_ceil(LANES) * LANES;
        if self.long.count > 0 {
            // With the longitudinal motion: the slope too, one channel's
            // response in both.
            for o in skip..count {
                if self.rising < self.pending {
                    self.arrive();
                }
                let (bw, bh) = if self.damper.active {
                    self.damper_tick()
                } else {
                    (0.0, 0.0)
                };
                let (re, _) = self.re[..lanes].as_chunks_mut::<LANES>();
                let (im, _) = self.im[..lanes].as_chunks_mut::<LANES>();
                let (pr, _) = self.pr[..lanes].as_chunks::<LANES>();
                let (pi, _) = self.pi[..lanes].as_chunks::<LANES>();
                let (w, _) = self.w[..lanes].as_chunks::<LANES>();
                let slope = weighted(im, w);
                let sum = run(re, im, pr, pi);
                let gain = self.ramp_gain();
                let p = 0.5 * (self.long.gl + self.long.gr) * self.long.left(slope * gain);
                let mut v = sum * gain + p;
                if bw != 0.0 {
                    v += self.buzz_l(v, bw, bh);
                }
                emit(o, v);
            }
            self.end_block();
            return;
        }
        for o in skip..count {
            if self.rising < self.pending {
                self.arrive();
            }
            let (bw, bh) = if self.damper.active {
                self.damper_tick()
            } else {
                (0.0, 0.0)
            };
            let mut acc = [0.0f32; LANES];
            let (re, _) = self.re[..lanes].as_chunks_mut::<LANES>();
            let (im, _) = self.im[..lanes].as_chunks_mut::<LANES>();
            let (pr, _) = self.pr[..lanes].as_chunks::<LANES>();
            let (pi, _) = self.pi[..lanes].as_chunks::<LANES>();
            for (((re, im), pr), pi) in re.iter_mut().zip(im.iter_mut()).zip(pr).zip(pi) {
                for l in 0..LANES {
                    let (a, b) = (re[l], im[l]);
                    acc[l] += b;
                    re[l] = a * pr[l] - b * pi[l];
                    im[l] = a * pi[l] + b * pr[l];
                }
            }
            let sum =
                ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7]));
            let gain = self.ramp_gain();
            let mut v = sum * gain;
            if bw != 0.0 {
                v += self.buzz_l(v, bw, bh);
            }
            emit(o, v);
        }
        self.end_block();
    }

    /// The strings' block ends: cull, unless [`Self::next_frame`] is
    /// rendering (it culls at its own block's end).
    #[inline(always)]
    fn end_block(&mut self) {
        if !self.deferred {
            self.cull();
        }
    }

    /// Drop modes under the floor (swap the last live one in), once every
    /// mode has arrived; a raised felt reads the strings.
    fn cull(&mut self) {
        self.follow_grip();
        if self.rising < self.pending {
            return;
        }
        let mut i = 0;
        let before = self.live;
        while i < self.live {
            if self.re[i] * self.re[i] + self.im[i] * self.im[i] < self.floor_sq
                && self.re2[i] * self.re2[i] + self.im2[i] * self.im2[i] < self.floor_sq
            {
                let last = self.live - 1;
                if self.overtone {
                    self.ports
                        .compact(i, last, self.contact_id[i], self.contact_id[last]);
                    self.contact_id[i] = self.contact_id[last];
                }
                self.w0[i] = self.w0[last];
                self.c0[i] = self.c0[last];
                self.s0[i] = self.s0[last];
                self.rad[i] = self.rad[last];
                self.re[i] = self.re[last];
                self.im[i] = self.im[last];
                self.pr[i] = self.pr[last];
                self.pi[i] = self.pi[last];
                self.re2[i] = self.re2[last];
                self.im2[i] = self.im2[last];
                self.w[i] = self.w[last];
                self.dstep[i] = self.dstep[last];
                self.felt[i] = self.felt[last];
                self.rad_free[i] = self.rad_free[last];
                self.live = last;
            } else {
                i += 1;
            }
        }
        if self.live != before {
            self.clear_padding();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(hz: f32, t60: f32, level_db: f32) -> Tables {
        Tables::new(
            0.5,
            vec![Key {
                midi: 69,
                rise_seconds: 0.0,
                string_delay_seconds: 0.0,
                velocity_curve_db: 0.0,
                decay_velocity_oct: 0.0,
                hammer: Default::default(),
                voicing: Vec::new(),
                strip: Vec::new(),
                strip_contact: Vec::new(),
                voicing_contact: Vec::new(),
                excitation: Excitation::default(),
                partials: vec![Partial {
                    hz,
                    level_db,
                    velocity_db: 20.0,
                    modes: [
                        Mode {
                            detune_hz: 0.0,
                            t60,
                            gain: 1.0,
                            phase: 0.0,
                        },
                        Mode::default(),
                        Mode::default(),
                    ],
                    mode_count: 1,
                }],
                body: Vec::new(),
                knock: Knock::default(),
                image: Image::default(),
                longitudinal: Longitudinal::default(),
                arrival: Arrival::default(),
                damper: Default::default(),
            }],
        )
        .unwrap()
    }

    #[test]
    fn one_mode_is_a_decaying_sine_at_its_level_and_t60() {
        let rate = 48000.0;
        let tables = one(440.0, 2.0, -20.0);
        let mut v = Voice::new(rate).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let mut out = vec![0.0f32; 96000];
        v.render_add(&mut out);
        let peak = |a: usize, b: usize| out[a..b].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let p0 = peak(0, 480);
        let p2 = peak(96000 - 480, 96000);
        assert!((20.0 * p0.log10() + 20.0).abs() < 0.1, "{p0}");
        // 2 s = one T60: 60 dB down.
        assert!((20.0 * (p2 / p0).log10() + 60.0).abs() < 0.5);
        // Velocity: +0.25 at 20 dB per unit is +5 dB.
        assert!(v.start(&tables, 69, 0.75));
        let mut out2 = vec![0.0f32; 480];
        v.render_add(&mut out2);
        let q0 = out2.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((20.0 * (q0 / p0).log10() - 5.0).abs() < 0.1);
    }

    /// A key of one partial at `hz` that arrives with `arrival`, its
    /// fundamental `delay` after the strike, each mode rising over `rise`.
    fn arriving(hz: f32, delay: f32, rise: f32, arrival: Arrival) -> Tables {
        let mut keys = one(hz, 2.0, -20.0).keys().to_vec();
        keys[0].string_delay_seconds = delay;
        keys[0].rise_seconds = rise;
        keys[0].arrival = arrival;
        Tables::new(0.5, keys).unwrap()
    }

    #[test]
    fn a_stiff_strings_high_partials_arrive_first_and_rise_without_a_click() {
        let rate = 48000.0;
        let arrival = Arrival {
            f0: 50.0,
            b: 2.0e-4,
            board: 1.0,
        };
        let first = |hz: f32| {
            let t = arriving(hz, 0.01, 0.002, arrival);
            let mut v = Voice::new(rate).unwrap();
            assert!(v.start(&t, 69, 0.5));
            let mut out = vec![0.0f32; 4800];
            for c in out.chunks_mut(37) {
                v.render_add(c);
            }
            (out.iter().position(|x| *x != 0.0).unwrap(), out)
        };
        // The fundamental at its delay (one sample in: sine phase).
        let (low, _) = first(50.0);
        assert!((low as i64 - 481).abs() <= 1, "{low}");
        // 3 kHz: B (f / f0)^2 = 0.72, x = 0.485: it arrives at 0.62 of
        // the delay.
        let share = arrival.share(3000.0);
        assert!((share - 0.619).abs() < 0.001, "{share}");
        let (high, out) = first(3000.0);
        assert!((high as i64 - 298).abs() <= 1, "{high}");
        // It rises linearly over 2 ms (96 samples) to its full level, the
        // free mode's: -20 dB.
        let peak = |a: usize, b: usize| out[a..b].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let half = peak(high + 40, high + 56);
        assert!((half / 0.1 - 0.5).abs() < 0.1, "{half}");
        let full = peak(high + 100, high + 116);
        assert!((20.0 * full.log10() + 20.0).abs() < 0.1, "{full}");
        // No click: no sample jumps by more than the full sine's slope.
        let slope = core::f32::consts::TAU * 3000.0 / rate * 0.1;
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() <= 1.01 * slope));
    }

    #[test]
    fn invalid_arrivals_are_refused() {
        let bad = [
            Arrival {
                f0: -1.0,
                b: 1e-4,
                board: 1.0,
            },
            Arrival {
                f0: f32::NAN,
                b: 1e-4,
                board: 1.0,
            },
            Arrival {
                f0: 50.0,
                b: -1e-4,
                board: 1.0,
            },
            Arrival {
                f0: 50.0,
                b: 0.5,
                board: 1.0,
            },
            Arrival {
                f0: 50.0,
                b: 1e-4,
                board: 1.5,
            },
        ];
        for a in bad {
            let mut keys = one(440.0, 2.0, -20.0).keys().to_vec();
            keys[0].arrival = a;
            assert!(Tables::new(0.5, keys).is_err(), "{a:?}");
        }
    }

    #[test]
    fn the_board_is_struck_at_the_strike_and_when_the_fundamental_arrives() {
        let rate = 48000.0;
        let knock = Knock {
            pulse_seconds: 0.001,
            pulse_exponent: 0.0,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 0.0,
            modes: vec![mode(120.0, -20.0, 0.2)],
            noise: Vec::new(),
        };
        let start = |board: f32| {
            let mut keys = knocked(knock.clone()).keys().to_vec();
            keys[0].string_delay_seconds = 0.008;
            keys[0].arrival = Arrival {
                f0: 50.0,
                b: 1.0e-4,
                board,
            };
            let t = Tables::new(0.5, keys).unwrap();
            let mut v = Voice::new(rate).unwrap();
            assert!(v.start(&t, 69, 0.5));
            let mut out = vec![0.0f32; 4800];
            v.render_add(&mut out);
            out
        };
        let at = |o: &[f32]| o.iter().position(|x| x.abs() > 1e-9).unwrap();
        let peak = |o: &[f32]| o.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // All of the drive with the fundamental: nothing before it, then the
        // ring as a pulse at the strike would ring it, 8 ms (384 samples)
        // later.
        let late = start(0.0);
        assert!((at(&late) as i64 - 385).abs() <= 2, "{}", at(&late));
        let plain = knocked(knock.clone());
        let mut v = Voice::new(rate).unwrap();
        assert!(v.start(&plain, 69, 0.5));
        let mut now = vec![0.0f32; 4800];
        v.render_add(&mut now);
        assert!((peak(&now) / peak(&late) - 1.0).abs() < 0.01);
        // All of it over the lead-in: the ring swells from the strike and
        // is whole when the fundamental arrives, quieter than a pulse rings
        // it (an 8 ms raised cosine passes less at 120 Hz).
        let swell = start(1.0);
        let first = swell[..96].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let mid = swell[300..400].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(first < 0.2 * mid, "{first} {mid}");
        assert!(mid > 0.2 * peak(&now) && mid < peak(&now), "{mid}");
    }

    #[test]
    fn modes_fall_under_the_floor_and_are_dropped() {
        let tables = one(1000.0, 0.05, -20.0);
        let mut v = Voice::new(48000.0).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let mut out = vec![0.0f32; 48000];
        v.render_add(&mut out[..128]);
        assert!(v.is_active());
        v.render_add(&mut out[128..]);
        assert!(!v.is_active());
        assert!(!v.start(&tables, 60, 0.5));
    }

    #[test]
    fn phase_and_excitation_shape_the_strike() {
        let rate = 48000.0;
        let mut keys = one(1000.0, 2.0, -20.0).keys().to_vec();
        keys[0].partials[0].velocity_db = 0.0;
        // Cosine phase: the first sample is the full amplitude.
        keys[0].partials[0].modes[0].phase = core::f32::consts::FRAC_PI_2;
        keys[0].excitation = Excitation {
            slope_db: 6.0,
            bright_db: 3.0,
            bright_power: 1.0,
            ..Excitation::default()
        };
        let tables = Tables::new(0.5, keys).unwrap();
        let mut v = Voice::new(rate).unwrap();
        let peak = |v: &mut Voice, vel: f32| {
            assert!(v.start(&tables, 69, vel));
            let mut out = vec![0.0f32; 480];
            v.render_add(&mut out);
            (out[0], out.iter().fold(0.0f32, |m, x| m.max(x.abs())))
        };
        let (first, p0) = peak(&mut v, 0.5);
        assert!((first - 0.1).abs() < 1e-4, "{first}");
        // One octave of velocity up at 1 kHz: 6 dB per unit (0.5) + 3 dB.
        let (_, p1) = peak(&mut v, 1.0);
        assert!((20.0 * (p1 / p0).log10() - 6.0).abs() < 0.05);
        // One down: -1.5 - 3 dB.
        let (_, p2) = peak(&mut v, 0.25);
        assert!((20.0 * (p2 / p0).log10() + 4.5).abs() < 0.05);
        // Zero velocity is quiet, not silent and not infinite.
        let (_, p3) = peak(&mut v, 0.0);
        assert!(p3 > 0.0 && p3 < p2);
    }

    #[test]
    fn the_hammer_contact_brightens_by_frequency_against_its_corner() {
        // A harder strike's impulse is louder by the
        // slope; its contact shortens, so a partial far above the corner
        // gains much more than one far below it.
        let rate = 48000.0;
        let e = Excitation {
            slope_db: 12.0,
            contact_s: (1.0 / (core::f64::consts::TAU * 1000.0)) as f32,
            contact_exponent: 1.0,
            rolloff: 3.0,
            ..Excitation::default()
        };
        let gain = |hz: f32| {
            let mut keys = one(hz, 2.0, -30.0).keys().to_vec();
            keys[0].partials[0].velocity_db = 0.0;
            keys[0].excitation = e;
            let tables = Tables::new(0.5, keys).unwrap();
            let mut v = Voice::new(rate).unwrap();
            let mut peak = |vel: f32| {
                assert!(v.start(&tables, 69, vel));
                let mut out = vec![0.0f32; 2400];
                v.render_add(&mut out);
                f64::from(out.iter().fold(0.0f32, |m, x| m.max(x.abs())))
            };
            let p0 = peak(0.5);
            20.0 * (peak(1.0) / p0).log10()
        };
        let t0 = f64::from(e.contact_s);
        let t1 = e.contact_at(6.0);
        assert!((t1 / t0 - 10f64.powf(-6.0 / 20.0)).abs() < 1e-9);
        for hz in [200.0f32, 5000.0] {
            let want = 6.0 + e.spectrum_db(f64::from(hz), t1) - e.spectrum_db(f64::from(hz), t0);
            let got = gain(hz);
            assert!((got - want).abs() < 0.1, "{hz} Hz: {got} dB, want {want}");
        }
        assert!(gain(5000.0) > gain(200.0) + 15.0);
        // Out of range contact laws are refused.
        let mut keys = one(200.0, 2.0, -30.0).keys().to_vec();
        keys[0].excitation = Excitation { contact_s: 0.5, ..e };
        assert!(Tables::new(0.5, keys).is_err());
    }

    #[test]
    fn the_hammer_grid_sets_each_partial_by_velocity() {
        // A partial's level follows its baked gains, read
        // between the nodes, and replaces the excitation law.
        let rate = 48000.0;
        let gains: Vec<f32> = (0..HAMMER_NODES).map(|i| 2.0 * i as f32 - 16.0).collect();
        let gain = |vel: f32, grid: bool| {
            let mut keys = one(500.0, 2.0, -30.0).keys().to_vec();
            keys[0].partials[0].velocity_db = 0.0;
            keys[0].excitation = Excitation { slope_db: 40.0, ..Excitation::default() };
            if grid {
                keys[0].hammer = HammerGrid { gains_db: gains.clone() };
            }
            let tables = Tables::new(0.5625, keys).unwrap();
            let mut v = Voice::new(rate).unwrap();
            assert!(v.start(&tables, 69, vel));
            let mut out = vec![0.0f32; 2400];
            v.render_add(&mut out);
            20.0 * f64::from(out.iter().fold(0.0f32, |m, x| m.max(x.abs()))).log10()
        };
        let at_ref = gain(0.5625, true);
        // node 8 (v 9/16) is 0 dB; node 12 (13/16) +8; half way to node 13, +9
        assert!((gain(13.0 / 16.0, true) - at_ref - 8.0).abs() < 0.05);
        assert!((gain(13.5 / 16.0, true) - at_ref - 9.0).abs() < 0.05);
        // under the first node the first slope carries on
        assert!((gain(0.5 / 16.0, true) - at_ref + 17.0).abs() < 0.05);
        // the excitation law no longer applies to the strings
        assert!((gain(0.5625, false) - at_ref).abs() < 0.05);
        assert!(gain(1.0, false) - gain(0.5625, false) > 15.0);
        // a grid that does not match the partials is refused
        let mut keys = one(500.0, 2.0, -30.0).keys().to_vec();
        keys[0].hammer = HammerGrid { gains_db: vec![0.0; HAMMER_NODES + 1] };
        assert!(Tables::new(0.5625, keys).is_err());
    }

    #[test]
    fn invalid_tables_are_refused() {
        let mut t = one(440.0, 1.0, -20.0).keys().to_vec();
        t[0].partials[0].modes[0].t60 = 0.0;
        assert!(Tables::new(0.5, t.clone()).is_err());
        t[0].partials[0].modes[0].t60 = 1.0;
        t[0].partials[0].mode_count = 4;
        assert!(Tables::new(0.5, t.clone()).is_err());
        t[0].partials[0].mode_count = 1;
        let dup = vec![t[0].clone(), t[0].clone()];
        assert!(Tables::new(0.5, dup).is_err());
        assert!(Tables::new(0.5, t).is_ok());
    }

    fn knocked(knock: Knock) -> Tables {
        let mut keys = one(440.0, 2.0, -200.0).keys().to_vec();
        keys[0].rise_seconds = 0.05;
        keys[0].knock = knock;
        Tables::new(0.5, keys).unwrap()
    }

    fn mode(hz: f32, level_db: f32, t60: f32) -> KnockMode {
        KnockMode {
            hz,
            level_db,
            t60,
            polarity: 1.0,
        }
    }

    #[test]
    fn the_pulse_drives_a_body_mode_to_its_level_and_it_rings_down() {
        let rate = 48000.0;
        let tables = knocked(Knock {
            pulse_seconds: 0.002,
            pulse_exponent: 0.5,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 0.0,
            modes: vec![mode(100.0, -20.0, 0.2)],
            noise: Vec::new(),
        });
        let mut v = Voice::new(rate).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let mut out = vec![0.0f32; 24000];
        v.render_add(&mut out);
        // No ramp on the knock: it is under way within the pulse.
        assert!(out[..96].iter().any(|x| x.abs() > 1e-4));
        let peak = |a: usize, b: usize| out[a..b].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // At 100 Hz a 2 ms pulse passes 0.99 of the mode's amplitude; the
        // first crest comes a quarter period after the pulse's centre,
        // 2.5 ms of a 300 dB/s decay later.
        let p0 = peak(0, 960);
        let want = 0.1 * pulse_gain(100.0, 0.002) as f32 * 10f32.powf(-0.75 / 20.0);
        assert!((20.0 * (p0 / want).log10()).abs() < 0.3, "{p0} {want}");
        // 0.2 s later: 60 dB down.
        let p1 = peak(9600, 9600 + 960);
        assert!((20.0 * (p1 / p0).log10() + 60.0).abs() < 1.5, "{p1}");
        assert!(!v.is_active() || v.knock.modes == 1);
    }

    #[test]
    fn a_harder_strike_shortens_the_pulse_and_brightens_the_knock() {
        let rate = 48000.0;
        let knock = Knock {
            pulse_seconds: 0.003,
            pulse_exponent: 0.5,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 0.0,
            modes: vec![mode(100.0, -20.0, 0.5), mode(600.0, -20.0, 0.5)],
            noise: Vec::new(),
        };
        assert!(knock.pulse_at(1.0, 0.5) < knock.pulse_at(0.25, 0.5));
        assert!((knock.pulse_at(2.0, 0.5) - 0.0015).abs() < 1e-6);
        let mut high = Vec::new();
        for vel in [0.25, 1.0] {
            let mut one = knock.clone();
            one.modes.truncate(1);
            let mut two = knock.clone();
            two.modes.remove(0);
            let level = |k: Knock| {
                let t = knocked(k);
                let mut v = Voice::new(rate).unwrap();
                v.start(&t, 69, vel);
                let mut out = vec![0.0f32; 4800];
                v.render_add(&mut out);
                out[960..].iter().fold(0.0f32, |m, x| m.max(x.abs()))
            };
            high.push(level(two) / level(one));
        }
        assert!(high[1] > 2.0 * high[0], "{high:?}");
    }

    #[test]
    fn a_noise_band_reaches_its_level_and_falls_at_its_decay() {
        let rate = 48000.0;
        let tables = knocked(Knock {
            pulse_seconds: 0.0001,
            pulse_exponent: 0.0,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 0.0,
            modes: Vec::new(),
            noise: vec![mode(4000.0, -20.0, 0.3)],
        });
        let mut v = Voice::new(rate).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let mut out = vec![0.0f32; 48000];
        v.render_add(&mut out);
        let rms = |a: usize, b: usize| {
            (out[a..b]
                .iter()
                .map(|x| f64::from(*x) * f64::from(*x))
                .sum::<f64>()
                / (b - a) as f64)
                .sqrt()
        };
        // 10-60 ms: -20 dB re a sinusoid, less the pulse's 0.9 dB at 4 kHz
        // and the 200 dB/s decay's power mean over the window (6.1 dB).
        let early = 20.0 * (rms(480, 2880) * 2f64.sqrt()).log10() + 6.08
            - 20.0 * band_pulse_gain(4000.0, 0.0001).log10();
        // (Within 1.5 dB: one strike's noise over 50 ms reads its power to
        // about 15 %.)
        assert!((early + 20.0).abs() < 1.5, "{early}");
        // 100 ms later, 20 dB down.
        let later = 20.0 * (rms(480 + 4800, 2880 + 4800) / rms(480, 2880)).log10();
        assert!((later + 20.0).abs() < 1.5, "{later}");
        // Silent and stopped well after.
        assert!(rms(40000, 48000) < 1e-6);
        assert!(!v.is_active());
    }

    #[test]
    fn invalid_knocks_are_refused() {
        let good = Knock {
            pulse_seconds: 0.002,
            pulse_exponent: 0.4,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 10.0,
            modes: vec![mode(80.0, -30.0, 0.1)],
            noise: vec![mode(800.0, -30.0, 0.1)],
        };
        let mut keys = one(440.0, 1.0, -20.0).keys().to_vec();
        keys[0].knock = good.clone();
        assert!(Tables::new(0.5, keys.clone()).is_ok());
        keys[0].knock.pulse_seconds = 0.5;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].knock = good.clone();
        keys[0].knock.noise[0].t60 = 0.0;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].knock = good.clone();
        keys[0].knock.modes[0].polarity = 0.5;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].knock = good;
        keys[0].knock.modes = vec![mode(80.0, -30.0, 0.1); MAX_KNOCK_MODES + 1];
        assert!(Tables::new(0.5, keys).is_err());
    }

    #[test]
    fn a_panned_mode_reaches_each_channel_at_its_gain_and_phase() {
        let mut keys = one(1000.0, 2.0, -20.0).keys().to_vec();
        keys[0].image.partials = vec![PartialPan::all(Pan {
            left_db: -6.0,
            left_phase: 0.0,
            right_db: 2.0,
            right_phase: core::f32::consts::FRAC_PI_2,
        })];
        let tables = Tables::new(0.5, keys).unwrap();
        let mut v = Voice::new(48000.0).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
        v.render_add_stereo(&mut l, &mut r);
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let db = |x: f32| 20.0 * (x / 0.1).log10();
        assert!((db(peak(&l)) + 6.0).abs() < 0.1, "{}", db(peak(&l)));
        assert!((db(peak(&r)) - 2.0).abs() < 0.1, "{}", db(peak(&r)));
        // The left starts in sine phase, the right a quarter cycle ahead.
        assert!(l[0].abs() < 1e-6);
        assert!((r[0] - 0.1 * 10f32.powf(0.1)).abs() < 1e-4, "{}", r[0]);
        // Mono, it plays the mid channel.
        let mut m = vec![0.0f32; 480];
        assert!(v.start(&tables, 69, 0.5));
        v.render_add(&mut m);
        for i in 0..480 {
            assert!((m[i] - 0.5 * (l[i] + r[i])).abs() < 1e-6);
        }
    }

    #[test]
    fn the_later_channel_hears_the_knock_after_its_lag() {
        let mut tables = knocked(Knock {
            pulse_seconds: 0.0005,
            pulse_exponent: 0.0,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 0.0,
            modes: vec![mode(200.0, -20.0, 0.1)],
            noise: vec![mode(2000.0, -20.0, 0.05)],
        })
        .keys()
        .to_vec();
        tables[0].image.knock_lag_seconds = 0.001;
        tables[0].image.knock_noise = vec![BandPan {
            left_db: 0.0,
            right_db: 0.0,
            coherence: 0.5,
        }];
        let tables = Tables::new(0.5, tables).unwrap();
        let mut v = Voice::new(48000.0).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
        for (a, b) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
            v.render_add_stereo(a, b);
        }
        let first = |x: &[f32]| x.iter().position(|v| v.abs() > 1e-6).unwrap();
        assert_eq!(first(&r) - first(&l), 48, "{} {}", first(&l), first(&r));
        // The noise alone: half the right's is the left's.
        let mut keys = tables.keys().to_vec();
        keys[0].knock.modes.clear();
        let tables = Tables::new(0.5, keys).unwrap();
        assert!(v.start(&tables, 69, 0.5));
        let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
        for (a, b) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
            v.render_add_stereo(a, b);
        }
        let lag = 48;
        let (mut x, mut pl, mut pr) = (0.0f64, 0.0f64, 0.0f64);
        for i in 960..4800 - lag {
            let (a, b) = (f64::from(l[i]), f64::from(r[i + lag]));
            x += a * b;
            pl += a * a;
            pr += b * b;
        }
        let c = x / (pl * pr).sqrt();
        assert!(c > 0.3 && c < 0.7, "{c}");
    }

    fn two_partials(longitudinal: Longitudinal) -> Tables {
        let partial = |hz: f32| Partial {
            hz,
            level_db: -20.0,
            velocity_db: 0.0,
            modes: [
                Mode {
                    detune_hz: 0.0,
                    t60: 20.0,
                    gain: 1.0,
                    phase: 0.0,
                },
                Mode::default(),
                Mode::default(),
            ],
            mode_count: 1,
        };
        let mut keys = one(440.0, 2.0, -20.0).keys().to_vec();
        keys[0].partials = vec![partial(700.0), partial(900.0)];
        keys[0].longitudinal = longitudinal;
        Tables::new(0.5, keys).unwrap()
    }

    #[test]
    fn the_squared_slope_rings_the_longitudinal_resonance_at_the_sum() {
        let rate = 48000.0;
        // A narrow resonance on the partials' sum, 1.6 kHz.
        let lg = Longitudinal {
            modes: vec![LongitudinalMode {
                hz: 1600.0,
                level_db: 20.0,
                t60: 1.0,
            }],
            left_db: 0.0,
            right_db: 0.0,
            spread_hz: 200.0,
        };
        let tables = two_partials(lg.clone());
        let plain = two_partials(Longitudinal::default());
        let render = |t: &Tables, vel: f32| {
            let mut v = Voice::new(rate).unwrap();
            assert!(v.start(t, 69, vel));
            let mut out = vec![0.0f32; 48000];
            for c in out.chunks_mut(128) {
                v.render_add(c);
            }
            out
        };
        let (a, b) = (render(&tables, 0.5), render(&plain, 0.5));
        // The strings are untouched: the difference is the response alone.
        let d: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
        // Its amplitude: the drive's sum component (each partial 100 Hz
        // from the resonance's half, weighted exp(-1/8); 0.1 each, after
        // their 20 s decay) times 20 dB, read where the resonance has rung
        // up (its 1 s T60) and the strings barely fell.
        let at = 30000;
        let amp_at = |x: &[f32]| {
            let (mut s, mut c) = (0.0f64, 0.0f64);
            for (i, v) in x[at..at + 4800].iter().enumerate() {
                let ph = core::f64::consts::TAU * 1600.0 * (at + i) as f64 / f64::from(rate);
                s += f64::from(*v) * ph.sin();
                c += f64::from(*v) * ph.cos();
            }
            2.0 * (s * s + c * c).sqrt() / 4800.0
        };
        let decay = 10f64.powf(-3.0 * (at as f64 + 2400.0) / f64::from(rate) / 20.0);
        let w = (-0.125f64).exp();
        let want = w * w * 0.01 * decay * decay * 10.0;
        let got = amp_at(&d);
        assert!((20.0 * (got / want).log10()).abs() < 1.0, "{got} {want}");
        // Twice the strings' amplitude, four times the response's.
        let mut loud = two_partials(lg).keys().to_vec();
        for p in &mut loud[0].partials {
            p.level_db += 6.0206;
        }
        let loud = Tables::new(0.5, loud).unwrap();
        let mut plain_loud = plain.keys().to_vec();
        for p in &mut plain_loud[0].partials {
            p.level_db += 6.0206;
        }
        let plain_loud = Tables::new(0.5, plain_loud).unwrap();
        let (a2, b2) = (render(&loud, 0.5), render(&plain_loud, 0.5));
        let d2: Vec<f32> = a2.iter().zip(&b2).map(|(x, y)| x - y).collect();
        assert!((20.0 * (amp_at(&d2) / got).log10() - 12.04).abs() < 0.2);
    }

    #[test]
    fn invalid_longitudinal_motions_are_refused() {
        let good = Longitudinal {
            modes: vec![LongitudinalMode {
                hz: 1600.0,
                level_db: 20.0,
                t60: 0.05,
            }],
            left_db: 0.0,
            right_db: -1.0,
            spread_hz: 80.0,
        };
        let mut keys = one(440.0, 1.0, -20.0).keys().to_vec();
        keys[0].longitudinal = good.clone();
        assert!(Tables::new(0.5, keys.clone()).is_ok());
        keys[0].longitudinal.modes[0].t60 = 0.0;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].longitudinal = good.clone();
        keys[0].longitudinal.modes[0].level_db = 90.0;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].longitudinal = good.clone();
        keys[0].longitudinal.modes = vec![good.modes[0]; MAX_LONGITUDINAL + 1];
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].longitudinal = good.clone();
        keys[0].longitudinal.spread_hz = 0.0;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].longitudinal = good;
        keys[0].longitudinal.left_db = 20.0;
        assert!(Tables::new(0.5, keys).is_err());
    }

    #[test]
    fn invalid_images_are_refused() {
        let base = one(440.0, 1.0, -20.0).keys().to_vec();
        let good = Pan {
            left_db: 1.0,
            left_phase: 0.0,
            right_db: -1.0,
            right_phase: 0.5,
        };
        let mut keys = base.clone();
        keys[0].image.partials = vec![PartialPan::all(good)];
        assert!(Tables::new(0.5, keys.clone()).is_ok());
        // One pan per partial, or none.
        keys[0].image.partials = vec![PartialPan::all(good); 2];
        assert!(Tables::new(0.5, keys.clone()).is_err());
        // Per mode: as many as the partial's modes.
        keys[0].image.partials = vec![PartialPan {
            pans: [good; 3],
            count: 2,
        }];
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].image.partials = vec![PartialPan::all(Pan {
            right_db: 20.0,
            ..good
        })];
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].image.partials.clear();
        keys[0].image.knock_lag_seconds = 0.006;
        assert!(Tables::new(0.5, keys.clone()).is_err());
        keys[0].image.knock_lag_seconds = 0.0;
        keys[0].image.knock_noise = vec![BandPan::default()];
        assert!(Tables::new(0.5, keys).is_err(), "no knock band to pan");
    }

    /// One mode (440 Hz, T60 2 s, -20 dB) with a damper: `felt` 1/s, the
    /// felt 5 ms from the key up and landing over 20 ms.
    fn damped(felt: f32, buzz: f32) -> Tables {
        let mut keys = one(440.0, 2.0, -20.0).keys().to_vec();
        keys[0].damper = Damper {
            damped: true,
            delay_seconds: 0.005,
            landing_seconds: 0.02,
            partials: vec![felt],
            body: Vec::new(),
            buzz,
            thump_db: -20.0,
            thump_pulse_seconds: 0.0,
        };
        Tables::new(0.5, keys).unwrap()
    }

    #[test]
    fn folded_motion_uses_the_last_strikes_damper_after_a_change_of_pedal() {
        // Two velocities with different free decays force the old mode
        // to be carried separately. Both are under the same felt now.
        let mut keys = damped(30.0, 0.0).keys().to_vec();
        keys[0].decay_velocity_oct = 0.5;
        let tables = Tables::new(0.5, keys).unwrap();
        for (first, last) in [(0.55, 2.0), (2.0, 0.55)] {
            let strike = |v, time| {
                let mut voice = Voice::new(48000.0).unwrap();
                assert!(voice.start_with_return(&tables, 69, v, Voicing::NEUTRAL, None, time));
                voice.render_add(&mut [0.; 512]);
                voice
            };
            let mut old = strike(0.9, first);
            let mut new = strike(0.5, last);
            assert_eq!(new.absorb(&mut old, 1.0)[1], 1);
            assert!((new.felt[0] - new.felt[1]).abs() < 1e-9);
            assert!((new.dstep[0] - new.dstep[1]).abs() < 1e-7);
            new.release_lifted(1.4, 0.1);
            new.render_add(&mut [0.; 2048]);
            new.relift();
            assert!((new.dstep[0] - new.dstep[1]).abs() < 1e-7);
        }
    }

    /// Strike at 0.5, render `held` samples, release, render `after` more,
    /// in blocks of 100.
    fn released(tables: &Tables, held: usize, after: usize, t60: f32) -> Vec<f32> {
        let mut v = Voice::new(48000.0).unwrap();
        assert!(v.start(tables, 69, 0.5));
        let mut out = vec![0.0f32; held + after];
        for (b, chunk) in out.chunks_mut(100).enumerate() {
            if b * 100 == held {
                v.release(t60);
            }
            v.render_add(chunk);
        }
        out
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    }

    #[test]
    fn the_damper_lands_after_its_delay_and_the_mode_falls_at_its_damped_rate() {
        let rate = 48000.0;
        let held = 24000;
        let felt = 30.0;
        let out = released(&damped(felt, 0.0), held, 24000, 1.0);
        let free = released(&damped(felt, 0.0), held + 24000, 0, 1.0);
        // Until the felt reaches the strings (5 ms), nothing changes.
        assert_eq!(out[..held + 240], free[..held + 240]);
        // After the landing (25 ms), the mode falls at its own rate plus
        // the felt's: T60 = 6.91 / (6.91 / 2 + 30) = 0.2065 s.
        let level = |at: usize| 20.0 * peak(&out[at..at + 480]).log10();
        let (a, b) = (held + 2400, held + 12000);
        let slope = (level(b) - level(a)) / ((b - a) as f32 / rate);
        let t60 = -60.0 / slope;
        let want = 6.907_755 / (6.907_755 / 2.0 + felt);
        assert!((t60 / want - 1.0).abs() < 0.02, "{t60} {want}");
        // No click: no sample-to-sample step over the landing larger than
        // the free sine's.
        let step = |x: &[f32]| x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let before = step(&out[held - 480..held]);
        assert!(step(&out[held..held + 2400]) <= before * 1.001);
        // The landing is a slope, not a step: the level 10 ms into it lies
        // between the free and the damped lines.
        let mid = level(held + 240 + 480 - 240);
        let free_mid = 20.0 * peak(&free[held + 480..held + 960]).log10();
        assert!(
            mid < free_mid - 0.05 && mid > free_mid - 3.0,
            "{mid} {free_mid}"
        );
    }

    #[test]
    fn with_a_damper_the_key_up_ignores_the_plain_t60_and_comes_once() {
        let t = damped(30.0, 0.0);
        let a = released(&t, 24000, 9600, 0.01);
        let b = released(&t, 24000, 9600, 5.0);
        assert_eq!(a, b);
        // A second key up changes nothing.
        let mut v = Voice::new(48000.0).unwrap();
        v.start(&t, 69, 0.5);
        let mut out = vec![0.0f32; 33600];
        for (i, chunk) in out.chunks_mut(100).enumerate() {
            if i == 240 || i == 250 {
                v.release(0.2);
            }
            v.render_add(chunk);
        }
        assert_eq!(out, a);
        // Without a damper table, the plain damper as before: t60 matters.
        let plain = one(440.0, 2.0, -20.0);
        assert_ne!(
            released(&plain, 24000, 9600, 0.01),
            released(&plain, 24000, 9600, 5.0)
        );
    }

    #[test]
    fn a_restrike_or_a_stop_mid_landing_starts_clean() {
        let t = damped(30.0, 0.5);
        let mut v = Voice::new(48000.0).unwrap();
        v.start(&t, 69, 0.5);
        let mut block = [0.0f32; 100];
        for _ in 0..240 {
            v.render_add(&mut block);
        }
        v.release(0.2);
        for _ in 0..4 {
            v.render_add(&mut block); // 5 ms waited, 3 ms into the landing
        }
        // Restrike: a fresh strike, bit for bit.
        v.start(&t, 69, 0.5);
        let mut fresh = Voice::new(48000.0).unwrap();
        fresh.start(&t, 69, 0.5);
        let (mut a, mut b) = (vec![0.0f32; 9600], vec![0.0f32; 9600]);
        v.render_add(&mut a);
        fresh.render_add(&mut b);
        assert_eq!(a, b);
        // Stop mid-landing: silent and done.
        v.release(0.2);
        for _ in 0..5 {
            v.render_add(&mut block);
        }
        v.stop();
        assert!(!v.is_active());
        block.fill(0.0);
        v.render_add(&mut block);
        assert!(block.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn a_key_above_the_dampers_rings_on_and_still_thumps() {
        let knock = Knock {
            pulse_seconds: 0.002,
            pulse_exponent: 0.0,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 0.0,
            modes: vec![mode(120.0, -10.0, 0.05), mode(250.0, -14.0, 0.04)],
            noise: Vec::new(),
        };
        let mut keys = knocked(knock).keys().to_vec();
        keys[0].partials[0].level_db = -20.0;
        let with_thump = |db: f32, damped: bool| {
            let mut k = keys.clone();
            k[0].damper = Damper {
                damped,
                delay_seconds: 0.005,
                landing_seconds: if damped { 0.02 } else { 0.0 },
                partials: if damped { vec![30.0] } else { Vec::new() },
                body: Vec::new(),
                buzz: 0.0,
                thump_db: db,
                thump_pulse_seconds: 0.002,
            };
            Tables::new(0.5, k).unwrap()
        };
        let plain = Tables::new(0.5, keys.clone()).unwrap();
        let held = 48000;
        let none = released(&plain, held + 24000, 0, 1.0);
        let up = released(&with_thump(-20.0, false), held, 24000, 1.0);
        // Armed, the thump adds nothing; the strings ring on after the key
        // up, and the thump starts at the felt's contact (5 ms).
        assert_eq!(up[..held + 240], none[..held + 240]);
        let thump: Vec<f32> = up.iter().zip(&none).map(|(a, b)| a - b).collect();
        assert!(peak(&thump[held + 240..held + 2400]) > 0.0);
        // At -20 dB against the strike's knock (the same pulse at the
        // reference velocity): the strike's knock alone is the first 50
        // ms less the strings'.
        let strings_only = {
            let mut k = keys.clone();
            k[0].knock = Knock::default();
            released(&Tables::new(0.5, k).unwrap(), 2400, 0, 1.0)
        };
        let strike: Vec<f32> = none[..2400]
            .iter()
            .zip(&strings_only)
            .map(|(a, b)| a - b)
            .collect();
        let ratio = 20.0 * (peak(&thump[held..held + 2400]) / peak(&strike)).log10();
        assert!((ratio + 20.0).abs() < 0.5, "{ratio}");
        // A damped key damps as well as thumping.
        let down = released(&with_thump(-20.0, true), held, 24000, 1.0);
        assert!(peak(&down[held + 19200..]) < 0.01 * peak(&up[held + 19200..]));
    }

    #[test]
    fn a_key_above_the_dampers_with_nothing_to_thump_rings_on() {
        let mut keys = one(440.0, 2.0, -20.0).keys().to_vec();
        keys[0].damper = Damper {
            delay_seconds: 0.003,
            ..Damper::default()
        };
        assert!(!keys[0].damper.is_empty());
        let t = Tables::new(0.5, keys).unwrap();
        assert_eq!(
            released(&t, 24000, 9600, 0.05),
            released(&t, 33600, 0, 0.05)
        );
    }

    #[test]
    fn the_buzz_sounds_only_while_the_felt_lands() {
        let quiet = released(&damped(30.0, 0.0), 24000, 9600, 1.0);
        let buzz = released(&damped(30.0, 2.0), 24000, 9600, 1.0);
        let (contact, landed) = (24000 + 240, 24000 + 240 + 960);
        assert_eq!(quiet[..contact], buzz[..contact]);
        assert_eq!(quiet[landed + 1..], buzz[landed + 1..]);
        let diff: Vec<f32> = quiet.iter().zip(&buzz).map(|(a, b)| a - b).collect();
        let d = peak(&diff);
        assert!(d > 0.0 && d < peak(&quiet[contact..landed]), "{d}");
    }

    #[test]
    fn invalid_dampers_are_refused() {
        let base = damped(30.0, 0.0).keys().to_vec();
        let bad = |f: &dyn Fn(&mut Damper)| {
            let mut keys = base.clone();
            f(&mut keys[0].damper);
            Tables::new(0.5, keys).is_err()
        };
        assert!(!bad(&|_| {}));
        assert!(bad(&|d| d.partials.push(1.0)), "one rate per partial");
        assert!(bad(&|d| d.body.push(1.0)), "one rate per body entry");
        assert!(bad(&|d| d.partials[0] = f32::NAN));
        assert!(bad(&|d| d.partials[0] = -1.0));
        assert!(bad(&|d| d.landing_seconds = 0.0));
        assert!(bad(&|d| d.delay_seconds = 0.2));
        assert!(bad(&|d| d.buzz = -1.0));
        assert!(bad(&|d| d.thump_pulse_seconds = 0.05));
        assert!(bad(&|d| d.thump_db = f32::INFINITY));
        assert!(
            bad(&|d| d.damped = false),
            "rates on a key without a damper"
        );
    }
}

#[path = "return.rs"]
pub(crate) mod bridge;
