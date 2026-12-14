//! The original analyser meter: latest 2,048 mono samples, peak and RMS in dBFS.
//! Storage is prepared before rendering. Enabling is lazy/idempotent; once
//! connected, history keeps advancing even when a host stops reading the meter.
pub const WINDOW: usize = 2048;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub peak: f64,
    pub rms: f64,
}
impl Default for Reading {
    fn default() -> Self {
        Self {
            peak: f64::NEG_INFINITY,
            rms: f64::NEG_INFINITY,
        }
    }
}
pub struct Meter {
    samples: [f32; WINDOW],
    cursor: usize,
    enabled: bool,
}
impl Default for Meter {
    fn default() -> Self {
        Self {
            samples: [0.0; WINDOW],
            cursor: 0,
            enabled: false,
        }
    }
}
impl Meter {
    pub fn enable(&mut self) {
        self.enabled = true;
    }
    pub fn process(&mut self, stereo: [f32; 2]) {
        if self.enabled {
            self.samples[self.cursor] = (stereo[0] + stereo[1]) * 0.5;
            self.cursor = (self.cursor + 1) % WINDOW;
        }
    }
    pub fn read(&self) -> Reading {
        let mut peak = 0.0_f64;
        let mut sum = 0.0_f64;
        // The browser reads chronological samples. Preserve the addition order
        // across ring wrap rather than keeping a drifting rolling sum.
        for &sample in self.samples[self.cursor..]
            .iter()
            .chain(&self.samples[..self.cursor])
        {
            let x = f64::from(sample).abs();
            peak = peak.max(x);
            sum += x * x;
        }
        let db = |x: f64| {
            if x > 0.0 {
                20.0 * libm::log10(x)
            } else {
                f64::NEG_INFINITY
            }
        };
        Reading {
            peak: db(peak),
            rms: db((sum / WINDOW as f64).sqrt()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_downmix_window_expiry_and_lazy_activation_match_the_analyser() {
        let mut m = Meter::default();
        for _ in 0..WINDOW {
            m.process([1.0; 2]);
        }
        assert_eq!(m.read(), Reading::default());
        m.enable();
        m.process([1.0, -1.0]);
        assert_eq!(m.read(), Reading::default());
        m.process([0.5, 0.25]);
        let one = m.read();
        assert_eq!(one.peak, 20.0 * 0.375_f64.log10());
        assert_eq!(one.rms, 20.0 * (0.375 / (WINDOW as f64).sqrt()).log10());
        m.enable();
        assert_eq!(m.read(), one, "opening again must not clear history");
        for _ in 0..WINDOW - 1 {
            m.process([0.0; 2]);
        }
        assert_eq!(m.read(), one);
        m.process([0.0; 2]);
        assert_eq!(m.read(), Reading::default());
    }
    #[test]
    fn chronological_rms_agrees_after_multiple_wraps() {
        let mut m = Meter::default();
        m.enable();
        let samples = (0..WINDOW * 4 + 37)
            .map(|i| ((i * 17 % 193) as f32 - 96.0) / 128.0)
            .collect::<Vec<_>>();
        for &x in &samples {
            m.process([x, x]);
        }
        let tail = &samples[samples.len() - WINDOW..];
        let sum = tail.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        assert_eq!(m.read().rms, 20.0 * (sum / WINDOW as f64).sqrt().log10());
    }
}
