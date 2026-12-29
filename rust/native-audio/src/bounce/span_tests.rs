//! The export's span: it runs from beat 0 (bar 1 at 0:00) to where the
//! music ends, then its ring-out, never to the timeline's end when that
//! lies long after, which would leave dead space at the end of the file.
use super::tests::{bounce, fixture, rms, scratch, with_drums, RATE, TEMPO};
use super::*;
use std::fs;

fn frames_of(beats: f64) -> u64 {
    (beats * 60.0 / TEMPO * f64::from(RATE)).round() as u64
}
fn loudest(frame: &[f32; 2]) -> f32 {
    frame[0].abs().max(frame[1].abs())
}
fn threshold() -> f32 {
    10f32.powf(SILENCE_DBFS as f32 / 20.0)
}
fn render(bounce: Bounce) -> (Vec<[f32; 2]>, Rendered) {
    let mut out = Vec::new();
    let rendered = bounce
        .render(
            &mut |frames| {
                out.extend_from_slice(frames);
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(out.len() as u64, rendered.frames);
    (out, rendered)
}
/// A bounce to the song's full length (the timeline's end), not to where the
/// music ends.
fn bounce_to_length(song: &Song, setup: &Setup) -> Vec<[f32; 2]> {
    let mut b = Bounce::prepare(song.clone(), setup).unwrap();
    b.beats = song.document.length;
    render(b).0
}
/// A ring-out that ended on its own: under the cap, its last frame the last
/// above the threshold and close to it (no step at the end).
fn rang_out(label: &str, out: &[[f32; 2]], rendered: &Rendered) {
    let tail = rendered.frames - rendered.song_frames;
    assert!(
        tail < (TAIL_CAP_SECONDS * f64::from(RATE)) as u64,
        "{label}: the ring-out reached the cap"
    );
    let last = loudest(out.last().unwrap());
    assert!(last > threshold(), "{label}: trailing quiet was written");
    assert!(last < 10f32.powf(-60.0 / 20.0), "{label}: it ends on a step ({last})");
    println!(
        "{label}: {:.3} s of music + {:.3} s ring-out",
        rendered.song_frames as f64 / f64::from(RATE),
        tail as f64 / f64::from(RATE)
    );
}

/// Two bars of music in a 16-bar timeline: the file is the music and its
/// ring-out, frame for frame what the old full-timeline export began with,
/// and everything the old one wrote after it is under the threshold.
#[test]
fn a_song_ending_early_in_a_long_timeline_exports_its_music_and_ring_out() {
    let dir = scratch("span-early");
    let (mut song, setup) = fixture(&dir, 2);
    song.document.length = 64.0;
    let (out, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, frames_of(8.0));
    assert!(rendered.frames > rendered.song_frames, "a ring-out follows");
    rang_out("early end", &out, &rendered);

    let old = bounce_to_length(&song, &setup);
    assert!(old.len() as u64 >= frames_of(64.0));
    let first = old
        .iter()
        .zip(&out)
        .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
    assert_eq!(first, None, "the head differs from the full-timeline export");
    let after = old[out.len()..].iter().map(loudest).fold(0.0, f32::max);
    assert!(
        after <= threshold(),
        "the full-timeline export holds {after} after the new end"
    );
    println!(
        "early end: {} frames, was {} ({:.1} s of dead timeline gone)",
        out.len(),
        old.len(),
        (old.len() - out.len()) as f64 / f64::from(RATE)
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A ring the cap cuts while still sounding (the cap shortened to 0.1 s
/// so the Electric piano's chord and the plate are still ringing) fades
/// to 0 over its last frames, no sample jump; before the fade it is the
/// ring-out as it would have run.
#[test]
fn a_ring_still_sounding_at_the_cap_fades_without_a_step() {
    let dir = scratch("span-cap");
    let (song, setup) = fixture(&dir, 2);
    let (natural, rendered) = bounce(&song, &setup);
    rang_out("long ring", &natural, &rendered);

    let mut capped = Bounce::prepare(song.clone(), &setup).unwrap();
    capped.cap_seconds = 0.1;
    let (out, cut) = render(capped);
    let fade = (CAP_FADE_SECONDS * f64::from(RATE)) as usize;
    assert_eq!(cut.frames, cut.song_frames + (0.1 * f64::from(RATE)) as u64);
    assert!(natural.len() > out.len(), "the ring outlasts the shortened cap");
    let held = out.len() - fade;
    assert_eq!(
        out[..held]
            .iter()
            .zip(&natural)
            .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)),
        None
    );
    assert!(loudest(&natural[held]) > 1e-3, "still audible where the fade begins");
    assert_eq!(*out.last().unwrap(), [0.0, 0.0]);
    let step = |f: &[[f32; 2]]| {
        f.windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs()))
            .fold(0.0, f32::max)
    };
    let own = step(&natural[held - fade..held + fade]);
    let faded = step(&out[held - 1..]);
    assert!(faded <= own * 1.05, "the fade steps {faded}, the ring itself {own}");
    fs::remove_dir_all(dir).unwrap();
}

/// A first bar left empty stays: bar 1 is at 0:00, the export does not
/// trim its start.
#[test]
fn leading_silence_is_kept() {
    let dir = scratch("span-lead");
    let (mut song, setup) = fixture(&dir, 2);
    song.document.layers.retain(|l| l.audio.is_none());
    for n in &mut song.document.layers[0].notes {
        n.beat += 4.0;
    }
    song.document.length = 32.0;
    let (out, rendered) = bounce(&song, &setup);
    let reach = song.document.layers[0]
        .notes
        .iter()
        .map(|n| n.beat + n.duration)
        .fold(0.0, f64::max);
    assert_eq!(rendered.song_frames, frames_of(reach));
    assert!(rms(&out[..frames_of(3.9) as usize]) < 1e-5, "bar 1 is silent");
    assert!(rms(&out[frames_of(4.0) as usize..frames_of(4.5) as usize]) > 1e-3);
    rang_out("lead", &out, &rendered);
    fs::remove_dir_all(dir).unwrap();
}

/// The cycle does not shape the export (the bounce plays the song once,
/// not looping), as before: a cycle on the first bar still exports the
/// whole of the music.
#[test]
fn the_cycle_does_not_shorten_the_export() {
    let dir = scratch("span-cycle");
    let (mut song, setup) = fixture(&dir, 2);
    song.document.cycle = Some([0.0, 4.0]);
    song.document.length = 32.0;
    let (out, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, frames_of(8.0));
    rang_out("cycle", &out, &rendered);
    fs::remove_dir_all(dir).unwrap();
}

/// Drums alone: Song mode ends after the chain's last bar of beat. With
/// Pattern-mode drums the beat repeats to the song's end, the bar line
/// after its parts, and stops there: not the timeline's end, and no beat
/// runs on into the ring-out, which rings out on its own.
#[test]
fn drums_end_with_their_chain_or_play_the_whole_song() {
    use note_core::drum_machine::Mode;
    let dir = scratch("span-drums");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    song.document.length = 32.0;
    let (out, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, frames_of(8.0), "Pattern mode: to the song's end");
    rang_out("pattern drums", &out, &rendered);
    // The beat plays to the end: its last bar sounds like its first.
    assert!(rms(&out[frames_of(7.0) as usize..frames_of(8.0) as usize]) > 1e-3);
    // Frame for frame the song as it played before, up to its end.
    let old = bounce_to_length(&song, &setup);
    let end = rendered.song_frames as usize;
    assert_eq!(
        out[..end]
            .iter()
            .zip(&old)
            .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)),
        None,
        "the beat up to the song's end changed"
    );
    // The same song with its end set by hand at bar 6: the beat plays to it.
    let mut set = song.clone();
    set.document.length = 24.0;
    set.document.end_set = true;
    let (out, rendered) = bounce(&set, &setup);
    assert_eq!(rendered.song_frames, frames_of(24.0), "Pattern mode: to the end set by hand");
    assert!(rms(&out[frames_of(23.0) as usize..frames_of(24.0) as usize]) > 1e-3);
    rang_out("pattern drums to a set end", &out, &rendered);

    let mut only = song.clone();
    only.document.layers.clear();
    let drums = only.document.drums.as_mut().unwrap();
    drums.mode = Mode::Song;
    drums.chain = vec![Some(0), Some(0), None];
    let (out, rendered) = bounce(&only, &setup);
    assert_eq!(rendered.song_frames, frames_of(8.0), "Song mode: its chain");
    rang_out("song drums", &out, &rendered);
    fs::remove_dir_all(dir).unwrap();
}

/// An audio take alone, early in a long timeline: it ends with the take's
/// part.
#[test]
fn an_audio_take_ends_with_its_part() {
    let dir = scratch("span-take");
    let (mut song, setup) = fixture(&dir, 2);
    song.document.layers.retain(|l| l.audio.is_some() && l.span == Some([0.0, 4.0]));
    assert_eq!(song.document.layers.len(), 1);
    song.document.length = 32.0;
    let (out, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, frames_of(4.0));
    assert!(rms(&out[..frames_of(4.0) as usize]) > 1e-3);
    rang_out("take", &out, &rendered);
    fs::remove_dir_all(dir).unwrap();
}

/// A MIDI export of music that ends early in a long timeline ends on the
/// bar line after it, not at the timeline's end.
#[test]
fn midi_ends_on_the_bar_after_the_music() {
    let dir = scratch("span-midi");
    let (mut song, setup) = fixture(&dir, 2);
    // The last notes end at beat 7.5: the file ends at bar 3's line (8).
    song.document.length = 64.0;
    let bytes = document_midi(&song.document, song.tempo, &setup.instruments, "Early").unwrap();
    let imported = note_core::midi_import::parse(&bytes).unwrap();
    let beats = imported.score.loop_beats.unwrap();
    assert!((beats - 8.0).abs() < 1e-6, "the MIDI file is {beats} beats long");
    assert_eq!(song.midi_beats(), 8.0);
    fs::remove_dir_all(dir).unwrap();
}

/// An exact render is the bounce, frame for frame, for as many frames as
/// it is asked for: shorter (cut) or longer (the silence after the
/// ring-out, never trimmed).
#[test]
fn an_exact_render_is_the_bounce_for_the_frames_it_is_asked_for() {
    let dir = scratch("exact");
    let (song, setup) = fixture(&dir, 1);
    let (bounced, rendered) = bounce(&song, &setup);
    for frames in [rendered.song_frames / 2, rendered.frames + u64::from(RATE)] {
        let mut out = Vec::new();
        let exact = Bounce::prepare(song.clone(), &setup)
            .unwrap()
            .render_exact(
                frames,
                &mut |f| {
                    out.extend_from_slice(f);
                    Ok(())
                },
                &mut |_| {},
            )
            .unwrap();
        assert_eq!((exact.frames, out.len() as u64), (frames, frames));
        assert_eq!(exact.song_frames, rendered.song_frames);
        let shared = bounced.len().min(out.len());
        assert_eq!(out[..shared], bounced[..shared]);
        assert!(out[shared..].iter().all(|f| loudest(f) < threshold()));
    }
    fs::remove_dir_all(dir).unwrap();
}

/// An end set by hand (the ruler's end grip: `Looper::set_length`) is where
/// the export ends, with the ring-out after it: dragged out past the music
/// (silence to the end, then nothing more to ring), or in before it (the
/// notes past it are silent, the ring-out of what sounded follows). A MIDI
/// export ends there too.
#[test]
fn an_end_set_by_hand_is_where_the_export_ends() {
    let dir = scratch("span-set-end");
    let (mut song, setup) = fixture(&dir, 2);
    // Out: bar 4 of a song whose music ends at bar 2. Without the end set,
    // the export ends with the music.
    song.document.length = 16.0;
    let (music, ended) = bounce(&song, &setup);
    assert_eq!(ended.song_frames, frames_of(8.0));
    song.document.end_set = true;
    let (out, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, frames_of(16.0));
    assert!(rendered.frames >= rendered.song_frames);
    assert!(
        rendered.frames - rendered.song_frames < (TAIL_HOLD_SECONDS * f64::from(RATE)) as u64,
        "nothing rings after a silent end"
    );
    let shared = music.len().min(out.len());
    assert_eq!(
        out[..shared]
            .iter()
            .zip(&music)
            .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)),
        None,
        "the music itself changed"
    );
    assert!(out[music.len()..].iter().all(|f| loudest(f) <= threshold()));
    assert_eq!(song.midi_beats(), 16.0);
    let bytes = document_midi(&song.document, song.tempo, &setup.instruments, "Set").unwrap();
    let beats = note_core::midi_import::parse(&bytes).unwrap().score.loop_beats.unwrap();
    assert!((beats - 16.0).abs() < 1e-6, "the MIDI file is {beats} beats long");

    // In: bar 1, before the music ends; what sounded rings out after it.
    let mut short = song.clone();
    short.document.length = 4.0;
    let (out, rendered) = bounce(&short, &setup);
    assert_eq!(rendered.song_frames, frames_of(4.0));
    assert!(rendered.frames > rendered.song_frames, "a ring-out follows");
    rang_out("set end, in", &out, &rendered);
    fs::remove_dir_all(dir).unwrap();
}

/// A MIDI export of Pattern-mode drums ends with the song (the bar line
/// after its parts), not the timeline's end, with no beat after it.
#[test]
fn pattern_drums_in_midi_end_with_the_song() {
    let dir = scratch("span-midi-pattern");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    song.document.length = 64.0;
    assert_eq!(song.midi_beats(), 8.0);
    let bytes = document_midi(&song.document, song.tempo, &setup.instruments, "Pattern").unwrap();
    let imported = note_core::midi_import::parse(&bytes).unwrap();
    let beats = imported.score.loop_beats.unwrap();
    assert!((beats - 8.0).abs() < 1e-6, "the MIDI file is {beats} beats long");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_exact_cut_keeps_pattern_phase_and_mix_history_and_has_no_extra_drums() {
    let dir = scratch("exact-cut");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    song.document.length = 16.0;
    song.document.end_set = true;
    let (full, _) = bounce(&song, &setup);
    for bad in [[-1., 2.], [4., 4.], [0., 20.], [f64::NAN, 4.]] {
        assert!(song.select_range(bad).is_err());
    }
    song.select_range([4., 8.]).unwrap();
    let (cut, rendered) = bounce(&song, &setup);
    let n = frames_of(4.) as usize;
    assert_eq!(cut.len(), n);
    assert_eq!(rendered.frames, rendered.song_frames);
    assert_eq!(cut[0], [0.; 2]);
    assert_eq!(cut[n - 1], [0.; 2]);
    assert!(cut[512..n - 512] == full[n + 512..2 * n - 512]);
    assert_eq!(song.document.length, 16.);
    fs::remove_dir_all(dir).unwrap();
}

/// A part with a volume and fades renders through the export as it plays,
/// and splitting it changes not one sample.
#[test]
fn a_split_audio_part_renders_as_the_whole_one() {
    let dir = scratch("span-split");
    let (mut song, setup) = fixture(&dir, 2);
    song.document.layers.retain(|l| l.audio.is_some() && l.span == Some([0.0, 4.0]));
    let plain = bounce(&song, &setup).0;
    let part = &mut song.document.layers[0];
    let clip = part.audio.as_mut().unwrap();
    clip.gain = -6.0;
    clip.set_fade_in(0.0, 1.5);
    clip.set_fade_out(4.0, 1.5);
    let whole = bounce(&song, &setup).0;
    // Quieter, and from nothing at both ends.
    let early = frames_of(0.1) as usize;
    assert!(rms(&whole[..early]) < 0.3 * rms(&plain[..early]));
    assert!(rms(&whole) < rms(&plain) * 0.6);
    let cut = song.document.layers[0].audio.clone().unwrap();
    let (left, right) = cut.halves(1.0);
    let mut second = song.document.layers[0].clone();
    let first = &mut song.document.layers[0];
    first.span = Some([0.0, 1.0]);
    first.audio = Some(left);
    second.span = Some([1.0, 4.0]);
    second.audio = Some(right);
    song.document.layers.push(second);
    let split = bounce(&song, &setup).0;
    assert_eq!(split.len(), whole.len());
    assert!(split == whole, "a split changed the sound");
    fs::remove_dir_all(dir).unwrap();
}
