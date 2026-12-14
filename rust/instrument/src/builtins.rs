//! The nine built-in instruments as the app plays them: the bundled
//! definitions compiled once, each on the instrument bus with its id's
//! number (`Instrument::code`), plus what a host needs around a note: the
//! engine preparation for all nine, the Organ registrations as variations,
//! and one start entry point that maps a built-in id to its compiled
//! definition.
//!
//! The external surface stays the instrument ids (`Instrument`, its codes
//! and string ids). `Instrument` is only an id here; how a voice sounds,
//! routes and shares its instrument scope comes from the compiled
//! definition and the [`Route`] built from its bus.
use crate::compile::{compile, CompiledInstrument, ControlValues, Family, KeyContext};
use crate::error::DefinitionError;
use note_dsp::instrument::{BusProfile, Instrument, COUNT};
use note_dsp::organ::{Options, Registration};
use note_dsp::organ_cabinet::{Chorus, Speed};
use note_dsp::{Error as DspError, InstrumentEngine, Route, VoiceId, VoiceParams};

/// The Organ registrations by `Registration` code, as variation names.
pub const REGISTRATIONS: [&str; 4] = ["original", "jazz", "gospel", "mellow"];

/// A built-in voice start: the host's note-start decisions beyond the
/// voice parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Start with cached resources (a sampled voice attaches its resident
    /// recordings now). Tonewheel voices play dry, as a lone key, with the
    /// default registration.
    Ready,
    /// A sampled voice whose recordings are attached later
    /// (`InstrumentEngine::attach_piano_sources`).
    Pending,
    /// A tonewheel voice: the registration and the first-key decision
    /// (`Options::percussion`), playing into the cabinet of the route's
    /// destination.
    Organ(Options),
}

/// The nine compiled built-ins, by bus id.
#[derive(Clone, Debug)]
pub struct Builtins {
    instruments: Vec<CompiledInstrument>,
    defaults: Vec<ControlValues>,
    registrations: [ControlValues; 4],
}

/// Instrument bus id of a built-in.
pub fn bus(instrument: Instrument) -> usize {
    instrument.code() as usize
}
/// Where a built-in voice plays: `destination` on its bus.
pub fn route(instrument: Instrument, destination: usize) -> Route {
    Route {
        destination,
        bus: bus(instrument),
    }
}

impl Builtins {
    /// Compile the nine bundled definitions (parsing, validation, probes and
    /// the cost budget). Ordinary-thread work: hosts do it once, before
    /// any note.
    pub fn compile() -> Result<Self, DefinitionError> {
        let mut instruments = Vec::with_capacity(COUNT);
        for code in 0..COUNT as u32 {
            let id = Instrument::from_code(code).expect("built-in code").id();
            let source = crate::bundled(id).expect("bundled built-in");
            instruments.push(compile(source)?);
        }
        let defaults = instruments.iter().map(|i| i.default_controls()).collect();
        let organ = &instruments[bus(Instrument::Organ)];
        let registrations = REGISTRATIONS.map(|name| {
            let mut controls = organ.default_controls();
            organ
                .apply_variation(&mut controls, name)
                .expect("the Organ definition has every registration");
            controls
        });
        Ok(Self {
            instruments,
            defaults,
            registrations,
        })
    }
    /// The compiled definition of a built-in id.
    pub fn get(&self, instrument: Instrument) -> &CompiledInstrument {
        &self.instruments[bus(instrument)]
    }
    /// Each bus's post-voice processing, by bus id (the mixer's buses).
    pub fn bus_profiles(&self) -> [BusProfile; COUNT] {
        std::array::from_fn(|i| self.instruments[i].bus_profile())
    }
    /// The Organ's macro and value settings for a registration.
    pub fn registration(&self, registration: Registration) -> &ControlValues {
        &self.registrations[registration as usize]
    }
    /// The registration an app `organRegistration` name selects: the Organ
    /// definition's variation of that name; unknown names keep the
    /// definition's defaults (original).
    pub fn organ_registration(&self, name: &str) -> Registration {
        REGISTRATIONS
            .iter()
            .position(|n| *n == name)
            .and_then(|i| Registration::from_code(i as u32))
            .unwrap_or(Registration::Original)
    }
    /// The scanner chorus an app `organChorus` name selects
    /// (`Command::OrganChorus`); unknown names take the Organ definition's
    /// default setting.
    pub fn organ_chorus(&self, name: &str) -> Chorus {
        crate::compile::chorus_setting(name).unwrap_or_else(|| self.cabinet().default_chorus)
    }
    /// The rotary speed an app `rotary` name selects (`Command::OrganSpeed`);
    /// unknown names take the Organ definition's default speed.
    pub fn organ_speed(&self, name: &str) -> Speed {
        crate::compile::rotary_speed(name).unwrap_or_else(|| self.cabinet().default_speed)
    }
    fn cabinet(&self) -> note_dsp::organ_cabinet::Profile {
        self.get(Instrument::Organ)
            .cabinet_profile()
            .expect("the Organ definition has a cabinet")
    }
    /// Host noise uniforms (in [0, 1)) [`Self::prepare`] needs at `rate`:
    /// the bursts with `random: "host"` (Rhodes's hammer).
    pub fn noise_frames(&self, rate: f64) -> usize {
        self.instruments.iter().map(|i| i.noise_frames(rate)).sum()
    }
    /// Prepare an engine for every built-in before rendering: tables, the
    /// tine and string banks with their bursts (`uniforms`, exactly
    /// [`Self::noise_frames`] of them, feed the host-noise bursts in bus
    /// order), the Organ bank and `organ_destinations` cabinets on the
    /// Organ's bus.
    pub fn prepare<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        uniforms: &[f64],
        organ_destinations: usize,
    ) -> Result<(), DspError> {
        if uniforms.len() != self.noise_frames(engine.sample_rate()) {
            return Err(DspError::InvalidParameter);
        }
        let mut offset = 0;
        for (bus, instrument) in self.instruments.iter().enumerate() {
            if instrument.family() == Family::Tonewheel {
                instrument.prepare_organ(engine, organ_destinations, bus)?;
            } else {
                let count = instrument.noise_frames(engine.sample_rate());
                instrument.prepare(engine, &uniforms[offset..offset + count])?;
                offset += count;
            }
        }
        Ok(())
    }
    /// The recordings a sampled built-in's note plays (what a host loads):
    /// the compiled voice's plan. Refused for other families.
    pub fn sample_plan(
        &self,
        instrument: Instrument,
        rate: f64,
        params: VoiceParams,
    ) -> Result<note_dsp::piano::Plan, DspError> {
        let index = bus(instrument);
        self.instruments[index]
            .sampled_profile(rate, &params, &self.defaults[index])
            .map(|profile| profile.plan)
    }
    /// The voice-envelope profile the shared logical controller reads for a
    /// built-in note (attack, level, release, source identities and
    /// detunes), plus whether its cleanup has a detach step: a voice with a
    /// tremolo, a modulated detune or an Organ key detaches its modulation
    /// (or key) before it is cleaned. Ordinary-thread data; the renderer
    /// builds the same profile when the voice starts.
    pub fn envelope(
        &self,
        instrument: Instrument,
        rate: f64,
        params: VoiceParams,
        organ: Options,
    ) -> Result<(note_dsp::instrument::InstrumentProfile, bool), DspError> {
        let index = bus(instrument);
        let compiled = &self.instruments[index];
        let controls = match compiled.family() {
            Family::Tonewheel => self.registration(organ.registration),
            _ => &self.defaults[index],
        };
        compiled.voice_envelope(rate, &params, controls, organ.percussion)
    }
    /// Start a built-in voice at `destination` on the built-in's bus.
    /// Allocation-free; suitable on the audio thread.
    pub fn start<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        instrument: Instrument,
        params: VoiceParams,
        start: Start,
        destination: usize,
    ) -> Result<(), DspError> {
        let index = bus(instrument);
        let compiled = &self.instruments[index];
        let route = route(instrument, destination);
        match start {
            Start::Ready => compiled.start(engine, id, params, &self.defaults[index], route),
            Start::Pending => {
                compiled.start_pending(engine, id, params, &self.defaults[index], route)
            }
            Start::Organ(options) => compiled.start_keyed(
                engine,
                id,
                params,
                self.registration(options.registration),
                KeyContext {
                    first_key: options.percussion,
                    trigger: None,
                    destination: Some(destination),
                },
                route,
            ),
        }
    }
}
