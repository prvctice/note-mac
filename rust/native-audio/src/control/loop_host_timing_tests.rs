//! Played notes record where the player heard them (P4): on a simulated
//! device clock with output latency, a note struck exactly as a click is
//! heard lands on that click's beat, whatever the block size, wherever the
//! strike falls in the block and however late the session handles it; and
//! the timestamps never change what sounds.
use super::*;
use crate::audio_input::{AnchorCell, OutputAnchor};
use crate::render::Renderer;
use note_core::click_controller::Command as Click;

const RATE: u32 = 48000;
const OUTPUT_LATENCY_NS: u64 = 20_000_000;
/// The simulated device clock starts here (like a real mach clock).
const EPOCH_NS: u64 = 5_000_000_000;
/// The process clock (`audio_input::mono_ns`) runs this far behind it.
const MONO_BEHIND_NS: u64 = 3_217_000_000;
/// Clicks before this one are the count-in (and the first beat's settling).
const FIRST_STRUCK_CLICK: usize = 8;

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

#[derive(Clone, Copy, Debug)]
struct Strike {
    /// When the session handles it (device clock ns).
    deliver: u64,
    /// When it was played (device clock ns).
    played: u64,
    on: bool,
    midi: u8,
}

/// What the player did, for checking: each note's click and how long it
/// was held.
#[derive(Clone, Copy, Debug)]
struct Played {
    midi: u8,
    hold: f64,
}

struct Rig {
    renderer: Renderer,
    host: Host,
    anchor: Arc<AnchorCell>,
    block: usize,
    buffer: Vec<f32>,
    frame: u64,
    next_pump: u64,
    rng: Rng,
    stamped: bool,
    pending: Vec<Strike>,
    events_seen: usize,
    loop_clicks: usize,
    strikes: usize,
    played: Vec<Played>,
    output: Vec<f32>,
}
impl Rig {
    fn new(block: usize, seed: u64, bpm: f64, stamped: bool) -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, None).unwrap();
        let anchor = Arc::new(AnchorCell::new());
        host.attach_output_clock(anchor.clone());
        host.set_loop_tempo(bpm).unwrap();
        host.set_count_in(1).unwrap();
        host.click_command(Click::Set(true)).unwrap();
        let mut rng = Rng(seed | 1);
        let next_pump = EPOCH_NS + rng.range(0.0, 2e6) as u64;
        Self {
            renderer,
            host,
            anchor,
            block,
            buffer: vec![0.0; block * 2],
            frame: 0,
            next_pump,
            rng,
            stamped,
            pending: Vec::new(),
            events_seen: 0,
            loop_clicks: 0,
            strikes: 0,
            played: Vec::new(),
            output: Vec::new(),
        }
    }
    fn bpm(&self) -> f64 {
        self.host.looping.as_ref().unwrap().tempo
    }
    fn ns_of_frame(frame: f64) -> u64 {
        EPOCH_NS + (frame * 1e9 / f64::from(RATE)).round() as u64
    }
    /// One output callback, publishing what the device layer publishes
    /// (`render::Renderer::output_to_device_at`): the renderer frame that
    /// starts this buffer reaches the speaker after the output latency.
    fn callback(&mut self) {
        let ns = Self::ns_of_frame(self.frame as f64);
        let frame = self.host.port.shared.frame.load(Ordering::Acquire);
        assert_eq!(frame, self.frame);
        self.anchor
            .write(frame, ns + OUTPUT_LATENCY_NS, ns, ns - MONO_BEHIND_NS, RATE);
        self.renderer.output(&mut self.buffer[..], 2, true);
        self.output
            .extend(self.buffer.chunks(2).map(|f| 0.5 * (f[0] + f[1])));
        self.frame += self.block as u64;
    }
    /// The session's turn: pump the host, see the clicks it scheduled, then
    /// hand it the inputs that have arrived.
    fn pump(&mut self, now: u64, strikes: usize) {
        self.host.pump((now - EPOCH_NS) as f64 / 1e9).unwrap();
        let latency = self
            .host
            .port
            .shared
            .monitor_latency
            .load(Ordering::Acquire) as f64;
        let clicks: Vec<f64> = self.host.events[self.events_seen..]
            .iter()
            .filter(|e| e["kind"] == "click" && e["scope"] == "loop")
            .map(|e| e["when"].as_f64().unwrap())
            .collect();
        self.events_seen = self.host.events.len();
        for when in clicks {
            let index = self.loop_clicks;
            self.loop_clicks += 1;
            if index < FIRST_STRUCK_CLICK || self.strikes >= strikes {
                continue;
            }
            self.strikes += 1;
            // The player hears the click when its frame, after the mixer's
            // monitor latency, reaches the speaker, and strikes right then.
            let heard = Self::ns_of_frame(when * f64::from(RATE) + latency) + OUTPUT_LATENCY_NS;
            let midi = 48 + (index % 24) as u8;
            let hold = self.rng.range(0.06, 0.2);
            let release = heard + (hold * 1e9) as u64;
            // MIDI transport, the window's event loop and the session's poll
            // make the session see each edge a little later.
            let late = |rng: &mut Rng| rng.range(0.2e6, 3.5e6) as u64;
            self.pending.push(Strike {
                deliver: heard + late(&mut self.rng),
                played: heard,
                on: true,
                midi,
            });
            self.pending.push(Strike {
                deliver: release + late(&mut self.rng),
                played: release,
                on: false,
                midi,
            });
            self.played.push(Played { midi, hold });
        }
        let (due, waiting): (Vec<Strike>, Vec<Strike>) =
            self.pending.iter().partition(|s| s.deliver <= now);
        self.pending = waiting;
        let mut due = due;
        due.sort_by_key(|s| s.deliver);
        for strike in due {
            let stamp = self.stamped.then_some(strike.played - MONO_BEHIND_NS);
            self.host
                .struck(stamp, |host| {
                    if strike.on {
                        host.player_on(strike.midi, 0.7)
                    } else {
                        host.player_off(strike.midi)
                    }
                })
                .unwrap();
        }
    }
    /// Run the device and the session until `seconds` from now, striking up
    /// to `strikes` notes on the clicks.
    fn run(&mut self, seconds: f64, strikes: usize) {
        let end = Self::ns_of_frame(self.frame as f64) + (seconds * 1e9) as u64;
        loop {
            let callback = Self::ns_of_frame(self.frame as f64);
            if callback.min(self.next_pump) > end {
                return;
            }
            if callback <= self.next_pump {
                self.callback();
            } else {
                let now = self.next_pump;
                self.pump(now, strikes);
                self.next_pump += self.rng.range(1.5e6, 2.5e6) as u64;
            }
        }
    }
    fn spb(&self) -> f64 {
        60.0 / self.bpm()
    }
}

/// Signed placement errors (ms) of note starts and of note lengths.
#[derive(Default)]
struct Errors {
    starts: Vec<f64>,
    lengths: Vec<f64>,
}
impl Errors {
    fn stats(v: &[f64]) -> (f64, f64, f64) {
        let n = v.len() as f64;
        let mean = v.iter().sum::<f64>() / n;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
        let worst = v.iter().fold(0.0f64, |w, x| w.max(x.abs()));
        (mean, sd, worst)
    }
}

/// Record `strikes` notes struck on the clicks and measure where they land.
fn record(block: usize, seed: u64, stamped: bool, strikes: usize, errors: &mut Errors) -> Vec<f32> {
    let mut rng = Rng(seed);
    let bpm = rng.range(92.0, 148.0);
    let mut rig = Rig::new(block, seed.wrapping_mul(0x9e37_79b9), bpm, stamped);
    // Start the take at a random point in the block grid.
    rig.run(rng.range(0.05, 0.2), 0);
    rig.host.loop_command(Command::Record).unwrap();
    let beats = (FIRST_STRUCK_CLICK + strikes) as f64 + 1.0;
    rig.run(beats * rig.spb() + 0.4, strikes);
    assert_eq!(rig.played.len(), strikes, "every planned strike was played");
    assert!(rig.pending.is_empty());
    rig.host.loop_command(Command::Record).unwrap();
    rig.run(0.05, 0);
    let document = rig.host.snapshot().looper.unwrap().document;
    let document = document.as_ref().as_ref().expect("a recorded layer");
    let mut notes: Vec<_> = document
        .layers
        .iter()
        .flat_map(|l| l.notes.iter())
        .collect();
    notes.sort_by(|a, b| a.raw.unwrap_or(a.beat).total_cmp(&b.raw.unwrap_or(b.beat)));
    assert_eq!(notes.len(), strikes, "one note per strike");
    let spb = rig.spb();
    let mut last = None;
    for (note, played) in notes.iter().zip(&rig.played) {
        assert_eq!(note.midi, f64::from(played.midi));
        let beat = note.raw.unwrap_or(note.beat);
        let click = beat.round();
        assert!(last.is_none_or(|l| click == l + 1.0), "one note per beat");
        last = Some(click);
        errors.starts.push((beat - click) * spb * 1000.0);
        errors
            .lengths
            .push((note.duration * spb - played.hold) * 1000.0);
    }
    std::mem::take(&mut rig.output)
}

fn placement(block: usize, stamped: bool) -> Errors {
    let mut errors = Errors::default();
    for run in 0..4u64 {
        record(block, 0x5eed_0000 + run * 7919, stamped, 25, &mut errors);
    }
    assert_eq!(errors.starts.len(), 100);
    errors
}

fn report(label: &str, errors: &Errors) -> ((f64, f64, f64), (f64, f64, f64)) {
    let starts = Errors::stats(&errors.starts);
    let lengths = Errors::stats(&errors.lengths);
    println!(
        "{label}: start {:+.4} ms mean, {:.4} ms sd, {:.4} ms worst; length {:+.4} ms mean, {:.4} ms sd, {:.4} ms worst",
        starts.0, starts.1, starts.2, lengths.0, lengths.1, lengths.2
    );
    (starts, lengths)
}

fn assert_on_the_beat(block: usize) {
    let errors = placement(block, true);
    let (starts, lengths) = report(&format!("{block}-frame blocks, timestamped"), &errors);
    for (i, e) in errors.starts.iter().enumerate() {
        assert!(e.abs() <= 0.5, "note {i} starts {e:+.4} ms off its click");
    }
    for (i, e) in errors.lengths.iter().enumerate() {
        assert!(e.abs() <= 0.5, "note {i} ends {e:+.4} ms off its release");
    }
    assert!(starts.1 < 0.1, "start jitter {:.4} ms", starts.1);
    assert!(lengths.1 < 0.1, "length jitter {:.4} ms", lengths.1);
}

#[test]
fn notes_struck_on_the_click_land_on_its_beat_at_512_frame_blocks() {
    assert_on_the_beat(512);
}

#[test]
fn notes_struck_on_the_click_land_on_its_beat_at_256_frame_blocks() {
    assert_on_the_beat(256);
}

/// The same performance without timestamps (the earlier behaviour): late
/// by the output and mixer latency and the session's handling, and jittery.
#[test]
fn without_timestamps_notes_land_late_and_jittery() {
    for block in [512, 256] {
        let errors = placement(block, false);
        let (starts, _) = report(&format!("{block}-frame blocks, untimed"), &errors);
        assert!(
            starts.0 > 20.0,
            "untimed notes are late: {:.3} ms",
            starts.0
        );
        assert!(starts.1 > 0.5, "untimed notes jitter: {:.3} ms", starts.1);
    }
}

/// Timestamps change only where notes record: the same performance sounds
/// sample for sample the same, so live notes still start at once.
#[test]
fn timestamps_never_change_what_sounds() {
    let mut errors = Errors::default();
    let stamped = record(512, 0xfeed, true, 12, &mut errors);
    let untimed = record(512, 0xfeed, false, 12, &mut errors);
    assert_eq!(stamped.len(), untimed.len());
    assert!(stamped.iter().any(|x| x.abs() > 1e-3), "the notes sound");
    let first = stamped
        .iter()
        .zip(&untimed)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(first, None, "the output differs from sample {first:?}");
}

/// The rig's premise: the desktop click is heard where the placement
/// assumes, its frame plus the live monitor latency.
#[test]
fn the_click_sounds_at_its_frame_plus_the_monitor_latency() {
    let mut rig = Rig::new(512, 3, 120.0, true);
    rig.run(0.1, 0);
    rig.host.loop_command(Command::Record).unwrap();
    rig.run(3.0, 0);
    let latency = rig.host.port.shared.monitor_latency.load(Ordering::Acquire) as usize;
    assert!(latency > 0);
    let whens: Vec<f64> = rig
        .host
        .events
        .iter()
        .filter(|e| e["kind"] == "click" && e["scope"] == "loop")
        .map(|e| e["when"].as_f64().unwrap())
        .filter(|w| w * f64::from(RATE) + (latency as f64) < rig.output.len() as f64 - 4800.0)
        .collect();
    assert!(whens.len() >= 4);
    let mut onsets = Vec::new();
    let mut quiet = usize::MAX / 2;
    for (i, x) in rig.output.iter().enumerate() {
        if x.abs() > 1e-7 {
            if quiet > 2400 {
                onsets.push(i);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    assert_eq!(onsets.len(), whens.len(), "{onsets:?} vs {whens:?}");
    for (onset, when) in onsets.iter().zip(&whens) {
        // The click starts on the first frame at or after its time, and its
        // first sample is silent: heard within 1.5 frames (0.03 ms).
        let expected = when * f64::from(RATE) + latency as f64;
        assert!(
            (*onset as f64 - expected).abs() <= 1.5,
            "click at {when}: heard at frame {onset}, expected {expected}"
        );
    }
}

#[test]
fn the_heard_moment_maps_through_the_output_anchor() {
    let anchor = OutputAnchor {
        frame: 48_000,
        playback_ns: 10_020_000_000,
        callback_ns: 10_000_000_000,
        mono_ns: 7_000_000_000,
        rate: 48_000,
    };
    // Struck as the anchor frame reaches the speaker: that frame was heard,
    // and the music in it entered the mixer `latency` frames earlier.
    let at = heard_at(anchor, 7_020_000_000, 240).unwrap();
    assert!((at - (48_000.0 - 240.0) / 48_000.0).abs() < 1e-12);
    // Before the anchor's own callback (a timestamp from earlier).
    let at = heard_at(anchor, 6_990_000_000, 0).unwrap();
    assert!((at - (1.0 - 0.03)).abs() < 1e-12, "{at}");
    assert_eq!(heard_at(OutputAnchor { rate: 0, ..anchor }, 1, 0), None);
}

#[test]
fn a_moment_without_an_output_clock_or_too_old_records_now() {
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    assert_eq!(host.struck(Some(1), |h| Ok(h.strike_at())).unwrap(), None);
    let anchor = Arc::new(AnchorCell::new());
    host.attach_output_clock(anchor.clone());
    assert_eq!(
        host.struck(Some(1), |h| Ok(h.strike_at())).unwrap(),
        None,
        "never written"
    );
    anchor.write(0, 1_020_000_000, 1_000_000_000, 1_000_000_000, RATE);
    assert_eq!(host.struck(None, |h| Ok(h.strike_at())).unwrap(), None);
    assert!(host
        .struck(Some(1_020_000_000), |h| Ok(h.strike_at()))
        .unwrap()
        .is_some());
    // Two seconds before the clock started: not a moment of this music.
    assert_eq!(host.struck(Some(1), |h| Ok(h.strike_at())).unwrap(), None);
    // The stamp is scoped to the input it came with.
    assert_eq!(host.looping.as_ref().unwrap().strike, None);
}

#[test]
fn a_tempo_change_with_audio_takes_says_they_keep_their_tempo() {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let tracks = renderer.take_tracks().unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    host.attach_audio_tracks(tracks).unwrap();
    host.set_loop_tempo(120.0).unwrap();
    let notice = |host: &Host| host.audio_snapshot().unwrap().notice;
    // MIDI only: tempo changes are silent.
    host.change_loop_tempo(110.0).unwrap();
    assert_eq!(notice(&host), None);
    let data = note_core::loop_format::sanitize_audio(
        &json!({"version":3,"length":8,"quantize":[1,1],"kinds":["midi","audio"],"layers":[
            {"track":1,"span":[0,8],"notes":[],"audio":{"id":"take-1","at":0}}
        ]}),
        2,
    )
    .unwrap();
    host.loop_command(Command::Load(data.into(), String::new()))
        .unwrap();
    assert!(host
        .snapshot()
        .looper
        .unwrap()
        .document
        .as_ref()
        .as_ref()
        .unwrap()
        .layers
        .iter()
        .any(|l| l.audio.is_some()));
    // A song loading its own tempo is not a change.
    host.set_loop_tempo(96.0).unwrap();
    assert_eq!(notice(&host), None);
    // The same tempo again is not a change either.
    host.change_loop_tempo(96.0).unwrap();
    assert_eq!(notice(&host), None);
    // The player's change applies and says the audio won't follow.
    host.change_loop_tempo(132.0).unwrap();
    assert_eq!(host.looping.as_ref().unwrap().tempo, 132.0);
    assert_eq!(notice(&host).as_deref(), Some(TEMPO_NOTICE));
    // Tap tempo and the tempo control (the click controller) say so too.
    host.refuse_audio("");
    host.click_command(Click::SetTempo(100.0)).unwrap();
    assert_eq!(host.looping.as_ref().unwrap().tempo, 100.0);
    assert_eq!(notice(&host).as_deref(), Some(TEMPO_NOTICE));
}

impl Rig {
    /// Run the device and the session, without strikes, until the device
    /// clock reaches `deliver`; then the session handles an input played at
    /// `played` (its stamp, as the session's queue gives it).
    fn deliver(&mut self, played: u64, deliver: u64, f: impl FnOnce(&mut Host) -> Result<()>) {
        assert!(played <= deliver);
        loop {
            let callback = Self::ns_of_frame(self.frame as f64);
            if callback.min(self.next_pump) > deliver {
                break;
            }
            if callback <= self.next_pump {
                self.callback();
            } else {
                let now = self.next_pump;
                self.pump(now, 0);
                self.next_pump += self.rng.range(1.5e6, 2.5e6) as u64;
            }
        }
        self.host.pump((deliver - EPOCH_NS) as f64 / 1e9).unwrap();
        self.host.struck(Some(played - MONO_BEHIND_NS), f).unwrap();
    }
    /// The device clock now (ns).
    fn device_ns(&self) -> u64 {
        Self::ns_of_frame(self.frame as f64)
    }
    /// The recorded note `midi` on `track`.
    fn recorded(&self, midi: u8, track: usize) -> note_core::loop_format::LoopNote {
        let document = self.host.snapshot().looper.unwrap().document;
        let document = document.as_ref().as_ref().expect("a recorded layer");
        let mut notes = document
            .layers
            .iter()
            .filter(|l| l.track == track as f64)
            .flat_map(|l| l.notes.iter())
            .filter(|n| n.midi == f64::from(midi));
        let note = notes.next().expect("the held note was recorded").clone();
        assert!(notes.next().is_none(), "one note {midi} on track {track}");
        note
    }
}

/// A command that ends the held notes of a take (a target change, the end
/// of the take, a locate) ends them where it was played, like a key: not
/// where the session's next turn happens to find the transport.
#[derive(Clone, Copy, Debug)]
enum Ender {
    /// Arm the second track during the first take.
    ArmFirstTake,
    /// Record again: the first take finishes.
    FinishFirstTake,
    /// Stop during the first take.
    StopFirstTake,
    /// Arm the second track during an overdub.
    ArmOverdub,
    /// Locate during an overdub.
    LocateOverdub,
}
impl Ender {
    fn overdub(self) -> bool {
        matches!(self, Self::ArmOverdub | Self::LocateOverdub)
    }
    fn command(self) -> Command {
        match self {
            Self::ArmFirstTake | Self::ArmOverdub => Command::Arm(1.0),
            Self::FinishFirstTake => Command::Record,
            Self::StopFirstTake => Command::Stop(String::new()),
            Self::LocateOverdub => Command::Locate(0.0),
        }
    }
}

/// Hold a note, then end it with `ender` played `hold` seconds later and
/// handled `delay` later still: the note's length is `hold`.
fn held_note_error_ms(ender: Ender, seed: u64, hold: f64, delay: u64) -> f64 {
    let mut rig = Rig::new(512, seed, 120.0, true);
    let spb = rig.spb();
    rig.run(0.1, 0);
    rig.host.loop_command(Command::Record).unwrap();
    // One bar of count-in (2 s), then into the take.
    rig.run(2.3, 0);
    if ender.overdub() {
        // A first take of four bars (8 s at 120), then an overdub from near
        // its start.
        let at = rig.device_ns() + 3_100_000;
        rig.deliver(at, at + 1_000_000, |h| h.player_on(72, 0.7));
        let at = at + 6_900_000_000;
        rig.deliver(at, at + 1_000_000, |h| h.player_off(72));
        rig.host.loop_command(Command::Record).unwrap();
        rig.run(0.4, 0);
        rig.host.loop_command(Command::Record).unwrap();
        rig.run(0.3, 0);
    }
    let on = rig.device_ns() + 7_300_000;
    rig.deliver(on, on + 1_700_000, |h| h.player_on(60, 0.7));
    let played = on + (hold * 1e9) as u64;
    rig.deliver(played, played + delay, |h| {
        h.loop_command(ender.command()).map(|_| ())
    });
    if ender.overdub() {
        // The overdub's notes join the song when it finishes.
        rig.run(0.05, 0);
        rig.host.loop_command(Command::Stop(String::new())).unwrap();
    }
    rig.run(0.05, 0);
    let note = rig.recorded(60, 0);
    (note.duration * spb - hold) * 1000.0
}

/// A held note ends at the moment the command that ended it was played,
/// within a sample, wherever that falls between the looper's ticks and
/// however late the session handles it.
#[test]
fn a_command_that_ends_held_notes_ends_them_when_it_was_played() {
    let sample_ms = 1000.0 / f64::from(RATE);
    let mut off = Vec::new();
    for ender in [
        Ender::ArmFirstTake,
        Ender::FinishFirstTake,
        Ender::StopFirstTake,
        Ender::ArmOverdub,
        Ender::LocateOverdub,
    ] {
        for (i, (hold, delay)) in [
            (0.8137, 2_900_000),
            (0.4021, 600_000),
            (1.1113, 4_300_000),
            (0.6667, 11_000_000),
        ]
        .into_iter()
        .enumerate()
        {
            let error = held_note_error_ms(ender, 0x41_0000 + i as u64, hold, delay);
            println!("{ender:?} hold {hold} s, handled {delay} ns late: {error:+.4} ms");
            if error.abs() > sample_ms {
                off.push(format!("{ender:?} {error:+.4} ms"));
            }
        }
    }
    assert!(
        off.is_empty(),
        "held notes end off their command's moment: {off:?}"
    );
}

impl Rig {
    fn link_song(block: usize) -> Self {
        let mut rig = Rig::new(block, 23, 120.0, true);
        let doc = note_core::loop_format::sanitize(&json!({
            "version":2, "length":4, "layers":[{"track":0, "span":[0,4], "notes":[
                {"id":1,"beat":0,"midi":60,"duration":1.75,"velocity":0.7},
                {"id":2,"beat":2,"midi":67,"duration":1.75,"velocity":0.7}
            ]}]
        }), 2).unwrap();
        rig.host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
        rig.run(0.08, 0);
        rig
    }
    fn mono(&self) -> u64 {
        self.device_ns() - MONO_BEHIND_NS
    }
    fn audible_attacks(&self) -> Vec<u64> {
        let latency = self.host.port.shared.monitor_latency.load(Ordering::Acquire) as f64;
        self.host.events.iter()
            .filter(|e| e["kind"] == "loop-note-on")
            .map(|e| Self::ns_of_frame(e["when"].as_f64().unwrap() * f64::from(RATE) + latency)
                + OUTPUT_LATENCY_NS - MONO_BEHIND_NS)
            .collect()
    }
}

#[test]
fn link_launch_uses_the_speaker_clock_and_unwraps_cycles() {
    for block in [128, 512, 1024] {
        let mut rig = Rig::link_song(block);
        let minimum = rig.host.start_lead() + OUTPUT_LATENCY_NS as f64 / 1e9;
        assert!(rig.host.link_start_lead() > minimum);
        let target = rig.mono() + 6_000_000_000;
        rig.host.link_play(target).unwrap();
        assert_eq!(rig.host.snapshot().looper.unwrap().state.state, looper::Mode::Playing);
        assert!((rig.host.link_playing_beat(rig.mono()).unwrap() + 12.).abs() < 1e-7);
        rig.run(5.7, 0);
        assert!(rig.audible_attacks().is_empty(), "no early voice reservations");
        rig.run(2.55, 0);
        let attacks = rig.audible_attacks();
        assert_eq!(attacks.len(), 3);
        for (n, ns) in attacks.iter().enumerate() {
            assert!(ns.abs_diff(target + n as u64 * 1_000_000_000) < 100, "{attacks:?}");
        }
        assert!((rig.host.link_playing_beat(target + 2_125_000_000).unwrap() - 4.25).abs() < 1e-7);
        let first = rig.output.iter().position(|x| x.abs() > 1e-7).unwrap();
        let heard = Rig::ns_of_frame(first as f64) + OUTPUT_LATENCY_NS - MONO_BEHIND_NS;
        assert!(heard.abs_diff(target) < 100_000, "first output at {heard}, expected {target}");
    }
}

#[test]
fn link_cancel_and_retarget_keep_the_resume_position_and_sound_once() {
    let mut rig = Rig::link_song(256);
    rig.host.loop_command(Command::Locate(2.)).unwrap();
    rig.host.link_play(rig.mono() + 400_000_000).unwrap();
    rig.run(0.31, 0);
    assert!(rig.host.link_waiting());
    assert_eq!(rig.audible_attacks().len(), 1, "inside lookahead");
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    assert!(rig.host.link_playing_beat(rig.mono()).is_none());
    assert!(!rig.host.link_waiting());
    assert_eq!(rig.host.snapshot().looper.unwrap().position, 2.);
    rig.run(0.25, 0);
    assert!(rig.output.iter().all(|x| x.abs() < 1e-7), "a withdrawn launch sounded");
    rig.host.link_play(rig.mono() + 500_000_000).unwrap();
    rig.run(0.15, 0);
    let target = rig.mono() + 600_000_000;
    rig.host.link_play(target).unwrap();
    rig.run(0.8, 0);
    assert!(!rig.host.link_waiting());
    assert_eq!(rig.audible_attacks().len(), 2, "one withdrawn and one played");
    assert!(rig.audible_attacks()[1].abs_diff(target) < 100);
    let last = rig.host.events.iter().rev().find(|e| e["kind"] == "loop-note-on").unwrap();
    assert_eq!(last["midi"], 67.0);
    assert!((rig.host.link_playing_beat(target).unwrap() - 2.).abs() < 1e-7);
}

#[test]
fn link_tempo_change_preserves_remaining_beats_during_countdown() {
    let mut rig = Rig::link_song(256);
    rig.host.link_play(rig.mono() + 1_200_000_000).unwrap();
    rig.run(0.4, 0);
    let now = rig.mono();
    let before = rig.host.link_playing_beat(now).unwrap();
    rig.host.set_loop_tempo(60.).unwrap();
    let after = rig.host.link_playing_beat(now).unwrap();
    // Preserve the countdown at the speaker, including the output delay.
    assert!((before - after).abs() < 1e-7, "{before}, {after}");
    let target = now + (-after * 1e9).round() as u64;
    rig.run(1.2, 0);
    assert!(rig.output.iter().all(|x| x.abs() < 1e-7));
    rig.run(0.6, 0);
    assert_eq!(rig.audible_attacks().len(), 1);
    assert!(rig.audible_attacks()[0].abs_diff(target) < 100);
}

#[test]
fn link_phase_trim_is_continuous_bounded_and_never_retriggers() {
    let mut rig = Rig::link_song(512);
    rig.host.link_play(rig.mono() + 300_000_000).unwrap();
    rig.run(0.45, 0);
    for (error, speed) in [(1e20, 2.02), (-1e20, 1.98), (0., 2.), (f64::NAN, 2.)] {
        let latency = rig.host.port.shared.monitor_latency.load(Ordering::Acquire);
        let at = Rig::ns_of_frame((rig.frame + latency) as f64) + OUTPUT_LATENCY_NS - MONO_BEHIND_NS;
        let before = rig.host.link_playing_beat(at).unwrap();
        rig.host.link_adjust_phase(error);
        let after = rig.host.link_playing_beat(at).unwrap();
        let later = rig.host.link_playing_beat(at + 1_000_000_000).unwrap();
        assert!((before - after).abs() < 1e-7);
        assert!((later - after - speed).abs() < 1e-7);
        rig.run(0.1, 0);
    }
    assert_eq!(rig.bpm(), 120.0);
    assert_eq!(rig.audible_attacks().len(), 1);
    rig.host.loop_command(Command::Record).unwrap();
    rig.host.link_adjust_phase(1.);
    assert!(rig.host.link_playing_beat(rig.mono()).is_none());
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
}

#[test]
fn link_tempo_retimes_staged_drum_click_and_key_together() {
    // The kit has its own output floor as soon as it is bound. Null
    // against the same stopped kit to detect the first played sample.
    let mut rig = Rig::link_song(256);
    let mut idle = Rig::link_song(256);
    for r in [&mut rig, &mut idle] {
        r.host.drum_edit(
            note_core::drum_machine::DrumEdit::Paint {
                pattern: 0,
                voice: 0,
                steps: vec![0],
                on: true,
                velocity: None,
            },
            None,
        ).unwrap();
        r.run(0.1, 0);
    }
    let old = rig.mono() + 450_000_000;
    rig.host.link_play(old).unwrap();
    rig.run(0.355, 0);
    assert!(rig.host.link_waiting());
    assert_eq!(rig.audible_attacks().len(), 1, "downbeat is reserved");
    let now = rig.mono();
    let target = now + (old - now) * 2;
    idle.run(0.355, 0);
    for r in [&mut rig, &mut idle] {
        r.host.change_loop_tempo(60.).unwrap();
        r.run(0.28, 0);
    }
    assert_eq!(idle.output.len(), rig.output.len());
    let first = rig.output.iter().zip(&idle.output)
        .position(|(x, y)| (x - y).abs() > 1e-7).unwrap();
    let heard = Rig::ns_of_frame(first as f64) + OUTPUT_LATENCY_NS - MONO_BEHIND_NS;
    // The kit and limiter can affect the low output floor within their
    // lookahead. Bound the first change to the same half millisecond used
    // for played-note placement, and check the scheduled times separately.
    assert!(heard.abs_diff(target) < 500_000, "heard {heard}, expected {target}");
    assert!(rig.audible_attacks().last().unwrap().abs_diff(target) < 100);
    let onset = |kind: &str| rig.host.events.iter().rev()
        .find(|e| e["kind"] == kind).unwrap()["when"].as_f64().unwrap();
    let note = onset("loop-note-on");
    assert!((note - onset("loop-hit")).abs() < 1e-7);
    assert!((note - onset("click")).abs() < 1e-7);
}

#[test]
fn link_tempo_edits_while_paused_preserve_the_first_note_and_resume_point() {
    let mut rig = Rig::link_song(256);
    for start in [0., 2.] {
        if start != 0. {
            rig.host.loop_command(Command::Locate(start)).unwrap();
        }
        for bpm in [131., 137., 141., 143.000143] {
            rig.run(0.22, 0);
            rig.host.set_loop_tempo(bpm).unwrap();
            let view = rig.host.snapshot().looper.unwrap();
            assert_eq!(view.state.phase, looper::Phase::Paused);
            assert_eq!(view.position, start, "paused tempo edit at {bpm}");
        }
        let before = rig.audible_attacks().len();
        let target = rig.mono() + 350_000_000;
        rig.host.link_play(target).unwrap();
        rig.run(0.6, 0);
        let view = rig.host.snapshot().looper.unwrap();
        assert!(view.position > start + 0.3, "position {}", view.position);
        assert_eq!(rig.audible_attacks().len(), before + 1);
        assert!(rig.audible_attacks()[before].abs_diff(target) < 100);
        rig.host.loop_command(Command::Stop(String::new())).unwrap();
    }
}
