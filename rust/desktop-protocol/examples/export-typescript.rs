fn main() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/platform/protocol.generated.ts");
    let generated = note_desktop_protocol::typescript();
    if std::env::args().any(|arg| arg == "--check") {
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            generated,
            "Desktop protocol is stale; regenerate it from Rust"
        );
    } else {
        std::fs::write(&path, generated).unwrap();
    }
    println!("{}", path.display());
}
