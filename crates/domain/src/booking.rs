use crate::ids::{BookingId, CustomerId, WorkerId};
use crate::money::Money;
use crate::time::Timestamp;
use crate::time_slot::TimeSlot;
/// Time is passed in as data (seconds since epoch) so the domain stays deterministic.
// pub type Timestamp = u64;

/// How long a worker has to accept or reject an offer.
pub const OFFER_TTL_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookingState {
    Requested,
    Offered {
        worker: WorkerId,
        expires_at: Timestamp,
    },
    Accepted {
        worker: WorkerId,
    },
    EnRoute {
        worker: WorkerId,
    },
    InProgress {
        worker: WorkerId,
        started_at: Timestamp,
    },
    Completed {
        worker: WorkerId,
        total: Money,
    },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Offer { worker: WorkerId, now: Timestamp },
    Accept { now: Timestamp },
    Reject { now: Timestamp },
    Expire { now: Timestamp },
    Depart,
    Start { now: Timestamp },
    Finish { total: Money },
    Cancel,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TransitionError {
    #[error("illegal transition from current state")]
    Illegal,
    #[error("offer has expired")]
    OfferExpired,
    #[error("offer has not expired yet")]
    NotExpired,
    #[error("worker already declined this booking")]
    AlreadyDeclined,
    #[error("offer deadline overflowed")]
    TimeOverflow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booking {
    pub id: BookingId,
    pub customer: CustomerId,
    pub state: BookingState,
    /// Workers who rejected, or let an offer expire. They are never offered this booking again.
    pub declined: Vec<WorkerId>,
    pub slot: TimeSlot,
}

impl Booking {
    pub fn new(id: BookingId, customer: CustomerId, slot: TimeSlot) -> Self {
        Self {
            id,
            customer,
            slot,
            state: BookingState::Requested,
            declined: Vec::new(),
        }
    }

    /// Back to `Requested`, remembering that this worker declined.
    fn declined_by(&self, worker: WorkerId) -> Booking {
        let mut declined = self.declined.clone();
        declined.push(worker);
        Booking {
            state: BookingState::Requested,
            declined,
            ..self.clone()
        }
    }

    /// Pure transition: returns a new Booking or an error. Never mutates.
    pub fn apply(&self, event: Event) -> Result<Booking, TransitionError> {
        use BookingState::*;
        let next = match (&self.state, event) {
            (Requested, Event::Offer { worker, now }) => {
                if self.declined.contains(&worker) {
                    return Err(TransitionError::AlreadyDeclined);
                }
                let expires_at = now
                    .checked_add(OFFER_TTL_SECS)
                    .ok_or(TransitionError::TimeOverflow)?;
                Offered { worker, expires_at }
            }
            (Offered { worker, expires_at }, Event::Accept { now }) => {
                if now > *expires_at {
                    return Err(TransitionError::OfferExpired);
                }
                Accepted { worker: *worker }
            }
            (Offered { worker, expires_at }, Event::Reject { now }) => {
                if now > *expires_at {
                    return Err(TransitionError::OfferExpired);
                }
                return Ok(self.declined_by(*worker));
            }
            (Offered { worker, expires_at }, Event::Expire { now }) => {
                if now <= *expires_at {
                    return Err(TransitionError::NotExpired);
                }
                return Ok(self.declined_by(*worker));
            }
            (Accepted { worker }, Event::Depart) => EnRoute { worker: *worker },
            (EnRoute { worker }, Event::Start { now }) => InProgress {
                worker: *worker,
                started_at: now,
            },
            (InProgress { worker, .. }, Event::Finish { total }) => Completed {
                worker: *worker,
                total,
            },
            (Requested | Offered { .. } | Accepted { .. } | EnRoute { .. }, Event::Cancel) => {
                Cancelled
            }
            _ => return Err(TransitionError::Illegal),
        };
        Ok(Booking {
            state: next,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn booking() -> Booking {
        Booking::new(
            BookingId(Uuid::new_v4()),
            CustomerId(Uuid::new_v4()),
            TimeSlot::new(1000, 2000).unwrap(),
        )
    }

    fn worker() -> WorkerId {
        WorkerId(Uuid::new_v4())
    }

    #[test]
    fn happy_path() {
        let w = worker();
        // Offer at now = 40 gives a deadline of 100.
        let b = booking()
            .apply(Event::Offer { worker: w, now: 40 })
            .unwrap()
            .apply(Event::Accept { now: 50 })
            .unwrap()
            .apply(Event::Depart)
            .unwrap()
            .apply(Event::Start { now: 60 })
            .unwrap()
            .apply(Event::Finish {
                total: Money::from_paise(50_000),
            })
            .unwrap();
        assert!(matches!(b.state, BookingState::Completed { .. }));
    }

    #[test]
    fn expired_offer_cannot_be_accepted() {
        // Deadline is 60.
        let b = booking()
            .apply(Event::Offer {
                worker: worker(),
                now: 0,
            })
            .unwrap();
        assert_eq!(
            b.apply(Event::Accept { now: 61 }),
            Err(TransitionError::OfferExpired)
        );
    }

    #[test]
    fn accept_at_exact_deadline_works() {
        let b = booking()
            .apply(Event::Offer {
                worker: worker(),
                now: 0,
            })
            .unwrap();
        assert!(b.apply(Event::Accept { now: 60 }).is_ok());
    }

    #[test]
    fn terminal_states_never_transition() {
        let b = booking().apply(Event::Cancel).unwrap();
        assert_eq!(b.apply(Event::Depart), Err(TransitionError::Illegal));
    }

    #[test]
    fn reject_in_time_returns_to_requested_and_records_decline() {
        let w = worker();
        let b = booking()
            .apply(Event::Offer { worker: w, now: 0 })
            .unwrap()
            .apply(Event::Reject { now: 30 })
            .unwrap();
        assert_eq!(b.state, BookingState::Requested);
        assert_eq!(b.declined, vec![w]);
    }

    #[test]
    fn reject_after_deadline_fails() {
        let b = booking()
            .apply(Event::Offer {
                worker: worker(),
                now: 0,
            })
            .unwrap();
        assert_eq!(
            b.apply(Event::Reject { now: 61 }),
            Err(TransitionError::OfferExpired)
        );
    }

    #[test]
    fn expire_before_or_at_deadline_fails() {
        let b = booking()
            .apply(Event::Offer {
                worker: worker(),
                now: 0,
            })
            .unwrap();
        assert_eq!(
            b.apply(Event::Expire { now: 59 }),
            Err(TransitionError::NotExpired)
        );
        assert_eq!(
            b.apply(Event::Expire { now: 60 }),
            Err(TransitionError::NotExpired)
        );
    }

    #[test]
    fn expire_after_deadline_returns_to_requested_and_records_decline() {
        let w = worker();
        let b = booking()
            .apply(Event::Offer { worker: w, now: 0 })
            .unwrap()
            .apply(Event::Expire { now: 61 })
            .unwrap();
        assert_eq!(b.state, BookingState::Requested);
        assert_eq!(b.declined, vec![w]);
    }

    #[test]
    fn declined_worker_cannot_be_offered_again() {
        let w = worker();
        let b = booking()
            .apply(Event::Offer { worker: w, now: 0 })
            .unwrap()
            .apply(Event::Reject { now: 10 })
            .unwrap();
        assert_eq!(
            b.apply(Event::Offer { worker: w, now: 20 }),
            Err(TransitionError::AlreadyDeclined)
        );
    }

    #[test]
    fn offer_deadline_overflow_is_an_error() {
        assert_eq!(
            booking().apply(Event::Offer {
                worker: worker(),
                now: u64::MAX
            }),
            Err(TransitionError::TimeOverflow)
        );
    }
}
