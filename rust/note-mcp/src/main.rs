//! `note-mcp`: NOTE's local stdio server for MCP clients. It can edit
//! drum patterns in the running app and work with its instrument library. The server
//! calls the format (`note-instrument`: validation, characters, chain
//! controls) and the lab (`note-instrument-lab`: renders, analysis,
//! capture fitting); it reimplements none of them.
mod config;
mod drum_reference;
mod error;
mod families;
mod library;
mod post;
mod rpc;
mod schema;
mod scratch;
mod server;
mod tone;
mod tools;
mod treatment;
mod usage;
mod util;
mod worker;
mod yardstick;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--worker") => worker::main(),
        Some("--help" | "-h") => {
            print!("{}", config::USAGE);
            return;
        }
        Some("--version") => {
            println!("note-mcp {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {}
    }
    let config = match config::parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("note-mcp: {e}");
            std::process::exit(2);
        }
    };
    std::process::exit(server::run(config));
}
