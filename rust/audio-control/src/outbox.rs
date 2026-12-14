//! Bounded ordinary-thread transport ownership. Accepted prefixes leave once;
//! confirmed refused suffixes stay ordered. Uncertain delivery cannot retry.
use crate::next_owner;
use std::collections::VecDeque;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidCapacity,
    OwnerExhausted,
    Full,
    Busy,
    Closed,
    Uncertain,
    SequenceExhausted,
    InvalidReceipt,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    owner: u64,
    sequence: u32,
    count: usize,
}
impl Ticket {
    pub fn sequence(self) -> u32 {
        self.sequence
    }
    pub fn count(self) -> usize {
        self.count
    }
}
pub struct Batch<T> {
    pub ticket: Ticket,
    pub items: Vec<T>,
}
pub struct Outbox<T> {
    owner: u64,
    capacity: usize,
    items: VecDeque<T>,
    next_sequence: u32,
    flight: Option<Ticket>,
    uncertain: bool,
    closed: bool,
    delivered: u64,
    discarded: usize,
}
impl<T> Outbox<T> {
    pub fn new(capacity: usize) -> Result<Self, Error> {
        if capacity == 0 {
            return Err(Error::InvalidCapacity);
        }
        Ok(Self {
            owner: next_owner().ok_or(Error::OwnerExhausted)?,
            capacity,
            items: VecDeque::new(),
            next_sequence: 0,
            flight: None,
            uncertain: false,
            closed: false,
            delivered: 0,
            discarded: 0,
        })
    }
    fn writable(&self) -> Result<(), Error> {
        if self.closed {
            Err(Error::Closed)
        } else if self.uncertain {
            Err(Error::Uncertain)
        } else {
            Ok(())
        }
    }
    pub fn available(&self) -> usize {
        if self.writable().is_ok() {
            self.capacity - self.items.len()
        } else {
            0
        }
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn in_flight(&self) -> usize {
        self.flight.map_or(0, |t| t.count)
    }
    pub fn uncertain(&self) -> bool {
        self.uncertain
    }
    pub fn delivered(&self) -> u64 {
        self.delivered
    }
    pub fn discarded(&self) -> usize {
        self.discarded
    }
    /// Refusal returns the original item; no transport owns it yet.
    pub fn push(&mut self, item: T) -> Result<(), (Error, T)> {
        if let Err(error) = self.writable() {
            return Err((error, item));
        }
        if self.items.len() == self.capacity {
            return Err((Error::Full, item));
        }
        self.items.push_back(item);
        Ok(())
    }
    fn matching(&self, ticket: Ticket) -> Result<(), Error> {
        self.writable()?;
        if self.flight != Some(ticket) {
            return Err(Error::InvalidReceipt);
        }
        Ok(())
    }
    /// Refused suffixes stay before new arrivals made while the batch was out.
    pub fn receipt(&mut self, ticket: Ticket, accepted: usize) -> Result<(), Error> {
        self.matching(ticket)?;
        if accepted > ticket.count {
            return Err(Error::InvalidReceipt);
        }
        self.items.drain(..accepted);
        self.delivered += accepted as u64;
        self.flight = None;
        Ok(())
    }
    /// Only synchronous postMessage failure proves non-delivery.
    pub fn not_delivered(&mut self, ticket: Ticket) -> Result<(), Error> {
        self.receipt(ticket, 0)
    }
    pub fn delivery_uncertain(&mut self, ticket: Ticket) -> Result<(), Error> {
        self.matching(ticket)?;
        self.uncertain = true;
        Ok(())
    }
    /// Requires renderer destruction first. Never counts disposal as delivery.
    pub fn after_renderer_drop(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.discarded += self.items.len();
        self.items.clear();
        self.flight = None;
    }
}
impl<T: Clone> Outbox<T> {
    pub fn batch(&mut self, limit: usize) -> Result<Option<Batch<T>>, Error> {
        self.writable()?;
        if self.flight.is_some() {
            return Err(Error::Busy);
        }
        if limit == 0 {
            return Err(Error::InvalidCapacity);
        }
        if self.items.is_empty() {
            return Ok(None);
        }
        let sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(Error::SequenceExhausted)?;
        let ticket = Ticket {
            owner: self.owner,
            sequence,
            count: limit.min(self.items.len()),
        };
        let items = self.items.iter().take(ticket.count).cloned().collect();
        self.next_sequence = sequence;
        self.flight = Some(ticket);
        Ok(Some(Batch { ticket, items }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_receipts_and_new_arrivals_preserve_fifo_without_duplicates() {
        let mut q = Outbox::new(17).unwrap();
        let mut produced = 0;
        let mut received: Vec<i32> = Vec::new();
        for turn in 0..400 {
            while produced < 901 && q.available() > 0 {
                q.push(produced).unwrap();
                produced += 1;
            }
            let Some(batch) = q.batch(7).unwrap() else {
                break;
            };
            let accepted = (turn % 9).min(batch.items.len());
            received.extend(batch.items.iter().take(accepted).copied());
            q.receipt(batch.ticket, accepted).unwrap();
            if produced == 901 && q.is_empty() {
                break;
            }
        }
        assert_eq!(received, (0..901).collect::<Vec<_>>());
        assert_eq!(q.delivered(), 901);
        assert!(q.is_empty());
    }
    #[test]
    fn full_busy_and_invalid_receipts_preserve_owned_items() {
        let mut q = Outbox::new(2).unwrap();
        q.push(10).unwrap();
        q.push(11).unwrap();
        assert_eq!(q.push(12), Err((Error::Full, 12)));
        let batch = q.batch(2).unwrap().unwrap();
        assert!(matches!(q.batch(2), Err(Error::Busy)));
        assert_eq!(q.receipt(batch.ticket, 3), Err(Error::InvalidReceipt));
        assert_eq!((q.len(), q.in_flight(), q.delivered()), (2, 2, 0));
        q.not_delivered(batch.ticket).unwrap();
        let retry = q.batch(1).unwrap().unwrap();
        assert_eq!(retry.items, [10]);
        assert_eq!(q.receipt(batch.ticket, 1), Err(Error::InvalidReceipt));
        q.receipt(retry.ticket, 1).unwrap();
        assert_eq!(q.batch(2).unwrap().unwrap().items, [11]);
    }
    #[test]
    fn scoped_tickets_and_uncertain_delivery_cannot_retry_or_free() {
        let mut a = Outbox::new(2).unwrap();
        let mut b = Outbox::new(2).unwrap();
        a.push(1).unwrap();
        b.push(2).unwrap();
        let old = a.batch(1).unwrap().unwrap();
        let fresh = b.batch(1).unwrap().unwrap();
        assert_eq!(b.receipt(old.ticket, 1), Err(Error::InvalidReceipt));
        a.delivery_uncertain(old.ticket).unwrap();
        assert!(matches!(a.batch(1), Err(Error::Uncertain)));
        assert_eq!(a.receipt(old.ticket, 1), Err(Error::Uncertain));
        assert_eq!(a.push(3), Err((Error::Uncertain, 3)));
        assert_eq!((a.len(), a.in_flight(), a.discarded()), (1, 1, 0));
        a.after_renderer_drop();
        a.after_renderer_drop();
        assert_eq!((a.len(), a.discarded(), a.delivered()), (0, 1, 0));
        b.receipt(fresh.ticket, 1).unwrap();
    }
    #[test]
    fn sequence_exhaustion_precedes_mutation() {
        let mut q = Outbox::new(1).unwrap();
        q.push(3).unwrap();
        q.next_sequence = u32::MAX;
        assert!(matches!(q.batch(1), Err(Error::SequenceExhausted)));
        assert_eq!((q.len(), q.in_flight(), q.delivered()), (1, 0, 0));
    }
}
