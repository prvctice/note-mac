//! Current-clock BufferSource detune events. A control insertion prunes elapsed
//! predecessors, retaining the last event and the new target. Render pulls are
//! one value per 128-frame quantum, including empty spans at shared boundaries.
#[derive(Clone, Copy, Debug)]
struct Event {
    target: f32,
    time: f64,
    tau: f64,
    new: bool,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Target {
    value: f32,
    events: [Option<Event>; 2],
    last: Option<u64>,
}
impl Target {
    pub fn new() -> Self {
        Self {
            value: 0.0,
            events: [None; 2],
            last: None,
        }
    }
    pub fn set(
        &mut self,
        target: f64,
        frame: u64,
        tau: f64,
        rate: f64,
    ) -> Result<(), crate::Error> {
        let mut events = self.events;
        if events[1].is_some_and(|e| e.time * rate < frame as f64) {
            events[0] = events[1].take();
        }
        let event = Event {
            target: target as f32,
            time: frame as f64 / rate,
            tau: tau as f32 as f64,
            new: true,
        };
        if let Some(index) = events
            .iter()
            .position(|old| old.is_some_and(|e| e.time == event.time))
        {
            events[index] = Some(event);
        } else if events[0].is_none() {
            events[0] = Some(event);
        } else {
            // Calls have the monotonically advancing source clock, so an old
            // second event has either been pruned above or replaced at this time.
            if events[1].is_some() {
                return Err(crate::Error::Capacity);
            }
            events[1] = Some(event);
        }
        self.events = events;
        Ok(())
    }
    fn converged(value: f32, event: Event, time: f64) -> bool {
        time > event.time + 10.0 * event.tau
            || (event.target == 0.0 && value.abs() < 0.00004539993)
            || (event.target != 0.0 && (event.target - value).abs() < 0.00004539993 * value.abs())
    }
    pub fn value(&mut self, frame: u64, rate: f64) -> f32 {
        if self.last == Some(frame) {
            return self.value;
        }
        self.last = Some(frame);
        let Some(first) = self.events[0] else {
            return self.value;
        };
        if (frame + 1) as f64 / rate <= first.time {
            return self.value;
        }
        let time = frame as f64 / rate;
        for event in self.events.iter_mut().flatten() {
            if event.new {
                event.time = event.time.max(time);
                event.new = false;
            }
        }
        let last = self.events[1].or(self.events[0]).unwrap();
        if last.time + 192.0 / rate < time && Self::converged(self.value, last, time) {
            self.value = last.target;
            self.events = [None; 2];
            return self.value;
        }
        let mut value = self.value;
        let mut skipped = false;
        for index in 0..2 {
            let Some(event) = self.events[index] else {
                break;
            };
            let next = self.events.get(index + 1).copied().flatten();
            if next.is_some_and(|e| e.time * rate < (frame as f64)) {
                skipped = true;
                continue;
            }
            let end = next.map_or(frame + 1, |e| {
                ((e.time * rate).ceil() as u64).min(frame + 1)
            });
            let start = event.time * rate;
            value = if start <= frame as f64 && (frame as f64) < start + 1.0 {
                (event.target as f64
                    + (value - event.target) as f64 * (-(time - event.time) / event.tau).exp())
                    as f32
            } else {
                let step = (1.0 - (-128.0 / (event.tau * rate)).exp()) as f32;
                value + (event.target - value) * step
            };
            if Self::converged(value, event, time) {
                value = event.target;
            }
            // Even a zero-length predecessor span evaluates its starting value.
            // ceil(next.time * rate) decides whether that predecessor supplies
            // this quantum's one output value or passes it to the next event.
            if end > frame {
                break;
            }
        }
        if skipped {
            self.events[0] = self.events[1].take();
        }
        self.value = value;
        value
    }
}
