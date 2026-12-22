//! One prepared NOTE suite per processor. No device I/O or shared playback state.
//! The host serializes access and splits the audio block at MIDI timestamps.
mod catalog;
mod loaded;

use catalog::{CONTROLS, LOADED, PATCHES};
pub use loaded::Source;
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_dsp::chain::{Chain, Keys};
use note_dsp::compressor::Compressor;
use note_dsp::instrument::BusProfile;
use note_dsp::piano::{Bindings, Key as SampleKey, PreparedSample, SampleToken};
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::chain::{ImpulseResolver, NoFiles};
use note_instrument::{
    compile, live::Outcome, suite, voice_params, ChainControls, CompiledInstrument, ControlValues,
    Family, Field, Plan, Plans, SoundOverrides, CONTROL_NAMES,
};
use std::ffi::c_char;

const POLYPHONY: usize = 32;
type Engine = InstrumentEngine<POLYPHONY>;

/// The stock bus minus track and master processing, which belong to the DAW.
struct Bus {
    bus: usize,
    profile: BusProfile,
    compressor: Compressor,
    lowpass: Option<[Biquad; 2]>,
    /// An instrument made without effects has no chain.
    chain: Option<Box<Chain>>,
    mapping: Option<ChainControls>,
    values: ControlValues,
    controls: [f32; CONTROLS],
    base: VoiceParams,
    pad: Vec<[f32; 2]>,
    position: usize,
}

impl Bus {
    fn new(
        rate: f64,
        engine: &mut Engine,
        plans: &mut Plans,
        slot: usize,
        compiled: CompiledInstrument,
        defaults: [f32; CONTROLS],
        files: &dyn ImpulseResolver,
    ) -> Option<Self> {
        let values = compiled.default_controls();
        let base = voice_params(&compiled, VoiceParams::default(), SoundOverrides::default());
        let mapping = compiled.chain().map(|c| ChainControls::new(c, rate));
        // A fixed sequence makes two exports of the same take reproducible.
        let noise: Vec<_> = (0..compiled.noise_frames(rate))
            .map(|i| (i as f64 * 0.618_033_988_749_895).fract())
            .collect();
        let plan = Plan::with_chain(slot, 1, compiled, rate, &noise, None, files).ok()?;
        let mut bound = None;
        plans.install(engine, Box::new(plan), &mut |outcome| {
            if let Outcome::Bound {
                bus,
                profile,
                chain,
                ..
            } = outcome
            {
                bound = Some((bus, profile, chain));
            }
        });
        let (bus, profile, chain) = bound?;
        let lowpass = profile
            .lowpass
            .map(|hz| {
                Coefficients::new(Kind::Lowpass, rate, hz, 1.0, 0.0).map(|c| [Biquad::new(c); 2])
            })
            .transpose()
            .ok()?;
        Some(Self {
            bus,
            profile,
            compressor: Compressor::new(rate, profile.compressor).ok()?,
            lowpass,
            chain,
            mapping,
            values,
            controls: defaults,
            base,
            pad: Vec::new(),
            position: 0,
        })
    }
    fn latency(&self) -> usize {
        self.compressor.latency_frames() + self.chain.as_ref().map_or(0, |c| c.latency())
    }
    fn clear(&mut self) {
        self.compressor.reset();
        if let Some(filters) = &mut self.lowpass {
            for filter in filters {
                filter.reset();
            }
        }
        if let Some(chain) = &mut self.chain {
            chain.reset();
        }
        self.pad.fill([0.; 2]);
        self.position = 0;
    }
    fn sample(&mut self, mut s: [f32; 2], attack: f32) -> [f32; 2] {
        s = s.map(|x| x * self.profile.input_gain as f32);
        if let Some(filters) = &mut self.lowpass {
            for (x, f) in s.iter_mut().zip(filters) {
                *x = f.process(*x);
            }
        }
        s = self
            .compressor
            .process(s)
            .map(|x| x * self.profile.output_gain as f32);
        if let Some(chain) = &mut self.chain {
            s = chain.process(
                s,
                &Keys {
                    notes: attack,
                    ..Keys::NONE
                },
            );
        }
        if !self.pad.is_empty() {
            std::mem::swap(&mut s, &mut self.pad[self.position]);
            self.position = (self.position + 1) % self.pad.len();
        }
        s
    }
}

/// A mono (glide) voice keeps the most recent 128 presses in order.
/// Lifting the active pitch slides back to the last key still held.
struct Mono {
    notes: [u8; 128],
    len: usize,
}

impl Mono {
    fn push(&mut self, note: u8) {
        if self.len == self.notes.len() {
            self.notes.copy_within(1.., 0);
            self.len -= 1;
        }
        self.notes[self.len] = note;
        self.len += 1;
    }
    fn remove(&mut self, note: u8) -> Option<u8> {
        let index = self.notes[..self.len].iter().position(|n| *n == note)?;
        self.notes.copy_within(index + 1..self.len, index);
        self.len -= 1;
        self.notes[..self.len].last().copied()
    }
}

struct Key {
    id: VoiceId,
    channel: u8,
    key: u8,
    mono: Option<Mono>,
    held: bool,
    released: bool,
    cleanup_frame: u64,
    params: VoiceParams,
}

pub struct Player {
    engine: Box<Engine>,
    plans: Plans,
    buses: Vec<Bus>,
    latency: u32,
    selected: usize,
    keys: [Option<Key>; POLYPHONY],
    counter: u32,
    pedal: [bool; 16],
    bends: [f64; 16],
    attack: f32,
    remaining: u64,
    /// The family of the loaded instrument, when there is one.
    loaded: Option<Family>,
}

impl Player {
    fn new(rate: f64) -> Option<Self> {
        Self::build(rate, None)
    }
    /// The stock instruments, and `source` in the loaded seat.
    fn build(rate: f64, source: Option<&Source>) -> Option<Self> {
        if !(22050.0..=192000.0).contains(&rate) {
            return None;
        }
        let mut engine = Engine::boxed(rate).ok()?;
        engine.prepare_routing(1).ok()?;
        engine.prepare_waveforms().ok()?;
        engine.prepare_resonator_voices().ok()?;
        engine.prepare_bowed_voices().ok()?;
        engine.prepare_partial_voices().ok()?;
        engine.prepare_organ_with(None).ok()?;
        // Allocates scopes and burst storage used by the plan-specific
        // hammer and key-click bursts. Never bind plans while playing.
        let rhodes = compile(note_instrument::bundled("rhodes")?).ok()?;
        rhodes
            .prepare(&mut engine, &vec![0.5; rhodes.noise_frames(rate)])
            .ok()?;
        // Banks only a loaded instrument needs.
        let loaded = source.map(|source| source.compiled.family());
        match loaded {
            Some(Family::Strings | Family::Percussion) => {
                source?.compiled.prepare(&mut engine, &[]).ok()?;
            }
            Some(Family::Sampled) => {
                engine.prepare_piano_resources().ok()?;
                for (i, pcm) in source?.samples(rate)?.into_iter().enumerate() {
                    engine
                        .install_piano_sample(PreparedSample {
                            token: sample_token(i),
                            key: SampleKey::zone(u8::try_from(i).ok()?),
                            pcm,
                        })
                        .ok()?;
                }
            }
            _ => (),
        }
        let mut plans = Plans::new(rate);
        let mut buses = Vec::with_capacity(PATCHES.len());
        for (slot, patch) in PATCHES.iter().enumerate() {
            let compiled = compile(suite(patch.id)?).ok()?;
            buses.push(Bus::new(
                rate,
                &mut engine,
                &mut plans,
                slot,
                compiled,
                patch.defaults,
                &NoFiles,
            )?);
        }
        if let Some(source) = source {
            buses.push(Bus::new(
                rate,
                &mut engine,
                &mut plans,
                LOADED,
                source.compiled.clone(),
                source.defaults,
                &loaded::Impulses(source, rate),
            )?);
        }
        // Give the host one latency for the lifetime of the instance.
        // Shorter paths are delayed to match the longest stock chain.
        let latency = buses.iter().map(Bus::latency).max()?;
        for b in &mut buses {
            b.pad.resize(latency - b.latency(), [0.; 2]);
        }
        Some(Self {
            engine,
            plans,
            buses,
            latency: latency as u32,
            selected: catalog::STUDIO,
            keys: [const { None }; POLYPHONY],
            counter: 0,
            pedal: [false; 16],
            bends: [0.; 16],
            attack: 0.,
            remaining: 0,
            loaded,
        })
    }
    fn reset(&mut self) {
        for k in self.keys.iter_mut().filter_map(Option::take) {
            let _ = self.engine.command(Command::Clean { id: k.id });
        }
        self.engine.set_sustain(false);
        self.pedal.fill(false);
        self.bends.fill(0.);
        self.attack = 0.;
        self.remaining = 0;
        if let Some(bus) = self.buses.get_mut(self.selected) {
            bus.clear();
        }
    }
    fn select(&mut self, index: usize) {
        // The loaded seat can be chosen while empty: it is silent, so another
        // instrument never stands in for a missing one.
        if index > LOADED || index == self.selected {
            return;
        }
        self.reset();
        self.selected = index;
        if let Some(patch) = PATCHES.get(index) {
            self.controls(patch.defaults);
        }
    }
    fn controls(&mut self, values: [f32; CONTROLS]) {
        let Some(b) = self.buses.get_mut(self.selected) else {
            return;
        };
        if values == b.controls || !values.iter().all(|f| f.is_finite()) {
            return;
        }
        b.controls = values.map(|v| v.clamp(0., 1.));
        let Some((plan, _)) = self.plans.current(self.selected) else {
            return;
        };
        let c = plan.compiled();
        let chain = c.chain().zip(b.mapping.as_mut());
        // Phase 77 exposes the four native effect axes directly. The fifth
        // knob spans its release range, with NOTE's 700 ms at the midpoint.
        if c.id() == "note-phase-77" {
            let [x, y, u, v, r, _] = b.controls.map(f64::from);
            if let Some((chain, mapping)) = chain {
                mapping.set_axes(chain, Field::Attitude, x, y);
                mapping.set_axes(chain, Field::Environment, u, v);
            }
            b.base.release = if r <= 0.5 {
                0.05 + r * 1.3
            } else {
                0.7 + (r - 0.5)
            };
        } else {
            for (name, value) in CONTROL_NAMES.into_iter().zip(b.controls) {
                // Asking for a control it lacks would build an error message
                // on the audio thread.
                if c.macros()
                    .iter()
                    .any(|m| m.name == name && m.is_player_control())
                {
                    let _ = c.set_macro(&mut b.values, name, value.into());
                }
            }
            if let Some((chain, mapping)) = chain {
                mapping.set_macros(chain, b.values.macros());
            }
        }
        if let Some((mapping, chain)) = b.mapping.as_mut().zip(b.chain.as_mut()) {
            mapping.take_updates(&mut |set| {
                chain.apply(&set);
            });
        }
        for k in self.keys.iter().flatten() {
            let _ = self.plans.live(
                &mut self.engine,
                k.id,
                self.selected,
                1,
                &k.params,
                &b.values,
            );
        }
    }
    fn reap(&mut self) {
        for slot in &mut self.keys {
            if let Some(k) = slot {
                if self.engine.frame() >= k.cleanup_frame
                    || self
                        .engine
                        .state(k.id)
                        .is_none_or(|s| s.ended || s.source_ended)
                {
                    let _ = self.engine.command(Command::Clean { id: k.id });
                    *slot = None;
                }
            }
        }
    }
    fn on(&mut self, channel: u8, key: u8, velocity: u8) {
        self.reap();
        let Some(b) = self.buses.get(self.selected) else {
            return;
        };
        let params = VoiceParams {
            midi: key as f64,
            velocity: velocity as f64 / 127.,
            start_time: self.engine.current_time(),
            ..b.base
        };
        // Match NOTE's voice policy: switching Glide on or off changes the
        // next note, without cutting existing voices or retriggering chords.
        let mono = self
            .plans
            .current(self.selected)
            .and_then(|(plan, _)| {
                plan.compiled()
                    .mono(self.engine.sample_rate(), &params, &b.values)
                    .ok()
            })
            .unwrap_or(false);
        if mono {
            for k in self
                .keys
                .iter_mut()
                .flatten()
                .filter(|k| k.channel == channel && k.held)
            {
                if let Some(notes) = &mut k.mono {
                    let next = VoiceParams {
                        midi: params.midi,
                        ..k.params
                    };
                    if self
                        .plans
                        .legato(&mut self.engine, k.id, self.selected, 1, &next, &b.values)
                        .is_ok()
                    {
                        notes.push(key);
                        k.params = next;
                        k.key = key;
                        return;
                    }
                }
            }
        }
        let index = self
            .keys
            .iter()
            .position(Option::is_none)
            .unwrap_or_else(|| {
                self.keys
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, slot)| slot.as_ref().map(|k| (!k.released, k.held, k.id.0)))
                    .map_or(0, |(i, _)| i)
            });
        if let Some(old) = self.keys[index].take() {
            let _ = self.engine.command(Command::Clean { id: old.id });
        }
        self.counter = self.counter.wrapping_add(1);
        let id = VoiceId(self.counter);
        if let Some(levels) = b.chain.as_ref().and_then(|c| c.drawbar_levels()) {
            let _ = self.engine.set_bus_drawbars(b.bus, levels);
        }
        // A recorded instrument's note waits for the recordings it names.
        let mut sources = None;
        if self.selected == LOADED && self.loaded == Some(Family::Sampled) {
            let Some(profile) = self.plans.current(LOADED).and_then(|(plan, _)| {
                plan.compiled()
                    .sampled_profile(self.engine.sample_rate(), &params, &b.values)
                    .ok()
            }) else {
                return;
            };
            let mut bindings = Bindings::default();
            let layers = &profile.plan.layers[..profile.plan.required];
            for (token, layer) in bindings.0.iter_mut().zip(layers) {
                let zone = SampleKey {
                    root: profile.plan.root,
                    layer: layer.velocity,
                };
                *token = zone.zone_index().map(|i| sample_token(i.into()));
            }
            sources = Some(bindings);
        }
        let started = self
            .plans
            .start(
                &mut self.engine,
                id,
                self.selected,
                1,
                params,
                &b.values,
                sources.is_some(),
                0,
            )
            .is_ok()
            && sources.is_none_or(|bindings| {
                let attached = self.engine.attach_piano_sources(id, bindings).is_ok();
                if !attached {
                    let _ = self.engine.command(Command::Clean { id });
                }
                attached
            });
        if started {
            self.keys[index] = Some(Key {
                id,
                channel,
                key,
                mono: mono.then(|| {
                    let mut notes = Mono {
                        notes: [0; 128],
                        len: 0,
                    };
                    notes.push(key);
                    notes
                }),
                held: true,
                released: false,
                cleanup_frame: u64::MAX,
                params,
            });
            self.attack = self.attack.max(params.velocity as f32);
            let semitones = self.bends[channel as usize];
            if semitones != 0. {
                let _ = self.engine.command(Command::PitchBend { id, semitones });
            }
        }
    }
    fn release(&mut self, channel: u8, key: Option<u8>) {
        // One note-off consumes one matching note-on, oldest first.
        if let Some(pitch) = key {
            if let Some(k) = self
                .keys
                .iter_mut()
                .flatten()
                .filter(|k| {
                    k.held
                        && k.channel == channel
                        && (k.key == pitch
                            || k.mono
                                .as_ref()
                                .is_some_and(|stack| stack.notes[..stack.len].contains(&pitch)))
                })
                .min_by_key(|k| k.id.0)
            {
                if let Some(resume) = k.mono.as_mut().and_then(|notes| notes.remove(pitch)) {
                    if resume != k.key {
                        k.key = resume;
                        k.params.midi = resume.into();
                        let _ = self.plans.legato(
                            &mut self.engine,
                            k.id,
                            self.selected,
                            1,
                            &k.params,
                            &self.buses[self.selected].values,
                        );
                    }
                    return;
                }
                k.held = false;
            }
        }
        for k in self
            .keys
            .iter_mut()
            .flatten()
            .filter(|k| k.channel == channel)
        {
            if !k.held && !k.released && !self.pedal[channel as usize] {
                k.released = true;
                // Voices that leave retirement to the host: wait past their
                // envelope. Resonant piano strings and raised tines instead
                // finish on their own source end.
                let loaded = self.selected == LOADED;
                let hosted = if loaded {
                    // Only these finish on their own source end.
                    !matches!(self.loaded, Some(Family::Resonator | Family::Percussion))
                } else {
                    matches!(PATCHES[self.selected].id, "note-organ" | "note-phase-77")
                };
                if hosted {
                    if let Some((plan, _)) = self.plans.current(self.selected) {
                        let release =
                            plan.compiled()
                                .heard_release(k.params.release)
                                .unwrap_or(if loaded {
                                    k.params.release.max(1.0)
                                } else {
                                    1.0
                                });
                        k.cleanup_frame = self.engine.frame()
                            + ((release + 0.1) * self.engine.sample_rate()).ceil() as u64;
                        // As the app does: a tine whose felt the Pedal
                        // raises rings on past its release.
                        let ring = plan
                            .compiled()
                            .tine_profile(
                                self.engine.sample_rate(),
                                &k.params,
                                &self.buses[self.selected].values,
                            )
                            .ok()
                            .and_then(|profile| profile.ring_seconds())
                            .filter(|_| loaded);
                        if let Some(ring) = ring {
                            let end = (k.params.start_time + ring) * self.engine.sample_rate();
                            k.cleanup_frame = k.cleanup_frame.max(end.ceil() as u64);
                        }
                    }
                }
                let _ = self.engine.command(Command::Release { id: k.id, at: None });
            }
        }
    }
    fn bend(&mut self, channel: u8, semitones: f64) {
        self.bends[channel as usize] = semitones;
        for k in self
            .keys
            .iter()
            .flatten()
            .filter(|k| k.channel == channel && !k.released)
        {
            let _ = self.engine.command(Command::PitchBend {
                id: k.id,
                semitones,
            });
        }
    }
    fn event(&mut self, status: u8, a: u8, b: u8) {
        if a > 127 || b > 127 {
            return;
        }
        let ch = status & 15;
        match (status >> 4, a, b) {
            (9, key, vel) if vel > 0 => self.on(ch, key, vel),
            (8 | 9, key, _) => self.release(ch, Some(key)),
            (11, 64 | 121, _) => {
                let down = a == 64 && b >= 64;
                self.pedal[ch as usize] = down;
                self.engine.set_sustain(self.pedal.iter().any(|&p| p));
                if !down {
                    self.release(ch, None);
                }
                if a == 121 {
                    self.bend(ch, 0.);
                }
            }
            (11, 120, _) => self.reset(),
            (11, 123, _) => {
                for k in self.keys.iter_mut().flatten().filter(|k| k.channel == ch) {
                    k.held = false;
                }
                self.release(ch, None);
            }
            (14, lo, hi) => self.bend(ch, ((hi as f64 * 128. + lo as f64) - 8192.) / 4096.),
            _ => (),
        }
    }
    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.reap();
        let Some(b) = self.buses.get_mut(self.selected) else {
            l.fill(0.);
            r.fill(0.);
            return;
        };
        if self.keys.iter().any(Option::is_some) {
            self.remaining = (self.engine.sample_rate() * 10.) as u64;
        }
        if self.remaining == 0 {
            l.fill(0.);
            r.fill(0.);
            return;
        }
        if let Some(levels) = b.chain.as_ref().and_then(|c| c.drawbar_levels()) {
            let _ = self.engine.set_bus_drawbars(b.bus, levels);
        }
        let _ = self
            .engine
            .set_bus_motor(b.bus, b.chain.as_ref().and_then(|c| c.bar_motor()));
        let n = l.len().min(self.remaining as usize);
        // The wrapper has already split at the next timestamp. It is safe
        // for the resonator bank to process up to that event in batches.
        self.engine.set_render_end(self.engine.frame() + n as u64);
        if self.engine.process(&mut l[..n], &mut r[..n]).is_err() {
            self.reset();
            l.fill(0.);
            r.fill(0.);
            return;
        }
        let fade = (0.025 * self.engine.sample_rate()) as u64;
        for (i, (x, y)) in l[..n].iter_mut().zip(&mut r[..n]).enumerate() {
            let [left, right] = b.sample([*x, *y], std::mem::take(&mut self.attack));
            if !left.is_finite() || !right.is_finite() {
                self.reset();
                l.fill(0.);
                r.fill(0.);
                return;
            }
            // Fade any continuous tape noise before putting the idle bus to sleep.
            let remaining = self.remaining - i as u64;
            let gain = if remaining < fade {
                remaining as f32 / fade as f32
            } else {
                1.
            };
            *x = gain * left.clamp(-1., 1.);
            *y = gain * right.clamp(-1., 1.);
        }
        self.remaining -= n as u64;
        if self.remaining == 0 {
            b.clear();
            l[n..].fill(0.);
            r[n..].fill(0.);
        }
    }
}

/// Where zone `i`'s recording is held in the engine.
fn sample_token(zone: usize) -> SampleToken {
    SampleToken {
        slot: zone as u16 + 1,
        generation: 1,
    }
}

mod ffi;
pub use ffi::*;

#[cfg(test)]
mod tests;

// The editor's scene voices are the app's own. The core crate comes with the
// file reader, so its modules are used rather than compiled a second time.
use note_core::constellation_voices;
mod sky;
pub use sky::*;
