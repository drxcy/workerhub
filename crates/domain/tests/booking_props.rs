//! Property tests for the booking state machine.

use domain::booking::{Booking, BookingState, Event, TransitionError, OFFER_TTL_SECS};
use domain::ids::{BookingId, CustomerId, WorkerId};
use domain::money::Money;
use domain::time_slot::TimeSlot;
use proptest::prelude::*;
use uuid::Uuid;

// 1. Event generator
fn arb_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => (0u128..3, 0u64..200).prop_map(|(w, now)| Event::Offer {
            worker: WorkerId(Uuid::from_u128(w)),
            now,
        }),
        4 => (0u64..200).prop_map(|now| Event::Accept { now }),
        2 => (0u64..200).prop_map(|now| Event::Reject { now }),
        2 => (0u64..200).prop_map(|now| Event::Expire { now }),
        4 => Just(Event::Depart),
        4 => (0u64..200).prop_map(|now| Event::Start { now }),
        4 => (0u64..1_000_000).prop_map(|p| Event::Finish {
            total: Money::from_paise(p),
        }),
        1 => Just(Event::Cancel),
    ]
}

// 2. Helper functions
fn worker_of(state: &BookingState) -> Option<WorkerId> {
    match state {
        BookingState::Offered { worker, .. }
        | BookingState::Accepted { worker }
        | BookingState::EnRoute { worker }
        | BookingState::InProgress { worker, .. }
        | BookingState::Completed { worker, .. } => Some(*worker),
        BookingState::Requested | BookingState::Cancelled => None,
    }
}

fn is_terminal(state: &BookingState) -> bool {
    matches!(
        state,
        BookingState::Completed { .. } | BookingState::Cancelled
    )
}

// 3. Property-based test
proptest! {
    #[test]
    fn invariants_hold_for_any_event_sequence(
        events in prop::collection::vec(arb_event(), 0..60)
    ) {
        let slot = TimeSlot::new(1000, 2000).unwrap();
        let mut booking = Booking::new(
            BookingId(Uuid::nil()),
            CustomerId(Uuid::nil()),
            slot,
        );

        for event in events {
            let before = booking.clone();
            let result = booking.apply(event.clone());

            // a. Accept and Reject expiration boundary.
            if let (
                BookingState::Offered { expires_at, .. },
                Event::Accept { now } | Event::Reject { now },
            ) = (&before.state, &event) {
                if now <= expires_at {
                    prop_assert!(result.is_ok());
                } else {
                    prop_assert_eq!(&result, &Err(TransitionError::OfferExpired));
                }
            }

            // a2. Expire boundary.
            if let (
                BookingState::Offered { expires_at, .. },
                Event::Expire { now },
            ) = (&before.state, &event) {
                if now > expires_at {
                    prop_assert!(result.is_ok());
                } else {
                    prop_assert_eq!(&result, &Err(TransitionError::NotExpired));
                }
            }

            // b. Declined workers cannot be offered again; others can.
            if let (
                BookingState::Requested,
                Event::Offer { worker, .. },
            ) = (&before.state, &event) {
                if before.declined.contains(worker) {
                    prop_assert_eq!(&result, &Err(TransitionError::AlreadyDeclined));
                } else {
                    prop_assert!(result.is_ok());
                }
            }

            // f. Terminal states reject everything.
            if is_terminal(&before.state) {
                prop_assert_eq!(&result, &Err(TransitionError::Illegal));
            }

            if let Ok(next) = result {
                // g. Identity never changes.
                prop_assert_eq!(next.id, before.id);
                prop_assert_eq!(next.customer, before.customer);
                prop_assert_eq!(next.slot, before.slot);

                // c. Declined list changes exactly when an offer is rejected or expires.
                match (&before.state, &event) {
                    (
                        BookingState::Offered { worker, .. },
                        Event::Reject { .. } | Event::Expire { .. },
                    ) => {
                        let mut expected = before.declined.clone();
                        expected.push(*worker);
                        prop_assert_eq!(&next.declined, &expected);
                        prop_assert_eq!(&next.state, &BookingState::Requested);
                    }
                    _ => {
                        prop_assert_eq!(&next.declined, &before.declined);
                    }
                }

                // d. Whenever two consecutive states both have a worker, it is the same worker.
                if let (Some(prev), Some(after)) =
                    (worker_of(&before.state), worker_of(&next.state))
                {
                    prop_assert_eq!(prev, after);
                }

                // e. Offers get the correct deadline.
                if let (
                    BookingState::Offered { expires_at, .. },
                    Event::Offer { now, .. },
                ) = (&next.state, &event) {
                    prop_assert_eq!(*expires_at, *now + OFFER_TTL_SECS);
                }

                booking = next;
            }
        }
    }
}

// 4. Separate full-cycle test
#[test]
fn booking_can_be_reoffered_after_worker_rejects() {
    let worker_a = WorkerId(Uuid::from_u128(1));
    let worker_b = WorkerId(Uuid::from_u128(2));
    let slot = TimeSlot::new(1000, 2000).unwrap();
    let mut booking = Booking::new(BookingId(Uuid::nil()), CustomerId(Uuid::nil()), slot);

    // Worker A receives an offer, then rejects.
    booking = booking
        .apply(Event::Offer {
            worker: worker_a,
            now: 10,
        })
        .unwrap();
    booking = booking.apply(Event::Reject { now: 11 }).unwrap();
    assert_eq!(booking.declined, vec![worker_a]);

    // Worker B receives an offer and accepts.
    booking = booking
        .apply(Event::Offer {
            worker: worker_b,
            now: 20,
        })
        .unwrap();
    booking = booking.apply(Event::Accept { now: 21 }).unwrap();
    assert!(matches!(
        &booking.state,
        BookingState::Accepted { worker } if *worker == worker_b
    ));

    // The booking continues through its lifecycle.
    booking = booking.apply(Event::Depart).unwrap();
    booking = booking.apply(Event::Start { now: 22 }).unwrap();
    booking = booking
        .apply(Event::Finish {
            total: Money::from_paise(5000),
        })
        .unwrap();

    assert!(matches!(
        &booking.state,
        BookingState::Completed { worker, .. } if *worker == worker_b
    ));
    assert_eq!(booking.declined, vec![worker_a]);
}
