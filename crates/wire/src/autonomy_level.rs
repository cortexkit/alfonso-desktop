//! The exact number that Settings and a single Alfonso's Questions editor use.

use std::fmt;

/// A finite number from 0 to 1, independent of how the slider draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level(f64);

impl Eq for Level {} // Level cannot contain NaN.

pub const ALWAYS_WAIT: Level = Level::MIN;
pub const CHECKPOINT: Level = Level(0.4);
pub const HANDS_OFF: Level = Level(0.9);

/// The numbers with a name, lowest first. The slider stands anywhere between
/// them too; these are where a pointer near one of them lands and where a page
/// key goes.
pub const STOPS: [Level; 4] = [ALWAYS_WAIT, CHECKPOINT, HANDS_OFF, Level::MAX];

/// How near a stop a pointer has to be to land on it. Wide enough to hit, and
/// far less than half the way between any two stops.
const CATCH: f64 = 0.02;

/// How many steps of an arrow key it is from 0 to 1. Every stop is one of them.
const STEPS: u32 = 20;

impl Level {
    pub const MIN: Self = Self(0.0);
    pub const MAX: Self = Self(1.0);

    pub fn new(value: f64) -> Option<Self> {
        (0.0..=1.0).contains(&value).then_some(Self(value))
    }

    pub fn get(self) -> f64 {
        self.0
    }

    /// The box takes a decimal, but not a sign or an exponent.
    pub fn parse_text(text: &str) -> Option<Self> {
        let text = crate::typed_number::normalize(text)?;
        let mut dot = false;
        let mut digit = false;
        for byte in text.bytes() {
            match byte {
                b'0'..=b'9' => digit = true,
                b'.' if !dot => dot = true,
                _ => return None,
            }
        }
        digit.then(|| Self::parse_number(&text)).flatten()
    }

    /// From a raw, syntactically valid JSON value, before any float rounding.
    pub(crate) fn from_json_number(token: &str) -> Option<Self> {
        if matches!(token.as_bytes().first(), Some(b'0'..=b'9' | b'-')) {
            Self::parse_number(token)
        } else {
            None
        }
    }

    fn parse_number(text: &str) -> Option<Self> {
        let level = Self::new(text.parse().ok()?)?;
        // Only a rounded endpoint can conceal an out-of-range value or underflow.
        if level != Self::MIN && level != Self::MAX {
            return Some(level);
        }
        let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
        let mantissa = mantissa.strip_prefix('-').unwrap_or(mantissa);
        let whole = mantissa
            .split_once('.')
            .map_or(mantissa, |(whole, _)| whole);
        let mut digits = mantissa.bytes().filter(|&b| b != b'.').enumerate();
        let Some((index, leading)) = digits.find(|&(_, b)| b != b'0') else {
            return Some(level);
        };
        if level == Self::MIN {
            return None;
        }
        // Compare the unrounded decimal with 1 by the place of its first digit.
        let place = whole.len() as i64 - index as i64 - 1;
        let exponent = exponent.parse::<i64>().ok()?;
        let place = place.saturating_add(exponent);
        (place < 0 || (place == 0 && leading == b'1' && digits.all(|(_, b)| b == b'0')))
            .then_some(level)
    }

    /// Where a pointer at `position` puts the slider: on a stop when it is near
    /// one, else on the whole hundredth nearest to it. Never for a held, typed
    /// or read number.
    pub fn at_pointer(position: f32) -> Option<Self> {
        let position = f64::from(position);
        let near = |stop: &Self| (position - stop.0).abs() <= CATCH;
        STOPS
            .into_iter()
            .find(near)
            .or_else(|| Self::hundredth(position))
    }

    /// The whole hundredth from 0 to 1 nearest to `value`.
    pub fn hundredth(value: f64) -> Option<Self> {
        // Dividing whole numbers gives the very number that its decimal does.
        (!value.is_nan()).then(|| Self((value.clamp(0., 1.) * 100.).round() / 100.))
    }

    /// Where a key goes from this exact number: an arrow key to the next
    /// twentieth strictly that way, a page key (`far`) to the next stop. At or
    /// past the end that way it stays.
    pub fn step(self, up: bool, far: bool) -> Self {
        if far {
            return self.next_stop(up);
        }
        let mut steps = (0..=STEPS).map(|n| Self(f64::from(n) / f64::from(STEPS)));
        let next = if up {
            steps.find(|step| step.0 > self.0)
        } else {
            steps.rfind(|step| step.0 < self.0)
        };
        next.unwrap_or(self)
    }

    /// The first stop strictly above this exact number, or strictly below it
    /// when `up` is false. At or past the last stop that way it stays.
    fn next_stop(self, up: bool) -> Self {
        let next = if up {
            STOPS.into_iter().find(|stop| stop.0 > self.0)
        } else {
            STOPS.into_iter().rev().find(|stop| stop.0 < self.0)
        };
        next.unwrap_or(self)
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The box accepts plain decimals, including for very small values.
        // A wire number may carry a zero sign bit, which the box doesn't use.
        let value = if *self == Self::MIN { 0.0 } else { self.0 };
        write!(f, "{value}")
    }
}

/// The only edits that can be sent for a single Alfonso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Set(Level),
    Inherit,
}

/// What the editor holds separately from its saved value; typing is not a
/// choice to inherit, even when the box is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Draft {
    #[default]
    Untouched,
    Text(String),
    Inherit,
}

impl Draft {
    pub fn change(&self) -> Option<Change> {
        match self {
            Self::Untouched => None,
            Self::Text(text) => Level::parse_text(text).map(Change::Set),
            Self::Inherit => Some(Change::Inherit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(text: &str) -> Level {
        Level::parse_text(text).unwrap_or_else(|| panic!("invalid level {text:?}"))
    }

    #[test]
    fn only_a_complete_in_range_decimal_stages_a_number() {
        for (text, expected) in [
            ("0", 0.0),
            ("0.", 0.0),
            (".4", 0.4),
            ("00.3720", 0.372),
            ("0,350", 0.35),
            (" 0,4 ", 0.4),
            ("1,0", 1.0),
            ("1", 1.0),
        ] {
            let draft = Draft::Text(text.to_owned());
            assert_eq!(draft.change(), Some(Change::Set(Level(expected))), "{text}");
            assert_eq!(draft, Draft::Text(text.to_owned()));
        }
        for text in [
            "",
            ".",
            "..4",
            "0..1",
            "-0",
            "-0.1",
            "+0.2",
            "1e-2",
            "0,",
            "1,001",
            "1,0001",
            "0. 4",
            "0_4",
            "０.４",
            "NaN",
            "inf",
            "2",
            "1.00000000000000001",
            "01.00000000000000001",
            &"9".repeat(400),
            &format!("0.{}1", "0".repeat(400)),
        ] {
            let draft = Draft::Text(text.to_owned());
            assert_eq!(draft.change(), None, "{text:?}");
            assert_eq!(draft, Draft::Text(text.to_owned()));
        }
        assert_eq!(level("0.99999999999999999"), Level::MAX);
        assert_eq!(Level::new(f64::NAN), None);
        assert_eq!(Level::new(f64::INFINITY), None);
    }

    #[test]
    fn empty_text_neither_keeps_the_previous_number_nor_stages_inheritance() {
        let mut draft = Draft::Text("0.372".into());
        assert_eq!(draft.change(), Some(Change::Set(Level(0.372))));
        draft = Draft::Text(String::new());
        assert_ne!(draft, Draft::Untouched);
        assert_eq!(draft.change(), None);
        assert_eq!(Draft::Untouched.change(), None);
        assert_eq!(Draft::Inherit.change(), Some(Change::Inherit));
    }

    #[test]
    fn a_page_key_goes_to_the_next_stop_strictly_that_way_from_the_exact_number() {
        for (start, up, expected) in [
            ("0", true, "0.4"),
            ("0.372", true, "0.4"),
            ("0.372", false, "0"),
            ("0.4", true, "0.9"),
            ("0.4", false, "0"),
            ("0.40000000000000002", true, "0.9"),
            ("0.400001", false, "0.4"),
            ("0.9", true, "1"),
            ("0.95", false, "0.9"),
            ("0.99999", true, "1"),
            ("1", false, "0.9"),
            ("1", true, "1"),
            ("0", false, "0"),
        ] {
            let moved = level(start).step(up, true);
            assert_eq!(moved, level(expected), "{start} up {up}");
            assert_eq!(moved.to_string(), expected);
        }
        assert_eq!(STOPS, [ALWAYS_WAIT, CHECKPOINT, HANDS_OFF, Level::MAX]);
    }

    #[test]
    fn an_arrow_goes_to_the_next_twentieth_and_passes_every_stop() {
        for (start, up, expected) in [
            ("0", true, "0.05"),
            ("0.372", true, "0.4"),
            ("0.372", false, "0.35"),
            ("0.4", true, "0.45"),
            ("0.4", false, "0.35"),
            ("0.40000000000000002", false, "0.35"),
            ("0.97", true, "1"),
            ("1", false, "0.95"),
            ("1", true, "1"),
            ("0", false, "0"),
        ] {
            let moved = level(start).step(up, false);
            assert_eq!(moved, level(expected), "{start} up {up}");
            assert_eq!(moved.to_string(), expected);
        }
        let mut at = Level::MIN;
        let mut passed = vec![at];
        while at != Level::MAX {
            at = at.step(true, false);
            passed.push(at);
        }
        assert_eq!(passed.len(), 21);
        assert!(STOPS.iter().all(|stop| passed.contains(stop)));
    }

    #[test]
    fn a_pointer_lands_on_a_stop_near_it_and_anywhere_else_on_a_hundredth() {
        for (position, expected) in [
            (0.0, "0"),
            (0.019, "0"),
            (0.03, "0.03"),
            (0.2, "0.2"),
            (0.372, "0.37"),
            (0.385, "0.4"),
            (0.415, "0.4"),
            (0.43, "0.43"),
            (0.555, "0.56"),
            (0.885, "0.9"),
            (0.95, "0.95"),
            (0.985, "1"),
            (-3.0, "0"),
            (7.0, "1"),
        ] {
            let at = Level::at_pointer(position);
            assert_eq!(at, Some(level(expected)), "{position}");
            assert_eq!(at.unwrap().to_string(), expected);
        }
        assert_eq!(Level::at_pointer(f32::NAN), None);
        assert_eq!(Level::hundredth(0.4149), Some(level("0.41")));
        assert_eq!(
            [ALWAYS_WAIT.get(), CHECKPOINT.get(), HANDS_OFF.get()],
            [0.0, 0.4, 0.9]
        );
    }

    #[test]
    fn display_is_a_shortest_round_trip_decimal_without_an_exponent() {
        let tiny = Level(f64::from_bits(1));
        assert_eq!(tiny.to_string(), format!("0.{}5", "0".repeat(323)));
        assert_eq!(level(&tiny.to_string()), tiny);
        for text in ["0", "1", "0.372", "0.3723456789012345", "0.00000001"] {
            assert_eq!(level(text).to_string(), text);
        }
        assert_eq!(Level(-0.0).to_string(), "0");
    }
}
