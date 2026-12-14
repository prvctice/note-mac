//! Copy the music owner's *due* note edges, before rendering or presentation.
//! The port lives in native-window. A slow consumer cannot grow this queue
//! indefinitely, block the audio callback, or leave a key down on overflow.
use super::{bus, Host};
use note_core::config::TRACK_COUNT;
use std::collections::VecDeque;

const CAPACITY: usize = 1024;
pub const DRUM_CHANNEL: u8 = 9; // MIDI wire channels are zero-based.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiOutEvent {
    On {
        channel: u8,
        key: u8,
        velocity: u8,
        voice: u32,
    },
    Off {
        key: u8,
        voice: u32,
        drum: bool,
    },
    Silence(u16),
    Overflow,
}

pub(super) struct Outbox {
    queue: VecDeque<MidiOutEvent>,
    muted: u16,
}
impl Outbox {
    fn push(&mut self, edge: MidiOutEvent) {
        if self.queue.len() == CAPACITY {
            self.queue.clear();
            self.queue.push_back(MidiOutEvent::Overflow);
        } else {
            self.queue.push_back(edge);
        }
    }

    fn on(&mut self, channel: u8, key: u8, velocity: f64, voice: u32) {
        if key > 127 || self.muted & (1 << channel) != 0 || !velocity.is_finite() || velocity <= 0.0
        {
            return;
        }
        self.push(MidiOutEvent::On {
            channel,
            key,
            velocity: (velocity * 127.).round().clamp(1., 127.) as u8,
            voice,
        });
    }
}

impl Host {
    pub fn set_midi_out(&mut self, enabled: bool) {
        self.midi_out = enabled.then(|| Outbox {
            queue: VecDeque::with_capacity(CAPACITY),
            muted: self.midi_out_mutes(),
        });
    }

    pub fn next_midi_out(&mut self) -> Option<MidiOutEvent> {
        self.midi_out.as_mut()?.queue.pop_front()
    }

    pub fn discard_midi_out(&mut self) {
        if let Some(out) = &mut self.midi_out {
            out.queue.clear();
        }
    }

    fn midi_out_mutes(&self) -> u16 {
        let Some(song) = &self.looping else { return 0 };
        let (tracks, drums) = song.core().mixer_mutes();
        let mut mask = (drums as u16) << DRUM_CHANNEL;
        for (index, muted) in tracks.iter().enumerate() {
            mask |= (*muted as u16) << index;
        }
        mask
    }

    // NOTE glides a muted strip under still-running voices. External synths
    // have no such gate. End each note on the newly muted channel once.
    pub(super) fn midi_out_gates(&mut self) {
        if self.midi_out.is_none() {
            return;
        }
        let mask = self.midi_out_mutes();
        if let Some(out) = &mut self.midi_out {
            let closed = mask & !out.muted;
            if closed != 0 {
                out.push(MidiOutEvent::Silence(closed));
            }
            out.muted = mask;
        }
    }

    pub(super) fn midi_out_stop(&mut self, drums_only: bool) {
        if let Some(out) = &mut self.midi_out {
            out.push(MidiOutEvent::Silence(if drums_only {
                1 << DRUM_CHANNEL
            } else {
                u16::MAX
            }));
        }
    }

    pub(super) fn midi_out_note(&mut self, event: &bus::Event) {
        if self.midi_out.is_none() {
            return;
        }
        match *event {
            bus::Event::VoiceOn {
                midi,
                owner,
                velocity,
                voice,
            } => {
                let track = match owner {
                    bus::Owner::Player => self.loop_armed(),
                    bus::Owner::Loop(Some(track)) => track as usize,
                    _ => return,
                };
                if track < TRACK_COUNT {
                    self.midi_out_gates();
                    if let Some(out) = &mut self.midi_out {
                        out.on(track as u8, midi as u8, velocity, voice);
                    }
                }
            }
            bus::Event::VoiceOff { midi, voice, .. } => {
                if let Some(out) = &mut self.midi_out {
                    out.push(MidiOutEvent::Off {
                        key: midi as u8,
                        voice,
                        drum: false,
                    });
                }
            }
            _ => {}
        }
    }

    // The same short pulse that drives the drum lights supplies a unique
    // gate per hit. An old light-off cannot release a newer repeated hat.
    pub(super) fn midi_out_hit(&mut self, light: u32, pad: u8, velocity: Option<f64>) {
        if let Some(out) = &mut self.midi_out {
            match velocity {
                Some(v) => out.on(DRUM_CHANNEL, pad, v, light),
                None => out.push(MidiOutEvent::Off {
                    key: pad,
                    voice: light,
                    drum: true,
                }),
            }
        }
    }
}
