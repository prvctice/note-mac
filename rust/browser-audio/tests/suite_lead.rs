//! A key played in the browser sounds 2 ms after the quantum it is applied
//! in, not the desktop's 12 ms: the web session applies the key on the
//! renderer's own thread at a quantum boundary, so the desktop control
//! thread's lead buys nothing there (docs/web/WEB-SPEED.md, "Latency and recovery details").
//! The desktop's parity renders (rust/native-audio web_session_parity) keep
//! the session's default, the desktop's 12 ms.
#![cfg(feature = "desktop")]
use note_browser_audio::suite::{
    self, prepare, WebSession, BLOCK, LIVE_LEAD_SECONDS, WEB_LIVE_LEAD_SECONDS,
};

/// Seconds from the moment a key is played to its first sample (the lead,
/// the renderer's own look-ahead and the Piano's attack).
fn onset(engine: &mut WebSession) -> f64 {
    prepare(engine, 0).unwrap();
    // Let the instrument's own start-up settle: the floor is the loudest
    // sample of the last quarter second before the key.
    let mut floor = 0.0f32;
    for block in 0..400 {
        assert_eq!(engine.step(BLOCK), 0);
        if block >= 300 {
            floor = engine.output[..BLOCK * 2]
                .iter()
                .fold(floor, |m, s| m.max(s.abs()));
        }
    }
    let floor = (floor * 4.0).max(1e-6);
    let start = engine.frame();
    engine.play(0, 60.0, 0.9).unwrap();
    for block in 0..64 {
        assert_eq!(engine.step(BLOCK), 0);
        if let Some(i) = engine.output[..BLOCK * 2]
            .chunks(2)
            .position(|s| s[0].abs() > floor || s[1].abs() > floor)
        {
            let frame = engine.frame() - BLOCK as u64 + i as u64;
            assert!(block < 63);
            return (frame - start) as f64 / 48000.0;
        }
    }
    panic!("the key never sounded");
}

#[test]
fn a_key_on_the_web_sounds_two_milliseconds_after_its_quantum() {
    let mut web = suite::new_engine(48000, 0, 1).unwrap();
    let web_onset = onset(&mut web);
    let mut desktop = WebSession::new(48000, 0, 1).unwrap();
    let desktop_onset = onset(&mut desktop);
    println!(
        "key to first sample: web {:.2} ms, the session's default (the desktop's lead) {:.2} ms",
        web_onset * 1000.0,
        desktop_onset * 1000.0
    );
    // The same instrument and look-ahead: the onsets differ by the leads.
    let earlier = desktop_onset - web_onset;
    assert!(
        (earlier - (LIVE_LEAD_SECONDS - WEB_LIVE_LEAD_SECONDS)).abs() < 0.0005,
        "a web key sounds {:.2} ms earlier",
        earlier * 1000.0
    );
    assert_eq!(web.live_lead(), WEB_LIVE_LEAD_SECONDS);
    assert_eq!(
        desktop.live_lead(),
        LIVE_LEAD_SECONDS,
        "the session's default stays the desktop's"
    );
}
