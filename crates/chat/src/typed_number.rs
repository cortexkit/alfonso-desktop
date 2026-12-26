//! Numbers as a person types them. Commas may group the digits of a whole
//! number in threes ("1,234,567.8"), as the app writes its own numbers. Many
//! people write a decimal comma ("0,35"); such a number is refused rather than
//! guessed at, in words that say how to write it.

/// `text` without the commas that group the digits of its number. None where
/// a comma can't group them.
pub fn ungrouped(text: &str) -> Option<String> {
    if !text.contains(',') {
        return Some(text.to_owned());
    }
    let part = |c: char| c.is_ascii_digit() || matches!(c, ',' | '.');
    let (before, rest) = text.split_at(text.find(part)?);
    let end = rest.find(|c: char| !part(c)).unwrap_or(rest.len());
    let (number, after) = rest.split_at(end);
    let (whole, fraction) = number.split_at(number.find('.').unwrap_or(number.len()));
    if [before, fraction, after].iter().any(|s| s.contains(',')) {
        return None;
    }
    Some(format!("{before}{}{fraction}{after}", joined(whole, ',')?))
}

/// The digits of a whole number that `separator` groups in threes: one to
/// three digits first, which don't begin with a 0, and then groups of three.
/// None for anything else, so neither "12,50" nor "0,350" is a whole number.
pub(crate) fn joined(whole: &str, separator: char) -> Option<String> {
    let digits = |group: &str| group.bytes().all(|b| b.is_ascii_digit());
    let (first, rest) = whole.split_once(separator)?;
    let grouped = matches!(first.len(), 1..=3)
        && digits(first)
        && !first.starts_with('0')
        && rest
            .split(separator)
            .all(|group| group.len() == 3 && digits(group));
    grouped.then(|| whole.replace(separator, ""))
}

/// `text` with a point for its first comma, where that comma stands between
/// two digits and doesn't group them. The caller checks that this reads as a
/// number where it was typed before it offers it.
pub fn pointed(text: &str) -> Option<String> {
    let text = text.trim();
    let (before, after) = text.split_once(',')?;
    let between = before.ends_with(|c: char| c.is_ascii_digit())
        && after.starts_with(|c: char| c.is_ascii_digit());
    (between && ungrouped(text).is_none()).then(|| format!("{before}.{after}"))
}

const WRITE_WITH_POINT: &str = "Write it with a point: ";

/// What a number typed with a decimal comma says, with the person's own
/// digits as [`pointed`] gives them.
pub fn write_with_point(pointed: &str) -> String {
    format!("{WRITE_WITH_POINT}{pointed}")
}

/// Whether `words` are those of [`write_with_point`].
pub fn asks_for_point(words: &str) -> bool {
    words.starts_with(WRITE_WITH_POINT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commas_that_group_threes_are_taken_out() {
        for (text, plain) in [
            ("500", "500"),
            ("0.35", "0.35"),
            ("500,000", "500000"),
            ("-1,000", "-1000"),
            ("1,234,567.8", "1234567.8"),
            ("1,500 ms", "1500 ms"),
        ] {
            assert_eq!(ungrouped(text).as_deref(), Some(plain), "{text}");
        }
        for text in [
            "0,35", "0,350", "2,5", "12,50", "1,5 h", "1234,567", "1,0000", "1,000,00", "1.000,5",
            "5,", ",5", ",", "1 000,5",
        ] {
            assert_eq!(ungrouped(text), None, "{text}");
        }
    }

    #[test]
    fn a_decimal_comma_becomes_a_point_with_the_same_digits() {
        for (text, with_point) in [
            ("0,35", "0.35"),
            ("0,350", "0.350"),
            (" 12,50 ", "12.50"),
            ("1,5 h", "1.5 h"),
            ("$1 000,5", "$1 000.5"),
        ] {
            assert_eq!(pointed(text).as_deref(), Some(with_point), "{text}");
        }
        for text in ["1,234", "0.35", "5,", ",5", "a,b"] {
            assert_eq!(pointed(text), None, "{text}");
        }
        assert!(asks_for_point(&write_with_point("0.35")));
        assert_eq!(write_with_point("0.35"), "Write it with a point: 0.35");
    }
}
