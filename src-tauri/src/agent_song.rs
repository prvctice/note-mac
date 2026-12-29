//! The external MCP process edits the same session as the desktop controls.
//! Only the owner of the private socket directory can connect.
use super::songs;
use note_core::{
    agent_socket as wire,
    drum_machine::{self as drums, DrumEdit, Pattern, Step},
};
use note_native_audio::control::LoopSnapshot;
use note_native_window::session::Handle;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub struct Endpoint {
    file: PathBuf,
    socket: PathBuf,
    session: String,
    closing: Arc<AtomicBool>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.socket); // wake the idle accept loop
        if fs::read_to_string(&self.file).ok().as_deref() == Some(self.session.as_str()) {
            let _ = fs::remove_file(&self.file);
        }
        let _ = fs::remove_file(&self.socket);
        if let Some(parent) = self.socket.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
}

pub fn start(directory: &Path, handle: Handle, songs: songs::State) -> Result<Endpoint, String> {
    songs.with_current(|_| Ok(()))?; // A second process cannot advertise the first one's song library.
    let session = format!(
        "{:x}-{:x}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let socket = wire::socket_path(&session).map_err(|e| e.to_string())?;
    let file = directory.join(wire::SESSION_FILE);
    // Recover only the stale socket advertised by this library after a crash.
    if let Ok(old) = fs::read_to_string(&file) {
        if let Ok(stale) = wire::socket_path(&old) {
            if fs::symlink_metadata(&stale).is_ok_and(|m| m.file_type().is_socket())
                && UnixStream::connect(&stale)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused)
            {
                let _ = fs::remove_file(&stale);
                let _ = fs::remove_dir(stale.parent().unwrap());
            }
        }
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(socket.parent().unwrap())
        .map_err(|e| e.to_string())?;
    let closing = Arc::new(AtomicBool::new(false));
    let endpoint = Endpoint {
        file,
        socket,
        session: session.clone(),
        closing: closing.clone(),
    };
    let listener = UnixListener::bind(&endpoint.socket).map_err(|e| e.to_string())?;
    let temporary = directory.join(format!(".agent-session-{session}"));
    fs::write(&temporary, &session)
        .and_then(|()| fs::rename(&temporary, &endpoint.file))
        .map_err(|e| e.to_string())?;
    let directory = directory.to_path_buf();
    std::thread::Builder::new()
        .name("note-agent-song".into())
        .spawn(move || {
            for connection in listener.incoming() {
                let Ok(stream) = connection else { break };
                if closing.load(Ordering::Acquire) {
                    break;
                }
                if stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .is_err()
                    || stream
                        .set_write_timeout(Some(Duration::from_secs(5)))
                        .is_err()
                {
                    continue;
                }
                let message = wire::read_message(&stream, wire::MAX_REQUEST);
                if closing.load(Ordering::Acquire) {
                    break;
                }
                let reply = message
                    .map_err(|e| e.to_string())
                    .and_then(|request| dispatch(&request, &handle, &songs, &session, &directory));
                let reply = match reply {
                    Ok(result) => json!({"result": result}),
                    Err(error) => json!({"error": error}),
                };
                let _ = wire::write_message(&stream, &reply);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(endpoint)
}

const WAIT: Duration = Duration::from_secs(5);
fn dispatch(
    request: &Value,
    handle: &Handle,
    songs: &songs::State,
    session: &str,
    directory: &Path,
) -> Result<Value, String> {
    let tool = request["tool"].as_str().ok_or("Missing song tool.")?;
    let args = &request["arguments"];
    let writing = match tool {
        "get_song_drums" | "get_song_arrangement" | "master_song_export" => false,
        "put_song_drums" | "edit_song_drum_steps" | "edit_song_arrangement" => true,
        _ => return Err("Unknown live song tool.".into()),
    };
    songs.with_current(|id| {
        let status = handle.snapshot();
        if !status.ready || status.storage.loading {
            return Err("NOTE is still loading the song. Try again.".into());
        }
        let captured = handle
            .request_music_capture()?
            .recv_timeout(WAIT)
            .map_err(|_| "NOTE did not answer the song read.")??;
        let view = &captured.arrangement.arrangement;
        let meter = view.state.meter.unwrap_or_default().bar();
        let matches_read = args["session"] == session
            && args["song_id"] == id
            && args["revision"].as_u64() == Some(view.revision);
        if (writing || tool == "master_song_export") && !matches_read {
            return Err("The session, song, or revision changed. Read the song again before editing.".into());
        }
        let mut result = match tool {
            "master_song_export" => {
                let audio = status.audio.as_ref().ok_or("The song's audio engine is unavailable.")?;
                if note_native_audio::bounce::recording(view) {
                    return Err("Stop recording before exporting.".into());
                }
                let document = view.document.as_ref().as_ref()
                    .filter(|d| d.length > 0.0 && d.playable())
                    .ok_or("Record something before exporting.")?;
                json!({
                    "document": note_native_window::persistence::public_loop_document(document)?,
                    "preferences": captured.preferences.merge(json!({}))?,
                    "song_mix": captured.song_mix.to_value(),
                    "tempo": view.tempo,
                    "library": note_native_audio::library::Paths::resolve(directory).root,
                    "fallback": audio.choice.id(),
                    "clip_budget": audio.audio_tracks.as_ref().map(|t| t.budget_bytes.saturating_sub(t.loaded_bytes)),
                })
            }
            "get_song_drums" => read_drums(view, args)?,
            "put_song_drums" => put_drums(view, args, handle, meter)?,
            "edit_song_drum_steps" => edit_drums(view, args, handle)?,
            _ => super::agent_arrangement::dispatch(tool, args, handle, view, meter)?,
        };
        if writing {
            let saved = handle.request_save().and_then(|reply| {
                reply.recv_timeout(Duration::from_secs(12))
                    .map_err(|_| "Save acknowledgement timed out.".to_string())?
            });
            saved.map_err(|e| format!("The edit was applied to the open song, but saving failed: {e}. Read the song before retrying."))?;
        }
        result["song_id"] = json!(id);
        result["session"] = json!(session);
        if result.get("revision").is_none() {
            result["revision"] = json!(view.revision);
        }
        Ok(result)
    })
}

const VOICES: [&str; drums::VOICES] = [
    "kick",
    "rim",
    "snare",
    "clap",
    "closed hat",
    "open hat",
    "low tom",
    "mid tom",
    "high tom",
    "crash",
    "ride",
    "percussion",
];
fn requested_slot(args: &Value, selected: u16) -> Result<u16, String> {
    Ok(match args.get("slot") {
        None => selected,
        Some(n) => n
            .as_u64()
            .filter(|v| *v < u64::from(drums::SLOTS))
            .ok_or("Invalid drum slot.")? as u16,
    })
}
fn current_drums(view: &LoopSnapshot) -> Option<&drums::DrumMachine> {
    view.document
        .as_ref()
        .as_ref()
        .and_then(|d| d.drums.as_deref())
}
fn read_drums(view: &LoopSnapshot, args: &Value) -> Result<Value, String> {
    let blank = drums::DrumMachine::default();
    let machine = current_drums(view).unwrap_or(&blank);
    let slot = requested_slot(args, machine.selected)?;
    let pattern = machine.pattern(slot);
    let hits = pattern
        .lanes
        .iter()
        .enumerate()
        .flat_map(|(voice, lane)| {
            lane.steps.iter().map(move |s| {
                json!({
                    "voice":voice, "step":s.at, "velocity":s.velocity, "nudge":s.nudge,
                    "probability":s.probability, "ratchet":s.ratchet
                })
            })
        })
        .collect::<Vec<_>>();
    let patterns = machine
        .patterns
        .iter()
        .map(|p| {
            json!({"slot":p.slot, "name":p.name, "length":p.length,
        "hits":p.lanes.iter().map(|l| l.steps.len()).sum::<usize>()})
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"tempo":view.tempo, "kit":machine.kit, "voices":VOICES, "mode":machine.mode,
        "selected":machine.selected, "chain":machine.chain, "patterns":patterns, "pattern":pattern,
        "hits":hits, "playable":machine.has_beat()}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputPattern {
    length: u8,
    hits: Vec<Hit>,
    name: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hit {
    voice: u8,
    step: u8,
    velocity: Option<f64>,
    nudge: Option<i16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepEdit {
    voice: u8,
    step: u8,
    move_to: Option<u8>,
    velocity: Option<f64>,
    nudge: Option<i16>,
    probability: Option<u8>,
    ratchet: Option<u8>,
    #[serde(default)]
    remove: bool,
}

fn revise_step(pattern: &mut Pattern, change: StepEdit) -> Result<(), &'static str> {
    let voice = usize::from(change.voice);
    if voice >= drums::VOICES || change.step >= drums::MAX_STEPS {
        return Err("Unknown drum voice or step.");
    }
    let length = pattern.lane_length(voice);
    let lane = &mut pattern.lanes[voice];
    let changes_sound = change.velocity.is_some()
        || change.nudge.is_some()
        || change.probability.is_some()
        || change.ratchet.is_some();
    if change.remove {
        if changes_sound || change.move_to.is_some() {
            return Err("A removal cannot also move or modify a hit.");
        }
        lane.remove(change.step)
            .ok_or("There is no hit to remove.")?;
        return Ok(());
    }
    if !changes_sound && change.move_to.is_none() {
        return Err("Give a field to set, a move_to step, or remove.");
    }
    if change.velocity.is_some_and(|v| !(0.0..=1.0).contains(&v))
        || change
            .nudge
            .is_some_and(|n| !(-drums::MAX_NUDGE..=drums::MAX_NUDGE).contains(&n))
        || change.probability.is_some_and(|p| p > 100)
        || change
            .ratchet
            .is_some_and(|r| !(1..=drums::MAX_RATCHET).contains(&r))
    {
        return Err("A drum step field is outside its range.");
    }
    let mut step = match lane.step(change.step) {
        Some(current) => current.clone(),
        None if change.move_to.is_some() => return Err("There is no hit to move."),
        None if change.step >= length => return Err("The new hit would be outside the lane."),
        None => Step::new(change.step),
    };
    if let Some(to) = change.move_to {
        if to >= length || (to != change.step && lane.step(to).is_some()) {
            return Err("The move destination is occupied or outside the lane.");
        }
        lane.remove(change.step);
        step.at = to;
    }
    if let Some(v) = change.velocity {
        step.velocity = v;
    }
    if let Some(n) = change.nudge {
        step.nudge = n;
    }
    if let Some(p) = change.probability {
        step.probability = p;
    }
    if let Some(r) = change.ratchet {
        step.ratchet = r;
    }
    lane.put(step);
    Ok(())
}

fn edit_drums(view: &LoopSnapshot, args: &Value, handle: &Handle) -> Result<Value, String> {
    let blank = drums::DrumMachine::default();
    let machine = current_drums(view).unwrap_or(&blank);
    let slot = requested_slot(args, machine.selected)?;
    let mut pattern = machine.pattern(slot);
    let changes = args["changes"]
        .as_array()
        .filter(|c| (1..=768).contains(&c.len()))
        .ok_or("Give 1–768 step changes.")?;
    for (index, change) in changes.iter().enumerate() {
        let change =
            serde_json::from_value(change.clone()).map_err(|e| format!("Change {index}: {e}"))?;
        revise_step(&mut pattern, change).map_err(|e| format!("Change {index}: {e}"))?;
    }
    let (changed, revision) = handle
        .request_drum_at(
            DrumEdit::Paste { to: slot, pattern },
            None,
            Some(view.revision),
        )?
        .recv_timeout(WAIT)
        .map_err(|_| "No editing receipt. Read the song before retrying.")??;
    Ok(
        json!({"revision":revision, "slot":slot, "changed":changed.is_some(), "changes":changes.len()}),
    )
}

fn parse_pattern(value: &Value) -> Result<Pattern, String> {
    let input: InputPattern =
        serde_json::from_value(value.clone()).map_err(|e| format!("Invalid pattern: {e}"))?;
    if !(1..=drums::MAX_STEPS).contains(&input.length)
        || input.hits.is_empty()
        || input.hits.len() > usize::from(input.length) * drums::VOICES
    {
        return Err(
            "Use 1–64 sixteenth-note steps and at least one hit within those steps.".into(),
        );
    }
    let mut p = Pattern::new(0);
    p.length = input.length;
    p.name = input
        .name
        .map(|n| drums::sanitize_name(&n).ok_or("The pattern name is empty."))
        .transpose()?;
    for (i, hit) in input.hits.into_iter().enumerate() {
        let mut step = Step::new(hit.step);
        step.velocity = hit.velocity.unwrap_or(drums::DEFAULT_VELOCITY);
        step.nudge = hit.nudge.unwrap_or(0);
        let lane = p
            .lanes
            .get_mut(usize::from(hit.voice))
            .ok_or_else(|| format!("Unknown voice in hit {i}."))?;
        if hit.step >= p.length
            || !(0.0..=1.0).contains(&step.velocity)
            || !(-drums::MAX_NUDGE..=drums::MAX_NUDGE).contains(&step.nudge)
            || lane.step(hit.step).is_some()
        {
            return Err(format!(
                "Hit {i} has an invalid step, velocity, timing, or duplicate voice/step."
            ));
        }
        lane.put(step);
    }
    Ok(p)
}
fn put_drums(
    view: &LoopSnapshot,
    args: &Value,
    handle: &Handle,
    meter: f64,
) -> Result<Value, String> {
    let pattern = parse_pattern(&args["pattern"])?;
    let start_bar = args
        .get("start_bar")
        .map(|n| {
            n.as_u64()
                .filter(|b| (1..=drums::MAX_CHAIN as u64).contains(b))
                .map(|b| (b - 1) as u16)
                .ok_or("Invalid starting bar.")
        })
        .transpose()?;
    // The reference is in four-beat bars; each becomes a bar of the song.
    let bars = (pattern.beats() / 4.0).ceil() as u16;
    let song_bars = (view.state.beats / meter).ceil() as u16;
    let edit = DrumEdit::PlaceReference {
        pattern,
        start_bar,
        bars,
        song_bars,
    };
    let (slot, revision) = handle
        .request_drum_at(edit, None, Some(view.revision))?
        .recv_timeout(WAIT)
        .map_err(|_| "No drum receipt. Read the song before retrying.")??;
    let slot = slot.ok_or("No available pattern slot or room in the drum arrangement.")? as u16;
    Ok(json!({"revision":revision, "slot":slot, "bars":bars, "tempo":view.tempo}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change(pattern: &mut Pattern, input: Value) -> Result<(), &'static str> {
        revise_step(pattern, serde_json::from_value(input).unwrap())
    }
    #[test]
    fn moving_a_hit_keeps_condition_flam_parameter_locks_and_polymeter() {
        let mut pattern = Pattern::new(7);
        let lane = &mut pattern.lanes[2];
        lane.length = Some(11);
        lane.rate = Some(0.5);
        let mut step = Step::new(4);
        step.flam = true;
        step.condition = drums::Condition::Fill;
        step.nudge = -15;
        step.ratchet = 3;
        step.locks.set(drums::LockParam::Pan, Some(-0.4));
        lane.put(step.clone());
        change(&mut pattern, json!({"voice":2,"step":4,"move_to":6,"velocity":0.6})).unwrap();
        step.at = 6;
        step.velocity = 0.6;
        let lane = &pattern.lanes[2];
        assert_eq!(lane.steps, vec![step]);
        assert_eq!(lane.length, Some(11));
        assert_eq!(lane.rate, Some(0.5));
        change(&mut pattern, json!({"voice":2,"step":4,"velocity":0.75})).unwrap();
        let before = pattern.clone();
        assert!(change(&mut pattern, json!({"voice":2,"step":4,"move_to":6})).is_err());
        assert_eq!(pattern, before);
        change(&mut pattern, json!({"voice":2,"step":6,"remove":true})).unwrap();
        assert!(pattern.lanes[2].step(6).is_none());
        assert_eq!(pattern.lanes[2].step(4).unwrap().velocity, 0.75);
    }
}
