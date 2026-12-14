//! Ordinary-thread voice ownership shared by desktop and browser hosts.
//! Reservations may be aborted only before construction enters a transport.
//! Logical cleanup and physical renderer retirement are independent events.
use crate::{next_owner, Advance, Command, Effect, Operation, Reply, Voice};
use note_audio_render::{Message, VOICES};
use note_dsp::live_timing::{LeasePool, VoiceToken};
use note_dsp::voice_control::TimerId;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Closed,
    InvalidCapacity,
    OwnerIdsExhausted,
    VoiceIdsExhausted,
    LeasesExhausted,
    StaleReservation,
    WrongVoice,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Closed => "Voice session is closed.",
            Self::InvalidCapacity => "Invalid voice session capacity.",
            Self::OwnerIdsExhausted => "Voice session owner IDs exhausted.",
            Self::VoiceIdsExhausted => "Logical voice IDs exhausted.",
            Self::LeasesExhausted => "Renderer voice leases exhausted.",
            Self::StaleReservation => "Stale voice reservation.",
            Self::WrongVoice => "Voice does not match its reservation.",
        })
    }
}
impl std::error::Error for Error {}

/// Opaque, session-scoped reservation. Copying it never duplicates ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reservation {
    owner: u64,
    id: u32,
    token: VoiceToken,
}
impl Reservation {
    pub fn id(self) -> u32 {
        self.id
    }
    pub fn token(self) -> VoiceToken {
        self.token
    }
}
#[derive(Clone, Copy)]
struct Physical {
    reservation: Reservation,
    admitted: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub allocated: u32,
    pub logical_ended: u32,
    pub render_retired: u32,
    pub forced: u32,
}

/// An operation keeps its original logical owner alive through host reentrancy.
/// No RefCell borrow crosses an effect boundary. Finishing an older operation
/// cannot remove a later owner, even when the renderer has reused its slot.
pub struct ManagedOperation {
    owner: u64,
    id: u32,
    voice: Rc<RefCell<Voice>>,
    operation: Operation,
    notified: bool,
    complete: bool,
}
/// A host's side of a logical voice operation: the effects
/// [`Session::run`] hands it, in order, each completed before the next.
/// Every host that owns voices (the desktop host, the instrument lab)
/// executes them through this one loop.
pub trait Effects {
    /// The audio clock now, in seconds.
    fn now(&mut self) -> f64;
    /// Drop any recordings still loading for logical voice `id`.
    fn cancel_pending_samples(&mut self, id: u32) -> Result<(), String>;
    fn release_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String>;
    fn stop_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String>;
    /// The renderer's published Rhodes gain for `token`, if any.
    fn rhodes_gain(&mut self, token: VoiceToken) -> Option<f32>;
    /// Send a renderer message, in order.
    fn send(&mut self, message: Message) -> Result<(), String>;
    /// Start a cleanup timer for voice `id`, `delay_ms` from now.
    fn start_timer(&mut self, id: u32, delay_ms: f64) -> Result<TimerId, String>;
    fn clear_timer(&mut self, id: u32, timer: TimerId);
    /// The voice's Organ key (if any) is detached.
    fn detach(&mut self, token: VoiceToken);
    /// Logical voice `id` ended (its controller notified).
    fn ended(&mut self, id: u32);
}

/// Logical voices a session holds before its storage grows: its renderer
/// voices, and as many again ended in the renderer but not yet cleaned up
/// (a retirement can arrive before the voice's end is collected). Past it
/// the storage grows (an allocation), as the map it replaced did.
fn capacity(n: usize) -> usize {
    2 * n
}

pub struct Session<const N: usize> {
    owner: u64,
    closed: bool,
    next_id: u32,
    leases: LeasePool<N>,
    physical: [Option<Physical>; N],
    /// The live logical voices by id, in id order (a map in storage made
    /// ahead: committing and ending a voice allocates nothing).
    voices: Vec<(u32, Rc<RefCell<Voice>>)>,
    /// Cells no voice lives in now, made ahead or left by ended voices: a
    /// commit takes one nothing else holds (an operation may still hold an
    /// ended voice's cell; it is not reused while it does).
    spare: Vec<Rc<RefCell<Voice>>>,
    counts: Counts,
}
impl<const N: usize> Session<N> {
    pub fn new() -> Result<Self, Error> {
        if N == 0 || N > VOICES {
            return Err(Error::InvalidCapacity);
        }
        Ok(Self {
            owner: next_owner().ok_or(Error::OwnerIdsExhausted)?,
            closed: false,
            next_id: 0,
            leases: LeasePool::default(),
            physical: [None; N],
            voices: Vec::with_capacity(capacity(N)),
            spare: {
                let mut spare = Vec::with_capacity(capacity(N));
                for _ in 0..N {
                    spare.push(Rc::new(RefCell::new(Voice::unused())));
                }
                spare
            },
            counts: Counts::default(),
        })
    }
    fn find(&self, id: u32) -> Option<&Rc<RefCell<Voice>>> {
        self.voices
            .binary_search_by_key(&id, |(i, _)| *i)
            .ok()
            .map(|n| &self.voices[n].1)
    }
    pub fn reserve(&mut self) -> Result<Reservation, Error> {
        if self.closed {
            return Err(Error::Closed);
        }
        let id = self
            .next_id
            .checked_add(1)
            .ok_or(Error::VoiceIdsExhausted)?;
        let token = self.leases.reserve().ok_or(Error::LeasesExhausted)?;
        let reservation = Reservation {
            owner: self.owner,
            id,
            token,
        };
        self.physical[(token.slot - 1) as usize] = Some(Physical {
            reservation,
            admitted: false,
        });
        self.next_id = id;
        Ok(reservation)
    }
    fn reserved(&self, reservation: Reservation) -> bool {
        !self.closed
            && reservation.owner == self.owner
            && reservation
                .token
                .slot
                .checked_sub(1)
                .and_then(|i| self.physical.get(i as usize))
                .and_then(|record| *record)
                .is_some_and(|p| p.reservation == reservation && !p.admitted)
    }
    /// Call only for a construction never submitted, or synchronously refused.
    /// A missing asynchronous receipt is not proof of non-delivery.
    pub fn abort_unsubmitted(&mut self, reservation: Reservation) -> bool {
        if !self.reserved(reservation) {
            return false;
        }
        self.physical[(reservation.token.slot - 1) as usize] = None;
        self.leases.retire(reservation.token)
    }
    /// Construction is now owned by the ordered transport. Keep the lease even
    /// if delivery/acknowledgment is delayed. The token was validated at prepare.
    pub fn commit(&mut self, reservation: Reservation, voice: Voice) -> Result<(), Error> {
        if !self.reserved(reservation) {
            return Err(Error::StaleReservation);
        }
        if voice.token() != reservation.token {
            return Err(Error::WrongVoice);
        }
        self.physical[(reservation.token.slot - 1) as usize]
            .as_mut()
            .unwrap()
            .admitted = true;
        let cell = match self.spare.iter().position(|c| Rc::strong_count(c) == 1) {
            Some(n) => {
                let cell = self.spare.swap_remove(n);
                *cell.borrow_mut() = voice;
                cell
            }
            None => Rc::new(RefCell::new(voice)),
        };
        match self
            .voices
            .binary_search_by_key(&reservation.id, |(i, _)| *i)
        {
            Ok(n) => self.voices[n].1 = cell,
            Err(n) => self.voices.insert(n, (reservation.id, cell)),
        }
        self.counts.allocated += 1;
        Ok(())
    }
    pub fn counts(&self) -> Counts {
        self.counts
    }
    pub fn active_leases(&self) -> usize {
        self.leases.active()
    }
    pub fn len(&self) -> usize {
        self.voices.len()
    }
    pub fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.voices.iter().map(|(id, _)| *id)
    }
    /// A scoped read, with no borrow held while a host executes an effect.
    pub fn get(&self, id: u32) -> Option<std::cell::Ref<'_, Voice>> {
        self.find(id).map(|v| v.borrow())
    }
    pub fn attach_prepared_sources(&self, id: u32, mask: u32) -> Result<(), note_dsp::Error> {
        self.find(id)
            .ok_or(note_dsp::Error::UnknownVoice)?
            .borrow_mut()
            .attach_prepared_sources(mask)
    }
    pub fn id_for(&self, token: VoiceToken) -> Option<u32> {
        // A retirement can arrive before a queued source-ended notification.
        // Keep locating that logical owner after its physical slot is reused.
        self.voices
            .iter()
            .find_map(|(id, voice)| (voice.borrow().token() == token).then_some(*id))
    }
    pub fn begin(&self, id: u32, command: Command) -> Option<ManagedOperation> {
        let voice = self.find(id)?.clone();
        let operation = voice.borrow().begin(command);
        Some(ManagedOperation {
            owner: self.owner,
            id,
            voice,
            operation,
            notified: false,
            complete: false,
        })
    }
    pub fn advance(&mut self, op: &mut ManagedOperation, reply: Reply) -> Advance {
        if self.closed || op.owner != self.owner {
            return Advance::StaleOperation;
        }
        if op.complete {
            return Advance::Complete;
        }
        let advance = op.voice.borrow_mut().advance(&mut op.operation, reply);
        match advance {
            Advance::Effect(Effect::NotifyEnded) => op.notified = true,
            Advance::Complete => {
                op.complete = true;
                if op.notified && self.find(op.id).is_some_and(|v| Rc::ptr_eq(v, &op.voice)) {
                    if let Ok(n) = self.voices.binary_search_by_key(&op.id, |(i, _)| *i) {
                        let (_, cell) = self.voices.remove(n);
                        self.spare.push(cell);
                    }
                    self.counts.logical_ended += 1;
                }
            }
            _ => {}
        }
        advance
    }
    /// Run `command` on logical voice `id` to completion, executing each
    /// effect through `host`. `Ok(false)` when no such voice is live (it
    /// ended, or was never committed). A controller that rejects a reply
    /// is an error.
    pub fn run(
        &mut self,
        id: u32,
        command: Command,
        host: &mut impl Effects,
    ) -> Result<bool, String> {
        let Some(mut operation) = self.begin(id, command) else {
            return Ok(false);
        };
        let mut reply = Reply::Done;
        loop {
            let effect = match self.advance(&mut operation, reply) {
                Advance::Complete => return Ok(true),
                Advance::Effect(effect) => effect,
                _ => return Err("Invalid shared voice-control operation reply.".into()),
            };
            let executed = (|| {
                Ok::<_, String>(match effect {
                    Effect::CancelPendingSamples => {
                        host.cancel_pending_samples(id)?;
                        Reply::Done
                    }
                    Effect::ReadClock => Reply::Number(host.now()),
                    Effect::ReleaseOrganKey { token, at } => {
                        host.release_organ_key(token, at)?;
                        Reply::Done
                    }
                    Effect::StopOrganKey { token, at } => {
                        host.stop_organ_key(token, at)?;
                        Reply::Done
                    }
                    Effect::ReadRhodesGain(token) => Reply::RhodesGain(host.rhodes_gain(token)),
                    Effect::Message(message) => {
                        host.send(message)?;
                        Reply::Done
                    }
                    Effect::ClearTimer(timer) => {
                        if let Some(timer) = timer {
                            host.clear_timer(id, timer);
                        }
                        Reply::Done
                    }
                    Effect::StartTimer { delay_ms, .. } => {
                        Reply::Timer(host.start_timer(id, delay_ms)?)
                    }
                    Effect::Detach(token) => {
                        host.detach(token);
                        Reply::Done
                    }
                    Effect::NotifyEnded => {
                        host.ended(id);
                        Reply::Done
                    }
                })
            })();
            reply = match executed {
                Ok(reply) => reply,
                Err(error) => {
                    // Abandon the operation where it stands: a release whose
                    // envelope never reached the renderer leaves the voice
                    // held, so a later release still ends the note.
                    operation.voice.borrow_mut().abort(&mut operation.operation);
                    return Err(error);
                }
            };
        }
    }
    /// Only the matching physical retirement acknowledgment frees admission.
    pub fn retire(&mut self, token: VoiceToken) -> bool {
        let Some(index) = token.slot.checked_sub(1).map(|i| i as usize) else {
            return false;
        };
        if !self
            .physical
            .get(index)
            .and_then(|p| *p)
            .is_some_and(|p| p.admitted && p.reservation.token == token)
        {
            return false;
        }
        if !self.leases.retire(token) {
            return false;
        }
        self.physical[index] = None;
        self.counts.render_retired += 1;
        true
    }
    /// Caller must first destroy the renderer. This closes the session forever;
    /// forced disposal never increments logical-ended or normal-retirement counts.
    pub fn after_renderer_drop(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.counts.forced += self.leases.active() as u32;
        for (_, cell) in self.voices.drain(..) {
            self.spare.push(cell);
        }
        self.physical.fill(None);
        self.leases = LeasePool::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhaustion_precedes_reserving_a_renderer_slot() {
        let mut s = Session::<1>::new().unwrap();
        s.next_id = u32::MAX;
        assert_eq!(s.reserve(), Err(Error::VoiceIdsExhausted));
        assert_eq!(s.active_leases(), 0);
        assert_eq!(s.counts(), Counts::default());
    }
}
