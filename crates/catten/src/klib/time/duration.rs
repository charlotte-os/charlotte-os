use core::ops::AddAssign;

use crate::klib::constants::{MICROS_PER_SEC, MILLIS_PER_SEC, NANOS_PER_SEC, PICOS_PER_SEC};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ExtDuration {
    picos: u128,
}

impl ExtDuration {
    pub fn from_secs(secs: u128) -> Self {
        ExtDuration {
            picos: secs as u128 * PICOS_PER_SEC as u128,
        }
    }

    pub fn from_millis(millis: u128) -> Self {
        ExtDuration {
            picos: millis as u128 * 1_000_000_000u128,
        }
    }

    pub fn from_micros(micros: u128) -> Self {
        ExtDuration {
            picos: micros as u128 * 1_000_000u128,
        }
    }

    pub fn from_nanos(nanos: u128) -> Self {
        ExtDuration {
            picos: nanos as u128 * 1_000u128,
        }
    }

    pub fn from_picos(picos: u128) -> Self {
        ExtDuration {
            picos: picos as u128,
        }
    }

    pub fn as_secs(&self) -> u128 {
        self.picos / PICOS_PER_SEC
    }

    pub fn as_millis(&self) -> u128 {
        self.picos / (PICOS_PER_SEC / MILLIS_PER_SEC)
    }

    pub fn as_micros(&self) -> u128 {
        self.picos / (PICOS_PER_SEC / MICROS_PER_SEC)
    }

    pub fn as_nanos(&self) -> u128 {
        self.picos / (PICOS_PER_SEC / NANOS_PER_SEC)
    }

    pub fn as_picos(&self) -> u128 {
        self.picos
    }
}

impl core::ops::Div for ExtDuration {
    type Output = ExtDuration;

    fn div(self, rhs: Self) -> Self::Output {
        ExtDuration {
            picos: self.picos / rhs.picos,
        }
    }
}

impl core::ops::Rem for ExtDuration {
    type Output = ExtDuration;

    fn rem(self, rhs: Self) -> Self::Output {
        ExtDuration {
            picos: self.picos % rhs.picos,
        }
    }
}

impl<T: Into<u128>> AddAssign<T> for ExtDuration {
    fn add_assign(&mut self, rhs: T) {
        self.picos += rhs.into();
    }
}

impl core::ops::Sub for ExtDuration {
    type Output = ExtDuration;

    fn sub(self, rhs: Self) -> Self::Output {
        ExtDuration {
            picos: self.picos - rhs.picos,
        }
    }
}

impl Ord for ExtDuration {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.picos.cmp(&other.picos)
    }
}

impl PartialOrd for ExtDuration {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
