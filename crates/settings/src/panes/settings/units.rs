//! A number setting the module keeps in a unit: a time in milliseconds,
//! seconds, minutes, hours or days, a size in bytes, KiB, MiB or GiB, or a
//! share in percent ([`Unit`]). Its box shows the value in the largest
//! unit that writes it as a whole number ("10 min" for 600000 ms), and
//! reads back a number with any unit of the same family, or a bare number
//! in the unit the module keeps. What is saved is always in that unit.

use serde_json::Value;

use super::rows::number_text;
use crate::wire::settings::{Field, Unit};

/// Between a number and its unit, so the two never part at a line's end.
const SPACE: char = '\u{a0}';

const TIMES: [Unit; 5] = [
    Unit::Days,
    Unit::Hours,
    Unit::Minutes,
    Unit::Seconds,
    Unit::Milliseconds,
];
const SIZES: [Unit; 4] = [
    Unit::Gibibytes,
    Unit::Mebibytes,
    Unit::Kibibytes,
    Unit::Bytes,
];
const SHARES: [Unit; 1] = [Unit::Percent];

/// The units a value of `unit`'s family can be shown in, largest first.
fn family(unit: Unit) -> &'static [Unit] {
    match unit {
        Unit::Milliseconds | Unit::Seconds | Unit::Minutes | Unit::Hours | Unit::Days => &TIMES,
        Unit::Bytes | Unit::Kibibytes | Unit::Mebibytes | Unit::Gibibytes => &SIZES,
        Unit::Percent => &SHARES,
    }
}

/// How many of the family's smallest unit one `unit` holds: sizes count
/// in 1024s, as the KiB, MiB and GiB the box writes do.
fn factor(unit: Unit) -> i128 {
    match unit {
        Unit::Milliseconds | Unit::Bytes | Unit::Percent => 1,
        Unit::Seconds => 1_000,
        Unit::Minutes => 60_000,
        Unit::Hours => 3_600_000,
        Unit::Days => 86_400_000,
        Unit::Kibibytes => 1 << 10,
        Unit::Mebibytes => 1 << 20,
        Unit::Gibibytes => 1 << 30,
    }
}

/// The unit as the box writes it after a number.
pub fn symbol(unit: Unit) -> &'static str {
    match unit {
        Unit::Milliseconds => "ms",
        Unit::Seconds => "s",
        Unit::Minutes => "min",
        Unit::Hours => "h",
        Unit::Days => "d",
        Unit::Bytes => "B",
        Unit::Kibibytes => "KiB",
        Unit::Mebibytes => "MiB",
        Unit::Gibibytes => "GiB",
        Unit::Percent => "%",
    }
}

/// The unit in "Use a whole number of …".
fn plural(unit: Unit) -> &'static str {
    match unit {
        Unit::Milliseconds => "milliseconds",
        Unit::Seconds => "seconds",
        Unit::Minutes => "minutes",
        Unit::Hours => "hours",
        Unit::Days => "days",
        Unit::Bytes => "bytes",
        Unit::Kibibytes => "KiB",
        Unit::Mebibytes => "MiB",
        Unit::Gibibytes => "GiB",
        Unit::Percent => "percent",
    }
}

/// The unit a word the person typed names, where it is one of `declared`'s
/// family. Case doesn't matter, "sec" is seconds, and KB, MB and GB are
/// the 1024 multiples the box writes as KiB, MiB and GiB.
fn named(declared: Unit, word: &str) -> Option<Unit> {
    let unit = match word.to_ascii_lowercase().as_str() {
        "ms" => Unit::Milliseconds,
        "s" | "sec" => Unit::Seconds,
        "min" => Unit::Minutes,
        "h" => Unit::Hours,
        "d" => Unit::Days,
        "b" => Unit::Bytes,
        "kib" | "kb" => Unit::Kibibytes,
        "mib" | "mb" => Unit::Mebibytes,
        "gib" | "gb" => Unit::Gibibytes,
        "%" => Unit::Percent,
        _ => return None,
    };
    family(declared).contains(&unit).then_some(unit)
}

/// Why a whole-number setting can't take what was typed: it comes to a
/// fraction of the unit the module keeps.
pub fn whole_reason(unit: Unit) -> String {
    format!("Use a whole number of {}.", plural(unit))
}

/// Why what was typed isn't a number with a unit the setting takes.
pub fn unreadable_reason(unit: Unit) -> &'static str {
    match family(unit)[0] {
        Unit::Days => "Use a number and a unit, such as 90\u{a0}s or 10\u{a0}min.",
        Unit::Gibibytes => "Use a number and a unit, such as 512\u{a0}KiB or 64\u{a0}MiB.",
        _ => "Use a number, such as 40\u{a0}%.",
    }
}

/// Whether `reason`, given for what was typed into `field`, says the words
/// aren't a value in its unit, rather than that the value breaks a bound.
pub fn misread(field: &Field, reason: &str) -> bool {
    field
        .unit
        .is_some_and(|unit| reason == unreadable_reason(unit) || reason == whole_reason(unit))
}

/// A number written in decimal, exactly: `mantissa` / 10^`scale`. Units
/// are converted with this rather than floating point, so "0.29 s" comes to
/// exactly 290 ms and "1.5 ms" is never rounded into a whole number.
struct Decimal {
    mantissa: i128,
    scale: u32,
}

impl Decimal {
    /// Digits with an optional sign and decimal point ("-1.25", ".5"). At
    /// most 27 digits, which keeps every conversion inside an i128.
    fn parse(text: &str) -> Option<Self> {
        let (negative, unsigned) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        let digits = format!("{whole}{fraction}");
        if digits.is_empty() || digits.len() > 27 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mantissa: i128 = digits.parse().ok()?;
        Some(Self {
            mantissa: if negative { -mantissa } else { mantissa },
            scale: u32::try_from(fraction.len()).ok()?,
        })
    }

    /// This many `from`, written in `to`, as a fraction: numerator and
    /// denominator.
    fn convert(&self, from: Unit, to: Unit) -> Option<(i128, i128)> {
        Some((
            self.mantissa.checked_mul(factor(from))?,
            10_i128.checked_pow(self.scale)?.checked_mul(factor(to))?,
        ))
    }
}

/// A whole number with its digits grouped as the app's other numbers.
fn grouped(n: i128) -> String {
    i64::try_from(n).map_or_else(|_| n.to_string(), |n| number_text(&Value::from(n)))
}

/// `value`, kept in `unit`, as the box shows it: in the largest unit of its
/// family that writes it as a whole number ("10 min", "1,500 ms",
/// "64 MiB"), a share as "40 %". A value no unit writes whole, and zero,
/// stay in `unit` ("0.5 ms", "0 ms"). None for a value that isn't a number.
pub fn shown(unit: Unit, value: &Value) -> Option<String> {
    if !value.is_number() {
        return None;
    }
    let as_kept = || format!("{}{SPACE}{}", number_text(value), symbol(unit));
    let Some(decimal) = Decimal::parse(&value.to_string()) else {
        // A number written with an exponent, far past any setting's range.
        return Some(as_kept());
    };
    if decimal.mantissa == 0 {
        return Some(format!("0{SPACE}{}", symbol(unit)));
    }
    for &to in family(unit) {
        if let Some((numerator, denominator)) = decimal.convert(unit, to)
            && numerator % denominator == 0
        {
            return Some(format!(
                "{}{SPACE}{}",
                grouped(numerator / denominator),
                symbol(to)
            ));
        }
    }
    Some(as_kept())
}

/// A setting's value as its box writes it: in its unit where the module
/// keeps it in one, else None.
pub fn text(field: &Field, value: &Value) -> Option<String> {
    shown(field.unit?, value)
}

/// One of a setting's bounds as its words say it: in the setting's unit
/// where it has one ("Must be at most 1 d."), else as a grouped number.
pub fn bound(field: &Field, bound: f64) -> String {
    let value = Value::from(bound);
    text(field, &value).unwrap_or_else(|| number_text(&value))
}

/// A bound worth showing in help. The safe integer limits describe what JSON
/// numbers can reliably carry, not what the setting is for.
pub(super) fn help_bound(bound: f64, lower: bool) -> bool {
    const SAFE_INTEGER: f64 = 9_007_199_254_740_991.;
    if lower {
        bound > -SAFE_INTEGER
    } else {
        bound < SAFE_INTEGER
    }
}

/// What the person typed into a setting kept in `unit`, as the value saved:
/// a number and a unit of the same family ("90 s", "1.5 h", "64 MB"), or a
/// bare number, which is in `unit` itself. A whole-number setting
/// (`integer`) takes only what comes to a whole number of `unit`. `typed`
/// has its digit groups taken out already.
pub fn read(unit: Unit, integer: bool, typed: &str) -> Result<Value, String> {
    let typed = typed.trim();
    let split = typed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(typed.len());
    let (number, word) = (typed[..split].trim(), typed[split..].trim());
    let unreadable = || unreadable_reason(unit).to_owned();
    let from = if word.is_empty() {
        unit
    } else {
        named(unit, word).ok_or_else(unreadable)?
    };
    let (numerator, denominator) = Decimal::parse(number)
        .and_then(|decimal| decimal.convert(from, unit))
        .ok_or_else(unreadable)?;
    if integer {
        if numerator % denominator != 0 {
            return Err(whole_reason(unit));
        }
        return i64::try_from(numerator / denominator)
            .map(Value::from)
            .map_err(|_| unreadable());
    }
    // Both sides are exact below 2^53, which any setting's range is, so
    // the division is the only rounding.
    let quotient = numerator as f64 / denominator as f64;
    serde_json::Number::from_f64(quotient)
        .map(Value::Number)
        .ok_or_else(unreadable)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::panes::settings::editing::sheet_view::number_help;
    use crate::panes::settings::rows;

    fn shows(unit: Unit, value: Value) -> String {
        shown(unit, &value).unwrap().replace(SPACE, " ")
    }

    /// A setting shows its value, and its bounds, in its unit; one whose
    /// unit this app doesn't know shows its plain number, as before.
    #[test]
    fn settings_units_show_a_settings_value_and_bounds_in_its_unit() {
        let schema = super::super::validation::test_data::schema(json!({
            "idle": {"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"ms",
                "minimum": 1, "maximum": 86_400_000},
            "cache": {"type":"integer", "x-ck-kind":"bytes", "maximum": 1_073_741_824},
            "share": {"type":"number", "x-ck-kind":"percent", "minimum": 0, "maximum": 100},
            "odd": {"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"fortnights",
                "maximum": 600_000}
        }));
        let field = |pointer: &str| {
            schema
                .fields
                .iter()
                .find(|field| field.pointer == pointer)
                .unwrap()
        };
        let text = |pointer: &str, value: Value| {
            rows::field_text(field(pointer), &value).replace(SPACE, " ")
        };
        assert_eq!(text("/idle", json!(600_000)), "10 min");
        assert_eq!(text("/cache", json!(67_108_864)), "64 MiB");
        assert_eq!(text("/share", json!(40)), "40 %");
        assert_eq!(text("/odd", json!(600_000)), "600,000");
        assert_eq!(
            rows::spoken_value(field("/idle"), Some(&json!(5_000))).replace(SPACE, " "),
            "5 s"
        );
        let help = |pointer: &str| number_help(field(pointer)).unwrap().replace(SPACE, " ");
        assert_eq!(help("/idle"), "Must be at least 1 ms. Must be at most 1 d.");
        assert_eq!(help("/cache"), "Must be at most 1 GiB.");
        assert_eq!(
            help("/share"),
            "Must be at least 0 %. Must be at most 100 %."
        );
        assert_eq!(help("/odd"), "Must be at most 600,000.");
        assert!(misread(field("/idle"), &whole_reason(Unit::Milliseconds)));
        assert!(!misread(field("/idle"), "Must be at most 1\u{a0}d."));
        assert!(!misread(field("/odd"), &whole_reason(Unit::Milliseconds)));
    }

    #[test]
    fn settings_units_show_the_largest_unit_that_writes_a_whole_number() {
        assert_eq!(shows(Unit::Milliseconds, json!(600_000)), "10 min");
        assert_eq!(shows(Unit::Milliseconds, json!(5_000)), "5 s");
        assert_eq!(shows(Unit::Milliseconds, json!(10_000)), "10 s");
        assert_eq!(shows(Unit::Milliseconds, json!(1_500)), "1,500 ms");
        assert_eq!(shows(Unit::Milliseconds, json!(86_400_000)), "1 d");
        assert_eq!(shows(Unit::Milliseconds, json!(1)), "1 ms");
        assert_eq!(shows(Unit::Seconds, json!(90)), "90 s");
        assert_eq!(shows(Unit::Seconds, json!(7_200)), "2 h");
        assert_eq!(shows(Unit::Minutes, json!(1.5)), "90 s");
        assert_eq!(shows(Unit::Hours, json!(48)), "2 d");
        assert_eq!(shows(Unit::Days, json!(400)), "400 d");
        assert_eq!(shows(Unit::Seconds, json!(-30)), "-30 s");
        assert_eq!(shows(Unit::Bytes, json!(67_108_864)), "64 MiB");
        assert_eq!(shows(Unit::Bytes, json!(1_000)), "1,000 B");
        assert_eq!(shows(Unit::Bytes, json!(1_024)), "1 KiB");
        assert_eq!(shows(Unit::Kibibytes, json!(2_097_152)), "2 GiB");
        assert_eq!(shows(Unit::Mebibytes, json!(0.5)), "512 KiB");
        assert_eq!(shows(Unit::Percent, json!(40)), "40 %");
        assert_eq!(shows(Unit::Percent, json!(12.5)), "12.5 %");
        // A unit's space never breaks between the number and its unit.
        assert_eq!(
            shown(Unit::Milliseconds, &json!(600_000)).as_deref(),
            Some("10\u{a0}min")
        );
    }

    /// Zero, and a value no unit writes whole, stay in the unit kept;
    /// something that isn't a number isn't shown in a unit at all.
    #[test]
    fn settings_units_keep_zero_and_fractions_in_the_unit_kept() {
        assert_eq!(shows(Unit::Milliseconds, json!(0)), "0 ms");
        assert_eq!(shows(Unit::Gibibytes, json!(0.0)), "0 GiB");
        assert_eq!(shows(Unit::Milliseconds, json!(0.5)), "0.5 ms");
        assert_eq!(shows(Unit::Bytes, json!(1.5)), "1.5 B");
        assert_eq!(shows(Unit::Seconds, json!(1e21)), "1e+21 s");
        assert_eq!(shown(Unit::Seconds, &json!("90")), None);
        assert_eq!(shown(Unit::Seconds, &Value::Null), None);
    }

    #[test]
    fn settings_units_read_a_number_with_any_unit_of_its_family() {
        let ms = |typed: &str| read(Unit::Milliseconds, true, typed);
        assert_eq!(ms("90 s"), Ok(json!(90_000)));
        assert_eq!(ms("90s"), Ok(json!(90_000)));
        assert_eq!(ms("90 sec"), Ok(json!(90_000)));
        assert_eq!(ms("10 min"), Ok(json!(600_000)));
        assert_eq!(ms("10\u{a0}min"), Ok(json!(600_000)), "as the box shows it");
        assert_eq!(ms("2 H"), Ok(json!(7_200_000)));
        assert_eq!(ms("1 d"), Ok(json!(86_400_000)));
        assert_eq!(ms("1500 ms"), Ok(json!(1_500)));
        assert_eq!(ms("1500 MS"), Ok(json!(1_500)));
        assert_eq!(ms("1.5 s"), Ok(json!(1_500)));
        assert_eq!(ms("0.29 s"), Ok(json!(290)), "no floating point drift");
        assert_eq!(ms(" 5000 "), Ok(json!(5_000)), "a bare number is in ms");
        assert_eq!(ms("-1 s"), Ok(json!(-1_000)));
        assert_eq!(read(Unit::Seconds, true, "2 h"), Ok(json!(7_200)));

        let bytes = |typed: &str| read(Unit::Bytes, true, typed);
        assert_eq!(bytes("64 MiB"), Ok(json!(67_108_864)));
        assert_eq!(bytes("64 MB"), Ok(json!(67_108_864)), "MB is 1024 based");
        assert_eq!(bytes("64mib"), Ok(json!(67_108_864)));
        assert_eq!(bytes("1 KB"), Ok(json!(1_024)));
        assert_eq!(bytes("1 kib"), Ok(json!(1_024)));
        assert_eq!(bytes("2 GB"), Ok(json!(2_147_483_648_i64)));
        assert_eq!(bytes("1000 B"), Ok(json!(1_000)));
        assert_eq!(bytes("1000"), Ok(json!(1_000)));
        assert_eq!(read(Unit::Mebibytes, true, "1 GiB"), Ok(json!(1_024)));

        assert_eq!(read(Unit::Percent, true, "40 %"), Ok(json!(40)));
        assert_eq!(read(Unit::Percent, true, "40%"), Ok(json!(40)));
        assert_eq!(read(Unit::Percent, true, "40"), Ok(json!(40)));
    }

    /// A number setting takes a fraction of its unit; its value is always in
    /// the unit the module keeps.
    #[test]
    fn settings_units_convert_into_the_unit_kept_for_a_number_setting() {
        assert_eq!(read(Unit::Seconds, false, "1500 ms"), Ok(json!(1.5)));
        assert_eq!(read(Unit::Minutes, false, "90 s"), Ok(json!(1.5)));
        assert_eq!(read(Unit::Milliseconds, false, "1.5"), Ok(json!(1.5)));
        assert_eq!(read(Unit::Percent, false, "12.5 %"), Ok(json!(12.5)));
        assert_eq!(read(Unit::Mebibytes, false, "512 KiB"), Ok(json!(0.5)));
        assert_eq!(read(Unit::Seconds, false, "2 min"), Ok(json!(120.0)));
    }

    /// A whole-number setting refuses what comes to a fraction of its unit,
    /// saying which unit, rather than rounding it.
    #[test]
    fn settings_units_refuse_to_round_into_a_whole_number() {
        let reason = Err("Use a whole number of milliseconds.".to_owned());
        assert_eq!(read(Unit::Milliseconds, true, "1.5 ms"), reason);
        assert_eq!(read(Unit::Milliseconds, true, "1.5"), reason);
        assert_eq!(read(Unit::Milliseconds, true, "0.0015 s"), reason);
        assert_eq!(
            read(Unit::Seconds, true, "1500 ms"),
            Err("Use a whole number of seconds.".into())
        );
        assert_eq!(
            read(Unit::Kibibytes, true, "1000 B"),
            Err("Use a whole number of KiB.".into())
        );
        assert_eq!(
            read(Unit::Percent, true, "12.5 %"),
            Err("Use a whole number of percent.".into())
        );
        // Whole after all: the fraction is of a larger unit.
        assert_eq!(read(Unit::Milliseconds, true, "1.500 s"), Ok(json!(1_500)));
    }

    /// Words that aren't a number, a unit of another family or one this app
    /// doesn't know are refused with the form the setting takes.
    #[test]
    fn settings_units_refuse_words_that_are_not_a_number_in_a_unit_they_take() {
        let time = Err(unreadable_reason(Unit::Milliseconds).to_owned());
        for typed in [
            "", "s", "ten s", "10 weeks", "10 m", "10 MiB", "10 %", "1e3", "1..5 s", "--1",
        ] {
            assert_eq!(read(Unit::Milliseconds, true, typed), time, "{typed:?}");
        }
        let size = Err(unreadable_reason(Unit::Bytes).to_owned());
        for typed in ["10 ms", "10 TB", "10 bytes", "MiB"] {
            assert_eq!(read(Unit::Bytes, true, typed), size, "{typed:?}");
        }
        assert_eq!(
            read(Unit::Percent, false, "40 s"),
            Err(unreadable_reason(Unit::Percent).to_owned())
        );
        assert_eq!(
            read(Unit::Milliseconds, true, "99999999999999999999 d"),
            time,
            "past what a whole-number setting holds"
        );
        assert_eq!(
            read(Unit::Milliseconds, true, &"9".repeat(28)),
            time,
            "more digits than any setting takes"
        );
    }
}
