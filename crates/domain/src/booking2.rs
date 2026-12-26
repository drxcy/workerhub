use crate::ids::{BookingId, CustomerId, WorkerId};
use crate::money::Money;

/// Time is passed in as data (seconds since epoch) so the domain stays deterministic.
pub type Timestamp = u64;
// Const offer time limit for reject and accepting offers.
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
    Offer {
        worker: WorkerId,
        now: Timestamp,
    },
    Accept {
        now: Timestamp,
    },
    Reject {
        now: Timestamp,
    },
    Expire {
        now: Timestamp,
    },
    Depart,
    Start {
        now: Timestamp,
    },
    Finish {
        total: Money,
    },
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
    pub declined_workers: Vec<WorkerId>,
}

impl Booking {
    pub fn new(id: BookingId, customer: CustomerId, declined:Vec::new()) -> Self {
        Self {
            id,
            customer,
            state: BookingState::Requested,
        }
    }

    /// Pure transition: returns a new Booking or an error. Never mutates.
    pub fn apply(&self, event: Event) -> Result<Booking, TransitionError> {
        use BookingState::*;
        let next = match (&self.state, event) {
            (Requested, Event::Offer { worker, now }) => {if self.declined.contains(&worker) {
        return Err(TransitionError::AlreadyDeclined);
    }
    let expires_at = now
        .checked_add(OFFER_TTL_SECS)
        .ok_or(TransitionError::TimeOverflow)?;
    Offered { worker, expires_at: now + OFFER_TTL_SECS },
            (Offered { worker, expires_at }, Event::Accept { now }) => {
                if now > *expires_at {
                    return Err(TransitionError::OfferExpired);
                }
                 let mut declined = self.declined.clone();
               declined.push(*worker);
               return Ok(Booking { state: Requested, declined, ..self.clone() });
                Accepted { worker: *worker }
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
        Booking::new(BookingId(Uuid::new_v4()), CustomerId(Uuid::new_v4()))
    }

    #[test]
    fn happy_path() {
        let w = WorkerId(Uuid::new_v4());
        let b = booking()
            .apply(Event::Offer {
                worker: w,
                expires_at: 100,
            })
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
        let w = WorkerId(Uuid::new_v4());
        let b = booking()
            .apply(Event::Offer {
                worker: w,
                expires_at: 10,
            })
            .unwrap();
        assert_eq!(
            b.apply(Event::Accept { now: 11 }),
            Err(TransitionError::OfferExpired)
        );
    }

    #[test]
    fn terminal_states_never_transition() {
        let b = booking().apply(Event::Cancel).unwrap();
        assert_eq!(b.apply(Event::Depart), Err(TransitionError::Illegal));
    }
}
