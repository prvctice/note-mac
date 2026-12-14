//! The time-varying inputs shared by voices. A command-free block advances each
//! generator once, on its original frame clock. Jobs only read the resulting
//! samples, including pre-block scope history needed by fractional note onsets.
use crate::{
    chain, instrument, organ, scope, BusMotor, InstrumentEngine, ScopeFamily, DRAWBAR_GLIDE_SECONDS,
};

pub(super) struct ScopeBlock {
    start: u64,
    before: [[f32; 128]; scope::MAX_MODULATORS],
    values: Box<[[f32; scope::MAX_MODULATORS]]>,
}
impl scope::Read for ScopeBlock {
    #[inline]
    fn at(&self, index: usize, frame: u64) -> f32 {
        if frame < self.start {
            self.before[index][frame as usize % 128]
        } else {
            self.values[(frame - self.start) as usize][index]
        }
    }
}
type Drawbars = [f32; chain::drawbars::BARS];
type Wheels = ([f32; organ::WHEELS], [f32; organ::WHEELS]);

struct Bus {
    scope: ScopeBlock,
    drawbars: Box<[Drawbars]>,
    motor: Box<[f32]>,
    has_scope: bool,
    has_drawbars: bool,
    has_motor: bool,
}
pub(super) struct Clocks {
    buses: Vec<Bus>,
    wheels: Box<[Wheels]>,
    has_wheels: bool,
}
#[derive(Clone, Copy, Default)]
pub(super) struct Inputs<'a> {
    pub scope: Option<&'a dyn scope::Read>,
    drawbars: Option<&'a [Drawbars]>,
    motor: Option<&'a [f32]>,
    wheels: Option<&'a [Wheels]>,
}
impl Inputs<'_> {
    #[inline]
    pub fn at(
        &self,
        offset: usize,
    ) -> (
        Option<&Drawbars>,
        f32,
        Option<(&[f32; organ::WHEELS], &[f32; organ::WHEELS])>,
    ) {
        (
            self.drawbars.map(|x| &x[offset]),
            self.motor.map_or(0.0, |x| x[offset]),
            self.wheels.map(|x| (&x[offset].0, &x[offset].1)),
        )
    }
}
impl Clocks {
    pub fn new(frames: usize) -> Self {
        let buses = (0..instrument::BUSES)
            .map(|_| Bus {
                scope: ScopeBlock {
                    start: 0,
                    before: [[0.0; 128]; scope::MAX_MODULATORS],
                    values: vec![[0.0; scope::MAX_MODULATORS]; frames].into(),
                },
                drawbars: vec![[0.0; chain::drawbars::BARS]; frames].into(),
                motor: vec![0.0; frames].into(),
                has_scope: false,
                has_drawbars: false,
                has_motor: false,
            })
            .collect();
        Self {
            buses,
            wheels: vec![([0.0; organ::WHEELS], [0.0; organ::WHEELS]); frames].into(),
            has_wheels: false,
        }
    }
    pub fn inputs(&self, bus: usize, track: usize) -> Inputs<'_> {
        let route =
            (track < instrument::INPUT_BUSES).then(|| &self.buses[instrument::input_bus(track)]);
        let family = &self.buses[bus];
        Inputs {
            scope: family
                .has_scope
                .then_some(&family.scope as &dyn scope::Read),
            drawbars: route
                .filter(|b| b.has_drawbars)
                .or(family.has_drawbars.then_some(family))
                .map(|b| &*b.drawbars),
            motor: route
                .filter(|b| b.has_motor)
                .or(family.has_motor.then_some(family))
                .map(|b| &*b.motor),
            wheels: self.has_wheels.then_some(&*self.wheels),
        }
    }
    pub fn prepare<const V: usize>(&mut self, engine: &mut InstrumentEngine<V>, frames: usize) {
        let start = engine.frame;
        let rate = engine.sample_rate;
        let glide = (1.0 - (-1.0 / (DRAWBAR_GLIDE_SECONDS * rate)).exp()) as f32;
        // Scope and wheel activity depends only on admitted voices, their
        // construction/clean times and connected sources within this block.
        let mut wheel_until = None::<f64>;
        for (_, voice) in engine.voices.iter().flatten() {
            if voice.wheel_leak >= 0.0 && !voice.life.finished() {
                let end = voice.clean_at.max(voice.scheduled_frame as f64 / rate);
                wheel_until = Some(wheel_until.map_or(end, |other| other.max(end)));
            }
        }
        self.has_wheels = wheel_until.is_some() || engine.wheels_busy;
        if self.has_wheels {
            let w = engine.wheels.as_mut().expect("prepared wheels");
            for (offset, snapshot) in self.wheels[..frames].iter_mut().enumerate() {
                if engine.wheels_busy {
                    w.advance();
                }
                *snapshot = (w.out, w.leak);
                engine.wheels_busy =
                    wheel_until.is_some_and(|end| ((start + offset as u64) as f64 / rate) < end);
            }
        }
        for (i, bus) in self.buses.iter_mut().enumerate() {
            let motor = &mut engine.motors[i];
            bus.has_motor = motor.active;
            if motor.active {
                for out in &mut bus.motor[..frames] {
                    motor.phase += motor.speed / rate;
                    motor.phase -= motor.phase.floor();
                    *out = BusMotor::closing(motor);
                }
            }
            let draw = engine
                .drawbars
                .as_mut()
                .map(|d| &mut d[i])
                .filter(|d| d.active);
            bus.has_drawbars = draw.is_some();
            if let Some(draw) = draw {
                for out in &mut bus.drawbars[..frames] {
                    for (value, target) in draw.value.iter_mut().zip(draw.target) {
                        *value += (target - *value) * glide;
                    }
                    *out = draw.value;
                }
            }
            let scope = engine.scopes.as_mut().and_then(|s| s[i].as_mut());
            bus.has_scope = scope.is_some();
            let Some((family, scope)) = scope else {
                continue;
            };
            let clock = &mut bus.scope;
            clock.start = start;
            for m in 0..scope.profile().count {
                for (index, out) in clock.before[m].iter_mut().enumerate() {
                    *out = scope.at(m, index as u64);
                }
            }
            let table = match family {
                ScopeFamily::Strings => {
                    &engine.waveforms.as_ref().expect("prepared waveforms").sine
                }
                ScopeFamily::Tine => &engine.rhodes_bank.as_ref().expect("prepared tines").sine,
            };
            // Mark the union of each connected voice's running interval. Use
            // the same floating-point clean comparison as the live sampler.
            let mut use_count = 0;
            let mut windows = [(0usize, 0usize); V];
            for (_, voice) in engine.voices.iter().flatten() {
                if voice.bus != i || voice.life.finished() {
                    continue;
                }
                let mut first = start;
                let mut end = start + frames as u64;
                if voice.rhodes.is_none() {
                    if !voice.ice.as_ref().is_some_and(|s| s.tape().is_some()) {
                        continue;
                    }
                    first = first.max(voice.scheduled_frame / 128 * 128);
                    let last = voice.modes[..8]
                        .iter()
                        .filter(|m| m.connected)
                        .map(|m| m.stop_frame.div_ceil(128).saturating_mul(128))
                        .max()
                        .unwrap_or(0);
                    end = end.min(last);
                }
                if voice.clean_at.is_finite() {
                    // Before a frame's voices sample the previous frame has
                    // finished them; at the first frame they still contribute.
                    let clean = |f: u64| {
                        f as f64 / rate >= voice.clean_at
                            && (voice.rhodes.is_some() || f >= voice.scheduled_frame)
                    };
                    if end > start + 1 && clean(end - 2) {
                        let mut lo = start;
                        let mut hi = end - 2;
                        while lo < hi {
                            let mid = lo + (hi - lo) / 2;
                            if clean(mid) {
                                hi = mid
                            } else {
                                lo = mid + 1
                            }
                        }
                        end = lo + 1;
                    }
                }
                if first < end {
                    windows[use_count] = ((first - start) as usize, (end - start) as usize);
                    use_count += 1;
                    if first == start && end == start + frames as u64 {
                        windows[0] = (0, frames);
                        use_count = 1;
                        break;
                    }
                }
            }
            for (offset, values) in clock.values[..frames].iter_mut().enumerate() {
                let frame = start + offset as u64;
                if windows[..use_count]
                    .iter()
                    .any(|&(a, b)| a <= offset && offset < b)
                {
                    scope.next(frame, table);
                }
                for (m, value) in values.iter_mut().enumerate().take(scope.profile().count) {
                    *value = scope.at(m, frame);
                }
            }
        }
    }
}
