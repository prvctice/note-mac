//! A native integration surface. Music decisions and visual response live in the
//! shared Rust systems; this file maps OS input and paints their owned snapshots.
mod instrument;
use crate::{
    keyboard_input::{NativeKeyboard, NoteEdge, Released},
    session::{Command, Handle, VisualReceipts},
};
use eframe::egui::{self, Color32, Key, Rect, Vec2};
use note_core::{keyboard_input::Command as PointerCommand, keyboard_view::KeyKind};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const INK: Color32 = Color32::from_rgb(242, 239, 232);
const ACCENT: Color32 = Color32::from_rgb(127, 211, 196);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Qa {
    Complete,
    Stop,
    CloseHeld,
    FocusLoss,
    DeviceError,
    Keyboard,
    Interactive,
    Mixer,
    MixerRestore,
    Tracks,
    TargetSwitch,
    TargetRestore,
    Quantize,
    QuantizeRestore,
    Notes,
    NotesRestore,
    Commands,
    Regions,
    RegionsRestore,
    Restore,
    Instruments,
    InstrumentRestore,
    Waves,
    WaveRestore,
    Ice,
    IceRestore,
    Rhodes,
    RhodesRestore,
    Organ,
    OrganRestore,
    Piano,
    PianoRestore,
    Felt,
    FeltRestore,
    SoundPort,
}
impl Qa {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "complete" => Ok(Self::Complete),
            "stop" => Ok(Self::Stop),
            "close-held" => Ok(Self::CloseHeld),
            "focus-loss" => Ok(Self::FocusLoss),
            "device-error" => Ok(Self::DeviceError),
            "keyboard" => Ok(Self::Keyboard),
            "interactive" => Ok(Self::Interactive),
            "mixer"=>Ok(Self::Mixer),
            "mixer-restore"=>Ok(Self::MixerRestore),
            "tracks" => Ok(Self::Tracks),
            "target-switch" => Ok(Self::TargetSwitch),
            "target-restore" => Ok(Self::TargetRestore),
            "quantize" => Ok(Self::Quantize),
            "quantize-restore" => Ok(Self::QuantizeRestore),
            "commands" => Ok(Self::Commands),
            "regions" => Ok(Self::Regions),
            "regions-restore" => Ok(Self::RegionsRestore),
            "notes" => Ok(Self::Notes),
            "notes-restore" => Ok(Self::NotesRestore),
            "restore" => Ok(Self::Restore),
            "instruments"=>Ok(Self::Instruments),
            "instrument-restore"=>Ok(Self::InstrumentRestore),
            "waves"=>Ok(Self::Waves),
            "wave-restore"=>Ok(Self::WaveRestore),
            "ice"=>Ok(Self::Ice),
            "ice-restore"=>Ok(Self::IceRestore),
            "rhodes"=>Ok(Self::Rhodes),
            "rhodes-restore"=>Ok(Self::RhodesRestore),
            "organ"=>Ok(Self::Organ),
            "organ-restore"=>Ok(Self::OrganRestore),
            "piano"=>Ok(Self::Piano),
            "piano-restore"=>Ok(Self::PianoRestore),
            "felt"=>Ok(Self::Felt),
            "felt-restore"=>Ok(Self::FeltRestore),
            "sound-port"=>Ok(Self::SoundPort),
            _ => Err(
                "--qa must be complete, stop, close-held, focus-loss, device-error, keyboard, interactive, tracks, target-switch, target-restore, quantize, quantize-restore, notes, notes-restore, commands, regions, regions-restore, restore, instruments, instrument-restore, waves, wave-restore, ice, ice-restore, rhodes, rhodes-restore, organ organ-restore, piano, piano-restore, felt or felt-restore."
                    .into(),
            ),
        }
    }
}
#[derive(Default)]
pub struct Evidence {
    pub frames: u64,
    pub play_clicks: u32,
    pub stop_clicks: u32,
    pub note_ons: u32,
    pub note_offs: u32,
    pub focus_releases: u32,
    pub close_requests: u32,
    pub max_energy: f64,
    pub max_peak: f32,
    pub saw_held: bool,
    pub saw_focus_released: bool,
    pub simulated_focus_frames: u64,
    pub os_focused_frames: u64,
    pub os_unfocused_frames: u64,
    pub suppressed_os_events: u64,
    pub suppressed_os_pointer_events: u64,
    pub injected: Vec<Value>,
    pub layout: Value,
    pub player_edges: Vec<Value>,
    pub player_edges_truncated: bool,
    pub pointer_captures: usize,
    pub visual_receipts: VisualReceipts,
    pub saw_finished_ready: bool,
    pub player_after_stop: bool,
    pub screenshot: Option<Arc<egui::ColorImage>>,
    pub marquee_screenshot: Option<Arc<egui::ColorImage>>,
    pub marquee_capture_layout: Value,
    pub loop_commands: u32,
    pub loop_states: Vec<Value>,
    pub tracks_layout: Value,
    pub instrument_states: Vec<Value>,
}
impl Evidence {
    pub fn value(&self) -> Value {
        json!({"frames":self.frames,"playClicks":self.play_clicks,"stopClicks":self.stop_clicks,
        "noteOns":self.note_ons,"noteOffs":self.note_offs,"focusReleases":self.focus_releases,"closeRequests":self.close_requests,
        "maxExpressionEnergy":self.max_energy,"maxPcmPeak":self.max_peak,"sawHeld":self.saw_held,"sawFocusReleased":self.saw_focus_released,
        "injectedInput":self.injected,"layout":self.layout,
        "continuousSession":{"finishedAndReady":self.saw_finished_ready,"playerAfterStop":self.player_after_stop},
        "screenshot":self.screenshot.as_ref().map(|s|json!({"width":s.width(),"height":s.height()})),
        "marqueeScreenshot":self.marquee_screenshot.as_ref().map(|s|json!({"width":s.width(),"height":s.height(),"requestedLayout":self.marquee_capture_layout})),
        "loopCommands":self.loop_commands,"loopStates":self.loop_states,"tracksLayout":self.tracks_layout,"instrumentStates":self.instrument_states,
        "playerEdges":self.player_edges,"playerEdgesTruncated":self.player_edges_truncated,"pointerCaptures":self.pointer_captures,"visualLane":self.visual_receipts.value(),
        "focusBoundary":{"mode":if self.simulated_focus_frames > 0 {"qa-simulated"} else {"os"},
        "qaFrames":self.simulated_focus_frames,"osFocusedFrames":self.os_focused_frames,"osUnfocusedFrames":self.os_unfocused_frames},
        "interactionBoundary":{"mode":if self.simulated_focus_frames > 0 {"qa-simulated"} else {"os"},
        "suppressedOsEvents":self.suppressed_os_events,"suppressedOsPointerEvents":self.suppressed_os_pointer_events,
        "viewportClosePreserved":true}})
    }
}
/// The window's own phase. The session's lifecycle is separate (the
/// session can end while a stopped audition window stays open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowPhase {
    /// Taking input.
    Running,
    /// A non-interactive audition was stopped; the window stays open.
    Stopped,
    /// The window asked to close; the session drains.
    Closing,
    /// The session finished and the window's close was sent.
    Closed,
}
impl WindowPhase {
    fn closing(self) -> bool {
        matches!(self, Self::Closing | Self::Closed)
    }
}
struct PendingInput {
    raw: egui::RawInput,
    editable: bool,
    admitted: bool,
}
pub struct App {
    handle: Handle,
    pub evidence: Arc<Mutex<Evidence>>,
    qa: Option<Qa>,
    qa_started: Option<Instant>,
    qa_step: usize,
    qa_focused: bool,
    input: NativeKeyboard,
    input_enabled: bool,
    pending_input: Option<PendingInput>,
    physical_down: BTreeSet<Key>,
    focused: bool,
    phase: WindowPhase,
    play_rect: Option<Rect>,
    stop_rect: Option<Rect>,
    record_rect: Option<Rect>,
    loop_play_rect: Option<Rect>,
    repeat_rect: Option<Rect>,
    play_panel_rect: Option<Rect>,
    sound_panel_rect: Option<Rect>,
    instrument_rects: [Option<Rect>; note_native_audio::control::AVAILABLE_INSTRUMENTS.len()],
    instrument_visible: [bool; note_native_audio::control::AVAILABLE_INSTRUMENTS.len()],
    attack_rect: Option<Rect>,
    release_rect: Option<Rect>,
    organ_rects: [Option<Rect>; 10],
    sound_viewport: Option<Rect>,
    qa_scroll_until: f64,
    qa_note_origin: Option<(egui::Pos2, f32, f32)>,
    qa_marquee: Option<(egui::Pos2, egui::Pos2)>,
    pad_rect: Option<Rect>,
    audible: bool,
    interactive: bool,
    capture_frame: bool,
    capture_requested: bool,
    marquee_capture_requested: bool,
    instrument: instrument::InstrumentView,
}
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        handle: Handle,
        qa: Option<Qa>,
        audible: bool,
        evidence: Arc<Mutex<Evidence>>,
    ) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(13, 13, 12);
        visuals.override_text_color = Some(INK);
        visuals.selection.bg_fill = ACCENT;
        cc.egui_ctx.set_visuals(visuals);
        cc.egui_ctx.global_style_mut(|style| {
            style.spacing.item_spacing = Vec2::new(14.0, 14.0);
            style.spacing.button_padding = Vec2::new(18.0, 12.0);
        });
        handle.send(Command::OpenDevice);
        Self::with_handle(handle, qa, audible, evidence)
    }
    fn with_handle(
        handle: Handle,
        qa: Option<Qa>,
        audible: bool,
        evidence: Arc<Mutex<Evidence>>,
    ) -> Self {
        Self {
            handle,
            evidence,
            qa,
            qa_started: None,
            qa_step: 0,
            qa_focused: true,
            input: NativeKeyboard::default(),
            input_enabled: false,
            pending_input: None,
            physical_down: BTreeSet::new(),
            focused: true,
            phase: WindowPhase::Running,
            play_rect: None,
            stop_rect: None,
            record_rect: None,
            loop_play_rect: None,
            repeat_rect: None,
            play_panel_rect: None,
            sound_panel_rect: None,
            instrument_rects: [None; note_native_audio::control::AVAILABLE_INSTRUMENTS.len()],
            instrument_visible: [false; note_native_audio::control::AVAILABLE_INSTRUMENTS.len()],
            attack_rect: None,
            release_rect: None,
            organ_rects: [None; 10],
            sound_viewport: None,
            qa_scroll_until: 0.0,
            qa_note_origin: None,
            qa_marquee: None,
            pad_rect: None,
            audible,
            interactive: false,
            capture_frame: false,
            capture_requested: false,
            marquee_capture_requested: false,
            instrument: instrument::InstrumentView::default(),
        }
    }
    pub fn configure_desktop(&mut self, ctx: &egui::Context, interactive: bool, capture: bool) {
        self.interactive = interactive;
        self.capture_frame = capture;
        if interactive {
            self.input.shift_octave(-1);
            instrument::configure_style(ctx);
            self.instrument.configure_qa(self.qa);
            ctx.global_style_mut(|style| {
                style
                    .text_styles
                    .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
                style
                    .text_styles
                    .insert(egui::TextStyle::Button, egui::FontId::proportional(16.0));
            });
        }
    }
    fn retain_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let editable = ctx.text_edit_focused();
        if raw.viewport().visible() == Some(false) {
            // eframe's logic-only path retains unconsumed raw events. Release
            // without a paint, reject new notes, then remove these handled music
            // events so they cannot replay when a visible pass finally occurs.
            self.pending_input = None;
            self.focus_lost();
            // Ownership is already reset. Do not run ordinary events here:
            // retained raw.focused/WindowFocused(true) could otherwise insert
            // ignored hidden presses into repeat history before admission.
            self.focused = false;
            raw.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key { .. }
                        | egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::PointerGone
                )
            });
            return;
        }
        // eframe supplies one accumulated raw batch: its prepare_raw_input
        // prepends any logic-only input. Keep that complete batch once, not an
        // independent accumulating queue. No domain effect runs until layout.
        self.pending_input = Some(PendingInput {
            raw: raw.clone(),
            editable,
            admitted: self.input_enabled,
        });
    }
    fn surrender_focus(ctx: &egui::Context) {
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
    }
    fn apply_pending_input(&mut self, ctx: &egui::Context) -> bool {
        let Some(batch) = self.pending_input.take() else {
            return false;
        };
        let enabled = self.input_enabled;
        self.input_enabled &= batch.admitted;
        let escape = self.apply_input(&batch.raw, batch.editable);
        self.input_enabled = enabled && self.phase == WindowPhase::Running;
        if escape {
            Self::surrender_focus(ctx);
        }
        true
    }
    fn apply_widget_actions(&mut self, play: bool, stop: bool) {
        if play {
            self.handle.send(Command::Play);
            self.evidence.lock().unwrap().play_clicks += 1;
        }
        if stop {
            let stopped = self.stop_session();
            if !self.interactive {
                if self.phase == WindowPhase::Running {
                    self.phase = WindowPhase::Stopped;
                }
                // The audition's Stop ends the session and every voice.
                self.input.reset(stopped);
                self.evidence.lock().unwrap().pointer_captures = self.input.captures();
                self.input_enabled = false;
            }
            self.evidence.lock().unwrap().stop_clicks += 1;
        }
    }
    fn apply_input(&mut self, raw: &egui::RawInput, editable: bool) -> bool {
        if !raw.focused {
            self.focus_lost();
        } else {
            self.focused = true;
        }
        let mut escape = false;
        // Preserve blur, focus and each key edge in OS delivery order. A press
        // and release in one frame must still reach the shared input model.
        for event in &raw.events {
            match event {
                egui::Event::WindowFocused(false) => self.focus_lost(),
                egui::Event::WindowFocused(true) => self.focused = true,
                egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers,
                    physical_key,
                    ..
                } => {
                    // egui-winit supplies repeat:false to this pre-egui hook.
                    // Normalize focused OS edges here; musical repeat decisions
                    // remain in ComputerKeys. Like egui, clear this history on
                    // blur: a key-up can occur outside the window, and the next
                    // genuinely new press must remain usable.
                    let physical = physical_key.unwrap_or(*key);
                    let repeated = if *pressed && self.focused {
                        !self.physical_down.insert(physical) || *repeat
                    } else if *pressed {
                        *repeat
                    } else {
                        self.physical_down.remove(&physical);
                        *repeat
                    };
                    // Key-up is unconditional, including under a modifier or
                    // after a widget takes focus. Only ready input may start.
                    if !pressed
                        || (self.focused && self.input_enabled && self.phase == WindowPhase::Running)
                    {
                        let result = self
                            .input
                            .event(*key, *pressed, repeated, *modifiers, editable);
                        escape |= result.escape;
                        self.send_edges(result.edges);
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if !pressed
                        || (self.focused && self.input_enabled && self.phase == WindowPhase::Running)
                    {
                        self.pointer_event(
                            if *pressed {
                                PointerCommand::Down
                            } else {
                                PointerCommand::Up
                            },
                            *pos,
                        );
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if self.focused && self.input_enabled && self.phase == WindowPhase::Running {
                        self.pointer_event(PointerCommand::Move, *pos);
                    }
                }
                // Native mouse departure ends its capture. A later move cannot
                // resurrect a contact; a fresh down is required, as after blur.
                egui::Event::PointerGone => {
                    self.pointer_event(PointerCommand::Up, egui::Pos2::ZERO)
                }
                _ => {}
            }
        }
        escape
    }
    fn send_edges(&self, edges: Vec<NoteEdge>) {
        for edge in edges {
            let mut evidence = self.evidence.lock().unwrap();
            match edge {
                NoteEdge::On(midi) => {
                    self.handle.send(Command::On(midi));
                    evidence.note_ons += 1;
                    evidence.player_after_stop |= evidence.stop_clicks > 0;
                    if evidence.player_edges.len() < 256 {
                        evidence.player_edges.push(json!({"kind":"on","midi":midi,"source":"computer","velocity":note_core::pitch::note_velocity(1, 0.72)}));
                    } else {
                        evidence.player_edges_truncated = true;
                    }
                }
                NoteEdge::NormalizedOn(strike) => {
                    self.handle.send(Command::NormalizedOn {
                        midi: strike.midi,
                        velocity: strike.velocity,
                    });
                    evidence.note_ons += 1;
                    evidence.player_after_stop |= evidence.stop_clicks > 0;
                    if evidence.player_edges.len() < 256 {
                        evidence.player_edges.push(json!({"kind":"on","midi":strike.midi,"source":"pointer","velocity":strike.velocity}));
                    } else {
                        evidence.player_edges_truncated = true;
                    }
                }
                NoteEdge::Off(midi) => {
                    self.handle.send(Command::Off(midi));
                    evidence.note_offs += 1;
                    if evidence.player_edges.len() < 256 {
                        evidence
                            .player_edges
                            .push(json!({"kind":"off","midi":midi}));
                    } else {
                        evidence.player_edges_truncated = true;
                    }
                }
            }
        }
    }
    fn pointer_event(&mut self, command: PointerCommand, point: egui::Pos2) {
        let edges = self.input.pointer_event(command, 1, point);
        self.send_edges(edges);
        self.evidence.lock().unwrap().pointer_captures = self.input.captures();
    }
    #[cfg(test)]
    fn set_pointer(&mut self, index: usize, down: bool) {
        let edges = self.input.pointer(index, down);
        self.send_edges(edges);
    }
    /// Ask the session to release every player note: the proof the
    /// keyboard needs before it forgets its own.
    fn release_player(&self) -> Released {
        self.handle.send(Command::ReleasePlayer);
        Released::sent()
    }
    /// Stop: playback in the app, the whole session in an audition (which
    /// then ends every voice; only that case may spend the proof).
    fn stop_session(&self) -> Released {
        self.handle.send(Command::Stop);
        Released::sent()
    }
    /// Close the session: every voice ends with it.
    fn close_session(&self) -> Released {
        self.handle.close();
        Released::sent()
    }
    fn begin_close(&mut self) {
        if self.phase.closing() {
            return;
        }
        self.phase = WindowPhase::Closing;
        self.pending_input = None;
        let closed = self.close_session();
        self.input.reset(closed);
        self.evidence.lock().unwrap().pointer_captures = self.input.captures();
        self.input_enabled = false;
        self.evidence.lock().unwrap().close_requests += 1;
    }
    fn focus_lost(&mut self) {
        self.physical_down.clear();
        if !self.focused {
            return;
        }
        self.focused = false;
        let had_notes = self.input.active();
        let released = self.release_player();
        self.input.reset(released);
        self.evidence.lock().unwrap().pointer_captures = self.input.captures();
        if had_notes {
            self.evidence.lock().unwrap().focus_releases += 1;
        }
    }
    fn inject_mixer(&mut self, raw: &mut egui::RawInput, status: &crate::session::Status) {
        if !status.ready || status.storage.loading {
            return;
        }
        let start = *self.qa_started.get_or_insert_with(Instant::now);
        let at = start.elapsed().as_secs_f64();
        let restore = self.qa == Some(Qa::MixerRestore);
        let steps: &[(f64, &str)] = if restore {
            &[
                (0.2, "toggle-down"),
                (0.3, "toggle-up"),
                (0.7, "surface-down"),
                (1.0, "surface-up"),
                (2.2, "close"),
            ]
        } else {
            &[
                (0.2, "toggle-down"),
                (0.3, "toggle-up"),
                (0.6, "level-down"),
                (0.7, "level-up"),
                (0.9, "pan-down"),
                (1.0, "pan-drag"),
                (1.1, "pan-up"),
                (1.3, "low-down"),
                (1.4, "low-drag"),
                (1.5, "low-up"),
                (1.8, "surface-down"),
                (2.1, "surface-up"),
                (3.2, "close"),
            ]
        };
        let Some(&(due, action)) = steps.get(self.qa_step) else {
            return;
        };
        if at < due {
            return;
        }
        if action == "close" {
            self.begin_close();
            self.qa_step += 1;
            return;
        }
        let layout = self.evidence.lock().unwrap().layout.clone();
        let decode = |v: &Value| -> Option<Rect> {
            Some(Rect::from_min_size(
                egui::pos2(v["x"].as_f64()? as f32, v["y"].as_f64()? as f32),
                egui::vec2(v["width"].as_f64()? as f32, v["height"].as_f64()? as f32),
            ))
        };
        let point = if action.starts_with("toggle") {
            let Some(r) = decode(&layout["mixerToggle"]) else {
                return;
            };
            r.center()
        } else if action.starts_with("surface") {
            let Some(r) = self.input.key_rect(60) else {
                return;
            };
            egui::pos2(r.center().x, r.top() + r.height() * 0.8)
        } else if action.starts_with("level") {
            let Some(r) = decode(&layout["mixer"]["controls"][0][0]) else {
                return;
            };
            egui::pos2(
                r.left() + 16.0,
                r.bottom()
                    - 6.0
                    - (note_core::mixer_controls::level_position(-12.0) / 1000.0) as f32
                        * (r.height() - 12.0),
            )
        } else {
            let (strip, key, delta) = if action.starts_with("pan") {
                (1, 1, 28.0)
            } else {
                (2, 2, 40.0)
            };
            let Some(r) = decode(&layout["mixer"]["controls"][strip][key]) else {
                return;
            };
            r.center() + egui::vec2(if action.ends_with("down") { 0.0 } else { delta }, 0.0)
        };
        raw.events.push(egui::Event::PointerMoved(point));
        if !action.ends_with("drag") {
            raw.events.push(egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: action.ends_with("down"),
                modifiers: egui::Modifiers::NONE,
            });
        }
        self.evidence
            .lock()
            .unwrap()
            .injected
            .push(json!({"action":format!("mixer-{action}"),"wall":at,"point":[point.x,point.y]}));
        self.qa_step += 1;
    }
    fn inject(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(qa) = self.qa else {
            return;
        };
        // QA owns the raw interaction stream and persistent simulated focus.
        // OS pointer moves/releases between synthetic down/up frames otherwise
        // cancel the click, just as OS blur cancels a synthetic held key. Keep
        // viewport lifecycle events (especially Close), geometry and clocks;
        // normal runs never enter this branch and retain all OS input.
        {
            let mut evidence = self.evidence.lock().unwrap();
            evidence.simulated_focus_frames += 1;
            if raw.focused {
                evidence.os_focused_frames += 1;
            } else {
                evidence.os_unfocused_frames += 1;
            }
            evidence.suppressed_os_events += raw.events.len() as u64;
            evidence.suppressed_os_pointer_events += raw
                .events
                .iter()
                .filter(|event| {
                    matches!(
                        event,
                        egui::Event::PointerMoved(_)
                            | egui::Event::PointerGone
                            | egui::Event::PointerButton { .. }
                            | egui::Event::MouseMoved(_)
                    )
                })
                .count() as u64;
        }
        raw.focused = self.qa_focused;
        raw.events.clear();
        raw.hovered_files.clear();
        raw.dropped_files.clear();
        let status = self.handle.snapshot();
        if !status.ready
            || status.storage.loading
            || if matches!(
                qa,
                Qa::Mixer
                    | Qa::SoundPort
                    | Qa::MixerRestore
                    | Qa::Tracks
                    | Qa::TargetSwitch
                    | Qa::TargetRestore
                    | Qa::Quantize
                    | Qa::QuantizeRestore
                    | Qa::Notes
                    | Qa::Commands
                    | Qa::Regions
                    | Qa::RegionsRestore
                    | Qa::NotesRestore
                    | Qa::Restore
                    | Qa::Instruments
                    | Qa::InstrumentRestore
                    | Qa::Waves
                    | Qa::WaveRestore
                    | Qa::Ice
                    | Qa::IceRestore
                    | Qa::Rhodes
                    | Qa::RhodesRestore
                    | Qa::Organ
                    | Qa::OrganRestore
                    | Qa::Piano
                    | Qa::PianoRestore
                    | Qa::Felt
                    | Qa::FeltRestore
            ) {
                self.record_rect.is_none()
            } else {
                self.play_rect.is_none()
            }
        {
            return;
        }
        if matches!(qa, Qa::Mixer | Qa::MixerRestore) {
            self.inject_mixer(raw, &status);
            return;
        }
        if self.qa_started.is_none()
            && self.interactive
            && !matches!(qa, Qa::Restore | Qa::Organ | Qa::OrganRestore)
        {
            // Short legacy fixtures use first-note timing, after the device and
            // saved preferences are ready. Pre-open commands are discarded.
            self.handle.send(Command::CountIn(0));
        }
        let start = *self.qa_started.get_or_insert_with(Instant::now);
        let at = start.elapsed().as_secs_f64();
        // Input is fed through egui's real raw-input path and normal widgets.
        // This is a finite UI fixture, never a second score/event sequencer.
        let steps: &[(f64, &str)] = match qa {
            Qa::SoundPort => &[
                (0.2, "sound-panel-down"),
                (0.3, "sound-panel-up"),
                (0.5, "piano-down"),
                (0.6, "piano-up"),
                (0.9, "key-down"),
                (1.1, "key-up"),
                (1.4, "felt-down"),
                (1.5, "felt-up"),
                (1.6, "reverb-value-down"),
                (1.65, "reverb-value-up"),
                (1.7, "type-reverb"),
                (1.75, "confirm-reverb"),
                (1.9, "key-second-down"),
                (2.1, "key-second-up"),
                (2.8, "close"),
            ],
            Qa::Mixer | Qa::MixerRestore => &[],
            Qa::Organ => &[
                (0.1, "count-in-down"),
                (0.2, "count-in-up"),
                (0.4, "count-in-down"),
                (0.5, "count-in-up"),
                (0.8, "sound-panel-down"),
                (0.9, "sound-panel-up"),
                (1.1, "lead-sound-down"),
                (1.2, "lead-sound-up"),
                (1.4, "organ-registration-down"),
                (1.5, "organ-registration-up"),
                (1.8, "organ-chorus-down"),
                (1.9, "organ-chorus-up"),
                (2.2, "organ-rotary-down"),
                (2.3, "organ-rotary-up"),
                (2.6, "sound-panel-down"),
                (2.7, "sound-panel-up"),
                (2.8, "record-down"),
                (2.9, "record-up"),
                (3.1, "key-down"),
                (3.4, "key-up"),
                (3.6, "record-down"),
                (3.7, "record-up"),
                (3.9, "loop-play-down"),
                (4.0, "loop-play-up"),
                (4.2, "arm-second-down"),
                (4.3, "arm-second-up"),
                (4.5, "sound-panel-down"),
                (4.6, "sound-panel-up"),
                (4.8, "vibraphone-down"),
                (4.9, "vibraphone-up"),
                (5.1, "sound-panel-down"),
                (5.2, "sound-panel-up"),
                (5.4, "record-down"),
                (5.5, "record-up"),
                (5.7, "key-second-down"),
                (5.9, "key-second-up"),
                (6.1, "record-down"),
                (6.2, "record-up"),
                (6.4, "loop-play-down"),
                (6.5, "loop-play-up"),
                (6.7, "loop-play-down"),
                (6.8, "loop-play-up"),
                (7.0, "key-down"),
                (9.6, "loop-play-down"),
                (9.7, "loop-play-up"),
                (10.0, "key-up"),
                (10.2, "arm-first-down"),
                (10.3, "arm-first-up"),
                (10.5, "key-down"),
                (11.0, "sound-panel-down"),
                (11.1, "sound-panel-up"),
                (11.25, "sound-top"),
                (11.6, "close"),
            ],
            Qa::Waves | Qa::Ice | Qa::Rhodes | Qa::Piano | Qa::Felt => &[
                (0.2, "sound-panel-down"),
                (0.3, "sound-panel-up"),
                (0.5, "lead-sound-down"),
                (0.6, "lead-sound-up"),
                (0.68, "sound-shape-down"),
                (0.74, "sound-shape-up"),
                (0.8, "sound-panel-down"),
                (0.9, "sound-panel-up"),
                (1.0, "record-down"),
                (1.1, "record-up"),
                (1.3, "key-down"),
                (1.6, "key-up"),
                (1.8, "record-down"),
                (1.9, "record-up"),
                (2.1, "loop-play-down"),
                (2.2, "loop-play-up"),
                (2.4, "arm-second-down"),
                (2.5, "arm-second-up"),
                (2.7, "sound-panel-down"),
                (2.8, "sound-panel-up"),
                (3.0, "vibraphone-down"),
                (3.1, "vibraphone-up"),
                (3.3, "sound-panel-down"),
                (3.4, "sound-panel-up"),
                (3.6, "record-down"),
                (3.7, "record-up"),
                (3.9, "key-second-down"),
                (4.1, "key-second-up"),
                (4.3, "record-down"),
                (4.4, "record-up"),
                (4.6, "loop-play-down"),
                (4.7, "loop-play-up"),
                (4.9, "loop-play-down"),
                (5.0, "loop-play-up"),
                (5.2, "key-down"),
                (5.4, "loop-play-down"),
                (5.5, "loop-play-up"),
                (5.8, "key-up"),
                (6.0, "arm-first-down"),
                (6.1, "arm-first-up"),
                (6.3, "key-down"),
                (6.8, "sound-panel-down"),
                (6.9, "sound-panel-up"),
                (7.05, "sound-top"),
                (7.4, "close"),
            ],
            Qa::WaveRestore
            | Qa::IceRestore
            | Qa::RhodesRestore
            | Qa::OrganRestore
            | Qa::PianoRestore
            | Qa::FeltRestore => &[
                (0.2, "loop-play-down"),
                (0.3, "loop-play-up"),
                (0.5, "arm-second-down"),
                (0.6, "arm-second-up"),
                (0.8, "key-down"),
                (1.0, "key-up"),
                (1.2, "arm-first-down"),
                (1.3, "arm-first-up"),
                (1.5, "key-down"),
                (2.0, "loop-play-down"),
                (2.1, "loop-play-up"),
                (2.3, "sound-panel-down"),
                (2.4, "sound-panel-up"),
                (2.55, "sound-top"),
                (3.0, "close"),
            ],
            Qa::Instruments => &[
                (0.2, "sound-panel-down"),
                (0.3, "sound-panel-up"),
                (0.5, "wurlitzer-down"),
                (0.6, "wurlitzer-up"),
                (0.8, "sound-panel-down"),
                (0.9, "sound-panel-up"),
                (1.0, "record-down"),
                (1.1, "record-up"),
                (1.3, "key-down"),
                (1.5, "key-up"),
                (1.7, "record-down"),
                (1.8, "record-up"),
                (2.0, "loop-play-down"),
                (2.1, "loop-play-up"),
                (2.2, "arm-second-down"),
                (2.3, "arm-second-up"),
                (2.35, "key-second-down"),
                (2.42, "key-second-up"),
                (2.5, "sound-panel-down"),
                (2.6, "sound-panel-up"),
                (2.8, "vibraphone-down"),
                (2.9, "vibraphone-up"),
                (3.1, "sound-panel-down"),
                (3.2, "sound-panel-up"),
                (3.4, "record-down"),
                (3.5, "record-up"),
                (3.7, "key-second-down"),
                (3.9, "key-second-up"),
                (4.1, "record-down"),
                (4.2, "record-up"),
                (4.4, "loop-play-down"),
                (4.5, "loop-play-up"),
                (4.7, "loop-play-down"),
                (4.8, "loop-play-up"),
                (5.0, "key-down"),
                (5.4, "loop-play-down"),
                (5.5, "loop-play-up"),
                (14.4, "key-up"),
                (14.6, "sound-panel-down"),
                (14.7, "sound-panel-up"),
                (15.2, "close"),
            ],
            Qa::InstrumentRestore => &[
                (0.2, "loop-play-down"),
                (0.3, "loop-play-up"),
                (0.5, "arm-second-down"),
                (0.6, "arm-second-up"),
                (0.8, "key-down"),
                (1.0, "key-up"),
                (1.8, "loop-play-down"),
                (1.9, "loop-play-up"),
                (2.2, "sound-panel-down"),
                (2.3, "sound-panel-up"),
                (2.8, "close"),
            ],
            Qa::Restore => &[
                (0.2, "loop-play-down"),
                (0.3, "loop-play-up"),
                (0.6, "key-down"),
                (0.8, "key-up"),
                (1.8, "loop-play-down"),
                (1.9, "loop-play-up"),
                (2.2, "close"),
            ],
            Qa::RegionsRestore => &[
                (0.2, "loop-play-down"),
                (0.3, "loop-play-up"),
                (0.45, "key-down"),
                (0.50, "key-up"),
                (0.55, "loop-play-down"),
                (0.60, "loop-play-up"),
                (0.65, "key-second-down"),
                (0.75, "close"),
            ],
            Qa::TargetSwitch => &[
                (0.2, "record-down"),
                (0.3, "record-up"),
                (0.5, "key-down"),
                (0.8, "arm-second-down"),
                (0.9, "arm-second-up"),
                (1.1, "key-up"),
                (1.3, "key-second-down"),
                (1.6, "key-second-up"),
                (1.8, "record-down"),
                (1.9, "record-up"),
                (3.1, "loop-play-down"),
                (3.2, "loop-play-up"),
                (3.4, "undo-down"),
                (3.5, "undo-up"),
                (3.7, "redo-down"),
                (3.8, "redo-up"),
                (4.3, "close"),
            ],
            Qa::Notes => &[
                (0.2, "record-down"),
                (0.3, "record-up"),
                (0.5, "key-down"),
                (0.8, "arm-second-down"),
                (0.9, "arm-second-up"),
                (1.1, "key-up"),
                (1.3, "key-second-down"),
                (1.6, "key-second-up"),
                (1.8, "record-down"),
                (1.9, "record-up"),
                (3.1, "loop-play-down"),
                (3.2, "loop-play-up"),
                (3.4, "note-move-down"),
                (3.6, "note-move-drag"),
                (3.8, "note-move-up"),
                (4.0, "marquee-cancel-down"),
                (4.2, "marquee-cancel-drag"),
                (4.4, "marquee-escape-down"),
                (4.5, "marquee-escape-up"),
                (4.7, "marquee-cancel-up"),
                (4.9, "note-shift-down"),
                (5.0, "note-shift-up"),
                (5.2, "marquee-select-down"),
                (5.4, "marquee-select-drag"),
                (5.6, "marquee-select-up"),
                (5.9, "note-group-down"),
                (6.1, "note-group-drag"),
                (6.3, "note-group-up"),
                (6.6, "note-resize-down"),
                (6.8, "note-resize-drag"),
                (7.0, "note-resize-up"),
                (7.3, "undo-down"),
                (7.4, "undo-up"),
                (7.7, "redo-down"),
                (7.8, "redo-up"),
                (8.1, "note-cancel-down"),
                (8.3, "note-cancel-drag"),
                (8.5, "note-escape-down"),
                (8.6, "note-escape-up"),
                (8.8, "note-cancel-up"),
                (9.3, "close"),
            ],
            Qa::Commands => &[
                (0.2, "record-down"),
                (0.3, "record-up"),
                (0.5, "key-down"),
                (0.8, "arm-second-down"),
                (0.9, "arm-second-up"),
                (1.1, "key-up"),
                (1.3, "key-second-down"),
                (1.6, "key-second-up"),
                (1.8, "record-down"),
                (1.9, "record-up"),
                (3.1, "loop-play-down"),
                (3.2, "loop-play-up"),
                (3.4, "command-select-all"),
                (3.6, "command-copy"),
                (3.8, "command-delete"),
                (4.2, "command-paste"),
                (4.7, "undo-down"),
                (4.8, "undo-up"),
                (5.1, "undo-down"),
                (5.2, "undo-up"),
                (5.5, "note-command-down"),
                (5.6, "note-command-up"),
                (5.9, "command-duplicate"),
                (6.3, "undo-down"),
                (6.4, "undo-up"),
                (6.6, "note-command-down"),
                (6.7, "note-command-up"),
                (7.0, "command-nudge"),
                (7.4, "undo-down"),
                (7.5, "undo-up"),
                (7.8, "command-finish"),
                (8.4, "close"),
            ],
            Qa::Regions => &[
                (0.2, "record-down"),
                (0.3, "record-up"),
                (0.5, "key-down"),
                (0.8, "arm-second-down"),
                (0.9, "arm-second-up"),
                (1.1, "key-up"),
                (1.3, "key-second-down"),
                (1.6, "key-second-up"),
                (1.8, "record-down"),
                (1.9, "record-up"),
                (3.1, "loop-play-down"),
                (3.2, "loop-play-up"),
                (3.5, "region-move-down"),
                (3.7, "region-move-drag"),
                (3.9, "region-move-up"),
                (4.05, "region-check-move"),
                (4.2, "undo-down"),
                (4.3, "undo-up"),
                (4.6, "region-cross-down"),
                (4.8, "region-cross-drag"),
                (5.0, "region-cross-up"),
                (5.15, "region-check-cross"),
                (5.3, "undo-down"),
                (5.4, "undo-up"),
                (5.7, "region-cancel-down"),
                (5.9, "region-cancel-drag"),
                (6.1, "region-escape-down"),
                (6.2, "region-escape-up"),
                (6.4, "region-cancel-up"),
                (6.55, "region-check-cancel"),
                (6.7, "region-repeat-down"),
                (6.9, "region-repeat-drag"),
                (7.1, "region-repeat-up"),
                (7.25, "region-check-repeat"),
                (7.4, "undo-down"),
                (7.5, "undo-up"),
                (7.65, "region-check-undo"),
                (7.8, "redo-down"),
                (7.9, "redo-up"),
                (8.05, "region-check-redo"),
                (8.4, "close"),
            ],
            Qa::NotesRestore => &[
                (0.2, "loop-play-down"),
                (0.3, "loop-play-up"),
                (1.0, "loop-play-down"),
                (1.1, "loop-play-up"),
                (1.5, "close"),
            ],
            Qa::Quantize => &[
                (0.2, "record-down"),
                (0.3, "record-up"),
                (0.5, "key-down"),
                (0.8, "arm-second-down"),
                (0.9, "arm-second-up"),
                (1.1, "key-up"),
                (1.3, "key-second-down"),
                (1.6, "key-second-up"),
                (1.8, "record-down"),
                (1.9, "record-up"),
                (3.1, "loop-play-down"),
                (3.2, "loop-play-up"),
                (3.4, "quantize-second-down"),
                (3.5, "quantize-second-up"),
                (3.8, "grid-quarter-down"),
                (3.9, "grid-quarter-up"),
                (4.2, "quantize-second-down"),
                (4.3, "quantize-second-up"),
                (4.6, "grid-eighth-down"),
                (4.7, "grid-eighth-up"),
                (5.0, "quantize-second-down"),
                (5.1, "quantize-second-up"),
                (5.4, "grid-off-down"),
                (5.5, "grid-off-up"),
                (5.8, "undo-down"),
                (5.9, "undo-up"),
                (6.2, "redo-down"),
                (6.3, "redo-up"),
                (6.6, "quantize-second-down"),
                (6.7, "quantize-second-up"),
                (7.0, "grid-sixteenth-down"),
                (7.1, "grid-sixteenth-up"),
                (7.8, "close"),
            ],
            Qa::QuantizeRestore => &[
                (0.2, "quantize-second-down"),
                (0.3, "quantize-second-up"),
                (0.6, "grid-off-down"),
                (0.7, "grid-off-up"),
                (1.0, "undo-down"),
                (1.1, "undo-up"),
                (1.4, "loop-play-down"),
                (1.5, "loop-play-up"),
                (2.4, "loop-play-down"),
                (2.5, "loop-play-up"),
                (3.1, "close"),
            ],
            Qa::TargetRestore => &[
                (0.2, "loop-play-down"),
                (0.3, "loop-play-up"),
                (1.0, "loop-play-down"),
                (1.1, "loop-play-up"),
                (1.5, "close"),
            ],
            Qa::Tracks => &[
                (0.2, "record-down"),
                (0.3, "record-up"),
                (0.5, "key-down"),
                (0.65, "key-up"),
                (0.8, "key-second-down"),
                (0.95, "key-second-up"),
                (1.2, "record-down"),
                (1.3, "record-up"),
                (1.5, "loop-play-down"),
                (1.6, "loop-play-up"),
                (1.8, "loop-play-down"),
                (1.9, "loop-play-up"),
                (2.3, "arm-second-down"),
                (2.4, "arm-second-up"),
                (2.6, "record-down"),
                (2.7, "record-up"),
                (2.9, "key-down"),
                (3.1, "key-up"),
                (3.3, "record-down"),
                (3.4, "record-up"),
                (3.6, "loop-play-down"),
                (3.7, "loop-play-up"),
                (3.9, "undo-down"),
                (4.0, "undo-up"),
                (4.2, "redo-down"),
                (4.3, "redo-up"),
                (4.5, "mute-first-down"),
                (4.6, "mute-first-up"),
                (4.8, "loop-play-down"),
                (4.9, "loop-play-up"),
                (5.2, "open-play-down"),
                (5.3, "open-play-up"),
                (5.6, "play-down"),
                (5.7, "play-up"),
                (6.0, "stop-down"),
                (6.1, "stop-up"),
                (6.2, "key-second-down"),
                (6.3, "key-second-up"),
                (6.6, "close"),
            ],
            Qa::Complete => &[(0.2, "play-down"), (0.3, "play-up")],
            Qa::Interactive => &[
                (0.2, "play-down"),
                (0.3, "play-up"),
                (1.0, "key-down"),
                (1.15, "key-up"),
                (1.3, "play-down"),
                (1.4, "play-up"),
                (1.5, "stop-down"),
                (1.6, "stop-up"),
                (2.0, "key-down"),
                (2.2, "key-up"),
                (2.6, "close"),
            ],
            Qa::Stop => &[
                (0.2, "play-down"),
                (0.3, "play-up"),
                (0.6, "key-down"),
                (0.7, "key-repeat"),
                (0.9, "key-up"),
                (1.2, "stop-down"),
                (1.3, "stop-up"),
            ],
            Qa::CloseHeld => &[(0.2, "key-down"), (0.6, "close")],
            Qa::FocusLoss => &[
                (0.2, "key-down"),
                (0.3, "key-repeat"),
                (0.6, "blur"),
                (0.9, "focus"),
                (1.2, "pad-down"),
                (1.5, "pad-up"),
                (1.9, "close"),
            ],
            Qa::DeviceError => &[(0.2, "key-down"), (0.6, "fault")],
            Qa::Keyboard => &[
                (0.2, "key-down"),
                (0.3, "surface-c-down"),
                (0.5, "key-up"),
                (0.7, "surface-e-move"),
                (0.9, "surface-sharp-move"),
                (1.1, "surface-sharp-deep"),
                (1.3, "surface-outside"),
                (1.5, "surface-up"),
                (1.7, "surface-c-down"),
                (1.9, "blur"),
                (2.1, "focus"),
                (2.3, "surface-up"),
                (2.5, "surface-c-down"),
                (2.8, "close"),
            ],
        };
        let Some(&(when, action)) = steps.get(self.qa_step) else {
            return;
        };
        if at < when {
            return;
        }
        // A scroll/loading wait may put the absolute fixture clock behind its
        // next steps. Keep the authored gap after the previous actual event;
        // otherwise selection, drag down/up and typing collapse into adjacent
        // frames before the real native owner/layout can acknowledge them.
        if let Some(previous) = self.qa_step.checked_sub(1).and_then(|i| steps.get(i)) {
            let evidence = self.evidence.lock().unwrap();
            if let Some(actual) = evidence
                .injected
                .iter()
                .rev()
                .find(|row| row["action"] == previous.1)
                .and_then(|row| row["wall"].as_f64())
            {
                if at < actual + (when - previous.0).max(0.0) {
                    return;
                }
            }
        }
        if qa == Qa::SoundPort && action == "close" && self.capture_frame && !self.capture_requested
        {
            return;
        }
        if qa == Qa::Interactive {
            let status = self.handle.snapshot();
            let state = status.audio.as_ref().map(score_state);
            if action == "play-down" && self.qa_step > 0 && state != Some("finished") {
                return;
            }
            if action == "stop-down" && state != Some("playing") {
                return;
            }
        }
        if action.starts_with("region-") {
            if action.starts_with("region-check") {
                if self.instrument.notes_dragging() {
                    return;
                }
                let audio = status.audio.as_ref().and_then(|a| a.looper.as_ref());
                self.evidence.lock().unwrap().injected.push(json!({"action":action,"wall":at,"notesBefore":audio.map(|a|&*a.notes),"regionsBefore":audio.map(|a|&*a.regions)}));
                self.qa_step += 1;
                return;
            }
            if action.starts_with("region-escape") {
                raw.events.push(egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: action.ends_with("down"),
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
                self.evidence
                    .lock()
                    .unwrap()
                    .injected
                    .push(json!({"action":action,"wall":at}));
                self.qa_step += 1;
                return;
            }
            if action.ends_with("down") {
                if self.instrument.notes_dragging() {
                    return;
                }
                let evidence = self.evidence.lock().unwrap();
                let Some(region) = evidence.tracks_layout["regions"]
                    .as_array()
                    .and_then(|rs| rs.iter().find(|r| r["layer"] == 0))
                else {
                    return;
                };
                let r = &region["rect"];
                let Some(ppb) = evidence.tracks_layout["noteRects"]
                    .as_array()
                    .and_then(|ns| ns.iter().find(|n| n["layer"] == 0))
                    .and_then(|n| n["pixelsPerBeat"].as_f64())
                else {
                    return;
                };
                let (Some(x), Some(y), Some(width)) =
                    (r["x"].as_f64(), r["y"].as_f64(), r["width"].as_f64())
                else {
                    return;
                };
                self.qa_note_origin = Some((
                    egui::pos2(
                        (x + if action.contains("repeat") {
                            width - 9.0
                        } else {
                            25.0
                        }) as f32,
                        (y + 7.0) as f32,
                    ),
                    ppb as f32,
                    width as f32,
                ));
            }
            let Some((origin, ppb, width)) = self.qa_note_origin else {
                return;
            };
            let point = if action.ends_with("down") {
                origin
            } else if action.contains("cross") {
                let evidence = self.evidence.lock().unwrap();
                let Some(r) = evidence.tracks_layout["regions"]
                    .as_array()
                    .and_then(|rs| rs.iter().find(|r| r["track"] == 1))
                else {
                    return;
                };
                let (Some(y), Some(h)) = (r["rect"]["y"].as_f64(), r["rect"]["height"].as_f64())
                else {
                    return;
                };
                egui::pos2(origin.x + ppb, (y + h / 2.0) as f32)
            } else {
                origin
                    + egui::vec2(
                        if action.contains("repeat") {
                            width
                        } else {
                            ppb
                        },
                        0.0,
                    )
            };
            raw.events
                .push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            raw.events.push(egui::Event::PointerMoved(point));
            if !action.ends_with("drag") {
                raw.events.push(egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: action.ends_with("down"),
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let audio = status.audio.as_ref().and_then(|a| a.looper.as_ref());
            self.evidence.lock().unwrap().injected.push(json!({"action":action,"wall":at,"point":[point.x,point.y],"pixelsPerBeat":ppb,"regionWidth":width,"notesBefore":audio.map(|a|&*a.notes),"regionsBefore":audio.map(|a|&*a.regions)}));
            self.qa_step += 1;
            return;
        }
        if action.starts_with("command-") {
            if self.instrument.notes_dragging() {
                return;
            }
            let snapshot = status
                .audio
                .as_ref()
                .and_then(|audio| audio.looper.as_ref());
            {
                let mut evidence = self.evidence.lock().unwrap();
                let selected = evidence.tracks_layout["selected"].clone();
                let clipboard = evidence.tracks_layout["clipboard"].clone();
                evidence.injected.push(json!({"action":action,"wall":at,"notes":snapshot.map(|s|&*s.notes),"revision":snapshot.map(|s|s.revision),"selected":selected,"clipboard":clipboard}));
            }
            match action {
                "command-copy" => raw.events.push(egui::Event::Copy),
                "command-paste" => raw.events.push(egui::Event::Paste(String::new())),
                "command-finish" => {}
                _ => {
                    let (key, modifiers) = match action {
                        "command-select-all" => (Key::A, egui::Modifiers::COMMAND),
                        "command-delete" => (Key::Delete, egui::Modifiers::NONE),
                        "command-duplicate" => (Key::D, egui::Modifiers::COMMAND),
                        "command-nudge" => (Key::ArrowUp, egui::Modifiers::SHIFT),
                        _ => unreachable!(),
                    };
                    raw.events.push(egui::Event::ModifiersChanged(modifiers));
                    for pressed in [true, false] {
                        raw.events.push(egui::Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
            }
            self.qa_step += 1;
            return;
        }
        if action.starts_with("marquee-") {
            // Drive ordinary native widgets, retaining the pre-event selection
            // and exact pointer bounds for independent selection verification.
            if action == "marquee-escape-down"
                && self.capture_frame
                && self.evidence.lock().unwrap().marquee_screenshot.is_none()
            {
                return;
            }
            let modifiers = egui::Modifiers {
                shift: action.starts_with("marquee-cancel"),
                ..Default::default()
            };
            if action.contains("escape") {
                raw.events
                    .push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
                raw.events.push(egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: action.ends_with("down"),
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            } else {
                if action.ends_with("down") {
                    let evidence = self.evidence.lock().unwrap();
                    let Some(notes) = evidence.tracks_layout["noteRects"].as_array() else {
                        return;
                    };
                    let mut bounds = Rect::NOTHING;
                    for n in notes {
                        let r = &n["rect"];
                        let (Some(x), Some(y), Some(w), Some(h)) = (
                            r["x"].as_f64(),
                            r["y"].as_f64(),
                            r["width"].as_f64(),
                            r["height"].as_f64(),
                        ) else {
                            return;
                        };
                        bounds = bounds.union(Rect::from_min_size(
                            egui::pos2(x as f32, y as f32),
                            egui::vec2(w as f32, h as f32),
                        ));
                    }
                    if notes.len() != 2 || !bounds.is_finite() {
                        return;
                    }
                    let bounds = bounds.expand(5.0);
                    self.qa_marquee = Some((bounds.min, bounds.max));
                }
                let Some((from, to)) = self.qa_marquee else {
                    return;
                };
                let point = if action.ends_with("down") { from } else { to };
                raw.events.push(egui::Event::ModifiersChanged(modifiers));
                raw.events.push(egui::Event::PointerMoved(point));
                if !action.ends_with("drag") {
                    raw.events.push(egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: action.ends_with("down"),
                        modifiers,
                    });
                }
            }
            let mut evidence = self.evidence.lock().unwrap();
            let layout = evidence.tracks_layout.clone();
            evidence.injected.push(json!({"action":action,"wall":at,"bounds":self.qa_marquee.map(|(a,b)|[a.x,a.y,b.x,b.y]),"selectedBefore":layout["selected"],"marqueeBefore":layout["marquee"]}));
            self.qa_step += 1;
            return;
        }
        if action.starts_with("note-") {
            if action.starts_with("note-escape") {
                raw.events.push(egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: action.ends_with("down"),
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
                self.evidence
                    .lock()
                    .unwrap()
                    .injected
                    .push(json!({"action":action,"wall":at}));
                self.qa_step += 1;
                return;
            }
            let shift = action.starts_with("note-shift");
            let modifiers = egui::Modifiers {
                shift,
                ..Default::default()
            };
            if action.ends_with("down") {
                let evidence = self.evidence.lock().unwrap();
                let Some(note) = evidence.tracks_layout["noteRects"]
                    .as_array()
                    .and_then(|notes| {
                        notes
                            .iter()
                            .find(|n| n["track"] == if shift { 1 } else { 0 })
                    })
                else {
                    return;
                };
                let r = &note["rect"];
                let (Some(x), Some(y), Some(w), Some(h), Some(scale), Some(row)) = (
                    r["x"].as_f64(),
                    r["y"].as_f64(),
                    r["width"].as_f64(),
                    r["height"].as_f64(),
                    note["pixelsPerBeat"].as_f64(),
                    note["rowHeight"].as_f64(),
                ) else {
                    return;
                };
                self.qa_note_origin = Some((
                    egui::pos2(
                        (x + if action.contains("resize") {
                            w - 1.0
                        } else {
                            w / 2.0
                        }) as f32,
                        (y + h / 2.0) as f32,
                    ),
                    scale as f32,
                    row as f32,
                ));
            }
            let Some((origin, scale, row)) = self.qa_note_origin else {
                return;
            };
            let point = if action.ends_with("down") || shift || action.starts_with("note-command") {
                origin
            } else {
                origin
                    + egui::vec2(
                        scale * 0.5,
                        if action.contains("resize") {
                            0.0
                        } else if action.contains("move") {
                            -row * 2.0
                        } else {
                            -row
                        },
                    )
            };
            raw.events.push(egui::Event::ModifiersChanged(modifiers));
            raw.events.push(egui::Event::PointerMoved(point));
            if !action.ends_with("drag") {
                raw.events.push(egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: action.ends_with("down"),
                    modifiers,
                });
            }
            self.evidence.lock().unwrap().injected.push(json!({"action":action,"wall":at,"point":[point.x,point.y],"pixelsPerBeat":scale,"rowHeight":row}));
            self.qa_step += 1;
            return;
        }
        if action.starts_with("surface-") {
            let (midi, depth) = match action {
                "surface-e-move" => (64, 0.8),
                "surface-sharp-move" => (61, 0.25),
                "surface-sharp-deep" => (61, 0.9),
                _ => (60, 0.8),
            };
            let Some(rect) = self.input.key_rect(midi) else {
                return;
            };
            let point = if action == "surface-outside" || action == "surface-up" {
                egui::pos2(rect.left() - 80.0, rect.bottom() + 50.0)
            } else {
                egui::pos2(rect.center().x, rect.top() + rect.height() * depth)
            };
            raw.events.push(egui::Event::PointerMoved(point));
            if action.ends_with("down") || action == "surface-up" {
                raw.events.push(egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: action.ends_with("down"),
                    modifiers: egui::Modifiers::NONE,
                });
            }
            self.evidence
                .lock()
                .unwrap()
                .injected
                .push(json!({"action":action,"wall":at,"point":[point.x,point.y]}));
            self.qa_step += 1;
            return;
        }
        let pointer = match action {
            "sound-panel-down" | "sound-panel-up" => self.sound_panel_rect,
            "wurlitzer-down" | "wurlitzer-up" => self.instrument_rects[1],
            "vibraphone-down" | "vibraphone-up" => self.instrument_rects[2],
            "lead-sound-down" | "lead-sound-up" => {
                self.instrument_rects[if self.qa == Some(Qa::Felt) {
                    8
                } else if self.qa == Some(Qa::Piano) {
                    7
                } else if self.qa == Some(Qa::Organ) {
                    6
                } else if matches!(self.qa, Some(Qa::Rhodes)) {
                    5
                } else if matches!(self.qa, Some(Qa::Ice)) {
                    4
                } else {
                    3
                }]
            }
            "organ-registration-down" | "organ-registration-up" => self.organ_rects[1],
            "organ-chorus-down" | "organ-chorus-up" => self.organ_rects[6],
            "organ-rotary-down" | "organ-rotary-up" => self.organ_rects[9],
            "sound-shape-down" | "sound-shape-up" => {
                if matches!(self.qa, Some(Qa::Ice | Qa::Rhodes | Qa::Piano | Qa::Felt)) {
                    self.release_rect
                } else {
                    self.attack_rect
                }
            }
            "piano-down" | "piano-up" => {
                self.instrument_rects[note_native_audio::control::Instrument::Piano.code() as usize]
            }
            "reverb-value-down" | "reverb-value-up" => self.instrument.reverb_value_rect(),
            "felt-down" | "felt-up" => {
                self.instrument_rects[note_native_audio::control::Instrument::Felt.code() as usize]
            }
            "record-down" | "record-up" => self.record_rect,
            "loop-play-down" | "loop-play-up" => self.loop_play_rect,
            "open-play-down" | "open-play-up" => self.play_panel_rect,
            "count-in-down"
            | "count-in-up"
            | "arm-first-down"
            | "arm-first-up"
            | "arm-second-down"
            | "arm-second-up"
            | "undo-down"
            | "undo-up"
            | "redo-down"
            | "redo-up"
            | "mute-first-down"
            | "mute-first-up"
            | "quantize-second-down"
            | "quantize-second-up"
            | "grid-quarter-down"
            | "grid-quarter-up"
            | "grid-eighth-down"
            | "grid-eighth-up"
            | "grid-off-down"
            | "grid-off-up"
            | "grid-sixteenth-down"
            | "grid-sixteenth-up" => {
                let evidence = self.evidence.lock().unwrap();
                let value = if action.starts_with("count-in") {
                    &evidence.tracks_layout["countIn"]["rect"]
                } else if action.starts_with("arm") {
                    &evidence.tracks_layout["arm"][usize::from(!action.contains("first"))]
                } else if action.starts_with("quantize") {
                    &evidence.tracks_layout["quantize"][1]
                } else if action.starts_with("grid") {
                    let index = if action.contains("off") {
                        0
                    } else if action.contains("quarter") {
                        1
                    } else if action.contains("eighth") {
                        2
                    } else {
                        3
                    };
                    &evidence.tracks_layout["quantizeItems"][1][index]
                } else if action.starts_with("mute") {
                    &evidence.tracks_layout["mute"][0]
                } else if action.starts_with("undo") {
                    &evidence.tracks_layout["undo"]
                } else {
                    &evidence.tracks_layout["redo"]
                };
                value["x"]
                    .as_f64()
                    .zip(value["y"].as_f64())
                    .zip(value["width"].as_f64().zip(value["height"].as_f64()))
                    .map(|((x, y), (w, h))| {
                        Rect::from_min_size(
                            egui::pos2(x as f32, y as f32),
                            egui::vec2(w as f32, h as f32),
                        )
                    })
            }
            "play-down" | "play-up" => self.play_rect,
            "stop-down" | "stop-up" => self.stop_rect,
            "pad-down" | "pad-up" => self.pad_rect,
            _ => None,
        };
        if (action.starts_with("organ-") && action.ends_with("-down"))
            || action == "sound-shape-down"
            || action == "lead-sound-down"
            || action == "vibraphone-down"
            || action == "wurlitzer-down"
        {
            // Let the normal scroll animation settle before pressing a widget.
            // Otherwise the wheel can move it between pointer down and up.
            if at < self.qa_scroll_until {
                return;
            }
            if let (Some(target), Some(viewport)) = (pointer, self.sound_viewport) {
                if !viewport.contains_rect(target) {
                    let delta = if target.bottom() > viewport.bottom() {
                        viewport.bottom() - target.bottom() - 12.0
                    } else {
                        viewport.top() - target.top() + 12.0
                    };
                    raw.events
                        .push(egui::Event::PointerMoved(viewport.center()));
                    raw.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        delta: egui::vec2(0.0, delta),
                        modifiers: egui::Modifiers::NONE,
                    });
                    self.qa_scroll_until = at + 0.25;
                    self.evidence
                        .lock()
                        .unwrap()
                        .injected
                        .push(json!({"action":"sound-target-scroll","target":action,"wall":at,"delta":delta}));
                    return;
                }
            }
        }
        if action.contains("-down") || action.contains("-up") {
            if action.starts_with("key") {
                let key = if action.starts_with("key-second") {
                    Key::S
                } else {
                    Key::A
                };
                raw.events.push(egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: action.ends_with("down"),
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            } else if let Some(rect) = pointer {
                let pos = if action == "sound-shape-up" {
                    rect.center() - egui::vec2(0.0, 24.0)
                } else {
                    rect.center()
                };
                raw.events.push(egui::Event::PointerMoved(pos));
                raw.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: action.ends_with("down"),
                    modifiers: egui::Modifiers::NONE,
                });
            } else {
                return;
            }
        } else {
            match action {
                "type-reverb" => raw.events.push(egui::Event::Text("42%".into())),
                "confirm-reverb" => {
                    for pressed in [true, false] {
                        raw.events.push(egui::Event::Key {
                            key: Key::Enter,
                            physical_key: Some(Key::Enter),
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                "sound-top" => {
                    if let Some(viewport) = self.sound_viewport {
                        raw.events
                            .push(egui::Event::PointerMoved(viewport.center()));
                        raw.events.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Wheel,
                            delta: egui::vec2(0.0, 1000.0),
                            modifiers: egui::Modifiers::NONE,
                        });
                    } else {
                        return;
                    }
                }
                "key-repeat" => raw.events.push(egui::Event::Key {
                    key: Key::A,
                    physical_key: Some(Key::A),
                    pressed: true,
                    repeat: true,
                    modifiers: egui::Modifiers::NONE,
                }),
                "blur" | "focus" => {
                    self.set_qa_focus(raw, action == "focus");
                }
                "key-tap" => {
                    for pressed in [true, false] {
                        raw.events.push(egui::Event::Key {
                            key: Key::A,
                            physical_key: Some(Key::A),
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                "close" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                "fault" => self.handle.send(Command::InjectFault),
                _ => {}
            }
        }
        self.evidence
            .lock()
            .unwrap()
            .injected
            .push(json!({"action":action,"wall":at,"point":pointer.map(|rect|[rect.center().x,rect.center().y]),"soundOpenBefore":self.instrument.sound_open()}));
        self.qa_step += 1;
    }
    fn set_qa_focus(&mut self, raw: &mut egui::RawInput, focused: bool) {
        self.qa_focused = focused;
        raw.focused = focused;
        raw.events.push(egui::Event::WindowFocused(focused));
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.inject(ctx, raw);
        self.retain_input(ctx, raw);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let visual_batch = self.handle.take_visual_events();
        self.evidence
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .visual_receipts = visual_batch.receipts;
        let status = self.handle.snapshot();
        let instrument_capture_ready = if self.qa == Some(Qa::SoundPort) {
            self.instrument.sound_open()
                && self
                    .qa_started
                    .is_some_and(|t| t.elapsed().as_secs_f64() > 2.2)
                && status.audio.as_ref().is_some_and(|a| {
                    a.instrument == note_native_audio::control::Instrument::Felt
                        && a.piano.preparing == 0
                        && a.piano.queued == 0
                })
        } else if matches!(
            self.qa,
            Some(
                Qa::Instruments
                    | Qa::InstrumentRestore
                    | Qa::Waves
                    | Qa::WaveRestore
                    | Qa::Ice
                    | Qa::IceRestore
                    | Qa::Rhodes
                    | Qa::RhodesRestore
                    | Qa::Organ
                    | Qa::OrganRestore
                    | Qa::Piano
                    | Qa::PianoRestore
                    | Qa::Felt
                    | Qa::FeltRestore
            )
        ) {
            let elapsed = self
                .qa_started
                .map(|start| start.elapsed().as_secs_f64())
                .unwrap_or(0.0);
            let evidence = self.evidence.lock().unwrap_or_else(|e| e.into_inner());
            // Capture the settled presentation, after the normal Area fade.
            let settled = evidence
                .injected
                .iter()
                .rev()
                .find(|row| row["action"] == "sound-panel-up")
                .and_then(|row| row["wall"].as_f64())
                .is_some_and(|opened| elapsed - opened >= 0.3);
            settled
                && self.instrument_visible.iter().any(|visible| *visible)
                && self.instrument.sound_open()
                && status.audio.as_ref().is_some_and(|audio| {
                    audio.instrument
                        == if matches!(self.qa, Some(Qa::Piano | Qa::PianoRestore)) {
                            note_native_audio::control::Instrument::Piano
                        } else if matches!(self.qa, Some(Qa::Felt | Qa::FeltRestore)) {
                            note_native_audio::control::Instrument::Felt
                        } else if matches!(self.qa, Some(Qa::Organ | Qa::OrganRestore)) {
                            note_native_audio::control::Instrument::Organ
                        } else if matches!(self.qa, Some(Qa::Rhodes | Qa::RhodesRestore)) {
                            note_native_audio::control::Instrument::Rhodes
                        } else if matches!(self.qa, Some(Qa::Ice | Qa::IceRestore)) {
                            note_native_audio::control::Instrument::Ice
                        } else if matches!(self.qa, Some(Qa::Waves | Qa::WaveRestore)) {
                            note_native_audio::control::Instrument::Waves
                        } else {
                            note_native_audio::control::Instrument::Vibraphone
                        }
                        && audio
                            .looper
                            .as_ref()
                            .is_some_and(|view| view.notes.len() == 2)
                })
        } else {
            true
        };
        if self.capture_frame
            && self.qa == Some(Qa::Notes)
            && !self.marquee_capture_requested
            && self.evidence.lock().unwrap().tracks_layout["marquee"]["moved"] == true
        {
            self.marquee_capture_requested = true;
            let evidence = self.evidence.clone();
            {
                let mut data = evidence.lock().unwrap();
                data.marquee_capture_layout = data.tracks_layout.clone();
            }
            ctx.request_screenshot(move |image| {
                evidence
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .marquee_screenshot = Some(image);
            });
        }
        if self.capture_frame
            && !self.capture_requested
            && status.ready
            && (!matches!(self.qa, Some(Qa::Mixer | Qa::MixerRestore))
                || self.qa_step >= if self.qa == Some(Qa::Mixer) { 12 } else { 4 })
            && self.evidence.lock().unwrap().frames > 12
            && (self.qa != Some(Qa::Interactive)
                || status.audio.as_ref().is_some_and(|audio| audio.held > 0))
            && (self.qa != Some(Qa::Tracks)
                || status
                    .audio
                    .as_ref()
                    .and_then(|audio| audio.looper.as_ref())
                    .is_some_and(|view| view.state.layers > 0 && view.notes.len() >= 2))
            && (!matches!(self.qa, Some(Qa::TargetSwitch | Qa::TargetRestore))
                || (status
                    .audio
                    .as_ref()
                    .and_then(|audio| audio.looper.as_ref())
                    .is_some_and(|view| {
                        view.notes.len() == 2 && view.state.state == note_core::looper::Mode::Paused
                    })
                    && (self.qa == Some(Qa::TargetRestore)
                        || self
                            .evidence
                            .lock()
                            .unwrap()
                            .injected
                            .iter()
                            .any(|row| row["action"] == "redo-up"))))
            && (!matches!(self.qa, Some(Qa::Quantize | Qa::QuantizeRestore))
                || (!status.storage.pending
                    && status
                        .audio
                        .as_ref()
                        .and_then(|audio| audio.looper.as_ref())
                        .is_some_and(|view| {
                            view.quantize.iter().enumerate().all(|(i, &q)| q == if i == 1 { 0.25 } else { 0.0 })
                                && view.state.state == note_core::looper::Mode::Paused
                        })
                    && self.evidence.lock().unwrap().injected.iter().any(|row| {
                        row["action"]
                            == if self.qa == Some(Qa::Quantize) {
                                "grid-sixteenth-up"
                            } else {
                                "loop-play-up"
                            }
                    })))
            && (self.qa != Some(Qa::Regions)
                || (!status.storage.pending
                    && !self.instrument.notes_dragging()
                    && self
                        .evidence
                        .lock()
                        .unwrap()
                        .injected
                        .iter()
                        .any(|r| r["action"] == "redo-up")))
            && (self.qa != Some(Qa::Commands)
                || (!status.storage.pending
                    && !self.instrument.notes_dragging()
                    && self
                        .evidence
                        .lock()
                        .unwrap()
                        .injected
                        .iter()
                        .any(|r| r["action"] == "command-finish")))
            && (!matches!(self.qa, Some(Qa::Notes | Qa::NotesRestore))
                || (!status.storage.pending
                    && !self.instrument.notes_dragging()
                    && status
                        .audio
                        .as_ref()
                        .and_then(|a| a.looper.as_ref())
                        .is_some_and(|v| {
                            v.state.state == note_core::looper::Mode::Paused && v.notes.len() == 2
                        })
                    && self.evidence.lock().unwrap().injected.iter().any(|r| {
                        r["action"]
                            == if self.qa == Some(Qa::Notes) {
                                "note-cancel-up"
                            } else {
                                "loop-play-up"
                            }
                    })))
            && instrument_capture_ready
        {
            self.capture_requested = true;
            let evidence = self.evidence.clone();
            ctx.request_screenshot(move |image| {
                evidence
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .screenshot = Some(image);
            });
        }
        if ctx.input(|i| i.viewport().close_requested()) && !status.done {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.begin_close();
        }
        if status.done
            && (self.phase == WindowPhase::Closing || self.qa.is_some())
            && self.phase != WindowPhase::Closed
        {
            self.phase = WindowPhase::Closed;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // UI refresh is independent of the control and audio clocks.
        if !status.done {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let status = self.handle.snapshot();
        let enabled = status.ready
            && !status.done
            && self.phase == WindowPhase::Running
            && status.session.as_ref().is_some_and(|s| s.input_ready);
        if self.input_enabled && !enabled {
            let released = self.input.silent().unwrap_or_else(|| self.release_player());
            self.input.reset(released);
            self.evidence.lock().unwrap().pointer_captures = self.input.captures();
        }
        self.input_enabled = enabled;
        let audio = status.audio.as_ref();
        let energy = audio.map_or(0.0, |a| a.expression.energy);
        {
            let mut evidence = self.evidence.lock().unwrap();
            evidence.frames += 1;
            evidence.max_energy = evidence.max_energy.max(energy);
            if let Some(audio) = audio {
                evidence.max_peak = evidence.max_peak.max(audio.peak);
                evidence.saw_finished_ready |=
                    self.interactive && enabled && audio.state == note_core::demo::State::Finished;
                evidence.saw_held |= audio.held > 0;
                evidence.saw_focus_released |=
                    evidence.focus_releases > 0 && evidence.saw_held && audio.held == 0;
            }
        }
        if self.interactive {
            self.instrument_ui(ui, &status, enabled);
            return;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("NOTE").size(30.0));
                if !self.interactive {
                    ui.label("NATIVE AUDITION");
                }
            });
            ui.label(if self.interactive {
                "Glass"
            } else if self.audible {
                "Glass · device playback enabled"
            } else {
                "Glass · silent device · independent PCM capture"
            });
            ui.add_space(12.0);
            let (rect, _) = ui
                .allocate_exact_size(Vec2::new(ui.available_width(), 150.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            let center = rect.center();
            for ring in 0..4 {
                let radius = 25.0 + ring as f32 * 17.0 + energy as f32 * 35.0;
                painter.circle_stroke(
                    center,
                    radius,
                    egui::Stroke::new(
                        1.0 + energy as f32,
                        ACCENT.gamma_multiply(0.2 + 0.6 * energy as f32),
                    ),
                );
            }
            painter.circle_filled(center, 3.0 + energy as f32 * 9.0, ACCENT);
            let mut play_clicked = false;
            let mut stop_clicked = false;
            ui.horizontal(|ui| {
                if self.interactive {
                    if status.monitor_locked {
                        ui.label("Sound off");
                    } else {
                        let label = if status.monitor_enabled {
                            "Sound on"
                        } else {
                            "Sound off"
                        };
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(label).min_size(Vec2::new(104.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.handle
                                .send(Command::SetMonitor(!status.monitor_enabled));
                        }
                    }
                }
                let playable = enabled
                    && status.audio.as_ref().map(score_state).is_some_and(|state| {
                        state == "idle" || self.interactive && state == "finished"
                    });
                let play = ui.add_enabled(
                    playable,
                    egui::Button::new(if self.interactive {
                        "Play score"
                    } else {
                        "PLAY SCORE"
                    })
                    .min_size(if self.interactive {
                        Vec2::new(120.0, 44.0)
                    } else {
                        Vec2::ZERO
                    }),
                );
                self.play_rect = Some(play.rect);
                play_clicked = play.clicked();
                let stop = ui.add_enabled(
                    enabled,
                    egui::Button::new(if self.interactive { "Stop" } else { "STOP" }).min_size(
                        if self.interactive {
                            Vec2::new(80.0, 44.0)
                        } else {
                            Vec2::ZERO
                        },
                    ),
                );
                self.stop_rect = Some(stop.rect);
                stop_clicked = stop.clicked();
                ui.label(
                    status
                        .audio
                        .as_ref()
                        .map_or("Opening device", score_state),
                );
            });
            ui.add_space(12.0);
            let (keyboard_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 110.0),
                egui::Sense::click_and_drag(),
            );
            self.input
                .layout(f64::from(ui.ctx().content_rect().width()), keyboard_rect);
            if self.apply_pending_input(ui.ctx()) {
                self.apply_widget_actions(play_clicked, stop_clicked);
            }
            let painter = ui.painter_at(keyboard_rect);
            for key in self.input.surface_keys() {
                let lit = audio.is_some_and(|a| a.lit_notes.contains(&f64::from(key.midi)));
                let fill = if lit {
                    ACCENT.gamma_multiply(0.65)
                } else if key.kind == KeyKind::Black {
                    Color32::from_rgb(18, 19, 20)
                } else {
                    Color32::from_rgb(51, 52, 51)
                };
                // Rounded rectangles are a native painting choice; every key's
                // position/width/stack order comes from shared KeyboardLayout.
                painter.rect_filled(key.rect.shrink2(Vec2::new(1.0, 0.0)), 4.0, fill);
                painter.text(
                    egui::pos2(key.rect.center().x, key.rect.bottom() - 12.0),
                    egui::Align2::CENTER_BOTTOM,
                    if key.kind == KeyKind::Black {
                        note_core::music::note_name(f64::from(key.midi)).unwrap_or_default()
                    } else {
                        self.input.pad_label(key.midi)
                    },
                    egui::FontId::proportional(if key.kind == KeyKind::Black {
                        10.0
                    } else {
                        12.0
                    }),
                    INK,
                );
            }
            // Existing finite focus-loss QA keeps targeting D4, now its actual
            // white-key geometry rather than a separate eight-pad input path.
            self.pad_rect = self.input.key_rect(62).map(|r| {
                Rect::from_center_size(
                    egui::pos2(r.center().x, r.top() + r.height() * 0.8),
                    Vec2::splat(2.0),
                )
            });
            ui.add_space(8.0);
            ui.label(self.input.hint());
            let peak = audio.map_or(0.0, |a| a.peak);
            ui.add(
                egui::ProgressBar::new(peak.min(1.0))
                    .text(if self.interactive {
                        "Level"
                    } else {
                        "CAPTURE LEVEL"
                    })
                    .fill(ACCENT),
            );
            if let Some(audio) = audio.filter(|_| !self.interactive) {
                ui.label(format!(
                    "{:.2} s  ·  {} held notes",
                    audio.audio_time, audio.held
                ));
            }
            if let Some(session) = &status.session {
                ui.label(&session.readout.note);
            }
            if self.phase.closing() {
                ui.label("Finishing voices and closing device…");
            }
            if let Some(error) = &status.error {
                ui.colored_label(Color32::from_rgb(240, 130, 120), error);
            } else if status.done {
                ui.label("Finished. All device and voice owners have closed.");
            }
        });
        let rect = |r: Option<Rect>| {
            r.map(|r| json!({"x":r.min.x,"y":r.min.y,"width":r.width(),"height":r.height()}))
        };
        self.evidence.lock().unwrap().layout = json!({"play":rect(self.play_rect),"stop":rect(self.stop_rect),"pad":rect(self.pad_rect),
            "keyboard":self.input.surface_keys().iter().map(|k|json!({"midi":k.midi,"kind":format!("{:?}",k.kind),"rect":rect(Some(k.rect))})).collect::<Vec<_>>()});
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let closed = self.close_session();
        self.input.reset(closed);
        self.evidence.lock().unwrap().pointer_captures = self.input.captures();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(key: Key, pressed: bool, repeat: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat,
            modifiers: egui::Modifiers::NONE,
        }
    }
    #[test]
    fn qa_focus_persists_across_os_frames_and_releases_only_at_simulated_blur() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            Some(Qa::FocusLoss),
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        let ctx = egui::Context::default();
        let mut locked = egui::RawInput {
            focused: false,
            events: vec![egui::Event::WindowFocused(false)],
            ..Default::default()
        };
        app.inject(&ctx, &mut locked);
        locked.events.push(key(Key::A, true, false));
        app.input_enabled = true;
        app.apply_input(&locked, false);
        assert!(matches!(receiver.try_recv(), Ok(Command::On(60))));
        let mut next_locked = egui::RawInput {
            focused: false,
            events: vec![egui::Event::WindowFocused(false)],
            ..Default::default()
        };
        app.inject(&ctx, &mut next_locked);
        app.apply_input(&next_locked, false);
        assert!(app.input.active());
        assert!(receiver.try_recv().is_err());

        app.set_qa_focus(&mut next_locked, false);
        app.apply_input(&next_locked, false);
        assert!(matches!(receiver.try_recv(), Ok(Command::ReleasePlayer)));
        assert!(!app.input.active());
        let mut os_focused = egui::RawInput {
            focused: true,
            events: vec![egui::Event::WindowFocused(true)],
            ..Default::default()
        };
        app.inject(&ctx, &mut os_focused);
        os_focused.events.push(key(Key::A, true, true));
        app.apply_input(&os_focused, false);
        assert!(!app.focused);
        assert!(receiver.try_recv().is_err());

        app.set_qa_focus(&mut os_focused, true);
        os_focused.events.push(key(Key::S, true, false));
        app.apply_input(&os_focused, false);
        assert!(matches!(receiver.try_recv(), Ok(Command::On(62))));
        let evidence = app.evidence.lock().unwrap();
        assert_eq!(evidence.focus_releases, 1);
        assert_eq!(evidence.simulated_focus_frames, 3);
        assert_eq!(evidence.os_unfocused_frames, 2);
        assert_eq!(evidence.os_focused_frames, 1);
        assert_eq!(evidence.value()["focusBoundary"]["mode"], "qa-simulated");
    }
    #[test]
    fn qa_owns_pointer_frames_without_losing_viewport_close_or_normal_os_input() {
        fn button(ctx: &egui::Context, raw: egui::RawInput) -> (Rect, bool, bool) {
            let mut state = None;
            ctx.run_ui(raw, |ui| {
                let response = ui.button("STOP");
                state = Some((
                    response.rect,
                    response.is_pointer_button_down_on(),
                    response.clicked(),
                ));
            })
            .drop_without_applying_deltas();
            state.unwrap()
        }
        fn raw(time: f64, events: Vec<egui::Event>) -> egui::RawInput {
            egui::RawInput {
                time: Some(time),
                focused: false,
                events,
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(240.0, 120.0),
                )),
                ..Default::default()
            }
        }
        fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }
        let (handle, _receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            Some(Qa::Stop),
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        let ctx = egui::Context::default();
        let mut initial = raw(0.0, vec![]);
        app.inject(&ctx, &mut initial);
        let (rect, _, _) = button(&ctx, initial);
        let center = rect.center();
        let far = egui::pos2(230.0, 110.0);
        let mut down = raw(0.02, vec![egui::Event::PointerMoved(far)]);
        app.inject(&ctx, &mut down);
        down.events
            .extend([egui::Event::PointerMoved(center), pointer(center, true)]);
        assert!(button(&ctx, down).1);
        // These real-OS events must not revoke the synthetic press, even on a
        // frame with no scripted action. Geometry/time/viewport data stay real.
        let mut between = raw(
            0.04,
            vec![
                egui::Event::PointerMoved(far),
                egui::Event::PointerGone,
                pointer(far, false),
                egui::Event::WindowFocused(false),
                key(Key::K, true, false),
            ],
        );
        app.inject(&ctx, &mut between);
        assert!(between.events.is_empty());
        assert!(button(&ctx, between).1);
        let mut up = raw(
            0.06,
            vec![egui::Event::PointerMoved(far), pointer(far, true)],
        );
        app.inject(&ctx, &mut up);
        up.events
            .extend([egui::Event::PointerMoved(center), pointer(center, false)]);
        assert!(
            button(&ctx, up).2,
            "synthetic down/up must reach the ordinary button click path"
        );

        let mut closing = raw(0.08, vec![egui::Event::PointerGone]);
        closing
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        app.inject(&ctx, &mut closing);
        assert!(closing.viewport().close_requested());
        let evidence = app.evidence.lock().unwrap();
        assert_eq!(evidence.suppressed_os_pointer_events, 7);
        assert_eq!(evidence.suppressed_os_events, 9);
        assert_eq!(
            evidence.value()["interactionBoundary"]["mode"],
            "qa-simulated"
        );
        drop(evidence);

        app.qa = None;
        let mut normal = raw(
            0.1,
            vec![egui::Event::PointerGone, key(Key::A, true, false)],
        );
        app.inject(&ctx, &mut normal);
        assert!(!normal.focused);
        assert_eq!(normal.events.len(), 2);
        assert!(matches!(normal.events[0], egui::Event::PointerGone));
    }
    #[test]
    fn blur_focus_and_new_press_in_one_batch_release_old_and_accept_new() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.set_pointer(0, true);
        assert!(matches!(
            receiver.try_recv(),
            Ok(Command::NormalizedOn { midi: 60, .. })
        ));
        let raw = egui::RawInput {
            focused: true,
            events: vec![
                egui::Event::WindowFocused(false),
                egui::Event::WindowFocused(true),
                key(Key::S, true, false),
            ],
            ..Default::default()
        };
        app.apply_input(&raw, false);
        assert!(matches!(receiver.try_recv(), Ok(Command::ReleasePlayer)));
        assert!(app.input.active());
        assert!(matches!(receiver.try_recv(), Ok(Command::On(62))));
    }
    #[test]
    fn repeats_after_focus_loss_cannot_resurrect_the_old_key() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![key(Key::A, true, false)],
                ..Default::default()
            },
            false,
        );
        app.apply_input(
            &egui::RawInput {
                focused: false,
                events: vec![egui::Event::WindowFocused(false)],
                ..Default::default()
            },
            false,
        );
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![egui::Event::WindowFocused(true), key(Key::A, true, true)],
                ..Default::default()
            },
            false,
        );
        assert!(!app.input.active());
        assert_eq!(receiver.try_iter().count(), 2);
        assert_eq!(app.evidence.lock().unwrap().note_ons, 1);
    }
    #[test]
    fn each_key_edge_in_one_os_batch_reaches_the_shared_model_in_order() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![key(Key::W, true, false), key(Key::W, false, false)],
                ..Default::default()
            },
            false,
        );
        assert!(matches!(receiver.try_recv(), Ok(Command::On(61))));
        assert!(matches!(receiver.try_recv(), Ok(Command::Off(61))));
        assert!(!app.input.active());
        assert!(receiver.try_recv().is_err());
    }
    #[test]
    fn raw_os_repeats_match_egui_and_missed_off_window_keyup_does_not_block_new_press() {
        fn platform_frame(
            app: &mut App,
            ctx: &egui::Context,
            mut raw: egui::RawInput,
        ) -> Vec<(Key, bool)> {
            app.retain_input(ctx, &mut raw);
            let mut normalized = Vec::new();
            ctx.run_ui(raw, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(600.0, 100.0), egui::Sense::hover());
                app.input
                    .layout(f64::from(ui.ctx().content_rect().width()), rect);
                app.apply_pending_input(ui.ctx());
                normalized = ui.input(|input| {
                    input
                        .events
                        .iter()
                        .filter_map(|event| match event {
                            egui::Event::Key {
                                key,
                                pressed: true,
                                repeat,
                                ..
                            } => Some((*key, *repeat)),
                            _ => None,
                        })
                        .collect()
                });
            })
            .drop_without_applying_deltas();
            normalized
        }
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        let ctx = egui::Context::default();
        // eframe's raw hook runs before egui computes repeat. Both raw batches
        // therefore contain false, even for the same held Z.
        for expected_repeat in [false, true] {
            assert_eq!(
                platform_frame(
                    &mut app,
                    &ctx,
                    egui::RawInput {
                        focused: true,
                        events: vec![key(Key::Z, true, false)],
                        ..Default::default()
                    }
                ),
                vec![(Key::Z, expected_repeat)]
            );
        }
        platform_frame(
            &mut app,
            &ctx,
            egui::RawInput {
                focused: true,
                events: vec![key(Key::A, true, false)],
                ..Default::default()
            },
        );
        assert!(
            matches!(receiver.try_recv(), Ok(Command::On(48))),
            "Z shifts once, not on every raw repeat"
        );
        platform_frame(
            &mut app,
            &ctx,
            egui::RawInput {
                focused: false,
                events: vec![egui::Event::WindowFocused(false)],
                ..Default::default()
            },
        );
        assert!(matches!(receiver.try_recv(), Ok(Command::ReleasePlayer)));
        // The user releases A outside this window. There is deliberately no
        // key-up event here. Both egui and the adapter accept the next press.
        assert_eq!(
            platform_frame(
                &mut app,
                &ctx,
                egui::RawInput {
                    focused: true,
                    events: vec![egui::Event::WindowFocused(true), key(Key::A, true, false)],
                    ..Default::default()
                }
            ),
            vec![(Key::A, false)]
        );
        assert!(
            matches!(receiver.try_recv(), Ok(Command::On(48))),
            "first genuine press after focus recovery is never swallowed"
        );
        platform_frame(
            &mut app,
            &ctx,
            egui::RawInput {
                focused: true,
                events: vec![key(Key::A, false, false)],
                ..Default::default()
            },
        );
        assert!(matches!(receiver.try_recv(), Ok(Command::Off(48))));
        assert!(!app.input.active());
    }
    #[test]
    fn disabled_input_and_close_do_not_defer_or_resurrect_keyboard_notes() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        let mut raw = egui::RawInput {
            focused: true,
            events: vec![key(Key::A, true, false)],
            ..Default::default()
        };
        app.apply_input(&raw, false);
        assert!(receiver.try_recv().is_err());
        app.input_enabled = true;
        raw.events = vec![key(Key::A, true, true)];
        app.apply_input(&raw, false);
        assert!(receiver.try_recv().is_err());
        raw.events = vec![key(Key::A, false, false), key(Key::A, true, false)];
        app.apply_input(&raw, false);
        assert!(matches!(receiver.try_recv(), Ok(Command::On(60))));
        app.begin_close();
        raw.events = vec![key(Key::A, false, false), key(Key::W, true, false)];
        app.apply_input(&raw, false);
        assert!(!app.input.active());
        assert!(
            receiver.try_recv().is_err(),
            "close uses the independent emergency lane, not late note commands"
        );
        assert_eq!(app.evidence.lock().unwrap().close_requests, 1);
    }
    #[test]
    fn blur_clears_both_input_owners_and_escape_only_requests_widget_focus_release() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.set_pointer(0, true);
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![key(Key::A, true, false)],
                ..Default::default()
            },
            false,
        );
        assert!(matches!(
            receiver.try_recv(),
            Ok(Command::NormalizedOn { midi: 60, .. })
        ));
        assert!(receiver.try_recv().is_err());
        app.apply_input(
            &egui::RawInput {
                focused: false,
                ..Default::default()
            },
            false,
        );
        assert!(matches!(receiver.try_recv(), Ok(Command::ReleasePlayer)));
        app.set_pointer(0, false);
        assert!(app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![key(Key::Escape, true, false)],
                ..Default::default()
            },
            true
        ));
        assert!(!app.input.active());
        assert_eq!(app.phase, WindowPhase::Running);
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.evidence.lock().unwrap().focus_releases, 1);
    }
    #[test]
    fn raw_pointer_glissando_runs_shared_policy_and_preserves_computer_overlap() {
        let (handle, receiver) = Handle::for_test(32);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.input.layout(
            600.0,
            Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(600.0, 100.0)),
        );
        let white = app.input.key_rect(60).unwrap();
        let start = egui::pos2(white.center().x, 80.0);
        let black = app.input.key_rect(61).unwrap().center();
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![
                    key(Key::A, true, false),
                    pointer(start, true),
                    key(Key::A, false, false),
                    egui::Event::PointerMoved(black),
                    egui::Event::PointerMoved(black),
                    pointer(black, false),
                ],
                ..Default::default()
            },
            false,
        );
        assert!(matches!(receiver.try_recv(), Ok(Command::On(60))));
        assert!(matches!(receiver.try_recv(), Ok(Command::Off(60))));
        match receiver.try_recv().unwrap() {
            Command::NormalizedOn { midi, velocity } => {
                assert_eq!(midi, 61);
                assert_eq!(velocity, note_core::pitch::note_velocity(0, 0.5));
            }
            other => panic!("unexpected pointer strike: {other:?}"),
        }
        assert!(matches!(receiver.try_recv(), Ok(Command::Off(61))));
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.input.captures(), 0);
        assert!(!app.input.active());
        app.input_enabled = false;
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![pointer(start, true)],
                ..Default::default()
            },
            false,
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.input.captures(), 0);
        app.input_enabled = true;
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![pointer(start, true)],
                ..Default::default()
            },
            false,
        );
        assert!(matches!(
            receiver.try_recv(),
            Ok(Command::NormalizedOn { midi: 60, .. })
        ));
        app.begin_close();
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![pointer(start, false), pointer(black, true)],
                ..Default::default()
            },
            false,
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.input.captures(), 0);
        assert!(!app.input.active());
    }
    #[test]
    fn resized_frame_allocates_geometry_before_ordered_octave_pointer_and_widget_effects() {
        let (handle, receiver) = Handle::for_test(32);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.input.layout(
            600.0,
            Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(600.0, 100.0)),
        );
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![key(Key::A, true, false)],
                ..Default::default()
            },
            false,
        );
        assert!(matches!(receiver.try_recv(), Ok(Command::On(60))));
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput {
            focused: true,
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(800.0, 200.0),
            )),
            events: vec![
                key(Key::Z, true, false),
                egui::Event::PointerButton {
                    pos: egui::pos2(200.0, 80.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        app.retain_input(&ctx, &mut raw);
        assert!(
            receiver.try_recv().is_err(),
            "input waits for actual resized allocation"
        );
        ctx.run_ui(raw, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(800.0, 100.0), egui::Sense::hover());
            app.input
                .layout(f64::from(ui.ctx().content_rect().width()), rect);
            assert!(app.apply_pending_input(ui.ctx()));
            assert!(
                !app.apply_pending_input(ui.ctx()),
                "a second layout pass cannot replay input"
            );
            assert!(app
                .input
                .key_rect(53)
                .unwrap()
                .contains(egui::pos2(200.0, 80.0)));
            // The previously held A keeps C4 while this same-batch pointer sees
            // F3 on the newly allocated two-octave, octave-shifted surface.
            assert!(matches!(
                receiver.try_recv(),
                Ok(Command::NormalizedOn { midi: 53, .. })
            ));
            app.apply_input(
                &egui::RawInput {
                    focused: true,
                    events: vec![key(Key::A, false, false)],
                    ..Default::default()
                },
                false,
            );
            assert!(matches!(receiver.try_recv(), Ok(Command::Off(60))));
            app.apply_widget_actions(false, true);
            assert!(matches!(receiver.try_recv(), Ok(Command::Stop)));
        })
        .drop_without_applying_deltas();
        assert!(receiver.try_recv().is_err());
        assert_eq!(app.input.captures(), 0);
    }
    #[test]
    fn hidden_logic_only_input_releases_without_paint_or_replaying_old_contacts() {
        let (handle, receiver) = Handle::for_test(32);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.input_enabled = true;
        app.apply_input(
            &egui::RawInput {
                focused: true,
                events: vec![key(Key::A, true, false)],
                ..Default::default()
            },
            false,
        );
        app.set_pointer(1, true);
        assert!(matches!(receiver.try_recv(), Ok(Command::On(60))));
        assert!(matches!(
            receiver.try_recv(),
            Ok(Command::NormalizedOn { midi: 62, .. })
        ));
        let ctx = egui::Context::default();
        let mut hidden = egui::RawInput {
            focused: false,
            events: vec![
                key(Key::A, false, false),
                key(Key::W, true, false),
                egui::Event::PointerGone,
            ],
            ..Default::default()
        };
        hidden
            .viewports
            .get_mut(&hidden.viewport_id)
            .unwrap()
            .minimized = Some(true);
        app.retain_input(&ctx, &mut hidden);
        assert!(matches!(receiver.try_recv(), Ok(Command::ReleasePlayer)));
        assert!(receiver.try_recv().is_err());
        assert!(!app.input.active());
        assert_eq!(app.input.captures(), 0);
        assert!(app.pending_input.is_none());
        assert!(hidden.events.is_empty());
        app.retain_input(&ctx, &mut hidden);
        assert!(
            receiver.try_recv().is_err(),
            "repeated hidden ticks do not flood release commands"
        );
        let mut visible = egui::RawInput {
            focused: true,
            events: vec![key(Key::W, true, false)],
            ..Default::default()
        };
        app.retain_input(&ctx, &mut visible);
        ctx.run_ui(visible, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(800.0, 100.0), egui::Sense::hover());
            app.input.layout(800.0, rect);
            app.apply_pending_input(ui.ctx());
        })
        .drop_without_applying_deltas();
        assert!(matches!(receiver.try_recv(), Ok(Command::On(61))));
        let mut pending = egui::RawInput {
            focused: true,
            events: vec![key(Key::S, true, false)],
            ..Default::default()
        };
        app.retain_input(&ctx, &mut pending);
        app.begin_close();
        assert!(app.pending_input.is_none());
        assert!(!app.apply_pending_input(&ctx));
        assert!(receiver.try_recv().is_err());
        assert!(!app.input.active());
    }
    #[test]
    fn hidden_retained_focus_cannot_turn_ignored_presses_into_visible_repeats() {
        for (focused, focus_events) in [
            (true, vec![]),
            (false, vec![egui::Event::WindowFocused(true)]),
            (
                true,
                vec![
                    egui::Event::WindowFocused(false),
                    egui::Event::WindowFocused(true),
                ],
            ),
        ] {
            let (handle, receiver) = Handle::for_test(32);
            let mut app = App::with_handle(
                handle,
                None,
                false,
                Arc::new(Mutex::new(Evidence::default())),
            );
            app.input_enabled = true;
            app.apply_input(
                &egui::RawInput {
                    focused: true,
                    events: vec![key(Key::A, true, false)],
                    ..Default::default()
                },
                false,
            );
            assert!(matches!(receiver.try_recv(), Ok(Command::On(60))));
            let ctx = egui::Context::default();
            let mut hidden = egui::RawInput {
                focused,
                events: focus_events,
                ..Default::default()
            };
            hidden
                .events
                .extend([key(Key::W, true, false), egui::Event::PointerGone]);
            hidden
                .viewports
                .get_mut(&hidden.viewport_id)
                .unwrap()
                .occluded = Some(true);
            app.retain_input(&ctx, &mut hidden);
            assert!(matches!(receiver.try_recv(), Ok(Command::ReleasePlayer)));
            assert!(receiver.try_recv().is_err());
            assert!(app.physical_down.is_empty());
            assert!(!app.input.active());
            assert!(hidden
                .events
                .iter()
                .all(|event| matches!(event, egui::Event::WindowFocused(_))));
            // eframe carries the unconsumed focus notifications into the next
            // real pass, but the ignored hidden W down must never be replayed.
            let mut visible = hidden;
            visible.focused = true;
            let viewport = visible.viewports.get_mut(&visible.viewport_id).unwrap();
            viewport.occluded = Some(false);
            viewport.minimized = Some(false);
            visible.events.push(key(Key::W, true, false));
            app.retain_input(&ctx, &mut visible);
            ctx.run_ui(visible, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(800.0, 100.0), egui::Sense::hover());
                app.input.layout(800.0, rect);
                app.apply_pending_input(ui.ctx());
            })
            .drop_without_applying_deltas();
            // A retained blur can legitimately publish another idempotent
            // release boundary; it must not prevent the following new strike.
            let commands = receiver.try_iter().collect::<Vec<_>>();
            assert_eq!(
                commands
                    .iter()
                    .filter(|c| matches!(c, Command::On(61)))
                    .count(),
                1
            );
            assert!(commands
                .iter()
                .all(|c| matches!(c, Command::On(61) | Command::ReleasePlayer)));
        }
    }
}

/// The audition score's state, as the preview shows it.
fn score_state(audio: &note_native_audio::control::Snapshot) -> &'static str {
    if audio.stopped {
        return "stopped";
    }
    match audio.state {
        note_core::demo::State::Idle => "idle",
        note_core::demo::State::Loading => "loading",
        note_core::demo::State::Playing => "playing",
        note_core::demo::State::Finished => "finished",
    }
}

#[cfg(test)]
mod continuous_tests {
    use super::*;
    #[test]
    fn score_stop_keeps_keyboard_owner_and_admission_live() {
        let (handle, receiver) = Handle::for_test(16);
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.interactive = true;
        app.input_enabled = true;
        let input = |key, pressed| egui::RawInput {
            focused: true,
            events: vec![egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        app.apply_input(&input(Key::A, true), false);
        assert!(matches!(receiver.try_recv().unwrap(), Command::On(60)));
        assert!(app.input.active());
        app.apply_widget_actions(false, true);
        assert!(matches!(receiver.try_recv().unwrap(), Command::Stop));
        assert_eq!(app.phase, WindowPhase::Running);
        assert!(app.input_enabled);
        assert!(app.input.active());
        app.apply_input(&input(Key::A, false), false);
        assert!(matches!(receiver.try_recv().unwrap(), Command::Off(60)));
        assert!(!app.input.active());
        app.apply_input(&input(Key::D, true), false);
        assert!(matches!(receiver.try_recv().unwrap(), Command::On(64)));
        assert!(app.evidence.lock().unwrap().player_after_stop);
    }
}
