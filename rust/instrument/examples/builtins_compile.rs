//! How long a host's startup spends compiling the nine bundled definitions
//! (parsing, validation, probes, cost budget). Run with
//! `cargo run --release --example builtins_compile`.
use note_instrument::Builtins;
use std::time::Instant;

fn main() {
    let mut best = f64::INFINITY;
    for _ in 0..20 {
        let start = Instant::now();
        let builtins = Builtins::compile().expect("the bundled definitions compile");
        best = best.min(start.elapsed().as_secs_f64());
        std::hint::black_box(builtins);
    }
    println!(
        "compiling the nine built-in definitions: {:.2} ms (fastest of 20)",
        best * 1000.0
    );
}
