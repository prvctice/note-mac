//! Original NOTE frontend; all live notes and device audio are native Rust.
mod alert;
#[cfg(unix)]
mod agent_song;
#[cfg(unix)]
mod agent_arrangement;
mod assets;
mod assistant;
mod background;
mod capture;
mod closing;
mod delivery;
mod drop;
mod outputs;
mod panels;
mod video_out;
mod edits;
mod focus;
mod export;
mod instrument_file;
mod legacy_id;
mod library_files;
mod library;
mod make;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod menu;
mod qa;
mod restoring;
mod qa_close;
mod qa_midi;
mod settings;
mod update;
mod skills;
mod song_file;
mod songs;
mod sound;
use note_core::{demo, song_control};
use note_desktop_protocol::{self as wire, Message};
use note_native_audio::control::{Instruments, OrganSettings, SoundSettings};
use note_native_audio::library::Catalog;
use note_native_window::session::{Command, Handle, Status, Worker};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        Mutex,
    },
};
use tauri::Manager;

struct Desktop {
    handle: Handle,
    /// The instrument library's listing (the library runs in the session).
    library: Option<Catalog>,
    /// The app's custom instrument set (shared with the session's host and
    /// the library): an arrangement load plans against what is installed.
    instruments: Instruments,
    /// Recordings dropped on the window become library instruments.
    maker: make::Maker,
    /// Files dragged over a window: the drum row its page names (drop.rs).
    drags: drop::Drags,
    worker: Mutex<Option<Worker>>,
    delivery: Mutex<delivery::StateDelivery>,
    /// The visual events, one cursor per window (delivery.rs EventFan).
    events: Mutex<delivery::EventFan>,
    /// The floating side-panel windows (panels.rs).
    panels: Mutex<panels::Panels>,
    closing: closing::Gate,
    data_dir: PathBuf,
    qa_dir: Option<PathBuf>,
    qa_auto: bool,
    qa_focus: bool,
    qa_restart: bool,
    qa_close: Option<String>,
    qa_midi: Mutex<note_native_window::midi::QaSources>,
    /// The QA workflow has written its results (`desktop_qa_finish`): no
    /// one is left to answer a close decision.
    qa_finished: AtomicBool,
    /// The process's exit code once the run ends (non-zero: the QA run's
    /// closing save failed after its workflow finished).
    qa_exit: AtomicI32,
}

impl Desktop {
    /// The session as a song open drives it, against the instrument
    /// library (a deleted instrument's tracks open on the Piano).
    fn song_engine(&self) -> note_native_window::session::SongEngine {
        note_native_window::session::SongEngine::new(
            self.handle.clone(),
            self.instruments.clone(),
            self.library.as_ref().map(|_| note_native_audio::library::Paths::resolve(&self.data_dir)),
        )
    }
}

/// `library`: the instrument library's listing, which a library
/// instrument's selection must name.
/// The command a message sends. A transport request carries its ticket inside
/// it (one command, one send): the engine answers the ticket in the turn it
/// runs or refuses the command, so a request is never answered apart from it.
fn request(message: Message, library: Option<&Catalog>) -> Result<Command, String> {
    let ticket = match &message {
        Message::Loop { ticket, .. } => *ticket,
        _ => None,
    };
    Ok(match (translate(message, library)?, ticket) {
        (Command::Loop(command), Some(ticket)) => Command::LoopRequest(command, ticket),
        (command, _) => command,
    })
}
fn translate(message: Message, library: Option<&Catalog>) -> Result<Command, String> {
    Ok(match message {
        Message::Initialize { settings }
            if settings.is_object() && settings.to_string().len() <= 1_048_576 =>
        {
            Command::InitializePreferences(settings)
        }
        Message::Ensure => Command::OpenDevice,
        Message::MidiConnect { off, on }
            if off.len() + on.len() <= 256
                && off.iter().chain(&on).all(|d| d.id.len() <= 512 && d.name.len() <= 512) =>
        {
            Command::MidiConnect(off, on)
        }
        Message::MidiDisconnect => Command::MidiDisconnect,
        Message::MidiRefresh => Command::MidiRefresh,
        Message::MidiSwitch { id, on } if id.len() <= 512 => Command::MidiSwitch(id, on),
        Message::MidiChannel { device, channel }
            if device.id.len() <= 512 && device.name.len() <= 512 && channel.is_none_or(|c| c < 16) =>
        {
            Command::MidiChannel(device, channel)
        }
        Message::MidiConfigure { configuration } if configuration.valid() => {
            Command::MidiConfigure(configuration)
        }
        Message::MidiModulation { device, channels }
            if device.id.len() <= 512 && device.name.len() <= 512 =>
        {
            Command::MidiModulation(device, channels)
        }
        Message::MidiDisplay { device, browsing, name }
            if device.id.len() <= 512 && device.name.len() <= 512 && name.len() <= 256 =>
        {
            Command::MidiDisplay(device, browsing, name)
        }
        Message::MidiVelocity { device, curve }
            if device.id.len() <= 512 && device.name.len() <= 512 && curve.len() == 127 =>
        {
            Command::MidiVelocity(device, curve)
        }
        Message::MidiPanic => Command::MidiPanic,
        Message::MidiReset => Command::MidiReset,
        Message::On {
            midi,
            velocity,
            x,
            y,
            ..
        } if midi <= 127
            && velocity.is_finite()
            && (0.0..=1.0).contains(&velocity)
            && [x, y]
                .iter()
                .flatten()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v)) =>
        {
            Command::PositionedOn {
                midi,
                velocity,
                x,
                y,
            }
        }
        Message::Off { midi, .. } if midi <= 127 => Command::Off(midi),
        Message::Chords { settings } if settings.scale.len() <= 32 => Command::Chords(settings),
        Message::ChordPlate { button, down, tap } => Command::ChordPlate {
            button,
            down,
            tap: tap.unwrap_or(false),
        },
        Message::AuditionOn {
            track,
            midi,
            velocity,
        } if note_core::song_control::admits_audition(track, midi, velocity) => {
            Command::AuditionOn {
                track: usize::from(track),
                midi,
                velocity,
            }
        }
        Message::AuditionOff => Command::AuditionOff,
        Message::Release => Command::ReleasePlayer,
        Message::Drag {
            midi,
            x,
            y,
            bend,
            voice,
        } if midi <= 127 && [x, y, bend].iter().all(|v| v.is_finite()) && bend.abs() <= 48.0 => {
            Command::Drag {
                midi,
                x,
                y,
                bend,
                voice,
            }
        }
        Message::Bend { semitones } if semitones.is_finite() && semitones.abs() <= 48.0 => {
            Command::Bend(semitones)
        }
        Message::Monitor { enabled } => Command::SetMonitor(enabled),
        Message::Instrument { id } if id.len() <= 64 => {
            Command::SelectInstrument(library::choice(library, &id)?)
        }
        Message::TrackInstrument { track, id }
            if usize::from(track) < note_core::config::TRACK_COUNT && id.len() <= 64 =>
        {
            Command::TrackInstrument {
                track: usize::from(track),
                instrument: library::choice(library, &id)?,
            }
        }
        Message::Organ {
            registration,
            chorus,
            rotary,
        } => {
            let settings = OrganSettings {
                registration,
                chorus,
                rotary,
            };
            if !settings.valid() {
                return Err("Invalid organ settings".into());
            }
            Command::SetOrgan(settings)
        }
        Message::Scene { scene, chosen } => Command::SongScene { scene, chosen },
        Message::Sound {
            attack,
            release,
            brightness,
            volume,
            reverb,
            gesture,
        } if [attack, release, brightness, volume, reverb]
            .iter()
            .all(|v| v.is_finite())
            && (0.002..=5.0).contains(&attack)
            && (0.05..=15.0).contains(&release)
            && (0.0..=4.0).contains(&brightness)
            && (0.0..=1.0).contains(&volume)
            && (0.0..=1.0).contains(&reverb) =>
        {
            let sound = SoundSettings {
                attack,
                release,
                brightness,
                volume,
                reverb,
            };
            Command::SetSound(sound, gesture)
        }
        // The transport's and the tracks' messages are the shared rules
        // (note_core::song_control), as every host that runs the looper reads them.
        Message::Tempo { bpm, gesture } if song_control::admits_tempo(bpm) => {
            Command::Tempo(bpm, gesture)
        }
        Message::CountIn { bars } if song_control::admits_count_in(bars) => Command::CountIn(bars),
        Message::ClickVolume { percent } if percent <= 100 => Command::ClickVolume(percent),
        Message::Click { action, enabled } => {
            Command::ClickAction(song_control::click_command(action.as_deref(), enabled)?)
        }
        Message::Metering { enabled } => Command::SetMetering(enabled),
        // The Mixer's messages are the shared rules too (the web host reads them the same way).
        Message::Spectrum { strip } => Command::SetSpectrum(song_control::spectrum_message(strip)),
        Message::Mixer {
            strip,
            key,
            value,
            gesture,
        } => {
            let (strip, key, value) = song_control::mixer_message(strip, &key, value)?;
            Command::SetMixer {
                strip,
                key,
                value,
                gesture,
            }
        }
        Message::Loop {
            action,
            track,
            value,
            gesture,
            ..
        } => Command::Loop(song_control::loop_command(&action, track, value, gesture)?),
        Message::RenameTrack { track, name } => Command::Loop(
            song_control::rename_track(track, name).ok_or("Invalid desktop command")?,
        ),
        Message::TrackKind { track, kind } if usize::from(track) < note_core::config::TRACK_COUNT => {
            Command::TrackKind {
                track: usize::from(track),
                kind,
            }
        }
        Message::AudioInput {
            track,
            source,
            monitor,
            first_channel,
            gain_db,
        } if usize::from(track) < note_core::config::TRACK_COUNT
            && first_channel.is_none_or(|first| first < 64) =>
        {
            Command::AudioInput {
                track: usize::from(track),
                source: source.map(|s| match s {
                    wire::AudioSource::Mono1 => note_native_audio::audio_input::Source::Mono(0),
                    wire::AudioSource::Mono2 => note_native_audio::audio_input::Source::Mono(1),
                    wire::AudioSource::Stereo => note_native_audio::audio_input::Source::Stereo,
                }),
                monitor,
                first_channel,
                gain_db,
            }
        }
        Message::AudioClearClip { track }
            if track.is_none_or(|t| usize::from(t) < note_core::config::TRACK_COUNT) =>
        {
            Command::AudioClearClip(track.map(usize::from))
        }
        Message::AudioArm { enabled } => Command::AudioArm(enabled),
        Message::AudioDevice { device_id }
            if device_id
                .as_ref()
                .is_none_or(|id| !id.is_empty() && id.len() <= 1024) =>
        {
            Command::AudioDevice(device_id)
        }
        Message::AudioRefresh => Command::AudioRefresh,
        Message::AudioImportCancel { id } => Command::AudioImportCancel(u64::from(id)),
        Message::AudioFollow { index, on } => Command::AudioFollow(index as usize, on),
        Message::AudioTempoAnswer { answer } => Command::AudioTempoAnswer(match answer {
            wire::AudioTempoAnswer::Match => note_native_audio::control::audio_tracks::TempoAnswer::Match,
            wire::AudioTempoAnswer::Keep => note_native_audio::control::audio_tracks::TempoAnswer::Keep,
            wire::AudioTempoAnswer::Use => note_native_audio::control::audio_tracks::TempoAnswer::Use,
        }),
        Message::AudioOffset { ms } if ms.is_finite() && ms.abs() <= 250.0 => Command::AudioOffset(ms),
        Message::DrumFill { on } => Command::DrumFill(on),
        Message::DrumHit {
            pad,
            velocity,
            quantize,
            strength,
            erase,
            age: _,
        } if note_core::song_control::admits_drum_hit(pad, velocity, strength) =>
        {
            Command::DrumHit {
                pad,
                velocity,
                quantize: quantize.unwrap_or_default(),
                strength: strength.unwrap_or(1.0),
                erase: erase.unwrap_or(false),
            }
        }
        _ => return Err("Invalid desktop command".into()),
    })
}

/// Playing needs the published phase to be Ready (`delivery::phase`, the
/// same value the page reads).
fn require_live_input_ready(
    lifecycle: note_native_audio::lifecycle::Phase,
    status: &Status,
) -> Result<(), String> {
    match delivery::phase(lifecycle, status) {
        wire::SessionPhase::Ready => Ok(()),
        wire::SessionPhase::Degraded => Err("Audio output is unavailable. Choose an output in Audio & MIDI before playing.".into()),
        wire::SessionPhase::Starting => Err("Your session is still loading. Wait before playing or connecting MIDI.".into()),
        wire::SessionPhase::Closing | wire::SessionPhase::Closed => Err("NOTE is closing.".into()),
        wire::SessionPhase::Failed => Err(status.error.clone().unwrap_or_else(|| "Native audio has stopped. Reload NOTE to reconnect.".into())),
    }
}
#[tauri::command]
async fn desktop_command(
    version: u32,
    message: Message,
    state: tauri::State<'_, Desktop>,
    songs: tauri::State<'_, songs::State>,
    app: tauri::AppHandle,
) -> Result<Option<wire::CommandReply>, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let lifecycle = state.handle.lifecycle().phase();
    let releases = matches!(message, Message::Off { .. } | Message::Release | Message::Ensure);
    if !(lifecycle.admits_commands() || releases && lifecycle.admits_release()) {
        return Err(
            "NOTE is saving before closing. Keep the window open to continue editing.".into(),
        );
    }
    if let Some(error) = state.handle.snapshot().error {
        return Err(error);
    }
    if let Message::ChooseOutput {x,y}=message {
        outputs::show(app,x,y).await?;return Ok(None);
    }
    if matches!(message,Message::TestOutput) {
        let receiver=state.handle.request_output_test()?;
        tauri::async_runtime::spawn_blocking(move||receiver.recv().map_err(|_|"The output owner closed before responding.".to_owned()))
            .await.map_err(|e|e.to_string())???;
        return Ok(None);
    }
    if let Message::SelectOutput {device_id}=message {
        if device_id.as_ref().is_some_and(|id|id.is_empty()||id.len()>1024) {return Err("Invalid output device identity.".into());}
        let receiver=state.handle.request_output_select(device_id)?;
        // Wait for completion: a timeout must not report failure and then switch
        // hardware later. Driver opening stays off music and GUI threads.
        let applied=tauri::async_runtime::spawn_blocking(move||receiver.recv().map_err(|_|"The output owner closed before responding.".to_owned()))
            .await.map_err(|e|e.to_string())???;
        return Ok(Some(wire::CommandReply::Output(delivery::output(&applied))));
    }
    if let Message::OutputBuffer {step}=message {
        if !note_native_audio::device::valid_buffer(step) {return Err("Choose a buffer of 128, 256, 512 or 1024.".into());}
        let receiver=state.handle.request_output_buffer(step)?;
        // As a device change: answered once the output has reopened (or not).
        let applied=tauri::async_runtime::spawn_blocking(move||receiver.recv().map_err(|_|"The output owner closed before responding.".to_owned()))
            .await.map_err(|e|e.to_string())???;
        return Ok(Some(wire::CommandReply::Output(delivery::output(&applied))));
    }
    if matches!(
        &message,
        Message::On { .. } | Message::AuditionOn { .. } | Message::DrumHit { .. } | Message::MidiConnect { .. } | Message::MidiSwitch { .. }
    ) || matches!(&message,Message::Loop {action,..} if matches!(action.as_str(),"record"|"play")) {
        require_live_input_ready(state.handle.lifecycle().phase(), &state.handle.snapshot())?;
    }
    // The songs' one rule: while a song opens, the looper is not the page's
    // to record into, empty or replace (songs::admit).
    if matches!(&message, Message::Loop {action,..} if matches!(action.as_str(), "record" | "clear" | "addTrack" | "duplicateTrack" | "duplicateTrackEmpty" | "removeTrack")) {
        songs.admit(note_native_window::songs::Act::Record, &state.handle.snapshot())?;
    }
    if matches!(&message, Message::LoadLoop { .. }) {
        songs.admit(note_native_window::songs::Act::LoadLoop, &state.handle.snapshot())?;
    }
    if let Message::AudioPeaks { id } = message {
        if !note_core::loop_format::valid_audio_id(&id) {
            return Err("Invalid audio take.".into());
        }
        let reply = state.handle.request_audio_peaks(id.clone())?;
        return tauri::async_runtime::spawn_blocking(move || {
            let peaks = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "The take's waveform was not ready. Try again.".to_owned())?;
            Ok(peaks.map(|p| {
                wire::CommandReply::AudioPeaks(wire::AudioPeaks {
                    id,
                    buckets_per_second: p.buckets_per_second,
                    seconds: p.seconds,
                    min: p.min,
                    max: p.max,
                })
            }))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::SoundFields { action } = message {
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try again in a moment.".into());
        }
        let reply = state.handle.request_sound(sound::action(action)?)?;
        return tauri::async_runtime::spawn_blocking(move || {
            let view = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "The sound change was not acknowledged. Try again.".to_owned())??;
            Ok(Some(wire::CommandReply::SoundFields(sound::description(view))))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::DrumSample { action } = message {
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try again in a moment.".into());
        }
        use note_native_audio::control::DrumSampleAction as A;
        let action = match action {
            wire::DrumSampleAction::SetPadSample { voice, path } => {
                if path.is_empty() || path.len() > 4096 {
                    return Err("That file can't be opened.".into());
                }
                A::SetPadSample {
                    voice,
                    path: std::path::PathBuf::from(path),
                }
            }
            wire::DrumSampleAction::ClearPadSample { voice } => A::ClearPadSample { voice },
            wire::DrumSampleAction::SaveKit { name } => A::SaveKit { name },
            wire::DrumSampleAction::UpdateKit { id } => A::UpdateKit { id },
            wire::DrumSampleAction::LoadKit { id } => A::LoadKit { id },
            wire::DrumSampleAction::RenameKit { id, name } => A::RenameKit { id, name },
            wire::DrumSampleAction::DeleteKit { id } => {
                let data_dir = state.data_dir.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    library_files::delete_kit(&id, &data_dir, instrument_file::qa_trash().as_deref())
                })
                .await
                .map_err(|e| e.to_string())??;
                A::ReadKits
            }
        };
        let reply = state.handle.request_drum_sample(action)?;
        return tauri::async_runtime::spawn_blocking(move || {
            let receipt = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "The drum change was not acknowledged. Try again.".to_owned())??;
            Ok(Some(wire::CommandReply::DrumSample(wire::DrumSampleReceipt {
                revision: receipt.revision,
                kit: receipt.kit,
            })))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::Rack { action, gesture } = message {
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try that edit again.".into());
        }
        let reply = state.handle.request_rack(action, gesture)?;
        return tauri::async_runtime::spawn_blocking(move || {
            let racks = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "The effects change was not acknowledged. Try again.".to_owned())??;
            Ok(Some(wire::CommandReply::Rack((*racks).clone())))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::Drum { edit, gesture } = message {
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try that edit again.".into());
        }
        note_core::song_control::admits_drum_edit(&edit)?;
        let reply = state.handle.request_drum(edit, gesture)?;
        return tauri::async_runtime::spawn_blocking(move || {
            let (drum, revision) = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "The drum edit was not acknowledged. Try again.".to_owned())??;
            Ok(Some(wire::CommandReply::Drum(wire::DrumReceipt { drum, revision })))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::Edit { revision, action } = message {
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try that edit again.".into());
        }
        let reply = state
            .handle
            .request_note_action(revision, edits::action(action)?)?;
        return tauri::async_runtime::spawn_blocking(move || {
            let value = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| {
                    "The edit was not acknowledged. Check the timeline before trying again."
                        .to_owned()
                })??;
            edits::receipt(value).map(|receipt| Some(wire::CommandReply::Edit(receipt)))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::Recall { action } = message {
        use note_native_audio::control::RecallResult;
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try Recall again.".into());
        }
        if matches!(action, note_core::recall::RecallAction::Keep { .. } | note_core::recall::RecallAction::Take { .. }) {
            songs.admit(note_native_window::songs::Act::Record, &status)?;
        }
        let reply = state.handle.request_recall(action)?;
        let result = tauri::async_runtime::spawn_blocking(move || {
            reply.recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "Recall did not respond. Check your tracks before retrying.".to_owned())?
        }).await.map_err(|e| e.to_string())??;
        return match result {
            RecallResult::View(view) => Ok(Some(wire::CommandReply::Recall(view))),
            RecallResult::Done => Ok(None),
            RecallResult::Midi(phrase, tempo, name, wheels) => {
                export::recall_midi(&app, phrase, tempo, name, wheels).await?;
                Ok(None)
            }
        };
    }
    if let Message::CaptureLoop = message {
        let status = state.handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("Your session is still loading. Try capturing again.".into());
        }
        let reply = state.handle.request_loop_capture()?;
        return tauri::async_runtime::spawn_blocking(move || {
            let captured = reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| {
                    "The native capture was not acknowledged. Please retry.".to_owned()
                })??;
            capture::arrangement(captured).map(|value| Some(wire::CommandReply::LoopCapture(value)))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if let Message::CaptureMusic = message {
        require_live_input_ready(state.handle.lifecycle().phase(), &state.handle.snapshot())?;
        let reply = state.handle.request_music_capture()?;
        return tauri::async_runtime::spawn_blocking(move || {
            let captured = reply.recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| "The native music capture was not acknowledged. Please retry.".to_owned())??;
            capture::music(captured).map(|value| Some(wire::CommandReply::MusicCapture(value)))
        }).await.map_err(|error| error.to_string())?;
    }
    if let Message::LoadLoop { request_id, guard, tempo, document } = message {
        let status = state.handle.snapshot();
        require_live_input_ready(state.handle.lifecycle().phase(), &status)?;
        let audio = status.audio.ok_or("The native music owner is unavailable.")?;
        let handle = state.handle.clone();
        let instruments = state.instruments.clone();
        let generation = handle.reserve_loop_load(request_id.clone())?;
        return tauri::async_runtime::spawn_blocking(move || {
            let result: Result<Option<wire::CommandReply>, String> = (|| {
                let prepared = note_native_window::loop_load::Prepared::read(&document, tempo, &audio.choice, audio.sample_rate, &instruments)?;
                let receiver = handle.request_loop_load(generation, prepared, note_native_audio::control::LoopLoadGuard {
                    revision: guard.revision, settings_revision: guard.settings_revision,
                })?;
                // The loader's own limit and a margin, shared with a song open's load stage.
                let receipt = receiver.recv_timeout(note_native_window::waits::open::LOAD)
                    .map_err(|_| "The native load was not acknowledged. Check the arrangement before opening again.".to_owned())??;
                Ok(Some(wire::CommandReply::LoopLoaded(wire::LoopLoadReceipt {
                    request_id, revision: receipt.revision, settings_revision: receipt.settings_revision, tempo: receipt.tempo,
                })))
            })();
            if result.is_err() { handle.cancel_loop_load_generation(generation); }
            result
        }).await.map_err(|error| error.to_string())?;
    }
    if let Message::Library = message {
        let catalog = state.library.as_ref().ok_or("This build has no instrument library.")?;
        return Ok(Some(wire::CommandReply::Library(library::state(&catalog.snapshot()))));
    }
    // A played note or pad records where its key or pointer event was, not when it arrived.
    let age = message.played_age();
    state.handle.try_send_played(request(message, state.library.as_ref())?, age)?;
    Ok(None)
}

#[tauri::command]
fn desktop_cancel_loop_load(state: tauri::State<'_, Desktop>, version: u32, request_id: String) -> Result<bool, String> {
    if version != wire::VERSION || request_id.is_empty() || request_id.len() > 64 {
        return Err("Invalid native load cancellation.".into());
    }
    Ok(state.handle.cancel_loop_load(Some(&request_id)))
}

#[tauri::command]
fn desktop_events(app: tauri::AppHandle, webview: tauri::Webview, state: tauri::State<Desktop>) -> wire::Events {
    if state
        .qa_dir
        .as_ref()
        .is_some_and(|dir| dir.join("close").exists())
    {
        state.handle.close();
        app.exit(0);
    }
    // Each window reads its own copy of the visual events (the main window and a floating panel's).
    let mut value = delivery::events(&state.handle, &state.events, webview.label());
    value.close_request = state.closing.close_request();
    value
}
#[tauri::command]
fn desktop_close_ready(token: u32, app: tauri::AppHandle, webview: tauri::Webview) {
    // The main window's page owns the close handshake: it answers once its own commands have drained. A floating
    // panel's page never answers it (src/desktop/client.ts), and is not listened to should it try.
    if webview.label() == "main" {
        closing::ready(&app, token);
    }
}

/// The floating side-panel windows (panels.rs): the main window's page opens, focuses, closes and asks after them; a
/// panel's own window may only close itself (its Put back). Async: a window is built off the main thread's IPC turn.
#[tauri::command]
async fn desktop_panel(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    state: tauri::State<'_, Desktop>,
    version: u32,
    request: panels::Request,
) -> Result<Value, String> {
    use panels::Request;
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let from = webview.label().to_owned();
    let main = from == "main";
    let book = || state.panels.lock().unwrap_or_else(|e| e.into_inner());
    let window_label = |panel: &str| panels::label(panel).ok_or_else(|| "Unknown panel.".to_owned());
    match request {
        Request::Status if main => Ok(json!(book().status())),
        // A dialog opens over the window that asked (an export from the Library in its own window, too).
        Request::Open { panel, title, kind: panels::Kind::Dialog, .. } => {
            let label = window_label(&panel)?;
            let size = panels::dialog_size(&panel).ok_or("Unknown dialog.")?;
            // One at a time: asked again (a second export refused), it comes back to the front.
            if let Some(window) = app.get_webview_window(&label) {
                window.set_focus().map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            let pro = std::env::var("NOTE_PRO").as_deref() == Ok("1");
            let mut builder = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(panels::url(&panel, pro).into()))
                .title(panels::dialog_title(&title))
                .inner_size(size.0, size.1)
                .resizable(false)
                .minimizable(false)
                .maximizable(false)
                .focused(true);
            // Centred over the window that asked, as its child: in front of it and moving with it, never over other apps.
            let parent = app.get_webview_window(&from).or_else(|| app.get_webview_window("main"));
            builder = match parent.as_ref().and_then(webview_bounds) {
                Some(b) => {
                    let (x, y) = panels::centred(b, size);
                    builder.position(x, y)
                }
                None => builder.center(),
            };
            builder = dressed(builder, book().paint);
            // A skill's window is not: it stays when Settings closes (panels.rs dialog_child).
            if let Some(parent) = parent.as_ref().filter(|_| panels::dialog_child(&panel)) {
                builder = builder.parent(parent).map_err(|e| e.to_string())?;
            }
            let window = builder.build().map_err(|e| e.to_string())?;
            title_appearance(&window, book().paint.light);
            if panel == panels::EXPORT {
                app.state::<songs::State>().exports.window(true);
            }
            if panel == panels::INSTRUMENT {
                state.maker.window(true);
            }
            let _ = window.set_focus();
            Ok(Value::Null)
        }
        Request::Open { panel, title, bounds, .. } if main => {
            let label = window_label(&panel)?;
            // One window per panel: a second open brings the first to the front.
            if let Some(window) = app.get_webview_window(&label) {
                let _ = window.unminimize();
                window.set_focus().map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            let bounds = bounds.and_then(panels::Bounds::valid);
            let pro = std::env::var("NOTE_PRO").as_deref() == Ok("1");
            let mut builder = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(panels::url(&panel, pro).into()))
                .title(panels::title(&title))
                .min_inner_size(panels::MIN_WIDTH, panels::MIN_HEIGHT)
                .inner_size(
                    bounds.map_or(panels::DEFAULT_WIDTH, |b| b.width),
                    bounds.map_or(panels::DEFAULT_HEIGHT, |b| b.height),
                );
            builder = match bounds {
                Some(b) => builder.position(b.x, b.y),
                None => builder.center(),
            };
            let window = dressed(builder, book().paint).build().map_err(|e| e.to_string())?;
            title_appearance(&window, book().paint.light);
            book().opened(&panel, bounds);
            let _ = window.set_focus();
            Ok(Value::Null)
        }
        Request::Focus { panel } if main => {
            let window = app.get_webview_window(&window_label(&panel)?).ok_or("That panel has no window.")?;
            let _ = window.unminimize();
            window.set_focus().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        Request::Close { panel, dock } if main || panels::label(&panel).as_deref() == Some(from.as_str()) => {
            if let Some(window) = app.get_webview_window(&window_label(&panel)?) {
                book().closing(&panel, dock);
                window.close().map_err(|e| e.to_string())?;
            }
            Ok(Value::Null)
        }
        // Any of the app's pages: the color changed in it.
        Request::Paint { color, light } => {
            let paint = panels::Paint { color, light };
            book().paint = paint;
            for (label, window) in app.webview_windows() {
                if panels::panel_of(&label).is_some() {
                    let _ = window.set_background_color(Some(paint.ground()));
                    title_appearance(&window, light);
                }
            }
            Ok(Value::Null)
        }
        _ => Err("Only the main window manages panel windows.".into()),
    }
}

/// A panel window's ground behind its page and, through a clear title bar, in the bar (panels.rs Paint).
fn dressed<'a>(
    builder: tauri::WebviewWindowBuilder<'a, tauri::Wry, tauri::AppHandle>,
    paint: panels::Paint,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, tauri::AppHandle> {
    let builder = builder.background_color(paint.ground());
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(tauri::TitleBarStyle::Transparent);
    builder
}
/// Its title and buttons drawn for a light or a dark bar. The window's own appearance: tauri's `set_theme` turns the
/// whole app on macOS.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn title_appearance(window: &tauri::WebviewWindow, light: bool) {
    #[cfg(target_os = "macos")]
    let _ = window.with_webview(move |webview| {
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        let name = if light { c"NSAppearanceNameAqua" } else { c"NSAppearanceNameDarkAqua" };
        // SAFETY: tauri hands over the live NSWindow on the main thread, and it outlives this closure. The two class
        // methods return autoreleased objects, which setAppearance: keeps for itself.
        unsafe {
            if let Some(ns_window) = (webview.ns_window() as *const AnyObject).as_ref() {
                let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
                let look: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: name];
                let _: () = msg_send![ns_window, setAppearance: look];
            }
        }
    });
}

/// The main window's place on screen in logical px: its outer position and size (a dialog centres over it).
fn webview_bounds(window: &tauri::WebviewWindow) -> Option<panels::Bounds> {
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.outer_size().ok()?.to_logical::<f64>(scale);
    Some(panels::Bounds { x: position.x, y: position.y, width: size.width, height: size.height })
}
/// A window's place on screen in logical px: its outer position and its inner size (how a panel window is built).
fn window_bounds(window: &tauri::Window) -> Option<panels::Bounds> {
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(panels::Bounds { x: position.x, y: position.y, width: size.width, height: size.height })
}
#[tauri::command]
fn desktop_state(
    after_revision: u64,
    app: tauri::AppHandle,
    state: tauri::State<Desktop>,
    songs: tauri::State<songs::State>,
) -> wire::StateDelta {
    let status = state.handle.snapshot();
    let lifecycle = state.handle.lifecycle().phase();
    // File → Export audio… and Export MIDI…, Transport → Click, Loop and Count-in follow the session (menu.rs).
    // (Export's two are off while an export runs: one at a time.)
    let mut shown = menu::shown(&status);
    shown.exportable &= !songs.state().exporting;
    menu::sync(&app, shown);
    let mut songs_state = songs.state();
    if let Some(listen) = songs_state.listen.as_mut() {
        listen.playing = status.listening == Some(export::listen::index(listen.request.finish));
    }
    state
        .delivery
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .read(
            lifecycle,
            status,
            state.library.as_ref(),
            Some(state.maker.state()),
            Some(songs_state),
            after_revision,
        )
}
#[tauri::command]
fn desktop_meters(state: tauri::State<Desktop>) -> wire::Meters {
    delivery::meters(&state.handle)
}

#[tauri::command]
async fn desktop_save(state: tauri::State<'_, Desktop>) -> Result<(), String> {
    let reply = state.handle.request_save()?;
    tauri::async_runtime::spawn_blocking(move || {
        reply
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| {
                "The native save did not complete. Your session is still open; retry saving."
                    .to_owned()
            })?
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn desktop_diagnostic(value: Value, state: tauri::State<Desktop>) -> Result<(), String> {
    // The page's own uncaught errors, for the log (client.ts).
    if let Some(error) = value.get("pageError").and_then(Value::as_str) {
        note_native_audio::logbook::write(format!("page error: {error}"));
        return Ok(());
    }
    // A problem told to the person (src/core/messages.ts), without a name.
    if let Some(message) = value.get("message").and_then(Value::as_str) {
        note_native_audio::logbook::write(format!("told: {message}"));
        return Ok(());
    }
    if let Some(dir) = &state.qa_dir {
        std::fs::write(
            dir.join("frontend.json"),
            serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Independent of the saturated ordinary command lane: releases every held
/// note, including a held sample voice. It no longer ends the session (a
/// busy moment is not a reason to lose it); closing goes through the gate.
#[tauri::command]
fn desktop_panic(state: tauri::State<Desktop>) {
    state.handle.release_player();
}

#[tauri::command]
fn desktop_release(state: tauri::State<Desktop>) {
    state.handle.release_player();
}

/// The recovery screen's Reload: the same close gate as Cmd-Q (unsaved work
/// is saved, or the user decides), then a restart. A session that already
/// ended restarts at once.
#[tauri::command]
fn desktop_restart(app: tauri::AppHandle) {
    closing::request(&app, note_native_audio::lifecycle::Intent::Restart);
}

#[tauri::command]
fn desktop_qa_fault(state: tauri::State<Desktop>) -> Result<(), String> {
    if !state.qa_restart {
        return Err("Fault injection is disabled".into());
    }
    let dir = state.qa_dir.as_ref().ok_or("QA directory missing")?;
    if dir.join("restart-requested").exists() {
        return Err("Restart fault already injected".into());
    }
    std::fs::write(dir.join("restart-requested"), b"native fault admitted")
        .map_err(|e| e.to_string())?;
    state.handle.try_send(Command::InjectFault)
}

#[tauri::command]
fn desktop_qa_finish(
    app: tauri::AppHandle,
    state: tauri::State<Desktop>,
    value: Value,
) -> Result<(), String> {
    if !state.qa_auto {
        return Err("Automated QA is disabled".into());
    }
    let dir = state.qa_dir.as_ref().ok_or("QA directory missing")?;
    std::fs::write(
        dir.join("results.json"),
        serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    state.qa_finished.store(true, Ordering::Release);
    if state.qa_close.is_some() {
        if let Some(window) = app.get_webview_window("main") {
            window.close().map_err(|e| e.to_string())?;
        }
    } else {
        state.handle.close();
        app.exit(0);
    }
    Ok(())
}

/// The stock suite for the QA workflows (`tests/desktop/suite.js` reads it
/// as `window.__noteSuiteSource`): the six ids in the Sound panel's order and
/// each old id's suite instrument and starting controls, straight from
/// `note_instrument::SUITE` and `MIGRATIONS`, so the workflows never carry a
/// copy of a pad position.
fn qa_suite_source() -> Value {
    let ids: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let migrations: serde_json::Map<String, Value> = note_instrument::MIGRATIONS
        .iter()
        .map(|m| {
            let controls: serde_json::Map<String, Value> =
                m.controls.iter().map(|(n, v)| ((*n).to_owned(), json!(v))).collect();
            (m.from.to_owned(), json!([m.to, controls]))
        })
        .collect();
    json!({"ids": ids, "migrations": migrations})
}

/// Files dragged over a window (drop.rs): each phase is handed to the window's page with its position; the drop goes
/// on the drum row the page named, else (the main window) makes an instrument as before.
fn file_drag(window: &tauri::Window, state: &Desktop, drag: &tauri::DragDropEvent, main: bool) {
    let label = window.label().to_owned();
    let scale = window.scale_factor().unwrap_or(1.0);
    let at = |p: &tauri::PhysicalPosition<f64>| Some((p.x / scale, p.y / scale));
    let page = |call: String| {
        if let Some(view) = window.app_handle().get_webview_window(&label) {
            let _ = view.eval(call);
        }
    };
    match drag {
        tauri::DragDropEvent::Enter { paths, position } => {
            state.drags.enter(&label, paths);
            if main && !drop::song_files(paths) {
                state.maker.hovering(paths);
            }
            page(drop::page_call("enter", at(position), paths, None, drop::option_down()));
        }
        tauri::DragDropEvent::Over { position } => page(drop::page_call("over", at(position), &state.drags.paths(&label), None, drop::option_down())),
        tauri::DragDropEvent::Drop { paths, position } => match drop::route(state.drags.end(&label), paths, main) {
            drop::Route::Audio { lane, paths } => {
                if main {
                    state.maker.left();
                }
                let taken = state.handle.request_audio_import(paths.clone(), lane.lane.map(usize::from), lane.at);
                page(match taken {
                    Ok(()) => drop::page_call("drop", at(position), &paths, None, false),
                    Err(_) => drop::page_call("refused", None, &paths, None, false),
                });
            }
            drop::Route::Pad { voice, path, .. } => {
                if main {
                    state.maker.left();
                }
                let action = note_native_audio::control::DrumSampleAction::SetPadSample { voice, path };
                page(match state.handle.request_drum_sample(action) {
                    Ok(_) => drop::page_call("drop", at(position), paths, Some(voice), false),
                    Err(_) => drop::page_call("refused", None, paths, None, false),
                });
            }
            drop::Route::SongFiles(songs) => {
                state.maker.left();
                page(drop::page_call("leave", None, &[], None, false));
                let waiting = window.state::<songs::State>();
                waiting.files.add(songs.iter().cloned());
                waiting.instruments.add(songs);
            }
            drop::Route::Maker => {
                page(drop::page_call("leave", None, &[], None, false));
                state.maker.dropped(paths);
            }
            drop::Route::Nothing => page(drop::page_call("leave", None, &[], None, false)),
        },
        tauri::DragDropEvent::Leave => {
            state.drags.end(&label);
            if main {
                state.maker.left();
            }
            page(drop::page_call("leave", None, &[], None, false));
        }
        _ => {}
    }
}

/// QA drops files on the window through the same call a real drop makes
/// (`WindowEvent::DragDrop`): only an automated run may.
#[tauri::command]
fn desktop_qa_drop(state: tauri::State<Desktop>, paths: Vec<PathBuf>) -> Result<(), String> {
    if !state.qa_auto {
        return Err("Automated QA is disabled".into());
    }
    state.maker.dropped(&paths);
    Ok(())
}

/// Whether the desktop session opens with sound on. A music app plays when it
/// opens; only silent sessions start muted: a hard mute (NOTE_DESKTOP_SILENT),
/// an automated QA run (NOTE_DESKTOP_QA_DIR), and the QA bundle itself
/// (`NOTE QA.app`, however it is launched). The performer can still mute.
fn starts_with_sound(hard_muted: bool, qa_run: bool, qa_bundle: bool) -> bool {
    !hard_muted && !qa_run && !qa_bundle
}
/// Where the log goes: the Mac's folder for logs, under the data folder's own
/// name. A QA run and a chosen data folder keep theirs inside their own.
fn log_folder(data_dir: &Path, chosen: bool, qa_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = qa_dir {
        return Some(dir.join("logs"));
    }
    if chosen {
        return Some(data_dir.join("logs"));
    }
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(PathBuf::from(home).join("Library/Logs").join(data_dir.file_name()?))
}

fn main() {
    // Packaging inspects this before any WebView, device or user data is opened.
    if std::env::args().any(|arg| arg == "--bridge-version") {
        println!("NOTE-DESKTOP-PROTOCOL:{}", wire::VERSION);
        return;
    }
    // Only the words on screen while another NOTE restores a backup.
    if std::env::args().nth(1).as_deref() == Some(restoring::FLAG) {
        restoring::window();
        return;
    }
    update::wait_for_parent();
    // A restore Settings asked for happens before anything opens the Library.
    let restored = update::backup::restore_asked();
    if let Some(result) = update::backup::cli() {
        if let Err(e) = result { eprintln!("NOTE backup failed. {e}"); std::process::exit(1); }
        return;
    }
    let frontend_root = assets::frontend_root();
    // Saved selections that name a retired sampled piano play the stock synth.
    note_native_audio::control::synthesized_pianos_only();
    let qa_dir = qa::var("NOTE_DESKTOP_QA_DIR").map(PathBuf::from);
    let qa_auto = qa_dir.is_some() && qa::var("NOTE_DESKTOP_QA_AUTORUN").is_some();
    let qa_focus = qa_dir.is_some() && qa::var("NOTE_DESKTOP_QA_FOCUS").is_some();
    // QA stays behind the user's work unless the focus test is explicitly
    // requested (background.rs); the real NOTE.app is a normal app.
    let presence = background::presence(
        qa_dir.is_some(),
        qa::in_qa_bundle(),
        qa::var("NOTE_DESKTOP_QA_FOCUS").is_some(),
        qa_auto,
    );
    let qa_restart = qa_auto && qa::var("NOTE_DESKTOP_QA_RESTART").is_some();
    let qa_close = qa_auto
        .then(|| qa::text("NOTE_DESKTOP_QA_CLOSE"))
        .flatten();
    let hard_muted = std::env::var_os("NOTE_DESKTOP_SILENT").is_some();
    // QA never touches the user's session, nor the retired preview's files.
    let data_dir = std::env::var_os("NOTE_DESKTOP_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| qa_dir.as_ref().map(|dir| dir.join("session-data")))
        .or_else(|| {
            note_native_window::persistence::default_directory()
                .map(|dir| dir.with_file_name("NOTE"))
        })
        .expect("NOTE could not find an application data directory");
    if let Some(dir) = log_folder(&data_dir, std::env::var_os("NOTE_DESKTOP_DATA_DIR").is_some(), qa_dir.as_deref()) {
        note_native_audio::logbook::start(&dir, env!("CARGO_PKG_VERSION"));
    }
    // Bring the old bundle id's web view data and defaults across, once, before
    // any web view opens (legacy_id.rs). Only the real app does this: QA runs,
    // the QA bundle and a chosen data folder never touch the person's Library.
    if qa_dir.is_none()
        && std::env::var_os("NOTE_DESKTOP_DATA_DIR").is_none()
        && !qa::in_qa_bundle()
        && qa::in_note_bundle()
    {
        if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
            let library = PathBuf::from(home).join("Library");
            if let Some(report) = legacy_id::migrate(&library, &data_dir.join(legacy_id::MARKER), legacy_id::OLD_ID, legacy_id::NEW_ID) {
                note_native_audio::report!("NOTE moved from {}: {report:?}", legacy_id::OLD_ID);
            }
        }
    }
    // One custom instrument set for the app: the session's host and the
    // library share it.
    let instruments = Instruments::new();
    // The song list first: it may complete an interrupted open of
    // current-loop.json, which the session restores below.
    let songs = songs::start(&data_dir);
    if let Some(words) = restored.or_else(|| update::backup::not_begun(&data_dir)) {
        songs.say(words);
    }
    let library = library::start(&data_dir);
    let catalog = library.as_ref().map(|l| l.catalog());
    let maker = make::Maker::start(make::Setup {
        paths: note_native_audio::library::Paths::resolve(&data_dir),
        catalog: catalog.clone(),
        samples: note_instrument_lab::render::default_samples(),
    });
    let worker = Worker::spawn_interactive_with_library(
        demo::Score {
            bpm: 120.0,
            meter: Some(4.0),
            loop_beats: None,
            events: vec![],
        },
        starts_with_sound(hard_muted, qa_dir.is_some(), qa::in_qa_bundle()),
        hard_muted,
        qa_auto.then_some(if qa_close.as_deref() == Some("soak") {
            360.0
        } else if qa::var("NOTE_DESKTOP_QA_FILM").is_some() {
            // A three-minute song's film, with its scenes.
            900.0
        } else if qa::var("NOTE_DESKTOP_QA_SCENES").is_some()
            || qa::var("NOTE_DESKTOP_QA_MAKE").is_some()
        {
            180.0
        } else {
            90.0
        }),
        None,
        Some(data_dir.clone()),
        instruments.clone(),
        library,
        songs.published.clone(),
    )
    .expect("Native session worker failed");
    let handle = worker.handle.clone();
    #[cfg(unix)]
    let mut agent_endpoint = agent_song::start(&data_dir, handle.clone(), songs.clone())
        .inspect_err(|error| note_native_audio::report!("NOTE live song controls: {error}")).ok();
    let lifecycle = handle.lifecycle().clone();
    let mut context = tauri::generate_context!();
    context.set_assets(Box::new(
        assets::FrontendAssets::open(frontend_root).expect("Packaged NOTE frontend missing"),
    ));
    if qa_dir.is_some() {
        context.config_mut().app.windows[0].url =
            tauri::WebviewUrl::App("index.html?scene=ink&desktop=1&test=1&welcome=0&strip=1".into());
        context.config_mut().app.windows[0].focus = false;
        context.config_mut().app.windows[0].incognito = true;
        // Silent automated cases must remain observable on a locked Mac. The
        // normal app retains WebKit's default background-suspension policy.
        context.config_mut().app.windows[0].background_throttling =
            Some(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    }
    background::configure_window(&mut context.config_mut().app.windows[0], presence);
    // The hidden pro flag (NOTE_PRO=1 at launch): the page shows the sound
    // fields' page (src/desktop/capabilities.ts desktopPro). Off by default,
    // with no entry point in the interface; the engine keeps the fields
    // either way.
    if std::env::var("NOTE_PRO").as_deref() == Ok("1") {
        let window = &mut context.config_mut().app.windows[0];
        if let tauri::WebviewUrl::App(page) = &window.url {
            let page = page.to_string_lossy().into_owned();
            let joint = if page.contains('?') { '&' } else { '?' };
            window.url = tauri::WebviewUrl::App(format!("{page}{joint}pro=1").into());
        }
    }
    let builder = background::configure_builder(tauri::Builder::default(), presence);
    // The menu bar: NOTE's commands and the system's (menu.rs).
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::build).on_menu_event(menu::on_event);
    let mut app = builder
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                background::keep_behind(&window, presence);
            }
            update::settle(app.handle());
            Ok(())
        })
        .manage(songs)
        .manage(update::State::default())
        .manage(export::video::Films::default())
        .manage(video_out::Output::default())
        .manage(Desktop {
            handle,
            library: catalog,
            instruments,
            maker,
            drags: drop::Drags::default(),
            worker: Mutex::new(Some(worker)),
            delivery: Mutex::new(delivery::StateDelivery::default()),
            events: Mutex::new(delivery::EventFan::default()),
            panels: Mutex::new(panels::Panels::default()),
            closing: closing::Gate::new(lifecycle),
            data_dir,
            qa_dir,
            qa_auto,
            qa_focus,
            qa_restart,
            qa_close,
            qa_midi: Mutex::new(note_native_window::midi::QaSources::default()),
            qa_finished: AtomicBool::new(false),
            qa_exit: AtomicI32::new(0),
        })
        .invoke_handler(tauri::generate_handler![
            desktop_command,
            desktop_cancel_loop_load,
            desktop_events,
            desktop_state,
            desktop_meters,
            desktop_save,
            desktop_close_ready,
            desktop_panel,
            desktop_diagnostic,
            desktop_panic,
            desktop_release,
            desktop_restart,
            desktop_qa_fault,
            desktop_qa_finish,
            desktop_qa_drop
            ,qa_midi::desktop_qa_midi
            ,qa_close::desktop_qa_close,qa_close::desktop_qa_storage_fault
            ,songs::desktop_songs
            ,export::desktop_export
            ,export::desktop_export_cancel
            ,export::desktop_export_dismiss
            ,export::listen::desktop_finish_listen
            ,export::video::desktop_film_job
            ,export::video::desktop_film_frames
            ,export::video::desktop_film_done
            ,export::video::desktop_film_failed
            ,settings::desktop_settings
            ,update::desktop_update
            ,video_out::desktop_video
            ,skills::skills_list,skills::skill_read,skills::skill_copy,skills::skill_remove
            ,skills::skill_reveal,skills::skill_import,skills::skill_choose,skills::skills_folder
            ,make::desktop_make
            ,menu::desktop_menu,menu::desktop_edit_menu
            ,alert::desktop_alert
            ,drop::desktop_drop_target
            ,drop::desktop_pick_drum_sound
            ,drop::desktop_import_audio
            ,song_file::desktop_song_file_save
            ,song_file::desktop_song_file_open
            ,instrument_file::desktop_instrument_file_export
            ,instrument_file::desktop_instrument_file_import
            ,instrument_file::desktop_instrument_delete
            ,instrument_file::desktop_instrument_delete_question
            ,library_files::desktop_kit_file_export
            ,library_files::desktop_kit_file_import
            ,library_files::desktop_chain_file_export
            ,library_files::desktop_chain_file_import
            ,library_files::desktop_chain_rename
            ,library_files::desktop_chain_delete
            ,library_files::desktop_character_file_export
            ,library_files::desktop_character_file_import
            ,library_files::desktop_track_save_instrument
            ,library_files::desktop_library_file_import
            ,song_file::desktop_midi_import
        ])
        .on_page_load(|webview, payload| {
            // Only the main window's page load resets the session's page-owned work; a floating panel's page is not the
            // session's page (panels.rs).
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Started {
                webview.state::<Desktop>().handle.release_player();
                webview.state::<Desktop>().handle.cancel_loop_load(None);
                // A reload stops score playback and the click, keeping native
                // Tracks intact.
                webview.state::<Desktop>().handle.send(Command::Stop);
                // The new page reads the songs' phase on connect; an open left
                // unresolved (its rollback could not be written) resolves now.
                webview.state::<songs::State>().reconcile_after_reload();
            }
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Finished
                && webview.state::<Desktop>().qa_dir.is_some()
            {
                let _ = webview.eval(include_str!("../../tests/desktop/probe.js"));
                // The stock suite and its old-id table, for every workflow:
                // the engine's own table, then the workflows' view of it.
                let _ = webview.eval(format!("window.__noteSuiteSource={};", qa_suite_source()));
                let _ = webview.eval(include_str!("../../tests/desktop/suite.js"));
                if webview.state::<Desktop>().qa_auto {
                    let state=webview.state::<Desktop>();
                    if state.qa_restart {
                        let after=state.qa_dir.as_ref().is_some_and(|d|d.join("restart-requested").exists());
                        let _=webview.eval(format!("window.__noteDesktopAfterRestart={after};"));
                        let _=webview.eval(include_str!("../../tests/desktop/restart.js"));
                    } else if let Some(phase) = qa::text("NOTE_DESKTOP_QA_FILM") {
                        // Video export (tests/desktop/film-workflow.js; scripts/test-desktop-film.mjs). A capture
                        // experiment may hand its own script instead (NOTE_DESKTOP_QA_FILM_SCRIPT, QA only).
                        let _ = webview.eval(format!("window.__noteFilmPhase={};window.__noteBridgeVersion={};window.__noteFilmScene={};", json!(phase), note_desktop_protocol::VERSION, json!(qa::text("NOTE_DESKTOP_QA_FILM_SCENE"))));
                        match qa::var("NOTE_DESKTOP_QA_FILM_SCRIPT").and_then(|p| std::fs::read_to_string(p).ok()) {
                            Some(script) => { let _ = webview.eval(script); }
                            None => { let _ = webview.eval(include_str!("../../tests/desktop/film-workflow.js")); }
                        }
                    } else if let Some(phase)=qa::text("NOTE_DESKTOP_QA_SCENES") {
                        let expected=state.qa_dir.as_ref().and_then(|dir|std::fs::read(dir.join("expected.json")).ok()).and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
                        let _=webview.eval(format!("window.__noteScenesPhase={};window.__noteScenesExpected={};",json!(phase),json!(expected)));
                        let _=webview.eval(include_str!("../../tests/desktop/scenes-workflow.js"));
                    } else if let Some(phase)=qa::text("NOTE_DESKTOP_QA_MIDI") {
                        let expected=state.qa_dir.as_ref().and_then(|dir|std::fs::read(dir.join("expected.json")).ok()).and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
                        let _=webview.eval(format!("window.__noteMidiPhase={};window.__noteMidiExpected={};",json!(phase),json!(expected)));
                        let _=webview.eval(include_str!("../../tests/desktop/midi-workflow.js"));
                    } else if let Some(phase)=qa::text("NOTE_DESKTOP_QA_MUSIC_CAPTURE") {
                        let expected=state.qa_dir.as_ref().and_then(|dir|std::fs::read(dir.join("expected.json")).ok()).and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
                        let _=webview.eval(format!("window.__noteMusicCapturePhase={};window.__noteMusicCaptureExpected={};",json!(phase),json!(expected)));
                        let _=webview.eval(include_str!("../../tests/desktop/music-capture-workflow.js"));
                    } else if let Some(phase)=qa::text("NOTE_DESKTOP_QA_LOOP_LOAD") {
                        let expected=state.qa_dir.as_ref().and_then(|dir|std::fs::read(dir.join("expected.json")).ok()).and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
                        let _=webview.eval(format!("window.__noteLoopLoadPhase={};window.__noteLoopLoadExpected={};",json!(phase),json!(expected)));
                        let _=webview.eval(include_str!("../../tests/desktop/loop-load-workflow.js"));
                    } else if let Some(phase)=qa::text("NOTE_DESKTOP_QA_CONTROLS") {
                        let expected=state.qa_dir.as_ref()
                            .and_then(|dir|std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
                        let _=webview.eval(format!("window.__noteControlsPhase={};window.__noteControlsExpected={};",json!(phase),json!(expected)));
                        let _=webview.eval(include_str!("../../tests/desktop/controls-workflow.js"));
                    } else if let Some(phase)=qa::text("NOTE_DESKTOP_QA_EDITS") {
                        let expected=state.qa_dir.as_ref()
                            .and_then(|dir|std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
                        let _=webview.eval(format!("window.__noteEditPhase={};window.__noteEditExpected={};",json!(phase),json!(expected)));
                        let _=webview.eval(include_str!("../../tests/desktop/edit-workflow.js"));
                    } else if let Some(phase) = qa::text("NOTE_DESKTOP_QA_MAKE") {
                        let dir = state.qa_dir.as_ref();
                        let expected = dir
                            .and_then(|dir| std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                        let recording = qa::text("NOTE_DESKTOP_QA_RECORDING");
                        let _ = webview.eval(format!("window.__noteMakePhase={};window.__noteMakeExpected={};window.__noteMakeRecording={};", json!(phase), json!(expected), json!(recording)));
                        let _ = webview.eval(include_str!("../../tests/desktop/make-workflow.js"));
                    } else if let Some(phase) = qa::text("NOTE_DESKTOP_QA_LIBRARY") {
                        let expected = state.qa_dir.as_ref()
                            .and_then(|dir| std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                        let _ = webview.eval(format!("window.__noteLibraryPhase={};window.__noteLibraryExpected={};", json!(phase), json!(expected)));
                        let _ = webview.eval(include_str!("../../tests/desktop/library-workflow.js"));
                    } else if let Some(phase) = qa::text("NOTE_DESKTOP_QA_AUDIO") {
                        let expected = state.qa_dir.as_ref()
                            .and_then(|dir| std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                        let _ = webview.eval(format!("window.__noteAudioPhase={};window.__noteAudioExpected={};", json!(phase), json!(expected)));
                        let _ = webview.eval(include_str!("../../tests/desktop/audio-workflow.js"));
                    } else if let Some(phase) = qa::text("NOTE_DESKTOP_QA_SOUND") {
                        let expected = state.qa_dir.as_ref()
                            .and_then(|dir| std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                        let _ = webview.eval(format!("window.__noteSoundPhase={};window.__noteSoundExpected={};", json!(phase), json!(expected)));
                        let _ = webview.eval(include_str!("../../tests/desktop/sound-workflow.js"));
                    } else if let Some(phase) = qa::text("NOTE_DESKTOP_QA_TRACKS") {
                        let expected = state.qa_dir.as_ref()
                            .and_then(|dir| std::fs::read(dir.join("expected.json")).ok())
                            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                        let _ = webview.eval(format!("window.__noteTracksPhase={};window.__noteTracksExpected={};", json!(phase), json!(expected)));
                        let _ = webview.eval(include_str!("../../tests/desktop/tracks-workflow.js"));
                    } else if let Some(phase)=&state.qa_close {
                        let _=webview.eval(format!("window.__noteClosePhase={};",json!(phase)));
                        let _=webview.eval(include_str!("../../tests/desktop/close-workflow.js"));
                    } else if qa::var("NOTE_DESKTOP_QA_HARDENING").is_some() {
                        let _ = webview.eval(include_str!("../../tests/desktop/hardening.js"));
                    } else {let _ = webview.eval(include_str!("../../tests/desktop/scenario.js"));}
                }
                if webview.state::<Desktop>().qa_focus {
                    let _ = webview.eval(include_str!("../../tests/desktop/focus.js"));
                }
            }
        })
        .on_window_event(|window, event| {
            // The audience window never owns transport or the app's quit sequence; leaving NOTE from it is still leaving.
            if window.label() == video_out::LABEL {
                if matches!(event, tauri::WindowEvent::Focused(false)) {
                    focus::lost(window.app_handle(), |app| app.state::<Desktop>().handle.release_player());
                }
                return;
            }
            match event {
                tauri::WindowEvent::Focused(true) => menu::window_front(window.app_handle(), window.label(), false),
                tauri::WindowEvent::Destroyed => menu::window_front(window.app_handle(), window.label(), true),
                _ => {}
            }
            let state = window.state::<Desktop>();
            // A floating panel's window (panels.rs) is not the app: its close closes only it, and how it ended (its Put
            // back, or closed) waits for the main page's next status.
            if let Some(panel) = panels::panel_of(window.label()) {
                match event {
                    // Files over the Drums window: its grid may take them (drop.rs); elsewhere in it a drop does nothing.
                    tauri::WindowEvent::DragDrop(drag) if panel == "drums" => file_drag(window, &state, drag, false),
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                        if let Some(bounds) = window_bounds(window) {
                            state.panels.lock().unwrap_or_else(|e| e.into_inner()).moved(panel, bounds);
                        }
                    }
                    tauri::WindowEvent::Focused(false) => {
                        focus::lost(window.app_handle(), |app| app.state::<Desktop>().handle.release_player())
                    }
                    tauri::WindowEvent::Destroyed => {
                        // A Fill held in the window cannot be let go from it any more.
                        if panels::holds_fill(panel) {
                            state.handle.send(Command::DrumFill(false));
                        }
                        state.panels.lock().unwrap_or_else(|e| e.into_inner()).destroyed(panel);
                        // The Export window closed: the main window's voice carries the export again (and, once it is
                        // over, its ending is dismissed with the window).
                        if panel == panels::EXPORT {
                            let songs = window.state::<songs::State>();
                            songs.exports.window(false);
                            export::listen::close(&state.handle, &songs.exports);
                        }
                        if panel == panels::INSTRUMENT {
                            state.maker.window(false);
                        }
                        state.events.lock().unwrap_or_else(|e| e.into_inner()).forget(window.label());
                    }
                    _ => {}
                }
                return;
            }
            match event {
                // A recording dropped on the window becomes an instrument.
                // A recording dropped on the window becomes an instrument, unless the Drums grid takes it (drop.rs).
                tauri::WindowEvent::DragDrop(drag) => file_drag(window, &state, drag, true),
                tauri::WindowEvent::Focused(false) => focus::lost(window.app_handle(), |app| {
                    let state = app.state::<Desktop>();
                    let before=state.handle.snapshot();
                    state.handle.release_player();
                    if before.audio.as_ref().is_some_and(|a| a.held > 0) {
                        if let Some(dir)=state.qa_dir.clone() {
                            let handle=state.handle.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(250));
                                let after=handle.snapshot();
                                let value=json!({"nativeFocusLoss":true,"beforeHeld":before.audio.as_ref().map(|a|a.held),"afterHeld":after.audio.as_ref().map(|a|a.held),"error":after.error});
                                let _=std::fs::write(dir.join("focus.json"),serde_json::to_vec_pretty(&value).unwrap());
                            });
                        }
                    }
                }),
                tauri::WindowEvent::CloseRequested { api,.. } if !state.closing.allowed() => {
                    api.prevent_close();closing::request(window.app_handle(),note_native_audio::lifecycle::Intent::Window);
                }
                // Allowed, or the window is gone without asking: a forced
                // close through the same lifecycle (the gate then allows
                // the exit too).
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed => {
                    closing::trace(window.app_handle(),"window-closing",None);
                    // The panels' windows go with the main one.
                    for (label, other) in window.app_handle().webview_windows() {
                        if label == video_out::LABEL || panels::panel_of(&label).is_some() { let _ = other.close(); }
                    }
                    state.handle.close()
                }
                _ => {}
            }
        })
        .build(context)
        .expect("NOTE desktop shell failed");
    background::configure_app(&mut app, presence);
    app.run(move |app, event| {
            song_file::waiting::run_event(app, &event);
            if let tauri::RunEvent::ExitRequested {code:None,api,..}=&event {
                if !app.state::<Desktop>().closing.allowed() {api.prevent_exit();closing::request(app,note_native_audio::lifecycle::Intent::Quit);}
            }
            if let tauri::RunEvent::Exit = event {
                #[cfg(unix)]
                drop(agent_endpoint.take());
                let state = app.state::<Desktop>();
                let worker = state.worker.lock().unwrap().take();
                if let Some(worker) = worker {
                    let joined = worker.join();
                    if let Some(dir) = &state.qa_dir {
                        let report = match joined.result {
                            Ok(mut capture) => {
                                capture.report["window"]["controlThreadJoined"] =
                                    json!(joined.joined);
                                let saved = std::fs::File::create(dir.join("native.wav"))
                                    .map_err(|e| e.to_string())
                                    .and_then(|file| note_native_audio::device::wav(
                                        &mut std::io::BufWriter::new(file), &capture.samples, capture.rate));
                                if let Err(error) = saved {
                                    capture.report["success"] = json!(false);
                                    capture.report["qaCaptureError"] = json!(&error);
                                    if capture.report["error"].is_null() {
                                        capture.report["error"] = json!(format!("QA WAV export: {error}"));
                                    }
                                }
                                capture.report
                            }
                            Err(error) => json!({"error":error}),
                        };
                        let name=if state.qa_restart && !report["error"].is_null() && !dir.join("native-before-restart.json").exists() {"native-before-restart.json"} else {"native.json"};
                        let _ = std::fs::write(
                            dir.join(name),
                            serde_json::to_vec_pretty(&report).unwrap(),
                        );
                    }
                }
                update::restart(app);
                note_native_audio::logbook::ended_cleanly();
                let code = state.qa_exit.load(Ordering::Acquire);
                if code != 0 {
                    std::process::exit(code);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_core::looper;
    fn translate_test(message: Message) -> Result<Command, String> {
        translate(message, None)
    }
    #[test]
    fn the_log_is_named_after_the_data_folder_and_stays_inside_a_chosen_one() {
        let data = Path::new("/d/Some Preview");
        assert!(log_folder(data, false, None).unwrap().ends_with("Library/Logs/Some Preview"));
        assert_eq!(log_folder(data, true, None), Some(data.join("logs")));
        assert_eq!(log_folder(data, false, Some(Path::new("/q"))), Some(PathBuf::from("/q/logs")));
    }
    /// The QA workflows' suite table is the engine's, entry for entry.
    #[test]
    fn the_qa_suite_source_is_the_engines_table() {
        let source = qa_suite_source();
        let ids: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
        assert_eq!(source["ids"], json!(ids));
        let migrations = source["migrations"].as_object().unwrap();
        assert_eq!(migrations.len(), note_instrument::MIGRATIONS.len());
        for m in note_instrument::MIGRATIONS {
            let entry = &migrations[m.from];
            assert_eq!(entry[0], m.to);
            assert_eq!(entry[1].as_object().unwrap().len(), m.controls.len());
            for (name, value) in m.controls {
                assert_eq!(entry[1][*name].as_f64(), Some(*value), "{} {name}", m.from);
            }
        }
    }
    /// The app opens with sound on; QA (a run, the QA bundle) and a hard
    /// mute stay silent.
    #[test]
    fn a_normal_session_starts_with_sound_and_qa_does_not() {
        assert!(starts_with_sound(false, false, false), "the app plays");
        assert!(!starts_with_sound(true, false, false), "hard mute");
        assert!(!starts_with_sound(false, true, false), "a QA run");
        assert!(!starts_with_sound(false, false, true), "the QA bundle");
        assert!(!starts_with_sound(true, true, true));
    }
    #[test]
    fn live_input_requires_restored_preferences_and_completed_storage_loading() {
        use note_native_audio::lifecycle::Phase;
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = note_native_audio::control::Host::interactive(port, 48000, None).unwrap();
        let mut status = Status {
            ready: true,
            audio: Some(host.snapshot()),
            ..Default::default()
        };
        assert!(require_live_input_ready(Phase::Ready, &status).is_err());
        host.initialize_music_settings(host.music_settings())
            .unwrap();
        status.audio = Some(host.snapshot());
        assert!(require_live_input_ready(Phase::Ready, &status).is_ok());
        assert!(require_live_input_ready(Phase::Starting, &status).is_err());
        for closing in [Phase::Preparing, Phase::Saving, Phase::Decision, Phase::Draining] {
            assert!(require_live_input_ready(closing, &status).is_err(), "{closing:?}");
        }
        status.output=Some(note_native_audio::device::OutputStatus {
            info:note_native_audio::device::OutputInfo {name:"Test output".into(),sample_rate:48000,channels:2,sample_format:"F32".into(),buffer_frames:None,buffer_requested:None},
            selected:None,available:false,error:Some("Disconnected".into()),notice:None,route_changes:0,realtime_warnings:0,overloads:0,callback_share:0.0,error_kind:None,changing:false,buffer:256,
        });
        assert!(require_live_input_ready(Phase::Ready, &status).is_err());
        assert_eq!(delivery::phase(Phase::Ready, &status), wire::SessionPhase::Degraded);
        status.output.as_mut().unwrap().available=true;
        status.output.as_mut().unwrap().changing=true;
        assert!(require_live_input_ready(Phase::Ready, &status).is_ok(),"Preparing another output must not block input to the working stream");
        status.storage.loading = true;
        assert!(require_live_input_ready(Phase::Ready, &status).is_err());
        assert_eq!(delivery::phase(Phase::Ready, &status), wire::SessionPhase::Starting);
        status.storage.loading = false;
        status.ready = false;
        assert!(require_live_input_ready(Phase::Ready, &status).is_err());
        status.ready = true;
        status.error = Some("Device failed.".into());
        assert_eq!(delivery::phase(Phase::Ready, &status), wire::SessionPhase::Failed);
        host.stop("readiness-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn auditions_reach_the_engine_only_as_valid_notes() {
        assert!(matches!(
            translate_test(Message::AuditionOn {
                track: 1,
                midi: 64,
                velocity: 0.8
            }),
            Ok(Command::AuditionOn {
                track: 1,
                midi: 64,
                ..
            })
        ));
        assert!(matches!(
            translate_test(Message::AuditionOff),
            Ok(Command::AuditionOff)
        ));
        for (track, midi, velocity) in [
            (note_core::config::TRACK_COUNT as u8, 60, 0.5),
            (0, 128, 0.5),
            (0, 60, f64::NAN),
            (0, 60, 1.5),
        ] {
            assert!(translate_test(Message::AuditionOn {
                track,
                midi,
                velocity
            })
            .is_err());
        }
    }
    #[test]
    fn rejects_invalid_input_before_native_admission() {
        assert!(translate_test(Message::On {
            midi: 128,
            velocity: 0.7,
            x: None,
            y: None,
            age: None
        })
        .is_err());
        assert!(translate_test(Message::On {
            midi: 60,
            velocity: f64::NAN,
            x: None,
            y: None,
            age: None
        })
        .is_err());
        assert!(translate_test(Message::Drag {
            midi: 60,
            x: 0.5,
            y: 0.5,
            bend: f64::INFINITY,
            voice: 1
        })
        .is_err());
        assert!(translate_test(Message::Instrument {
            id: "Unknown sound".into()
        })
        .is_err());
        // A track past the engine's capacity is refused before admission; one
        // within it but past the song's count goes to the looper, which puts
        // that track in use (looper/track_count_tests.rs
        // arming_a_later_track_puts_it_in_use_for_good,
        // a_setting_on_a_later_track_puts_it_in_use).
        let track_action = |action: &str, track: u8| {
            translate_test(Message::Loop {
                action: action.into(),
                track: Some(track),
                value: Some(1.0),
                ticket: None,
                gesture: None,
            })
        };
        let past = note_core::config::TRACK_COUNT as u8;
        for action in ["arm", "mute", "solo", "clearTrack", "quantize"] {
            assert!(track_action(action, past).is_err(), "{action} {past}");
            assert!(track_action(action, past - 1).is_ok(), "{action} {}", past - 1);
        }
        // A two-target record names no MIDI track past capacity.
        assert!(matches!(
            translate_test(Message::Loop {
                action: "targets".into(),
                track: Some(past),
                value: None,
                ticket: None,
                gesture: None,
            }),
            Ok(Command::Loop(looper::Command::RecordTargets { midi: None, .. }))
        ));
        assert!(matches!(
            track_action("arm", 2),
            Ok(Command::Loop(looper::Command::Arm(t))) if t == 2.0
        ));
        assert!(translate_test(Message::TrackKind {
            track: past,
            kind: note_core::loop_format::TrackKind::Midi
        })
        .is_err());
        assert!(translate_test(Message::Instrument { id: "lofi".into() }).is_ok());
        // A library id must be listed by the library.
        assert!(translate_test(Message::Instrument {
            id: "my-guitar".into()
        })
        .is_err());
    }
    /// A transport request is one command carrying its ticket, so the engine
    /// answers it in the turn it runs or refuses it; never a second send that
    /// can fail apart from it.
    #[test]
    fn a_transport_request_carries_its_ticket() {
        let record = |ticket| Message::Loop {
            action: "record".into(),
            track: None,
            value: None,
            ticket,
            gesture: None,
        };
        assert!(matches!(
            request(record(Some(9)), None),
            Ok(Command::LoopRequest(note_core::looper::Command::Record, 9))
        ));
        assert!(matches!(
            request(record(None), None),
            Ok(Command::Loop(note_core::looper::Command::Record))
        ));
    }
}
