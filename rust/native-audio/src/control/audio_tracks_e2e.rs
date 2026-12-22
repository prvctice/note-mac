//! File-fed end-to-end audio-track checks through the real host, Looper,
//! renderer, recorder and loader, on a simulated device clock: a WAV of
//! clicks played "in time" with the transport is recorded through a
//! virtual input with input and output latency (and, in one case, a
//! different rate and a drifting clock), must land on the beat within
//! 1 ms, play back in sync, and persist and reload.
use super::*;
use crate::audio_input::{self, InputLease, VirtualInput, VirtualOptions, WavData};
use crate::render::{Renderer, BLOCK};
use note_core::looper::{self, Command};

const OUT_RATE: u32 = 48000;
const BPM: f64 = 200.0;
const SPB: f64 = 60.0 / BPM;
const CLICKS: usize = 16;
const OUTPUT_LATENCY_NS: u64 = 7_000_000;
/// The simulated host clock starts here (like a real mach clock).
const EPOCH_NS: u64 = 5_000_000_000;

fn clicks(rate: u32) -> WavData {
    let frames = ((CLICKS as f64 + 1.0) * SPB * f64::from(rate)) as usize;
    let mut samples = vec![0.0f32; frames];
    for k in 0..CLICKS {
        let at = (k as f64 * SPB * f64::from(rate)).round() as usize;
        for (i, s) in samples[at..at + 24].iter_mut().enumerate() {
            *s = 0.6 * (1.0 - i as f32 / 24.0);
        }
    }
    WavData {
        rate,
        channels: 1,
        frames,
        samples,
    }
}
/// Onsets: the first sample above `threshold` after a quiet stretch.
fn onsets(signal: impl Iterator<Item = f32>, threshold: f32) -> Vec<usize> {
    let mut out = Vec::new();
    let mut quiet = usize::MAX / 2;
    for (i, x) in signal.enumerate() {
        if x.abs() > threshold {
            if quiet > 2000 {
                out.push(i);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    out
}
/// A device's output and input as Core Audio describes them, in frames at
/// its `rate`, and the timestamps CPAL makes of them.
#[derive(Clone, Copy, Debug)]
struct Device {
    rate: u32,
    buffer: u64,
    output: Half,
    input: Half,
}
#[derive(Clone, Copy, Debug)]
struct Half {
    safety: u64,
    latency: u64,
    /// `kAudioStreamPropertyLatency`, which CPAL never reads.
    stream: u64,
}
impl Device {
    const fn new(rate: u32, buffer: u64, output: [u64; 3], input: [u64; 3]) -> Self {
        const fn half([safety, latency, stream]: [u64; 3]) -> Half {
            Half {
                safety,
                latency,
                stream,
            }
        }
        Self {
            rate,
            buffer,
            output: half(output),
            input: half(input),
        }
    }
    /// A MacBook Pro's speakers and microphone (read off one).
    const fn built_in(rate: u32, buffer: u64) -> Self {
        Self::new(rate, buffer, [48, 56, 639], [36, 14, 1439])
    }
    /// An interface that says all of its latency is the device's.
    const fn interface(rate: u32, buffer: u64) -> Self {
        Self::new(rate, buffer, [24, 72, 0], [24, 61, 0])
    }
    /// A device that says it has none.
    const fn no_latency(rate: u32, buffer: u64) -> Self {
        Self::new(rate, buffer, [0; 3], [0; 3])
    }
    fn ns(&self, frames: u64) -> u64 {
        (frames as f64 * 1e9 / f64::from(self.rate)).round() as u64
    }
    /// What NOTE reads from the device (`timing::latency_ns`).
    fn latency_ns(&self, half: Half) -> u64 {
        self.ns(half.latency) + self.ns(half.stream)
    }
    /// The output callback at `now_ns`: Core Audio's host time is when the
    /// first frame reaches the hardware, a buffer and the safety offset on.
    fn output_timestamp(&self, now_ns: u64) -> cpal::OutputStreamTimestamp {
        let half = self.output;
        let hardware = now_ns + self.ns(self.buffer + half.safety);
        cpal::OutputStreamTimestamp {
            callback: cpal::StreamInstant::from_nanos(hardware),
            playback: cpal::StreamInstant::from_nanos(
                hardware + self.ns(self.buffer + half.safety + half.latency),
            ),
        }
    }
    /// The input callback for frames that reached the microphone at
    /// `captured_ns`: the host time is when the hardware had them.
    fn input_timestamp(&self, captured_ns: u64) -> cpal::InputStreamTimestamp {
        let half = self.input;
        let hardware = captured_ns + self.latency_ns(half);
        cpal::InputStreamTimestamp {
            callback: cpal::StreamInstant::from_nanos(hardware),
            capture: cpal::StreamInstant::from_nanos(
                hardware.saturating_sub(self.ns(self.buffer + half.safety + half.latency)),
            ),
        }
    }
}
struct Rig {
    renderer: Renderer,
    host: Host,
    frame: u64,
    lease: Option<InputLease>,
    source: Option<VirtualInput>,
    /// The renderer's output clock, as the device attaches it (device.rs):
    /// timestamped keys record where they were heard.
    anchor: Arc<audio_input::AnchorCell>,
    /// Frames per output callback (the Buffer step) and the device's
    /// output latency, callback to speaker.
    callback: usize,
    latency_ns: u64,
    rate: u32,
    /// The device whose own timestamps reach the renderer, through the
    /// device layer (`device::timing`); None: the truth does.
    device: Option<Device>,
    /// The device clock at the last output callback.
    called_ns: u64,
    /// The output's device is gone: the worker renders without one, and
    /// without its clock (`device/output_worker.rs`).
    lost: bool,
}
impl Rig {
    /// The rig these checks use: audio takes start at once (no count-in
    /// floor), so a take's first sample is on the beat Record is pressed.
    /// `with_floor` keeps the app's floor of a bar.
    fn new(dir: &std::path::Path) -> Self {
        let rig = Self::with_floor(dir);
        rig.host
            .looping
            .as_ref()
            .unwrap()
            .core()
            .set_audio_count_in(0.0);
        rig
    }
    fn with_floor(dir: &std::path::Path) -> Self {
        Self::at_rate(dir, OUT_RATE)
    }
    fn at_rate(dir: &std::path::Path, rate: u32) -> Self {
        let (mut renderer, port) = Renderer::new(rate).unwrap();
        let tracks = renderer.take_tracks().unwrap();
        let mut host = Host::interactive(port, rate, Some(120.0)).unwrap();
        let anchor = tracks.anchor.clone();
        host.attach_output_clock(anchor.clone());
        host.attach_audio_tracks(tracks).unwrap();
        host.set_audio_directory(dir.to_path_buf()).unwrap();
        host.set_loop_tempo(BPM).unwrap();
        let sound = SoundSettings {
            reverb: 0.0,
            ..host.snapshot().sound
        };
        host.set_sound(sound).unwrap();
        Self {
            renderer,
            host,
            frame: 0,
            lease: None,
            source: None,
            anchor,
            callback: BLOCK,
            latency_ns: OUTPUT_LATENCY_NS,
            rate,
            device: None,
            called_ns: 0,
            lost: false,
        }
    }
    /// Playing through `device`: its first frame is heard a buffer, the
    /// safety offset and both of its latencies after the callback.
    fn with_device(dir: &std::path::Path, device: Device) -> Self {
        let mut rig = Self::at_rate(dir, device.rate);
        rig.host
            .looping
            .as_ref()
            .unwrap()
            .core()
            .set_audio_count_in(0.0);
        rig.callback = device.buffer as usize;
        let half = device.output;
        rig.latency_ns = device.ns(device.buffer + half.safety) + device.latency_ns(half);
        rig.device = Some(device);
        rig
    }
    /// A device running at `frames` per callback: like a real one, its
    /// output latency is a buffer plus a 2 ms safety offset.
    fn with_buffer(dir: &std::path::Path, frames: usize) -> Self {
        let mut rig = Self::new(dir);
        rig.callback = frames;
        rig.latency_ns = frames as u64 * 1_000_000_000 / u64::from(OUT_RATE) + 2_000_000;
        rig
    }
    fn host_ns(&self, frame: u64) -> u64 {
        EPOCH_NS + (frame as f64 * 1e9 / f64::from(self.rate)).round() as u64
    }
    fn step(&mut self, seconds: f64) {
        self.try_step(seconds).unwrap();
    }
    /// The simulated clock runs many times faster than real time, but the
    /// take writer is a real thread on a real clock: give it the time a
    /// device would, so a busy machine never fills the record ring (whose
    /// overflow the app reports as silence in the take). Waits while the
    /// ring is more than half full, for as long as the writer takes.
    fn keep_pace(lease: &InputLease) {
        let since = std::time::Instant::now();
        while lease.record_room() < audio_input::RECORD_BLOCKS / 2 {
            if since.elapsed() > std::time::Duration::from_secs(30) {
                panic!("the take writer drained nothing for 30 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    /// Pump (rendering) until `done`, also waiting on the worker threads (on
    /// a busy machine they take their time).
    fn until(&mut self, done: impl Fn(&Host) -> bool) {
        for _ in 0..6000 {
            if done(&self.host) {
                return;
            }
            self.step(0.02);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("timed out: {:?}", self.host.audio_snapshot());
    }
    fn event(&self, kind: &str) -> Vec<Value> {
        self.host
            .events
            .iter()
            .filter(|e| e["kind"] == kind)
            .cloned()
            .collect()
    }
}
fn take_ready(host: &Host) -> bool {
    host.audio_snapshot().is_some_and(|a| {
        a.recording.is_none() && a.takes.iter().any(|t| t.state == TakeState::Ready)
    })
}

/// What the performer hears, in renderer frames after a music frame: the
/// renderer's own published monitor latency (the truth the takes must
/// follow), checked against what the audio tracks report.
fn heard_latency(rig: &Rig) -> f64 {
    let frames = rig.host.port.shared.monitor_latency.load(Ordering::Acquire);
    let reported = rig.host.audio_snapshot().unwrap().mixer_ms;
    let truth = frames as f64 / f64::from(rig.rate);
    assert!(
        (reported / 1000.0 - truth).abs() < 1e-9,
        "the audio tracks report {reported} ms, the renderer {frames} frames"
    );
    truth
}

fn record_and_check(input_rate: u32, ppm: f64, input_latency_ms: f64) {
    record_and_check_with(input_rate, ppm, input_latency_ms, None);
}
fn record_and_check_with(input_rate: u32, ppm: f64, input_latency_ms: f64, chain: Option<&str>) {
    record_and_check_at(input_rate, ppm, input_latency_ms, chain, BLOCK);
}
/// `chain`: an attitude on track 1's instrument (a MIDI track), whose
/// latency raises the monitor latency past the instrument look-ahead.
/// `buffer`: frames per callback on both devices (a Buffer step).
fn record_and_check_at(
    input_rate: u32,
    ppm: f64,
    input_latency_ms: f64,
    chain: Option<&str>,
    buffer: usize,
) {
    let dir = std::env::temp_dir().join(format!(
        "note-audio-e2e-{}-{input_rate}-{}{}-{buffer}",
        std::process::id(),
        ppm as i64,
        chain.map(|c| format!("-{c}")).unwrap_or_default()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::with_buffer(&dir, buffer);
    rig.step(0.1);
    if let Some(chain) = chain {
        let before = rig.host.port.shared.monitor_latency.load(Ordering::Acquire);
        assert_eq!(
            before,
            note_audio_render::monitor_latency_frames(OUT_RATE),
            "no chain: the look-ahead and the guard"
        );
        rig.host.set_track_sound(0, Some(chain), None).unwrap();
        rig.step(0.3);
        let after = rig.host.port.shared.monitor_latency.load(Ordering::Acquire);
        assert!(
            after >= before + u64::from(OUT_RATE) / 500,
            "{chain} raises the monitor latency by at least 2 ms: {before} -> {after}"
        );
        println!("{chain}: monitor latency {before} -> {after} frames");
    }
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.lease = Some(rig.host.arm_audio_external(input_rate, 1).unwrap());
    let mut source = VirtualInput::new(
        clicks(input_rate),
        VirtualOptions {
            latency_ns: (input_latency_ms * 1e6) as u64,
            ppm,
            block: buffer * input_rate as usize / OUT_RATE as usize,
        },
    )
    .unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    let record = rig.event("audio-record");
    assert_eq!(record.len(), 1, "one take begins");
    assert_eq!(
        record[0]["beat"], 0.0,
        "no count-in: the take starts at beat 0"
    );
    let when = record[0]["when"].as_f64().unwrap();
    // The performer plays in time with what they hear: transport beat 0
    // reaches the speaker after the monitor latency and output latency.
    let bus = heard_latency(&rig);
    let heard =
        rig.host_ns(((when + bus) * f64::from(OUT_RATE)).round() as u64) + rig.latency_ns;
    source.cue(heard);
    rig.source = Some(source);
    let length_beats = CLICKS as f64 + 0.5;
    rig.step(length_beats * SPB);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);

    // The document holds one audio take on track 2, at beat 0.
    let document = rig.host.snapshot().looper.unwrap().document;
    let document = document.as_ref().as_ref().unwrap().clone();
    assert_eq!(document.version, 3);
    assert_eq!(document.kinds[1], TrackKind::Audio);
    let layer = document.layers.iter().find(|l| l.audio.is_some()).unwrap();
    let audio = layer.audio.clone().unwrap();
    assert_eq!(audio.at, 0.0);
    assert_eq!(layer.track, 1.0);

    // The recorded file: clicks on the beat within 1 ms (in its own clock).
    let wav = audio_input::read_wav(&take_path(&dir, &audio.id)).unwrap();
    assert_eq!(wav.rate, input_rate);
    let found = onsets(wav.samples.iter().copied(), 0.3);
    let sidecar: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{}.json", audio.id))).unwrap())
            .unwrap();
    assert_eq!(
        sidecar["gapFrames"], 0,
        "no input lost: the record ring never filled"
    );
    assert_eq!(found.len(), CLICKS, "every click recorded: {found:?}");
    let device_rate = f64::from(input_rate) / (1.0 + ppm * 1e-6);
    let mut worst = 0.0f64;
    for (k, at) in found.iter().enumerate() {
        let expected = k as f64 * SPB * device_rate;
        let error_ms = (*at as f64 - expected) / f64::from(input_rate) * 1000.0;
        worst = worst.max(error_ms.abs());
        assert!(
            error_ms.abs() <= 1.0,
            "click {k} recorded {error_ms:.3} ms off"
        );
    }
    println!("{input_rate} Hz, {ppm} ppm: recorded clicks within {worst:.3} ms");
    if input_rate == OUT_RATE && ppm == 0.0 {
        // Same rate, same clock: the playback buffer is the take, bit for bit
        // (the clip player and the track strip are checked for this too).
        let (pcm, channels, ..) = load_take(
            &take_path(&dir, &audio.id),
            &dir.join(format!("{}.json", audio.id)),
            OUT_RATE,
            true,
        )
        .unwrap();
        let pcm = pcm.unwrap();
        assert_eq!(channels, 1);
        assert!(pcm
            .iter()
            .zip(&wav.samples)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        assert_eq!(pcm.len(), wav.samples.len());
    }
    if ppm != 0.0 {
        let drift = sidecar["drift"].as_f64().unwrap();
        assert!(((drift - 1.0) * 1e6 - ppm).abs() < 5.0, "drift {drift}");
    }

    // Playback: the next loop pass plays the take on the beat (1 ms) in
    // the mix, through the track strip.
    let check_pass = |rig: &mut Rig, label: &str| {
        let seen = rig.event("audio-clip").len();
        let mut clip = None;
        for _ in 0..400 {
            rig.step(0.05);
            clip = rig.event("audio-clip")[seen..]
                .iter()
                .find(|c| c["offset"].as_f64().unwrap().abs() < 1e-9)
                .cloned();
            if clip.is_some() {
                break;
            }
        }
        let clip = clip.expect("the next pass plays the take from its start");
        let start = clip["when"].as_f64().unwrap();
        let until = clip["until"].as_f64().unwrap();
        let end_frame = (until * f64::from(OUT_RATE)) as u64 + 4800;
        if rig.frame < end_frame {
            rig.step((end_frame - rig.frame) as f64 / f64::from(OUT_RATE));
        }
        let captured = rig.host.capture.full_samples();
        let base = rig.host.capture.observed_frames() - captured.len() as u64;
        let from = (start * f64::from(OUT_RATE)) as u64 - 2400;
        let skip = (from - base) as usize;
        let found: Vec<u64> = onsets(captured[skip..].iter().map(|s| s[0]), 0.1)
            .into_iter()
            .map(|i| i as u64 + from)
            .collect();
        assert!(found.len() >= CLICKS, "{label}: clicks played {found:?}");
        let latency = heard_latency(rig);
        let mut worst = 0.0f64;
        for (k, at) in found.iter().take(CLICKS).enumerate() {
            let expected = (start + k as f64 * SPB + latency) * f64::from(OUT_RATE);
            let error_ms = (*at as f64 - expected) / f64::from(OUT_RATE) * 1000.0;
            worst = worst.max(error_ms.abs());
            assert!(
                error_ms.abs() <= 1.0,
                "{label}: click {k} played {error_ms:.3} ms off"
            );
        }
        println!("{label}: played clicks within {worst:.3} ms of the beat");
    };
    check_pass(&mut rig, "playback");

    // Persist and reload in a fresh session over the same folder.
    let stored = serde_json::to_value(&document).unwrap();
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.lease = None;
    rig.source = None;
    rig.host.arm_audio(false).unwrap();
    rig.host.stop("test-close").unwrap();
    drop(rig);
    let mut again = Rig::new(&dir);
    let clean = note_core::loop_format::sanitize_audio(&stored, 2).unwrap();
    assert_eq!(clean.layers, document.layers);
    again
        .host
        .loop_command(Command::Load(looper::Document::from(clean), String::new()))
        .unwrap();
    again.step(0.05);
    again.until(take_ready);
    again.host.loop_command(Command::Play).unwrap();
    check_pass(&mut again, "reloaded");
    // A missing take is reported, not fatal.
    std::fs::rename(take_path(&dir, &audio.id), dir.join("moved.wav")).unwrap();
    let mut missing = Rig::new(&dir);
    let clean = note_core::loop_format::sanitize_audio(&stored, 2).unwrap();
    missing
        .host
        .loop_command(Command::Load(looper::Document::from(clean), String::new()))
        .unwrap();
    missing.until(|h| {
        h.audio_snapshot()
            .is_some_and(|a| a.takes.iter().any(|t| t.state == TakeState::Missing))
    });
    missing.host.loop_command(Command::Play).unwrap();
    missing.step(0.5);
    missing.host.stop("test-close").unwrap();
    again.host.stop("test-close").unwrap();
    drop((missing, again));

    // A take the app was still recording when it died is recovered when
    // the take folder is set, and plays on the beat. Its partial file
    // holds the take up to the last header patch, then bytes that never
    // got one (cut on recovery).
    let moved = audio_input::read_wav(&dir.join("moved.wav")).unwrap();
    std::fs::remove_file(dir.join("moved.wav")).unwrap();
    let partial = dir.join(format!("{}.wav.partial", audio.id));
    let mut writer = audio_input::WavWriter::create(&partial, moved.rate, moved.channels).unwrap();
    writer.write_frames(&moved.samples).unwrap();
    writer.write_frames(&[0.9; 100]).unwrap();
    drop(writer);
    std::fs::File::options()
        .write(true)
        .open(&partial)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .unwrap();
    let mut recovered = Rig::new(&dir);
    // Published once placement has run (no start note here: in no song).
    assert!(recovered
        .host
        .audio_snapshot()
        .unwrap()
        .recovered
        .is_empty());
    assert!(!recovered.host.place_recovered_takes().unwrap());
    let s = recovered.host.audio_snapshot().unwrap();
    assert_eq!(s.recovered.len(), 1, "{s:?}");
    assert_eq!(s.recovered[0].track, None, "no start note: in no song");
    assert_eq!(s.recovered[0].id, audio.id);
    assert!(
        (s.recovered[0].seconds - moved.frames as f64 / f64::from(moved.rate)).abs() < 1e-9,
        "{s:?}"
    );
    // When it was recorded (its last write a minute ago), for the notice.
    let ago = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as f64
        - s.recovered[0].recorded_ms.expect("its time");
    assert!((59_000.0..70_000.0).contains(&ago), "recorded {ago} ms ago");
    let back = audio_input::read_wav(&take_path(&dir, &audio.id)).unwrap();
    assert_eq!(
        back.samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        moved
            .samples
            .iter()
            .map(|x| x.to_bits())
            .collect::<Vec<_>>(),
        "recovered byte-exact up to the last header patch"
    );
    let clean = note_core::loop_format::sanitize_audio(&stored, 2).unwrap();
    recovered
        .host
        .loop_command(Command::Load(looper::Document::from(clean), String::new()))
        .unwrap();
    recovered.step(0.05);
    recovered.until(take_ready);
    recovered.host.loop_command(Command::Play).unwrap();
    check_pass(&mut recovered, "recovered");
    recovered.host.stop("test-close").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_fed_take_lines_up_plays_back_and_reloads() {
    record_and_check(48000, 0.0, 12.0);
}
/// Every Buffer step (`device::BUFFER_STEPS`): the take still lands on the
/// beat within 1 ms, plays back on it, and reloads. Both devices run at the
/// step, each with a buffer of latency plus 2 ms.
#[test]
fn a_take_lines_up_at_every_buffer_step() {
    for buffer in [128, 512, 1024] {
        let input_ms = buffer as f64 / 48.0 + 2.0;
        println!("buffer {buffer}");
        record_and_check_at(48000, 0.0, input_ms, None, buffer);
    }
    // A drifting input at another rate, on the largest step.
    record_and_check_at(44100, -60.0, 25.0, None, 1024);
}
#[test]
fn a_take_at_another_rate_on_a_drifting_clock_still_lines_up() {
    record_and_check(44100, 80.0, 9.0);
}
/// Seam B: an instrument chain longer than the look-ahead holds every path
/// (the click, the instruments, the input buses) back to it, and takes are
/// placed by that live latency, so they still land on the beat.
#[test]
fn a_chain_that_raises_the_monitor_latency_still_places_takes_on_the_beat() {
    record_and_check_with(48000, 0.0, 12.0, Some("clean-studio"));
}

#[test]
fn a_track_sound_becomes_the_input_bus_chain_with_its_environment_slot() {
    let dir = std::env::temp_dir().join(format!("note-audio-sound-{}", std::process::id()));
    let mut rig = Rig::new(&dir);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.step(0.05);
    rig.host
        .set_track_sound(1, Some("warm-tube-studio"), Some("small-wood-room"))
        .unwrap();
    rig.step(0.05);
    rig.host
        .set_track_sound(1, Some("worn-cassette"), None)
        .unwrap();
    rig.step(0.05);
    rig.host.set_track_sound(1, None, None).unwrap();
    rig.step(0.05);
    let applied: Vec<&Value> = rig
        .host
        .commands
        .iter()
        .filter(|c| c["intent"]["operation"] == "input-chain")
        .collect();
    assert_eq!(applied.len(), 3);
    assert!(applied.iter().all(|c| c["status"] == "Ok"), "{applied:?}");
    // Fields are checked: an environment is not an attitude.
    assert!(rig
        .host
        .set_track_sound(1, Some("small-wood-room"), None)
        .is_err());
    assert!(rig.host.set_track_sound(1, Some("no-such"), None).is_err());
    assert_eq!(rig.host.port.shared.fault.load(Ordering::Acquire), 0);
    rig.host.stop("test-close").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- The input's lifecycle: open only while an audio track is armed or
// recording (never a real microphone here: the input is lent).
fn lifecycle_rig(name: &str) -> (Rig, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("note-audio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::new(&dir);
    rig.host.set_count_in(0).unwrap();
    rig.step(0.05);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.step(0.02);
    (rig, dir)
}
fn input(host: &Host) -> AudioTracksSnapshot {
    host.audio_snapshot().unwrap()
}
fn finish(mut rig: Rig, dir: std::path::PathBuf) {
    rig.lease = None;
    rig.source = None;
    rig.host.stop("test-close").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
/// A source that keeps the lent input fed while the rig steps.
fn feed(rig: &mut Rig) {
    let mut source = VirtualInput::new(
        clicks(OUT_RATE),
        VirtualOptions {
            latency_ns: 2_000_000,
            ppm: 0.0,
            block: 256,
        },
    )
    .unwrap();
    source.cue(rig.host_ns(rig.frame));
    rig.source = Some(source);
}

#[test]
fn the_input_closes_when_the_record_target_moves_to_a_midi_track() {
    let (mut rig, dir) = lifecycle_rig("target");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    assert!(input(&rig.host).open && input(&rig.host).armed);
    // The device stream ends (its callback returns the input) when closed.
    rig.lease = None;
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.step(0.02);
    let s = input(&rig.host);
    assert!(!s.open, "no audio target: the input is closed");
    assert!(!s.armed, "and disarmed, so it does not reopen by itself");
    // Back on the audio track: still closed until armed again.
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.step(0.02);
    assert!(!input(&rig.host).open);
    finish(rig, dir);
}

#[test]
fn the_input_closes_when_its_track_becomes_midi() {
    let (mut rig, dir) = lifecycle_rig("kind");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    rig.lease = None;
    assert!(rig.host.set_track_kind(1, TrackKind::Midi).unwrap());
    rig.step(0.02);
    let s = input(&rig.host);
    assert!(!s.open && !s.armed, "{s:?}");
    finish(rig, dir);
}

#[test]
fn arming_needs_an_audio_target_and_is_refused_with_a_notice() {
    let (mut rig, dir) = lifecycle_rig("refused-arm");
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.step(0.02);
    rig.host.arm_audio(true).unwrap();
    let s = input(&rig.host);
    assert!(!s.open && !s.armed, "{s:?}");
    assert!(s.notice.unwrap().contains("audio track"));
    finish(rig, dir);
}

#[test]
fn refused_controls_while_recording_are_notices_and_the_take_carries_on() {
    let (mut rig, dir) = lifecycle_rig("refusals");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.2);
    let take = input(&rig.host).recording.clone().expect("a take records");
    // Turning the input off or changing it now would lose the take.
    rig.host.arm_audio(false).unwrap();
    assert!(input(&rig.host)
        .notice
        .unwrap()
        .contains("Finish recording"));
    rig.host.select_audio_input(Some("other".into())).unwrap();
    rig.host.select_audio_input(Some(String::new())).unwrap();
    rig.step(0.2);
    let s = input(&rig.host);
    assert_eq!(s.recording.as_deref(), Some(take.as_str()));
    assert!(s.open && s.armed && s.selected.is_none(), "{s:?}");
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let s = input(&rig.host);
    assert!(s.notice.is_none(), "the refusal ends with the take: {s:?}");
    assert!(s.open, "the armed track keeps its input after the take");
    assert_eq!(rig.host.port.shared.fault.load(Ordering::Acquire), 0);
    finish(rig, dir);
}

#[test]
fn a_take_record_opened_closes_its_input_when_it_ends() {
    let (mut rig, dir) = lifecycle_rig("take-only");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    // As if Record had opened it: not armed.
    rig.host.audio.as_mut().unwrap().armed = false;
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.2);
    assert!(input(&rig.host).open, "open while the take records");
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let s = input(&rig.host);
    assert!(
        !s.open && !s.armed,
        "closed once the take is written: {s:?}"
    );
    finish(rig, dir);
}

/// A take the looper does not record (its operation failed
/// after the take began) is stopped at the next looper step and kept,
/// never left recording until the session ends.
#[test]
fn a_take_the_looper_does_not_record_is_stopped_and_kept() {
    let (mut rig, dir) = lifecycle_rig("orphan");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.step(0.1);
    // A take the looper never named, as when its operation failed after
    // AudioRecord returned.
    let now = rig.host.now();
    let number = rig.host.audio.as_mut().unwrap().record(1, now).unwrap();
    assert!(number >= 1.0);
    rig.step(0.2);
    assert!(input(&rig.host).recording.is_some());
    rig.host.loop_command(Command::Tick).unwrap();
    rig.until(take_ready);
    let s = input(&rig.host);
    assert!(s.recording.is_none(), "stopped: {s:?}");
    assert!(
        s.takes
            .iter()
            .any(|t| t.id == format!("take-{number}") && t.state == TakeState::Ready),
        "and kept: {s:?}"
    );
    assert!(s.notice.unwrap().contains("take so far was kept"));
    finish(rig, dir);
}

/// A take start that never reaches the recorder (its thread has gone) is
/// a notice, and it does not leave the input keeping blocks for a take
/// nobody will answer.
#[test]
fn a_take_start_the_recorder_never_gets_does_not_keep_the_input_recording() {
    let (mut rig, dir) = lifecycle_rig("begin-unsent");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.step(0.1);
    let now = rig.host.now();
    let audio = rig.host.audio.as_mut().unwrap();
    let real = std::mem::replace(&mut audio.recorder, Recorder::stopped());
    assert_eq!(audio.record(1, now).unwrap(), 0.0, "the take did not start");
    assert!(
        !audio.input.begin_pending(),
        "nobody will answer this start"
    );
    assert!(!audio.input.recording());
    assert!(audio.recording.is_none());
    audio.recorder = real;
    // A take starts normally afterwards.
    let now = rig.host.now();
    let audio = rig.host.audio.as_mut().unwrap();
    assert!(audio.record(1, now).unwrap() >= 1.0);
    rig.step(0.2);
    assert!(input(&rig.host).recording.is_some());
    rig.host.loop_command(Command::Tick).unwrap();
    rig.until(take_ready);
    finish(rig, dir);
}

/// A refusal said during take N+1 stays when take N
/// finishes late; it goes with its own take.
#[test]
fn a_late_finish_never_wipes_a_newer_refusal() {
    let (mut rig, dir) = lifecycle_rig("late-finish");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(2.2);
    // Stop take 1 and start take 2 before take 1 has finished writing.
    rig.host.loop_command(Command::Record).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    let second = rig
        .host
        .audio
        .as_ref()
        .unwrap()
        .recording
        .as_ref()
        .unwrap()
        .id
        .clone();
    rig.host.arm_audio(false).unwrap();
    assert!(input(&rig.host)
        .notice
        .unwrap()
        .contains("Finish recording"));
    // Take 1 finishes: the refusal (about take 2) stays.
    rig.until(|h| {
        h.audio_snapshot().is_some_and(|a| {
            a.takes
                .iter()
                .filter(|t| t.state != TakeState::Recording)
                .count()
                >= 1
        })
    });
    let s = input(&rig.host);
    assert!(
        s.notice
            .as_deref()
            .is_some_and(|n| n.contains("Finish recording")),
        "{s:?}"
    );
    // Take 2 ends: now it goes.
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.until(|h| {
        h.audio_snapshot().is_some_and(|a| {
            a.takes
                .iter()
                .any(|t| t.id == second && t.state == TakeState::Ready)
        })
    });
    assert!(input(&rig.host).notice.is_none(), "{:?}", input(&rig.host));
    finish(rig, dir);
}

/// A clip asked of a take still being written waits for
/// it, instead of loading a file that is not there and marking it missing.
#[test]
fn a_clip_of_a_take_still_recording_waits_for_it() {
    let (mut rig, dir) = lifecycle_rig("clip-recording");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.3);
    let id = input(&rig.host).recording.clone().expect("a take records");
    let now = rig.host.now();
    rig.host
        .audio
        .as_mut()
        .unwrap()
        .clip(1, id.clone(), now, 0.0, now + 30.0, Default::default())
        .unwrap();
    rig.step(0.3);
    let state = |h: &Host| {
        h.audio_snapshot()
            .unwrap()
            .takes
            .into_iter()
            .find(|t| t.id == id)
            .unwrap()
            .state
    };
    assert_eq!(state(&rig.host), TakeState::Recording);
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.until(take_ready);
    assert_eq!(state(&rig.host), TakeState::Ready, "never marked missing");
    finish(rig, dir);
}

#[test]
fn record_on_an_audio_track_without_an_input_is_refused_not_fatal() {
    let (mut rig, dir) = lifecycle_rig("no-input");
    // No input can open here (tests never open a real one).
    rig.host.loop_command(Command::Record).unwrap();
    rig.until(|h| input(h).error.is_some());
    rig.step(0.05);
    let s = input(&rig.host);
    assert!(!s.open && s.recording.is_none(), "{s:?}");
    assert!(s.error.is_some() || s.notice.is_some(), "{s:?}");
    let state = rig.host.snapshot().looper.unwrap().state.state;
    assert!(
        !matches!(state, looper::Mode::Recording | looper::Mode::Overdubbing),
        "Record was refused: {state:?}"
    );
    finish(rig, dir);
}

/// An input device as slow as the test likes: each opening waits, on the
/// opening thread, to be told whether it opens. Its lease arrives here.
struct SlowInput {
    asked: mpsc::Receiver<()>,
    opens: mpsc::Sender<bool>,
    leases: mpsc::Receiver<InputLease>,
}
impl SlowInput {
    fn attach(rig: &mut Rig) -> Self {
        let (ask, asked) = mpsc::channel();
        let (opens, told) = mpsc::channel();
        let (lent, leases) = mpsc::channel();
        let device = std::sync::Mutex::new((ask, told, lent));
        rig.host.audio.as_mut().unwrap().opener = Some(Arc::new(move |mut processor| {
            let device = device.lock().unwrap();
            let (ask, told, lent) = &*device;
            let _ = ask.send(());
            if !told.recv().unwrap_or(false) {
                return Err((
                    "It would not open.".into(),
                    Some(Home::Here(Box::new(processor))),
                ));
            }
            processor.attach(OUT_RATE, 1);
            let (lease, returned) = audio_input::lend(processor);
            let _ = lent.send(lease);
            Ok(OpenInput {
                stream: Stream::External,
                returned,
                name: "Slow input".into(),
                rate: OUT_RATE,
                channels: 1,
            })
        }));
        Self {
            asked,
            opens,
            leases,
        }
    }
    /// It has begun to open, and answers.
    fn answer(&self) -> InputLease {
        let wait = std::time::Duration::from_secs(5);
        self.asked.recv_timeout(wait).expect("the input is opening");
        self.opens.send(true).unwrap();
        self.leases.recv_timeout(wait).unwrap()
    }
    fn open(&self, rig: &mut Rig) {
        rig.lease = Some(self.answer());
        rig.until(|h| input(h).open);
    }
}
fn mode(rig: &Rig) -> looper::Mode {
    rig.host.snapshot().looper.unwrap().state.state
}
/// Opening an input must not hold the control thread, and the song with it,
/// for as long as the device takes.
#[test]
fn the_song_plays_on_while_the_input_opens_and_record_waits_for_it() {
    let (mut rig, dir) = lifecycle_rig("slow-open");
    // A song of keys plays on Track 1.
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    for _ in 0..4 {
        rig.host.player_on(60, 0.7).unwrap();
        rig.step(0.15);
        rig.host.player_off(60).unwrap();
        rig.step(0.15);
    }
    rig.host.loop_command(Command::Record).unwrap();
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.step(0.05);
    assert_eq!(mode(&rig), looper::Mode::Playing);
    let slow = SlowInput::attach(&mut rig);
    let before = std::time::Instant::now();
    rig.host.arm_audio(true).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    // The device has not been answered yet, so the calls returned without it:
    // the input is armed and not open. The limit leaves room for a busy machine.
    assert!(before.elapsed() < std::time::Duration::from_secs(2));
    let s = input(&rig.host);
    assert!(s.armed && !s.open && s.error.is_none(), "opening: {s:?}");
    let beat = |rig: &Rig| rig.host.playing_beat_at(rig.host.now());
    let at = beat(&rig).unwrap();
    rig.step(SPB);
    let on = (beat(&rig).unwrap() - at).rem_euclid(1.0);
    assert!(on < 0.1 || on > 0.9, "a beat later: {on}");
    assert_eq!(mode(&rig), looper::Mode::Playing);
    assert!(rig.event("audio-record").is_empty(), "no take yet");
    // It opens: the take begins by itself, once, and lands on the beat.
    rig.lease = Some(slow.answer());
    rig.until(|h| input(h).recording.is_some());
    let record = rig.event("audio-record");
    assert_eq!(record.len(), 1);
    let (start, when) = (
        record[0]["beat"].as_f64().unwrap(),
        record[0]["when"].as_f64().unwrap(),
    );
    let first = (start + 1.0).ceil();
    let mut source = VirtualInput::new(clicks(OUT_RATE), VirtualOptions::default()).unwrap();
    source.cue(rig.heard(when, first - start));
    rig.source = Some(source);
    rig.step(3.0 * SPB);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let wav = audio_input::read_wav(&take_path(&dir, "take-1")).unwrap();
    let heard = onsets(wav.samples.iter().copied(), 0.3)[0] as f64;
    let expected = (first - start) * SPB * f64::from(OUT_RATE);
    assert!((heard - expected).abs() <= 1.0, "{heard} {expected}");
    finish(rig, dir);
}
/// Whatever calls the opening off leaves no take and no open microphone,
/// and the next one opens as ever.
#[test]
fn an_input_called_off_while_it_opens_closes_and_starts_no_take() {
    let (mut rig, dir) = lifecycle_rig("called-off");
    let slow = SlowInput::attach(&mut rig);
    let calls: [fn(&mut Rig); 5] = [
        |rig| rig.host.arm_audio(false).unwrap(),
        // Record again, Stop, another song, another track.
        |rig| drop(rig.host.loop_command(Command::Record).unwrap()),
        |rig| drop(rig.host.loop_command(Command::Stop(String::new())).unwrap()),
        |rig| drop(rig.host.loop_command(Command::Clear).unwrap()),
        |rig| drop(rig.host.loop_command(Command::Arm(0.0)).unwrap()),
    ];
    for (n, call_off) in calls.into_iter().enumerate() {
        rig.host.set_track_kind(1, TrackKind::Audio).unwrap();
        rig.host.loop_command(Command::Arm(1.0)).unwrap();
        rig.step(0.02);
        if n == 0 {
            rig.host.arm_audio(true).unwrap();
        }
        rig.host.loop_command(Command::Record).unwrap();
        rig.step(0.05);
        assert!(rig.host.audio.as_ref().unwrap().opening.is_some(), "{n}");
        slow.asked
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        call_off(&mut rig);
        rig.step(0.05);
        // The device answers only now: its stream closes again.
        slow.opens.send(true).unwrap();
        drop(slow.leases.recv().unwrap());
        rig.until(|h| {
            matches!(
                h.audio.as_ref().unwrap().home,
                Some(Home::Here(_) | Home::Returning(_))
            )
        });
        let s = input(&rig.host);
        assert!(!s.open && !s.armed && s.error.is_none(), "{n}: {s:?}");
        assert!(rig.event("audio-record").is_empty(), "{n}");
        assert!(!matches!(mode(&rig), looper::Mode::Recording), "{n}");
    }
    // Off and on again before the device answers: the second one opens.
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.step(0.02);
    rig.host.arm_audio(true).unwrap();
    slow.asked
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    rig.host.arm_audio(false).unwrap();
    rig.host.arm_audio(true).unwrap();
    slow.opens.send(true).unwrap();
    drop(slow.leases.recv().unwrap());
    slow.open(&mut rig);
    // Another input that does not open: the one that worked comes back.
    rig.lease = None;
    rig.host.select_audio_input(Some("other".into())).unwrap();
    slow.asked
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    slow.opens.send(false).unwrap();
    rig.until(|h| input(h).notice.is_some());
    slow.open(&mut rig);
    let s = input(&rig.host);
    assert!(s.selected.is_none() && s.armed, "{s:?}");
    assert_eq!(s.notice.as_deref(), Some("It would not open."));
    // The session ends while one opens: nothing waits for the device.
    rig.lease = None;
    rig.host.arm_audio(false).unwrap();
    rig.host.arm_audio(true).unwrap();
    let before = std::time::Instant::now();
    // The device is never answered: returning at all shows nothing waits for it.
    finish(rig, dir);
    assert!(before.elapsed() < std::time::Duration::from_secs(5));
}
/// Arming an audio track mid-pass waits for its input too: the keys' pass
/// goes on until the take can begin.
#[test]
fn an_arm_that_begins_a_take_waits_for_the_input() {
    let (mut rig, dir) = lifecycle_rig("slow-arm");
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    let slow = SlowInput::attach(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.host.player_on(60, 0.7).unwrap();
    rig.step(0.3);
    rig.host.player_off(60).unwrap();
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.step(0.6);
    assert_eq!(rig.host.loop_armed(), 0);
    assert!(rig.event("audio-record").is_empty());
    slow.open(&mut rig);
    rig.until(|h| input(h).recording.is_some());
    assert_eq!(rig.host.loop_armed(), 1);
    feed(&mut rig);
    rig.step(0.5);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    // One take (a layer for each cycle it ran), and the key.
    assert_eq!(rig.event("audio-record").len(), 1);
    let layers = audio_layers(&rig.host);
    assert!(!layers.is_empty() && layers.iter().all(|(track, _)| *track == 1.0));
    let doc = document(&rig.host).unwrap();
    assert_eq!(doc.layers.iter().map(|l| l.notes.len()).sum::<usize>(), 1);
    finish(rig, dir);
}

#[test]
fn an_input_that_hears_only_digital_silence_says_so() {
    let (mut rig, dir) = lifecycle_rig("silence");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    let silence = [0.0f32; 480];
    for _ in 0..250 {
        let at = rig.host_ns(rig.frame);
        rig.lease.as_mut().unwrap().process(&silence, 1, at);
        rig.step(0.01);
    }
    let notice = input(&rig.host).notice.expect("silence is reported");
    assert!(notice.contains("Microphone"), "{notice}");
    let sound = [0.25f32; 480];
    let at = rig.host_ns(rig.frame);
    rig.lease.as_mut().unwrap().process(&sound, 1, at);
    rig.step(0.02);
    assert!(input(&rig.host).notice.is_none(), "sound clears it");
    finish(rig, dir);
}

// ---- Many takes in one sitting (gap 1: the 33rd take ended the session).
impl Rig {
    /// `step`, but a session error is returned instead of panicking.
    fn try_step(&mut self, seconds: f64) -> Result<()> {
        let end = self.frame + (seconds * f64::from(self.rate)) as u64;
        let mut output = vec![0.0f32; self.callback * 2];
        while self.frame < end {
            let callback = self.host_ns(self.frame);
            let stamp = match &self.device {
                Some(device) => timing::heard(
                    device.output_timestamp(callback),
                    device.latency_ns(device.output),
                    callback,
                ),
                None => (callback + self.latency_ns, callback),
            };
            self.renderer
                .output_to_device_at(&mut output, 2, (!self.lost).then_some(stamp));
            self.called_ns = callback;
            self.frame += self.callback as u64;
            let now = self.host_ns(self.frame);
            if let (Some(source), Some(lease)) = (self.source.as_mut(), self.lease.as_mut()) {
                source.pull_until(now, lease);
                Self::keep_pace(lease);
            }
            self.host.pump(self.frame as f64 / f64::from(self.rate))?;
        }
        Ok(())
    }
}

#[test]
fn forty_takes_in_one_session_never_end_it() {
    let (mut rig, dir) = lifecycle_rig("forty");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    let mut errors: Vec<String> = Vec::new();
    for n in 0..40 {
        errors.extend(
            record_takes(&mut rig, 1)
                .into_iter()
                .map(|e| format!("{n}: {e}")),
        );
        if !errors.is_empty() {
            break;
        }
    }
    assert!(errors.is_empty(), "the session failed: {errors:?}");
    let s = input(&rig.host);
    assert_eq!(s.takes.len(), 40, "{:?}", s.takes);
    assert!(s
        .takes
        .iter()
        .all(|t| t.state == TakeState::Ready && t.loaded));
    let clips = |rig: &Rig| {
        let clips = &rig.host.audio.as_ref().unwrap().clips;
        (clips.slots_in_use(), clips.loaded_bytes())
    };
    let (slots, bytes) = clips(&rig);
    assert_eq!(slots, 40);
    assert_eq!(bytes as u64, s.loaded_bytes);
    assert!(bytes > 0);
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    // Undo every take: the song no longer plays them, so their audio and
    // slots come back (the files stay on disk for redo).
    for _ in 0..40 {
        rig.host.loop_command(Command::Undo).unwrap();
        rig.try_step(0.01).unwrap();
    }
    rig.try_step(0.05).unwrap();
    assert_eq!(clips(&rig), (0, 0), "every slot and byte came back");
    assert!(input(&rig.host).takes.is_empty());
    assert!(take_path(&dir, "take-1").exists());
    // Redo brings one back: it loads again on demand.
    rig.host.loop_command(Command::Redo).unwrap();
    rig.until(|h| input(h).takes.iter().any(|t| t.loaded));
    assert_eq!(clips(&rig).0, 1);
    // Deleting (clearing the song) frees it again.
    rig.host.loop_command(Command::Clear).unwrap();
    rig.try_step(0.05).unwrap();
    assert_eq!(clips(&rig), (0, 0));
    finish(rig, dir);
}

/// Record `count` short takes, returning any session error.
fn record_takes(rig: &mut Rig, count: usize) -> Vec<String> {
    let mut errors = Vec::new();
    for n in 0..count {
        for command in [Command::Record, Command::Record] {
            if let Err(e) = rig.host.loop_command(command) {
                errors.push(format!("take {n}: {e}"));
            }
            if let Err(e) = rig.try_step(0.15) {
                errors.push(format!("take {n}: {e}"));
            }
        }
        for _ in 0..40 {
            let s = input(&rig.host);
            if s.recording.is_none() && s.takes.iter().all(|t| t.state != TakeState::Loading) {
                break;
            }
            if let Err(e) = rig.try_step(0.02) {
                errors.push(format!("take {n} settling: {e}"));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    errors
}

#[test]
fn takes_past_the_memory_budget_are_a_notice_and_alternatives_make_room() {
    let (mut rig, dir) = lifecycle_rig("budget");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    let loaded = |h: &Host| input(h).takes.iter().filter(|t| t.loaded).count();
    let errors = record_takes(&mut rig, 4);
    assert!(errors.is_empty(), "{errors:?}");
    rig.until(|h| loaded(h) == 4);
    let per_take = input(&rig.host).loaded_bytes / 4;
    // Room for five takes: the sixth and later ones the song plays cannot
    // load, which is a notice, never a session error.
    let budget = (per_take * 5 + per_take / 2) as usize;
    rig.host.audio.as_mut().unwrap().clips.set_budget(budget);
    let errors = record_takes(&mut rig, 4);
    assert!(errors.is_empty(), "{errors:?}");
    rig.until(|h| loaded(h) == 5 && input(h).takes.iter().all(|t| t.state == TakeState::Ready));
    let s = input(&rig.host);
    assert_eq!(s.takes.len(), 8);
    assert!(
        s.loaded_bytes as usize <= budget,
        "{} > {budget}",
        s.loaded_bytes
    );
    assert_eq!(s.takes.iter().filter(|t| t.loaded).count(), 5);
    assert!(s.takes.iter().all(|t| t.state == TakeState::Ready));
    assert_eq!(s.notice.as_deref(), Some(NO_ROOM));
    // Takes the song does not play (alternatives) give way, least recently
    // played first, to those it does.
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.try_step(0.05).unwrap();
    let ids: Vec<String> = s.takes.iter().map(|t| t.id.clone()).collect();
    let audio = rig.host.audio.as_mut().unwrap();
    let playing: BTreeSet<String> = ids[5..].iter().cloned().collect();
    audio.follow_document(playing.clone(), ids.iter().cloned().collect());
    rig.until(|h| {
        let s = input(h);
        s.takes.iter().filter(|t| t.loaded).count() == 5
            && s.takes.iter().all(|t| t.loaded || !playing.contains(&t.id))
    });
    let s = input(&rig.host);
    assert!(s.loaded_bytes as usize <= budget);
    let loaded: Vec<&str> = s
        .takes
        .iter()
        .filter(|t| t.loaded)
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(loaded.len(), 5, "{loaded:?}");
    assert!(s.takes.iter().all(|t| t.state == TakeState::Ready));
    finish(rig, dir);
}

#[test]
fn a_full_disk_keeps_the_take_so_far_and_the_session_carries_on() {
    let (mut rig, dir) = lifecycle_rig("full-disk");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    let partial = dir.join("take-1.wav.partial");
    crate::audio_input::wav::tests::fail_writes_after(&partial, 3 * u64::from(OUT_RATE));
    rig.host.loop_command(Command::Record).unwrap();
    rig.try_step(4.0).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    rig.try_step(0.1).unwrap();
    rig.until(take_ready);
    let s = input(&rig.host);
    let take = &s.takes[0];
    assert_eq!(take.id, "take-1");
    assert!(take.loaded && (take.seconds - 3.0).abs() < 1e-9, "{take:?}");
    // The take says it stopped early, and why; the UI words the notice.
    assert!(take.truncated, "{take:?}");
    assert!(
        take.error.as_deref().unwrap().contains("No space"),
        "{take:?}"
    );
    let wav = audio_input::read_wav(&take_path(&dir, "take-1")).unwrap();
    assert_eq!(wav.frames, 3 * OUT_RATE as usize);
    // The next take records normally.
    let errors = record_takes(&mut rig, 1);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(input(&rig.host).takes.len(), 2);
    finish(rig, dir);
}

#[test]
fn the_input_meter_holds_its_peak_and_latches_a_clip() {
    let (mut rig, dir) = lifecycle_rig("meter");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    let play = |rig: &mut Rig, level: f32| {
        let at = rig.host_ns(rig.frame);
        rig.lease.as_mut().unwrap().process(&[level; 480], 1, at);
        rig.step(0.01);
    };
    // Just under the latch: held, not clipped.
    play(&mut rig, 0.977);
    let s = input(&rig.host);
    let hold = s.holds.unwrap()[1];
    assert!((hold - 20.0 * 0.977f64.log10()).abs() < 1e-3, "{hold}");
    assert_eq!(s.clipped, [false; TRACKS]);
    // The hold stays for 1.5 s while the level falls away, then follows it.
    play(&mut rig, 0.5);
    rig.step(1.3);
    let s = input(&rig.host);
    assert!((s.holds.unwrap()[1] - hold).abs() < 1e-3, "{s:?}");
    assert!(
        s.levels.unwrap()[1] == f64::NEG_INFINITY,
        "the level fell to silence"
    );
    rig.step(0.3);
    assert_eq!(input(&rig.host).holds.unwrap()[1], f64::NEG_INFINITY);
    // -0.1 dBFS latches, and stays latched through silence.
    play(&mut rig, 0.98856);
    rig.step(2.0);
    let s = input(&rig.host);
    assert_eq!(
        s.clipped,
        std::array::from_fn(|i| i < 2),
        "both tracks listen to input 1"
    );
    rig.host.clear_audio_clip(Some(0)).unwrap();
    assert_eq!(input(&rig.host).clipped, std::array::from_fn(|i| i == 1));
    assert!(rig.host.clear_audio_clip(Some(TRACKS)).is_err());
    // A new take on the track starts with a clear latch.
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.05);
    assert!(!input(&rig.host).clipped[1]);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    rig.host.clear_audio_clip(None).unwrap();
    assert_eq!(input(&rig.host).clipped, [false; TRACKS]);
    finish(rig, dir);
}

#[test]
fn an_audio_track_records_its_chosen_input_pair_and_counts_overs() {
    let (mut rig, dir) = lifecycle_rig("pair");
    // Track 2 records inputs 3/4, mono from input 4; track 1 keeps 1/2.
    rig.host.set_audio_input_pair(1, 2).unwrap();
    rig.host
        .set_audio_input(1, Some(Source::Mono(1)), None)
        .unwrap();
    assert!(rig.host.set_audio_input_pair(TRACKS, 0).is_err());
    assert!(rig.host.set_audio_input_pair(1, 64).is_err());
    assert_eq!(input(&rig.host).input_pair, None, "closed: no pair");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 4).unwrap());
    let s = input(&rig.host);
    assert_eq!(s.input_pair, Some([2, 3]), "the record target's pair");
    assert_eq!(s.tracks[1].first_channel, 2);
    assert_eq!(s.overs, 0);
    // Four channels, each its own level: input 4 is the one track 2 hears.
    let buffer = |levels: [f32; 4]| -> Vec<f32> { (0..480).flat_map(|_| levels).collect() };
    let at = rig.host_ns(rig.frame);
    rig.lease
        .as_mut()
        .unwrap()
        .process(&buffer([0.9, 0.9, 0.1, 0.25]), 4, at);
    rig.step(0.01);
    let hold = input(&rig.host).holds.unwrap()[1];
    assert!((hold - 20.0 * 0.25f64.log10()).abs() < 1e-3, "{hold}");
    // A full-scale run on the pair is one over, and latches the clip.
    let at = rig.host_ns(rig.frame);
    rig.lease
        .as_mut()
        .unwrap()
        .process(&buffer([0.0, 0.0, 0.0, 1.0]), 4, at);
    rig.step(0.01);
    let s = input(&rig.host);
    assert_eq!(s.overs, 1);
    assert!(s.clipped[1]);
    // The target moves to track 1 (an audio track too): the open input
    // follows its pair.
    assert!(rig.host.set_track_kind(0, TrackKind::Audio).unwrap());
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.step(0.02);
    assert!(input(&rig.host).open);
    assert_eq!(input(&rig.host).input_pair, Some([0, 1]));
    finish(rig, dir);
}

// ---- Singing while playing (Command::RecordTargets): one pass records the
// keys to Track 1 (MIDI) and the input to Track 2 (audio), both where the
// player heard the beat; one undo takes both back; the input opens on the
// audio track's pair and its meter follows it; each cycle pass adds
// separate MIDI and audio takes.

/// Four input channels: clicks on input 3 (the pair 3/4 Track 2 records,
/// mono from its first channel), and the same clicks half a beat late on
/// input 1, so a take from the wrong channel lands off the beat.
fn clicks_on_input_3(rate: u32) -> WavData {
    let one = clicks(rate);
    let half = (0.5 * SPB * f64::from(rate)) as usize;
    let mut samples = vec![0.0f32; one.frames * 4];
    for i in 0..one.frames {
        samples[i * 4 + 2] = one.samples[i];
        if i >= half {
            samples[i * 4] = one.samples[i - half];
        }
    }
    WavData {
        rate,
        channels: 4,
        frames: one.frames,
        samples,
    }
}
/// A key struck on the keys (device clock ns): when it was played, and
/// when the session handles it.
struct Key {
    played: u64,
    deliver: u64,
    on: bool,
    midi: u8,
}
impl Rig {
    /// Step block by block, handing the session each key once it has
    /// arrived, timestamped as the native input host stamps it (its
    /// process-clock time, `audio_input::mono_ns`).
    fn play(&mut self, seconds: f64, keys: &mut Vec<Key>) {
        let end = self.frame + (seconds * f64::from(self.rate)) as u64;
        while self.frame < end {
            self.step(BLOCK as f64 / f64::from(self.rate));
            let now = self.host_ns(self.frame);
            let anchor = self.anchor.read().unwrap();
            while keys.first().is_some_and(|k| k.deliver <= now) {
                let key = keys.remove(0);
                let mono = i128::from(anchor.mono_ns) + i128::from(key.played)
                    - i128::from(self.called_ns);
                self.host
                    .struck(Some(mono as u64), |host| {
                        if key.on {
                            host.player_on(key.midi, 0.7)
                        } else {
                            host.player_off(key.midi)
                        }
                    })
                    .unwrap();
            }
        }
    }
    /// When beat `beat` of a take that began at renderer time `when` is
    /// heard (device clock ns): after the monitor and output latency.
    fn heard(&self, when: f64, beat: f64) -> u64 {
        let bus = heard_latency(self);
        self.host_ns(((when + beat * SPB + bus) * f64::from(self.rate)).round() as u64)
            + self.latency_ns
    }
    /// Keys struck on `beats` as they are heard, held 0.12 s, each reaching
    /// the session 1.5 ms after it is played.
    fn keys_on(&self, when: f64, beats: &[f64], first_midi: u8) -> Vec<Key> {
        let mut keys = Vec::new();
        for (i, &beat) in beats.iter().enumerate() {
            let played = self.heard(when, beat);
            let midi = first_midi + i as u8;
            for (on, at) in [(true, played), (false, played + 120_000_000)] {
                keys.push(Key {
                    played: at,
                    deliver: at + 1_500_000,
                    on,
                    midi,
                });
            }
        }
        keys.sort_by_key(|k| k.deliver);
        keys
    }
}
fn document(host: &Host) -> Option<looper::Document> {
    host.snapshot().looper.unwrap().document.as_ref().clone()
}
fn with_audio(host: &mut Host) -> Option<f64> {
    match host
        .loop_command(Command::Query(looper::Query::WithAudio))
        .unwrap()
    {
        looper::Response::OptionalNumber(track) => track,
        other => panic!("{other:?}"),
    }
}

#[test]
fn one_pass_records_the_keys_to_track_1_and_the_voice_to_track_2_on_the_beat() {
    one_pass_at(BLOCK, None, 1.0);
}
/// The keys (MIDI) and the voice (audio) still land on the beat at every
/// Buffer step: notes are placed by their timestamps, takes by capture
/// times, neither by the callback size.
#[test]
fn keys_and_voice_land_on_the_beat_at_every_buffer_step() {
    for buffer in [128, 512, 1024] {
        println!("buffer {buffer}");
        one_pass_at(buffer, None, 1.0);
    }
}
/// The keys and the voice land within a sample of where they were played on
/// real devices' own timestamps: a host time ahead of the callback (output)
/// or behind the microphone (input), and a stream latency CPAL leaves out.
#[test]
fn keys_and_voice_land_within_a_sample_on_real_device_clocks() {
    for device in [
        Device::built_in(44_100, 512),
        Device::built_in(44_100, 128),
        Device::built_in(48_000, 256),
        Device::built_in(48_000, 512),
        Device::interface(48_000, 128),
        Device::interface(44_100, 256),
        Device::no_latency(48_000, 512),
        Device::no_latency(44_100, 128),
    ] {
        println!("{device:?}");
        let sample_ms = 1000.0 / f64::from(device.rate);
        one_pass_at(device.buffer as usize, Some(device), sample_ms);
    }
}
/// Headphones with another latency taking over mid-take is not clock drift:
/// the take keeps its own speed.
#[test]
fn a_route_change_during_a_take_does_not_stretch_it() {
    let dir = std::env::temp_dir().join(format!("note-audio-route-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::with_device(&dir, Device::built_in(48_000, 256));
    rig.step(0.1);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.lease = Some(rig.host.arm_audio_external(48_000, 1).unwrap());
    let source = VirtualInput::new(clicks(48_000), VirtualOptions::default()).unwrap();
    rig.source = Some(source);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(2.0);
    // 20 ms more: thousands of ppm over this take if it counted as drift.
    rig.device.as_mut().unwrap().output.stream += 960;
    rig.step(2.0);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let sidecar: Value =
        serde_json::from_slice(&std::fs::read(sidecar_path(&dir, "take-1")).unwrap()).unwrap();
    let drift = sidecar["drift"].as_f64().unwrap();
    assert!((drift - 1.0).abs() < DRIFT_FLOOR, "drift {drift}");
    finish(rig, dir);
}
/// Headphones pulled out while singing: the take keeps everything up to
/// then, still on the beat.
#[test]
fn a_take_is_kept_when_the_output_is_lost() {
    let (mut rig, dir) = lifecycle_rig("lost");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    rig.host.loop_command(Command::Record).unwrap();
    let when = rig.event("audio-record")[0]["when"].as_f64().unwrap();
    let mut source = VirtualInput::new(clicks(OUT_RATE), VirtualOptions::default()).unwrap();
    source.cue(rig.heard(when, 0.0));
    rig.source = Some(source);
    rig.step(4.5 * SPB);
    rig.host.output_lost().unwrap();
    rig.lost = true;
    rig.step(0.5);
    rig.until(take_ready);
    let take = input(&rig.host).takes[0].clone();
    assert!(!take.truncated && take.error.is_none(), "{take:?}");
    assert!((take.seconds - 4.5 * SPB).abs() < 0.2, "{take:?}");
    let doc = document(&rig.host).expect("the take is in the song");
    let layer = doc.layers.iter().find(|l| l.audio.is_some()).unwrap();
    assert_eq!(layer.audio.as_ref().unwrap().id, "take-1");
    finish(rig, dir);
}
fn one_pass_at(callback: usize, device: Option<Device>, tolerance_ms: f64) {
    let dir = std::env::temp_dir().join(format!(
        "note-audio-targets-{}-{callback}{}",
        std::process::id(),
        device.map_or(String::new(), |d| format!("-{}-{}", d.rate, d.output.latency))
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = match device {
        Some(device) => Rig::with_device(&dir, device),
        None if callback == BLOCK => Rig::new(&dir),
        None => Rig::with_buffer(&dir, callback),
    };
    let rate = rig.rate;
    rig.host.set_count_in(0).unwrap();
    rig.step(0.1);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    // Track 2 records inputs 3/4, mono from input 3.
    rig.host.set_audio_input_pair(1, 2).unwrap();
    // Track 1 is the record target; Track 2 records alongside it.
    let armed = rig
        .host
        .loop_command(Command::RecordTargets {
            midi: Some(0.0),
            audio: Some(1.0),
        })
        .unwrap();
    assert!(matches!(armed, looper::Response::Bool(true)), "{armed:?}");
    rig.step(0.02);
    assert_eq!(rig.host.loop_armed(), 0);
    assert_eq!(with_audio(&mut rig.host), Some(1.0));

    // The input opens for the alongside audio track, on its pair, and its
    // meter reads that pair (input 3), not input 1.
    rig.lease = Some(rig.host.arm_audio_external(rate, 4).unwrap());
    rig.step(0.02);
    let s = input(&rig.host);
    assert!(s.open, "the input stays open for the alongside audio track");
    assert_eq!(s.input_pair, Some([2, 3]), "Track 2's pair");
    let buffer: Vec<f32> = (0..480).flat_map(|_| [0.9f32, 0.9, 0.1, 0.25]).collect();
    let at = rig.host_ns(rig.frame);
    rig.lease.as_mut().unwrap().process(&buffer, 4, at);
    rig.step(0.01);
    let hold = input(&rig.host).holds.unwrap()[1];
    assert!(
        (hold - 20.0 * 0.1f64.log10()).abs() < 1e-3,
        "Track 2's meter reads input 3: {hold}"
    );
    rig.step(1.6); // the hold falls away before the take

    // One pass: Record starts both at once (audio has no first note to wait for).
    let mut source = VirtualInput::new(
        clicks_on_input_3(rate),
        VirtualOptions {
            latency_ns: device.map_or(12_000_000, |d| {
                d.ns(d.input.safety) + d.latency_ns(d.input)
            }),
            ppm: 0.0,
            block: callback,
        },
    )
    .unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    let record = rig.event("audio-record");
    assert_eq!(record.len(), 1, "one audio take begins");
    assert_eq!(record[0]["track"], 1);
    assert_eq!(record[0]["beat"], 0.0);
    let when = record[0]["when"].as_f64().unwrap();
    source.cue(rig.heard(when, 0.0));
    source.stamp = device.map(|d| -> Box<dyn Fn(u64) -> u64 + Send> {
        Box::new(move |at| timing::captured(d.input_timestamp(at), d.latency_ns(d.input)))
    });
    rig.source = Some(source);
    let struck: Vec<f64> = (0..8).map(|k| f64::from(k) * 2.0).collect();
    let mut keys = rig.keys_on(when, &struck, 60);
    rig.play((CLICKS as f64 + 0.5) * SPB, &mut keys);
    assert!(keys.is_empty(), "every key reached the session");
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);

    let doc = document(&rig.host).expect("the pass made a song");
    let kinds: Vec<(f64, bool)> = doc
        .layers
        .iter()
        .map(|l| (l.track, l.audio.is_some()))
        .collect();
    assert_eq!(
        kinds,
        [(0.0, false), (1.0, true)],
        "notes on Track 1, audio on Track 2"
    );
    // The notes: one per strike, on its beat within 1 ms.
    let notes = &doc.layers[0].notes;
    assert_eq!(notes.len(), struck.len());
    let mut worst_note = 0.0f64;
    for (note, beat) in notes.iter().zip(&struck) {
        let error_ms = (note.raw.unwrap_or(note.beat) - beat) * SPB * 1000.0;
        worst_note = worst_note.max(error_ms.abs());
        assert!(
            error_ms.abs() <= tolerance_ms,
            "the note on beat {beat} is {error_ms:.3} ms off"
        );
    }
    // The take: input 3's clicks, on the beat within 1 ms.
    let clip = doc.layers[1].audio.clone().unwrap();
    assert_eq!(clip.at, 0.0);
    let wav = audio_input::read_wav(&take_path(&dir, &clip.id)).unwrap();
    assert_eq!(wav.channels, 1);
    let found = onsets(wav.samples.iter().copied(), 0.3);
    let sidecar: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{}.json", clip.id))).unwrap())
            .unwrap();
    assert_eq!(
        sidecar["gapFrames"], 0,
        "no input lost: the record ring never filled"
    );
    assert_eq!(found.len(), CLICKS, "every click recorded: {found:?}");
    let mut worst_click = 0.0f64;
    for (k, at) in found.iter().enumerate() {
        let error_ms =
            (*at as f64 - k as f64 * SPB * f64::from(rate)) / f64::from(rate) * 1000.0;
        worst_click = worst_click.max(error_ms.abs());
        assert!(
            error_ms.abs() <= tolerance_ms,
            "click {k} recorded {error_ms:.3} ms off"
        );
    }
    println!("one pass: notes within {worst_note:.3} ms, audio clicks within {worst_click:.3} ms of the beat");

    // One undo takes both back; redo brings both.
    rig.host.loop_command(Command::Undo).unwrap();
    rig.step(0.05);
    assert!(
        document(&rig.host).is_none(),
        "one undo removes the notes and the take"
    );
    rig.host.loop_command(Command::Redo).unwrap();
    rig.step(0.05);
    assert_eq!(document(&rig.host).unwrap().layers.len(), 2);

    // A cycle pass over the song: still both targets.
    assert_eq!(with_audio(&mut rig.host), Some(1.0));
    let length = doc.length;
    let cycle_s = length * SPB;
    rig.host.loop_command(Command::Locate(0.0)).unwrap();
    let seen = rig.event("audio-record").len();
    rig.host.loop_command(Command::Record).unwrap();
    let record = rig.event("audio-record");
    assert_eq!(record.len(), seen + 1, "the cycle pass records audio");
    let when = record[seen]["when"].as_f64().unwrap();
    let heard = rig.heard(when, 0.0);
    rig.source.as_mut().unwrap().cue(heard);
    let mut keys = rig.keys_on(when, &[1.0, length + 3.0], 72);
    // Two cycles, stopped half a beat before the second ends.
    rig.play(2.0 * cycle_s - 0.5 * SPB, &mut keys);
    assert!(keys.is_empty());
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let doc = document(&rig.host).unwrap();
    let midi: Vec<_> = doc.layers.iter().filter(|l| l.audio.is_none()).collect();
    assert_eq!(midi.len(), 3);
    assert!(
        midi[0].group.is_none(),
        "the original part stays independent"
    );
    let midi_group = midi[1].group.expect("MIDI cycle takes are a group");
    for (layer, (take, active, pitch)) in midi[1..]
        .iter()
        .zip([(1.0, false, 72.0), (2.0, true, 73.0)])
    {
        assert_eq!(
            (layer.group, layer.take, layer.active),
            (Some(midi_group), Some(take), Some(active))
        );
        assert_eq!(layer.notes.len(), 1);
        assert_eq!(layer.notes[0].midi, pitch);
    }
    // The first pass's take stays beneath; the cycle pass adds a take per
    // cycle, one group, the last one playing.
    let audio: Vec<_> = doc
        .layers
        .iter()
        .filter(|l| l.audio.is_some() && l.track == 1.0)
        .map(|l| (l.group, l.take, l.active))
        .collect();
    assert_eq!(audio.len(), 3, "{audio:?}");
    assert_eq!(
        audio[0],
        (None, None, None),
        "the first pass's take, as it was"
    );
    let group = audio[1].0.expect("the cycle takes are a group");
    assert_ne!(midi_group, group);
    assert_eq!(
        audio[1..],
        [
            (Some(group), Some(1.0), Some(false)),
            (Some(group), Some(2.0), Some(true))
        ]
    );

    // Arming Track 1 alone drops the alongside audio track: the input closes.
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.step(0.05);
    assert_eq!(with_audio(&mut rig.host), None);
    assert!(
        !input(&rig.host).open,
        "a MIDI record target closes the input"
    );
    finish(rig, dir);
}

// ---- Stop grace on audio cycle passes: a singer who stops on the downbeat
// keeps the take they just sang, not a sliver of the next pass.

/// A one-bar audio song on Track 2, then a cycle pass over it stopped
/// `past` beats after its second wrap. Returns the cycle pass's takes as
/// (take number, active).
fn cycle_stopped_after_the_wrap(name: &str, past: f64) -> Vec<(f64, bool)> {
    let (mut rig, dir) = lifecycle_rig(name);
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    // The song: under a bar, so one bar (4 beats, 1.2 s at 200 bpm).
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(3.0 * SPB);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let length = document(&rig.host).unwrap().length;
    assert_eq!(length, 4.0);
    // The cycle pass: two whole cycles, then stopped `past` beats into the third.
    rig.host.loop_command(Command::Locate(0.0)).unwrap();
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step((2.0 * length + past) * SPB);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let doc = document(&rig.host).unwrap();
    let audio: Vec<_> = doc
        .layers
        .iter()
        .filter(|l| l.audio.is_some() && l.track == 1.0)
        .collect();
    assert!(
        audio[0].group.is_none(),
        "the song's take stays beneath, as it was"
    );
    let takes = audio[1..]
        .iter()
        .map(|l| (l.take.unwrap(), l.active.unwrap()))
        .collect();
    finish(rig, dir);
    takes
}

#[test]
fn a_first_audio_recording_wraps_inside_the_range_set_on_an_empty_song() {
    let (mut rig, dir) = lifecycle_rig("first-cycle");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host
        .loop_command(Command::SetCycle(Some(4.0), Some(24.0)))
        .unwrap();
    rig.host.loop_command(Command::SetLoop(true)).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(23.0 * SPB);
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    let stopped_at = rig.host.snapshot().looper.unwrap().position;
    rig.until(take_ready);

    let doc = document(&rig.host).unwrap();
    assert_eq!(doc.cycle, Some([4.0, 24.0]));
    assert_eq!(doc.layers.len(), 2);
    let first = &doc.layers[0];
    let second = &doc.layers[1];
    assert!(first.audio.is_some() && second.audio.is_some());
    assert_eq!(first.span, Some([4.0, 24.0]));
    let [start, end] = second.span.unwrap();
    assert_eq!(start, 4.0);
    assert!((6.0..7.5).contains(&end), "second lap ended at {end}");
    assert!((end - stopped_at).abs() < 0.01, "end {end}, playhead {stopped_at}");
    assert!(first.group.is_some() && first.group == second.group);
    assert_eq!((first.take, first.active), (Some(1.0), Some(false)));
    assert_eq!((second.take, second.active), (Some(2.0), Some(true)));
    finish(rig, dir);
}

#[test]
fn an_audio_cycle_stopped_on_the_downbeat_keeps_the_take_just_sung() {
    // At 200 bpm the grace window is 150 ms, half a beat: a stop 0.3 beats
    // past the wrap is the singer stopping on the downbeat.
    let takes = cycle_stopped_after_the_wrap("sliver", 0.3);
    assert_eq!(
        takes,
        [(1.0, false), (2.0, true)],
        "no sliver take; the second pass plays"
    );
    // Past the window, the third pass is a take of its own and plays.
    let takes = cycle_stopped_after_the_wrap("third-pass", 1.0);
    assert_eq!(takes, [(1.0, false), (2.0, false), (3.0, true)]);
}

// ---- The count-in floor: an audio take always counts in at least a bar,
// with the count-in setting off, and its file still lands on the beat.

#[test]
fn an_audio_take_counts_in_a_bar_with_the_count_in_off_and_lands_on_the_beat() {
    let dir = std::env::temp_dir().join(format!("note-audio-floor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::with_floor(&dir);
    rig.host.set_count_in(0).unwrap();
    rig.step(0.05);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    rig.step(0.02);
    rig.host.loop_command(Command::Record).unwrap();
    let counting = rig
        .host
        .loop_command(Command::Query(looper::Query::CountIn))
        .unwrap();
    assert!(
        matches!(counting, looper::Response::Bool(true)),
        "a bar's count-in: {counting:?}"
    );
    let record = rig.event("audio-record");
    assert_eq!(record.len(), 1);
    let beat = record[0]["beat"].as_f64().unwrap();
    assert!(
        beat <= -4.0 + 1e-9,
        "the file starts with the count-in: {beat}"
    );
    // Clicks on the song's beats, heard from where the file starts.
    let when = record[0]["when"].as_f64().unwrap();
    let mut source = VirtualInput::new(
        clicks(OUT_RATE),
        VirtualOptions {
            latency_ns: 2_000_000,
            ppm: 0.0,
            block: 256,
        },
    )
    .unwrap();
    let bus = heard_latency(&rig);
    let beat0 = rig.host_ns(((when + -beat * SPB + bus) * f64::from(OUT_RATE)).round() as u64)
        + rig.latency_ns;
    source.cue(beat0);
    rig.source = Some(source);
    rig.step((-beat + 8.5) * SPB);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    let doc = document(&rig.host).unwrap();
    let clip = doc.layers[0].audio.clone().unwrap();
    assert!(
        (clip.at - beat).abs() < 1e-9,
        "the take sits where its file began"
    );
    assert_eq!(doc.layers[0].span.unwrap()[0], 0.0, "it sounds from bar 1");
    let wav = audio_input::read_wav(&take_path(&dir, &clip.id)).unwrap();
    let found = onsets(wav.samples.iter().copied(), 0.3);
    assert!(!found.is_empty());
    let first = found[0] as f64 / f64::from(OUT_RATE);
    let error_ms = (first - -beat * SPB) * 1000.0;
    assert!(
        error_ms.abs() <= 1.0,
        "beat 0's click is {error_ms:.3} ms off"
    );
    finish(rig, dir);
}

// ---- A take the app was still recording when it closed goes back into
// the song that recorded it, where it began.

/// Record on Track 2 until the take's file holds at least a second, then
/// copy what a crash would leave (the partial and its start note) into a
/// fresh folder, as if NOTE had died there. Returns the take's id and the
/// beat of its first sample.
fn crashed_take(rig: &mut Rig, from: &std::path::Path, to: &std::path::Path) -> (String, f64) {
    rig.host.loop_command(Command::Record).unwrap();
    let record = rig.event("audio-record");
    let beat = record.last().unwrap()["beat"].as_f64().unwrap();
    let id = input(&rig.host).recording.expect("a take records");
    let partial = from.join(format!("{id}.wav.partial"));
    let enough = OUT_RATE * 4;
    for _ in 0..400 {
        rig.step(0.05);
        let declared = std::fs::read(&partial)
            .ok()
            .filter(|b| b.len() >= 56)
            .map_or(0, |b| u32::from_le_bytes(b[52..56].try_into().unwrap()));
        if declared >= enough {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::fs::create_dir_all(to).unwrap();
    let left = to.join(format!("{id}.wav.partial"));
    std::fs::copy(&partial, &left).unwrap();
    std::fs::copy(
        from.join(format!("{id}.start.json")),
        to.join(format!("{id}.start.json")),
    )
    .unwrap();
    std::fs::File::options()
        .write(true)
        .open(&left)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .unwrap();
    (id, beat)
}

#[test]
fn a_take_cut_off_by_a_crash_goes_back_into_its_song_where_it_began() {
    let (mut rig, dir) = lifecycle_rig("crash-first");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    let after = dir.with_extension("after");
    let _ = std::fs::remove_dir_all(&after);
    let (id, beat) = crashed_take(&mut rig, &dir, &after);
    finish(rig, dir);

    // The next launch: the song (empty: its first take never ended) opens,
    // then the recovered take is put back on Track 2 from its first sample.
    let mut next = Rig::new(&after);
    assert!(
        next.host.place_recovered_takes().unwrap(),
        "the song changed"
    );
    let s = input(&next.host);
    assert_eq!(s.recovered.len(), 1, "{s:?}");
    assert_eq!(s.recovered[0].track, Some(1), "back on Track 2");
    let doc = document(&next.host).expect("the song has the take");
    assert_eq!(doc.kinds[1], TrackKind::Audio);
    let layer = &doc.layers[0];
    assert_eq!(layer.track, 1.0);
    let clip = layer.audio.clone().unwrap();
    assert_eq!(clip.id, id);
    assert!(
        (clip.at - beat).abs() < 1e-9,
        "where it began: {} vs {beat}",
        clip.at
    );
    let [start, end] = layer.span.unwrap();
    let beats = s.recovered[0].seconds / SPB;
    assert!(
        start == beat.max(0.0) && (end - (beat + beats)).abs() < 1e-6,
        "{:?}",
        layer.span
    );
    assert!(
        doc.length >= end && doc.length % 4.0 == 0.0,
        "whole bars: {}",
        doc.length
    );
    // It plays, and placement runs once.
    next.until(take_ready);
    assert!(!next.host.place_recovered_takes().unwrap());
    assert!(
        !after.join(format!("{id}.start.json")).exists(),
        "its start note is done with"
    );
    next.host.stop("test-close").unwrap();
    let _ = std::fs::remove_dir_all(&after);
}

#[test]
fn a_recovered_take_stays_in_the_audio_folder_when_its_track_holds_notes() {
    // A song whose Track 2 holds notes cannot take audio: the take stays in
    // the audio folder (the notice says so).
    let (mut rig, dir) = lifecycle_rig("crash-notes");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    let after = dir.with_extension("after");
    let _ = std::fs::remove_dir_all(&after);
    let (id, _) = crashed_take(&mut rig, &dir, &after);
    finish(rig, dir);
    let mut next = Rig::new(&after);
    let song = serde_json::json!({"version":2,"length":4,"layers":[{"track":1,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]});
    let clean = note_core::loop_format::sanitize_audio(&song, 2).unwrap();
    next.host
        .loop_command(Command::Load(looper::Document::from(clean), String::new()))
        .unwrap();
    next.step(0.05);
    assert!(!next.host.place_recovered_takes().unwrap());
    let s = input(&next.host);
    assert_eq!(
        (s.recovered[0].id.as_str(), s.recovered[0].track),
        (id.as_str(), None)
    );
    assert_eq!(
        document(&next.host).unwrap().layers.len(),
        1,
        "the song as it was"
    );
    next.host.stop("test-close").unwrap();
    let _ = std::fs::remove_dir_all(&after);
}

#[test]
fn a_relaunch_moments_after_a_crash_recovers_the_take_in_that_same_launch() {
    let (mut rig, dir) = lifecycle_rig("crash-soon");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    let after = dir.with_extension("after");
    let _ = std::fs::remove_dir_all(&after);
    let (id, _) = crashed_take(&mut rig, &dir, &after);
    finish(rig, dir);
    // Written a moment ago: the first pass leaves it alone.
    let left = after.join(format!("{id}.wav.partial"));
    std::fs::File::options()
        .write(true)
        .open(&left)
        .unwrap()
        .set_modified(std::time::SystemTime::now())
        .unwrap();
    let mut next = Rig::new(&after);
    assert!(!next.host.place_recovered_takes().unwrap());
    assert!(left.exists() && input(&next.host).recovered.is_empty());
    // A few seconds on (the second pass is due, the partial is quiet).
    std::fs::File::options()
        .write(true)
        .open(&left)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(10))
        .unwrap();
    next.host.audio.as_mut().unwrap().late_recovery =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(10));
    assert!(next.host.place_recovered_takes().unwrap());
    let s = input(&next.host);
    assert_eq!(
        (s.recovered[0].id.as_str(), s.recovered[0].track),
        (id.as_str(), Some(1))
    );
    next.host.stop("test-close").unwrap();
    let _ = std::fs::remove_dir_all(&after);
}

// ---- A new take while the last one is still being written (rec/fixes2):
// the recorder holds a take until its stop time has been captured, tens of
// ms after the press. A take begun in that window (Arm on another audio
// track, Arm out of a two-target pass, Stop then Record) still records,
// and a take that cannot start never becomes a layer.

/// Every take finished writing and loading.
fn takes_settled(host: &Host) -> bool {
    host.audio_snapshot().is_some_and(|a| {
        a.recording.is_none()
            && !a.takes.is_empty()
            && a.takes
                .iter()
                .all(|t| !matches!(t.state, TakeState::Recording | TakeState::Loading))
    })
}
/// The audio layers of the song: (track, take id).
fn audio_layers(host: &Host) -> Vec<(f64, String)> {
    document(host)
        .map(|d| {
            d.layers
                .iter()
                .filter_map(|l| l.audio.as_ref().map(|a| (l.track, a.id.clone())))
                .collect()
        })
        .unwrap_or_default()
}
/// Both takes recorded and are playable, each holding the input's clicks.
fn assert_two_good_takes(rig: &Rig, dir: &std::path::Path) {
    let s = input(&rig.host);
    let states: Vec<(String, TakeState, f64)> = s
        .takes
        .iter()
        .map(|t| (t.id.clone(), t.state, t.seconds))
        .collect();
    assert_eq!(s.takes.len(), 2, "{states:?}");
    assert!(
        s.takes
            .iter()
            .all(|t| t.state == TakeState::Ready && t.seconds > 0.5),
        "no take is missing: {states:?} ({:?})",
        s.notice
    );
    assert!(
        !s.notice
            .as_deref()
            .is_some_and(|n| n.contains("could not be recorded")),
        "{:?}",
        s.notice
    );
    for id in ["take-1", "take-2"] {
        let wav = audio_input::read_wav(&take_path(dir, id)).unwrap();
        assert!(
            !onsets(wav.samples.iter().copied(), 0.3).is_empty(),
            "{id} holds the input's clicks"
        );
    }
}

#[test]
fn arming_another_audio_track_mid_take_keeps_both_takes() {
    let (mut rig, dir) = lifecycle_rig("rearm-track");
    assert!(rig.host.set_track_kind(0, TrackKind::Audio).unwrap());
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    // Recording Track 2, then Arm on Track 1: the take moves there.
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(2.0);
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.step(1.5);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(takes_settled);
    assert_two_good_takes(&rig, &dir);
    let layers = audio_layers(&rig.host);
    assert!(layers.contains(&(1.0, "take-1".into())), "{layers:?}");
    assert!(layers.contains(&(0.0, "take-2".into())), "{layers:?}");
    assert!(
        layers
            .iter()
            .all(|(track, id)| (*track == 1.0) == (id == "take-1")),
        "{layers:?}"
    );
    assert_eq!(rig.host.port.shared.fault.load(Ordering::Acquire), 0);
    finish(rig, dir);
}

#[test]
fn rearming_the_audio_track_of_a_two_target_pass_keeps_both_takes() {
    let dir = std::env::temp_dir().join(format!("note-audio-rearm-pair-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::new(&dir);
    rig.host.set_count_in(0).unwrap();
    rig.step(0.05);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    let armed = rig
        .host
        .loop_command(Command::RecordTargets {
            midi: Some(0.0),
            audio: Some(1.0),
        })
        .unwrap();
    assert!(matches!(armed, looper::Response::Bool(true)), "{armed:?}");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(2.0);
    // Arm on Track 2 alone, out of the two-target pass: its voice records on.
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.step(1.5);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(takes_settled);
    assert_two_good_takes(&rig, &dir);
    let layers = audio_layers(&rig.host);
    assert!(layers.contains(&(1.0, "take-1".into())), "{layers:?}");
    assert!(layers.contains(&(1.0, "take-2".into())), "{layers:?}");
    finish(rig, dir);
}

#[test]
fn record_right_after_stop_records_a_second_take() {
    let (mut rig, dir) = lifecycle_rig("stop-record");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(2.0);
    // Stop, then Record again at once: the first take is still being
    // written when the second begins.
    rig.host.loop_command(Command::Record).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(1.5);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.1);
    rig.until(takes_settled);
    assert_two_good_takes(&rig, &dir);
    let layers = audio_layers(&rig.host);
    assert!(layers.iter().any(|(_, id)| id == "take-2"), "{layers:?}");
    finish(rig, dir);
}

#[test]
fn a_take_an_arm_starts_without_an_input_is_a_notice_and_no_layer() {
    let dir = std::env::temp_dir().join(format!("note-audio-arm-no-input-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::new(&dir);
    rig.host.set_count_in(0).unwrap();
    rig.step(0.05);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    // Keys on Track 1 make the first pass.
    rig.host.loop_command(Command::Record).unwrap();
    for midi in [60u8, 64, 67] {
        rig.host.player_on(midi, 0.7).unwrap();
        rig.step(0.3);
        rig.host.player_off(midi).unwrap();
        rig.step(0.3);
    }
    // Arm on the audio track: its take cannot start (no input opens in
    // tests). A notice, never the end of the session.
    rig.host
        .loop_command(Command::Arm(1.0))
        .expect("a take that cannot start never ends the session");
    rig.until(|h| h.loop_armed() == 1);
    rig.try_step(0.5).unwrap();
    let s = input(&rig.host);
    assert!(s.recording.is_none() && s.takes.is_empty(), "{s:?}");
    assert!(s.notice.is_some() || s.error.is_some(), "{s:?}");
    assert!(
        audio_layers(&rig.host).is_empty(),
        "no layer for a take that never started"
    );
    rig.host.loop_command(Command::Record).unwrap();
    rig.try_step(0.1).unwrap();
    assert!(audio_layers(&rig.host).is_empty());
    assert!(
        document(&rig.host).is_some_and(|d| !d.layers.is_empty()),
        "the keys are kept"
    );
    finish(rig, dir);
}

#[test]
fn a_take_an_arm_starts_on_a_full_disk_is_refused_as_record_is() {
    let (mut rig, dir) = lifecycle_rig("arm-full-disk");
    assert!(rig.host.set_track_kind(0, TrackKind::Audio).unwrap());
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(2.0);
    // The disk fills; Arm moves the take to Track 1. Record would be
    // refused now, and so is the take the Arm begins.
    rig.host.audio.as_mut().unwrap().disk_free = Some(0);
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.try_step(1.0).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    rig.try_step(0.1).unwrap();
    rig.until(takes_settled);
    let s = input(&rig.host);
    let ids: Vec<&str> = s.takes.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["take-1"], "{:?}", s.takes);
    assert!(
        s.notice.as_deref().is_some_and(|n| n.contains("too full")),
        "the notice stays after the earlier take is written: {:?}",
        s.notice
    );
    let layers = audio_layers(&rig.host);
    assert!(
        !layers.is_empty()
            && layers
                .iter()
                .all(|(track, id)| *track == 1.0 && id == "take-1"),
        "{layers:?}"
    );
    finish(rig, dir);
}

// ---- Meters per pair (rec/fixes2): the input captures one pair, the
// record target's. A track that records another pair shows no level (the
// wire's null) rather than the target's, and its clip latch and hold stay
// as they were.
#[test]
fn a_track_on_another_input_pair_shows_no_level_and_latches_no_clip() {
    let (mut rig, dir) = lifecycle_rig("other-pair");
    // Track 1 records inputs 3/4; Track 2, the target, inputs 1/2.
    assert!(rig.host.set_track_kind(0, TrackKind::Audio).unwrap());
    rig.host.set_audio_input_pair(0, 2).unwrap();
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 4).unwrap());
    assert_eq!(input(&rig.host).input_pair, Some([0, 1]));
    let play = |rig: &mut Rig, levels: [f32; 4]| {
        let buffer: Vec<f32> = (0..480).flat_map(|_| levels).collect();
        let at = rig.host_ns(rig.frame);
        rig.lease.as_mut().unwrap().process(&buffer, 4, at);
        rig.step(0.01);
    };
    play(&mut rig, [1.0, 1.0, 0.25, 0.25]);
    let s = input(&rig.host);
    let (levels, holds) = (s.levels.unwrap(), s.holds.unwrap());
    assert!(
        levels[1].is_finite() && holds[1].abs() < 1e-3 && s.clipped[1],
        "the target hears its pair: {s:?}"
    );
    assert_eq!(
        levels[0],
        f64::NEG_INFINITY,
        "Track 1's pair is not open: no level"
    );
    assert_eq!(holds[0], f64::NEG_INFINITY, "and no hold");
    assert!(!s.clipped[0], "nor a clip it never heard");
    // The target moves to Track 1: its meter reads inputs 3/4, Track 2's
    // goes quiet, and Track 2 keeps the clip it heard.
    rig.host.loop_command(Command::Arm(0.0)).unwrap();
    rig.step(0.02);
    assert_eq!(input(&rig.host).input_pair, Some([2, 3]));
    play(&mut rig, [1.0, 1.0, 0.25, 0.25]);
    let s = input(&rig.host);
    let (levels, holds) = (s.levels.unwrap(), s.holds.unwrap());
    assert!((holds[0] - 20.0 * 0.25f64.log10()).abs() < 1e-3, "{s:?}");
    assert!(levels[0].is_finite());
    assert_eq!(
        (levels[1], holds[1]),
        (f64::NEG_INFINITY, f64::NEG_INFINITY)
    );
    assert_eq!(s.clipped, std::array::from_fn(|i| i == 1));
    finish(rig, dir);
}

// ---- Input gain: before the take and the monitor, metered after.

#[test]
fn the_input_meter_reads_after_the_gain_and_tells_the_two_clips_apart() {
    let (mut rig, dir) = lifecycle_rig("gain-meter");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    let play = |rig: &mut Rig, level: f32| {
        let at = rig.host_ns(rig.frame);
        rig.lease.as_mut().unwrap().process(&[level; 480], 1, at);
        rig.step(0.01);
    };
    // Out of range, or no such track: refused, nothing changes.
    assert!(rig.host.set_audio_gain(1, 24.5).is_err());
    assert!(rig.host.set_audio_gain(1, f64::NAN).is_err());
    assert!(rig.host.set_audio_gain(TRACKS, 0.0).is_err());
    assert_eq!(input(&rig.host).tracks[1].gain_db, 0.0);
    // +6 dB: the meter reads 6 dB over the input.
    rig.host.set_audio_gain(1, 6.0).unwrap();
    assert_eq!(input(&rig.host).tracks[1].gain_db, 6.0);
    play(&mut rig, 0.4);
    let s = input(&rig.host);
    let hold = s.holds.unwrap()[1];
    assert!((hold - (20.0 * 0.4f64.log10() + 6.0)).abs() < 1e-3, "{hold}");
    assert_eq!(s.clipped[1], false);
    // The gained signal over full scale: clipped, not at the converter.
    play(&mut rig, 0.6);
    let s = input(&rig.host);
    assert!(s.clipped[1], "0.6 at +6 dB is over full scale");
    assert!(!s.input_clipped[1], "the input itself was not at full scale");
    rig.host.clear_audio_clip(Some(1)).unwrap();
    // The device's own full scale, gained down to -12 dB: still a clip, and
    // the converter's (no gain here can undo it).
    rig.host.set_audio_gain(1, -12.0).unwrap();
    rig.step(1.6); // the hold falls away
    play(&mut rig, 1.0);
    let s = input(&rig.host);
    let hold = s.holds.unwrap()[1];
    assert!((hold + 12.0).abs() < 1e-3, "the meter reads after the gain: {hold}");
    assert!(s.clipped[1] && s.input_clipped[1], "{s:?}");
    // Track 1 (no gain) hears the same input at full scale.
    assert!(s.clipped[0] && s.input_clipped[0]);
    rig.host.clear_audio_clip(None).unwrap();
    let s = input(&rig.host);
    assert_eq!((s.clipped, s.input_clipped), ([false; TRACKS], [false; TRACKS]));
    finish(rig, dir);
}

/// D4: a track's input gain has one owner. A track that leaves the song
/// goes back to 0 dB in what it records and monitors, not only in what is
/// shown; a track whose settings move to another place takes its gain to
/// the processor too. Before, only the shown `gain_db` changed: the new
/// track recorded 12 dB hotter than it said.
#[test]
fn a_removed_or_moved_tracks_input_gain_is_what_it_records_at() {
    let (mut rig, dir) = lifecycle_rig("gain-owner");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    let hold_after = |rig: &mut Rig, track: usize| {
        rig.step(1.6); // the hold falls away
        let at = rig.host_ns(rig.frame);
        rig.lease.as_mut().unwrap().process(&[0.25; 480], 1, at);
        rig.step(0.01);
        input(&rig.host).holds.unwrap()[track] - 20.0 * 0.25f64.log10()
    };
    rig.host.set_audio_gain(1, 12.0).unwrap();
    assert!((hold_after(&mut rig, 1) - 12.0).abs() < 1e-3);
    // Track 1 leaves the song (loop_host's RemoveTrack path).
    rig.host.audio.as_mut().unwrap().forget_track(1);
    assert_eq!(input(&rig.host).tracks[1].gain_db, 0.0);
    let gained = hold_after(&mut rig, 1);
    assert!(gained.abs() < 1e-3, "a new track records at the 0 dB it shows, not {gained} dB");
    // A track's settings move to place 0 (a track removed before it).
    let moved = TrackAudio { gain_db: -6.0, ..input(&rig.host).tracks[0] };
    rig.host.audio.as_mut().unwrap().set_track_settings(0, moved);
    assert_eq!(input(&rig.host).tracks[0].gain_db, -6.0);
    let gained = hold_after(&mut rig, 0);
    assert!((gained + 6.0).abs() < 1e-3, "the moved gain is the processor's: {gained} dB");
    finish(rig, dir);
}

/// A steady 1 kHz sine at `amplitude`, `seconds` long.
fn steady(rate: u32, amplitude: f32, seconds: f64) -> WavData {
    let frames = (seconds * f64::from(rate)) as usize;
    let samples = (0..frames)
        .map(|i| amplitude * (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin())
        .collect();
    WavData {
        rate,
        channels: 1,
        frames,
        samples,
    }
}

#[test]
fn a_take_at_plus_twelve_db_is_twelve_db_hotter_and_keeps_its_overs() {
    let (mut rig, dir) = lifecycle_rig("gain-take");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    let mut source = VirtualInput::new(
        steady(OUT_RATE, 0.2, 30.0),
        VirtualOptions {
            latency_ns: 2_000_000,
            ppm: 0.0,
            block: 256,
        },
    )
    .unwrap();
    source.cue(rig.host_ns(rig.frame));
    rig.source = Some(source);
    rig.step(0.1);
    let take = |rig: &mut Rig, db: f64| -> Vec<f32> {
        rig.host.set_audio_gain(1, db).unwrap();
        let before: BTreeSet<String> = input(&rig.host).takes.iter().map(|t| t.id.clone()).collect();
        rig.host.loop_command(Command::Record).unwrap();
        rig.step(0.8);
        rig.host.loop_command(Command::Record).unwrap();
        rig.step(0.1);
        rig.until(take_ready);
        rig.until(|h| h.audio_snapshot().unwrap().takes.iter().all(|t| t.state == TakeState::Ready));
        let id = input(&rig.host)
            .takes
            .iter()
            .map(|t| t.id.clone())
            .find(|id| !before.contains(id))
            .expect("a new take");
        audio_input::read_wav(&take_path(&dir, &id)).unwrap().samples
    };
    let rms = |s: &[f32]| {
        let middle = &s[s.len() / 4..s.len() * 3 / 4];
        (middle.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / middle.len() as f64).sqrt()
    };
    let plain = take(&mut rig, 0.0);
    let hot = take(&mut rig, 12.0);
    let louder = 20.0 * (rms(&hot) / rms(&plain)).log10();
    assert!((louder - 12.0).abs() < 0.01, "+12 dB made the take {louder:.3} dB louder");
    let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!((peak(&plain) - 0.2).abs() < 1e-3, "{}", peak(&plain));
    // Over full scale: a float take keeps the sample as it is (no clip at
    // 1.0), and the clip latch lit, not at the converter.
    let over = take(&mut rig, 24.0);
    let expected = 0.2 * audio_input::gain::linear(24.0);
    assert!((peak(&over) - expected).abs() < 0.01, "{} vs {expected}", peak(&over));
    let s = input(&rig.host);
    assert!(s.clipped[1] && !s.input_clipped[1], "{s:?}");
    finish(rig, dir);
}

/// A restart: what the page keeps (src/desktop/input-choice.ts: pair, side,
/// gain, trim) is asked of a fresh session in one AudioInput per track and
/// an AudioOffset, and the fresh session takes it before any input opens.
/// Monitor is never asked for: a fresh session starts with it off, whatever
/// the last one had.
#[test]
fn a_restart_takes_the_kept_input_setup_and_starts_with_monitor_off() {
    let dir = std::env::temp_dir().join(format!("note-audio-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut first = Rig::new(&dir);
    assert!(first.host.set_track_kind(1, TrackKind::Audio).unwrap());
    first.host.set_audio_input_pair(1, 2).unwrap();
    first.host.set_audio_input(1, Some(Source::Stereo), Some(true)).unwrap();
    first.host.set_audio_gain(1, 7.5).unwrap();
    first.host.set_audio_offset(-3.0).unwrap();
    let kept = input(&first.host);
    assert!(kept.tracks[1].monitor, "monitoring in the first session");
    first.host.stop("test-close").unwrap();
    drop(first);

    let mut again = Rig::new(&dir);
    let fresh = input(&again.host);
    assert_eq!(fresh.tracks[1], TrackAudio::default(), "a fresh session starts from the defaults");
    assert!(!fresh.tracks[1].monitor, "Monitor starts off");
    assert_eq!(fresh.offset_ms, 0.0);
    // What the page asks for at launch (no monitor field).
    again.host.set_audio_input_pair(1, kept.tracks[1].first_channel).unwrap();
    again.host.set_audio_input(1, Some(kept.tracks[1].source), None).unwrap();
    again.host.set_audio_gain(1, kept.tracks[1].gain_db).unwrap();
    again.host.set_audio_offset(kept.offset_ms).unwrap();
    again.step(0.02);
    let restored = input(&again.host);
    assert_eq!(restored.tracks[1].first_channel, 2);
    assert_eq!(restored.tracks[1].source, Source::Stereo);
    assert_eq!(restored.tracks[1].gain_db, 7.5);
    assert_eq!(restored.offset_ms, -3.0);
    assert!(!restored.tracks[1].monitor, "still off: only a press turns it on");
    assert_eq!(again.host.audio.as_ref().unwrap().input.gain.get(1), audio_input::gain::linear(7.5), "the gain is live, not only published");
    // An open input on a two-input device: the kept pair 3/4 is past its
    // inputs, and the engine plays inputs 1/2 instead (the page does not
    // ask for it then; the engine never fails on it either).
    again.host.loop_command(Command::Arm(1.0)).unwrap();
    again.lease = Some(again.host.arm_audio_external(OUT_RATE, 2).unwrap());
    again.step(0.02);
    assert_eq!(input(&again.host).input_pair, Some([0, 1]));
    finish(again, dir);
}

#[test]
fn crash_recovery_preserves_saved_racks_and_volume() {
    let mut broken = Vec::new();
    for version in [7u8, 8] {
        let (mut rig, dir) = lifecycle_rig(&format!("audit-crash-v{version}"));
        rig.host
            .set_recording_song_source(|| Some("song-a".into()))
            .unwrap();
        rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
        feed(&mut rig);
        let after = dir.with_extension("after");
        let _ = std::fs::remove_dir_all(&after);
        let (id, _) = crashed_take(&mut rig, &dir, &after);
        finish(rig, dir);
        let mut next = Rig::new(&after);
        next.host
            .set_recording_song_source(|| Some("song-a".into()))
            .unwrap();
        let unit = note_instrument::rack::new_unit("phaser", std::iter::empty()).unwrap();
        let mut song = serde_json::json!({"version":version,"length":8,"kinds":["midi","audio"],
            "layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}],
            "racks":{"tracks":[{"units":[{"type":unit.kind,"id":unit.id,"values":unit.values,"options":unit.options}]},null]}});
        if version == 8 {
            song["racks"]["volume"] = serde_json::json!({"master":[[0,0],[4,1]]});
        }
        let clean =
            note_core::loop_format::sanitize_audio(&song, note_core::config::TRACK_COUNT).unwrap();
        next.host
            .loop_command(Command::Load(looper::Document::from(clean), String::new()))
            .unwrap();
        next.step(0.05);
        let before = document(&next.host).expect("original restored");
        assert_eq!(before.version, version);
        assert!(before.racks.as_ref().unwrap().tracks[0].is_some());
        if version == 8 {
            assert_eq!(before.racks.as_ref().unwrap().volume["master"].len(), 2);
        }
        assert!(next.host.place_recovered_takes().unwrap());
        let recovered = document(&next.host).expect("with new take");
        assert_eq!(recovered.layers.len(), 2);
        assert!(recovered
            .layers
            .iter()
            .any(|l| l.audio.as_ref().is_some_and(|c| c.id == id)));
        let stored = note_core::song_control::public_document(&recovered).unwrap();
        let saved = serde_json::to_value(&stored).unwrap();
        let reloaded =
            note_core::loop_format::sanitize_audio(&saved, note_core::config::TRACK_COUNT).unwrap();
        eprintln!("original v{version} (1 effect, {} curves): after recovery v{} racks present {} | after save/read v{} racks present {} | parts {}", version-7, recovered.version, recovered.racks.is_some(),reloaded.version,reloaded.racks.is_some(),reloaded.layers.len());
        if before.racks != recovered.racks || before.racks.as_deref() != reloaded.racks.as_ref() {
            broken.push(version);
        }
        next.host.stop("test-close").unwrap();
        let _ = std::fs::remove_dir_all(&after);
    }
    assert!(
        broken.is_empty(),
        "recovery dropped racks from version(s) {broken:?}"
    );
}

#[test]
fn recovery_does_not_attach_to_a_different_library_song_or_failed_restore() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for case in [
        "wrong-owner",
        "failed-restore",
        "legacy",
        "legacy-switched",
        "switched",
    ] {
        let (mut rig, dir) = lifecycle_rig(&format!("recovery-{case}"));
        if !case.starts_with("legacy") {
            rig.host
                .set_recording_song_source(|| Some("song-a".into()))
                .unwrap();
        }
        rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
        feed(&mut rig);
        let after = dir.with_extension("after");
        let _ = std::fs::remove_dir_all(&after);
        let (id, _) = crashed_take(&mut rig, &dir, &after);
        finish(rig, dir);
        let switched = Arc::new(AtomicBool::new(case == "wrong-owner"));
        let other = switched.clone();
        let mut next = Rig::new(&after);
        next.host
            .set_recording_song_source(move || {
                Some(
                    if other.load(Ordering::Relaxed) {
                        "song-b"
                    } else {
                        "song-a"
                    }
                    .into(),
                )
            })
            .unwrap();
        // A fast song switch can land after the directory scan, before the later placement pass.
        if case.ends_with("switched") {
            switched.store(true, Ordering::Relaxed);
        }
        let expected = case == "legacy";
        let placed = next
            .host
            .place_recovered_takes_after_restore(case != "failed-restore")
            .unwrap();
        assert_eq!(placed, expected, "{case}");
        assert_eq!(document(&next.host).is_some(), expected, "{case}");
        assert_eq!(
            input(&next.host).recovered[0].track,
            expected.then_some(1),
            "{case}"
        );
        assert!(after.join(format!("{id}.wav")).is_file());
        assert!(!next.host.place_recovered_takes().unwrap());
        next.host.stop("test-close").unwrap();
        let _ = std::fs::remove_dir_all(&after);
    }
}

// ---- The microphone or interface going away during a take.

/// The device vanishes: its stream reports it and hands the input back.
fn unplug(rig: &mut Rig) {
    rig.host.audio.as_ref().unwrap().input.note_disconnected();
    rig.source = None;
    rig.lease = None;
}

#[test]
fn an_unplugged_input_ends_an_audio_only_pass_and_keeps_the_take() {
    let (mut rig, dir) = lifecycle_rig("unplugged");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(1.0);
    unplug(&mut rig);
    rig.step(0.05);
    rig.until(take_ready);
    assert!(
        matches!(mode(&rig), looper::Mode::Paused),
        "nothing left to record, so the pass ended: {:?}",
        mode(&rig)
    );
    let s = input(&rig.host);
    assert!(!s.armed && !s.open && s.recording.is_none(), "{s:?}");
    assert!(s.notice.as_deref().unwrap().contains("disconnected"), "{s:?}");
    let doc = document(&rig.host).expect("the take is in the song");
    assert!(doc.layers.iter().any(|l| l.audio.is_some()));
    // Plugged back in: it arms and records again.
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.5);
    let s = input(&rig.host);
    assert!(s.open && s.armed && s.recording.is_some(), "{s:?}");
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.step(0.1);
    rig.until(take_ready);
    finish(rig, dir);
}

#[test]
fn an_unplugged_input_lets_a_pass_with_notes_play_on() {
    let dir = std::env::temp_dir().join(format!("note-audio-unplug-pair-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::new(&dir);
    rig.host.set_count_in(0).unwrap();
    rig.step(0.05);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.host
        .loop_command(Command::RecordTargets {
            midi: Some(0.0),
            audio: Some(1.0),
        })
        .unwrap();
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(1.0);
    unplug(&mut rig);
    rig.step(0.3);
    // The take joins the song when the pass ends; its file is written now.
    rig.until(|h| input(h).recording.is_none());
    let publication = rig.host.snapshot().looper.unwrap().state;
    assert!(publication.phase.in_pass(), "the notes are still recording");
    let s = input(&rig.host);
    assert!(s.notice.as_deref().unwrap().contains("disconnected"), "{s:?}");
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.step(0.1);
    let doc = document(&rig.host).expect("the take is in the song");
    assert!(doc.layers.iter().any(|l| l.audio.is_some()));
    finish(rig, dir);
}

// ---- Files brought onto tracks (audio_tracks_import.rs).

/// A WAV of drum-like hits at `bpm`, `beats` long, at `rate`.
fn song_file(dir: &std::path::Path, name: &str, bpm: f64, beats: usize, rate: u32) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let beat = 60.0 / bpm * f64::from(rate);
    let mut samples = vec![0.0f32; (beat * beats as f64) as usize];
    let mut noise = 1u32;
    for hit in 0..beats * 2 {
        let at = (hit as f64 * beat / 2.0) as usize;
        let loud = match hit % 8 {
            0 => 0.9,
            4 => 0.7,
            _ if hit % 2 == 0 => 0.5,
            _ => 0.2,
        };
        for n in 0..(rate as usize / 20).min(samples.len() - at) {
            noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let x = (noise >> 16) as f32 / 32768.0 - 1.0;
            samples[at + n] = x * loud * (-(n as f32) / (rate as f32 * 0.008)).exp();
        }
    }
    let path = dir.join(name);
    let mut wav = audio_input::WavWriter::create(&path, rate, 1).unwrap();
    wav.write_frames(&samples).unwrap();
    wav.finish().unwrap();
    path
}
fn import_rig(name: &str) -> (Rig, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("note-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = Rig::new(&dir);
    rig.host.set_count_in(0).unwrap();
    rig.host.set_loop_tempo(120.0).unwrap();
    rig.step(0.05);
    (rig, dir)
}
fn import_one(rig: &mut Rig, path: std::path::PathBuf, track: usize, at: f64) {
    rig.host
        .import_audio(vec![path], Some(track), at)
        .unwrap();
    rig.until(|h| input(h).imports.is_empty());
}
fn audio_part(host: &Host) -> (usize, note_core::loop_format::Layer) {
    let doc = document(host).expect("a song");
    let (i, layer) = doc
        .layers
        .iter()
        .enumerate()
        .find(|(_, l)| l.audio.is_some())
        .expect("an audio part");
    (i, layer.clone())
}
fn take_of(host: &Host) -> String {
    audio_part(host).1.audio.unwrap().id
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}
/// Every part has the file it plays, and nothing is being made.
fn follows(host: &Host) -> bool {
    let audio = input(host);
    audio.imports.is_empty()
        && audio.takes.iter().all(|t| t.loaded && t.state == TakeState::Ready)
        && host.audio.as_ref().unwrap().settled()
}
/// The versions on disk.
fn versions_in(dir: &std::path::Path) -> Vec<String> {
    let folder = crate::audio_follow::folder(dir);
    if !folder.exists() {
        return Vec::new();
    }
    let mut names = files_in(&folder);
    names.retain(|n| n.ends_with(".wav"));
    names
}

#[test]
fn the_tempo_a_file_is_counted_at_outlives_a_load_that_read_the_old_one() {
    let (mut rig, dir) = import_rig("settled");
    let file = song_file(&dir.join("from"), "loop.wav", 100.0, 16, 44_100);
    import_one(&mut rig, file, 1, 4.0);
    let take = take_of(&rig.host);
    let audio = |rig: &mut Rig, tempo: f64| {
        rig.host.audio.as_mut().unwrap().count_take_at(&dir, &take, tempo);
    };
    let counted = |rig: &Rig| input(&rig.host).takes[0].source.tempo;
    // It loads again, and its notes change before what was read arrives.
    rig.host.loop_command(Command::Undo).unwrap();
    rig.host.loop_command(Command::Redo).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    audio(&mut rig, 110.0);
    rig.until(|h| input(h).takes[0].loaded);
    assert_eq!(counted(&rig), Some(110.0));
    // Written over and over, the notes are whole whenever they are read.
    let writer = {
        let (dir, take) = (dir.clone(), take.clone());
        std::thread::spawn(move || {
            for _ in 0..500 {
                crate::audio_follow::count_at(&dir, &take, 110.0);
            }
        })
    };
    while !writer.is_finished() {
        assert_eq!(crate::audio_follow::source_of(&dir, &take).tempo, Some(110.0));
    }
    writer.join().unwrap();
    finish(rig, dir);
}

#[test]
fn an_imported_file_lands_where_dropped_and_matching_is_its_own_step() {
    let (mut rig, dir) = import_rig("one");
    let file = song_file(&dir.join("from"), "loop.wav", 100.0, 16, 44_100);
    let seconds = 16.0 * 0.6;
    import_one(&mut rig, file, 1, 4.0);
    let (index, part) = audio_part(&rig.host);
    assert_eq!(part.track, 1.0);
    let clip = part.audio.clone().unwrap();
    assert!(near(clip.at, 4.0), "{clip:?}");
    assert_eq!(clip.tempo, Some(0.0), "it keeps its own speed until told");
    let [from, to] = part.span.unwrap();
    assert!(near(from, 4.0) && near(to, 4.0 + seconds * 2.0), "{part:?}");
    assert_eq!(document(&rig.host).unwrap().kinds[1], TrackKind::Audio);
    let take = take_of(&rig.host);
    let notes = || -> Value {
        serde_json::from_slice(&std::fs::read(sidecar_path(&dir, &take)).unwrap()).unwrap()
    };
    let own = notes()["tempo"].as_f64().unwrap();
    assert!((own - 100.0).abs() < 1.0, "{own}");
    let original = std::fs::read(take_path(&dir, &take)).unwrap();

    // One step: the part and its track's kind go and come back together.
    rig.host.loop_command(Command::Undo).unwrap();
    assert!(document(&rig.host).is_none_or(|d| d.layers.is_empty()));
    rig.host.loop_command(Command::Redo).unwrap();
    assert_eq!(take_of(&rig.host), take);
    rig.step(0.05);

    let offer = input(&rig.host).tempo_offer.expect("the question");
    assert!(offer.can_use && near(offer.song, 120.0), "{offer:?}");
    rig.host.answer_tempo_offer(TempoAnswer::Match).unwrap();
    rig.until(follows);
    // The song still names the take, which is as it was; its part lasts the
    // take's beats and says nothing more about tempo.
    let (_, part) = audio_part(&rig.host);
    let clip = part.audio.unwrap();
    assert_eq!((clip.id.as_str(), clip.tempo), (take.as_str(), None));
    assert_eq!(std::fs::read(take_path(&dir, &take)).unwrap(), original);
    let [from, to] = part.span.unwrap();
    let beats = seconds * own / 60.0;
    assert!(near(from, 4.0) && near(clip.at, 4.0) && near(to, 4.0 + beats), "{to}");
    assert_eq!(versions_in(&dir).len(), 1);

    // Following again changes nothing; its own speed comes back as its own
    // step.
    rig.host.follow_audio_tempo(index, true).unwrap();
    rig.step(0.05);
    assert!(input(&rig.host).imports.is_empty());
    let end = |rig: &Rig| audio_part(&rig.host).1.span.unwrap()[1];
    let tempo = |rig: &Rig| audio_part(&rig.host).1.audio.unwrap().tempo;
    rig.host.follow_audio_tempo(index, false).unwrap();
    assert_eq!(tempo(&rig), Some(0.0));
    assert!(near(end(&rig), 4.0 + seconds * 2.0), "{}", end(&rig));
    rig.host.loop_command(Command::Undo).unwrap();
    assert_eq!(tempo(&rig), None);
    assert!(near(end(&rig), 4.0 + beats));
    rig.host.loop_command(Command::Undo).unwrap();
    assert_eq!(tempo(&rig), Some(0.0));
    assert!(near(end(&rig), 4.0 + seconds * 2.0));
    finish(rig, dir);
}

#[test]
fn the_tempo_question_waits_for_the_transport_and_a_song_can_take_the_files_tempo() {
    let (mut rig, dir) = import_rig("offer");
    let file = song_file(&dir.join("from"), "loop.wav", 100.0, 16, 48_000);
    import_one(&mut rig, file.clone(), 0, 4.0);
    rig.step(0.05);
    assert!(input(&rig.host).tempo_offer.is_some());
    rig.host.loop_command(Command::Play).unwrap();
    rig.step(0.05);
    assert!(input(&rig.host).tempo_offer.is_none(), "held while playing");
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.step(0.05);
    assert!(input(&rig.host).tempo_offer.is_some());
    rig.host.answer_tempo_offer(TempoAnswer::Use).unwrap();
    rig.step(0.05);
    let tempo = rig.host.looping.as_ref().unwrap().tempo;
    assert!((tempo - 100.0).abs() < 1.0, "{tempo}");
    let (_, part) = audio_part(&rig.host);
    let [from, to] = part.span.unwrap();
    assert!(near(from, 4.0) && near(to, 4.0 + 9.6 * tempo / 60.0), "{part:?}");
    assert!(input(&rig.host).tempo_offer.is_none());

    // A part that goes takes its question with it; a file at the song's
    // tempo raises none.
    rig.host.loop_command(Command::Clear).unwrap();
    rig.host.set_loop_tempo(120.0).unwrap();
    import_one(&mut rig, file, 0, 0.0);
    rig.step(0.05);
    assert!(input(&rig.host).tempo_offer.is_some());
    rig.host.loop_command(Command::Undo).unwrap();
    rig.step(0.05);
    assert!(input(&rig.host).tempo_offer.is_none());
    let same = song_file(&dir.join("from"), "same.wav", 120.0, 16, 48_000);
    import_one(&mut rig, same, 0, 0.0);
    rig.step(0.05);
    assert!(input(&rig.host).tempo_offer.is_none());
    finish(rig, dir);
}

#[test]
fn several_files_take_a_track_each_and_the_ones_with_no_room_are_named() {
    let (mut rig, dir) = import_rig("several");
    let files: Vec<_> = ["a.wav", "b.wav", "c.wav"]
        .iter()
        .map(|n| song_file(&dir.join("from"), n, 120.0, 4, 48_000))
        .collect();
    // From the lane under the pointer down.
    rig.host.import_audio(files.clone(), Some(2), 2.0).unwrap();
    rig.until(|h| input(h).imports.is_empty());
    let mut tracks: Vec<f64> = audio_layers(&rig.host).iter().map(|l| l.0).collect();
    tracks.sort_by(f64::total_cmp);
    assert_eq!(tracks, vec![2.0, 3.0, 4.0]);
    rig.host.loop_command(Command::Undo).unwrap();
    assert!(audio_layers(&rig.host).is_empty(), "one step for all of them");
    rig.host.loop_command(Command::Redo).unwrap();

    // One track is left from there down: the rest are named.
    rig.host.import_audio(files.clone(), Some(5), 0.0).unwrap();
    rig.until(|h| input(h).imports.is_empty());
    assert_eq!(audio_layers(&rig.host).len(), 4);
    let notice = input(&rig.host).notice.unwrap();
    assert!(notice.contains("no empty track for b.wav, c.wav"), "{notice}");

    // Refusals say why, and name the file when there are several.
    let text = dir.join("from/notes.txt");
    std::fs::write(&text, "not sound").unwrap();
    import_one(&mut rig, text, 0, 0.0);
    let notice = input(&rig.host).notice.unwrap();
    assert!(!notice.contains("notes.txt") && !notice.is_empty(), "{notice}");
    finish(rig, dir);
}

fn files_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_cancel_a_song_change_and_a_quit_leave_nothing_behind() {
    use std::sync::atomic::AtomicBool;
    let (mut rig, dir) = import_rig("cancel");
    let file = song_file(&dir.join("from"), "loop.wav", 100.0, 8, 48_000);
    let held = Arc::new(AtomicBool::new(true));
    rig.host.audio.as_mut().unwrap().imports.held = Some(held.clone());
    let start = |rig: &mut Rig| {
        rig.host
            .import_audio(vec![file.clone()], Some(0), 0.0)
            .unwrap();
        rig.step(0.02);
        assert_eq!(input(&rig.host).imports.len(), 1);
    };
    // Cancelled from its lane.
    start(&mut rig);
    let id = input(&rig.host).imports[0].id;
    rig.host.cancel_import(id).unwrap();
    rig.until(|h| input(h).imports.is_empty());
    assert!(audio_layers(&rig.host).is_empty());
    assert!(files_in(&dir).is_empty(), "{:?}", files_in(&dir));
    // Another song is opened.
    start(&mut rig);
    rig.host.loop_command(Command::Clear).unwrap();
    rig.step(0.05);
    assert!(input(&rig.host).imports.is_empty());
    assert!(files_in(&dir).is_empty(), "{:?}", files_in(&dir));
    // The app quits.
    rig.host.audio.as_mut().unwrap().imports.held = Some(held.clone());
    start(&mut rig);
    drop(rig);
    assert!(files_in(&dir).is_empty(), "{:?}", files_in(&dir));
    // It crashed: what was half written is swept, never recovered.
    std::fs::write(dir.join("take-9.wav.import"), b"RIFF").unwrap();
    std::fs::write(dir.join("take-9.json"), b"{}").unwrap();
    let mut rig = Rig::new(&dir);
    rig.step(0.05);
    assert!(input(&rig.host).recovered.is_empty());
    assert!(files_in(&dir).is_empty(), "{:?}", files_in(&dir));
    finish(rig, dir);
}

#[test]
fn a_file_dropped_while_another_track_records_arrives_when_the_pass_ends() {
    let (mut rig, dir) = import_rig("recording");
    let file = song_file(&dir.join("from"), "loop.wav", 120.0, 4, 48_000);
    assert!(rig.host.set_track_kind(1, TrackKind::Audio).unwrap());
    rig.host.loop_command(Command::Arm(1.0)).unwrap();
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.5);
    rig.host
        .import_audio(vec![file], Some(2), 8.0)
        .unwrap();
    for _ in 0..60 {
        rig.step(0.02);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(input(&rig.host).imports.len(), 1, "waiting for the pass");
    assert!(input(&rig.host).recording.is_some(), "which carries on");
    rig.host.loop_command(Command::Record).unwrap();
    rig.until(|h| input(h).imports.is_empty() && audio_layers(h).len() == 2);
    // Two steps: the import, then the recording.
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.host.loop_command(Command::Undo).unwrap();
    assert_eq!(audio_layers(&rig.host).len(), 1);
    assert_eq!(audio_layers(&rig.host)[0].0, 1.0, "the recording stays");
    finish(rig, dir);
}

#[test]
fn a_matched_import_bounces_the_same_from_a_folder_holding_only_what_the_song_plays() {
    use crate::bounce::{Bounce, Setup, Song};
    let (mut rig, dir) = import_rig("bounce");
    let file = song_file(&dir.join("from"), "loop.wav", 100.0, 8, 44_100);
    import_one(&mut rig, file, 1, 4.0);
    rig.step(0.05);
    rig.host.answer_tempo_offer(TempoAnswer::Match).unwrap();
    rig.until(follows);
    let document = document(&rig.host).expect("a song");
    let song = Song {
        document,
        tempo: 100.0_f64.max(120.0),
        settings: rig.host.music_settings(),
        range: None,
        fallback: crate::control::Choice::Builtin(crate::control::Instrument::Glass),
    };
    let render = |takes: &std::path::Path| {
        let setup = Setup {
            rate: OUT_RATE,
            instruments: crate::control::Instruments::new(),
            library: None,
            takes: Some(takes.to_path_buf()),
            clip_budget: None,
        };
        let mut out = Vec::new();
        let rendered = Bounce::prepare(song.clone(), &setup)
            .unwrap()
            .render(
                &mut |frames| {
                    out.extend_from_slice(frames);
                    Ok(())
                },
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(rendered.missing_takes, 0);
        out
    };
    let here = render(&dir);
    assert!(here.iter().any(|f| f[0].abs() > 0.05), "the file is heard");
    let fresh = dir.join("fresh");
    std::fs::create_dir_all(&fresh).unwrap();
    // Its takes alone: the version is made again there.
    let id = take_of(&rig.host);
    for (from, to) in [
        (take_path(&dir, &id), take_path(&fresh, &id)),
        (sidecar_path(&dir, &id), sidecar_path(&fresh, &id)),
    ] {
        std::fs::copy(from, to).unwrap();
    }
    assert!(here == render(&fresh), "the same sound from the fresh folder");
    assert_eq!(versions_in(&fresh), versions_in(&dir));
    finish(rig, dir);
}

#[path = "audio_tracks_follow_e2e.rs"]
mod follow;
