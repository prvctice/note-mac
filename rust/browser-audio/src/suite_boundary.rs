//! The suite engine's numeric exports (feature `desktop`): the production
//! AudioWorklet processor (`src/web/engine-processor.js`, through
//! `src/web/engine-session.js`), the tests and the test processor
//! (`tests/dsp/suite-engine-processor.js`). Handles are exclusively owned;
//! `new` and `free` pair.
use crate::suite::{self, Event, SuiteEngine};
use note_audio_render::{BLOCK, TRACKS};

pub struct SuiteHandle {
    engine: SuiteEngine,
    /// Script events gathered by `note_suite_script_add`.
    pending: Vec<Event>,
}

#[no_mangle]
pub extern "C" fn note_suite_fields(kind: u32) -> u32 {
    match kind {
        0 => BLOCK as u32,
        1 => suite::STATE_FIELDS as u32,
        2 => suite::STATE_METERS as u32,
        3 => TRACKS,
        4 => note_audio_render::VOICES as u32,
        _ => 0,
    }
}
fn frame(at: f64) -> Option<u64> {
    ((0.0..=9_007_199_254_740_991.0).contains(&at) && at.fract() == 0.0).then_some(at as u64)
}
/// The desktop renderer at `rate` joining the host clock at `first_frame`,
/// host noise seeded from `seed_hi:seed_lo`. Null on failure.
#[no_mangle]
pub extern "C" fn note_suite_new(
    rate: u32,
    first_frame: f64,
    seed_lo: u32,
    seed_hi: u32,
) -> *mut SuiteHandle {
    if !(8000..=384000).contains(&rate) {
        return std::ptr::null_mut();
    }
    let Some(first) = frame(first_frame) else {
        return std::ptr::null_mut();
    };
    match crate::suite::new_engine(rate, first, (u64::from(seed_hi) << 32) | u64::from(seed_lo)) {
        Ok(engine) => Box::into_raw(Box::new(SuiteHandle {
            engine,
            pending: Vec::new(),
        })),
        Err(_) => std::ptr::null_mut(),
    }
}
/// # Safety
/// An owned handle from `note_suite_new`, freed once. Null is allowed.
#[no_mangle]
pub unsafe extern "C" fn note_suite_free(h: *mut SuiteHandle) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_install(h: *mut SuiteHandle) -> i32 {
    let e = &mut (*h).engine;
    // The page plays pads from the first touch, as the desktop app's
    // device session: the default kit installs with the suite.
    e.install_suite()
        .and_then(|n| e.ready_drum_pads().map(|_| n))
        .map_or(-1, |n| n as i32)
}
/// The stock drum kits (`note_sound_core::drums::kits`, through the session): how many.
#[no_mangle]
pub extern "C" fn note_suite_kits(_h: *const SuiteHandle) -> u32 {
    note_web_session::drum_kits().len() as u32
}
fn kit_text(kind: u32, index: u32) -> &'static str {
    note_web_session::drum_kits()
        .get(index as usize)
        .map_or("", |(id, name)| if kind == 0 { id } else { name })
}
/// Kit `index`'s id (kind 0) or name (kind 1), UTF-8, at the pointer,
/// `note_suite_kit_text_len` bytes.
#[no_mangle]
pub extern "C" fn note_suite_kit_text_ptr(_h: *const SuiteHandle, kind: u32, index: u32) -> *const u8 {
    kit_text(kind, index).as_ptr()
}
#[no_mangle]
pub extern "C" fn note_suite_kit_text_len(_h: *const SuiteHandle, kind: u32, index: u32) -> u32 {
    kit_text(kind, index).len() as u32
}
fn hit_sound(level: f64, pan: f64, tune: f64, decay: f64, tone: f64, drive: f64, choke: u32) -> Option<note_web_session::HitSound> {
    [level, pan, tune, decay, tone, drive]
        .iter()
        .all(|v| v.is_finite())
        .then_some(note_web_session::HitSound {
            level,
            pan,
            tune,
            decay,
            tone,
            drive,
            choke: u8::try_from(choke).ok()?,
            sample: None,
        })
}
/// A drum pattern's hit (the song control's `hit`) at renderer time
/// `when`: 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn note_suite_hit(
    h: *mut SuiteHandle,
    voice: u32,
    pad: u32,
    velocity: f64,
    when: f64,
    step: u32,
    level: f64,
    pan: f64,
    tune: f64,
    decay: f64,
    tone: f64,
    drive: f64,
    choke: u32,
) -> u32 {
    let (Ok(pad), Ok(step), Some(sound)) = (u8::try_from(pad), u8::try_from(step), hit_sound(level, pan, tune, decay, tone, drive, choke)) else {
        return 1;
    };
    u32::from((*h).engine.hit(voice as usize, pad, velocity, when, step, &sound).is_err())
}
/// A live pad (the song control's `padHit`): `step` the step it recorded,
/// or negative for none. 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn note_suite_pad_hit(
    h: *mut SuiteHandle,
    voice: u32,
    pad: u32,
    velocity: f64,
    step: i32,
    level: f64,
    pan: f64,
    tune: f64,
    decay: f64,
    tone: f64,
    drive: f64,
    choke: u32,
) -> u32 {
    let (Ok(pad), Some(sound)) = (u8::try_from(pad), hit_sound(level, pan, tune, decay, tone, drive, choke)) else {
        return 1;
    };
    let step = u8::try_from(step).ok();
    u32::from((*h).engine.pad_hit(voice as usize, pad, velocity, step, &sound).is_err())
}
/// The song's drums: kit `kit` (an index into the kits; -1: the song has
/// no drums; -2: a kit this engine has not got, which plays the default)
/// and the drums' strip (level dB, pan). 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_drums(h: *mut SuiteHandle, kit: i32, level: f64, pan: f64, reverb: f64, cut: f64) -> u32 {
    let kits = note_web_session::drum_kits();
    let id = match kit {
        -1 => None,
        k if k >= 0 => match kits.get(k as usize) {
            Some((id, _)) => Some(id.as_str()),
            None => return 1,
        },
        // Not a stock kit: the default plays it (`kit_for`).
        _ => Some(""),
    };
    u32::from((*h).engine.set_drums(id, level, pan, reverb, cut).is_err())
}
/// The drum hits seen and not yet taken: how many, each four numbers at
/// `note_suite_hits_ptr` (pad, voice, velocity, step or NaN).
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_hits(h: *const SuiteHandle) -> u32 {
    (*h).engine.hits().len() as u32
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_hits_ptr(h: *const SuiteHandle) -> *const f64 {
    (*h).engine.hits().as_ptr().cast()
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_hits_clear(h: *mut SuiteHandle) {
    (*h).engine.clear_hits();
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_count(h: *const SuiteHandle) -> u32 {
    (*h).engine.instruments() as u32
}
/// Instrument `index`'s id (UTF-8) at `note_suite_id_ptr`, `note_suite_id_len` bytes.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_id_ptr(h: *const SuiteHandle, index: u32) -> *const u8 {
    (*h).engine
        .instrument_id(index as usize)
        .map_or(std::ptr::null(), str::as_ptr)
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_id_len(h: *const SuiteHandle, index: u32) -> u32 {
    (*h).engine
        .instrument_id(index as usize)
        .map_or(0, |s| s.len() as u32)
}
/// Instrument `index`'s bus once bound; -1 waiting, -2 refused or unknown.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_bound(h: *const SuiteHandle, index: u32) -> i32 {
    match (*h).engine.bound(index as usize) {
        Ok(bus) => bus as i32,
        Err(true) => -1,
        Err(false) => -2,
    }
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_select(h: *mut SuiteHandle, track: u32, index: u32) -> u32 {
    u32::from((*h).engine.select(track as usize, index as usize).is_err())
}
/// The player's inputs handled from now were made hearing renderer time
/// `heard` seconds (not a number: no stamp); the host clears it after.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_strike(h: *mut SuiteHandle, heard: f64) {
    (*h).engine.set_strike(heard.is_finite().then_some(heard));
}
/// The player's presses and releases not yet taken: how many, each four
/// numbers at `note_suite_captures_ptr` (on, midi, velocity, heard).
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_captures(h: *const SuiteHandle) -> u32 {
    (*h).engine.captures().len() as u32
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_captures_ptr(h: *const SuiteHandle) -> *const f64 {
    (*h).engine.captures().as_ptr().cast()
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_captures_clear(h: *mut SuiteHandle) {
    (*h).engine.clear_captures();
}
/// The renderer's monitor latency in frames.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_monitor_latency(h: *const SuiteHandle) -> f64 {
    (*h).engine.monitor_latency() as f64
}
/// The player's keys play `track` from now (the armed track). 0, or 1
/// refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_arm(h: *mut SuiteHandle, track: u32) -> u32 {
    u32::from((*h).engine.arm(track as usize).is_err())
}
fn when(at: f64) -> Option<f64> {
    at.is_finite().then_some(at)
}
/// A song's note on `track` at renderer time `when` seconds (not a number:
/// now), at the song's `velocity` (the page's song control's `noteOn`).
/// 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_song_on(
    h: *mut SuiteHandle,
    track: u32,
    midi: f64,
    velocity: f64,
    at: f64,
) -> u32 {
    u32::from(
        (*h).engine
            .song_on(track as usize, midi, velocity, when(at))
            .is_err(),
    )
}
/// A song's key-up on `track` at `when` seconds (not a number: now). 0, or
/// 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_song_off(h: *mut SuiteHandle, track: u32, midi: f64, at: f64) -> u32 {
    u32::from((*h).engine.song_off(track as usize, midi, when(at)).is_err())
}
/// Song tracks moved while notes sound: `map` holds, for each track place
/// `i`, four bits at `4 * i`: 0 the place did not move, else its new place
/// plus one. Each moved track's held notes answer to its new place from now
/// on, at once (`Session::song_move`). 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_song_move(h: *mut SuiteHandle, map: u32) -> u32 {
    let mut moves = [(0usize, 0usize); 8];
    let mut n = 0;
    for from in 0..8 {
        let to = (map >> (4 * from)) & 0xf;
        if to != 0 {
            moves[n] = (from, to as usize - 1);
            n += 1;
        }
    }
    u32::from((*h).engine.song_move(&moves[..n]).is_err())
}
/// A note owned by the Recall preview. 0 on success, 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_recall(h: *mut SuiteHandle, on: u32, midi: u32, velocity: f64) -> u32 {
    u32::from((*h).engine.recall_note(on != 0, midi, velocity).is_err())
}
/// The timeline editor's audition: `midi` at `velocity` on `track` (on 1),
/// or its end (on 0). 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_audition(h: *mut SuiteHandle, on: u32, track: u32, midi: f64, velocity: f64) -> u32 {
    let e = &mut (*h).engine;
    let r = if on != 0 {
        e.audition_on(track as usize, midi, velocity)
    } else {
        e.audition_off(track as usize, midi)
    };
    u32::from(r.is_err())
}
/// The song's notes not yet started are withdrawn, what is due by `now`
/// (seconds) first. 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_song_cancel(h: *mut SuiteHandle, now: f64) -> u32 {
    if !now.is_finite() {
        return 1;
    }
    u32::from((*h).engine.song_cancel(now).is_err())
}
/// A note on `track` from host frame `at`: its voice id, or -1.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_note_on(
    h: *mut SuiteHandle,
    track: u32,
    key: f64,
    velocity: f64,
    at: f64,
) -> i64 {
    let Some(at) = frame(at) else { return -1 };
    if !(0.0..=127.0).contains(&key) || !(0.0..=1.0).contains(&velocity) {
        return -1;
    }
    (*h).engine
        .note_on(track as usize, key, velocity, at)
        .map_or(-1, i64::from)
}
/// A key pressed now on `track` (a live key, a MIDI note): it sounds at
/// the web's live lead (`WEB_LIVE_LEAD_SECONDS`, 2 ms). Its voice id, or -1.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_play(
    h: *mut SuiteHandle,
    track: u32,
    key: f64,
    velocity: f64,
) -> i64 {
    if !(0.0..=127.0).contains(&key) || !(0.0..=1.0).contains(&velocity) {
        return -1;
    }
    (*h).engine
        .play(track as usize, key, velocity)
        .map_or(-1, i64::from)
}
/// Key `key` on `track` came up now.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_release(h: *mut SuiteHandle, track: u32, key: f64) -> u32 {
    u32::from((*h).engine.release(track as usize, key).is_err())
}
/// Every live key on `track` lets go now.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_release_all(h: *mut SuiteHandle, track: u32) -> u32 {
    u32::from((*h).engine.release_all(track as usize).is_err())
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_note_off(h: *mut SuiteHandle, id: u32, at: f64) -> u32 {
    let Some(at) = frame(at) else { return 1 };
    u32::from((*h).engine.note_off(id, at).is_err())
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_pedal(h: *mut SuiteHandle, track: u32, down: u32) -> u32 {
    u32::from((*h).engine.pedal(track as usize, down != 0).is_err())
}
/// # Safety
/// A live handle; no view of the output is held across this call.
/// Key `key` of voice `id` came up at host frame `at` (a mono voice plays
/// on while another of its keys is down).
#[no_mangle]
pub unsafe extern "C" fn note_suite_key_up(h: *mut SuiteHandle, id: u32, key: f64, at: f64) -> u32 {
    let Some(at) = frame(at) else { return 1 };
    u32::from((*h).engine.key_up(id, key, at).is_err())
}
/// Player control `control` (`suite::CONTROLS`: pad x, pad y, knobs 1-3)
/// of `track`'s instrument to `value` (0..1).
#[no_mangle]
pub unsafe extern "C" fn note_suite_control(
    h: *mut SuiteHandle,
    track: u32,
    control: u32,
    value: f64,
) -> u32 {
    u32::from(
        (*h).engine
            .set_control(track as usize, control as usize, value)
            .is_err(),
    )
}
/// Which player controls instrument `index` declares (bit n:
/// `suite::CONTROLS[n]`).
#[no_mangle]
pub unsafe extern "C" fn note_suite_controls(h: *const SuiteHandle, index: u32) -> u32 {
    (*h).engine.declared_mask(index as usize)
}
/// The Sound square on `track` to (`x`, `y`), each 0..1.
#[no_mangle]
pub unsafe extern "C" fn note_suite_square(h: *mut SuiteHandle, track: u32, x: f64, y: f64) -> u32 {
    u32::from((*h).engine.square(track as usize, x, y).is_err())
}
/// The Sound square on `track` goes: the instrument plays as it was made.
#[no_mangle]
pub unsafe extern "C" fn note_suite_square_reset(h: *mut SuiteHandle, track: u32) -> u32 {
    u32::from((*h).engine.square_reset(track as usize).is_err())
}
/// The Sound panel's attack, release (seconds) and Tone (0..1) for the
/// instrument `track` plays: 0, or 1 refused.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_sound(
    h: *mut SuiteHandle,
    track: u32,
    attack: f64,
    release: f64,
    brightness: f64,
) -> u32 {
    u32::from(
        (*h).engine
            .set_sound(track as usize, attack, release, brightness)
            .is_err(),
    )
}
/// Effective mute/solo gates, one bit per track then drums. 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_mute_gates(h: *mut SuiteHandle, mask: u32, deferred: u32) -> u32 {
    u32::from(deferred > 1 || (*h).engine.set_mute_gates(mask, deferred == 1).is_err())
}
/// One Mixer strip control (`key`: level 0, pan 1, low 2, mid 3, high 4;
/// `value` dB, or pan −1…1), as the song control kept it. 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_strip(h: *mut SuiteHandle, strip: u32, key: u32, value: f64) -> u32 {
    u32::from((*h).engine.set_strip(strip as usize, key as usize, value).is_err())
}
/// Stage strip `strip`'s values (`pan` NaN: the master's, none; `reverb`
/// NaN: no room amount of its own) for
/// `note_suite_strips`. 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_stage_strip(
    h: *mut SuiteHandle,
    strip: u32,
    level: f64,
    pan: f64,
    low: f64,
    mid: f64,
    high: f64,
    reverb: f64,
    added: u32,
    cut: f64,
) -> u32 {
    let pan = (!pan.is_nan()).then_some(pan);
    let room = ((!reverb.is_nan()).then_some(reverb), added != 0);
    u32::from((*h).engine.stage_strip(strip as usize, level, pan, [low, mid, high], room, cut).is_err())
}
/// Every strip at once, as staged. 0, or 1 refused.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_strips(h: *mut SuiteHandle) -> u32 {
    u32::from((*h).engine.send_strips().is_err())
}
/// The strip the Mixer's display analyses (−1 or past the master: none).
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_spectrum(h: *mut SuiteHandle, strip: i32) -> u32 {
    (*h).engine.set_spectrum(usize::try_from(strip).ok());
    0
}
/// The app's volume (0..1).
#[no_mangle]
pub unsafe extern "C" fn note_suite_volume(h: *mut SuiteHandle, volume: f64) -> u32 {
    u32::from((*h).engine.set_volume(volume).is_err())
}
/// Overload relief (the browser's): stop up to `count` voices in this order (the song's tails on
/// other tracks, then on the armed
/// track, then the song's notes held on other tracks, then the player's own
/// tails; never a key the player or the pedal holds). How many stopped, or
/// -1.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_shed(h: *mut SuiteHandle, count: u32) -> i32 {
    (*h).engine
        .shed_tails(count as usize)
        .map_or(-1, |n| n as i32)
}
/// What overload relief did: `kind` 0 the voices it stopped, 1 the place
/// in its order of the last (1-4; 0 none yet).
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_relief(h: *const SuiteHandle, kind: u32) -> f64 {
    let (shed, level) = (*h).engine.relief_shed();
    match kind {
        0 => shed as f64,
        1 => f64::from(level),
        _ => f64::NAN,
    }
}
/// One step of making the Sound square's first move ready, when one is
/// due (the processor calls it in a quantum with room to spare): 1 when it
/// did work, 0 when there was none, -1 refused.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_prepare(h: *mut SuiteHandle) -> i32 {
    (*h).engine.prepare_step().map_or(-1, i32::from)
}
/// Set the monitor level for clicks and count-ins (0–100). 0 taken, 1 refused.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_click_volume(h: *const SuiteHandle, percent: u32) -> u32 {
    let Ok(percent) = u8::try_from(percent) else {
        return 1;
    };
    u32::from((*h).engine.set_click_volume(percent).is_err())
}
/// A click at renderer time `at` (seconds) into the renderer's click lane,
/// `accent` nonzero for the bar's first, `scope` 0 the song's, 1 the
/// metronome's, asked for at renderer frame `call` (the control side's
/// clock): 0 taken (or skipped as late), 1 refused.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_click(
    h: *mut SuiteHandle,
    at: f64,
    accent: u32,
    scope: u32,
    call: f64,
) -> u32 {
    let call = if call.is_finite() && call >= 0.0 {
        call as u64
    } else {
        u64::MAX
    };
    let Ok(scope) = u8::try_from(scope) else {
        return 1;
    };
    u32::from((*h).engine.click(at, accent != 0, scope, call).is_err())
}
/// Cancel the clicks not yet cancelled: of `scope` (0, 1; negative: all) and
/// at or after `from` seconds (not a number: all). 0, or 1 refused.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_cancel_clicks(
    h: *mut SuiteHandle,
    scope: i32,
    from: f64,
) -> u32 {
    let scope = u8::try_from(scope).ok();
    let from = from.is_finite().then_some(from);
    u32::from((*h).engine.cancel_clicks(scope, from).is_err())
}
/// The click lane: kind 0 clicks pending in the renderer, 1 clicks skipped
/// as late.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_clicks(h: *const SuiteHandle, kind: u32) -> u32 {
    match kind {
        0 => (*h).engine.clicks_pending() as u32,
        _ => (*h).engine.late_clicks(),
    }
}
/// Release tails sounding now.
///
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_tails(h: *const SuiteHandle) -> u32 {
    (*h).engine.tails() as u32
}
#[no_mangle]
pub unsafe extern "C" fn note_suite_pull(h: *mut SuiteHandle, frames: u32) -> u32 {
    (*h).engine.pull(frames as usize)
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_service(h: *mut SuiteHandle) -> u32 {
    u32::from((*h).engine.service().is_err())
}
/// Script event: kind 0 note on (`note`, `key`, `value` = velocity), 1 note
/// off (`note`), 2 pedal (`value` nonzero = down), at host frame `at`.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_script_add(
    h: *mut SuiteHandle,
    kind: u32,
    at: f64,
    note: u32,
    key: f64,
    value: f64,
) -> u32 {
    let Some(at) = frame(at) else { return 1 };
    let note = note as usize;
    (*h).pending.push(match kind {
        0 => Event::On {
            at,
            note,
            key,
            velocity: value,
        },
        1 => Event::Off { at, note },
        2 => Event::Pedal {
            at,
            down: value != 0.0,
        },
        // `note` is the control's number (`suite::CONTROLS`).
        3 => Event::Control {
            at,
            control: note,
            value,
        },
        // `key` is the square's x, `value` its y.
        4 => Event::Square {
            at,
            x: key,
            y: value,
        },
        5 => Event::Volume { at, value },
        _ => return 1,
    });
    0
}
/// The gathered events become `track`'s script.
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_script_commit(h: *mut SuiteHandle, track: u32) {
    let events = std::mem::take(&mut (*h).pending);
    (*h).engine.set_script(track as usize, events);
}
/// # Safety
/// A live handle; no view of the output is held across this call.
#[no_mangle]
pub unsafe extern "C" fn note_suite_step(h: *mut SuiteHandle, frames: u32) -> u32 {
    (*h).engine.step(frames as usize)
}
/// # Safety
/// A live handle.
#[no_mangle]
pub unsafe extern "C" fn note_suite_frame(h: *const SuiteHandle) -> f64 {
    (*h).engine.frame() as f64
}
/// The last pull's device output, `BLOCK` interleaved stereo frames.
/// # Safety
/// A live handle. The view ends at the next call that may grow memory.
#[no_mangle]
pub unsafe extern "C" fn note_suite_output(h: *const SuiteHandle) -> *const f32 {
    (*h).engine.output.as_ptr()
}
/// # Safety
/// As `note_suite_output`.
#[no_mangle]
pub unsafe extern "C" fn note_suite_capture(h: *const SuiteHandle) -> *const f32 {
    (*h).engine.capture.as_ptr()
}
/// The state poll (`suite::STATE_FIELDS` values), refreshed.
/// # Safety
/// As `note_suite_output`.
#[no_mangle]
pub unsafe extern "C" fn note_suite_state(h: *mut SuiteHandle) -> *const f64 {
    (*h).engine.refresh_state();
    (*h).engine.state.as_ptr()
}
