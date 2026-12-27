//! The `Worker` aggregate owns a worker's schedule and enforces ADR-0002:
//! a worker never holds two overlapping reservations.
//!
//! Pure domain code: no I/O, no async. Operations take `&self` and return a new `Worker`,
//! so a failed operation can never leave a half-changed worker behind.

use crate::ids::{BookingId, WorkerId};
use crate::time_slot::TimeSlot;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WorkerError {
    #[error("time slot overlaps with an existing reservation")]
    Overlaps,
    #[error("booking already holds a different time slot")]
    BookingAlreadyReserved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    id: WorkerId,
    // Private on purpose: the only way to change the schedule is `reserve` / `release`.
    reservations: Vec<(BookingId, TimeSlot)>,
}

impl Worker {
    pub fn new(id: WorkerId) -> Self {
        Self {
            id,
            reservations: Vec::new(),
        }
    }

    pub fn id(&self) -> WorkerId {
        self.id
    }

    pub fn reservations(&self) -> &[(BookingId, TimeSlot)] {
        &self.reservations
    }

    pub fn slot_of(&self, booking: BookingId) -> Option<TimeSlot> {
        self.reservations
            .iter()
            .find(|(b, _)| *b == booking)
            .map(|(_, slot)| *slot)
    }

    /// Check and insert in one step, so the overlap rule cannot be skipped.
    ///
    /// - Same booking, same slot: no-op (idempotent, safe to retry).
    /// - Same booking, different slot: `BookingAlreadyReserved`.
    /// - Slot overlaps another reservation: `Overlaps`.
    pub fn reserve(&self, booking: BookingId, slot: TimeSlot) -> Result<Worker, WorkerError> {
        if let Some(existing) = self.slot_of(booking) {
            return if existing == slot {
                Ok(self.clone())
            } else {
                Err(WorkerError::BookingAlreadyReserved)
            };
        }
        if self.reservations.iter().any(|(_, s)| s.overlaps(&slot)) {
            return Err(WorkerError::Overlaps);
        }
        let mut reservations = self.reservations.clone();
        reservations.push((booking, slot));
        Ok(Worker {
            id: self.id,
            reservations,
        })
    }

    /// Releasing a booking that holds no slot is a no-op.
    pub fn release(&self, booking: BookingId) -> Worker {
        let reservations = self
            .reservations
            .iter()
            .copied()
            .filter(|(b, _)| *b != booking)
            .collect();
        Worker {
            id: self.id,
            reservations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use uuid::Uuid;

    fn slot(start: u64, end: u64) -> TimeSlot {
        TimeSlot::new(start, end).unwrap()
    }

    fn booking(n: u128) -> BookingId {
        BookingId(Uuid::from_u128(n))
    }

    fn worker() -> Worker {
        Worker::new(WorkerId(Uuid::nil()))
    }

    #[test]
    fn reserve_into_empty_schedule_works() {
        let w = worker().reserve(booking(1), slot(0, 10)).unwrap();
        assert_eq!(w.slot_of(booking(1)), Some(slot(0, 10)));
    }

    #[test]
    fn overlapping_reservation_fails() {
        let w = worker().reserve(booking(1), slot(0, 10)).unwrap();
        assert_eq!(
            w.reserve(booking(2), slot(5, 15)),
            Err(WorkerError::Overlaps)
        );
    }

    #[test]
    fn touching_slots_both_fit() {
        let w = worker()
            .reserve(booking(1), slot(0, 10))
            .unwrap()
            .reserve(booking(2), slot(10, 20))
            .unwrap();
        assert_eq!(w.reservations().len(), 2);
    }

    #[test]
    fn same_booking_same_slot_is_a_noop() {
        let once = worker().reserve(booking(1), slot(0, 10)).unwrap();
        let twice = once.reserve(booking(1), slot(0, 10)).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn same_booking_different_slot_is_an_error() {
        let w = worker().reserve(booking(1), slot(0, 10)).unwrap();
        assert_eq!(
            w.reserve(booking(1), slot(20, 30)),
            Err(WorkerError::BookingAlreadyReserved)
        );
    }

    #[test]
    fn release_of_unknown_booking_is_a_noop() {
        let w = worker().reserve(booking(1), slot(0, 10)).unwrap();
        assert_eq!(w.release(booking(99)), w);
    }

    #[test]
    fn release_frees_the_slot() {
        let w = worker()
            .reserve(booking(1), slot(0, 10))
            .unwrap()
            .release(booking(1))
            .reserve(booking(2), slot(5, 15))
            .unwrap();
        assert_eq!(w.slot_of(booking(2)), Some(slot(5, 15)));
        assert_eq!(w.slot_of(booking(1)), None);
    }

    // ---- property tests ----

    #[derive(Debug, Clone)]
    enum Op {
        Reserve(u128, TimeSlot),
        Release(u128),
    }

    // Small ranges: few booking ids and slots that collide often.
    fn arb_slot() -> impl Strategy<Value = TimeSlot> {
        (0u64..100, 1u64..50).prop_map(|(start, len)| slot(start, start + len))
    }

    fn arb_op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => (0u128..5, arb_slot()).prop_map(|(b, s)| Op::Reserve(b, s)),
            1 => (0u128..5).prop_map(Op::Release),
        ]
    }

    // Applies ops, ignoring rejected reserves.
    fn build(ops: &[Op]) -> Worker {
        let mut w = worker();
        for op in ops {
            w = match op {
                Op::Reserve(b, s) => w.reserve(booking(*b), *s).unwrap_or(w),
                Op::Release(b) => w.release(booking(*b)),
            };
        }
        w
    }

    proptest! {
        // The real Worker must agree with a deliberately dumb model after every operation,
        // and its schedule must never contain two overlapping slots.
        #[test]
        fn matches_simple_model_and_never_overlaps(
            ops in prop::collection::vec(arb_op(), 0..60)
        ) {
            let mut w = worker();
            let mut model: Vec<(u128, TimeSlot)> = Vec::new();

            for op in ops {
                match op {
                    Op::Reserve(b, s) => {
                        let expected: Result<(), WorkerError> =
                            match model.iter().find(|(id, _)| *id == b) {
                                Some((_, existing)) if *existing == s => Ok(()),
                                Some(_) => Err(WorkerError::BookingAlreadyReserved),
                                None if model.iter().any(|(_, m)| m.overlaps(&s)) => {
                                    Err(WorkerError::Overlaps)
                                }
                                None => Ok(()),
                            };
                        let was_present = model.iter().any(|(id, _)| *id == b);
                        let result = w.reserve(booking(b), s);

                        prop_assert_eq!(result.as_ref().err(), expected.as_ref().err());

                        if let Ok(next) = result {
                            w = next;
                            if !was_present {
                                model.push((b, s));
                            }
                        }
                    }
                    Op::Release(b) => {
                        w = w.release(booking(b));
                        model.retain(|(id, _)| *id != b);
                    }
                }

                // No two reserved slots overlap.
                let res = w.reservations();
                for (i, (_, a)) in res.iter().enumerate() {
                    for (_, other) in res.iter().skip(i + 1) {
                        prop_assert!(!a.overlaps(other));
                    }
                }

                // Same contents as the model.
                prop_assert_eq!(res.len(), model.len());
                for (id, s) in &model {
                    prop_assert_eq!(w.slot_of(booking(*id)), Some(*s));
                }
            }
        }

        #[test]
        fn reserve_then_release_restores_the_schedule(
            ops in prop::collection::vec(arb_op(), 0..30),
            b in 0u128..5,
            s in arb_slot(),
        ) {
            let before = build(&ops);
            if before.slot_of(booking(b)).is_none() {
                if let Ok(reserved) = before.reserve(booking(b), s) {
                    prop_assert_eq!(reserved.release(booking(b)), before);
                }
            }
        }

        #[test]
        fn reserve_is_idempotent(
            ops in prop::collection::vec(arb_op(), 0..30),
            b in 0u128..5,
            s in arb_slot(),
        ) {
            let before = build(&ops);
            if let Ok(once) = before.reserve(booking(b), s) {
                prop_assert_eq!(once.reserve(booking(b), s), Ok(once.clone()));
            }
        }
    }
}
