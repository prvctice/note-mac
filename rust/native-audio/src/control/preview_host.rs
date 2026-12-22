//! Listen…'s excerpts on this host ([`crate::preview`]): loaded, played,
//! and stopped when the song itself is played or recorded.
use super::{Host, Result};
use crate::bounce::Excerpts;
use crate::preview::PreviewControl;
use note_core::looper;

impl Host {
    pub fn attach_preview(&mut self, control: PreviewControl) {
        self.preview = Some(Box::new(control));
    }
    fn preview_control(&mut self) -> Result<&mut PreviewControl> {
        self.preview
            .as_deref_mut()
            .ok_or_else(|| "Listen is not available here.".to_owned())
    }
    /// Hold these excerpts, ready to sound.
    pub fn preview_load(&mut self, excerpts: Excerpts) -> Result<()> {
        self.preview_control()?.load(excerpts)
    }
    pub fn preview_play(&mut self, index: usize) -> Result<()> {
        self.preview_quiet()?;
        self.preview_control()?.play(index)
    }
    fn song_running(&self) -> bool {
        self.looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .is_some_and(|p| p.phase == looper::Phase::Playing || p.phase.in_pass())
    }
    fn preview_quiet(&self) -> Result<()> {
        if self.song_running() {
            return Err("Stop the song to listen.".into());
        }
        Ok(())
    }
    pub fn preview_stop(&mut self) {
        if let Some(control) = self.preview.as_deref_mut() {
            control.stop();
        }
    }
    /// Stop, and give the excerpts' memory back.
    pub fn preview_close(&mut self) {
        if let Some(control) = self.preview.as_deref_mut() {
            control.unload();
        }
    }
    /// The excerpt sounding now.
    pub fn preview_playing(&self) -> Option<usize> {
        self.preview.as_deref().and_then(PreviewControl::playing)
    }
    pub(super) fn preview_collect(&mut self) {
        if let Some(control) = self.preview.as_deref_mut() {
            control.collect();
        }
    }
}
