//! A half-open time interval `[start, end)`.
//!
//! Invariant: `start < end`. The fields are private, so an invalid slot cannot exist.

use crate::booking::Timestamp;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TimeSlotError {
    #[error("time slot start must be before its end")]
    InvalidRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSlot {
    start: Timestamp,
    end: Timestamp,
}

impl TimeSlot {
    pub fn new(start: Timestamp, end: Timestamp) -> Result<Self, TimeSlotError> {
        if start < end {
            Ok(Self { start, end })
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