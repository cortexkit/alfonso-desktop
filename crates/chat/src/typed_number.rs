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

/// `text`, which one edit made of the grouped number `before` that its box had
/// written, without the commas between the groups. Those are the box's own: a
/// digit typed after "2,000" makes "2,0000" and means 20000. None where the
/// edit brought a comma, which is the person's to mean something by, or where
/// what is left begins with a 0 before other digits, as "0,350" would.
pub fn without_box_commas(before: &str, text: &str) -> Option<String> {
    if !text.contains(',') || !before.contains(',') || ungrouped(before).is_none() {
        return None;
    }
    let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
        a.take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum()
    };
    let start = same(&mut before.chars().zip(text.chars()));
    let end = same(
        &mut before[start..]
            .chars()
            .rev()
            .zip(text[start..].chars().rev()),
    );
    if text[start..text.len() - end].contains(',') {
        return None;
    }
    let plain = text.replace(',', "");
    let digits = plain.trim_start_matches(|c: char| !c.is_ascii_digit());
    let led_by_zero =
        digits.starts_with('0') && digits[1..].starts_with(|c: char| c.is_ascii_digit());
    (!led_by_zero).then_some(plain)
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
    fn the_commas_a_box_wrote_dont_stand_in_the_way_of_the_next_key() {
        for (before, text, plain) in [
            ("2,000", "2,0000", Some("20000")),
            ("20,000", "20,00", Some("2000")),
            ("20,000", "0,000", None),
            ("15,000", "25,000", Some("25000")),
            ("15,000", "1,000", Some("1000")),
            ("1,234,567", "1,24,567", Some("124567")),
            ("15,000 ms", "15,0000 ms", Some("150000 ms")),
            ("-2,000", "-2,0000", Some("-20000")),
            ("2,000", "2,000.5", Some("2000.5")),
            // The person's own commas.
            ("15,000", "0,35", None),
            ("15,000", "15,,000", None),
            ("2,350", "0,350", None),
            ("200", "2,00", None),
            ("2,00", "2,000", None),
            ("2,0", "2,00", None),
            // No comma to take out.
            ("2,000", "2", None),
        ] {
            assert_eq!(
                without_box_commas(before, text).as_deref(),
                plain,
                "{before:?} became {text:?}"
            );
        }
    }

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
