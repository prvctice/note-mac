//! Song export on the wire (desktop only): what an export writes and how it
//! is asked for (`desktop_export`), what a finished one wrote, and where the
//! export under way is and how the last one ended, as the state lane carries
//! them (`SongsState::export`, `SongsState::ended`).
use serde::{Deserialize, Serialize};

/// What `desktop_export` rejects with when the export was stopped (the page
/// tells it from a failure and from a cancelled save sheet, which is `null`).
pub const EXPORT_STOPPED: &str = "Stopped. Nothing was saved.";
/// The sample rates an export may ask for (`ExportRequest::rate`), in Hz.
/// None asked: the device's, as the session plays.
pub const EXPORT_RATES: [u32; 3] = [44_100, 48_000, 96_000];
/// What a song export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ExportKind {
    /// The song's notes as a Standard MIDI File (one track per note track).
    Midi,
    /// The song bounced offline to a WAV (24-bit, or float32: `float`).
    Wav,
    /// The same bounce as a 24-bit AIFF.
    Aiff,
    /// The same bounce as a 24-bit FLAC (lossless).
    Flac,
    /// The same bounce as AAC at 256 kbps in an M4A (macOS's encoder).
    M4a,
    /// The same bounce as MP3, 320 kbps CBR, through NOTE's MP3 add-on
    /// (LAME, a separate library beside the app); refused in words when the
    /// add-on is missing.
    Mp3,
    /// A folder of stems (`<Song> stems/`): each track with parts and the
    /// drums, as heard and dry, beside the mix (a WAV at the `float` depth)
    /// and the MIDI. NOTE asks for the folder to put it in.
    Stems,
    /// An editable DAWproject session with named tracks, notes and rendered audio.
    #[serde(rename = "dawproject")]
    DawProject,
    /// A film (MPEG-4: H.264 and AAC) of the open song: the visual on
    /// screen played to the song's bounce, offline (`ExportRequest::film`,
    /// `FilmJob`). Version 38.
    Video,
}
/// How an audio or video export is mastered (`ExportRequest::finish`,
/// absent: as is). Stems, MIDI and DAWproject always leave as they are.
/// Version 54.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ExportFinish {
    /// The bounce as it is.
    #[default]
    AsIs,
    /// A gentle low lift and soft saturation, -14 LUFS.
    Warm,
    /// Light glue compression, -10 LUFS.
    Loud,
}
impl ExportKind {
    /// Whether this file can wear a finish: the song's mix as audio or film.
    pub fn takes_finish(self) -> bool {
        matches!(self, Self::Wav | Self::Aiff | Self::Flac | Self::M4a | Self::Mp3 | Self::Video)
    }
}
/// The heights a film may be (16:9: 1920 x 1080 or 1280 x 720).
pub const FILM_HEIGHTS: [u32; 2] = [1080, 720];
/// The frame rates a film may have.
pub const FILM_RATES: [u32; 2] = [30, 60];
/// A film's picture as asked for (`ExportRequest::film`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilmOptions {
    /// One of [`FILM_HEIGHTS`] (the width is 16:9 of it).
    pub height: u32,
    /// One of [`FILM_RATES`].
    pub fps: u32,
}
/// What the main window films for a video export (`desktop_film_job`, once
/// the song's sound is bounced): `frames` frames of `width` x `height` at
/// `fps`, H.264 at `bit_rate`, the scene played to `events` (each at the
/// song time it sounds, in `audio_time`; the events lane's own kinds). The
/// page sends the frames with `desktop_film_frames` under `token` and ends
/// with `desktop_film_done` (or `desktop_film_failed`).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FilmJob {
    pub token: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u32,
    pub bit_rate: u32,
    pub events: Vec<crate::Event>,
}
/// Export a song (`desktop_export`): the open one, or another song by id,
/// which is read from its file without opening it. NOTE asks where to save
/// it (`name` is the file's default name, without the extension).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportRequest {
    pub kind: ExportKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub song: Option<String>,
    pub name: String,
    /// A float32 WAV instead of 24-bit (the bounce's own samples).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub float: Option<bool>,
    /// The sample rate to render at, one of [`EXPORT_RATES`] (absent: the
    /// device's). M4A and MP3 files are 48 kHz at most: a faster rate asked
    /// for them renders at 48 kHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub rate: Option<u32>,
    /// A video export's picture (absent: 1080p at 30 fps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub film: Option<FilmOptions>,
    /// Exact [first, past last) beats for audio and film. Omit for the song with its natural release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub range: Option<[f64; 2]>,
    /// The mastering it leaves with, for audio and video (absent: as is;
    /// ignored by the other kinds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub finish: Option<ExportFinish>,
}
/// What is asked of Listen… (`desktop_finish_listen`): the finishes heard
/// on the loudest stretch of the song before it is exported.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum ListenRequest {
    /// Open the Export window on this export-to-be and render its excerpts.
    Open { request: ExportRequest },
    /// Choose a feel; one sounding carries on in it.
    Choose { finish: ExportFinish },
    /// Sound the chosen feel's excerpt.
    Play,
    Stop,
    Close,
}
/// Listen…, as the Export window reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportListen {
    /// The export it comes before; its `finish` is the feel chosen.
    pub request: ExportRequest,
    /// The excerpts are rendered and can be played.
    pub ready: bool,
    /// How much of them is rendered, 0 to 1.
    pub fraction: f64,
    /// The chosen excerpt is sounding.
    pub playing: bool,
    /// Why there is nothing to hear, in a sentence.
    pub message: Option<String>,
}
/// A finished export (`null` from `desktop_export`: the save was cancelled).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportReceipt {
    pub kind: ExportKind,
    pub path: String,
    /// The folder it went to, as Finder names it.
    pub folder: String,
    /// How long the file plays (an audio file's song and tail; a MIDI
    /// file's song).
    pub seconds: f64,
    /// Takes the song plays whose files are gone: the audio has silence
    /// there, as the session plays them. Absent when none are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub missing_takes: Option<u32>,
    /// Stems or a DAWproject written in 32-bit float though 24-bit was
    /// chosen, because a file went over full scale. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub float_for_headroom: Option<bool>,
    /// An audio file's integrated loudness (LUFS) and true peak (dBTP) as
    /// rendered, by ITU-R BS.1770. Absent where nothing measured them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub loudness: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub true_peak: Option<f32>,
}
/// Where an export is: its save sheet is open (`choosing`), its song's
/// instruments and takes are loading (`preparing`), it renders (`rendering`,
/// with its fraction), or its file is being finished (`finishing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ExportPhase {
    Choosing,
    Preparing,
    Rendering,
    Finishing,
}
/// The export under way (desktop only; one at a time).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub kind: ExportKind,
    /// The song's name (the file's default name).
    pub name: String,
    /// The finish it wears (absent: as is).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub finish: Option<ExportFinish>,
    pub phase: ExportPhase,
    /// How much of the song is rendered, 0 to 1 (`null` until it renders).
    pub fraction: Option<f64>,
    /// Stems: the renders written of all it takes (`null` for one file).
    pub renders: Option<ExportRenders>,
    /// When its file was chosen, in ms since the Unix epoch (`null` while
    /// the save sheet is open): every window counts the time from it.
    pub started: Option<f64>,
}
/// A stems export's renders: `done` of `total` written (the mix, then each
/// strip as heard, then dry).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ExportRenders {
    pub done: u32,
    pub total: u32,
}
/// How an export whose file was chosen ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ExportOutcome {
    Finished,
    Failed,
    Stopped,
}
/// The last export's ending (desktop only), as every window reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ExportEnded {
    /// Which ending this is (counts up over the session): a dismissal names it.
    pub id: u32,
    pub kind: ExportKind,
    /// The song's name.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub finish: Option<ExportFinish>,
    pub outcome: ExportOutcome,
    /// Finished: what was written.
    pub receipt: Option<ExportReceipt>,
    /// Failed: its sentence.
    pub message: Option<String>,
    /// How far it rendered when it ended, 0 to 1 (`null` before it rendered).
    pub fraction: Option<f64>,
    /// The seconds from its file chosen to its end.
    pub took: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SongsState;
    /// The state lane carries the export under way as the page reads it, and
    /// reads back the same.
    #[test]
    fn export_progress_round_trips() {
        let state = SongsState {
            opening: None,
            exporting: true,
            export: Some(ExportProgress {
                kind: ExportKind::Flac,
                name: "Night drive".into(),
                finish: None,
                phase: ExportPhase::Rendering,
                fraction: Some(0.42),
                renders: None,
                started: Some(1_762_800_000_000.0),
            }),
            ended: None,
            export_window: true,
            listen: None,
            files_waiting: 0,
            instruments_waiting: 0,
        };
        let value = serde_json::to_value(&state).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"opening": null, "exporting": true, "ended": null, "exportWindow": true, "listen": null, "filesWaiting": 0, "instrumentsWaiting": 0,
                "export": {"kind": "flac", "name": "Night drive", "phase": "rendering", "fraction": 0.42, "renders": null, "started": 1_762_800_000_000.0}})
        );
        let back: ExportProgress = serde_json::from_value(value["export"].clone()).unwrap();
        assert_eq!(Some(back), state.export);
        let idle = serde_json::to_value(SongsState::default()).unwrap();
        assert_eq!(idle["export"], serde_json::Value::Null);
        assert_eq!(idle["ended"], serde_json::Value::Null);
        assert_eq!(idle["exportWindow"], false);
        for (phase, word) in [(ExportPhase::Choosing, "choosing"), (ExportPhase::Preparing, "preparing"), (ExportPhase::Finishing, "finishing")] {
            assert_eq!(serde_json::to_value(phase).unwrap(), word);
        }
    }

    /// A stems export reads as `stems`, with the renders written of all it
    /// takes; a request may ask for a rate.
    #[test]
    fn stems_and_rates_round_trip() {
        let now = ExportProgress {
            kind: ExportKind::Stems,
            name: "Night drive".into(),
            finish: None,
            phase: ExportPhase::Rendering,
            fraction: Some(0.4),
            renders: Some(ExportRenders { done: 2, total: 5 }),
            started: None,
        };
        let value = serde_json::to_value(&now).unwrap();
        assert_eq!((value["kind"].as_str(), &value["renders"]), (Some("stems"), &serde_json::json!({"done": 2, "total": 5})));
        assert_eq!(serde_json::from_value::<ExportProgress>(value).unwrap(), now);
        let asked: ExportRequest = serde_json::from_value(serde_json::json!({"kind": "stems", "name": "Song", "rate": 48_000})).unwrap();
        assert_eq!((asked.kind, asked.rate), (ExportKind::Stems, Some(48_000)));
        assert!(serde_json::from_value::<ExportRequest>(serde_json::json!({"kind": "wav", "name": "Song", "hz": 1})).is_err());
    }

    /// A finish and Listen… read as the page sends them; as is goes unsaid.
    #[test]
    fn finishes_and_listening_round_trip() {
        let asked: ExportRequest = serde_json::from_value(serde_json::json!({"kind": "wav", "name": "Song", "finish": "warm"})).unwrap();
        assert_eq!(asked.finish, Some(ExportFinish::Warm));
        let plain: ExportRequest = serde_json::from_value(serde_json::json!({"kind": "wav", "name": "Song"})).unwrap();
        assert_eq!(plain.finish, None);
        assert_eq!(serde_json::to_value(ExportFinish::AsIs).unwrap(), "asis");
        let play: ListenRequest = serde_json::from_value(serde_json::json!({"action": "choose", "finish": "loud"})).unwrap();
        assert_eq!(play, ListenRequest::Choose { finish: ExportFinish::Loud });
        let open = serde_json::json!({"action": "open", "request": {"kind": "flac", "name": "Song", "finish": "asis"}});
        assert_eq!(serde_json::to_value(serde_json::from_value::<ListenRequest>(open.clone()).unwrap()).unwrap(), open);
        assert!(ExportKind::Video.takes_finish() && ExportKind::Mp3.takes_finish());
        assert!(!ExportKind::Stems.takes_finish() && !ExportKind::Midi.takes_finish() && !ExportKind::DawProject.takes_finish());
    }

    /// How the last export ended reads the same in every window: finished
    /// with its receipt, failed with its sentence, or stopped.
    #[test]
    fn export_endings_round_trip() {
        let finished = ExportEnded {
            id: 3,
            kind: ExportKind::Wav,
            name: "Night drive".into(),
            finish: None,
            outcome: ExportOutcome::Finished,
            receipt: Some(ExportReceipt { kind: ExportKind::Wav, path: "/Users/you/Desktop/Night drive.wav".into(), folder: "Desktop".into(), seconds: 12.5, missing_takes: None, float_for_headroom: None, loudness: None, true_peak: None }),
            message: None,
            fraction: Some(1.0),
            took: 2.25,
        };
        let value = serde_json::to_value(&finished).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"id": 3, "kind": "wav", "name": "Night drive", "outcome": "finished",
                "receipt": {"kind": "wav", "path": "/Users/you/Desktop/Night drive.wav", "folder": "Desktop", "seconds": 12.5},
                "message": null, "fraction": 1.0, "took": 2.25})
        );
        assert_eq!(serde_json::from_value::<ExportEnded>(value).unwrap(), finished);
        let failed = ExportEnded { outcome: ExportOutcome::Failed, receipt: None, message: Some("The disk is full.".into()), fraction: Some(0.5), ..finished.clone() };
        let value = serde_json::to_value(&failed).unwrap();
        assert_eq!((value["outcome"].as_str(), value["message"].as_str(), &value["receipt"]), (Some("failed"), Some("The disk is full."), &serde_json::Value::Null));
        assert_eq!(serde_json::to_value(ExportOutcome::Stopped).unwrap(), "stopped");
    }
}
