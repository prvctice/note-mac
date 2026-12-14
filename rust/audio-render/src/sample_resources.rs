//! Shared sample handoff. Credits include queued, rendered and returned PCM;
//! they are reused only after the control thread consumes the actual return.
use super::*;
use note_dsp::{
    live_timing::LeasePool,
    piano::{PreparedSample, RejectedSample, SampleToken, RESOURCE_SLOTS},
};

pub(super) struct Credits {
    pool: LeasePool<RESOURCE_SLOTS>,
    published: [bool; RESOURCE_SLOTS],
}
impl Default for Credits {
    fn default() -> Self {
        Self {
            pool: LeasePool::default(),
            published: [false; RESOURCE_SLOTS],
        }
    }
}
fn lease(token: SampleToken) -> VoiceToken {
    // Reuse the generic generation counter internally. Sample tokens never
    // enter voice routing or voice retirement acknowledgments.
    VoiceToken {
        slot: u32::from(token.slot),
        generation: token.generation,
    }
}
impl Credits {
    fn published(&self, token: SampleToken) -> bool {
        self.pool.contains(lease(token)) && self.published[usize::from(token.slot) - 1]
    }
    fn returned(&mut self, token: SampleToken) -> bool {
        if !self.published(token) {
            return false;
        }
        self.published[usize::from(token.slot) - 1] = false;
        self.pool.retire(lease(token))
    }
}
impl CommandPort {
    pub fn available(&self) -> usize {
        self.queue.slots()
    }
    pub fn reserve_piano_sample(&mut self) -> Option<SampleToken> {
        let token = self.samples.pool.reserve()?;
        Some(SampleToken {
            slot: token.slot as u16,
            generation: token.generation,
        })
    }
    /// Only an unpublished reservation can be withdrawn locally.
    pub fn release_piano_reservation(&mut self, token: SampleToken) -> bool {
        if self.samples.published(token) {
            return false;
        }
        self.samples.pool.retire(lease(token))
    }
    pub fn piano_sample_credits(&self) -> usize {
        self.samples.pool.active()
    }
    pub fn publish_piano_sample(&mut self, sample: PreparedSample) -> Result<(), RejectedSample> {
        if !self.samples.pool.contains(lease(sample.token)) || self.samples.published(sample.token)
        {
            return Err(RejectedSample {
                error: note_dsp::Error::InvalidParameter,
                sample,
            });
        }
        let token = sample.token;
        match self.queue.push(Packet::PianoSample(sample)) {
            Ok(()) => {
                self.samples.published[usize::from(token.slot) - 1] = true;
                Ok(())
            }
            Err(rtrb::PushError::Full(Packet::PianoSample(sample))) => Err(RejectedSample {
                error: note_dsp::Error::Capacity,
                sample,
            }),
            Err(_) => unreachable!("resource packet identity"),
        }
    }
    pub fn evict_piano_sample(&mut self, token: SampleToken) -> Result<(), SampleToken> {
        if !self.samples.published(token) {
            return Err(token);
        }
        self.queue
            .push(Packet::PianoEvict(token))
            .map_err(|_| token)
    }
    pub fn retire_piano_sample(&mut self, token: SampleToken) -> Result<(), SampleToken> {
        if !self.samples.published(token) {
            return Err(token);
        }
        self.queue
            .push(Packet::PianoRetire(token))
            .map_err(|_| token)
    }
}
impl Port {
    /// Fault path on the ordinary device owner, after the callback/renderer has
    /// been destroyed. Dropping the old ring releases queued PCM here. Worker
    /// reservations remain live until their actual decoding result settles.
    pub fn discard_piano_after_device_drop(&mut self) -> Result<usize, &'static str> {
        if self.shared.alive.load(Ordering::Acquire) {
            return Err("Cannot discard samples while the renderer is alive.");
        }
        let (queue, consumer) = RingBuffer::new(COMMANDS);
        drop(consumer);
        self.commands.queue = queue;
        let mut count = 0;
        while let Some(sample) = self.take_returned_piano_sample() {
            drop(sample);
            count += 1;
        }
        for i in 0..RESOURCE_SLOTS {
            if self.commands.samples.published[i] {
                let token = SampleToken {
                    slot: (i + 1) as u16,
                    generation: self
                        .commands
                        .samples
                        .pool
                        .generation((i + 1) as u32)
                        .unwrap(),
                };
                if !self.commands.samples.returned(token) {
                    return Err("Invalid forced sample ownership.");
                }
                count += 1;
            }
        }
        Ok(count)
    }
    /// Control-thread ownership return. Destroy or reuse PCM after this handoff.
    pub fn take_returned_piano_sample(&mut self) -> Option<PreparedSample> {
        let sample = self.sample_returns.pop().ok()?;
        if !self.commands.samples.returned(sample.token) {
            self.shared.fail(Fault::Click);
        }
        Some(sample)
    }
}
impl Renderer {
    pub(super) fn flush_sample_return(&mut self) -> bool {
        let Some(sample) = self.pending_sample_return.take() else {
            return true;
        };
        self.return_sample(sample)
    }
    fn return_sample(&mut self, sample: PreparedSample) -> bool {
        debug_assert!(self.pending_sample_return.is_none());
        match self.sample_returns.push(sample) {
            Ok(()) => true,
            Err(rtrb::PushError::Full(sample)) => {
                self.pending_sample_return = Some(sample);
                false
            }
        }
    }
    pub(super) fn install_sample(&mut self, sample: PreparedSample) -> bool {
        let token = sample.token;
        let rejected = self.engine.install_piano_sample(sample).err();
        self.acknowledge(Ack::PianoSample {
            token,
            operation: SampleOperation::Install,
            frame: self.engine.frame(),
            status: if rejected.is_some() {
                Applied::Rejected
            } else {
                Applied::Ok
            },
        });
        rejected.is_none_or(|r| self.return_sample(r.sample))
    }
    pub(super) fn sample_control(&mut self, token: SampleToken, operation: SampleOperation) {
        let result = match operation {
            SampleOperation::Evict => self.engine.evict_piano_sample(token),
            SampleOperation::Retire => self.engine.retire_piano_sample(token),
            SampleOperation::Install => unreachable!("owned installation"),
        };
        self.acknowledge(Ack::PianoSample {
            token,
            operation,
            frame: self.engine.frame(),
            status: if result.is_ok() {
                Applied::Ok
            } else {
                Applied::Stale
            },
        });
    }
    pub(super) fn return_retired_samples(&mut self) {
        if !self.flush_sample_return() {
            return;
        }
        // Bound one callback's reclamation work. Full queues retain resources
        // in the engine; a rejected handoff stays owned by pending_sample_return.
        for _ in 0..8 {
            if self.sample_returns.slots() == 0 {
                break;
            }
            let Some(sample) = self.engine.take_retired_piano_sample() else {
                break;
            };
            if !self.return_sample(sample) {
                break;
            }
        }
    }
}
