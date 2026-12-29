//! Values inside the desktop's English sentences must
//! use the same language as the surrounding sentence, not the chat's.

pub mod clock {
    pub use alfonso_chat::clock::*;
    use sentences::Language::English;

    pub fn clock(ms: i64, zone: Zone) -> String {
        alfonso_chat::clock::clock(ms, zone, English)
    }
    pub fn clock_seconds(ms: i64, zone: Zone) -> String {
        alfonso_chat::clock::clock_seconds(ms, zone, English)
    }
    pub fn day(ms: i64, zone: Zone) -> String {
        alfonso_chat::clock::day(ms, zone, English)
    }
    pub fn written_at(ms: i64, now: i64, zone: Zone) -> String {
        alfonso_chat::clock::written_at(ms, now, zone, English)
    }
    pub fn from_minute(ms: i64, now: i64, zone: Zone) -> String {
        alfonso_chat::clock::from_minute(ms, now, zone, English)
    }
    pub fn written_at_seconds(ms: i64, now: i64, zone: Zone) -> String {
        alfonso_chat::clock::written_at_seconds(ms, now, zone, English)
    }
}

pub mod phrases {
    pub use alfonso_chat::phrases::*;
    use sentences::Language::English;

    pub fn and_list<T: AsRef<str>>(names: &[T]) -> String {
        alfonso_chat::phrases::and_list(names, English)
    }
    pub fn or_list<T: AsRef<str>>(names: &[T]) -> String {
        alfonso_chat::phrases::or_list(names, English)
    }
}

pub mod sizes {
    pub use alfonso_chat::sizes::*;

    pub fn size(bytes: u64) -> String {
        alfonso_chat::sizes::size(bytes, sentences::Language::English)
    }
}

pub mod money {
    pub use alfonso_chat::money::*;
    use sentences::Language::English;

    pub fn dollars(cents: u64) -> String {
        alfonso_chat::money::dollars(cents, English)
    }

    pub fn of_nanos(nanos: u64) -> String {
        alfonso_chat::money::of_nanos(nanos, English)
    }

    pub fn group_digits(digits: &str) -> String {
        alfonso_chat::money::group_digits(digits, English)
    }
}

pub mod typed_number {
    pub use alfonso_chat::typed_number::*;

    pub fn write_with_point(pointed: &str) -> String {
        alfonso_chat::typed_number::write_with_point(pointed, sentences::Language::English)
    }
}

pub mod spend_pause {
    pub use alfonso_chat::spend_pause::*;

    pub fn paused(limit: &SpendLimit, card: bool, now: i64, zone: crate::clock::Zone) -> String {
        alfonso_chat::spend_pause::paused(limit, card, now, zone, sentences::Language::English)
    }
}
