//! What each of NOTE's own engine threads is to the scheduler (macOS
//! quality of service). The audio callback runs on CoreAudio's real-time IO
//! thread and needs nothing from here; these are the ordinary threads
//! around it, each given the class its work needs so that the ones the
//! music waits on are preempted less and the ones that must never compete
//! with it yield.
//!
//! | Thread | Class | Why |
//! |---|---|---|
//! | `note-control` | [`ThreadClass::Interactive`] | Schedules every note start (a 12 ms lead) and drains the renderer's rings: if it is preempted past the lead a note is late. |
//! | `note-audio-takes` | [`ThreadClass::Initiated`] | Writes takes to disk: it must keep up with a 5 s ring, but it never needs a note's punctuality, so it sits below the control thread. Not utility: macOS throttles utility I/O, and a throttled writer drops take audio. |
//! | `note-audio-sync` | [`ThreadClass::Initiated`] | Puts a take on the drive while it records, so a slow drive never holds the take writer; the take's end waits for it. |
//! | `note-library` | [`ThreadClass::Initiated`] | Watches the library folder and decodes the instrument the person just chose: they wait for it, so it sits beside the take writer, below the control thread. Utility was tried and starved it: under a loaded machine (the full test suite) a chosen sampled instrument took over 5 s to load (`choosing_a_parked_sampled_instrument_loads_it_at_once`). |
//! | `note-audio-import` | [`ThreadClass::Utility`] | Reads and stretches audio files while the song plays and records. |
//! | export workers | [`ThreadClass::Utility`] | A bounce runs as fast as it can; it must not take cores from the live control thread if the person plays meanwhile. |
//!
//! A class is a request, not a guarantee: setting it never fails the
//! thread's work (elsewhere than macOS it does nothing).

/// A thread's quality of service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadClass {
    /// `QOS_CLASS_USER_INTERACTIVE`: work the person is waiting on now.
    Interactive,
    /// `QOS_CLASS_USER_INITIATED`: work the person started and waits for.
    Initiated,
    /// `QOS_CLASS_UTILITY`: long work that may yield to the above.
    Utility,
}

/// Gives the calling thread `class`. True when the system took it.
pub fn enter(class: ThreadClass) -> bool {
    imp::enter(class)
}

/// The calling thread's class, when it is one of [`ThreadClass`]'s.
pub fn current() -> Option<ThreadClass> {
    imp::current()
}

#[cfg(target_vendor = "apple")]
mod imp {
    use super::ThreadClass;
    use libc::qos_class_t::{
        self, QOS_CLASS_USER_INITIATED, QOS_CLASS_USER_INTERACTIVE, QOS_CLASS_UTILITY,
    };
    fn qos(class: ThreadClass) -> qos_class_t {
        match class {
            ThreadClass::Interactive => QOS_CLASS_USER_INTERACTIVE,
            ThreadClass::Initiated => QOS_CLASS_USER_INITIATED,
            ThreadClass::Utility => QOS_CLASS_UTILITY,
        }
    }
    pub fn enter(class: ThreadClass) -> bool {
        // SAFETY: sets only the calling thread's own scheduling class.
        unsafe { libc::pthread_set_qos_class_self_np(qos(class), 0) == 0 }
    }
    pub fn current() -> Option<ThreadClass> {
        let mut class = qos_class_t::QOS_CLASS_UNSPECIFIED;
        let mut relative = 0;
        // SAFETY: reads the calling thread's class into locals.
        let read = unsafe {
            libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut relative)
        };
        if read != 0 {
            return None;
        }
        match class {
            QOS_CLASS_USER_INTERACTIVE => Some(ThreadClass::Interactive),
            QOS_CLASS_USER_INITIATED => Some(ThreadClass::Initiated),
            QOS_CLASS_UTILITY => Some(ThreadClass::Utility),
            _ => None,
        }
    }
}

#[cfg(not(target_vendor = "apple"))]
mod imp {
    use super::ThreadClass;
    pub fn enter(_: ThreadClass) -> bool {
        false
    }
    pub fn current() -> Option<ThreadClass> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Each class is taken by a fresh thread and read back.
    #[cfg(target_vendor = "apple")]
    #[test]
    fn each_engine_thread_class_is_taken_and_read_back() {
        for class in [
            ThreadClass::Interactive,
            ThreadClass::Initiated,
            ThreadClass::Utility,
        ] {
            let seen = std::thread::spawn(move || {
                assert!(enter(class));
                current()
            })
            .join()
            .unwrap();
            assert_eq!(seen, Some(class));
        }
    }
}
