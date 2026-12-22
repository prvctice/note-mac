//! The native output callback while recorded knob movement plays: the pad,
//! a knob and an effect's knob move under looping notes. The host reads the
//! lanes and prepares every change on this thread between callbacks; only
//! the callback is watched. It neither allocates nor frees.
use note_core::looper::Command;
use note_core::rack::RackAction;
use note_native_audio::control::sound::{SoundAction, SoundTarget};
use note_native_audio::control::{Choice, Host};
use note_native_audio::render::{Renderer, BLOCK};
use std::alloc::{GlobalAlloc, Layout, System};

struct Counter;
thread_local! {
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn counted() {
    // `try_with`: the allocator also runs while thread locals are torn down.
    let _ = WATCHING.try_with(|w| {
        if w.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        counted();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        counted();
        unsafe { System.realloc(p, layout, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        counted();
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

#[test]
fn the_callback_never_allocates_while_recorded_movement_plays() {
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(30.0)).unwrap();
    host.put_instrument("note-synth", note_instrument::suite("note-synth").unwrap())
        .unwrap();
    host.select_instrument(Choice::Custom("note-synth".into()))
        .unwrap();
    host.set_loop_tempo(120.0).unwrap();
    let strip = note_core::loop_format::RackStrip::Track(0);
    host.rack(
        RackAction::Add {
            strip,
            unit_type: "eq".into(),
            at: None,
        },
        None,
    )
    .unwrap();
    let mut output = [0.0f32; BLOCK * 2];
    let mut run = |host: &mut Host, renderer: &mut Renderer, watched: bool| {
        WATCHING.with(|w| w.set(watched));
        renderer.output(&mut output, 2, false);
        WATCHING.with(|w| w.set(false));
        host.pump(host.now()).unwrap();
        host.capture.recent_peak() > 1e-3
    };
    for _ in 0..200 {
        run(&mut host, &mut renderer, false);
    }
    // One pass: a held note while the pad, a knob and the EQ turn.
    host.loop_command(Command::Record).unwrap();
    host.player_on(48, 0.8).unwrap();
    let start = host.now();
    let mut turn = 0u32;
    while host.now() < start + 1.5 {
        run(&mut host, &mut renderer, false);
        turn += 1;
        if turn.is_multiple_of(8) {
            let at = f64::from(turn % 400) / 400.0;
            host.sound(SoundAction::Drag {
                target: SoundTarget::Track(0),
                values: vec![("pad_y".into(), at), ("k1".into(), 1.0 - at)],
                gesture: 1,
            })
            .unwrap();
            host.rack(
                RackAction::Set {
                    strip,
                    unit: "eq".into(),
                    param: "bands.0.gain_db".into(),
                    value: at * 36.0 - 18.0,
                },
                Some(2),
            )
            .unwrap();
        }
    }
    host.sound(SoundAction::LetGo {
        target: SoundTarget::Track(0),
        gesture: 1,
    })
    .unwrap();
    host.rack(RackAction::LetGo, Some(2)).unwrap();
    host.player_off(48).unwrap();
    host.loop_command(Command::Stop(String::new())).unwrap();
    for _ in 0..50 {
        run(&mut host, &mut renderer, false);
    }
    host.loop_command(Command::Locate(0.0)).unwrap();
    host.loop_command(Command::Play).unwrap();
    let (mut loud, mut moved) = (0usize, Vec::new());
    let start = host.now();
    while host.now() < start + 6.0 {
        loud += usize::from(run(&mut host, &mut renderer, true));
        let gain = host.rack_state().strip(strip).unwrap().units[0].params[0].value;
        if moved.last() != Some(&gain) {
            moved.push(gain);
        }
    }
    assert_eq!(
        COUNT.with(|c| c.get()),
        0,
        "the callback allocated or freed"
    );
    assert!(loud > 100, "the notes did not sound: {loud}");
    assert!(
        moved.len() > 100,
        "the movement did not play: {}",
        moved.len()
    );
}
