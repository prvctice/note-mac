//! Shared cache/pending-note orchestration. Hosts own file workers and PCM;
//! Rust owns readiness, cache accounting, publication fences and attachment.
use crate::{outbox::Outbox, session::Session};
use note_audio_assets::{
    cache::{self, Cache, Limits},
    pending::PendingVoices,
};
use note_audio_render::{voice_wire, Control, Message, VOICES};
use note_dsp::piano::{Key, Plan, SampleToken, LAYERS};
use std::collections::VecDeque;
pub type Packet = [f64; voice_wire::COMMAND_FIELDS];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Cache(cache::Error),
    State,
    Geometry,
    Time,
    Timeout,
    Transport,
}
impl From<cache::Error> for Error {
    fn from(e: cache::Error) -> Self {
        Self::Cache(e)
    }
}
#[derive(Clone, Copy, Debug)]
enum Phase {
    Working,
    Complete {
        bytes: usize,
    },
    Publishing {
        bytes: usize,
        fence: u64,
        sent: bool,
    },
    Uncertain,
}
#[derive(Clone, Copy, Debug)]
struct Job {
    token: SampleToken,
    started: f64,
    phase: Phase,
}
pub struct Piano {
    pub cache: Cache,
    pub pending: PendingVoices,
    jobs: Vec<Job>,
    failed: VecDeque<u32>,
    pub closing: bool,
    pub warmed: bool,
    pub loaded: u64,
    pub returned: u64,
    pub forced: usize,
}
fn resource_packet(token: SampleToken, retire: bool) -> Packet {
    let mut p = [0.0; voice_wire::COMMAND_FIELDS];
    p[0] = if retire { 18.0 } else { 17.0 };
    p[1] = token.slot as f64;
    p[2] = token.generation as f64;
    p
}
impl Piano {
    pub fn new(limits: Limits) -> Result<Self, Error> {
        Ok(Self {
            cache: Cache::new(limits)?,
            pending: PendingVoices::default(),
            jobs: Vec::new(),
            failed: VecDeque::new(),
            closing: false,
            warmed: false,
            loaded: 0,
            returned: 0,
            forced: 0,
        })
    }
    pub fn warm(&mut self) -> Result<(), Error> {
        if !self.warmed {
            for root in (48..=84).step_by(3) {
                for layer in LAYERS {
                    self.cache.request(Key { root, layer })?;
                }
            }
            self.warmed = true;
        }
        Ok(())
    }
    pub fn request(&mut self, id: u32, plan: Plan, mask: u32) -> Result<(), Error> {
        self.pending.request(&mut self.cache, id, plan, mask)?;
        Ok(())
    }
    pub fn cancel(&mut self, id: u32) -> Result<(), Error> {
        self.pending.cancel(&mut self.cache, id)?;
        Ok(())
    }
    pub fn next_key(&self) -> Option<Key> {
        self.cache.next_key()
    }
    pub fn begin(&mut self, key: Key, token: SampleToken, wall: f64) -> Result<(), Error> {
        if !wall.is_finite() || wall < 0.0 {
            return Err(Error::Time);
        }
        self.cache.begin(key, token)?;
        self.jobs.push(Job {
            token,
            started: wall,
            phase: Phase::Working,
        });
        Ok(())
    }
    fn job_index(&self, token: SampleToken) -> Result<usize, Error> {
        self.jobs
            .iter()
            .position(|j| j.token == token)
            .ok_or(Error::State)
    }
    pub fn complete(
        &mut self,
        token: SampleToken,
        frames: usize,
        channels: usize,
    ) -> Result<(), Error> {
        let index = self.job_index(token)?;
        if !matches!(self.jobs[index].phase, Phase::Working) {
            return Err(Error::State);
        }
        if frames == 0 || frames > note_dsp::sample::MAX_FRAMES || !(1..=2).contains(&channels) {
            return Err(Error::Geometry);
        }
        self.jobs[index].phase = Phase::Complete {
            bytes: frames * channels * 4,
        };
        Ok(())
    }
    /// Worker has settled and publication is known not to own its PCM.
    pub fn fail(&mut self, token: SampleToken) -> Result<(), Error> {
        let index = self.job_index(token)?;
        if !matches!(
            self.jobs[index].phase,
            Phase::Working | Phase::Complete { .. }
        ) {
            return Err(Error::State);
        }
        let key = self.cache.fail(token)?;
        self.jobs.remove(index);
        for id in self.pending.for_key(key).collect::<Vec<_>>() {
            self.pending.cancel(&mut self.cache, id)?;
            self.failed.push_back(id);
        }
        Ok(())
    }
    pub fn failed_voice(&mut self) -> Option<u32> {
        self.failed.pop_front()
    }
    /// 0 wait, 1 publication uniquely dispatched. Enqueued evictions must have
    /// confirmed transport admission first. New arrivals cannot move the fence.
    pub fn publication(
        &mut self,
        token: SampleToken,
        wall: f64,
        outbox: &mut Outbox<Packet>,
    ) -> Result<bool, Error> {
        if !wall.is_finite() || wall < 0.0 {
            return Err(Error::Time);
        }
        if outbox.uncertain() {
            return Err(Error::Transport);
        }
        let index = self.job_index(token)?;
        match self.jobs[index].phase {
            Phase::Working => return Ok(false),
            Phase::Uncertain => return Err(Error::State),
            Phase::Publishing { sent: true, .. } => return Ok(false),
            Phase::Complete { bytes } => {
                if self.closing {
                    return Err(Error::State);
                }
                if wall - self.jobs[index].started >= 30.0 {
                    return Err(Error::Timeout);
                }
                let plan = self.cache.plan(token, bytes)?;
                if outbox.available() < plan.evictions().len() {
                    return Ok(false);
                }
                for t in plan.evictions() {
                    outbox
                        .push(resource_packet(*t, false))
                        .map_err(|_| Error::Transport)?;
                }
                if !plan.can_install() {
                    self.cache.commit(plan)?;
                    return Ok(false);
                }
                self.cache.reserve_publication(plan)?;
                let fence = outbox.delivered() + outbox.len() as u64;
                self.jobs[index].phase = Phase::Publishing {
                    bytes,
                    fence,
                    sent: false,
                };
            }
            _ => {}
        }
        if let Phase::Publishing {
            bytes,
            fence,
            sent: false,
        } = self.jobs[index].phase
        {
            if outbox.delivered() >= fence {
                self.jobs[index].phase = Phase::Publishing {
                    bytes,
                    fence,
                    sent: true,
                };
                return Ok(true);
            }
            if wall - self.jobs[index].started >= 30.0 {
                self.cache.refuse_publication(token)?;
                self.jobs[index].phase = Phase::Complete { bytes };
                return Err(Error::Timeout);
            }
        }
        Ok(false)
    }
    /// 0 accepted, 1 known refusal/non-delivery, 2 uncertain (retained to drop).
    pub fn publication_receipt(&mut self, token: SampleToken, kind: u32) -> Result<(), Error> {
        let index = self.job_index(token)?;
        let Phase::Publishing {
            bytes, sent: true, ..
        } = self.jobs[index].phase
        else {
            return Err(Error::State);
        };
        match kind {
            0 => {
                self.cache.confirm_publication(token)?;
                self.jobs.remove(index);
                self.loaded += 1;
            }
            1 => {
                self.cache.refuse_publication(token)?;
                self.jobs[index].phase = Phase::Complete { bytes };
            }
            2 => self.jobs[index].phase = Phase::Uncertain,
            _ => return Err(Error::State),
        }
        Ok(())
    }
    pub fn attach_ready(
        &mut self,
        session: &Session<VOICES>,
        outbox: &mut Outbox<Packet>,
    ) -> Result<usize, Error> {
        let mut count = 0;
        for id in self.pending.ids().collect::<Vec<_>>() {
            let Some(voice) = session
                .get(id)
                .filter(|v| !v.state().released && !v.state().ended)
            else {
                self.cancel(id)?;
                continue;
            };
            let Some(ready) = self.pending.ready(&mut self.cache, id)? else {
                continue;
            };
            if outbox.available() == 0 {
                continue;
            }
            let message = Message {
                token: voice.token(),
                control: Control::AttachPiano {
                    bindings: ready.bindings,
                    semitones: voice.state().pitch_bend.ok_or(Error::State)?,
                },
            };
            drop(voice);
            let packet = voice_wire::encode(message, 0.0).ok_or(Error::State)?;
            outbox.push(packet).map_err(|_| Error::Transport)?;
            session
                .attach_prepared_sources(id, ready.mode_mask)
                .map_err(|_| Error::State)?;
            self.cancel(id)?;
            count += 1;
        }
        Ok(count)
    }
    pub fn retire_ready(&mut self, outbox: &mut Outbox<Packet>) -> Result<(), Error> {
        for token in self.cache.retire_candidates().collect::<Vec<_>>() {
            if outbox.available() == 0 {
                break;
            }
            outbox
                .push(resource_packet(token, true))
                .map_err(|_| Error::Transport)?;
            self.cache.mark_retiring(token)?;
        }
        Ok(())
    }
    pub fn returned(&mut self, token: SampleToken) -> Result<(), Error> {
        self.cache.returned(token)?;
        self.returned += 1;
        Ok(())
    }
    pub fn close(&mut self) -> Result<(), Error> {
        self.closing = true;
        self.pending.cancel_all(&mut self.cache)?;
        for index in 0..self.jobs.len() {
            if let Phase::Publishing {
                bytes, sent: false, ..
            } = self.jobs[index].phase
            {
                self.cache.refuse_publication(self.jobs[index].token)?;
                self.jobs[index].phase = Phase::Complete { bytes };
            }
        }
        self.cache.close();
        Ok(())
    }
    pub fn after_renderer_drop(&mut self) -> Result<(), Error> {
        self.close()?;
        self.forced += self.cache.renderer_dropped()?;
        for token in self
            .jobs
            .iter()
            .filter(|j| matches!(j.phase, Phase::Publishing { .. } | Phase::Uncertain))
            .map(|j| j.token)
            .collect::<Vec<_>>()
        {
            let i = self.job_index(token)?;
            self.cache.fail(token)?;
            self.jobs.remove(i);
        }
        Ok(())
    }
    pub fn state(&self) -> [f64; 16] {
        let s = self.cache.snapshot();
        [
            s.cached as f64,
            s.cached_bytes as f64,
            s.owned as f64,
            s.owned_bytes as f64,
            s.preparing as f64,
            s.queued as f64,
            s.holds as f64,
            s.publishing as f64,
            self.pending.len() as f64,
            self.loaded as f64,
            self.returned as f64,
            self.forced as f64,
            f64::from(self.closing),
            self.failed.len() as f64,
            f64::from(self.warmed),
            self.jobs.len() as f64,
        ]
    }
}
