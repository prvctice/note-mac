//! Water compatibility API and numeric host boundary.
//!
//! The shared typed solver lives in note-visuals. Native callers keep the
//! existing note_core::water API; browser ownership and wire codes stay here.
pub use note_visuals::water::*;

// The numeric ABI owns handles and scratch storage only. A portable Waves
// owner contains one Currents, with no second registry owner.
mod abi {
    use super::*;
    use std::{cell::RefCell, collections::BTreeMap};

    // Numeric field codes belong to this host ABI, not the portable solver.
    fn current_field(value: u32) -> Option<CurrentField> {
        Some(match value {
            0 => CurrentField::X,
            1 => CurrentField::Z,
            2 => CurrentField::NextX,
            3 => CurrentField::NextZ,
            4 => CurrentField::Pressure,
            5 => CurrentField::NextPressure,
            6 => CurrentField::Divergence,
            _ => return None,
        })
    }
    fn wave_field(value: u32) -> Option<WaveField> {
        Some(match value {
            0 => WaveField::Height,
            1 => WaveField::Previous,
            2 => WaveField::Next,
            3 => WaveField::Advected,
            4 => WaveField::AdvectedPrevious,
            _ => return None,
        })
    }
    enum Owner {
        Currents(Currents),
        Waves(Waves),
    }
    impl Owner {
        fn currents(&self) -> &Currents {
            match self {
                Self::Currents(c) => c,
                Self::Waves(w) => &w.currents,
            }
        }
        fn currents_mut(&mut self) -> &mut Currents {
            match self {
                Self::Currents(c) => c,
                Self::Waves(w) => &mut w.currents,
            }
        }
    }
    struct Registry {
        next: u32,
        owners: BTreeMap<u32, Owner>,
        scratch: [f64; 6],
    }
    impl Default for Registry {
        fn default() -> Self {
            Self {
                next: 1,
                owners: BTreeMap::new(),
                scratch: [0.0; 6],
            }
        }
    }
    thread_local! {static STATE:RefCell<Registry>=RefCell::new(Registry::default());}
    fn insert(owner: Owner) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let id = s.next;
            let Some(next) = id.checked_add(1) else {
                return 0;
            };
            s.next = next;
            s.owners.insert(id, owner);
            id
        })
    }
    fn n(value: f64) -> Option<usize> {
        if value.is_finite() && value >= 2.0 && value.fract() == 0.0 && value <= u32::MAX as f64 {
            Some(value as usize)
        } else {
            None
        }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_version() -> u32 {
        1
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_max_dimension() -> u32 {
        MAX_GRID_DIMENSION as u32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_new(kind: u32, dimension: f64, size: f64) -> u32 {
        let Some(n) = n(dimension) else { return 0 };
        let value = match kind {
            0 => Currents::new(size, n).map(Owner::Currents),
            1 => Waves::new(n, size).map(Owner::Waves),
            _ => return 0,
        };
        value.map_or(0, insert)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_free(id: u32) {
        STATE.with(|s| {
            s.borrow_mut().owners.remove(&id);
        });
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_live() -> u32 {
        STATE.with(|s| s.borrow().owners.len() as u32)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_field(id: u32, kind: u32, field: u32) -> *const f32 {
        STATE.with(|s| {
            let s = s.borrow();
            let Some(o) = s.owners.get(&id) else {
                return std::ptr::null();
            };
            if kind == 0 {
                current_field(field)
                    .map_or(std::ptr::null(), |f| o.currents().field(f).as_ptr())
            } else if kind == 1 {
                match o {
                    Owner::Waves(w) => wave_field(field)
                        .map_or(std::ptr::null(), |f| w.field(f).as_ptr()),
                    _ => std::ptr::null(),
                }
            } else {
                std::ptr::null()
            }
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_config(id: u32, kind: u32, size: f64, accumulator: f64) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(o) = s.owners.get_mut(&id) else {
                return 0;
            };
            if kind == 0 {
                o.currents_mut().size = size;
                1
            } else if kind == 1 {
                match o {
                    Owner::Waves(w) => {
                        w.size = size;
                        w.accumulator = accumulator;
                        1
                    }
                    _ => 0,
                }
            } else {
                0
            }
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_accumulator(id: u32) -> f64 {
        STATE.with(|s| match s.borrow().owners.get(&id) {
            Some(Owner::Waves(w)) => w.accumulator,
            _ => f64::NAN,
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_region(
        id: u32,
        kind: u32,
        x: f64,
        z: f64,
        radius: f64,
    ) -> *const f64 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(o) = s.owners.get(&id) else {
                return std::ptr::null();
            };
            let r = if kind == 0 {
                o.currents().push_region(x, z, radius)
            } else {
                match o {
                    Owner::Waves(w) => w.impulse_region(x, z, radius),
                    _ => return std::ptr::null(),
                }
            };
            s.scratch[..4].copy_from_slice(&[
                r.columns.start as f64,
                r.columns.end as f64,
                r.rows.start as f64,
                r.rows.end as f64,
            ]);
            s.scratch.as_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_push(
        id: u32,
        x: f64,
        z: f64,
        dx: f64,
        dz: f64,
        radius: f64,
    ) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(o) = s.owners.get_mut(&id) else {
                return 0;
            };
            o.currents_mut().push(x, z, dx, dz, radius);
            1
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_impulse(
        id: u32,
        x: f64,
        z: f64,
        strength: f64,
        radius: f64,
    ) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            match s.owners.get_mut(&id) {
                Some(Owner::Waves(w)) => {
                    w.impulse(x, z, strength, radius);
                    1
                }
                _ => 0,
            }
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_stir(id: u32, x: f64, z: f64, dx: f64, dz: f64) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            match s.owners.get_mut(&id) {
                Some(Owner::Waves(w)) => {
                    w.stir(x, z, dx, dz);
                    1
                }
                _ => 0,
            }
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_step(id: u32, kind: u32, dt: f64) -> i32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(o) = s.owners.get_mut(&id) else {
                return -1;
            };
            if kind == 0 {
                o.currents_mut().step(dt);
                1
            } else if kind == 1 {
                match o {
                    Owner::Waves(w) => i32::from(w.step(dt)),
                    _ => -1,
                }
            } else {
                -1
            }
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_sample_plan(
        dimension: f64,
        size: f64,
        x: f64,
        z: f64,
        world: u32,
    ) -> *const f64 {
        let n = n(dimension).unwrap_or(0);
        let p = if world == 0 {
            Sample::new(n, x, z)
        } else {
            Sample::world(n, size, x, z)
        };
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            for (i, index) in p.indices.iter().enumerate() {
                s.scratch[i] = index.map_or(f64::NAN, |i| i as f64);
            }
            s.scratch[4] = p.u;
            s.scratch[5] = p.v;
            s.scratch.as_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_sample_mix(a: f64, b: f64, c: f64, d: f64, u: f64, v: f64) -> f64 {
        Sample {
            indices: [None; 4],
            u,
            v,
        }
        .mix([a, b, c, d])
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_spring(
        x: f64,
        v: f64,
        target: f64,
        dt: f64,
        omega: f64,
    ) -> *const f64 {
        let p = SpringStep::new(SpringState { x, v }, target, dt, omega);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.scratch[..3].copy_from_slice(&[p.x, p.r, p.decay]);
            s.scratch.as_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_spring_velocity(
        v: f64,
        r: f64,
        decay: f64,
        dt: f64,
        omega: f64,
    ) -> f64 {
        SpringStep { x: 0.0, r, decay }.velocity(v, dt, omega)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_water_turn(v: f64, rate: f64, dt: f64, damping: f64) -> *const f64 {
        let p = TurnStep::new(v, rate, dt, damping);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.scratch[..2].copy_from_slice(&[p.distance, p.velocity]);
            s.scratch.as_ptr()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_surfaces_and_borrowed_current() {
        let mut a = Waves::new(16, 14.0).unwrap();
        let b = Waves::new(16, 14.0).unwrap();
        a.impulse(0.0, 0.0, 0.14, 1.0);
        a.stir(0.0, 0.0, 0.18, 0.0);
        assert!(a.field(WaveField::Height).iter().any(|&v| v != 0.0));
        assert!(b.field(WaveField::Height).iter().all(|&v| v == 0.0));
        assert!(a.currents.sample_x(0.0, 0.0) > 0.0);
        assert_eq!(b.currents.sample_x(0.0, 0.0), 0.0);
    }
    #[test]
    fn grids_swap_without_allocating_or_losing_edge_writes() {
        let mut w = Waves::new(12, 14.0).unwrap();
        let initial = w.field(WaveField::Height).as_ptr();
        let next = w.field(WaveField::Next).as_ptr();
        w.field_mut(WaveField::Next)[0] = 0.125;
        w.field_mut(WaveField::Advected)[0] = 0.25;
        assert!(!w.step(0.0));
        assert!(w.step(1.0 / 60.0));
        assert_eq!(w.field(WaveField::Height).as_ptr(), next);
        assert_eq!(w.field(WaveField::Height)[0], 0.125);
        assert_eq!(w.field(WaveField::Previous)[0], 0.25);
        w.step(1.0 / 60.0);
        assert_eq!(w.field(WaveField::Height).as_ptr(), initial);
    }
    #[test]
    fn bounded_frame_accumulation_and_mutable_samples() {
        let mut w = Waves::new(4, 2.0).unwrap();
        assert!(!w.step(1.0 / 120.0));
        assert!(w.step(1.0 / 120.0));
        let p = w.field(WaveField::Height).as_ptr();
        w.step(10.0);
        assert_ne!(w.field(WaveField::Height).as_ptr(), p);
        assert!(w.accumulator < 1.0 / 60.0);
        w.field_mut(WaveField::Height).fill(0.5);
        assert_eq!(w.sample(-100.0, 100.0), 0.5);
        assert!(w.sample(f64::NAN, 0.0).is_nan());
    }
    #[test]
    fn stable_springs_and_independent_angular_momentum() {
        let mut a = SpringState::default();
        let mut b = a;
        for _ in 0..60 {
            spring(&mut a, 1.0, 1.0 / 60.0, 4.0);
        }
        for _ in 0..120 {
            spring(&mut b, 1.0, 1.0 / 120.0, 4.0);
        }
        assert!((a.x - b.x).abs() < 1e-12);
        assert!(a.x > 0.0 && a.x < 1.0);
        let mut turn = SpringState { x: 2.3, v: 0.0 };
        for _ in 0..600 {
            drift_turn(&mut turn, 0.04, 1.0 / 60.0, 0.7);
        }
        assert!(turn.x > 2.6);
        let old = turn.v;
        drift_turn(&mut turn, -10.0, 1.0 / 60.0, 0.7);
        assert!(turn.v > 0.0 && turn.v < old);
    }
    #[test]
    fn constructor_rejects_unsafe_shapes() {
        for n in [0, 1, MAX_GRID_DIMENSION + 1, usize::MAX] {
            assert!(matches!(Waves::new(n, 14.0), Err(Error::Dimensions)));
        }
        for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(Currents::new(size, 4), Err(Error::Dimensions)));
        }
    }
    #[test]
    fn abi_parent_owns_current_and_frees_idempotently() {
        let before = abi::note_water_live();
        let id = abi::note_water_new(1, 8.0, 14.0);
        assert_ne!(id, 0);
        assert_eq!(abi::note_water_live(), before + 1);
        assert!(!abi::note_water_field(id, 0, CurrentField::X as u32).is_null());
        assert!(!abi::note_water_field(id, 1, WaveField::Height as u32).is_null());
        abi::note_water_free(id);
        abi::note_water_free(id);
        assert_eq!(abi::note_water_live(), before);
        assert!(abi::note_water_field(id, 0, 0).is_null());
        assert_eq!(abi::note_water_step(id, 1, 0.01), -1);
        assert_eq!(
            abi::note_water_new(1, (MAX_GRID_DIMENSION + 1) as f64, 14.0),
            0
        );
        assert_eq!(abi::note_water_live(), before);
    }
    #[test]
    fn impulse_region_covers_fractional_zero_radius_and_preserves_edges() {
        let mut fractional = Waves::new(8, 14.0).unwrap();
        let area = fractional.impulse_region(0.0, 0.0, 0.0);
        assert_eq!(area.columns, 3..4);
        assert_eq!(area.rows, 3..4);
        fractional.impulse(0.0, 0.0, 0.1, 0.0);
        assert!(fractional.field(WaveField::Height)[27].is_nan());
        assert_eq!(fractional.field(WaveField::Height)[0], 0.0);
        let mut integer = Waves::new(9, 14.0).unwrap();
        let area = integer.impulse_region(0.0, 0.0, 0.0);
        assert!(area.columns.is_empty() && area.rows.is_empty());
        integer.impulse(0.0, 0.0, 0.1, 0.0);
        assert!(integer.field(WaveField::Height).iter().all(|&v| v == 0.0));
    }
}
