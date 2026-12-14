//! The restruck-string fold on the low-register study (docs/piano/
//! LIVE.md, pass 10): the song through the app's engine path at its fixed
//! controls with the Pedal knob set, then what `Voice::absorb` did (needs
//! note-dsp's `fold-stats`). Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --features fold-stats \
//!   --example fold_stats -- <k2>
//! ```
use note_instrument_lab::piano::DEFINITION;
use note_instrument_lab::piano_app::app;
use note_instrument_lab::piano_felt::song;
use note_instrument_lab::Options;

fn main() -> Result<(), String> {
    let k2: f64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(0.4);
    let (music, mut macros) = song(5);
    for m in macros.iter_mut() {
        if m.0 == "k2" {
            m.1 = k2;
        }
    }
    note_dsp::resonator_piano::fold_stats::reset();
    app(DEFINITION, &music, &macros, &Options::default())?;
    let (folds, matched, carried) = note_dsp::resonator_piano::fold_stats::totals();
    let (fallbacks, big, share, ratio) = note_dsp::resonator_piano::fold_stats::read();
    let (t60, t60_share) = note_dsp::resonator_piano::fold_stats::worst_decay();
    println!(
        "pedal {k2}: {} notes; {folds} folds, modes matched {matched}, carried {carried}, folded into another decay {fallbacks} ({big} over 10 % of the destination's energy); largest share {:.4} ({:.1} dB), T60 old/new {ratio:.2}; of those over 10 %, the largest T60 change x{t60:.2} at a share of {t60_share:.3}",
        music.notes.len(),
        share,
        10.0 * share.max(1e-30).log10()
    );
    Ok(())
}
