//! Independent, silent Link participant for scripts/test-desktop-link.py.
//! One command per line and one JSON snapshot per reply. No NOTE transport code.
#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rusty_link::{AblLink, SessionState};
    use serde_json::json;
    use std::io::{self, BufRead, Write};

    let bpm = std::env::args()
        .nth(1)
        .ok_or("Expected BPM")?
        .parse::<u16>()?;
    let link = AblLink::new(f64::from(bpm));
    link.enable_start_stop_sync(true);
    link.enable(true);
    let mut state = SessionState::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let command = line.trim();
        if command != "status" {
            link.capture_app_session_state(&mut state);
            let now = link.clock_micros();
            match command {
                "play" | "stop" => state.set_is_playing(command == "play", now),
                _ => state.set_tempo(f64::from(command.parse::<u16>()?), now),
            }
            if link.num_peers() != 1 {
                return Err("Refusing to send without exactly one peer".into());
            }
            link.commit_app_session_state(&state);
        }
        link.capture_app_session_state(&mut state);
        let now = link.clock_micros();
        let result = json!({
            "tempo": state.tempo(), "playing": state.is_playing(), "peers": link.num_peers(),
            "phase": state.phase_at_time(now, 4.0), "clockMicros": now,
        });
        println!("{result}");
        io::stdout().flush()?;
    }
    link.enable(false);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    panic!("The Link QA peer requires macOS");
}
