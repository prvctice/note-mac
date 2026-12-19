//! Studio Piano. Prepare its strike response on the library thread.
//! The original table is immutable. No additional oscillators or audio filters.
use super::{Tables, HAMMER_NODES};

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) fn prepare(base: &Tables) -> Result<Tables, String> {
    let mut keys = base.keys().to_vec();
    let reference = base.reference_velocity();
    for key in &mut keys {
        let e = key.excitation;
        let register = smooth((f64::from(key.midi) - 38.) / 40.);
        // Voice each hammer according to the key's own upper partials at
        // forte. Estimate string power after 20 ms, before the room, panning
        // and board. Smooth band edges avoid a jump across adjacent keys.
        // No reference recording, note list or chord detection is involved.
        let forte_db = f64::from(e.slope_db) * (0.88 - f64::from(reference));
        let mut upper = 0.;
        let mut body = 0.;
        for p in &key.partials {
            let hz = f64::from(p.hz);
            let db = f64::from(p.level_db)
                + f64::from(p.velocity_db) * (0.88 - f64::from(reference))
                + e.spectrum_db(hz, e.contact_at(forte_db))
                - e.spectrum_db(hz, f64::from(e.contact_s));
            let power = libm::pow(10., db / 10.)
                * p.modes[..usize::from(p.mode_count)]
                    .iter()
                    .map(|m| f64::from(m.gain).powi(2) * libm::exp(-0.27631 / f64::from(m.t60)))
                    .sum::<f64>();
            let high = smooth((hz - 2700.) / 600.);
            upper += high * (1. - smooth((hz - 8100.) / 1800.)) * power;
            body += (1. - high) * power;
        }
        let balance = 10. * libm::log10((upper + 1e-16) / (body + 1e-16));
        let edge = smooth((balance + 25.) / 9.) * (1. - smooth((f64::from(key.midi) - 85.) / 13.));
        // Spread the existing unit-area force pulse driving the short body
        // transient. Keep the string frequencies, hammer arrival and room.
        key.knock.pulse_seconds *= (1. + (0.025 + 0.075 * register) * edge) as f32;

        // The original contact gets extremely narrow on loud treble hits.
        // Model the load shared by layers of felt. A compliant layer retains
        // a minimum time spread (variances add), while some impulse still
        // reaches the strings directly. The split and width are voicing
        // choices, not measured material constants. Mix force amplitudes.
        let f0 = f64::from(key.partials[0].hz);
        let grid = &mut key.hammer.gains_db;
        grid.resize(key.partials.len() * HAMMER_NODES, 0.);
        for node in 0..HAMMER_NODES {
            let v = (node + 1) as f64 / HAMMER_NODES as f64;
            let impulse = f64::from(e.slope_db) * (v - f64::from(reference));
            let contact = e.contact_at(impulse);
            let load = smooth((v - 0.20) / 0.67);
            let spread = (17. + 5. * register) * 1e-6;
            let felt = libm::sqrt(contact * contact + spread * spread);
            let share = (0.26 + 0.26 * register) * load * edge;
            // A more resilient inner layer supplies some articulation where
            // the key already has few strong upper partials. Its contribution
            // grows with compression. Never boost the bright keys.
            let core = 0.22 * load * (1. - edge);
            let firm = contact * 0.89;
            let response = |hz: f64| {
                let delta = e.spectrum_db(hz, felt) - e.spectrum_db(hz, contact);
                let inner = e.spectrum_db(hz, firm) - e.spectrum_db(hz, contact);
                20. * libm::log10(
                    1. + share * (libm::pow(10., delta / 20.) - 1.)
                        + core * (libm::pow(10., inner / 20.) - 1.),
                )
            };
            let fundamental = response(f0);
            for (j, partial) in key.partials.iter().enumerate() {
                let hz = f64::from(partial.hz);
                let original = impulse + e.spectrum_db(hz, contact)
                    - e.spectrum_db(hz, f64::from(e.contact_s));
                // Protect the fundamental and the low chord body. Leave the
                // high, faint partials audible even on the hardest strike.
                let weight = smooth((hz - 650.) / 1350.);
                let change = (response(hz) - fundamental).clamp(-2.5, 0.60);
                grid[j * HAMMER_NODES + node] = (original + change * weight) as f32;
            }
        }
    }
    let mut tables = Tables::new(reference, keys).map_err(|e| format!("Studio Piano: {e:?}"))?;
    tables.overtone = true;
    Ok(tables)
}
