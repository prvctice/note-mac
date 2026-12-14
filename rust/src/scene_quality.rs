//! Browser numeric boundary for the portable visual quality model. Native hosts
//! use these re-exported typed models directly; handles exist only in this ABI.
pub use note_visuals::quality::*;
use std::{cell::RefCell, collections::BTreeMap};
struct ActiveOperation {
    owner: u32,
    operation: Operation,
    effect: Option<Effect>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    owners: BTreeMap<u32, Quality>,
    operations: BTreeMap<u32, ActiveOperation>,
}
impl Registry {
    fn next(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }
fn field(code: u32) -> Option<Field> {
    Some(match code {
        0 => Field::Warmup,
        1 => Field::Window,
        2 => Field::Gap,
        3 => Field::Minimum,
        4 => Field::Down,
        5 => Field::Up,
        6 => Field::Recover,
        7 => Field::Engage,
        8 => Field::Engaged,
        _ => return None,
    })
}
fn field_code(field: Field) -> u32 {
    match field {
        Field::Warmup => 0,
        Field::Window => 1,
        Field::Gap => 2,
        Field::Minimum => 3,
        Field::Down => 4,
        Field::Up => 5,
        Field::Recover => 6,
        Field::Engage => 7,
        Field::Engaged => 8,
    }
}
fn policy(kind: u32) -> Option<Policy> {
    match kind {
        0 => Some(Policy::automatic()),
        1 => Some(Policy::garden()),
        _ => None,
    }
}
#[no_mangle]
pub extern "C" fn note_quality_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_quality_policy(kind: u32, code: u32) -> f64 {
    match policy(kind).zip(field(code)).map(|(p, f)| p.read(f)) {
        Some(Reply::Number(v)) => v,
        Some(Reply::Bool(v)) => u8::from(v) as f64,
        _ => f64::NAN,
    }
}
#[no_mangle]
pub extern "C" fn note_quality_threshold(kind: u32, fast: u32, refresh: f64) -> f64 {
    policy(kind).map_or(f64::NAN, |p| {
        if fast != 0 { p.fast } else { p.slow }.evaluate(refresh)
    })
}
#[no_mangle]
pub extern "C" fn note_quality_fixed(off: u32, numeric: f64) -> f64 {
    fixed_scale(off != 0, numeric).unwrap_or(f64::NAN)
}
#[no_mangle]
pub extern "C" fn note_quality_new(max: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.next() else {
            return 0;
        };
        r.owners.insert(id, Quality::new(max));
        id
    })
}
#[no_mangle]
pub extern "C" fn note_quality_state(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&id)
            .map_or(f64::NAN, |q| match field {
                0 => q.scale(),
                1 => u8::from(q.engaged()) as f64,
                2 => q.refresh(),
                _ => f64::NAN,
            })
    })
}
#[no_mangle]
pub extern "C" fn note_quality_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(q) = r.owners.remove(&id) {
            q.dispose();
        }
        r.operations.retain(|_, operation| operation.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_quality_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.owners.len()
        } else {
            r.operations.len()
        }
    } as u32)
}
#[no_mangle]
pub extern "C" fn note_quality_operation(owner: u32, code: u32, dt: f64) -> u32 {
    let command = match code {
        0 => Command::Initialize,
        1 => Command::Step(dt),
        2 => Command::Restart,
        _ => return 0,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(q) = r.owners.get(&owner) else {
            return 0;
        };
        let operation = q.operation(command);
        let Some(id) = r.next() else {
            return 0;
        };
        r.operations.insert(
            id,
            ActiveOperation {
                owner,
                operation,
                effect: None,
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_quality_advance(id: u32, kind: u32, value: f64) -> u32 {
    let reply = match kind {
        0 => Reply::None,
        1 => Reply::Number(value),
        2 => Reply::Bool(value != 0.0),
        _ => return 99,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(active) = r.operations.get_mut(&id) else {
            return 99;
        };
        active.effect = None;
        match active.operation.advance(reply) {
            Ok(Progress::Done(changed)) => 100 + u32::from(changed),
            Err(_) => 99,
            Ok(Progress::Effect(effect)) => {
                active.effect = Some(effect);
                match effect {
                    Effect::Read(_) => 1,
                    Effect::Constrained => 2,
                    Effect::Hidden => 3,
                    Effect::Slow => 4,
                    Effect::Fast => 5,
                }
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn note_quality_field(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|a| a.effect)
            .map_or(u32::MAX, |e| match e {
                Effect::Read(f) => field_code(f),
                _ => u32::MAX,
            })
    })
}
#[no_mangle]
pub extern "C" fn note_quality_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_never_wraps_or_reuses_owner_identity() {
        let mut r = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(r.next(), Some(u32::MAX));
        assert_eq!(r.next(), None);
        assert_eq!(r.next(), None);
    }
    #[test]
    fn freeing_owner_releases_all_suspended_operations() {
        let q = note_quality_new(1.0);
        let a = note_quality_operation(q, 0, 0.0);
        let b = note_quality_operation(q, 1, 0.01);
        assert_eq!(note_quality_advance(a, 0, 0.0), 1);
        note_quality_free(q);
        assert_eq!(note_quality_advance(a, 1, 3.0), 99);
        assert_eq!(note_quality_advance(b, 0, 0.0), 99);
        assert!(note_quality_state(q, 0).is_nan());
        note_quality_free(q);
    }
}
