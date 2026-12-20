/// Money in paise. Integer only, never negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Money(u64);

impl Money {
    pub fn from_paise(paise: u64) -> Self {
        Self(paise)
    }

    pub fn paise(self) -> u64 {
        self.0
    }

    pub fn checked_add(self, other: Money) -> Option<Money> {
        self.0.checked_add(other.0).map(Money)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_overflow_is_none() {
        assert!(Money::from_paise(u64::MAX)
            .checked_add(Money::from_paise(1))
            .is_none());
    }
}
