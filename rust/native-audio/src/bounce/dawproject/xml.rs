//! The track structure and arrangement use beat units throughout. Embedded
//! audio uses seconds for its source offset and duration (DAWproject 1.0).
use super::{any_solo, strip_flags, Media, Recordings, Setup, Song, Strip, StripMedia};
use note_core::{
    drum_machine::Mode,
    loop_format::{self, Layer},
    session,
};
use std::collections::BTreeMap;
use std::fmt::Write;

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\t'
            | '\n'
            | '\r'
            | '\u{20}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}'
            | '\u{10000}'..='\u{10ffff}' => escaped.push(ch),
            _ => escaped.push('\u{fffd}'),
        }
    }
    escaped
}

pub(super) fn metadata(title: &str) -> String {
    format!(
        "{DECLARATION}<MetaData><Title>{}</Title></MetaData>\n",
        escape(title)
    )
}

fn track_name(song: &Song, setup: &Setup, strip: Strip) -> String {
    let track = match strip {
        Strip::Track(track) => track,
        Strip::Drums => return "Drums".into(),
        Strip::Shared(id) => return super::super::stems::shared_name(&song.document, id),
    };
    if let Some(name) = song.document.names.get(track).and_then(Option::as_ref) {
        return name.clone();
    }
    if song
        .document
        .kinds
        .get(track)
        .is_some_and(|kind| kind.is_audio())
    {
        return format!("Audio {}", track + 1);
    }
    let id = song
        .document
        .instruments
        .get(track)
        .and_then(Option::as_ref)
        .map(|id| String::from_utf16_lossy(&id.0))
        .unwrap_or_else(|| song.fallback.id().to_owned());
    if let Some(name) = setup.instruments.read(|set| {
        set.custom(&id)
            .map(|c| crate::library::info(c.compiled()).name.clone())
    }) {
        return name;
    }
    if let Some(inst) = note_core::instrument_catalog::by_id(&id) {
        return inst.name.to_owned();
    }
    note_instrument::suite(&id)
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|d| d["name"].as_str().map(str::to_owned))
        .unwrap_or(id)
}

fn track(out: &mut String, id: &str, name: &str, content: &str, mute: bool, solo: bool) {
    let name = escape(name);
    writeln!(out, r#"<Track id="{id}" name="{name}" contentType="{content}" loaded="true"><Channel id="channel-{id}" role="regular" destination="master" audioChannels="2" solo="{solo}"><Mute value="{mute}"/><Volume unit="linear" value="1"/></Channel></Track>"#).unwrap();
}
fn lane(out: &mut String, id: &str, clips: impl FnOnce(&mut String)) {
    writeln!(out, r#"<Lanes track="{id}"><Clips>"#).unwrap();
    clips(out);
    out.push_str("</Clips></Lanes>\n");
}

fn audio_clip(
    out: &mut String,
    media: &Media,
    start: f64,
    length: f64,
    offset: f64,
    enabled: bool,
    // The lengths of its fade in and fade out, in beats (0: none).
    [fade_in, fade_out]: [f64; 2],
) {
    if length <= 0.0 {
        return;
    }
    let mut fades = String::new();
    if fade_in > 0.0 || fade_out > 0.0 {
        fades = format!(r#" fadeTimeUnit="beats" fadeInTime="{fade_in}" fadeOutTime="{fade_out}""#);
    }
    writeln!(out, r#"<Clip time="{start}" duration="{length}" playStart="{offset}" contentTimeUnit="seconds" enable="{enabled}"{fades}><Audio timeUnit="seconds" channels="{}" sampleRate="{}" duration="{}"><File path="{}"/></Audio></Clip>"#, media.channels, media.rate, media.seconds, media.entry).unwrap();
}
fn active(layer: &Layer) -> bool {
    layer.group.is_none_or(|g| g == 0.0) || layer.active == Some(true)
}
fn note(out: &mut String, at: f64, duration: f64, key: u8, velocity: f64, channel: u8) {
    writeln!(out, r#"<Note time="{at}" duration="{duration}" key="{key}" channel="{channel}" vel="{velocity}"/>"#).unwrap();
}
fn note_clip(out: &mut String, layer: &Layer, song_end: f64, budget: &mut usize) {
    let notes: Vec<_> = loop_format::sounding_notes(layer, budget)
        .map(|(_, n)| n)
        .filter(|n| n.beat < song_end)
        .collect();
    if notes.is_empty() {
        return;
    }
    let start = notes
        .iter()
        .map(|n| n.beat)
        .fold(layer.span.map_or(f64::INFINITY, |s| s[0]), f64::min);
    let end = notes
        .iter()
        .map(|n| n.beat + n.duration)
        .fold(loop_format::visible_end(layer).unwrap_or(start), f64::max)
        .min(song_end);
    let take = layer
        .take
        .map(|number| format!(" name=\"Take {number}\""))
        .unwrap_or_default();
    writeln!(
        out,
        r#"<Clip time="{start}" duration="{}" playStart="0" enable="{}"{take}><Notes>"#,
        end - start,
        active(layer)
    )
    .unwrap();
    for n in notes {
        note(
            out,
            n.beat - start,
            n.duration.min(end - n.beat),
            n.midi as u8,
            n.velocity,
            0,
        );
    }
    out.push_str("</Notes></Clip>\n");
}

fn drum_clips(out: &mut String, song: &Song) {
    let d = &song.document;
    let Some(drums) = &d.drums else { return };
    let length = match drums.mode {
        Mode::Pattern => d.pattern_end(d.bar()).min(d.length),
        Mode::Song => d.length,
    };
    // The native MIDI exporter shares this exact timing, pad mapping, seed,
    // conditions and flam/swing expansion with the browser.
    let hits = session::song_midi::drum_part(drums, length, String::new()).hits;
    let bar_beats = d.bar();
    let mut bars: BTreeMap<u32, Vec<_>> = BTreeMap::new();
    for (beat, key, vel) in hits {
        if beat < length {
            bars.entry((beat / bar_beats).floor() as u32)
                .or_default()
                .push((beat, key, vel));
        }
    }
    for (bar, hits) in bars {
        let start = f64::from(bar) * bar_beats;
        let end = (start + bar_beats).min(length);
        writeln!(
            out,
            r#"<Clip time="{start}" duration="{}" playStart="0"><Notes>"#,
            end - start
        )
        .unwrap();
        for (beat, key, vel) in hits {
            note(
                out,
                beat - start,
                session::DRUM_NOTE_BEATS.min(end - beat),
                key,
                vel,
                9,
            );
        }
        out.push_str("</Notes></Clip>\n");
    }
}

fn recorded_clips(out: &mut String, song: &Song, track: usize, recordings: &Recordings) {
    let layers = &song.document.layers;
    let beats_per_second = song.tempo / 60.;
    let mut part = |index: usize, offset: f64, span: [f64; 2]| {
        let layer = &layers[index];
        let Some(clip) = &layer.audio else { return };
        let Some(plan) = &recordings.plans[index] else {
            return;
        };
        let Some(file) = recordings.files.get(&Recordings::key(plan, clip)) else {
            return;
        };
        let begins = layer.span.map_or(clip.at, |span| span[0]);
        let at = plan.first_sample(clip.at, begins, song.tempo) + offset;
        let start = span[0].max(at);
        let end = span[1]
            .min(at + file.seconds * beats_per_second)
            .min(song.document.length);
        audio_clip(
            out,
            file,
            start,
            end - start,
            (start - at) / beats_per_second,
            active(layer),
            // A part's own fades, on the stretch each falls in: a looped part
            // fades in once and out at its last repeat.
            {
                let repeated = layer
                    .span
                    .zip(layer.loop_end)
                    .map_or(0.0, |(span, to)| (to - span[1]).max(0.0));
                let room = (end - start).max(0.0);
                [
                    clip.fade_in
                        .map_or(0.0, |r| (clip.at + r[1] - start).clamp(0.0, room)),
                    clip.fade_out
                        .map_or(0.0, |r| (end - clip.at - r[0] - repeated).clamp(0.0, room)),
                ]
            },
        );
    };
    for (index, offset, spans) in loop_format::audio_cover(layers, |layer| {
        layer.track as usize == track && active(layer)
    }) {
        for span in spans {
            part(index, offset, span);
        }
    }
    for (index, layer) in layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.track as usize == track && !active(l) && l.audio.is_some())
    {
        for (offset, span) in loop_format::instances(layer) {
            part(index, offset, span);
        }
    }
}

pub(super) fn project(
    song: &Song,
    setup: &Setup,
    sounds: &[StripMedia],
    recordings: &Recordings,
    mix: &Media,
) -> String {
    let d = &song.document;
    let mut out = format!(
        r#"{DECLARATION}<Project version="1.0"><Application name="NOTE" version="{}"/><Transport><Tempo unit="bpm" value="{}"/><TimeSignature numerator="{}" denominator="{}"/></Transport><Structure>
"#,
        env!("CARGO_PKG_VERSION"),
        song.tempo,
        d.meter.unwrap_or_default().parts().0,
        d.meter.unwrap_or_default().parts().1,
    );
    let mut lanes = String::from("<Arrangement><Lanes timeUnit=\"beats\">\n");
    let mut budget = loop_format::repeat_budget(&d.layers);
    let mut inactive_budget = budget;
    let beats_per_second = song.tempo / 60.;
    // An empty track can be the only solo. It has no rendered lane in the
    // archive, yet the remaining tracks must still open silent.
    let solo_on_missing_strip =
        any_solo(song) && !sounds.iter().any(|s| strip_flags(song, s.strip).1);
    let names: Vec<_> = sounds
        .iter()
        .map(|s| track_name(song, setup, s.strip))
        .collect();
    for (index, (strip, base)) in sounds.iter().zip(&names).enumerate() {
        let name = match strip.strip {
            Strip::Track(t)
                if d.names.get(t).and_then(Option::as_ref).is_none()
                    && names.iter().filter(|n| *n == base).count() > 1 =>
            {
                format!("{base} (Track {})", t + 1)
            }
            _ => base.clone(),
        };
        let (muted, solo) = strip_flags(song, strip.strip);
        let audio =
            matches!(strip.strip, Strip::Track(i) if d.kinds.get(i).is_some_and(|k| k.is_audio()));
        let id = format!("track-{}", index + 1);
        track(
            &mut out,
            &id,
            &name,
            "audio",
            muted || solo_on_missing_strip,
            solo,
        );
        lane(&mut lanes, &id, |out| {
            audio_clip(
                out,
                &strip.sound,
                0.,
                strip.sound.seconds * beats_per_second,
                0.,
                true,
                [0.; 2],
            )
        });
        // A shared channel has nothing of its own to edit.
        if matches!(strip.strip, Strip::Shared(_)) {
            continue;
        }
        let source_id = format!("source-{}", index + 1);
        let source_name = format!("{} ({})", name, if audio { "recordings" } else { "notes" });
        track(
            &mut out,
            &source_id,
            &source_name,
            if audio { "audio" } else { "notes" },
            true,
            false,
        );
        lane(&mut lanes, &source_id, |clips| match strip.strip {
            Strip::Drums => drum_clips(clips, song),
            Strip::Shared(_) => {}
            Strip::Track(i) if audio => recorded_clips(clips, song, i, recordings),
            Strip::Track(i) => {
                for layer in d
                    .layers
                    .iter()
                    .filter(|l| l.track as usize == i && l.audio.is_none())
                {
                    note_clip(
                        clips,
                        layer,
                        d.length,
                        if active(layer) {
                            &mut budget
                        } else {
                            &mut inactive_budget
                        },
                    );
                }
            }
        });
    }
    track(
        &mut out,
        "reference",
        "NOTE mix (reference)",
        "audio",
        true,
        false,
    );
    lane(&mut lanes, "reference", |out| {
        audio_clip(out, mix, 0., mix.seconds * beats_per_second, 0., true, [0.; 2])
    });
    out.push_str(r#"<Track id="master-track" name="Master" contentType="audio notes"><Channel id="master" role="master" audioChannels="2"><Volume unit="linear" value="1"/></Channel></Track></Structure>"#);
    out.push_str(&lanes);
    out.push_str("</Lanes></Arrangement></Project>\n");
    out
}
