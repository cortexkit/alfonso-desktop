use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A title is only a display label. An unusable one must not cost the package
/// row or change the full name that identifies it.
pub(super) fn optional<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    let Value::String(title) = Value::deserialize(from)? else {
        return Ok(None);
    };
    Ok(valid(&title).then_some(title))
}

pub(super) fn valid(title: &str) -> bool {
    (1..=64).contains(&title.len())
        && title.trim() == title
        && !title.chars().any(super::disguises_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(title: &str) -> Option<String> {
        optional(Value::String(title.into())).unwrap()
    }

    #[test]
    fn catalog_title_size_counts_utf8_bytes_and_keeps_the_original() {
        let at_limit = "雪".repeat(21) + "a";
        let too_long = "雪".repeat(21) + "é";
        assert_eq!(read(&at_limit).as_deref(), Some(at_limit.as_str()));
        assert_eq!(read(&too_long), None);
        assert_eq!(read("雪  原").as_deref(), Some("雪  原"));
        assert_eq!(read("a").as_deref(), Some("a"));
    }

    #[test]
    fn catalog_title_rejects_padding_controls_line_separators_and_bidi_marks() {
        for title in ["", " leading", "trailing\u{a0}"] {
            assert_eq!(read(title), None, "accepted {title:?}");
        }
        let forbidden = ('\0'..='\u{1f}')
            .chain('\u{7f}'..='\u{9f}')
            .chain(['\u{2028}', '\u{2029}', '\u{061c}', '\u{200e}', '\u{200f}'])
            .chain('\u{202a}'..='\u{202e}')
            .chain('\u{2066}'..='\u{2069}');
        for ch in forbidden {
            assert_eq!(read(&format!("Start{ch}End")), None, "accepted {ch:?}");
        }
    }
}
