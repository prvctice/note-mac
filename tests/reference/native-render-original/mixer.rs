//! Prepared shared graph and small ordered render-thread controls. Core owns
//! product defaults, strip ranges/dB policy and immutable source destinations.
use super::*;
use note_dsp::{
    biquad::Kind,
    convolver::{Convolver, Impulse, Prepared},
    mixer::{Configuration, Mixer, Monitor},
    strip::{Band, Field, Parameters},
};
#[derive(Clone, Copy, Debug)]
pub enum MixerControl {
    Sound {
        volume: f64,
        reverb: f64,
    },
    Warm(Instrument),
    Strips {
        values: [Parameters; TRACKS as usize + 1],
        initial: bool,
    },
    Strip {
        strip: usize,
        field: Field,
        value: f64,
    },
}
pub(super) fn prepare(rate: u32) -> Result<Mixer, String> {
    let defaults = note_core::app_settings::InstrumentDefaults::default();
    let bands = note_core::mixer::BANDS.map(|b| Band {
        kind: match b.kind {
            "lowshelf" => Kind::Lowshelf,
            "peaking" => Kind::Peaking,
            "highshelf" => Kind::Highshelf,
            _ => unreachable!("Core mixer band"),
        },
        frequency: b.frequency,
        q: b.q.unwrap_or(1.0),
    });
    let room = Convolver::new(
        Prepared::new(Impulse::room(rate as f64, true).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut graph = Mixer::new(
        Configuration {
            rate: rate as f64,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); TRACKS as usize],
            master: Parameters::default(),
            reverb: defaults.reverb,
            monitor: Monitor {
                volume: defaults.volume,
                muted: true,
            },
        },
        room,
    )
    .map_err(|e| e.to_string())?;
    graph.warm(Instrument::Glass);
    Ok(graph)
}
impl Renderer {
    pub(super) fn mixer_control(&mut self, control: MixerControl) -> Result<(), note_dsp::Error> {
        match control {
            MixerControl::Strips { values, initial } => {
                self.mixer
                    .set_strips(&values, note_core::mixer::RAMP, initial)
            }
            MixerControl::Sound { volume, reverb } => {
                if !volume.is_finite()
                    || !(0.0..=1.0).contains(&volume)
                    || !reverb.is_finite()
                    || !(0.0..=1.0).contains(&reverb)
                {
                    return Err(note_dsp::Error::InvalidParameter);
                }
                self.mixer.set_volume(volume)?;
                self.mixer.set_reverb(reverb)
            }
            MixerControl::Warm(instrument) => {
                self.mixer.warm(instrument);
                Ok(())
            }
            MixerControl::Strip {
                strip,
                field,
                value,
            } => self
                .mixer
                .set_strip(strip, field, value, note_core::mixer::RAMP),
        }
    }
    pub(super) fn start_routed(
        &mut self,
        command: Command,
        destination: usize,
        instrument: Instrument,
    ) -> Result<(), note_dsp::Error> {
        // Reject geometry before admitting a voice. All mixer parameters/bands
        // are already validated, so activating an admitted route cannot fail.
        if destination > TRACKS as usize {
            return Err(note_dsp::Error::InvalidParameter);
        }
        self.engine.start_routed(command, destination)?;
        self.mixer.activate(destination, instrument)
    }
}
