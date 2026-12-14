//! One deterministic wall-clock queue for cleanup and musical host timers
//! (moved from `note_audio_control::timers`, which re-exports it; the
//! desktop host and the browser's song control both run it).
//! Hosts supply wall samples; delayed intervals fire once and retain their IDs.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidTime,
    IdsExhausted,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidTime => "Invalid wall timer time or interval.",
            Self::IdsExhausted => "Wall timer IDs exhausted.",
        })
    }
}
impl std::error::Error for Error {}
struct Entry<T> {
    wall: f64,
    interval: Option<f64>,
    payload: T,
}
pub struct Timers<T> {
    next_id: u32,
    entries: BTreeMap<u32, Entry<T>>,
}
impl<T> Default for Timers<T> {
    fn default() -> Self {
        Self {
            next_id: 0,
            entries: BTreeMap::new(),
        }
    }
}
impl<T: Copy> Timers<T> {
    fn insert(
        &mut self,
        wall: f64,
        delay: f64,
        interval: Option<f64>,
        payload: T,
    ) -> Result<u32, Error> {
        if !wall.is_finite()
            || wall < 0.0
            || !delay.is_finite()
            || delay < 0.0
            || !(wall + delay).is_finite()
            || interval.is_some_and(|i| !i.is_finite() || i <= 0.0 || wall + delay <= wall)
        {
            return Err(Error::InvalidTime);
        }
        let id = self.next_id.checked_add(1).ok_or(Error::IdsExhausted)?;
        self.entries.insert(
            id,
            Entry {
                wall: wall + delay,
                interval,
                payload,
            },
        );
        self.next_id = id;
        Ok(id)
    }
    pub fn schedule(&mut self, wall: f64, delay: f64, payload: T) -> Result<u32, Error> {
        self.insert(wall, delay, None, payload)
    }
    pub fn interval(&mut self, wall: f64, interval: f64, payload: T) -> Result<u32, Error> {
        self.insert(wall, interval, Some(interval), payload)
    }
    pub fn cancel(&mut self, id: u32) -> bool {
        self.entries.remove(&id).is_some()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn next_deadline(&self) -> Option<f64> {
        self.entries.values().map(|e| e.wall).min_by(f64::total_cmp)
    }
    /// Clearing preserves ID history, so a delayed callback cannot name a new timer.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn pop_due(&mut self, wall: f64) -> Result<Option<(u32, T)>, Error> {
        if !wall.is_finite() || wall < 0.0 {
            return Err(Error::InvalidTime);
        }
        let Some(id) = self
            .entries
            .iter()
            .filter(|(_, e)| e.wall <= wall)
            .min_by(|(ai, a), (bi, b)| a.wall.total_cmp(&b.wall).then(ai.cmp(bi)))
            .map(|(id, _)| *id)
        else {
            return Ok(None);
        };
        let entry = self.entries.get_mut(&id).unwrap();
        let payload = entry.payload;
        if let Some(interval) = entry.interval {
            if !(wall + interval).is_finite() || wall + interval <= wall {
                return Err(Error::InvalidTime);
            }
            entry.wall = wall + interval;
        } else {
            self.entries.remove(&id);
        }
        Ok(Some((id, payload)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_and_musical_intervals_share_deadline_then_id_order() {
        let mut timers = Timers::default();
        let slow = timers.interval(0.0, 0.2, "tick").unwrap();
        let clean = timers.schedule(0.0, 0.2, "clean").unwrap();
        let early = timers.schedule(0.0, 0.1, "early").unwrap();
        assert_eq!(timers.pop_due(1.0).unwrap(), Some((early, "early")));
        assert_eq!(timers.pop_due(1.0).unwrap(), Some((slow, "tick")));
        assert_eq!(timers.pop_due(1.0).unwrap(), Some((clean, "clean")));
        assert_eq!(timers.pop_due(1.0).unwrap(), None);
        assert_eq!(timers.pop_due(1.19).unwrap(), None);
        assert_eq!(timers.pop_due(1.2).unwrap(), Some((slow, "tick")));
        assert!(timers.cancel(slow));
        assert_eq!(timers.pop_due(10.0).unwrap(), None);
        assert!(timers.is_empty());
    }
    #[test]
    fn clear_and_cancel_never_reuse_ids() {
        let mut timers = Timers::default();
        let first = timers.schedule(0.0, 0.0, ()).unwrap();
        timers.clear();
        let second = timers.schedule(0.0, 0.0, ()).unwrap();
        assert!(second > first);
        assert!(!timers.cancel(first));
        assert_eq!(timers.len(), 1);
        assert_eq!(timers.pop_due(0.0).unwrap(), Some((second, ())));
    }
    #[test]
    fn invalid_time_and_id_exhaustion_leave_queue_intact() {
        let mut timers = Timers::default();
        assert_eq!(timers.interval(0.0, 0.0, ()), Err(Error::InvalidTime));
        assert_eq!(timers.schedule(0.0, f64::NAN, ()), Err(Error::InvalidTime));
        assert_eq!(timers.interval(1e100, 1.0, ()), Err(Error::InvalidTime));
        timers.next_id = u32::MAX;
        assert_eq!(timers.schedule(0.0, 1.0, ()), Err(Error::IdsExhausted));
        assert!(timers.is_empty());
        timers.next_id = 0;
        timers.interval(0.0, f64::MAX, ()).unwrap();
        assert_eq!(timers.pop_due(f64::NAN), Err(Error::InvalidTime));
        assert_eq!(timers.pop_due(f64::MAX), Err(Error::InvalidTime));
        assert_eq!(timers.len(), 1);
    }
}
