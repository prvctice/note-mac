//! This is built only by scripts/test-link-audio.py against a loopback-only
//! SDK on a different discovery port. No input/output devices, no UI.
//! Feed the shipping worker a known stereo triangle wave to prove the
//! subscriber actually receives its PCM with both channels in order.
#![allow(dead_code)]
extern crate self as note_native_audio;
use std::{
    sync::{mpsc::sync_channel, Arc},
    thread,
    time::{Duration, Instant},
};

#[path = "../../rust/native-window/src/link/audio.rs"]
mod audio;
#[path = "../../rust/native-window/src/link/sdk.rs"]
mod sdk;

mod audio_input {
    use std::{sync::OnceLock, time::Instant};
    pub fn mono_ns() -> u64 {
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_nanos() as u64
    }
}
mod audio_send {
    pub struct TapBlock {
        pub samples: [i16; 512],
        pub frames: usize,
        pub at_ns: u64,
        pub rate: u32,
    }
    pub struct AudioTap(pub std::sync::mpsc::Receiver<TapBlock>);
    impl AudioTap {
        pub fn pop(&mut self) -> Option<TapBlock> {
            self.0.try_recv().ok()
        }
        pub fn dropped(&self) -> u64 {
            0
        }
    }
}

unsafe extern "C" {
    fn receiver_start();
    fn receiver_subscribe(rate: u32) -> bool;
    fn receiver_unsubscribe();
    fn receiver_channels() -> usize;
    fn receiver_playing() -> bool;
    fn receiver_received() -> u64;
    fn receiver_errors() -> u64;
    fn receiver_frames() -> u64;
    fn receiver_stop();
}

fn main() {
    let sender = Arc::new(sdk::AblLink::new(120.0));
    sender.enable_start_stop_sync(true);
    sender.enable(true);
    unsafe { receiver_start() };
    for rate in [44_100_u32, 48_000, 96_000] {
        // Deliberately turn the worker off before it can even start.
        // Every stream gets a new tap and the old sink must retire first.
        for _ in 0..32 {
            let (_tx, rx) = sync_channel(1);
            let transient =
                audio::SendMix::start(sender.clone(), audio_send::AudioTap(rx), 4.).unwrap();
            drop(transient);
        }
        check(&sender, rate);
    }
    unsafe { receiver_stop() };
    sender.enable_audio(false);
    sender.enable(false);
    println!("PASS 96 immediate on/off cycles and re-enable with one Link peer");
}
fn check(sender: &Arc<sdk::AblLink>, rate: u32) {
    let (tx, rx) = sync_channel(16);
    let output = audio::SendMix::start(sender.clone(), audio_send::AudioTap(rx), 4.).unwrap();
    let mut subscribed = false;
    let mut samples = [0_i16; 512];
    for i in 0..240 {
        samples[2 * i] = (i.min(240 - i) as i16) * 20 - 1200;
        samples[2 * i + 1] = -samples[2 * i] / 2;
    }
    let start = Instant::now();
    let mut due = start;
    while unsafe { receiver_frames() } < 24_000 {
        assert_eq!(unsafe { receiver_errors() }, 0, "Unexpected PCM");
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "no stereo stream, peers {}, subscribed {}, sent {}, received {}, errors {}",
            sender.num_peers(),
            subscribed,
            output.frames(),
            unsafe { receiver_received() },
            unsafe { receiver_errors() }
        );
        assert!(sender.num_peers() <= 1, "unexpected peer");
        if !subscribed {
            assert_eq!(output.frames(), 0, "audio accepted before subscription");
            if start.elapsed() > Duration::from_millis(2250) && sender.num_peers() == 1 {
                subscribed = unsafe { receiver_subscribe(rate) };
            }
        }
        let at_ns = audio_input::mono_ns();
        tx.send(audio_send::TapBlock {
            at_ns,
            rate,
            samples,
            frames: 240,
        })
        .unwrap();
        due += Duration::from_secs_f64(240. / f64::from(rate));
        thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    assert!(subscribed && output.sending());
    assert_eq!(sender.num_peers(), 1);
    assert_eq!(output.dropped(), 0);
    // Same SDK client, same peer. No transport changes outside this
    // loopback-only session.
    for playing in [true, false] {
        let mut state = sdk::SessionState::new();
        sender.capture_app_session_state(&mut state);
        state.set_is_playing(playing, sender.clock_micros());
        sender.commit_app_session_state(&state);
        let deadline = Instant::now() + Duration::from_secs(3);
        while unsafe { receiver_playing() } != playing {
            assert!(Instant::now() < deadline, "transport sync");
            thread::sleep(Duration::from_millis(5));
        }
    }
    let sent = output.frames();
    drop(output);
    thread::sleep(Duration::from_millis(200));
    let received = unsafe { receiver_frames() };
    thread::sleep(Duration::from_millis(250));
    assert_eq!(
        received,
        unsafe { receiver_frames() },
        "sending after opt-out"
    );
    assert_eq!(unsafe { receiver_errors() }, 0);
    assert!(
        received >= 24_000 && sent - received <= 125,
        "missing stereo frames"
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while unsafe { receiver_channels() } != 0 {
        assert!(Instant::now() < deadline, "channel not withdrawn");
        thread::sleep(Duration::from_millis(10));
    }
    unsafe { receiver_unsubscribe() };
    println!("PASS loopback NOTE / Mix, {rate} Hz stereo, {sent} frames accepted, {received} exact frames received, stop/start and opt-out");
}
