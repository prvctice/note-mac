//! Independent ordinary-thread delivery lanes. No renderer callback enters IPC.
use note_desktop_protocol as wire;
use note_native_audio::control::{LoopSnapshot, VisualEventKind};
use note_native_audio::lifecycle::Phase;
use note_native_window::session::{Handle, Status};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};
pub(crate) fn output(value:&note_native_audio::device::OutputStatus)->wire::OutputState {
    wire::OutputState {name:value.info.name.clone(),sample_rate:value.info.sample_rate,
        channels:value.info.channels,sample_format:value.info.sample_format.clone(),
        device_id:value.selected.clone(),available:value.available,changing:value.changing,error:value.error.clone(),notice:value.notice.clone(),
        buffer:value.buffer,buffer_frames:value.info.buffer_frames,buffer_requested:value.info.buffer_requested}
}

/// The page's one lifecycle value, from the session's lifecycle and the
/// loading and output facts that decide whether it can play yet. The shell's
/// own admission (`require_live_input_ready`) reads the same function.
pub(crate) fn phase(lifecycle: Phase, s: &Status) -> wire::SessionPhase {
    use wire::SessionPhase as P;
    match lifecycle {
        _ if s.error.is_some() => P::Failed,
        Phase::Failed => P::Failed,
        Phase::Closed => P::Closed,
        phase if phase.close_pending() || phase.ended() => P::Closing,
        Phase::Ready
            if s.ready
                && !s.done
                && !s.storage.loading
                && s.audio
                    .as_ref()
                    .is_some_and(|a| a.settings_restored_at.is_some()) =>
        {
            if s.output.as_ref().is_some_and(|output| !output.available) {
                P::Degraded
            } else {
                P::Ready
            }
        }
        _ => P::Starting,
    }
}
fn health(lifecycle: Phase, s: &Status) -> wire::Health {
    let phase = phase(lifecycle, s);
    wire::Health {
        phase,
        // Kept for the page's older readers: true only while Ready or
        // Degraded (never while a close is pending).
        ready: matches!(phase, wire::SessionPhase::Ready | wire::SessionPhase::Degraded),
        done: s.done,
        error: s.error.clone(),
        monitor: s.monitor_enabled,
        hard_muted: s.monitor_locked,
        midi_out_enabled: s.midi_out_enabled,
        link_audio_enabled: s.link_audio_enabled,
        audio_pressure: s.audio_pressure.map(|p| wire::AudioPressure {
            overruns: p.overruns,
            late_notes: p.late_notes,
            input_overruns: p.input_overruns,
            callback_share: p.callback_share,
        }),
    }
}
fn owner(value: note_core::note_bus::Owner) -> String {
    use note_core::note_bus::Owner;
    match value {
        Owner::Player => "player".into(),
        Owner::Demo => "demo".into(),
        Owner::Loop(Some(track)) => format!("loop:{track}"),
        Owner::Loop(None) => "loop".into(),
        Owner::Drums => "drums".into(),
        Owner::Bass => "bass".into(),
    }
}
/// A visual event as the page reads it (the events lane, and a film's events: src-tauri/src/export/video.rs).
pub fn wire_kind(kind: VisualEventKind) -> wire::EventKind {
    match kind {
        VisualEventKind::Midi(event, device) => wire::EventKind::Midi { event, device },
        VisualEventKind::Reset { dropped } => wire::EventKind::Reset { dropped },
        VisualEventKind::VoiceRefused { midi, owner: who } => {
            wire::EventKind::VoiceRefused {
                midi,
                owner: owner(who),
            }
        }
        VisualEventKind::VoiceOn {
            midi,
            owner: who,
            voice,
            velocity,
        } => wire::EventKind::VoiceOn {
            midi,
            owner: owner(who),
            voice,
            velocity,
        },
        VisualEventKind::VoiceOff {
            midi,
            owner: who,
            voice,
            ..
        } => wire::EventKind::VoiceOff {
            midi,
            owner: owner(who),
            voice,
        },
        VisualEventKind::LightOn {
            light,
            midi,
            owner: who,
            velocity,
            x,
            y,
            positioned,
        } => wire::EventKind::LightOn {
            light,
            midi,
            owner: owner(who),
            velocity,
            x,
            y,
            positioned,
        },
        VisualEventKind::LightOff { light, midi } => {
            wire::EventKind::LightOff { light, midi }
        }
        VisualEventKind::Move { midi, x, y } => wire::EventKind::Move { midi, x, y },
        VisualEventKind::Hit {
            pad,
            velocity,
            voice,
            step,
        } => wire::EventKind::Hit {
            pad,
            velocity,
            voice,
            step,
        },
        VisualEventKind::Chord(face) => wire::EventKind::Chord { chord: face.readout() },
    }
}
/// The visual events, fanned out to every window that polls them. The session's queue is drained once (whoever polls
/// first), into this buffer; each consumer (a webview label: `main`, `panel-<id>`, src-tauri/src/panels.rs) reads from its
/// own cursor, so two windows polling at once each see every event once, in order, and neither steals the other's.
/// A consumer starts at the oldest event still held; the buffer keeps only what some consumer has not read, and never
/// more than FAN_CAP (a consumer that stopped polling, such as a throttled window, loses its oldest unread events, never
/// the others' and never memory).
#[derive(Default)]
pub struct EventFan {
    buffer: std::collections::VecDeque<wire::Event>,
    /// The index of buffer[0] since the fan began.
    base: u64,
    cursors: BTreeMap<String, u64>,
}
pub const FAN_CAP: usize = 4096;
impl EventFan {
    pub fn push(&mut self, events: Vec<wire::Event>) {
        self.buffer.extend(events);
        while self.buffer.len() > FAN_CAP {
            self.buffer.pop_front();
            self.base += 1;
        }
    }
    /// The consumer's unread events, oldest first.
    pub fn take(&mut self, consumer: &str) -> Vec<wire::Event> {
        let end = self.base + self.buffer.len() as u64;
        let cursor = self.cursors.get(consumer).copied().unwrap_or(self.base).max(self.base);
        let out = self.buffer.iter().skip((cursor - self.base) as usize).cloned().collect();
        self.cursors.insert(consumer.into(), end);
        self.trim();
        out
    }
    /// A window is gone: its cursor no longer holds events back.
    pub fn forget(&mut self, consumer: &str) {
        self.cursors.remove(consumer);
        self.trim();
    }
    fn trim(&mut self) {
        let end = self.base + self.buffer.len() as u64;
        let keep = self.cursors.values().copied().min().unwrap_or(end).min(end);
        while self.base < keep {
            self.buffer.pop_front();
            self.base += 1;
        }
    }
    #[cfg(test)]
    fn held(&self) -> usize {
        self.buffer.len()
    }
}
/// The events lane for one consumer (a webview's label): the session's new visual events go into the fan, and this
/// consumer reads its unread ones.
pub fn events(handle: &Handle, fan: &std::sync::Mutex<EventFan>, consumer: &str) -> wire::Events {
    let s = handle.snapshot();
    let batch = handle.take_visual_events();
    let fresh: Vec<_> = batch
        .events
        .iter()
        .map(|e| wire::Event {
            sequence: e.sequence,
            audio_frame: e.audio_frame,
            audio_time: e.audio_frame as f64 / f64::from(e.sample_rate),
            control_seconds: e.control_seconds,
            kind: wire_kind(e.kind),
        })
        .collect();
    let events = {
        let mut fan = fan.lock().unwrap_or_else(|e| e.into_inner());
        fan.push(fresh);
        fan.take(consumer)
    };
    let r = batch.receipts;
    let clock = s.audio.as_ref().map(|a| wire::AudioClock {
        time: events
            .last()
            .map_or(a.audio_time, |e| a.audio_time.max(e.audio_time)),
        heard: a.output_clock.heard(note_native_audio::audio_input::mono_ns()),
        sample_rate: a.sample_rate,
        held: a.held,
        leases: a.leases,
    });
    wire::Events {
        version: wire::VERSION,
        close_request: None,
        health: health(handle.lifecycle().phase(), &s),
        clock,
        events,
        receipts: wire::EventReceipts {
            received: r.total,
            voice_on: r.voice_on,
            voice_off: r.voice_off,
            light_on: r.light_on,
            light_off: r.light_off,
            moves: r.moves,
            resets: r.resets,
            dropped: r.dropped,
            last_sequence: r.last_sequence,
            last_audio_frame: r.last_audio_frame,
            last_control_seconds: r.last_control_seconds,
            producer_closed: r.closed,
            fault: r.fault,
        },
    }
}
pub fn meters(handle: &Handle) -> wire::Meters {
    let s = handle.snapshot();
    wire::Meters {
        version: wire::VERSION,
        audio_time: s.audio.as_ref().map_or(0.0, |a| a.audio_time),
        peak: s.audio.as_ref().map_or(0.0, |a| a.peak),
        rms: s.audio.as_ref().map_or(0.0, |a| a.rms),
        strips: s.audio.as_ref().and_then(|a| {
            a.mixer_meters.map(|m| {
                m.strips
                    .iter()
                    .map(|s| wire::MeterReading {
                        peak: s.peak.is_finite().then_some(s.peak),
                        rms: s.rms.is_finite().then_some(s.rms),
                    })
                    .collect()
            })
        }),
        rack_reductions_db: s.audio.as_ref().and_then(|a| {
            a.mixer_meters.map(|m| m.rack_reductions_db.iter().map(|rack| rack.to_vec()).collect())
        }),
        shared: s.audio.as_ref().filter(|a| a.mixer_meters.is_some()).map(|a| {
            a.shared_meters
                .iter()
                .map(|m| wire::SharedMeterReading {
                    id: m.id,
                    peak: m.level.peak.is_finite().then_some(m.level.peak),
                    rms: m.level.rms.is_finite().then_some(m.level.rms),
                    reductions_db: m.reductions_db.to_vec(),
                })
                .collect()
        }),
        loudness: s.audio.as_ref().and_then(|a| {
            a.loudness.map(|l| wire::LoudnessReading {
                integrated: l.integrated,
                short_term: l.short_term,
                true_peak: l.true_peak,
            })
        }),
        output_reduction_db: s.audio.as_ref().and_then(|a| {
            a.mixer_meters.map(|m| m.output_reduction_db)
        }),
        spectrum: s.audio.as_ref().and_then(|a| {
            a.mixer_meters.and_then(|m| m.spectrum).map(|sp| wire::SpectrumReading {
                strip: usize::from(sp.strip),
                bands: sp
                    .bands
                    .iter()
                    .map(|&db| note_native_audio::render::spectrum_band(db))
                    .collect(),
            })
        }),
        drums: s.audio.as_ref().and_then(|a| {
            a.mixer_meters.map(|m| wire::MeterReading {
                peak: m.drums.peak.is_finite().then_some(m.drums.peak),
                rms: m.drums.rms.is_finite().then_some(m.drums.rms),
            })
        }),
        inputs: s
            .audio
            .as_ref()
            .and_then(|a| a.audio_tracks.as_ref())
            .and_then(|t| t.levels)
            .map(|levels| {
                levels
                    .iter()
                    .map(|db| wire::MeterReading {
                        peak: db.is_finite().then_some(*db),
                        rms: None,
                    })
                    .collect()
            }),
        input_holds: s
            .audio
            .as_ref()
            .and_then(|a| a.audio_tracks.as_ref())
            .and_then(|t| t.holds)
            .map(|holds| holds.iter().map(|db| db.is_finite().then_some(*db)).collect()),
    }
}
fn audio_tracks(t: &note_native_audio::control::audio_tracks::AudioTracksSnapshot) -> wire::AudioState {
    use note_native_audio::audio_input::Source;
    use note_native_audio::control::audio_tracks::TakeState;
    wire::AudioState {
        tracks: t
            .tracks
            .iter()
            .zip(t.kinds)
            .enumerate()
            .map(|(i, (track, kind))| wire::AudioTrackState {
                kind,
                source: match track.source {
                    Source::Mono(0) => wire::AudioSource::Mono1,
                    Source::Mono(_) => wire::AudioSource::Mono2,
                    Source::Stereo => wire::AudioSource::Stereo,
                },
                monitor: track.monitor,
                attitude: t.attitudes[i].clone(),
                environment: t.environments[i].clone(),
                first_channel: track.first_channel,
                clipped: t.clipped[i],
                input_clipped: t.input_clipped[i],
                gain_db: track.gain_db,
            })
            .collect(),
        input: wire::AudioInputState {
            devices: t
                .devices
                .iter()
                .map(|d| wire::AudioInputDevice {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    system_default: d.system_default,
                    channels: d.channels,
                })
                .collect(),
            selected: t.selected.clone(),
            armed: t.armed,
            open: t.open,
            name: t.name.clone(),
            sample_rate: t.rate,
            channels: t.channels,
            simulated: t.simulated,
            error: t.error.clone(),
            xruns: t.xruns,
            dropped_frames: t.dropped_frames,
            pair: t.input_pair,
            overs: t.overs,
        },
        latency: wire::AudioLatency {
            input_ms: t.input_ms.map(|v| (v * 10.0).round() / 10.0),
            output_ms: t.output_ms.map(|v| (v * 10.0).round() / 10.0),
            mixer_ms: (t.mixer_ms * 10.0).round() / 10.0,
            offset_ms: t.offset_ms,
            compensation_ms: match (t.input_ms, t.output_ms) {
                (Some(i), Some(o)) => Some(((i + o + t.mixer_ms + t.offset_ms) * 10.0).round() / 10.0),
                _ => None,
            },
        },
        takes: t
            .takes
            .iter()
            .map(|take| wire::AudioTake {
                id: take.id.clone(),
                state: match take.state {
                    TakeState::Recording => wire::AudioTakeState::Recording,
                    TakeState::Loading => wire::AudioTakeState::Loading,
                    TakeState::Ready => wire::AudioTakeState::Ready,
                    TakeState::Missing => wire::AudioTakeState::Missing,
                },
                seconds: (take.seconds * 1000.0).round() / 1000.0,
                sample_rate: take.rate,
                channels: take.channels,
                peaks_revision: take.peaks_revision,
                loaded: take.loaded,
                truncated: take.truncated,
                error: take.error.clone(),
                imported: take.source.imported,
                tempo: take.source.tempo,
                reach: take.source.reach(),
            })
            .collect(),
        recording: t.recording.clone(),
        notice: t.notice.clone(),
        recovered: t
            .recovered
            .iter()
            .map(|r| wire::AudioRecoveredTake {
                id: r.id.clone(),
                seconds: (r.seconds * 1000.0).round() / 1000.0,
                recorded_ms: r.recorded_ms,
                track: r.track.map(|t| t as u32),
            })
            .collect(),
        imports: t
            .imports
            .iter()
            .map(|i| wire::AudioImport {
                id: i.id as u32,
                track: i.track as u32,
                at: i.at,
                name: i.name.clone(),
                progress: (i.progress * 1000.0).round() / 1000.0,
                matching: i.matching,
            })
            .collect(),
        tempo_offer: t.tempo_offer.as_ref().map(|o| wire::AudioTempoOffer {
            files: o.files.clone(),
            song: o.song,
            can_use: o.can_use,
        }),
        loaded_bytes: t.loaded_bytes,
        budget_bytes: t.budget_bytes,
    }
}
/// The state lane. One revision counter for the app; every window (webview) polls with its own `after`. A window that
/// is behind by up to STATE_HISTORY revisions gets a delta of everything that changed since (the latest value of each),
/// so two windows polling at once never force each other into full snapshots (which carry the whole loop document); a
/// window further behind, or new, gets the full state.
pub const STATE_HISTORY: usize = 64;
#[derive(Default)]
pub struct StateDelivery {
    revision: u64,
    values: BTreeMap<&'static str, wire::StateChange>,
    small_values: BTreeMap<&'static str, Value>,
    /// The keys each recent revision changed, oldest first (contiguous revisions).
    history: std::collections::VecDeque<(u64, Vec<&'static str>)>,
    loop_source: Option<LoopSnapshot>,
    loop_seen: bool,
    library_revision: Option<Option<u64>>,
    /// The racks' revision last sent.
    racks_revision: Option<u64>,
}
impl StateDelivery {
    fn small(&mut self, change: wire::StateChange, changes: &mut Vec<wire::StateChange>) {
        let key = change.key();
        let encoded = serde_json::to_value(&change).expect("finite native state DTO");
        if self.small_values.get(key) != Some(&encoded) {
            self.small_values.insert(key, encoded);
            self.values.insert(key, change.clone());
            changes.push(change);
        }
    }
    pub fn read(
        &mut self,
        lifecycle: Phase,
        s: Status,
        library: Option<&note_native_audio::library::Catalog>,
        capture: Option<wire::InstrumentCapture>,
        songs: Option<wire::SongsState>,
        after: u64,
    ) -> wire::StateDelta {
        let mut changes = Vec::new();
        if let Some(capture) = capture {
            self.small(wire::StateChange::InstrumentCapture(capture), &mut changes);
        }
        if let Some(songs) = songs {
            self.small(wire::StateChange::Songs(songs), &mut changes);
        }
        // The library changes rarely; read it only when its revision moves.
        let revision = library.map(|l| l.revision());
        if self.library_revision != Some(revision) {
            self.library_revision = Some(revision);
            self.small(
                wire::StateChange::Library(library.map(|l| crate::library::state(&l.snapshot()))),
                &mut changes,
            );
        }
        self.small(wire::StateChange::Health(health(lifecycle, &s)), &mut changes);
        let shape = note_core::mixer::Shape::new(note_core::config::TRACK_COUNT as u32);
        self.small(
            wire::StateChange::Configuration(wire::Configuration {
                tracks: shape.tracks as usize,
                mixer_strips: shape.strips(),
                master_strip: shape.tracks as usize,
            }),
            &mut changes,
        );
        self.small(
            wire::StateChange::Storage(wire::StorageState {
                label: s.storage.label.into(),
                error: s.storage.error.clone(),
                notice: s.storage.notice.clone(),
                loading: s.storage.loading,
                pending: s.storage.pending,
                needs_decision: s.storage.needs_decision,
                can_retry: s.storage.can_retry,
            }),
            &mut changes,
        );
        self.small(
            wire::StateChange::Output(s.output.as_ref().map(output)),
            &mut changes,
        );
        if let Some(a) = s.audio.as_ref() {
            self.small(wire::StateChange::Midi(s.midi.clone()), &mut changes);
            self.small(
                wire::StateChange::Music(wire::MusicState {
                    initialized: a.settings_restored_at.is_some(),
                    revision: a.settings_revision,
                    instrument: a.choice.id().into(),
                    // With each track's reverb as it is heard (the Mixer's
                    // strips read it).
                    preferences: wire_preferences(&note_core::music_settings::MusicSettings {
                        mixer: a.mixer.clone(),
                        ..a.preferences.clone()
                    }),
                    piano: wire::PianoState {
                        queued: a.piano.queued,
                        preparing: a.piano.preparing,
                        cached: a.piano.cached,
                        pending: a.piano.pending,
                        loaded: a.piano.loaded,
                        error: a.piano.error.clone(),
                    },
                    scene: a.song_scene.as_deref().cloned(),
                    scene_opened: a.song_scene_opened,
                }),
                &mut changes,
            );
            self.small(
                wire::StateChange::AudioTracks(a.audio_tracks.as_ref().map(audio_tracks)),
                &mut changes,
            );
            self.small(
                wire::StateChange::SoundFields(Some(crate::sound::state(&a.sound_fields))),
                &mut changes,
            );
            self.small(
                wire::StateChange::DrumSamples(Some(drum_samples(&a.drum_samples))),
                &mut changes,
            );
            // The racks: sent when their revision moves (they are larger
            // than the other small parts and change only with an edit).
            if self.racks_revision != Some(a.racks.revision) {
                self.racks_revision = Some(a.racks.revision);
                let change = wire::StateChange::Racks(Some((*a.racks).clone()));
                self.values.insert(change.key(), change.clone());
                changes.push(change);
            }
            use note_core::click_controller::ClickState;
            self.small(
                wire::StateChange::Click(wire::ClickState {
                    enabled: a.click.enabled,
                    beat: a.click.beat,
                    count_in: a.click.count_in,
                    volume: a.click.volume,
                    state: match a.click.state {
                        ClickState::Off => wire::ClickMode::Off,
                        ClickState::Armed => wire::ClickMode::Armed,
                        ClickState::Sounding => wire::ClickMode::Sounding,
                    },
                }),
                &mut changes,
            );
        }
        let current = s.audio.as_ref().and_then(|a| a.looper.as_ref());
        let data_changed = !self.loop_seen
            || match (&self.loop_source, current) {
                (Some(old), Some(new)) => {
                    old.revision != new.revision
                        || old.quantize != new.quantize
                        || old.quantize_strength != new.quantize_strength
                        || !Arc::ptr_eq(&old.notes, &new.notes)
                        || !Arc::ptr_eq(&old.regions, &new.regions)
                        || !Arc::ptr_eq(&old.document, &new.document)
                        || !Arc::ptr_eq(&old.takes, &new.takes)
                        || old.instrument_ids.as_ref() != new.instrument_ids.as_ref()
                }
                (None, None) => false,
                _ => true,
            };
        if data_changed {
            let change = wire::StateChange::Loop(current.map(|l| {
                wire::LoopData {
                    revision: l.revision,
                    notes: l.notes.clone(),
                    regions: l.regions.clone(),
                    takes: l.takes.clone(),
                    instruments: l.instrument_ids.to_vec(),
                    quantize: l.quantize.to_vec(),
                    quantize_strength: l.quantize_strength.to_vec(),
                    document: l
                        .document
                        .as_ref()
                        .as_ref()
                        .map(note_native_window::persistence::public_loop_document)
                        .transpose()
                        .expect("validated native document serialization"),
                }
            }));
            self.values.insert(change.key(), change.clone());
            changes.push(change);
            // The drum machine is part of the document: it moves with it.
            let drums = wire::StateChange::Drums(current.map(|l| {
                let machine = l.document.as_ref().as_ref().and_then(|d| d.drums.as_deref().cloned());
                wire::DrumState {
                    revision: l.revision,
                    kit_changed: machine.as_ref().is_some_and(|m| m.kit_changed()),
                    machine,
                }
            }));
            self.values.insert(drums.key(), drums.clone());
            changes.push(drums);
            self.loop_source = current.cloned();
            self.loop_seen = true;
        }
        // Stock kits always; the user's once the engine is up.
        let kits = match s.audio.as_ref() {
            Some(a) => a
                .drum_samples
                .kits
                .iter()
                .map(|k| wire::DrumKit {
                    id: k.id.clone(),
                    name: k.name.clone(),
                    user: k.user,
                })
                .collect(),
            None => note_native_audio::control::drum_kits()
                .iter()
                .map(|(id, name)| wire::DrumKit {
                    id: id.clone(),
                    name: name.clone(),
                    user: false,
                })
                .collect(),
        };
        self.small(wire::StateChange::DrumKits(kits), &mut changes);
        self.small(
            wire::StateChange::Transport(current.map(|l| wire::TransportState {
                state: l.state.clone(),
                position: l.position,
                at: l.at,
                rate: l.rate,
                tempo: l.tempo,
                pass: l.pass.clone(),
                can_undo: l.can_undo,
                can_redo: l.can_redo,
                answered: l.answered,
            })),
            &mut changes,
        );
        if !changes.is_empty() {
            self.revision = self
                .revision
                .checked_add(1)
                .expect("native state revision exhausted");
            self.history.push_back((self.revision, changes.iter().map(|c| c.key()).collect()));
            while self.history.len() > STATE_HISTORY {
                self.history.pop_front();
            }
        }
        // A delta needs every revision after `after` in the history.
        let reachable = after == self.revision || self.history.front().is_some_and(|(oldest, _)| *oldest <= after + 1);
        let full = after == 0 || after > self.revision || !reachable;
        wire::StateDelta {
            version: wire::VERSION,
            revision: self.revision,
            base_revision: after,
            full,
            changes: if full {
                self.values.values().cloned().collect()
            } else {
                let keys: std::collections::BTreeSet<&'static str> = self
                    .history
                    .iter()
                    .filter(|(revision, _)| *revision > after)
                    .flat_map(|(_, keys)| keys.iter().copied())
                    .collect();
                keys.into_iter().filter_map(|key| self.values.get(key).cloned()).collect()
            },
        }
    }
}

/// The musical preferences as the page projects them into its settings
/// cache. The tempo, the count-in and the click each have one field of their
/// own on the wire (the transport's `tempo` and `loop`, the click's
/// `countIn`, `volume` and `enabled`), so they are not repeated here: one owner,
/// published once (docs/architecture.md, "State and phases").
fn wire_preferences(preferences: &note_core::music_settings::MusicSettings) -> Value {
    let mut value = preferences
        .merge(serde_json::json!({}))
        .unwrap_or(Value::Null);
    if let Some(map) = value.as_object_mut() {
        for key in ["bpm", "countIn", "metronomeOn", "metronomeVolume", "loopPlayback"] {
            map.remove(key);
        }
    }
    value
}


/// The sampler's state as the page reads it.
fn drum_samples(
    s: &note_native_audio::control::DrumSampleSnapshot,
) -> wire::DrumSamplesState {
    use note_native_audio::control::PadSource;
    wire::DrumSamplesState {
        pads: s
            .pads
            .iter()
            .map(|p| match p {
                PadSource::Synth => wire::DrumPadSource::Synth,
                PadSource::Sample {
                    name,
                    missing,
                    loading,
                } => wire::DrumPadSource::Sample {
                    name: name.clone(),
                    missing: *missing,
                    loading: *loading,
                },
            })
            .collect(),
        importing: s.importing.clone(),
        notice: s.notice.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_native_audio::{control::Host, render::Renderer};
    fn event(sequence: u64) -> wire::Event {
        wire::Event {
            sequence,
            audio_frame: sequence,
            audio_time: 0.0,
            control_seconds: 0.0,
            kind: wire::EventKind::Move { midi: 60.0, x: 0.5, y: 0.5 },
        }
    }
    fn seqs(events: &[wire::Event]) -> Vec<u64> {
        events.iter().map(|e| e.sequence).collect()
    }
    /// The engine's pressure counts reach the page with health (the picture
    /// governor reads `audioPressure.overruns` and `.lateNotes`).
    #[test]
    fn health_carries_the_audio_pressure_counts() {
        let status = Status {
            ready: true,
            audio_pressure: Some(note_native_audio::device::AudioPressure {
                overruns: 3,
                late_notes: 2,
                input_overruns: 1,
                callback_share: 0.5,
            }),
            ..Default::default()
        };
        let value = serde_json::to_value(health(Phase::Ready, &status)).unwrap();
        assert_eq!(
            value["audioPressure"],
            serde_json::json!({"overruns": 3, "lateNotes": 2, "inputOverruns": 1, "callbackShare": 0.5})
        );
        let starting = serde_json::to_value(health(Phase::Ready, &Status::default())).unwrap();
        assert!(starting["audioPressure"].is_null());
    }
    #[test]
    fn the_wire_names_the_analysers_spectrum_bands() {
        assert_eq!(
            wire::SPECTRUM_CENTRES,
            note_native_audio::render::SPECTRUM_CENTRES
        );
    }
    #[test]
    fn two_windows_polling_events_each_see_every_event_once_in_order() {
        let mut fan = EventFan::default();
        // The main window alone, as before: what it polls is what arrived.
        fan.push(vec![event(1), event(2)]);
        assert_eq!(seqs(&fan.take("main")), [1, 2]);
        assert_eq!(fan.held(), 0, "nothing held once every consumer read it");
        // A panel window opens; the two poll in any interleaving.
        fan.push(vec![event(3)]);
        assert_eq!(seqs(&fan.take("panel-drums")), [3], "a new window starts at the oldest unread event");
        fan.push(vec![event(4), event(5)]);
        assert_eq!(seqs(&fan.take("main")), [3, 4, 5], "the panel's poll did not steal the main window's events");
        fan.push(vec![event(6)]);
        assert_eq!(seqs(&fan.take("panel-drums")), [4, 5, 6]);
        assert_eq!(seqs(&fan.take("panel-drums")), Vec::<u64>::new());
        assert_eq!(seqs(&fan.take("main")), [6]);
        assert_eq!(fan.held(), 0);
        // A window that stops polling holds events back only until it is forgotten, and never past FAN_CAP.
        fan.push((7..7 + FAN_CAP as u64 + 10).map(event).collect());
        assert_eq!(fan.take("main").len(), FAN_CAP, "main reads the newest FAN_CAP");
        assert_eq!(fan.held(), FAN_CAP, "the silent panel window holds the rest");
        fan.forget("panel-drums");
        assert_eq!(fan.held(), 0, "forgotten: nothing held for it");
        fan.push(vec![event(9_000)]);
        assert_eq!(seqs(&fan.take("main")), [9_000]);
    }
    #[test]
    fn loop_document_uses_the_public_file_schema_and_preserves_authored_spans() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let fixture: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/native-loops/timeline-edited.json"
        ))
        .unwrap();
        // Read as the desktop reads a song file (four tracks of capacity; this
        // one uses two), and delivered as it is stored: by the same
        // `public_loop_document` the file writer uses.
        let read =
            note_core::loop_format::sanitize_audio(&fixture, note_core::config::TRACK_COUNT)
                .unwrap();
        assert_eq!(read.tracks, Some(2));
        host.loop_command(note_core::looper::Command::Load(
            read.clone().into(),
            String::new(),
        ))
        .unwrap();
        let expected = read.stored();
        let mut delivery = StateDelivery::default();
        let state = delivery.read(
            Phase::Ready,
            Status {
                ready: true,
                audio: Some(host.snapshot()),
                ..Default::default()
            },
            None,
            None,
            None,
            0,
        );
        let document = state
            .changes
            .iter()
            .find_map(|change| match change {
                wire::StateChange::Loop(Some(data)) => data.document.as_ref(),
                _ => None,
            })
            .unwrap();
        assert_eq!(document, &expected);
        let value = serde_json::to_value(document).unwrap();
        assert_eq!(value["instruments"], serde_json::json!(["piano", "lofi"]));
        assert_eq!(value["layers"][0]["span"], serde_json::json!([0.0, 4.0]));
        // A two-track song is the shape it always was: two of each per-track
        // entry and no count (an earlier build reads indices 0 and 1).
        for key in ["muted", "soloed", "quantize", "instruments"] {
            assert_eq!(value[key].as_array().unwrap().len(), 2, "{key}");
        }
        assert!(value.get("tracks").is_none() && value.get("kinds").is_none());
        assert_eq!(value["version"], 2);
        host.stop("public-document-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn transport_deltas_do_not_retransmit_a_large_document_and_gaps_get_a_full_snapshot() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut status = Status {
            ready: true,
            audio: Some(host.snapshot()),
            ..Default::default()
        };
        let loop_view = status.audio.as_mut().unwrap().looper.as_mut().unwrap();
        let note = note_core::looper::DrawnNote {
            id: Some(1.0),
            beat: 0.0,
            duration: 1.0,
            midi: 60.0,
            velocity: 0.7,
            track: 0,
            layer: 0,
            raw: None,
            group: None,
            take: None,
            active: None,
            draft: None,
            open: None,
        };
        loop_view.notes = vec![note; 5000].into();
        let mut delivery = StateDelivery::default();
        let first = delivery.read(Phase::Ready, status.clone(), None, None, None, 0);
        assert!(first.full);
        assert!(serde_json::to_vec(&first).unwrap().len() > 400_000);
        let quiet = delivery.read(Phase::Ready, status.clone(), None, None, None, first.revision);
        assert!(quiet.changes.is_empty());
        status
            .audio
            .as_mut()
            .unwrap()
            .looper
            .as_mut()
            .unwrap()
            .position = 2.0;
        let next = delivery.read(Phase::Ready, status.clone(), None, None, None, first.revision);
        assert!(!next.full);
        assert_eq!(next.changes.len(), 1);
        assert!(matches!(next.changes[0], wire::StateChange::Transport(_)));
        assert!(serde_json::to_vec(&next).unwrap().len() < 2000);
        let gap = delivery.read(Phase::Ready, status, None, None, None, next.revision + 10);
        assert!(gap.full);
        assert!(gap
            .changes
            .iter()
            .any(|c| matches!(c, wire::StateChange::Loop(Some(_)))));
        host.stop("state-lane-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn two_windows_polling_state_each_get_small_deltas_not_full_snapshots() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut status = Status { ready: true, audio: Some(host.snapshot()), ..Default::default() };
        let mut delivery = StateDelivery::default();
        let main = delivery.read(Phase::Ready, status.clone(), None, None, None, 0);
        let panel = delivery.read(Phase::Ready, status.clone(), None, None, None, 0);
        assert!(main.full && panel.full);
        let (mut main_at, mut panel_at) = (main.revision, panel.revision);
        let mut position = 0.0;
        fn step(status: &mut Status, position: &mut f64) {
            *position += 0.25;
            status.audio.as_mut().unwrap().looper.as_mut().unwrap().position = *position;
        }
        // Playing: the transport moves between every poll, and the two windows interleave (the panel polls less often).
        for round in 0..20 {
            step(&mut status, &mut position);
            let m = delivery.read(Phase::Ready, status.clone(), None, None, None, main_at);
            assert!(!m.full, "round {round}: the main window gets a delta");
            assert_eq!(m.base_revision, main_at);
            assert!(m.changes.iter().all(|c| matches!(c, wire::StateChange::Transport(_))), "only the transport moved");
            main_at = m.revision;
            if round % 3 == 2 {
                step(&mut status, &mut position);
                let p = delivery.read(Phase::Ready, status.clone(), None, None, None, panel_at);
                assert!(!p.full, "round {round}: the panel window, several revisions behind, still gets a delta");
                assert_eq!(p.changes.len(), 1, "the latest transport, once");
                match &p.changes[0] {
                    wire::StateChange::Transport(Some(t)) => assert_eq!(t.position, position),
                    other => panic!("unexpected change {other:?}"),
                }
                panel_at = p.revision;
            }
        }
        // Far behind (past the history), or ahead of it: the full state.
        for _ in 0..STATE_HISTORY + 2 {
            step(&mut status, &mut position);
            main_at = delivery.read(Phase::Ready, status.clone(), None, None, None, main_at).revision;
        }
        assert!(delivery.read(Phase::Ready, status.clone(), None, None, None, panel_at).full);
        assert!(delivery.read(Phase::Ready, status.clone(), None, None, None, main_at + 5).full);
        assert!(delivery.read(Phase::Ready, status, None, None, None, main_at).changes.is_empty());
        host.stop("two-window-state-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
}
