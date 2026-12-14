// The dylib names itself by @rpath, so it is found beside NOTE's executable
// (NOTE.app/Contents/Frameworks, the app's LC_RPATH) and nowhere else.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libnote_mp3.dylib");
    }
}
