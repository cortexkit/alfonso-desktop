use std::borrow::Cow;

use chrono::Datelike as _;

use crate::{
    clock::Zone,
    model::{clock, day},
    wire::flows::{Name, NamePart},
};

#[derive(Clone, Copy, Default)]
pub struct NameClock {
    pub now: i64,
    pub zone: Zone,
}

/// Keep Basal's supplied flow name. Only time parts change for the reader's
/// time zone and calendar day; Basal supplies the words around them, including “at”.
pub fn flow_name(name: &Name, clock_at: NameClock) -> Cow<'_, str> {
    let plain = || Cow::Borrowed(name.text.as_str());
    if !name
        .parts
        .iter()
        .any(|part| matches!(part, NamePart::Time { .. }))
    {
        return plain();
    }
    let Some(now) = clock_at.zone.at(clock_at.now) else {
        return plain();
    };
    let mut words = String::new();
    for part in &name.parts {
        match part {
            NamePart::Text { text } => words.push_str(text),
            NamePart::Time { time_ms } => {
                let Some(at) = clock_at.zone.at(*time_ms) else {
                    return plain();
                };
                words.push_str(&clock(*time_ms, clock_at.zone));
                match (at.date_naive() - now.date_naive()).num_days() {
                    0 => {}
                    1 => words.push_str(" tomorrow"),
                    -1 => words.push_str(" yesterday"),
                    _ => {
                        use std::fmt::Write as _;
                        let _ = write!(words, " on {}", day(*time_ms, clock_at.zone));
                        if at.year() != now.year() {
                            let _ = write!(words, " {}", at.year());
                        }
                    }
                }
            }
        }
    }
    Cow::Owned(words)
}
