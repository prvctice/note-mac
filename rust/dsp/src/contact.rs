//! Event-rate prediction of hammer impact on a moving string. The binary
//! contains little-endian coefficients for the modeled keys and velocity grid.
//! Fixed storage, with no file reads or allocations at note-on.
const TABLE: &[u8] = include_bytes!("contact.bin");
const N: usize = 96;
const ID: [f32; 2] = [1., 0.];
#[inline]
fn word(i: usize) -> u32 {
    let p = 4 * i;
    u32::from_le_bytes([TABLE[p], TABLE[p + 1], TABLE[p + 2], TABLE[p + 3]])
}
#[inline]
fn val(i: usize) -> f64 {
    f32::from_bits(word(i)) as f64
}

/// Studio Piano. Key release and pedal damping are independent:
/// the action can reset while the strings keep ringing.
#[derive(Clone, Copy)]
pub(crate) struct Recovery {
    pub previous_velocity: f64,
    pub key_up: u64,
    pub contact_s: f32,
}

impl Recovery {
    /// Approximate unrecovered travel by two critically damped returns:
    /// rebound after impact and the action coming back after finger lift.
    /// The time constants and maximum travel deficits are voicing choices.
    fn travel(self, elapsed: f64, frame: u64, rate: f64) -> f64 {
        fn remaining(u: f64) -> f64 {
            if u >= 16.0 {
                0.0
            } else {
                (1.0 + u) * (-u).exp()
            }
        }
        // Some sources send the old note-off with the new note-on. In
        // that case use the strike interval, not an assumed zero reset.
        let free = if self.key_up < frame {
            ((frame - self.key_up) as f64 / rate).min(elapsed)
        } else {
            elapsed
        };
        1.0 - 0.12 * self.previous_velocity.clamp(0.0, 1.0) * remaining(elapsed / 0.040)
            - 0.10 * remaining(free / 0.034)
    }

    /// At equal drive, work scales with the available stroke and impact
    /// speed with its square root. Let the slower pulse broaden modestly
    /// (time proportional to speed^-1/2). Evaluate the ratio of the two
    /// third-order pulse spectra at each string frequency, before limiting.
    fn impulse(self, speed: f64, omega: f64) -> f64 {
        let x = omega * f64::from(self.contact_s);
        let ratio = (1.0 + x * x) / (1.0 + x * x / speed);
        speed * ratio * ratio.sqrt()
    }
}

#[derive(Clone, Copy)]
pub struct State {
    z: [f64; 2 * N],
    // Prediction minus accumulated, actually requested impulses, propagated
    // through the same unamplified poles (not measured sound pressure).
    residual: [f64; 2 * N],
    midi: u8,
    frame: u64,
    rate: f64,
}
#[derive(Clone, Copy)]
pub struct Impact {
    ratios: [[f32; 2]; N],
    pub active: bool,
    pub limited: bool,
}
impl Impact {
    pub const fn identity() -> Self {
        Self {
            ratios: [ID; N],
            active: false,
            limited: false,
        }
    }
    /// Zero-based partial. Guarded complex multiplier on the new excitation only.
    pub fn ratio(&self, partial: usize) -> [f32; 2] {
        self.ratios.get(partial).copied().unwrap_or(ID)
    }
}

impl State {
    pub const fn new() -> Self {
        Self {
            z: [0.; 2 * N],
            residual: [0.; 2 * N],
            midi: 0,
            frame: 0,
            rate: 0.,
        }
    }
    /// Absolute sample frame and the equivalent number of fully damped frames
    /// since the last attack on this key. Velocity is normalized as in HammerGrid.
    pub fn hit(
        &mut self,
        midi: u8,
        velocity: f64,
        frame: u64,
        damped_frames: u64,
        rate: f64,
        recovery: Option<Recovery>,
    ) -> Impact {
        let mut out = Impact::identity();
        if !(21..=108).contains(&midi)
            || !(8000.0..=768000.0).contains(&rate)
            || !velocity.is_finite()
            || velocity <= 0.0
        {
            return out;
        }
        let p = word(midi as usize) as usize;
        if p == 0 {
            return out;
        }
        let n = val(p) as usize;
        if n == 0 || n > N {
            return out;
        }
        let w = p + 1;
        let sg = w + n;
        let felt = sg + n;
        let same = self.midi == midi && self.rate == rate;
        if same && self.frame == frame {
            return out;
        }
        let gap = frame.saturating_sub(self.frame);
        let elapsed = gap as f64 / rate;
        let damping = damped_frames.min(gap) as f64 / rate;
        let carry = same && frame > self.frame && elapsed < 30.0;
        self.midi = midi;
        self.rate = rate;
        self.frame = frame;
        // Interpolate responses, never SVD factors (singular vector signs
        // and orientations are independent at different velocities).
        let x = ((velocity * 16.0 - 3.0) * 0.25).clamp(0., 3.);
        let l = (x as usize).min(2);
        let t = x - l as f64;
        let stride = 1 + 20 * n;
        let lo = felt + n + l * stride;
        let hi = lo + stride;
        let mut base = [0.; 2 * N];
        for j in 0..2 * n {
            base[j] = (1. - t) * val(lo + 1 + j) + t * val(hi + 1 + j);
        }
        if !carry {
            self.residual.fill(0.);
            self.z[..2 * n].copy_from_slice(&base[..2 * n]);
            return out;
        }
        for j in 0..n {
            let (s, c) = (val(w + j) * elapsed).sin_cos();
            let gain = (-val(sg + j) * elapsed - val(felt + j) * damping).exp();
            let (a, b) = (self.z[j], self.z[n + j]);
            self.z[j] = (a * c - b * s) * gain;
            self.z[n + j] = (a * s + b * c) * gain;
            let (x, y) = (self.residual[j], self.residual[n + j]);
            self.residual[j] = (x * c - y * s) * gain;
            self.residual[n + j] = (x * s + y * c) * gain;
        }
        let mut d = base;
        // C G z + D (1-G) z, with C = L R, and G the Gaussian
        // phase-uncertainty filter for 0.25 ms. G folded into R offline.
        for (layer, mix) in [(lo, 1. - t), (hi, t)] {
            if mix == 0. {
                continue;
            }
            let left = layer + 1 + 2 * n;
            let right = left + 8 * n;
            let diag = right + 8 * n;
            let mut q = [0.; 4];
            for k in 0..4 {
                for j in 0..2 * n {
                    q[k] += val(right + 2 * n * k + j) * self.z[j];
                }
            }
            for j in 0..2 * n {
                let mut y = 0.;
                for k in 0..4 {
                    y += val(left + 4 * j + k) * q[k];
                }
                d[j] += mix * y;
            }
            for j in 0..n {
                let (a, b) = (val(diag + j), val(diag + n + j));
                d[j] += mix * (a * self.z[j] - b * self.z[n + j]);
                d[n + j] += mix * (a * self.z[n + j] + b * self.z[j]);
            }
        }
        // Solve A*f^2 + B*f <= E in velocity coordinates. Keep the
        // incoming motion, scale only the proposed new mechanical impulse.
        let mut e = (1. - t) * val(lo) + t * val(hi);
        let mut shortened = false;
        if let Some(action) = recovery {
            let travel = action.travel(elapsed, frame, rate);
            if travel < 1.0 {
                shortened = true;
                e *= travel;
                let speed = travel.sqrt();
                for j in 0..n {
                    let factor = action.impulse(speed, val(w + j));
                    d[j] *= factor;
                    d[n + j] *= factor;
                }
            }
        }
        let (mut applied, mut fresh) = (0., 0.);
        let (mut a, mut b, mut incoming) = (0., 0., 0.);
        for j in 0..n {
            let (omega, loss) = (val(w + j), val(sg + j));
            let v = omega * self.z[j];
            let u = -omega * self.z[n + j] - loss * self.z[j];
            let h = omega * d[j];
            let k = -omega * d[n + j] - loss * d[j];
            a += h * h + k * k;
            b += 2. * (v * h + u * k);
            incoming += v * v + u * u;
            let vr = v - omega * self.residual[j];
            let ur = u + omega * self.residual[n + j] + loss * self.residual[j];
            let vp = omega * base[j];
            let up = -omega * base[n + j] - loss * base[j];
            applied += vr * vr + ur * ur;
            fresh += vp * vp + up * up;
        }
        if !applied.is_finite()
            || !fresh.is_finite()
            || !a.is_finite()
            || !b.is_finite()
            || !incoming.is_finite()
        {
            self.residual.fill(0.);
            self.z[..2 * n].copy_from_slice(&base[..2 * n]);
            return out;
        }
        out.limited = a + b > e;
        let f = if out.limited {
            let disc = (b * b + 4. * a * e).sqrt();
            if b >= 0. {
                2. * e / (disc + b)
            } else {
                (disc - b) / (2. * a)
            }
        } else {
            1.
        };
        for j in 0..2 * n {
            self.z[j] += f * d[j];
        }
        if !shortened && incoming < e * 1e-10 && applied < e * 1e-10 {
            self.residual.fill(0.);
            return out;
        }
        // Soft knee. A large tail should leave room for a new
        // attack without repeatedly stacking a full fresh impulse. Only
        // attenuate the new excitation. Never gate the ongoing string.
        let gain = (fresh / (fresh + applied).max(1e-30)).sqrt().max(0.55);
        out.active = true;
        for j in 0..n {
            let (r, i) = (base[j], base[n + j]);
            let dr = f * d[j] - r + self.residual[j];
            let di = f * d[n + j] - i + self.residual[n + j];
            // Tikhonov regularization on modes carrying little of the
            // hammer energy. Cap the *change*, including phase, at 0.8.
            let omega = val(w + j);
            let denom = r * r + i * i + e * 1e-6 / (omega * omega);
            let dx = (dr * r + di * i) / denom;
            let dy = (di * r - dr * i) / denom;
            let norm2 = dx * dx + dy * dy;
            if norm2.is_finite() {
                let g = if norm2 > 0.64 { 0.8 / norm2.sqrt() } else { 1. };
                out.ratios[j] = [(gain * (1. + dx * g)) as f32, (gain * dy * g) as f32];
            }
            let [rx, ry] = out.ratios[j];
            let (cx, cy) = (rx as f64 - 1., ry as f64);
            self.residual[j] = dr - (cx * r - cy * i);
            self.residual[n + j] = di - (cy * r + cx * i);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hammer_return_depends_on_touch_and_release_without_choking_the_attack() {
        let action = Recovery {
            previous_velocity: 1.0,
            key_up: 4_320,
            contact_s: 0.00012,
        };
        let short = action.travel(0.1, 4_800, 48_000.0);
        let light = Recovery { previous_velocity: 0.2, ..action };
        let early = Recovery { key_up: 480, ..action };
        assert!((0.78..1.0).contains(&short));
        assert!(light.travel(0.1, 4_800, 48_000.0) > short);
        assert!(early.travel(0.1, 4_800, 48_000.0) > short);
        assert_eq!(action.travel(1.0, 48_000, 48_000.0), 1.0);
        let low = action.impulse(short.sqrt(), std::f64::consts::TAU * 130.0);
        let high = action.impulse(short.sqrt(), std::f64::consts::TAU * 3_500.0);
        assert!(high < low && high > 0.8 && low < 1.0);
    }

    #[test]
    fn recovery_changes_only_a_real_repeat_and_resets_on_a_new_key() {
        let action = Some(Recovery {
            previous_velocity: 0.9,
            key_up: 6_000,
            contact_s: 0.00012,
        });
        let mut fresh = State::new();
        assert!(!fresh.hit(48, 0.9, 0, 0, 48_000.0, action).active);
        let hit = |mut state: State, frame, recovery| {
            state.hit(48, 0.65, frame, 0, 48_000.0, recovery)
        };
        assert!(!hit(fresh, 0, action).active);
        let repeat = hit(fresh, 7_680, action);
        assert!(repeat.active);
        assert_ne!(repeat.ratios, hit(fresh, 7_680, None).ratios);
        assert_eq!(repeat.ratios, hit(fresh, 7_680, action).ratios);
        assert_eq!(hit(fresh, 48_000, action).ratios, hit(fresh, 48_000, None).ratios);
        assert!(!fresh.hit(49, 0.65, 7_680, 0, 48_000.0, action).active);
    }
}
