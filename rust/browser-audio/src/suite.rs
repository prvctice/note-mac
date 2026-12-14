//! The desktop's engine in the browser (feature `desktop`,
//! docs/web/ENGINE-BROWSER.md): one playing session of the stock
//! instruments on the desktop renderer, with their pad, knobs and Sound
//! square, is `note_web_session` (rust/web-session), which takes what a
//! note sounds like from the sound core the desktop host shares
//! (rust/sound-core). This build adds only the browser's boundary
//! (`suite_boundary.rs`, exports `note_suite_*`).
pub use note_web_session::*;

/// The engine under its first stage's name.
pub type SuiteEngine = WebSession;

/// The engine a page's processor builds (`note_suite_new`): the desktop's
/// session joining the context's clock at `first_frame`, its keys sounding
/// [`WEB_LIVE_LEAD_SECONDS`] after the quantum they are applied in.
pub fn new_engine(rate: u32, first_frame: u64, seed: u64) -> Result<SuiteEngine, String> {
    let mut engine = SuiteEngine::new(rate, first_frame, seed)?;
    engine.set_live_lead(WEB_LIVE_LEAD_SECONDS);
    Ok(engine)
}
