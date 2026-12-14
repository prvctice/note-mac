//! Measurement only (docs/web/ENGINE-PARITY.md): `render_hashes`' 152
//! renders, built natively and for `wasm32-unknown-unknown`, so the two
//! builds of NOTE's engine can be compared sample by sample.
//!
//! The render is a copy of the instrument lab's JSON-definition path
//! (`note_instrument_lab::render::render_song` with one instrument and no
//! audio tracks): the same renderer (`Renderer::new`), the same shared voice
//! session and controllers, the same queueing and the same recording tap. It
//! differs only where WebAssembly has no file system: the generated test
//! notes a legacy sampled definition plays are read through [`files`] (the
//! file system natively, a host import in WebAssembly). `parity-native`
//! prints the same 152 lines as `render_hashes`; a difference there means
//! this copy drifted from the lab and nothing it measures can be trusted.
//!
//! [`variant`] rewrites a case's definition (its bus, attitude and
//! environment blocks taken away one at a time), the bisect that locates
//! where in a sound the two builds first part.
use note_audio_control::{
    session::{Effects, Session},
    Command, Voice,
};
use note_audio_render::{
    Ack, Applied, Control, Message, MixerControl, PlanStatus, Port, Renderer, BLOCK, VOICES,
};
use note_dsp::{
    live_timing::VoiceToken,
    piano::{Bindings, Key, PreparedSample, SampleToken},
    voice_control::TimerId,
    VoiceParams,
};
use note_instrument::chain::{apply_character, ApplyMode, ChainControls, CHARACTERS};
use note_instrument::{compile, ControlValues, Family, Plan};
use note_instrument_lab::render::{
    chain_controls, control_values, uniforms, voice_params, ImpulseFolder, LEAD_SECONDS,
};
use note_instrument_lab::Phrase;
use serde_json::Value;
use std::collections::BTreeMap;

/// `render_hashes`' phrase, verbatim (its closing brace is added per case).
pub const PHRASE: &str = r#"{"notes": [
  {"key": 48, "velocity": 0.7, "start": 0.0, "duration": 0.9},
  {"key": 55, "velocity": 0.55, "start": 0.0, "duration": 0.9},
  {"key": 64, "velocity": 0.6, "start": 0.05, "duration": 0.8},
  {"key": 72, "velocity": 0.9, "start": 0.5, "duration": 0.4},
  {"key": 38, "velocity": 0.8, "start": 0.6, "duration": 0.3},
  {"key": 42, "velocity": 0.5, "start": 0.75, "duration": 0.2}
], "tail": 0.6"#;
const LOOKAHEAD: f64 = 0.04;
const SLOT: usize = 0;

/// One render: its name, the definition and the phrase (JSON).
pub struct Case {
    pub name: String,
    pub json: String,
    pub phrase: String,
}

/// `render_hashes`' cases in its order.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    let mut add = |name: String, json: String, controls: String| {
        out.push(Case {
            name,
            json,
            phrase: format!("{PHRASE}{controls}}}"),
        })
    };
    for (id, json) in note_instrument::BUNDLED {
        add(
            format!("bundled {id}"),
            json.replacen(
                &format!("\"id\": \"{id}\""),
                &format!("\"id\": \"{id}_hash\""),
                1,
            ),
            String::new(),
        );
    }
    for (id, json) in note_instrument::SIGNATURE {
        add(format!("signature {id}"), json.to_owned(), String::new());
    }
    for (id, json) in note_instrument::suite::SUITE {
        add(format!("suite {id}"), json.to_owned(), String::new());
    }
    for (id, json) in note_instrument::KITS {
        add(format!("kit {id}"), json.to_owned(), String::new());
    }
    let rhodes = note_instrument::bundled("rhodes").unwrap().replacen(
        "\"id\": \"rhodes\"",
        "\"id\": \"rhodes_hash\"",
        1,
    );
    for (id, character) in CHARACTERS {
        let dressed = apply_character(&rhodes, character, ApplyMode::Replace).unwrap();
        let doc: Value = serde_json::from_str(character).unwrap();
        let field = doc["field"].as_str().unwrap().to_owned();
        for (x, y) in [(-1.0, -1.0), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let controls = if x < 0.0 {
                String::new()
            } else {
                format!(r#", "controls": {{"{field}": {{"x": {x}, "y": {y}}}}}"#)
            };
            add(format!("character {id} {x} {y}"), dressed.clone(), controls);
        }
    }
    out
}

/// Beyond `render_hashes`: each stock instrument over its whole range
/// (eighteen overlapping notes from key 21 to 106, velocities 0.05 to 1)
/// at its defaults, at four corners of its player controls (pad and knobs;
/// Phase 77's attitude and environment squares), and at 44.1 kHz. Where
/// the 152 lines exercise six notes at default controls, these reach the
/// keys, velocities and control positions a player reaches.
pub fn wide_cases() -> Vec<Case> {
    let mut notes = Vec::new();
    for i in 0..18 {
        let key = 21 + i * 5;
        let velocity = 0.05 + 0.95 * f64::from((i * 7) % 18) / 17.0;
        let start = f64::from(i) * 0.2;
        notes.push(format!(
            r#"{{"key": {key}, "velocity": {velocity}, "start": {start}, "duration": 0.7}}"#
        ));
    }
    let notes = notes.join(", ");
    let phrase = |rate: u32, controls: &str| {
        format!(
            r#"{{"rate": {rate}, "notes": [{notes}], "tail": 1.0, "controls": {{{controls}}}}}"#
        )
    };
    let corners = [
        ("low", (0.0, 0.0, [0.0, 0.0, 0.0])),
        ("high", (1.0, 1.0, [1.0, 1.0, 1.0])),
        ("left-up", (0.0, 1.0, [1.0, 0.0, 1.0])),
        ("right-down", (1.0, 0.0, [0.0, 1.0, 0.0])),
    ];
    let mut out = Vec::new();
    for (id, json) in note_instrument::suite::SUITE {
        let has_pad = json.contains("\"pad_x\"");
        out.push(Case {
            name: format!("wide {id} default"),
            json: json.to_owned(),
            phrase: phrase(48000, ""),
        });
        for (corner, (x, y, k)) in corners {
            let controls = if has_pad {
                format!(
                    r#""macros": {{"pad_x": {x}, "pad_y": {y}, "k1": {}, "k2": {}, "k3": {}}}"#,
                    k[0], k[1], k[2]
                )
            } else {
                format!(
                    r#""attitude": {{"x": {x}, "y": {y}}}, "environment": {{"x": {}, "y": {}}}"#,
                    k[0], k[1]
                )
            };
            out.push(Case {
                name: format!("wide {id} {corner}"),
                json: json.to_owned(),
                phrase: phrase(48000, &controls),
            });
        }
        out.push(Case {
            name: format!("wide {id} 44100"),
            json: json.to_owned(),
            phrase: phrase(44100, ""),
        });
    }
    out
}

/// Case `n` (from 1): `render_hashes`' cases, then [`wide_cases`].
pub fn all_cases() -> Vec<Case> {
    let mut all = cases();
    all.extend(wide_cases());
    all
}

/// FNV-1a over the samples' bits, left then right (`render_hashes`' hash).
pub fn fnv(left: &[f32], right: &[f32]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for s in left.iter().chain(right) {
        for byte in s.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// `render_hashes`' line for a render.
pub fn line(name: &str, result: &Result<(Vec<f32>, Vec<f32>), String>) -> String {
    match result {
        Ok((l, r)) => format!("{name:<48} {:016x} {}", fnv(l, r), l.len()),
        Err(e) => format!("{name:<48} error {e}"),
    }
}

/// Render case `case`'s definition `json` (or a variant of it).
pub fn render_case(case: &Case, json: &str) -> Result<(Vec<f32>, Vec<f32>), String> {
    let phrase = Phrase::from_json(&case.phrase)?;
    render(json, &phrase)
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;

/// Read a keyed test recording from disk natively or via the host's
/// `note_parity_file_len` / `note_parity_file_read` imports in WebAssembly.
pub mod files {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(name: &str) -> Result<Vec<u8>, String> {
        let root = std::env::var_os("NOTE_PIANO_ASSETS")
            .filter(|path| !path.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(super::piano_bank::directory);
        let path = root.join(name);
        std::fs::read(&path).map_err(|e| format!("{name}: {e}"))
    }
    #[cfg(target_arch = "wasm32")]
    #[link(wasm_import_module = "env")]
    extern "C" {
        fn note_parity_file_len(name: *const u8, len: usize) -> i32;
        fn note_parity_file_read(name: *const u8, len: usize, into: *mut u8);
    }
    #[cfg(target_arch = "wasm32")]
    pub fn read(name: &str) -> Result<Vec<u8>, String> {
        // SAFETY: the host reads `name` and writes exactly the length it
        // reported into the buffer reserved for it.
        unsafe {
            let n = note_parity_file_len(name.as_ptr(), name.len());
            if n < 0 {
                return Err(format!("{name}: the host has no such file"));
            }
            let mut bytes = vec![0u8; n as usize];
            note_parity_file_read(name.as_ptr(), name.len(), bytes.as_mut_ptr());
            Ok(bytes)
        }
    }
}

struct Sounding {
    note: usize,
    timers: Vec<(f64, TimerId)>,
}
struct Lab<'a> {
    port: &'a mut Port,
    rate: u32,
    sounding: &'a mut BTreeMap<u32, Sounding>,
    organ_keys: &'a mut note_dsp::organ_keys::Keys<VOICES>,
    next_timer: &'a mut u32,
}
impl Effects for Lab<'_> {
    fn now(&mut self) -> f64 {
        clock(self.port, self.rate)
    }
    fn cancel_pending_samples(&mut self, _id: u32) -> Result<(), String> {
        Ok(())
    }
    fn release_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String> {
        self.organ_keys
            .release(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ release: {e:?}"))
    }
    fn stop_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String> {
        self.organ_keys
            .stop(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ stop: {e:?}"))
    }
    fn rhodes_gain(&mut self, token: VoiceToken) -> Option<f32> {
        self.port.shared.rhodes_output_value(token)
    }
    fn send(&mut self, message: Message) -> Result<(), String> {
        send(self.port, message)
    }
    fn start_timer(&mut self, id: u32, delay_ms: f64) -> Result<TimerId, String> {
        *self.next_timer += 1;
        let timer = TimerId(*self.next_timer);
        let at = self.now() + delay_ms / 1000.0;
        if let Some(sounding) = self.sounding.get_mut(&id) {
            sounding.timers.push((at, timer));
        }
        Ok(timer)
    }
    fn clear_timer(&mut self, id: u32, timer: TimerId) {
        if let Some(sounding) = self.sounding.get_mut(&id) {
            sounding.timers.retain(|(_, t)| *t != timer);
        }
    }
    fn detach(&mut self, token: VoiceToken) {
        self.organ_keys.remove(token);
    }
    fn ended(&mut self, id: u32) {
        self.sounding.remove(&id);
    }
}
fn clock(port: &Port, rate: u32) -> f64 {
    port.shared.frame.load(std::sync::atomic::Ordering::Acquire) as f64 / f64::from(rate)
}
fn send(port: &mut Port, message: Message) -> Result<(), String> {
    port.commands
        .push(message)
        .map_err(|_| "render queue full".to_owned())
}
struct Host {
    renderer: Renderer,
    port: Port,
    rate: u32,
    voices: Session<VOICES>,
    sounding: BTreeMap<u32, Sounding>,
    organ_keys: note_dsp::organ_keys::Keys<VOICES>,
    next_timer: u32,
    published: Vec<(Key, SampleToken)>,
    manifest: Option<BTreeMap<(u8, u8), String>>,
    left: Vec<f32>,
    right: Vec<f32>,
    refused: usize,
    plan: Option<(u64, Option<PlanStatus>)>,
}
impl Host {
    fn now(&self) -> f64 {
        clock(&self.port, self.rate)
    }
    fn send(&mut self, message: Message) -> Result<(), String> {
        send(&mut self.port, message)
    }
    fn block(&mut self) -> Result<(), String> {
        let mut output = [0.0f32; BLOCK * 2];
        self.renderer.output(&mut output, 2, false);
        self.port.collect_retired_plans();
        while let Ok(pcm) = self.port.capture.pop() {
            self.left.extend_from_slice(&pcm.left[..pcm.len]);
            self.right.extend_from_slice(&pcm.right[..pcm.len]);
        }
        let fault = self
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire);
        if fault != 0 {
            return Err(format!("the renderer faulted (code {fault})"));
        }
        while let Ok(ack) = self.port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    generation, status, ..
                } => {
                    if let Some((g, s)) = &mut self.plan {
                        if *g == generation {
                            *s = Some(status);
                        }
                    }
                }
                Ack::SourceEnded { token, .. } => {
                    if let Some(id) = self.voices.id_for(token) {
                        self.command(id, Command::Clean)?;
                    }
                }
                Ack::Retired(token) => {
                    if self.voices.retire(token) {
                        self.organ_keys.remove(token);
                    }
                }
                Ack::Command {
                    status: Applied::Rejected | Applied::Stale,
                    message,
                    ..
                } if matches!(
                    message.control,
                    Control::StartCustom { .. }
                        | Control::StartInstrument { .. }
                        | Control::Start { .. }
                        | Control::StartOrgan { .. }
                        | Control::StartPendingPiano { .. }
                ) =>
                {
                    self.refused += 1
                }
                _ => {}
            }
        }
        let now = self.now();
        let due: Vec<u32> = self
            .sounding
            .iter()
            .filter(|(_, v)| v.timers.iter().any(|(at, _)| *at <= now))
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            if let Some(v) = self.sounding.get_mut(&id) {
                v.timers.retain(|(at, _)| *at > now);
            }
            self.command(id, Command::Clean)?;
        }
        Ok(())
    }
    fn command(&mut self, id: u32, command: Command) -> Result<(), String> {
        let mut lab = Lab {
            port: &mut self.port,
            rate: self.rate,
            sounding: &mut self.sounding,
            organ_keys: &mut self.organ_keys,
            next_timer: &mut self.next_timer,
        };
        self.voices
            .run(id, command, &mut lab)
            .map(|_| ())
            .map_err(|e| format!("voice controller: {e}"))
    }
    fn recording(&mut self, key: Key) -> Result<SampleToken, String> {
        if let Some((_, token)) = self.published.iter().find(|(k, _)| *k == key) {
            return Ok(*token);
        }
        if self.manifest.is_none() {
            let manifest: Value = serde_json::from_slice(&files::read("manifest.json")?)
                .map_err(|e| format!("recording manifest: {e}"))?;
            let files = manifest["samples"]
                .as_array()
                .ok_or("recording manifest has no samples")?
                .iter()
                .filter_map(|s| {
                    Some((
                        (s["midi"].as_u64()? as u8, s["layer"].as_u64()? as u8),
                        s["file"].as_str()?.to_owned(),
                    ))
                })
                .collect();
            self.manifest = Some(files);
        }
        let file = self.manifest.as_ref().unwrap()
            .get(&(key.root, key.layer))
            .ok_or_else(|| format!("sample bank has no root {} layer {}", key.root, key.layer))?
            .clone();
        let bytes = files::read(&file)?;
        let pcm = note_audio_assets::decode_flac(&bytes, f64::from(self.rate))
            .map_err(|e| format!("{file}: {e:?}"))?;
        let token = self
            .port
            .commands
            .reserve_piano_sample()
            .ok_or("too many recordings for one render")?;
        self.port
            .commands
            .publish_piano_sample(PreparedSample { token, key, pcm })
            .map_err(|e| e.error.to_string())?;
        self.published.push((key, token));
        Ok(token)
    }
}

/// The lab's render of a JSON definition playing `phrase` (preview
/// destination, recording tap, no audio tracks, no song environment).
pub fn render(json: &str, phrase: &Phrase) -> Result<(Vec<f32>, Vec<f32>), String> {
    let compiled = compile(json).map_err(|e| e.to_string())?;
    let rate = phrase.rate;
    let (renderer, mut port) = Renderer::new(rate, |count| Ok(uniforms(count)))?;
    port.commands
        .mixer(MixerControl::Sound {
            volume: 1.0,
            reverb: phrase.controls.reverb,
        })
        .map_err(|_| "render queue full")?;
    let mut host = Host {
        renderer,
        port,
        rate,
        voices: Session::new().map_err(|e| e.to_string())?,
        sounding: BTreeMap::new(),
        organ_keys: Default::default(),
        next_timer: 0,
        published: Vec::new(),
        manifest: None,
        left: Vec::new(),
        right: Vec::new(),
        refused: 0,
        plan: None,
    };
    let params = voice_params(&compiled, phrase);
    let destination = note_audio_render::TRACKS as usize;
    let mut chain_state: Option<ChainControls> = None;
    if compiled.chain().is_none()
        && (phrase.controls.attitude.is_some()
            || phrase.controls.environment.is_some()
            || !phrase.controls.parameters.is_empty())
    {
        return Err("phrase.controls: this definition has no attitude or environment".into());
    }
    let values: ControlValues = control_values(&compiled, phrase)?;
    if let Some(chain) = compiled.chain() {
        chain_state = Some(chain_controls(
            &compiled,
            chain,
            &values,
            phrase,
            f64::from(rate),
        )?);
    }
    let plan = Plan::with_chain(
        SLOT,
        1,
        compiled.clone(),
        f64::from(rate),
        &uniforms(compiled.noise_frames(f64::from(rate))),
        chain_state.as_ref().map(|c| c.values()),
        &ImpulseFolder(None),
    )
    .map_err(|e| e.to_string())?;
    host.plan = Some((1, None));
    host.port
        .commands
        .install_plan(Box::new(plan))
        .map_err(|_| "render queue full")?;
    host.block()?;
    match host.plan.and_then(|(_, s)| s) {
        Some(PlanStatus::Bound { .. }) => {}
        other => return Err(format!("the plan did not bind: {other:?}")),
    };
    let audio = |t: f64| t + LEAD_SECONDS;
    let n = phrase.notes.len();
    let mut started = vec![None::<u32>; n];
    let mut released = vec![false; n];
    let end = audio(phrase.last_release()) + phrase.tail;
    while host.now() < end {
        let now = host.now();
        for (i, note) in phrase.notes.iter().enumerate() {
            if started[i].is_none()
                && audio(note.start) < now + LOOKAHEAD + BLOCK as f64 / f64::from(rate)
            {
                let reservation = host
                    .voices
                    .reserve()
                    .map_err(|_| "more notes sound at once than the renderer's voices")?;
                let (id, token) = (reservation.id(), reservation.token());
                let params = VoiceParams {
                    midi: note.key,
                    velocity: note.velocity,
                    start_time: audio(note.start).max(now + 0.002),
                    ..params
                };
                let (voice, message) = Voice::prepare_custom(
                    rate,
                    token,
                    &compiled,
                    &values,
                    SLOT,
                    1,
                    params,
                    destination,
                )
                .map_err(|e| format!("note {i}: {e}"))?;
                host.send(message)?;
                let mask = voice.prepared_mask();
                host.voices
                    .commit(reservation, voice)
                    .map_err(|e| format!("note {i}: {e}"))?;
                host.sounding.insert(
                    id,
                    Sounding {
                        note: i,
                        timers: Vec::new(),
                    },
                );
                host.command(id, Command::Initialize)?;
                if compiled.family() == Family::Sampled {
                    let plan = compiled
                        .sampled_profile(f64::from(rate), &params, &values)
                        .map_err(|e| format!("note {i}: {e}"))?
                        .plan;
                    let mut bindings = Bindings([None; 2]);
                    for (b, layer) in plan.layers[..plan.required].iter().enumerate() {
                        bindings.0[b] = Some(host.recording(Key {
                            root: plan.root,
                            layer: layer.velocity,
                        })?);
                    }
                    host.send(Message {
                        token,
                        control: Control::AttachPiano {
                            bindings,
                            semitones: 0.0,
                        },
                    })?;
                    host.voices
                        .attach_prepared_sources(id, mask)
                        .map_err(|e| format!("note {i}: {e}"))?;
                }
                started[i] = Some(id);
            }
            if let (Some(id), false) = (started[i], released[i]) {
                let at = audio(phrase.release_time(note));
                if at < now + LOOKAHEAD + BLOCK as f64 / f64::from(rate) {
                    if host.sounding.get(&id).is_some_and(|v| v.note == i) {
                        host.command(
                            id,
                            Command::Release {
                                at: Some(at.max(now)),
                            },
                        )?;
                    }
                    released[i] = true;
                }
            }
        }
        host.block()?;
    }
    let skip = (LEAD_SECONDS * f64::from(rate)).round() as usize;
    let frames = ((end - LEAD_SECONDS) * f64::from(rate)).round() as usize;
    let take = |x: &[f32]| x[skip.min(x.len())..(skip + frames).min(x.len())].to_vec();
    Ok((take(&host.left), take(&host.right)))
}

/// The coarse bisect's steps: each removes, cumulatively, one stage of a
/// sound (its environment, its attitude, the instrument bus down to the
/// blocks validation requires, the voice chain down to what its family
/// requires; validation keeps a bus's compressor and trim and a voice's
/// first lowpass), so the first step at which two builds agree names the stage
/// where they part. Step 0 is the definition unchanged.
pub const STEPS: [&str; 5] = ["", "env", "env,att", "env,att,bus", "env,att,bus,chain"];
pub const VARIANTS: usize = STEPS.len();

/// Case `json` changed by `spec`, a comma-separated list of: `env` / `att`
/// (remove the environment / attitude), `bus` (the bus down to its
/// compressor and trim), `chain` (the voice chain down to its first
/// lowpass, which tonewheel and modal voices require), and `<part>-<n>` with part `env`,
/// `att`, `bus`, `chain` or `src` (remove that part's block or source `n`,
/// from 0). `None` when the spec does not apply.
pub fn variant_spec(json: &str, spec: &str) -> Option<String> {
    let mut doc: Value = serde_json::from_str(json).ok()?;
    let o = doc.as_object_mut()?;
    for op in spec.split(',').filter(|op| !op.is_empty()) {
        match op {
            "env" => {
                o.remove("environment");
            }
            "att" => {
                o.remove("attitude");
            }
            "bus" => {
                let bus = o.get_mut("bus")?.as_array_mut()?;
                bus.retain(|b| b["type"] == "compressor" || b["type"] == "trim");
            }
            "chain" => {
                let chain = o.get_mut("voice")?.get_mut("chain")?.as_array_mut()?;
                let mut kept = false;
                chain.retain(|b| {
                    let keep = !kept && b["type"] == "lowpass";
                    kept |= keep;
                    keep
                });
            }
            _ => {
                let (part, n) = op.rsplit_once('-')?;
                let n: usize = n.parse().ok()?;
                let list = match part {
                    "env" => o.get_mut("environment")?.get_mut("chain")?,
                    "att" => o.get_mut("attitude")?.get_mut("chain")?,
                    "bus" => o.get_mut("bus")?,
                    "chain" => o.get_mut("voice")?.get_mut("chain")?,
                    "src" => o.get_mut("voice")?.get_mut("sources")?,
                    _ => return None,
                }
                .as_array_mut()?;
                if n >= list.len() {
                    return None;
                }
                list.remove(n);
            }
        }
    }
    serde_json::to_string(&doc).ok()
}
/// Coarse bisect step `step` of case `json` ([`STEPS`]).
pub fn variant(json: &str, step: usize) -> Option<String> {
    variant_spec(json, STEPS.get(step)?)
}

/// The math probe: the std functions NOTE's engine crates call, each on
/// [`MATH_INPUTS`] deterministic inputs over the ranges audio code feeds
/// them. Natively Rust's std sends these to the platform's libm (Apple's on
/// macOS); in `wasm32-unknown-unknown` to Rust's own port of musl's. The
/// output bits of the two builds are compared in `tests/dsp/engine-parity.mjs`.
pub const MATH: [&str; 30] = [
    "sin", "cos", "tan", "exp", "exp2", "ln", "log2", "log10", "powf", "tanh", "atan", "atan2",
    "hypot", "sqrt", "powi", "sinf", "cosf", "tanf", "expf", "exp2f", "lnf", "log2f", "log10f",
    "powff", "tanhf", "atanf", "atan2f", "hypotf", "sqrtf", "powif",
];
pub const MATH_INPUTS: usize = 200_000;
/// Function `index` of [`MATH`] on its inputs: each output's bits.
pub fn math(index: usize) -> Vec<u64> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64 ^ (index as u64).wrapping_mul(0x9e37_79b9);
    let mut u = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 * (1.0 / 9007199254740992.0)
    };
    (0..MATH_INPUTS)
        .map(|i| {
            // A third of the inputs in [-8, 8], a third in [0, 2 pi], a third
            // log-uniform positive over [2^-20, 2^20].
            let a = match i % 3 {
                0 => u() * 16.0 - 8.0,
                1 => u() * std::f64::consts::TAU,
                // Built from bits: no math function shapes the inputs.
                _ => f64::from_bits(
                    ((1023 - 20 + (u() * 40.0) as u64) << 52)
                        | (u().to_bits() & ((1u64 << 52) - 1)),
                ),
            };
            let b = u() * 8.0 - 4.0;
            let (af, bf) = (a as f32, b as f32);
            let pos = a.abs();
            match MATH[index] {
                "sin" => a.sin().to_bits(),
                "cos" => a.cos().to_bits(),
                "tan" => a.tan().to_bits(),
                "exp" => (a * 4.0).exp().to_bits(),
                "exp2" => (a * 4.0).exp2().to_bits(),
                "ln" => pos.ln().to_bits(),
                "log2" => pos.log2().to_bits(),
                "log10" => pos.log10().to_bits(),
                "powf" => pos.powf(b).to_bits(),
                "tanh" => a.tanh().to_bits(),
                "atan" => a.atan().to_bits(),
                "atan2" => a.atan2(b).to_bits(),
                "hypot" => a.hypot(b).to_bits(),
                "sqrt" => pos.sqrt().to_bits(),
                "powi" => a.powi((b * 2.0) as i32).to_bits(),
                "sinf" => u64::from(af.sin().to_bits()),
                "cosf" => u64::from(af.cos().to_bits()),
                "tanf" => u64::from(af.tan().to_bits()),
                "expf" => u64::from((af * 4.0).exp().to_bits()),
                "exp2f" => u64::from((af * 4.0).exp2().to_bits()),
                "lnf" => u64::from((pos as f32).ln().to_bits()),
                "log2f" => u64::from((pos as f32).log2().to_bits()),
                "log10f" => u64::from((pos as f32).log10().to_bits()),
                "powff" => u64::from((pos as f32).powf(bf).to_bits()),
                "tanhf" => u64::from(af.tanh().to_bits()),
                "atanf" => u64::from(af.atan().to_bits()),
                "atan2f" => u64::from(af.atan2(bf).to_bits()),
                "hypotf" => u64::from(af.hypot(bf).to_bits()),
                "sqrtf" => u64::from((pos as f32).sqrt().to_bits()),
                "powif" => u64::from(af.powi((b * 2.0) as i32).to_bits()),
                _ => unreachable!(),
            }
        })
        .collect()
}

#[cfg(all(feature = "interpose", target_os = "macos"))]
pub mod interpose;

/// The WebAssembly probe's exports. Strings and samples are returned in a
/// buffer the host reads through `note_parity_out` / `note_parity_out_len`.
#[cfg(target_arch = "wasm32")]
pub mod wasm {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        static CASES: Vec<Case> = all_cases();
        static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static IN: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static LAST: RefCell<Option<(Vec<f32>, Vec<f32>)>> = const { RefCell::new(None) };
    }
    fn put(bytes: Vec<u8>) {
        OUT.with(|o| *o.borrow_mut() = bytes);
    }
    #[no_mangle]
    pub extern "C" fn note_parity_out() -> *const u8 {
        OUT.with(|o| o.borrow().as_ptr())
    }
    #[no_mangle]
    pub extern "C" fn note_parity_out_len() -> usize {
        OUT.with(|o| o.borrow().len())
    }
    #[no_mangle]
    pub extern "C" fn note_parity_cases() -> u32 {
        CASES.with(|c| c.len() as u32)
    }
    #[no_mangle]
    pub extern "C" fn note_parity_variants() -> u32 {
        VARIANTS as u32
    }
    /// Renders case `index` at bisect step `step` (0: as shipped) and puts
    /// its `render_hashes` line in the out buffer. 1 when the step does not
    /// exist.
    #[no_mangle]
    pub extern "C" fn note_parity_render(index: u32, step: u32) -> u32 {
        CASES.with(|c| {
            let case = &c[index as usize];
            let Some(json) = variant(&case.json, step as usize) else {
                return 1;
            };
            let json = if step == 0 { case.json.clone() } else { json };
            let result = render_case(case, &json);
            put(line(&case.name, &result).into_bytes());
            LAST.with(|l| *l.borrow_mut() = result.ok());
            0
        })
    }
    /// A buffer of `len` bytes the host writes a variant spec into, read by
    /// the next `note_parity_render_spec`.
    #[no_mangle]
    pub extern "C" fn note_parity_in(len: usize) -> *mut u8 {
        IN.with(|i| {
            let mut i = i.borrow_mut();
            *i = vec![0; len];
            i.as_mut_ptr()
        })
    }
    /// Case `index` changed by the spec in the in buffer (`variant_spec`);
    /// its line in the out buffer. 1 when the spec does not apply.
    #[no_mangle]
    pub extern "C" fn note_parity_render_spec(index: u32) -> u32 {
        let spec = IN.with(|i| String::from_utf8(i.borrow().clone()).unwrap_or_default());
        CASES.with(|c| {
            let case = &c[index as usize];
            let Some(json) = variant_spec(&case.json, &spec) else {
                return 1;
            };
            let result = render_case(case, &json);
            put(line(&case.name, &result).into_bytes());
            LAST.with(|l| *l.borrow_mut() = result.ok());
            0
        })
    }
    #[no_mangle]
    pub extern "C" fn note_parity_math_count() -> u32 {
        MATH.len() as u32
    }
    /// Function `index`'s outputs (`math`), u64 little endian, in the out
    /// buffer; its name is `MATH[index]`.
    #[no_mangle]
    pub extern "C" fn note_parity_math(index: u32) {
        put(math(index as usize)
            .into_iter()
            .flat_map(u64::to_le_bytes)
            .collect());
    }
    #[no_mangle]
    pub extern "C" fn note_parity_math_name(index: u32) {
        put(MATH[index as usize].as_bytes().to_vec());
    }
    /// The last render's samples, left then right, f32 little endian, in the
    /// out buffer (empty after an error).
    #[no_mangle]
    pub extern "C" fn note_parity_samples() {
        let bytes = LAST.with(|l| {
            l.borrow()
                .as_ref()
                .map(|(a, b)| a.iter().chain(b).flat_map(|s| s.to_le_bytes()).collect())
                .unwrap_or_default()
        });
        put(bytes);
    }
}
