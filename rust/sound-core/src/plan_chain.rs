//! A bound plan's own chain (its definition's attitude and environment,
//! running on the plan's bus) at the player controls of the track that
//! plays through that bus. A move emits only the parameters that changed,
//! as batches the running chain glides to (`MixerControl::Chain`), so a
//! drag never steps and the plan is never republished.
use note_dsp::chain::ParamSet;
use note_instrument::{ChainControls, CompiledInstrument, ControlValues, MAX_MACROS};

/// A plan's chain controls, for the generation the renderer bound.
pub struct PlanChain {
    generation: u64,
    controls: ChainControls,
    macros: [f64; MAX_MACROS],
}
impl PlanChain {
    /// Bring `entry` (a slot's chain state; `None` before its first sync)
    /// to `controls` for plan `generation` of `compiled` (which has a
    /// chain), emitting the batches that move the running chain there. A new
    /// generation starts from the chain's defaults, which its plan was
    /// prepared at. Returns how many batches were emitted.
    pub fn sync(
        entry: &mut Option<PlanChain>,
        compiled: &CompiledInstrument,
        generation: u64,
        rate: f64,
        controls: &ControlValues,
        mut emit: impl FnMut(ParamSet),
    ) -> usize {
        let Some(chain) = compiled.chain() else {
            return 0;
        };
        let macros = controls.macros();
        if entry.as_ref().is_none_or(|e| e.generation != generation) {
            *entry = Some(PlanChain {
                generation,
                controls: ChainControls::new(chain, rate),
                macros: compiled.default_controls().macros(),
            });
        }
        let entry = entry.as_mut().expect("just set");
        if entry.macros == macros {
            return 0;
        }
        entry.macros = macros;
        entry.controls.set_macros(chain, macros);
        let mut sent = 0;
        entry.controls.take_updates(|set| {
            sent += 1;
            emit(set)
        });
        sent
    }
}
