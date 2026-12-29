//! Prepared shared graph and small ordered render-thread controls. Core owns
//! product defaults, strip ranges/dB policy and immutable source destinations.
use super::*;
use note_dsp::{
    biquad::Kind,
    chain::ParamSet,
    convolver::{Convolver, Impulse, Prepared},
    instrument::BusProfile,
    mixer::{BeatGrid, Configuration, Mixer, Monitor},
    strip::{Band, Field, Parameters},
};
#[derive(Clone, Copy, Debug)]
pub enum MixerControl {
    VolumeLanes([f32; note_dsp::mixer::RACKS]),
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
    /// Set parameters of a custom plan's bus chain (by flat index; the
    /// host's `note_instrument::ChainControls::take_updates`). A batch for
    /// a plan that is no longer the slot's current one is acknowledged
    /// `Stale` and ignored.
    Chain {
        slot: usize,
        generation: u64,
        set: ParamSet,
    },
    /// Set parameters of the song environment published as `layout`
    /// (`CommandPort::set_environment`); `Stale` when another (or none)
    /// runs.
    EnvironmentParams {
        layout: u64,
        set: ParamSet,
    },
    /// Set parameters of track `track`'s sound slot chain published as
    /// `layout` (`TrackSound::layout`); `Stale` when another (or none)
    /// runs, so a batch for a chain the renderer refused or replaced is
    /// never applied to the wrong one.
    TrackParams {
        track: usize,
        layout: u64,
        set: ParamSet,
    },
    /// Follow the transport's beat grid for `beat` keys (`None` when the
    /// transport stops); the click may be muted.
    Beat(Option<BeatGrid>),
    /// Acknowledges a song environment publication
    /// (`CommandPort::set_environment`); refused when sent as a control.
    Environment,
    /// Route track `track`'s audio input (`InputBuses::tracks`) into its
    /// strip. Sent once, when the track first becomes an audio track.
    Input {
        track: usize,
    },
    /// Acknowledges an audio track's attitude chain
    /// (`CommandPort::set_input_chain`); refused when sent as a control.
    InputChain {
        track: usize,
    },
    /// What a track (or, at `note_dsp::mixer::DRUM_SEND`, the drums) sends
    /// into the song's room: `plain` from a bus that takes the room, `own`
    /// from one with an environment of its own. Sent for each track once
    /// its amount is its own; until then it takes [`Self::Sound`]'s.
    Room {
        slot: usize,
        plain: f64,
        own: f64,
    },
    /// The drums' strip: a fader (linear `gain`, `pan` −1…1) after the bus
    /// of custom plan `slot` at `generation` (the song's kit), or off
    /// (`None`). `Stale` when that plan is not the slot's current one.
    BusFader {
        plan: Option<(usize, u64)>,
        gain: f64,
        pan: f64,
        cut: f64,
    },
    /// Set parameters of the rack at `place` published as `layout`
    /// (`CommandPort::set_rack`); `Stale` when another (or none) runs.
    RackParams {
        place: note_dsp::mixer::RackPlace,
        layout: u64,
        set: ParamSet,
    },
    /// Switch unit `block` of the rack at `place` (published as `layout`)
    /// on or off: a click-free crossfade, a reverb or echo rings out.
    RackEnabled {
        place: note_dsp::mixer::RackPlace,
        layout: u64,
        block: u8,
        on: bool,
    },
    /// Acknowledges a rack publication (`CommandPort::set_rack`); refused
    /// when sent as a control.
    Rack {
        place: note_dsp::mixer::RackPlace,
    },
}
/// One strip control as the renderer takes it (a change the host's mixer
/// kept: `note_core::mixer::strip_change`): the level as a linear gain, the
/// rest as they are. Both hosts' one mapping.
pub fn strip_control(strip: usize, key: note_core::mixer::Key, value: f64) -> MixerControl {
    use note_core::mixer::Key;
    // The room amount is a send, not a part of the strip's own chain; set
    // by hand it applies to whatever the track plays.
    if key == Key::Reverb {
        return MixerControl::Room {
            slot: strip,
            plain: value,
            own: value,
        };
    }
    MixerControl::Strip {
        strip,
        field: match key {
            Key::Level => Field::Gain,
            Key::Pan => Field::Pan,
            Key::Low => Field::Low,
            Key::Mid => Field::Mid,
            Key::High => Field::High,
            Key::Reverb => unreachable!("sent as MixerControl::Room"),
            Key::LowCut => Field::LowCut,
        },
        value: if key == Key::Level {
            note_core::mixer::gain(value)
        } else {
            value
        },
    }
}
/// A whole mixer's strips as the renderer takes them
/// (`MixerControl::Strips`): each strip's linear gain, its pan (the master:
/// centre) and its three EQ gains.
pub fn strip_parameters(state: &note_core::mixer::MixerState) -> [Parameters; TRACKS as usize + 1] {
    std::array::from_fn(|i| strip_values(&state.strips()[i]))
}
/// One strip's values as the renderer takes them ([`strip_parameters`]).
pub fn strip_values(s: &note_core::mixer::Strip) -> Parameters {
    Parameters {
        gain: note_core::mixer::gain(s.level),
        pan: s.pan.unwrap_or(0.0),
        eq: [s.low, s.mid, s.high],
        cut: s.low_cut,
    }
}
/// `Shared::spectrum_strip` for the strip the Mixer's display analyses (a
/// track, or the master at `TRACKS`); [`NO_SPECTRUM`] for none.
pub fn spectrum_request(strip: Option<usize>) -> u32 {
    strip
        .filter(|&s| s <= TRACKS as usize)
        .map_or(NO_SPECTRUM, |s| s as u32)
}
/// A live spectrum band as the page is told it: its dBFS, none for silence
/// (at or under `note_dsp::spectrum::FLOOR`).
pub fn spectrum_band(db: f32) -> Option<f64> {
    (db > note_dsp::spectrum::FLOOR).then_some(f64::from(db))
}
/// The audio-input buses' processing until a chain is configured there:
/// unity gain, no filter and a 1:1 compressor. On the website's graph the
/// compressor keeps the shared bus look-ahead so audio stays aligned with
/// the instruments; the aligned (desktop) mixer runs a ratio-1 bus without
/// look-ahead and pads it instead, so a track's attitude chain spends the
/// look-ahead's budget rather than adding to it.
pub fn input_profile() -> BusProfile {
    BusProfile {
        input_gain: 1.0,
        lowpass: None,
        compressor: note_dsp::compressor::Parameters {
            threshold: 0.0,
            knee: 0.0,
            ratio: 1.0,
            attack: 0.003,
            release: 0.25,
        },
        output_gain: 1.0,
    }
}
/// The desktop renderer's mixer options (`Renderer::desktop`): aligned
/// paths and the output limiter.
pub(crate) const DESKTOP: note_dsp::mixer::Options = note_dsp::mixer::Options {
    aligned: true,
    limiter: true,
};
/// Seam B: frames from a scheduled music frame to the monitor and capture
/// taps at `rate` (the instrument look-ahead plus the desktop's output
/// limiter): where
/// the aligned (desktop) renderer's click lane and every bus meet while no
/// chain's latency exceeds the look-ahead (`Shared::monitor_latency` is the
/// live value, `note_dsp::mixer::Mixer::bus_latency` a bus's). 0 for a rate
/// no renderer runs at.
pub fn monitor_latency_frames(rate: u32) -> u64 {
    note_dsp::compressor::Compressor::new(f64::from(rate), input_profile().compressor)
        .map_or(0, |c| {
            (c.latency_frames()
                + note_dsp::mixer::output_latency_frames(f64::from(rate), DESKTOP))
                as u64
        })
}
pub(super) fn prepare(
    rate: u32,
    frame: u64,
    builtins: &Builtins,
    options: note_dsp::mixer::Options,
    mix: note_dsp::mixer::Mix,
) -> Result<Mixer, String> {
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
    let mut graph = Mixer::with_mix(
        Configuration {
            rate: rate as f64,
            frame,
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
        &builtins.bus_profiles(),
        options,
        mix,
    )
    .map_err(|e| e.to_string())?;
    for track in 0..TRACKS as usize {
        graph
            .configure_bus(
                note_dsp::instrument::input_bus(track),
                input_profile(),
                None,
            )
            .map_err(|(e, _)| e.to_string())?;
    }
    graph.warm(builtins::bus(Instrument::Glass));
    Ok(graph)
}
impl Renderer {
    pub(super) fn mixer_control(
        &mut self,
        control: MixerControl,
    ) -> Result<Applied, note_dsp::Error> {
        match control {
            MixerControl::Chain {
                slot,
                generation,
                set,
            } => match self.plan_bus(slot, generation) {
                Some(bus) => {
                    self.mixer.set_chain_params(bus, &set)?;
                    // The bus drains for its chain's tail as it is now.
                    let tail = self.mixer.chain(bus).map_or(0, |c| c.tail_frames());
                    self.plans.set_tail(bus, tail);
                    Ok(Applied::Ok)
                }
                None => Ok(Applied::Stale),
            },
            MixerControl::EnvironmentParams { layout, set } => {
                if self.mixer.environment().is_some() && layout == self.environment_layout {
                    self.mixer.set_environment_params(&set).map(|_| Applied::Ok)
                } else {
                    Ok(Applied::Stale)
                }
            }
            MixerControl::TrackParams { track, layout, set } => {
                let bus = note_dsp::instrument::input_bus(track);
                if track < TRACKS as usize
                    && self.mixer.chain(bus).is_some()
                    && layout == self.track_layouts[track]
                {
                    self.mixer.set_chain_params(bus, &set).map(|_| Applied::Ok)
                } else {
                    Ok(Applied::Stale)
                }
            }
            MixerControl::VolumeLanes(values) => self.mixer.set_volume_lanes(values).map(|_| Applied::Ok),
            MixerControl::Beat(grid) => self.mixer.set_beat(grid).map(|_| Applied::Ok),
            MixerControl::BusFader { plan, gain, pan, cut } => {
                let bus = match plan {
                    Some((slot, generation)) => match self.plan_bus(slot, generation) {
                        Some(bus) => Some(bus),
                        None => return Ok(Applied::Stale),
                    },
                    None => None,
                };
                self.mixer
                    .set_bus_fader(bus, gain, pan, note_core::mixer::RAMP)
                    .and_then(|_| self.mixer.set_bus_low_cut(cut, note_core::mixer::RAMP))
                    .map(|_| Applied::Ok)
            }
            MixerControl::RackParams { place, layout, set } => {
                if self.rack_runs(place, layout) {
                    self.mixer.set_rack_params(place, &set).map(|_| Applied::Ok)
                } else {
                    Ok(Applied::Stale)
                }
            }
            MixerControl::RackEnabled {
                place,
                layout,
                block,
                on,
            } => {
                if self.rack_runs(place, layout) {
                    self.mixer
                        .set_rack_enabled(place, usize::from(block), on)
                        .map(|_| Applied::Ok)
                } else {
                    Ok(Applied::Stale)
                }
            }
            MixerControl::Environment
            | MixerControl::InputChain { .. }
            | MixerControl::Rack { .. } => {
                Err(note_dsp::Error::InvalidParameter)
            }
            other => self.mixer_setting(other).map(|_| Applied::Ok),
        }
    }
    fn mixer_setting(&mut self, control: MixerControl) -> Result<(), note_dsp::Error> {
        match control {
            MixerControl::Room { slot, plain, own } => self.mixer.set_room_send(slot, plain, own),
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
                self.mixer.warm(builtins::bus(instrument));
                Ok(())
            }
            MixerControl::Strip {
                strip,
                field,
                value,
            } => self
                .mixer
                .set_strip(strip, field, value, note_core::mixer::RAMP),
            MixerControl::Input { track } => {
                if track >= TRACKS as usize {
                    return Err(note_dsp::Error::InvalidParameter);
                }
                if !self.inputs[track] {
                    self.mixer
                        .activate(track, note_dsp::instrument::input_bus(track))?;
                    self.inputs[track] = true;
                }
                Ok(())
            }
            _ => unreachable!("handled by mixer_control"),
        }
    }
    /// Start a built-in voice from its compiled definition at
    /// `destination` on the built-in's bus.
    pub(super) fn start_routed(
        &mut self,
        id: VoiceId,
        instrument: Instrument,
        params: GlassParams,
        start: Start,
        destination: usize,
    ) -> Result<(), note_dsp::Error> {
        // Reject geometry before admitting a voice. All mixer parameters/bands
        // are already validated, so activating an admitted route cannot fail.
        if destination > TRACKS as usize {
            return Err(note_dsp::Error::InvalidParameter);
        }
        self.builtins
            .start(&mut self.engine, id, instrument, params, start, destination)?;
        self.mixer
            .activate(destination, builtins::bus(instrument))?;
        self.sound_note_on(destination, &params);
        Ok(())
    }
}
