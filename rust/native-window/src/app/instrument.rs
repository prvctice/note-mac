//! Native presentation of NOTE's existing casing, scene opening, rail and keys.
//! Music, note ownership and keyboard geometry remain shared systems.
mod display_view;
mod mixer_view;
mod sound_view;
mod tracks;
use super::*;
use crate::session::Status;
use egui::{Align2, FontId, Pos2, Stroke};
use note_core::{looper as loop_model, timeline_view::TimelineViewport};
/// The track lanes this diagnostic window shows: the first two of the
/// engine's (as the web interface's `SHOWN_TRACKS`), whatever a song uses.
const SHOWN_TRACKS: usize = 2;
const _: () = assert!(SHOWN_TRACKS <= note_core::config::TRACK_COUNT);
use note_native_audio::control::{
    Host, Instrument, OrganSettings, SoundSettings, AVAILABLE_INSTRUMENTS,
};
use std::sync::OnceLock;

const CASING: Color32 = Color32::from_rgb(13, 13, 12);
const TEXT: Color32 = Color32::from_rgb(242, 239, 232);
const MUTED: Color32 = Color32::from_rgb(189, 186, 179);
const SOUND: Color32 = Color32::from_rgb(168, 211, 220);
const TIME: Color32 = Color32::from_rgb(231, 165, 199);
const PAPER: Color32 = Color32::from_rgb(235, 231, 224);

/// The one panel over the scene: at most one draws at a time, so opening one
/// closes the others (native-window-dsp #12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    None,
    Sound,
    /// Key and tempo (Play).
    Tempo,
    Mixer,
}
impl Panel {
    /// Its door pressed: open it, or close it when it is the one open.
    fn toggle(self, panel: Panel) -> Panel {
        if self == panel {
            Panel::None
        } else {
            panel
        }
    }
}
pub(super) struct InstrumentView {
    panel: Panel,
    mixer_view: mixer_view::MixerView,
    sound_view: sound_view::SoundView,
    sound_opener: Option<egui::Id>,
    keys_visible: bool,
    sound: SoundSettings,
    organ: OrganSettings,
    last_instrument: Option<Instrument>,
    last_settings_restore: Option<u64>,
    tracks_open: bool,
    viewport: TimelineViewport,
    note_editor: note_core::timeline_notes::NoteEditor,
    edit_plot: Option<Rect>,
    note_command: Option<tracks::PendingCommand>,
    note_message: Option<(String, f64)>,
    export_job: Option<crate::export::Job>,
    export_message: Option<String>,
    pitch_cache: [tracks::PitchCache; SHOWN_TRACKS],
}
impl Default for InstrumentView {
    fn default() -> Self {
        Self {
            panel: Panel::None,
            mixer_view: Default::default(),
            sound_view: Default::default(),
            sound_opener: None,
            keys_visible: true,
            sound: SoundSettings::default(),
            organ: OrganSettings::default(),
            last_instrument: None,
            last_settings_restore: None,
            tracks_open: false,
            viewport: TimelineViewport::new(SHOWN_TRACKS, true, 0.5).expect("the native track lanes"),
            note_editor: Default::default(),
            edit_plot: None,
            note_command: None,
            note_message: None,
            export_job: None,
            export_message: None,
            pitch_cache: std::array::from_fn(|_| tracks::PitchCache::default()),
        }
    }
}
impl InstrumentView {
    pub(super) fn reverb_value_rect(&self) -> Option<Rect> {
        self.sound_view.reverb_value_rect()
    }
    pub(super) fn notes_dragging(&self) -> bool {
        self.note_editor.interacting() || self.note_command.is_some()
    }
    pub(super) fn sound_open(&self) -> bool {
        self.panel == Panel::Sound
    }
    pub(super) fn play_open(&self) -> bool {
        self.panel == Panel::Tempo
    }
    pub(super) fn mixer_open(&self) -> bool {
        self.panel == Panel::Mixer
    }
    /// Close `panel` if it is the one open.
    pub(super) fn close(&mut self, panel: Panel) {
        if self.panel == panel {
            self.panel = Panel::None;
        }
    }
    pub(super) fn configure_qa(&mut self, qa: Option<Qa>) {
        self.panel = if qa == Some(Qa::Interactive) {
            Panel::Tempo
        } else {
            Panel::None
        };
        self.tracks_open = matches!(
            qa,
            Some(
                Qa::Tracks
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
            )
        );
    }
}

pub(super) fn configure_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(egui::Visuals::dark());
    ctx.global_style_mut(|s| {
        s.visuals.panel_fill = CASING;
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.selection.bg_fill = ACCENT;
        s.visuals.selection.stroke = Stroke::new(1.0, CASING);
        s.spacing.button_padding = egui::vec2(12.0, 12.0);
    });
    // Use the original CSS family and its 300/400/500 faces from the host OS.
    // System fonts are read locally and never copied into the app bundle.
    let mut fonts = egui::FontDefinitions::default();
    #[cfg(target_os = "macos")]
    {
        for (name, path, index) in [
            ("note-text", "/System/Library/Fonts/HelveticaNeue.ttc", 0),
            ("note-light", "/System/Library/Fonts/HelveticaNeue.ttc", 7),
            ("note-medium", "/System/Library/Fonts/HelveticaNeue.ttc", 10),
            ("note-symbols", "/System/Library/Fonts/Apple Symbols.ttf", 0),
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                let mut data = egui::FontData::from_owned(bytes);
                data.index = index;
                fonts.font_data.insert(name.into(), data.into());
                let family = fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default();
                if name == "note-text" {
                    family.insert(0, name.into());
                } else if name == "note-symbols" {
                    family.push(name.into());
                }
            }
        }
    }
    for name in ["note-light", "note-medium"] {
        let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
        if fonts.font_data.contains_key(name) {
            family.insert(0, name.into());
        }
        fonts
            .families
            .insert(egui::FontFamily::Name(name.into()), family);
    }
    ctx.set_fonts(fonts);
}

fn bitmaps() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/display-bitmaps.json"))
            .expect("bundled NOTE bitmap data")
    })
}
fn control(ui: &mut egui::Ui, rect: Rect, name: &str, enabled: bool) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.interact(
                rect,
                egui::Id::unique(("note-native-door", name)),
                egui::Sense::click(),
            )
        })
        .inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            3.0,
            Stroke::new(1.0, TEXT),
            egui::StrokeKind::Inside,
        );
    }
    response
}
fn cap(
    ui: &mut egui::Ui,
    rect: Rect,
    name: &str,
    symbol: &str,
    enabled: bool,
    active: bool,
) -> bool {
    let response = control(ui, rect, name, enabled);
    let p = ui.painter();
    p.rect_filled(
        rect.shrink(4.0),
        5.0,
        if active {
            Color32::from_rgb(47, 58, 59)
        } else {
            Color32::from_rgb(25, 25, 23)
        },
    );
    let (group, key) = match symbol {
        "☷" => ("icons", "mixer"),
        "≡" => ("icons", "tracks"),
        "▥" => ("icons", "library"),
        "▤" => ("icons", "keys"),
        "●" => ("transport", "rec"),
        "○" => ("transport", "recRing"),
        "▶" => ("transport", "play"),
        "■" => ("transport", "stop"),
        "↻" => ("transport", "loop"),
        _ => ("", ""),
    };
    if let Some(points) = bitmaps()[group][key]["dots"].as_array() {
        let glyph = &bitmaps()[group][key];
        let pitch = 2.5_f32.min(26.0 / glyph["w"].as_f64().unwrap_or(11.0) as f32);
        let at = rect.center()
            - egui::vec2(
                (glyph["w"].as_f64().unwrap_or(11.0) as f32 - 1.0) * pitch,
                (glyph["h"].as_f64().unwrap_or(10.0) as f32 - 1.0) * pitch,
            ) / 2.0;
        let color = if enabled {
            TEXT
        } else {
            Color32::from_rgb(94, 92, 88)
        };
        for pair in points.as_chunks::<2>().0 {
            p.circle_filled(
                at + egui::vec2(
                    pair[0].as_f64().unwrap_or(0.0) as f32 * pitch,
                    pair[1].as_f64().unwrap_or(0.0) as f32 * pitch,
                ),
                pitch * 0.34,
                color,
            );
        }
    } else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            symbol,
            FontId::proportional(23.0),
            if enabled {
                TEXT
            } else {
                Color32::from_rgb(94, 92, 88)
            },
        );
    }
    if response.has_focus() {
        p.rect_stroke(
            rect.shrink(1.0),
            3.0,
            Stroke::new(1.0, TEXT),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_text(name).clicked()
}

impl App {
    pub(super) fn instrument_ui(&mut self, root: &mut egui::Ui, status: &Status, enabled: bool) {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(CASING)).show(root, |ui| {
            let bounds = ui.max_rect();
            self.instrument_rects=[None;AVAILABLE_INSTRUMENTS.len()];
            self.instrument_visible=[false;AVAILABLE_INSTRUMENTS.len()];
            self.attack_rect=None;
            self.release_rect=None;
            self.organ_rects=[None;10];
            self.sound_viewport=None;
            if let Some(audio)=&status.audio {
                if self.instrument.last_instrument!=Some(audio.instrument)||self.instrument.last_settings_restore!=audio.settings_restored_at{
                    self.instrument.sound=audio.sound;
                    self.instrument.organ=audio.organ.clone();
                    self.instrument.last_instrument=Some(audio.instrument);
                    self.instrument.last_settings_restore=audio.settings_restored_at;
                }
            }
            let key_height = if self.instrument.keys_visible { (bounds.height() * 0.14).clamp(96.0, 140.0) } else { 0.0 };
            let rail_height = if bounds.width() <= 700.0 {100.0} else if bounds.width() <= 960.0 { 112.0 } else { 64.0 };
            let tracks_height = if self.instrument.tracks_open {
                let desired=(bounds.height()*0.36).clamp(276.0,340.0);
                // Keep two full selector rows reachable when Sound is open on
                // a short desktop. Tracks retains both lanes and its controls.
                if self.instrument.sound_open()||self.instrument.mixer_open(){desired.min((bounds.height()-key_height-rail_height-14.0-200.0).max(148.0))}else{desired}
            }else{0.0};
            let scene = Rect::from_min_max(bounds.min + egui::vec2(14.0, 14.0), egui::pos2(bounds.right() - 14.0, bounds.bottom() - key_height - tracks_height - rail_height));
            let rail = Rect::from_min_size(egui::pos2(bounds.left() + 14.0, scene.bottom()), egui::vec2(bounds.width() - 40.0, rail_height));
            let keyboard = Rect::from_min_max(egui::pos2(bounds.left() + 28.0, bounds.bottom() - key_height), egui::pos2(bounds.right() - 28.0, bounds.bottom()));
            let loop_view = status.audio.as_ref().and_then(|audio|audio.looper.as_ref());
            if let Some(audio)=&status.audio{
                let observed=json!({"selected":audio.instrument.id(),"tracks":loop_view.map(|view|view.instruments.iter().map(|kind|kind.map(Instrument::id)).collect::<Vec<_>>())});
                let mut evidence=self.evidence.lock().unwrap();
                if evidence.instrument_states.len()<32&&evidence.instrument_states.last()!=Some(&observed){evidence.instrument_states.push(observed);}
            }
            if let Some(view) = loop_view {
                let observed = json!({"mode":view.state.state,"layers":view.state.layers,"notes":view.notes.len()+view.pass.len(),"armed":view.state.armed,"muted":view.state.tracks.iter().map(|t|t.muted).collect::<Vec<_>>(),"soloed":view.state.tracks.iter().map(|t|t.soloed).collect::<Vec<_>>(),"waiting":view.state.waiting,"quantize":view.quantize,"timing":&*view.notes});
                let mut evidence = self.evidence.lock().unwrap();
                if evidence.loop_states.len()<64 && evidence.loop_states.last()!=Some(&observed) { evidence.loop_states.push(observed); }
            }
            self.input.layout(f64::from(bounds.width()), keyboard);
            self.apply_pending_input(ui.ctx());
            ui.painter().rect_filled(scene, 28.0, PAPER);
            let p = ui.painter();
            if status.audio.as_ref().is_none_or(|a| a.held == 0) && !self.instrument.sound_open() && !self.instrument.play_open() && !self.instrument.mixer_open() {
                p.text(scene.right_bottom()-egui::vec2(20.0,34.0), Align2::RIGHT_CENTER, "Play A–K or touch the keys", FontId::proportional(16.0), Color32::from_rgb(68, 67, 62));
            }
            let sound_rect = Rect::from_min_size(scene.right_bottom() - egui::vec2(108.0, 50.0), egui::vec2(96.0, 44.0));
            let sound_label = if status.monitor_enabled { "Sound on" } else { "Sound off" };
            let sound = ui.add_enabled_ui(enabled && !status.monitor_locked, |ui| ui.put(sound_rect, egui::Button::new(egui::RichText::new(sound_label).color(Color32::from_rgb(68, 67, 62))).frame(false))).inner;
            if sound.clicked() { self.handle.send(Command::SetMonitor(!status.monitor_enabled)); }
            if status.monitor_locked { sound.on_hover_text("Device output is locked off for this verification run."); }

            use note_core::display::Part;
            let display_height=if bounds.width()<=700.0{44.0}else{52.0};
            let display_y=rail.top()+if rail_height>64.0{0.0}else{6.0};
            let tools_y=if rail_height>64.0{rail.bottom()-48.0}else{rail.top()+10.0};
            let tools_x=rail.right()-176.0;
            let available=if rail_height>64.0{rail.width()}else{rail.width()-190.0};
            let display_width=display_view::fitted_width(available.into(),display_height,ui.ctx().pixels_per_point().into(),rail_height<=64.0);
            let display_rect=Rect::from_min_size(egui::pos2(rail.left(),display_y),egui::vec2(display_width as f32,display_height as f32));
            let selected=status.audio.as_ref().map_or(Instrument::Glass,|a|a.instrument);
            let seconds=loop_view.map_or(0.0,|view|view.position*60.0/view.tempo);
            let recording=loop_view.is_some_and(|s|s.state.phase.in_pass());
            let running=loop_view.is_some_and(|s|matches!(s.state.state,loop_model::Mode::Playing|loop_model::Mode::Overdubbing));
            let repeating=loop_view.is_some_and(|s|s.state.r#loop);
            let note=status.session.as_ref().map_or("",|s|s.readout.note.as_str());
            let key=status.session.as_ref().map_or("Chromatic",|s|s.readout.key.as_str());
            let click=status.audio.as_ref().map(|a|a.click);
            let reduced_motion=crate::platform::reduced_motion();
            let display=display_view::paint(ui,display_rect,&display_view::Values{
                scene:"Paper",sound:Host::instrument_name(selected),seconds,bpm:loop_view.map_or(100.0,|s|s.tempo),note,key,
                click:click.is_some_and(|s|s.enabled),click_beat:click.and_then(|s|s.beat),recording,playing:running,can_play:loop_view.is_some_and(|s|s.state.layers>0),repeating,
                beat:loop_view.map_or(0.0,|s|s.position),length:loop_view.map_or(0.0,|s|s.state.beats),
                open:if self.instrument.sound_open(){Some(Part::Sound)}else if self.instrument.play_open(){Some(Part::Tempo)}else{None},reduced:reduced_motion,
            });
            let zone=|id| display_view::box_rect(display_rect.min,display.zones[&id]);
            // Original transparent doors: each is precisely the area reported by
            // the shared Display. Unimplemented scenes remain labelled honestly.
            if display.zones.contains_key(&Part::About){control(ui,zone(Part::About),"About NOTE — native integration pending",false);}
            if display.zones.contains_key(&Part::Scene){control(ui,zone(Part::Scene),"Paper response: native Ink scene integration is in progress",false);}
            let mut fallback_x=if rail_height>64.0{rail.left()}else{display_rect.right()+14.0};
            let sound_response=if display.zones.contains_key(&Part::Sound){
                control(ui,zone(Part::Sound),"Sound settings",enabled)
            }else{
                let rect=Rect::from_min_size(egui::pos2(fallback_x,tools_y),egui::vec2(44.0,44.0));fallback_x+=44.0;
                display_view::icon(ui,rect,"Sound settings","sound",enabled,self.instrument.sound_open(),display.pitch)
            };
            self.sound_panel_rect=Some(sound_response.rect);self.instrument.sound_opener=Some(sound_response.id);
            if sound_response.clicked(){self.instrument.panel=self.instrument.panel.toggle(Panel::Sound);}
            let tempo_response=if display.zones.contains_key(&Part::Tempo){
                control(ui,zone(Part::Tempo),"Key and tempo",enabled)
            }else{
                let rect=Rect::from_min_size(egui::pos2(fallback_x,tools_y),egui::vec2(44.0,44.0));fallback_x+=44.0;
                display_view::icon(ui,rect,"Key and tempo","tempo",enabled,self.instrument.play_open(),display.pitch)
            };
            self.play_panel_rect=Some(tempo_response.rect);
            if tempo_response.clicked(){self.instrument.panel=self.instrument.panel.toggle(Panel::Tempo);}
            let click_response=if display.zones.contains_key(&Part::Click){
                control(ui,zone(Part::Click),"Metronome",enabled)
            }else{
                let rect=Rect::from_min_size(egui::pos2(fallback_x,tools_y),egui::vec2(44.0,44.0));
                display_view::icon(ui,rect,"Metronome","click",enabled,click.is_some_and(|s|s.enabled),display.pitch)
            };
            let click_rect=click_response.rect;
            if click_response.clicked(){self.handle.send(Command::ClickTap);}
            let record=zone(Part::Rec);let play=zone(Part::Play);let repeat=zone(Part::Loop);
            if control(ui,record,if recording{"Finish recording loop"}else{"Record loop"},enabled).clicked(){self.loop_action(loop_model::Command::Record);}
            if control(ui,play,if running{"Stop loop"}else{"Play loop"},enabled&&loop_view.is_some_and(|s|s.state.layers>0)).clicked(){self.loop_action(if running{loop_model::Command::Stop(String::new())}else{loop_model::Command::Play});}
            if control(ui,repeat,"Repeat loop",enabled).clicked(){self.loop_action(loop_model::Command::SetLoop(!repeating));}
            self.record_rect=Some(record);self.loop_play_rect=Some(play);self.repeat_rect=Some(repeat);
            for (i,name,key) in [(0,"Mixer","mixer"),(1,"Tracks","tracks"),(2,"Library — native integration pending","library")]{
                let rect=Rect::from_min_size(egui::pos2(tools_x+i as f32*44.0,tools_y),egui::vec2(44.0,44.0));
                let active=if i==0{self.instrument.mixer_open()}else{i==1&&self.instrument.tracks_open};
                if display_view::icon(ui,rect,name,key,enabled&&i!=2,active,display.pitch).clicked(){
                    if i==0{self.instrument.panel=self.instrument.panel.toggle(Panel::Mixer);}else{self.instrument.tracks_open= !self.instrument.tracks_open;}
                }
            }
            let toggle=Rect::from_min_size(egui::pos2(rail.right()-44.0,tools_y),egui::vec2(44.0,44.0));
            if display_view::icon(ui,toggle,if self.instrument.keys_visible{"Hide keys"}else{"Show keys"},"keys",true,self.instrument.keys_visible,display.pitch).clicked(){
                self.instrument.keys_visible= !self.instrument.keys_visible;
                if !self.instrument.keys_visible{let released=self.release_player();self.input.reset(released);}
            }
            if self.instrument.keys_visible { self.instrument_keys(ui, bounds, keyboard, status, enabled); }
            if !self.instrument.tracks_open { self.instrument.note_editor.cancel(); }
            if self.instrument.tracks_open {
                let band=Rect::from_min_max(egui::pos2(bounds.left()+14.0,rail.bottom()),egui::pos2(bounds.right()-14.0,keyboard.top()));
                self.instrument_tracks(ui,band,loop_view,enabled,&status.storage,status.audio.as_ref());
            }
            if self.instrument.sound_open() || self.instrument.play_open() { self.instrument_panel(ui, scene, status, enabled); }
            if self.instrument.mixer_open() && self.instrument.mixer_view.panel(ui,scene,status,&self.handle,enabled) { self.instrument.close(Panel::Mixer); }
            let meter_visible=self.instrument.mixer_open() && !self.phase.closing() && !ui.input(|i| i.viewport().minimized.unwrap_or(false)) && !reduced_motion;
            self.instrument.mixer_view.follow(meter_visible,&self.handle);
            if let Some(error) = &status.error { ui.painter().text(scene.center(), Align2::CENTER_CENTER, error, FontId::proportional(16.0), Color32::from_rgb(143, 30, 22)); }
            if self.phase.closing() {
                let message = if status.storage.pending { "Saving loop before closing…" } else { "Finishing voices and closing device…" };
                ui.painter().text(scene.center(), Align2::CENTER_CENTER, message, FontId::proportional(16.0), Color32::from_rgb(68, 67, 62));
            } else if let Some(error) = &status.storage.error {
                let warning = Rect::from_min_size(scene.left_bottom() + egui::vec2(20.0,-48.0),egui::vec2(190.0,44.0));
                ui.put(warning,egui::Label::new(egui::RichText::new("Loop not saved").color(Color32::from_rgb(143,30,22)))).on_hover_text(error);
            }
            let rect = |r: Rect| json!({"x":r.min.x,"y":r.min.y,"width":r.width(),"height":r.height()});
            self.evidence.lock().unwrap().layout = json!({"presentation":"note-instrument","displaySource":"original-note-display","display":display,"displayRect":rect(display_rect),"metronome":rect(click_rect),"scene":rect(scene),"rail":rect(rail),"record":rect(record),"loopPlay":rect(play),"repeat":rect(repeat),"keysVisible":self.instrument.keys_visible,"tracksOpen":self.instrument.tracks_open,"mixerOpen":self.instrument.mixer_open(),"reducedMotion":reduced_motion,"mixerToggle":rect(Rect::from_min_size(egui::pos2(tools_x,tools_y),egui::vec2(44.0,44.0))),"mixer":self.instrument.mixer_view.layout(),"soundOpen":self.instrument.sound_open(),"soundPanel":self.instrument.sound_view.layout(),"soundAttack":self.attack_rect.map(rect),"soundRelease":self.release_rect.map(rect),"organControls":self.organ_rects.map(|r|r.map(rect)),"organSettings":status.audio.as_ref().map(|a|json!({"registration":a.organ.registration,"chorus":a.organ.chorus,"rotary":a.organ.rotary})),"instrumentSelectors":self.instrument_rects.map(|r|r.map(rect)),"instrumentSelectorsVisible":self.instrument_visible,"keyboard":self.input.surface_keys().iter().map(|k|json!({"midi":k.midi,"kind":format!("{:?}",k.kind),"rect":rect(k.rect)})).collect::<Vec<_>>()});
        });
        if self.phase.closing() && status.storage.needs_decision {
            self.save_error_dialog(root.ctx(), &status.storage);
        }
    }
    fn save_error_dialog(&self, ctx: &egui::Context, storage: &crate::persistence::StorageStatus) {
        egui::Modal::new(egui::Id::unique("native-save-error")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Your latest changes haven’t been saved");
            ui.label(storage.error.as_deref().unwrap_or("The save did not finish."));
            if !storage.can_retry {
                ui.label("The existing save is protected because it could not be opened. This session is still in memory.");
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if storage.can_retry && ui.add_sized([128.0,44.0],egui::Button::new("Retry save")).clicked() {
                    self.handle.send(Command::RetrySave);
                }
                if ui.add_sized([220.0,44.0],egui::Button::new("Close without saving")).clicked() {
                    self.handle.send(Command::DiscardSaving);
                }
            });
        });
    }
    fn instrument_keys(
        &mut self,
        ui: &mut egui::Ui,
        bounds: Rect,
        keyboard: Rect,
        status: &Status,
        enabled: bool,
    ) {
        ui.painter().rect_filled(
            Rect::from_min_max(
                egui::pos2(bounds.left(), keyboard.top()),
                bounds.right_bottom(),
            ),
            0.0,
            Color32::from_rgb(223, 221, 213),
        );
        for key in self.input.surface_keys() {
            let lit = status
                .audio
                .as_ref()
                .is_some_and(|a| a.lit_notes.contains(&f64::from(key.midi)));
            let black = key.kind == KeyKind::Black;
            let color = if lit {
                Color32::from_rgb(180, 219, 218)
            } else if black {
                Color32::from_rgb(85, 83, 78)
            } else {
                Color32::from_rgb(240, 238, 231)
            };
            let rect = key.rect.shrink2(egui::vec2(0.7, 0.0));
            ui.painter().add(
                egui::Shadow {
                    offset: if black { [0, 5] } else { [0, 6] },
                    blur: if black { 14 } else { 18 },
                    spread: 0,
                    color: if black {
                        Color32::from_black_alpha(128)
                    } else {
                        Color32::from_rgba_unmultiplied(20, 22, 30, 31)
                    },
                }
                .as_shape(rect, 5.0),
            );
            ui.painter().rect_filled(rect, 5.0, color);
            ui.painter().line_segment(
                [rect.left_bottom(), rect.right_bottom()],
                Stroke::new(1.0, Color32::from_black_alpha(32)),
            );
            if !black && key.midi % 12 == 0 {
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.bottom() - 12.0),
                    Align2::CENTER_BOTTOM,
                    note_core::music::note_name(key.midi.into()).unwrap_or_default(),
                    FontId::proportional(12.0),
                    Color32::from_rgb(60, 69, 65),
                );
            }
        }
        for (delta, x, symbol, name) in [
            (-1, bounds.left(), "‹", "Octave down"),
            (1, bounds.right() - 28.0, "›", "Octave up"),
        ] {
            let r = Rect::from_min_size(
                egui::pos2(x, keyboard.top()),
                egui::vec2(28.0, keyboard.height()),
            );
            let button = control(ui, r, name, enabled);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                symbol,
                FontId::proportional(20.0),
                Color32::from_rgb(80, 79, 73),
            );
            if button.clicked() {
                self.input.shift_octave(delta);
            }
        }
    }
    fn instrument_panel(&mut self, ui: &mut egui::Ui, scene: Rect, status: &Status, enabled: bool) {
        if self.instrument.sound_open() {
            let output = self.instrument.sound_view.panel(
                ui,
                scene,
                status,
                &mut self.instrument.sound,
                &mut self.instrument.organ,
                &self.handle,
                enabled,
            );
            self.instrument_rects = output.selectors;
            self.instrument_visible = output.visible;
            self.organ_rects = output.organ;
            self.sound_viewport = Some(output.viewport);
            self.attack_rect = self.instrument.sound_view.dials[0];
            self.release_rect = self.instrument.sound_view.dials[1];
            if output.closed {
                self.instrument.close(Panel::Sound);
                if output.return_focus {
                    if let Some(id) = self.instrument.sound_opener {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                }
            }
            return;
        }
        // Play retains its existing adapter until its original pages are ported.
        let height = (scene.height() - 24.0).min(460.0);
        let rect = Rect::from_min_size(
            egui::pos2(scene.left() + 12.0, scene.bottom() - height - 12.0),
            egui::vec2(scene.width().min(760.0) - 24.0, height),
        );
        egui::Area::new(egui::Id::unique("note-instrument-panel"))
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(CASING)
                    .corner_radius(28.0)
                    .inner_margin(24.0)
                    .show(ui, |ui| {
                        ui.set_width(rect.width() - 48.0);
                        egui::ScrollArea::vertical()
                            .max_height((height - 48.0).max(48.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Play").size(28.0));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add_sized(
                                                    [44.0, 44.0],
                                                    egui::Button::new("×").frame(false),
                                                )
                                                .on_hover_text("Back to playing")
                                                .clicked()
                                            {
                                                self.instrument.close(Panel::Tempo);
                                            }
                                        },
                                    );
                                });
                                ui.label(egui::RichText::new("Score").size(18.0));
                                ui.label(
                                    egui::RichText::new(
                                        "Play the loaded score alongside your loop.",
                                    )
                                    .color(MUTED),
                                );
                                let playing = status
                                    .audio
                                    .as_ref()
                                    .is_some_and(|a| a.state == note_core::demo::State::Playing);
                                let mut play = false;
                                let mut stop = false;
                                ui.horizontal(|ui| {
                                    let response = ui.add_enabled(
                                        enabled && !playing,
                                        egui::Button::new("Play score")
                                            .min_size(egui::vec2(120.0, 44.0)),
                                    );
                                    self.play_rect = Some(response.rect);
                                    play = response.clicked();
                                    let response = ui.add_enabled(
                                        enabled,
                                        egui::Button::new("Stop score")
                                            .min_size(egui::vec2(120.0, 44.0)),
                                    );
                                    self.stop_rect = Some(response.rect);
                                    stop = response.clicked();
                                });
                                self.apply_widget_actions(play, stop);
                                ui.add_space(18.0);
                                let mut tempo = status
                                    .audio
                                    .as_ref()
                                    .and_then(|a| a.looper.as_ref())
                                    .map_or(100.0, |l| l.tempo);
                                if ui
                                    .add_enabled(
                                        enabled,
                                        egui::Slider::new(&mut tempo, 40.0..=220.0)
                                            .text("Loop tempo")
                                            .suffix(" BPM"),
                                    )
                                    .changed()
                                {
                                    self.handle.send(Command::Tempo(tempo));
                                }
                                ui.label("Key selection is still being connected.");
                            });
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn organ_widgets_are_reachable_and_send_each_shared_setting_without_release_control() {
        for (width, height) in [(1280.0, 800.0), (740.0, 640.0)] {
            let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
            let mut host = Host::interactive(port, 48000, None).unwrap();
            host.select_instrument(Instrument::Organ).unwrap();
            let ctx = egui::Context::default();
            let (handle, receiver) = Handle::for_test(128);
            let evidence = Arc::new(Mutex::new(Evidence::default()));
            let mut app = App::with_handle(handle, Some(Qa::Organ), false, evidence);
            app.configure_desktop(&ctx, true, false);
            app.instrument.panel = Panel::Sound;
            let mut status = Status {
                audio: Some(host.snapshot()),
                ..Default::default()
            };
            let draw = |app: &mut App, status: &Status, events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(width, height),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| app.instrument_ui(ui, status, true),
                )
                .textures_delta
                .clear();
            };
            for _ in 0..4 {
                draw(&mut app, &status, vec![]);
            }
            assert!(app.attack_rect.is_none() && app.release_rect.is_none());
            assert!(app.instrument_visible.iter().any(|v| *v));
            for index in [1, 2, 3, 0, 5, 6, 4, 7, 9, 8] {
                for _ in 0..32 {
                    let target = app.organ_rects[index].unwrap();
                    let viewport = app.sound_viewport.unwrap();
                    assert!(target.height() >= 43.999);
                    if viewport.contains_rect(target) {
                        break;
                    }
                    let margin = ((viewport.height() - target.height()) / 2.0).clamp(0.0, 12.0);
                    let delta = if target.bottom() > viewport.bottom() {
                        viewport.bottom() - target.bottom() - margin
                    } else {
                        viewport.top() - target.top() + margin
                    };
                    draw(
                        &mut app,
                        &status,
                        vec![
                            egui::Event::PointerMoved(viewport.center()),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                phase: egui::TouchPhase::Move,
                                source: egui::MouseWheelSource::Wheel,
                                delta: egui::vec2(0.0, delta),
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                    for _ in 0..16 {
                        draw(&mut app, &status, vec![]);
                    }
                }
                for _ in 0..8 {
                    draw(&mut app, &status, vec![]);
                }
                let target = app.organ_rects[index].unwrap();
                assert!(
                    app.sound_viewport.unwrap().contains_rect(target),
                    "{width}x{height}, choice {index}: target {target:?}, viewport {:?}",
                    app.sound_viewport
                );
                let point = target.center();
                for pressed in [true, false] {
                    draw(
                        &mut app,
                        &status,
                        vec![
                            egui::Event::PointerMoved(point),
                            egui::Event::PointerButton {
                                pos: point,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                let sent = receiver
                    .try_iter()
                    .filter_map(|command| {
                        if let Command::SetOrgan(settings) = command {
                            Some(settings)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(sent.len(), 1, "choice {index}");
                let mut expected = host.snapshot().organ;
                if index < 4 {
                    expected.registration = note_core::music_settings::ORGAN_REGISTRATIONS[index]
                        .0
                        .into();
                } else if index < 7 {
                    expected.chorus = note_core::music_settings::ORGAN_CHORUSES[index - 4]
                        .0
                        .into();
                } else {
                    expected.rotary = note_core::music_settings::ORGAN_SPEEDS[index - 7].0.into();
                }
                assert_eq!(sent[0], expected);
                host.set_organ(sent[0].clone()).unwrap();
                status.audio = Some(host.snapshot());
            }
            host.select_instrument(Instrument::Ice).unwrap();
            status.audio = Some(host.snapshot());
            for _ in 0..4 {
                draw(&mut app, &status, vec![]);
            }
            assert!(app.organ_rects.iter().all(Option::is_none));
            assert!(app.attack_rect.is_none() && app.release_rect.is_some());
        }
    }

    #[test]
    fn release_widget_changes_the_same_settings_sent_to_the_audio_host() {
        for instrument in [Instrument::Ice, Instrument::Rhodes] {
            let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
            let mut host = Host::interactive(port, 48000, None).unwrap();
            host.select_instrument(instrument).unwrap();
            let ctx = egui::Context::default();
            let (handle, receiver) = Handle::for_test(128);
            let evidence = Arc::new(Mutex::new(Evidence::default()));
            let mut app = App::with_handle(
                handle,
                Some(if instrument == Instrument::Rhodes {
                    Qa::Rhodes
                } else {
                    Qa::Ice
                }),
                false,
                evidence,
            );
            app.configure_desktop(&ctx, true, false);
            app.instrument.panel = Panel::Sound;
            let status = Status {
                audio: Some(host.snapshot()),
                ..Default::default()
            };
            let original = host.snapshot().sound.release;
            let input = |events| egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                events,
                ..Default::default()
            };
            for _ in 0..2 {
                ctx.run_ui(input(vec![]), |ui| app.instrument_ui(ui, &status, true))
                    .textures_delta
                    .clear();
            }
            let target = app.release_rect.unwrap();
            assert!(target.height() >= 44.0);
            let point = target.center();
            for pressed in [true, false] {
                let point = if pressed {
                    point
                } else {
                    point - egui::vec2(0.0, 24.0)
                };
                ctx.run_ui(
                    input(vec![
                        egui::Event::PointerMoved(point),
                        egui::Event::PointerButton {
                            pos: point,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]),
                    |ui| app.instrument_ui(ui, &status, true),
                )
                .textures_delta
                .clear();
            }
            let settings = receiver
                .try_iter()
                .find_map(|command| {
                    if let Command::SetSound(settings) = command {
                        Some(settings)
                    } else {
                        None
                    }
                })
                .expect("Release knob drag sends the real sound command");
            assert!((settings.release - original).abs() > 0.01);
            assert_eq!(settings.brightness, host.snapshot().sound.brightness);
        }
    }

    #[test]
    fn sound_panel_matches_the_original_two_columns_and_clips_scroll_content_to_the_scene() {
        let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.select_instrument(Instrument::Waves).unwrap();
        for (width, height) in [(1280.0, 800.0), (740.0, 640.0)] {
            let ctx = egui::Context::default();
            let (handle, _receiver) = Handle::for_test(128);
            let evidence = Arc::new(Mutex::new(Evidence::default()));
            let mut app = App::with_handle(handle, Some(Qa::Waves), false, evidence.clone());
            app.configure_desktop(&ctx, true, false);
            app.instrument.panel = Panel::Sound;
            let status = Status {
                audio: Some(host.snapshot()),
                ..Default::default()
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))),
                    ..Default::default()
                },
                |ui| app.instrument_ui(ui, &status, true),
            );
            output.textures_delta.clear();
            let layout = evidence.lock().unwrap().layout.clone();
            let scene = &layout["scene"];
            assert!(
                layout["instrumentSelectorsVisible"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|visible| visible == true),
                "{width}x{height}: {layout}"
            );
            for target in layout["instrumentSelectors"].as_array().unwrap() {
                let x = target["x"].as_f64().unwrap();
                let y = target["y"].as_f64().unwrap();
                let w = target["width"].as_f64().unwrap();
                let h = target["height"].as_f64().unwrap();
                assert!(w >= 44.0 && h >= 44.0);
                assert!(
                    x >= scene["x"].as_f64().unwrap()
                        && x + w <= scene["x"].as_f64().unwrap() + scene["width"].as_f64().unwrap()
                );
                assert!(y.is_finite());
            }
            let panel = app.instrument.sound_view.panel_rect.unwrap();
            let scene = Rect::from_min_size(
                Pos2::new(
                    scene["x"].as_f64().unwrap() as f32,
                    scene["y"].as_f64().unwrap() as f32,
                ),
                egui::vec2(
                    scene["width"].as_f64().unwrap() as f32,
                    scene["height"].as_f64().unwrap() as f32,
                ),
            );
            assert!(scene.contains_rect(panel));
            assert!(app
                .attack_rect
                .is_some_and(|target| target.height() >= 44.0));
        }
    }

    #[test]
    fn native_tracks_keep_shared_lanes_and_controls_inside_their_band() {
        let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let host = note_native_audio::control::Host::interactive(port, 48000, None).unwrap();
        for (width, height) in [(1280.0, 800.0), (740.0, 640.0)] {
            let ctx = egui::Context::default();
            let (handle, _receiver) = Handle::for_test(128);
            let evidence = Arc::new(Mutex::new(Evidence::default()));
            let mut app = App::with_handle(handle, Some(Qa::Tracks), false, evidence.clone());
            app.configure_desktop(&ctx, true, false);
            let status = Status {
                audio: Some(host.snapshot()),
                ..Default::default()
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))),
                    ..Default::default()
                },
                |ui| app.instrument_ui(ui, &status, true),
            );
            output.textures_delta.clear();
            let evidence = evidence.lock().unwrap();
            assert_eq!(evidence.layout["tracksOpen"], true);
            let tracks = &evidence.tracks_layout;
            let band_bottom =
                tracks["band"]["y"].as_f64().unwrap() + tracks["band"]["height"].as_f64().unwrap();
            for button in tracks["arm"]
                .as_array()
                .unwrap()
                .iter()
                .chain(tracks["mute"].as_array().unwrap())
                .chain(tracks["solo"].as_array().unwrap())
                .chain(tracks["quantize"].as_array().unwrap())
            {
                assert!(
                    button["y"].as_f64().unwrap() + button["height"].as_f64().unwrap()
                        <= band_bottom
                );
            }
            assert!(
                app.instrument.viewport.lanes()[0].top < app.instrument.viewport.lanes()[1].top
            );
            assert_eq!(evidence.layout["keyboard"][0]["midi"], 48);
        }
    }

    #[test]
    fn quantize_menus_send_shared_track_commands_at_both_window_sizes() {
        fn rect(value: &Value) -> Rect {
            Rect::from_min_size(
                egui::pos2(
                    value["x"].as_f64().unwrap() as f32,
                    value["y"].as_f64().unwrap() as f32,
                ),
                egui::vec2(
                    value["width"].as_f64().unwrap() as f32,
                    value["height"].as_f64().unwrap() as f32,
                ),
            )
        }
        for (width, height) in [(1280.0, 800.0), (740.0, 640.0)] {
            for sound_open in [false, true] {
                let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
                let mut host = Host::interactive(port, 48000, None).unwrap();
                let document = note_core::loop_format::sanitize(&json!({
                    "version":2,"length":4,"quantize":[0,0],
                    "layers":[
                        {"track":0,"notes":[{"id":1,"midi":48,"velocity":0.7,"beat":0.1,"duration":0.4}]},
                        {"track":1,"notes":[{"id":2,"midi":50,"velocity":0.7,"beat":1.37,"duration":0.4}]}
                    ]
                }),2).unwrap();
                host.loop_command(loop_model::Command::Load(document.into(), String::new()))
                    .unwrap();
                for track in [0.0, 1.0] {
                    host.loop_command(loop_model::Command::Quantize(track, 0.25))
                        .unwrap();
                }
                let ctx = egui::Context::default();
                let (handle, receiver) = Handle::for_test(128);
                let evidence = Arc::new(Mutex::new(Evidence::default()));
                let mut app = App::with_handle(handle, Some(Qa::Quantize), false, evidence.clone());
                app.configure_desktop(&ctx, true, false);
                app.instrument.panel = if sound_open { Panel::Sound } else { Panel::None };
                let status = Status {
                    audio: Some(host.snapshot()),
                    ..Default::default()
                };
                let input = |events| egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))),
                    events,
                    ..Default::default()
                };
                let frame = |app: &mut App, events| {
                    ctx.run_ui(input(events), |ui| app.instrument_ui(ui, &status, true))
                        .textures_delta
                        .clear();
                };
                let click = |app: &mut App, target: Rect| {
                    for pressed in [true, false] {
                        frame(
                            app,
                            vec![
                                egui::Event::PointerMoved(target.center()),
                                egui::Event::PointerButton {
                                    pos: target.center(),
                                    button: egui::PointerButton::Primary,
                                    pressed,
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ],
                        );
                    }
                    // Popup placement is resolved after its first sizing frame.
                    frame(app, vec![]);
                };
                frame(&mut app, vec![]);
                for track in 0..2 {
                    let targets = evidence.lock().unwrap().tracks_layout.clone();
                    assert_eq!(targets["quantize"].as_array().unwrap().len(), 2);
                    let mut controls = Vec::new();
                    for key in ["arm", "mute", "solo", "quantize"] {
                        let target = rect(&targets[key][track]);
                        assert!(target.width() >= 44.0 && target.height() >= 44.0);
                        assert!(rect(&targets["band"]).contains_rect(target));
                        assert!(target.right() <= rect(&targets["plot"]).left());
                        assert!(controls
                            .iter()
                            .all(|other: &Rect| !other.intersects(target.shrink(0.1))));
                        controls.push(target);
                    }
                    let button = rect(&targets["quantize"][track]);
                    // Opening and dismissing a menu is not an edit.
                    click(&mut app, button);
                    frame(
                        &mut app,
                        vec![egui::Event::Key {
                            key: Key::Escape,
                            physical_key: Some(Key::Escape),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                    frame(
                        &mut app,
                        vec![egui::Event::Key {
                            key: Key::Escape,
                            physical_key: Some(Key::Escape),
                            pressed: false,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                    assert_eq!(receiver.try_iter().count(), 0);
                    for (index, grid) in note_core::loop_format::GRID.into_iter().enumerate() {
                        click(&mut app, button);
                        let item = rect(
                            &evidence.lock().unwrap().tracks_layout["quantizeItems"][track][index],
                        );
                        assert!(item.width() >= 44.0 && item.height() >= 44.0);
                        assert!(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))
                            .contains_rect(item));
                        click(&mut app, item);
                        let commands = receiver.try_iter().collect::<Vec<_>>();
                        assert_eq!(commands.len(),1,"{width}x{height}, Sound={sound_open}, track={track}, grid={grid}: {commands:?}");
                        assert!(
                            matches!(commands[0],Command::Loop(loop_model::Command::Quantize(t,d)) if t==track as f64 && d==grid)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn native_surface_uses_the_accepted_website_bands_and_shared_key_geometry() {
        let ctx = egui::Context::default();
        let (handle, _receiver) = Handle::for_test(128);
        let evidence = Arc::new(Mutex::new(Evidence::default()));
        let mut app = App::with_handle(handle, None, false, evidence.clone());
        app.configure_desktop(&ctx, true, false);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440.0, 900.0))),
                ..Default::default()
            },
            |ui| app.instrument_ui(ui, &Status::default(), false),
        );
        // This offscreen geometry test owns no GPU backend.
        output.textures_delta.clear();
        let layout = evidence.lock().unwrap().layout.clone();
        // Captured from accepted website b8d46e6fa18d0854 at 1440×900.
        assert_eq!(
            layout["scene"],
            json!({"x":14.0,"y":14.0,"width":1412.0,"height":696.0})
        );
        assert_eq!(
            layout["rail"],
            json!({"x":14.0,"y":710.0,"width":1400.0,"height":64.0})
        );
        let keys = layout["keyboard"].as_array().unwrap();
        assert_eq!(keys[0]["midi"], 48);
        assert_eq!(keys[0]["rect"]["x"], 28.0);
        assert_eq!(keys[0]["rect"]["y"], 774.0);
        assert!(keys.iter().any(|key| key["midi"] == 72));
    }
}
