//! Usage Limits sends the reason separately from the result. It can change
//! the sentence, never whether a reset was used or which request id to keep.

use crate::clock::Zone;
use cause_words::{Asked, Causes, Reader, Told, Where, tell};
use chrono::Offset;
use sentences::{EnglishZone, Language, english};
use serde_json::Value;

pub(super) fn of(row: &Value, changes: bool) -> Option<Told> {
    let causes = Causes::from_object(row)?;
    let asked = Asked {
        module: "insula",
        changes,
        // A refusal alone doesn't prove we can safely repeat the request.
        same_again: false,
        on: Where::Here,
    };
    let reader = Reader {
        language: Language::English,
        names: &(),
    };
    tell(&causes, &asked, &reader).into_iter().next()
}

pub(super) fn reading(why: &Told, now: i64, zone: Zone, detailed: bool) -> Option<String> {
    let when = EnglishZone {
        now,
        offset: zone.at(now)?.offset().fix(),
    };
    let mut line = english(&why.says, when);
    if let Some(doubt) = &why.doubt {
        line.push(' ');
        line.push_str(&english(doubt, when));
    }
    if detailed {
        if let Some(help) = &why.help {
            line.push(' ');
            line.push_str(&english(help, when));
        }
        for quote in &why.quotes {
            line.push_str("\n“");
            line.push_str(&quote.text);
            line.push('”');
        }
    }
    Some(line)
}

/// Never explain a provider refusal as a success or suggest a different
/// action if the details and the outer result disagree.
pub(in crate::wire) fn reset(row: &Value, codes: &[&str], now: i64, zone: Zone) -> Option<String> {
    let why = of(row, true)?;
    if !why.is_known || !codes.contains(&why.code.as_str()) {
        return None;
    }
    reading(&why, now, zone, true)
}
