//! Count heap traffic during first events, effect automation, voice stealing,
//! switching instruments, clearing tails and regular block processing.
use note_plugin::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

mod synthetic;

struct Counter;
thread_local! {
    static WATCH:Cell<bool> = const {Cell::new(false)};
}
static COUNT: AtomicUsize = AtomicUsize::new(0);
fn count() {
    if WATCH.with(Cell::get) {
        COUNT.fetch_add(1, Ordering::Relaxed);
    }
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count();
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static ALLOC: Counter = Counter;

#[test]
fn rendering_never_allocates_or_frees() {
    run(note_create(48_000.0), 0..note_count(), "stock");

    // A recorded instrument from a library, through the calls the host makes.
    let root = synthetic::scratch("realtime");
    synthetic::recorded(&root);
    std::env::set_var("NOTE_LIBRARY_DIR", &root);
    let source = unsafe { recorded_source() };
    // Loaded seat and two stock ones, with the banks a recording needs.
    for index in [15, 0, 3] {
        run(
            unsafe { note_create_loaded(48_000.0, source) },
            index..index + 1,
            "loaded",
        );
    }
    unsafe { note_source_destroy(source) };

    // What a note does when struck and let go depends on the family.
    for (id, definition) in synthetic::families() {
        synthetic::copy_of(&root, id, definition);
        unsafe {
            let source = open(id);
            run(note_create_loaded(48_000.0, source), 15..16, id);
            note_source_destroy(source);
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

unsafe fn open(id: &str) -> *mut Source {
    let mut error = [0; 256];
    let id = std::ffi::CString::new(id).unwrap();
    let packed = note_library_pack(id.as_ptr(), error.as_mut_ptr(), 256);
    assert!(!packed.is_null(), "{id:?}");
    let source = note_source_open(
        note_bytes_data(packed),
        note_bytes_size(packed),
        error.as_mut_ptr(),
        256,
    );
    note_bytes_destroy(packed);
    assert!(!source.is_null(), "{id:?}");
    source
}

/// Also leaves the file for the plug-in host check, when asked to.
unsafe fn recorded_source() -> *mut Source {
    let list = note_library_list();
    let text = std::slice::from_raw_parts(note_bytes_data(list), note_bytes_size(list) as usize);
    assert_eq!(text, b"tape-bell\tTape Bell\n");
    note_bytes_destroy(list);
    let mut error = [0; 256];
    let id = std::ffi::CString::new(synthetic::RECORDED).unwrap();
    let packed = note_library_pack(id.as_ptr(), error.as_mut_ptr(), 256);
    assert!(!packed.is_null());
    let (data, size) = (note_bytes_data(packed), note_bytes_size(packed));
    if let Some(folder) = std::env::var_os("NOTE_TEST_FIXTURES") {
        let bytes = std::slice::from_raw_parts(data, size as usize);
        synthetic::write(folder.as_ref(), "tape-bell.noteinstrument", bytes);
        synthetic::recorded(&std::path::PathBuf::from(&folder).join("library"));
    }
    let source = note_source_open(data, size, error.as_mut_ptr(), 256);
    note_bytes_destroy(packed);
    assert!(!source.is_null());
    source
}

fn run(p: *mut Player, instruments: std::ops::Range<u32>, what: &str) {
    assert!(!p.is_null());
    let (mut l, mut r) = ([0.; 127], [0.; 127]);
    for i in instruments {
        WATCH.with(|w| w.set(true));
        unsafe {
            note_instrument(p, i);
            for j in 0..48 {
                note_event(p, 0x90, 36 + (j % 26), 64 + j);
                let x = j as f32 / 48.;
                note_controls(p, x, 1. - x, x, 1. - x, x, 1. - x);
                note_event(p, 0xe0, 0, j);
                note_event(p, 0xb0, 64, 127);
                note_render(p, l.as_mut_ptr(), r.as_mut_ptr(), 127);
                note_event(p, 0x80, 36 + (j % 26), 0);
            }
            note_event(p, 0xb0, 64, 0);
            // Long enough for released voices to be retired.
            for _ in 0..4000 {
                note_render(p, l.as_mut_ptr(), r.as_mut_ptr(), 127);
            }
            note_event(p, 0xb0, 123, 0);
            note_event(p, 0xb0, 120, 0);
            note_reset(p);
        }
        WATCH.with(|w| w.set(false));
        assert_eq!(COUNT.load(Ordering::SeqCst), 0, "{what} instrument {i}");
    }
    unsafe {
        note_destroy(p);
    }
}
