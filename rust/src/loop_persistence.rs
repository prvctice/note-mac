//! Loop autosave/restore policy. Platform hosts retain records, timers and I/O.
//! A single ordered executor completes each admitted write before starting the
//! next; admission and start order are checked here without owning host futures.
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Ignore = 0,
    Defer = 1,
    Schedule = 2,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteKind {
    Put = 1,
    Remove = 2,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write {
    pub ticket: u32,
    pub kind: WriteKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    TooLarge,
    TicketsExhausted,
    WriteOrder,
}
#[derive(Default)]
pub struct LoopPersistence {
    ready: bool,
    pending: bool,
    restoring: bool,
    unreadable: bool,
    timer: bool,
    next_ticket: u32,
    writes: VecDeque<Write>,
}
impl LoopPersistence {
    pub fn changed(&mut self) -> Change {
        if self.restoring {
            Change::Ignore
        } else if !self.ready {
            self.pending = true;
            Change::Defer
        } else {
            Change::Schedule
        }
    }
    pub fn timer_pending(&self) -> bool {
        self.timer
    }
    /// Called only after the host timer factory returns, including synchronous
    /// timer callbacks. The returned handle may overwrite a callback's clear.
    pub fn timer_installed(&mut self, present: bool) {
        self.timer = present;
    }
    pub fn begin_write(&mut self) -> bool {
        self.timer = false;
        self.pending = false;
        !self.unreadable
    }
    /// Validation is the existing Rust loop-format service. Its result belongs
    /// to this already-entered capture: do not recheck unreadable after callbacks.
    pub fn admit_write(&mut self, has_record: bool, valid: bool) -> Result<Write, Error> {
        if has_record && !valid {
            return Err(Error::TooLarge);
        }
        let ticket = self
            .next_ticket
            .checked_add(1)
            .ok_or(Error::TicketsExhausted)?;
        let write = Write {
            ticket,
            kind: if has_record {
                WriteKind::Put
            } else {
                WriteKind::Remove
            },
        };
        self.next_ticket = ticket;
        self.writes.push_back(write);
        Ok(write)
    }
    pub fn start_write(&mut self, ticket: u32) -> Result<WriteKind, Error> {
        if self.writes.front().is_none_or(|w| w.ticket != ticket) {
            return Err(Error::WriteOrder);
        }
        Ok(self.writes.pop_front().expect("checked write").kind)
    }
    /// Evaluate before the host reads looper.state. A reentrant state getter
    /// must not retroactively change this already observed admission decision.
    pub fn restore_can_read_state(&self, has_record: bool) -> bool {
        has_record && !self.pending
    }
    pub fn load_started(&mut self) {
        self.restoring = true;
    }
    // This is deliberately a boolean, as in the original nested synchronous load.
    pub fn load_finished(&mut self) {
        self.restoring = false;
    }
    pub fn restore_failed(&mut self) {
        self.unreadable = true;
    }
    pub fn restore_finished(&mut self) -> bool {
        self.ready = true;
        self.pending
    }
    pub fn queued_writes(&self) -> usize {
        self.writes.len()
    }
}

mod abi {
    use super::*;
    use std::{cell::RefCell, collections::BTreeMap};
    #[derive(Default)]
    struct Registry {
        next: u32,
        owners: BTreeMap<u32, LoopPersistence>,
    }
    thread_local! {static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());}
    #[unsafe(no_mangle)]
    pub extern "C" fn note_loop_persistence_version() -> u32 {
        1
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_loop_persistence_new() -> u32 {
        REGISTRY.with_borrow_mut(|r| {
            let Some(id) = r.next.checked_add(1) else {
                return 0;
            };
            r.next = id;
            r.owners.insert(id, LoopPersistence::default());
            id
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_loop_persistence_free(id: u32) {
        REGISTRY.with_borrow_mut(|r| {
            r.owners.remove(&id);
        });
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn note_loop_persistence_live() -> u32 {
        REGISTRY.with_borrow(|r| r.owners.len() as u32)
    }
    /// All arguments/outputs are scalar; no native borrow crosses a callback.
    /// 1 change; 2 timer?; 3 installed; 4 begin write; 5 admit; 6 start;
    /// 7 restore candidate; 8/9 load enter/exit; 10 read failed; 11 ready; 12 queued.
    #[unsafe(no_mangle)]
    pub extern "C" fn note_loop_persistence_command(id: u32, op: u32, a: f64, b: f64) -> f64 {
        let flag = |n| match n {
            0.0 => Some(false),
            1.0 => Some(true),
            _ => None,
        };
        REGISTRY.with_borrow_mut(|r| {
            let Some(p) = r.owners.get_mut(&id) else {
                return -1.0;
            };
            match op {
                1 => p.changed() as u32 as f64,
                2 => u8::from(p.timer_pending()) as f64,
                3 => {
                    let Some(v) = flag(a) else {
                        return -3.0;
                    };
                    p.timer_installed(v);
                    0.0
                }
                4 => u8::from(p.begin_write()) as f64,
                5 => {
                    let (Some(has), Some(valid)) = (flag(a), flag(b)) else {
                        return -3.0;
                    };
                    match p.admit_write(has, valid) {
                        Ok(w) => w.ticket as f64,
                        Err(Error::TooLarge) => 0.0,
                        Err(_) => -4.0,
                    }
                }
                6 => {
                    if !a.is_finite() || a < 1.0 || a > u32::MAX as f64 || a.fract() != 0.0 {
                        return -3.0;
                    }
                    p.start_write(a as u32).map_or(-5.0, |k| k as u32 as f64)
                }
                7 => {
                    let Some(v) = flag(a) else {
                        return -3.0;
                    };
                    u8::from(p.restore_can_read_state(v)) as f64
                }
                8 => {
                    p.load_started();
                    0.0
                }
                9 => {
                    p.load_finished();
                    0.0
                }
                10 => {
                    p.restore_failed();
                    0.0
                }
                11 => u8::from(p.restore_finished()) as f64,
                12 => p.queued_writes() as f64,
                _ => -2.0,
            }
        })
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn strict_abi_and_terminal_nonreused_owners() {
            let a = note_loop_persistence_new();
            assert!(a > 0);
            assert_eq!(note_loop_persistence_command(a, 3, f64::NAN, 0.0), -3.0);
            assert_eq!(note_loop_persistence_command(a, 5, 0.0, 2.0), -3.0);
            assert_eq!(note_loop_persistence_command(a, 6, 1.5, 0.0), -3.0);
            assert_eq!(note_loop_persistence_command(a, 999, 0.0, 0.0), -2.0);
            note_loop_persistence_free(a);
            note_loop_persistence_free(a);
            assert_eq!(note_loop_persistence_command(a, 1, 0.0, 0.0), -1.0);
            let b = note_loop_persistence_new();
            assert!(b > a);
            note_loop_persistence_free(b);
        }
        #[test]
        fn scalar_commands_execute_the_same_policy() {
            let id = note_loop_persistence_new();
            let call = |op, a, b| note_loop_persistence_command(id, op, a, b);
            assert_eq!(call(1, 0.0, 0.0), 1.0);
            assert_eq!(call(7, 1.0, 0.0), 0.0);
            assert_eq!(call(11, 0.0, 0.0), 1.0);
            assert_eq!(call(1, 0.0, 0.0), 2.0);
            assert_eq!(call(3, 1.0, 0.0), 0.0);
            assert_eq!(call(2, 0.0, 0.0), 1.0);
            assert_eq!(call(4, 0.0, 0.0), 1.0);
            let put = call(5, 1.0, 1.0);
            let remove = call(5, 0.0, 0.0);
            assert_eq!(call(12, 0.0, 0.0), 2.0);
            assert_eq!(call(6, remove, 0.0), -5.0);
            assert_eq!(call(6, put, 0.0), 1.0);
            assert_eq!(call(6, remove, 0.0), 2.0);
            call(8, 0.0, 0.0);
            assert_eq!(call(1, 0.0, 0.0), 0.0);
            call(9, 0.0, 0.0);
            call(10, 0.0, 0.0);
            assert_eq!(call(4, 0.0, 0.0), 0.0);
            note_loop_persistence_free(id);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_before_restore_win_and_load_changes_are_suppressed() {
        let mut p = LoopPersistence::default();
        assert_eq!(p.changed(), Change::Defer);
        assert!(!p.restore_can_read_state(true));
        assert!(p.restore_finished());
        assert_eq!(p.changed(), Change::Schedule);
        p.load_started();
        assert_eq!(p.changed(), Change::Ignore);
        p.load_finished();
        assert_eq!(p.changed(), Change::Schedule);
    }
    #[test]
    fn unreadable_store_stays_protected_after_later_success() {
        let mut p = LoopPersistence::default();
        p.restore_failed();
        p.restore_finished();
        assert_eq!(p.changed(), Change::Schedule);
        p.timer_installed(true);
        assert!(!p.begin_write());
        assert!(!p.timer_pending());
        p.restore_finished();
        assert!(!p.begin_write());
    }
    #[test]
    fn synchronous_timer_assignment_remains_late() {
        let mut p = LoopPersistence::default();
        p.restore_finished();
        p.changed();
        assert!(p.begin_write());
        assert!(!p.timer_pending());
        p.timer_installed(true);
        assert!(p.timer_pending());
    }
    #[test]
    fn captured_writes_keep_order_and_errors_do_not_poison_later_admission() {
        let mut p = LoopPersistence::default();
        assert_eq!(p.admit_write(true, false), Err(Error::TooLarge));
        let a = p.admit_write(true, true).unwrap();
        let b = p.admit_write(false, false).unwrap();
        assert_eq!(p.start_write(b.ticket), Err(Error::WriteOrder));
        assert_eq!(p.queued_writes(), 2);
        assert_eq!(p.start_write(a.ticket), Ok(WriteKind::Put));
        assert_eq!(p.start_write(b.ticket), Ok(WriteKind::Remove));
        assert_eq!(p.start_write(a.ticket), Err(Error::WriteOrder));
        assert_eq!(p.queued_writes(), 0);
    }
    #[test]
    fn already_observed_restore_decision_is_not_a_late_pending_recheck() {
        let mut p = LoopPersistence::default();
        let eligible = p.restore_can_read_state(true);
        p.changed();
        assert!(eligible);
        p.load_started();
        assert_eq!(p.changed(), Change::Ignore);
        p.load_finished();
        assert!(p.restore_finished());
    }
    #[test]
    fn failure_during_snapshot_does_not_retract_entered_write() {
        let mut p = LoopPersistence::default();
        assert!(p.begin_write());
        p.restore_failed();
        let write = p.admit_write(true, true).unwrap();
        assert_eq!(p.start_write(write.ticket), Ok(WriteKind::Put));
        assert!(!p.begin_write());
    }
}
