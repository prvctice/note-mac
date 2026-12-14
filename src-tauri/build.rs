fn main() {
    // NOTE.app/Contents/Frameworks holds the MP3 add-on (libnote_mp3.dylib,
    // LAME: never linked into this binary, loaded at run time by
    // rust/native-audio/src/bounce/mp3.rs). The app's run-path names that
    // folder, as the add-on's install name (@rpath/libnote_mp3.dylib) expects.
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    }
    tauri_build::build()
}
