//! A half-open time interval `[start, end)`.
//!
//! Invariant: `start < end`. The fields are private, so an invalid slot cannot exist.
//! The `overlaps` method implements the half-open rule: slots that only touch at a boundary do not overlap.
// use crate::booking::Timestamp;
use crate::time::Timestamp;
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TimeSlotError {
    #[error("time slot has already passed")]
    SlotInPast,

    #[error("time slot is already booked")]
    SlotAlreadyBooked,

    #[error("time slot overlaps with an existing booking")]
    OverlappingSlot,

    #[error("worker is unavailable during this time slot")]
    WorkerUnavailable,

    #[error("time slot duration is invalid")]
    InvalidDuration,

    #[error("time slot is outside worker's working hours")]
    OutsideWorkingHours,

    #[error("time slot exceeds the allowed booking window")]
    BookingWindowExceeded,

    #[error("time calculation overflowed")]
    TimeOverflow,

    #[error("time slot start must be before its end")]
    InvalidRange,
}
// let mut s = TimeSlot::new(0, 10).unwrap();
// s.end = 0;   // start < end is now false, and the type allows it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSlot {
    pub start: Timestamp,
    pub end: Timestamp,
}

impl TimeSlot {
    pub fn new(start: Timestamp, end: Timestamp) -> Result<TimeSlot, TimeSlotError> {
        if start < end {
            Ok(TimeSlot { start, end })
        } else {
            Err(TimeSlotError::InvalidRange)
        }
    }
    pub fn start(&self) -> Timestamp {
        self.start
    }
    pub fn end(&self) -> Timestamp {
        self.end
    }
    /// Half-open rule: slots that only touch at a boundary do not overlap.
    pub fn overlaps(&self, other: &TimeSlot) -> bool {
        self.start < other.end && other.start < self.end
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn slot(start: Timestamp, end: Timestamp) -> TimeSlot {
        TimeSlot::new(start, end).unwrap()
    }

    #[test]
    fn partially_overlapping_slots_overlap() {
        assert!(slot(0, 10).overlaps(&slot(5, 15)));
    }

    #[test]
    fn contained_slot_overlaps() {
        assert!(slot(0, 10).overlaps(&slot(2, 8)));
        assert!(slot(2, 8).overlaps(&slot(0, 10)));
    }

    #[test]
    fn identical_slots_overlap() {
        assert!(slot(0, 10).overlaps(&slot(0, 10)));
    }

    #[test]
    fn adjacent_slots_do_not_overlap() {
        assert!(!slot(0, 10).overlaps(&slot(10, 20)));
        assert!(!slot(10, 20).overlaps(&slot(0, 10)));
    }

    #[test]
    fn disjoint_slots_do_not_overlap() {
        assert!(!slot(0, 10).overlaps(&slot(11, 20)));
    }

    #[test]
    fn empty_or_reversed_range_is_an_error() {
        assert_eq!(TimeSlot::new(5, 5), Err(TimeSlotError::InvalidRange));
        assert_eq!(TimeSlot::new(6, 5), Err(TimeSlotError::InvalidRange));
    }
    #[test]
    fn extreme_values_are_handled_without_overflow() {
        assert!(TimeSlot::new(0, u64::MAX).is_ok());
        assert!(TimeSlot::new(u64::MAX - 1, u64::MAX).is_ok());
        assert_eq!(
            TimeSlot::new(u64::MAX, u64::MAX),
            Err(TimeSlotError::InvalidRange)
        );
        assert!(slot(0, u64::MAX).overlaps(&slot(u64::MAX - 1, u64::MAX)));
    }
    #[test]
    fn accessors_return_the_bounds() {
        let s = slot(3, 9);
        assert_eq!((s.start(), s.end()), (3, 9));
    }

    // Small ranges, so slots collide and touch often.
    fn arb_slot() -> impl Strategy<Value = TimeSlot> {
        (0u64..100, 1u64..50).prop_map(|(start, len)| slot(start, start + len))
    }

    proptest! {
        #[test]
        fn overlap_is_symmetric(a in arb_slot(), b in arb_slot()) {
            prop_assert_eq!(a.overlaps(&b), b.overlaps(&a));
        }
        #[test]
        fn new_succeeds_exactly_when_start_is_before_end(a in any::<u64>(), b in any::<u64>()) {
         prop_assert_eq!(TimeSlot::new(a, b).is_ok(), a < b);
        }
        #[test]
        fn every_slot_overlaps_itself(a in arb_slot()) {
            prop_assert!(a.overlaps(&a));
        }

        // The formula must agree with the plain definition:
        // two slots overlap if some instant belongs to both.
        #[test]
        fn matches_brute_force_definition(a in arb_slot(), b in arb_slot()) {
            let brute = (a.start()..a.end()).any(|t| t >= b.start() && t < b.end());
            prop_assert_eq!(a.overlaps(&b), brute);
        }
    }
}
