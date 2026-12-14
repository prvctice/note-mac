//! What the Mac's default output device says about its own delay
//! (docs/engine/PERFORMANCE.md, "Key to sound"): read-only CoreAudio
//! property queries. No stream is opened and nothing plays.
//!
//! `device_latency`: the default output device's name, transport, nominal
//! sample rate, current I/O buffer and its allowed range, the device's
//! latency and safety offset (output side) and each output stream's
//! latency, in frames and ms; then one line of JSON (`json {...}`).
#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Range {
        min: f64,
        max: f64,
    }
    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyData(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> i32;
        fn AudioObjectGetPropertyDataSize(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
        ) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(string: *const c_void, buffer: *mut u8, size: isize, encoding: u32) -> bool;
        fn CFRelease(object: *const c_void);
    }
    const fn code(s: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*s)
    }
    const SYSTEM: u32 = 1;
    const GLOBAL: u32 = code(b"glob");
    const OUTPUT: u32 = code(b"outp");
    const MAIN: u32 = 0;

    fn get<T: Copy + Default>(object: u32, selector: &[u8; 4], scope: u32) -> Option<T> {
        let address = Address { selector: code(selector), scope, element: MAIN };
        let mut value = T::default();
        let mut size = std::mem::size_of::<T>() as u32;
        let answer = unsafe {
            AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, &mut value as *mut T as *mut c_void)
        };
        (answer == 0).then_some(value)
    }
    fn name(object: u32) -> Option<String> {
        let address = Address { selector: code(b"lnam"), scope: GLOBAL, element: MAIN };
        let mut string: *const c_void = std::ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        let answer = unsafe {
            AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, &mut string as *mut _ as *mut c_void)
        };
        if answer != 0 || string.is_null() {
            return None;
        }
        let mut buffer = [0u8; 256];
        let ok = unsafe { CFStringGetCString(string, buffer.as_mut_ptr(), 256, 0x0800_0100) };
        unsafe { CFRelease(string) };
        ok.then(|| String::from_utf8_lossy(&buffer[..buffer.iter().position(|b| *b == 0).unwrap_or(0)]).into_owned())
    }
    fn streams(device: u32) -> Vec<u32> {
        let address = Address { selector: code(b"stm#"), scope: OUTPUT, element: MAIN };
        let mut size = 0u32;
        if unsafe { AudioObjectGetPropertyDataSize(device, &address, 0, std::ptr::null(), &mut size) } != 0 {
            return Vec::new();
        }
        let mut ids = vec![0u32; size as usize / 4];
        let answer = unsafe {
            AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, ids.as_mut_ptr() as *mut c_void)
        };
        if answer == 0 {
            ids
        } else {
            Vec::new()
        }
    }
    fn transport(code: u32) -> String {
        match &code.to_be_bytes() {
            b"bltn" => "built-in".into(),
            b"blue" => "Bluetooth".into(),
            b"bleo" => "Bluetooth LE".into(),
            b"usb " => "USB".into(),
            b"hdmi" => "HDMI".into(),
            b"dprt" => "DisplayPort".into(),
            b"airp" => "AirPlay".into(),
            b"thun" => "Thunderbolt".into(),
            b"virt" => "virtual".into(),
            b"grup" => "aggregate".into(),
            b"aggr" => "aggregate".into(),
            other => String::from_utf8_lossy(other).into_owned(),
        }
    }
    pub fn main() {
        let Some(device) = get::<u32>(SYSTEM, b"dOut", GLOBAL).filter(|d| *d != 0) else {
            println!("no default output device");
            return;
        };
        let rate = get::<f64>(device, b"nsrt", GLOBAL).unwrap_or(0.0);
        let buffer = get::<u32>(device, b"fsiz", GLOBAL);
        let range = get::<Range>(device, b"fsz#", GLOBAL);
        let latency = get::<u32>(device, b"ltnc", OUTPUT);
        let safety = get::<u32>(device, b"saft", OUTPUT);
        let stream_latency: Vec<u32> = streams(device).into_iter().filter_map(|s| get::<u32>(s, b"ltnc", GLOBAL)).collect();
        let transport = get::<u32>(device, b"tran", GLOBAL).map(transport);
        let ms = |f: Option<u32>| f.map(|f| f64::from(f) * 1e3 / rate);
        let name = name(device);
        println!("default output: {:?} ({})", name.as_deref().unwrap_or("?"), transport.as_deref().unwrap_or("?"));
        println!("nominal rate {rate} Hz; I/O buffer {buffer:?} frames ({:?} ms), allowed {:?}", ms(buffer), range.map(|r| (r.min, r.max)));
        println!("device latency {latency:?} frames ({:?} ms); safety offset {safety:?} frames ({:?} ms); stream latency {stream_latency:?} frames", ms(latency), ms(safety));
        println!(
            "json {}",
            serde_json::json!({"name": name, "transport": transport, "rate": rate, "buffer_frames": buffer,
                "buffer_range": range.map(|r| [r.min, r.max]), "latency_frames": latency, "safety_frames": safety,
                "stream_latency_frames": stream_latency})
        );
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    mac::main();
    #[cfg(not(target_os = "macos"))]
    println!("device_latency reads CoreAudio: macOS only");
}
