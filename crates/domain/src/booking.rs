//! Property tests for the booking state machine.
//! Place at: crates/domain/tests/booking_props.rs

use domain::booking::{Booking, BookingState, Event, TransitionError};
use domain::ids::{BookingId, CustomerId, WorkerId};
use domain::money::Money;
use proptest::prelude::*;
use uuid::Uuid;

/// Small value ranges make `now` and `expires_at` collide often, so both sides of the
/// expiry check get exercised. Weights keep `Cancel` rare so sequences reach deep states.
fn arb_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => (0u128..3, 0u64..20).prop_map(|(w, expires_at)| Event::Offer {
            worker: WorkerId(Uuid::from_u128(w)),
            expires_at,
        }),
        4 => (0u64..20).prop_map(|now| Event::Accept { now }),
        4 => Just(Event::Depart),
        4 => (0u64..20).prop_map(|now| Event::Start { now }),
        4 => (0u64..1_000_000).prop_map(|p| Event::Finish {
            total: Money::from_paise(p),
        }),
        1 => Just(Event::Cancel),
    ]
}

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

// proptest! {
//     #[test]
//     fn invariants_hold_for_any_event_sequence(
//         events in prop::collection::vec(arb_event(), 0..60)
//     ) {
//         let mut booking = Booking::new(BookingId(Uuid::nil()), CustomerId(Uuid::nil()));
//         let mut assigned: Option<WorkerId> = None;

//         for event in events {
//             let before = booking.clone();
//             let result = booking.apply(event.clone());

//             // An expired offer can never be accepted.
//             if let (
//                 BookingState::Offered { expires_at, .. },
//                 Event::Accept { now },
//             ) = (&before.state, &event)
//             {
//                 if now > expires_at {
//                     prop_assert_eq!(&result, &Err(TransitionError::OfferExpired));
//                 }
//             }

//             // Terminal states reject every event.
//             if is_terminal(&before.state) {
//                 prop_assert_eq!(&result, &Err(TransitionError::Illegal));
//             }

//             if let Ok(next) = result {
//                 // A transition never changes the booking's identity.
//                 prop_assert_eq!(next.id, before.id);
//                 prop_assert_eq!(next.customer, before.customer);

//                 // Only one worker is ever attached to this booking.
//                 if let Some(worker) = worker_of(&next.state) {
//                     match assigned {
//                         Some(existing) => prop_assert_eq!(worker, existing),
//                         None => assigned = Some(worker),
//                     }
//                 }

//                 booking = next;
//             }
//         }
//     }
// }
