//! Shared musical response for visuals. Numeric note/pulse IDs use JavaScript's
//! SameValueZero equality; held notes retain insertion order, including retriggers.
//! Press may grow storage. Step, release and clear allocate nothing.
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Value {
    pub attack: f64,
    pub sustain: f64,
    pub phrase: f64,
    pub energy: f64,
    pub chord: f64,
}
#[derive(Clone, Copy, Debug)]
struct Held {
    id: f64,
    velocity: f64,
    age: f64,
}
#[derive(Debug, Default)]
pub struct Expression {
    held: Vec<Held>,
    attack: f64,
    phrase: f64,
    sustain: f64,
    energy: f64,
    value: Value,
}
fn same_id(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}
// f64::min/max intentionally ignore one NaN. The established expression instead
// propagates invalid numeric input, just as Math.min/Math.max do in the website.
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
fn clamp(value: f64, ceiling: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else {
        min(ceiling, value)
    }
}
impl Expression {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn held_len(&self) -> usize {
        self.held.len()
    }
    /// Last published frame. Press/release/clear change the inputs; step publishes.
    pub fn value(&self) -> &Value {
        &self.value
    }
    pub fn press(&mut self, id: f64, velocity: f64) {
        let velocity = clamp(velocity, 1.0);
        let note = Held {
            id: if id == 0.0 { 0.0 } else { id },
            velocity,
            age: 0.0,
        };
        if let Some(held) = self.held.iter_mut().find(|held| same_id(held.id, id)) {
            *held = note;
        } else {
            self.held.push(note);
        }
        self.attack = min(1.0, self.attack + velocity.powf(1.65) * 0.85);
    }
    pub fn release(&mut self, id: f64) {
        if let Some(index) = self.held.iter().position(|held| same_id(held.id, id)) {
            self.held.remove(index);
        }
    }
    /// End all held inputs. Attack, phrase, sustain and energy keep their tails.
    pub fn clear(&mut self) {
        self.held.clear();
    }
    /// Advance one frame without allocation and retain the value in this owner.
    pub fn step(&mut self, dt: f64) -> &Value {
        let dt = clamp(dt, 0.1);
        let mut power = 0.0;
        for note in &mut self.held {
            note.age += dt;
            power +=
                note.velocity * note.velocity * (0.65 + 0.35 * (1.0 - (-note.age * 2.0).exp()));
        }
        let target = 0.62 * (1.0 - (-power * 0.75).exp());
        self.sustain += (target - self.sustain)
            * (1.0 - (-dt * if target > self.sustain { 3.0 } else { 2.1 }).exp());
        self.phrase = max(self.attack * 0.55, self.phrase * (-dt * 1.25).exp());
        self.attack *= (-dt * 5.5).exp();
        let drive = min(1.0, self.attack + self.sustain + self.phrase * 0.32);
        self.energy += (drive - self.energy)
            * (1.0 - (-dt * if drive > self.energy { 22.0 } else { 2.4 }).exp());
        self.value = Value {
            attack: self.attack,
            sustain: self.sustain,
            phrase: self.phrase,
            energy: self.energy,
            chord: min(1.0, max(0.0, self.held.len() as f64 - 1.0) / 3.0),
        };
        &self.value
    }
}

#[derive(Default)]
struct Registry {
    next: u32,
    states: BTreeMap<u32, Expression>,
}
thread_local! { static STATES: RefCell<Registry> = RefCell::new(Registry::default()); }
#[no_mangle]
pub extern "C" fn note_expression_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_expression_new() -> u32 {
    STATES.with(|states| {
        let mut states = states.borrow_mut();
        states.next = states
            .next
            .checked_add(1)
            .expect("expression handles exhausted");
        let id = states.next;
        states.states.insert(id, Expression::new());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_expression_free(id: u32) {
    STATES.with(|states| {
        states.borrow_mut().states.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_expression_press(id: u32, note: f64, velocity: f64) {
    STATES.with(|states| {
        if let Some(state) = states.borrow_mut().states.get_mut(&id) {
            state.press(note, velocity);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_expression_release(id: u32, note: f64) {
    STATES.with(|states| {
        if let Some(state) = states.borrow_mut().states.get_mut(&id) {
            state.release(note);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_expression_clear(id: u32) {
    STATES.with(|states| {
        if let Some(state) = states.borrow_mut().states.get_mut(&id) {
            state.clear();
        }
    });
}
#[no_mangle]
pub extern "C" fn note_expression_step(id: u32, dt: f64) {
    STATES.with(|states| {
        if let Some(state) = states.borrow_mut().states.get_mut(&id) {
            state.step(dt);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_expression_value(id: u32, field: u32) -> f64 {
    STATES.with(|states| {
        states.borrow().states.get(&id).map_or(f64::NAN, |state| {
            let value = state.value();
            match field {
                0 => value.attack,
                1 => value.sustain,
                2 => value.phrase,
                3 => value.energy,
                4 => value.chord,
                _ => f64::NAN,
            }
        })
    })
}
#[no_mangle]
pub extern "C" fn note_expression_held(id: u32) -> u32 {
    STATES.with(|states| {
        states
            .borrow()
            .states
            .get(&id)
            .map_or(0, |state| state.held_len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_expression_live_states() -> u32 {
    STATES.with(|states| states.borrow().states.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retrigger_resets_age_and_preserves_insertion_order() {
        let mut state = Expression::new();
        for id in [3.0, 1.0, 2.0] {
            state.press(id, 0.5);
        }
        state.step(0.05);
        state.press(1.0, 0.9);
        assert_eq!(
            state.held.iter().map(|n| n.id).collect::<Vec<_>>(),
            vec![3.0, 1.0, 2.0]
        );
        assert_eq!(state.held[1].age, 0.0);
        assert_eq!(state.held[1].velocity, 0.9);
        assert_eq!(state.held[0].age, 0.05);
        state.release(1.0);
        state.press(1.0, 0.3);
        assert_eq!(
            state.held.iter().map(|n| n.id).collect::<Vec<_>>(),
            vec![3.0, 2.0, 1.0]
        );
    }
    #[test]
    fn numeric_ids_use_same_value_zero() {
        let mut state = Expression::new();
        state.press(-0.0, 0.2);
        state.press(0.0, 0.8);
        state.press(f64::NAN, 0.4);
        state.press(-f64::NAN, 0.5);
        state.press(f64::INFINITY, 0.1);
        state.press(f64::NEG_INFINITY, 0.1);
        assert_eq!(state.held_len(), 4);
        state.release(f64::NAN);
        state.release(-0.0);
        assert_eq!(state.held_len(), 2);
    }
    #[test]
    fn clear_keeps_tails_and_only_step_publishes() {
        let mut state = Expression::new();
        state.press(60.0, 1.0);
        assert_eq!(*state.value(), Value::default());
        for _ in 0..100 {
            state.step(1.0 / 60.0);
        }
        let before = *state.value();
        state.clear();
        assert_eq!(*state.value(), before);
        assert!(state.step(1.0 / 60.0).energy > before.energy * 0.9);
        for _ in 0..1000 {
            state.step(1.0 / 60.0);
        }
        assert!(state.value().energy < 1e-10);
    }
    #[test]
    fn frames_reuse_held_storage_and_remain_bounded() {
        let mut state = Expression::new();
        for id in 0..256 {
            state.press(id as f64, 1.0);
        }
        let storage = state.held.as_ptr();
        let capacity = state.held.capacity();
        for _ in 0..10_000 {
            let value = state.step(0.1);
            assert!((0.0..=1.0).contains(&value.attack));
            assert!((0.0..=0.62).contains(&value.sustain));
            assert!((0.0..=0.55).contains(&value.phrase));
            assert!((0.0..=1.0).contains(&value.energy));
            assert_eq!(value.chord, 1.0);
        }
        state.clear();
        state.step(0.0);
        assert_eq!(state.held.as_ptr(), storage);
        assert_eq!(state.held.capacity(), capacity);
    }
    #[test]
    fn dt_limits_and_invalid_numeric_input_keep_existing_semantics() {
        let mut first = Expression::new();
        let mut second = Expression::new();
        first.press(1.0, f64::INFINITY);
        second.press(1.0, 1.0);
        assert_eq!(first.step(f64::INFINITY), second.step(0.1));
        assert_eq!(first.step(f64::NEG_INFINITY), second.step(0.0));
        assert!(first.step(f64::NAN).energy.is_nan());
        first.clear();
        assert!(first.step(0.1).energy.is_nan());
        assert_eq!(first.value().chord, 0.0);
    }
}
