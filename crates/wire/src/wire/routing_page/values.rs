//! The small pieces the page's replies and requests are made of.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A score, a difficulty or a percentage that routing serves and the app
/// may send back. A whole number is written as one, so a value that came as
/// `2189` never leaves as `2189.0`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Deserialize)]
#[serde(transparent)]
pub struct Number(f64);

impl Number {
    pub fn get(self) -> f64 {
        self.0
    }

    /// The number as an integer, where writing it as one loses nothing.
    fn whole(self) -> Option<i64> {
        /// Every integer up to here is exact in a 64-bit float.
        const EXACT: f64 = 9_007_199_254_740_992.;
        (self.0.fract() == 0. && self.0.abs() <= EXACT).then_some(self.0 as i64)
    }
}

impl From<u32> for Number {
    fn from(value: u32) -> Self {
        Self(value.into())
    }
}

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.whole() {
            Some(whole) => serializer.serialize_i64(whole),
            None => serializer.serialize_f64(self.0),
        }
    }
}

/// The digits as served, with no decimals on a whole number.
impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A member newer than the recorded samples, whose null means something
/// else than its absence. While a module leaves it out, the part of the page
/// that needs it is left out too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Added<T> {
    /// The reply has no such member.
    #[default]
    Absent,
    /// The reply gives it as null.
    Null,
    Given(T),
}

impl<T> Added<T> {
    /// The value, when the reply gives one.
    pub fn given(&self) -> Option<&T> {
        match self {
            Self::Given(value) => Some(value),
            Self::Absent | Self::Null => None,
        }
    }
}

/// Used with `#[serde(default)]`, which supplies [`Added::Absent`].
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Added<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::deserialize(deserializer)? {
            Some(value) => Self::Given(value),
            None => Self::Null,
        })
    }
}

/// For a member that may be null but not left out. Without this, serde reads
/// a missing [`Option`] as null, and the page would say something routing
/// never said, such as that no model takes a job.
pub(super) fn present<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer)
}

/// For a list that says the same empty, null or left out: there is nothing
/// to show.
pub(super) fn list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}
