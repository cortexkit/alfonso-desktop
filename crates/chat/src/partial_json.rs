//! The members of a JSON object that a model is still writing.
//!
//! While a tool call streams, its input is a prefix of a JSON object: a
//! string still open, a key with no value yet, a trailing comma. A chat line
//! can name a call's file or pattern as soon as that member is written, so
//! this reads what the prefix already says. A member whose string is still
//! being written is kept with what it holds so far; a key with no value yet
//! is left out.

use serde_json::{Map, Value};

/// How many cuts back from the end are tried before giving up: each cut
/// drops the last member, which is enough for the dangling forms a prefix
/// can end in.
const CUTS: usize = 8;

/// The object `prefix` begins, as far as it is written. `None` when the text
/// doesn't begin an object.
pub fn partial_object(prefix: &str) -> Option<Map<String, Value>> {
    if let Ok(Value::Object(map)) = serde_json::from_str(prefix) {
        return Some(map);
    }
    if !prefix.trim_start().starts_with('{') {
        return None;
    }
    let scan = Scan::of(prefix);
    let mut tries = vec![closed(prefix, &scan)];
    tries.extend(scan.commas.iter().rev().take(CUTS).map(|&at| {
        let head = &prefix[..at];
        closed(head, &Scan::of(head))
    }));
    tries
        .into_iter()
        .find_map(|text| match serde_json::from_str(&text) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        })
}

/// Where a prefix stands at its end: the containers still open, whether a
/// string is open, and the commas between members, outside strings.
struct Scan {
    open: Vec<char>,
    in_string: bool,
    escaped: bool,
    commas: Vec<usize>,
}

impl Scan {
    fn of(text: &str) -> Self {
        let mut scan = Self {
            open: Vec::new(),
            in_string: false,
            escaped: false,
            commas: Vec::new(),
        };
        for (at, c) in text.char_indices() {
            if scan.in_string {
                match (scan.escaped, c) {
                    (true, _) => scan.escaped = false,
                    (false, '\\') => scan.escaped = true,
                    (false, '"') => scan.in_string = false,
                    _ => {}
                }
                continue;
            }
            match c {
                '"' => scan.in_string = true,
                '{' | '[' => scan.open.push(c),
                '}' | ']' => {
                    scan.open.pop();
                }
                ',' => scan.commas.push(at),
                _ => {}
            }
        }
        scan
    }
}

/// `head` with its open string and containers closed.
fn closed(head: &str, scan: &Scan) -> String {
    let mut text = head.to_owned();
    if scan.in_string {
        // A lone backslash would escape the closing quote.
        if scan.escaped {
            text.pop();
        }
        text.push('"');
    }
    for open in scan.open.iter().rev() {
        text.push(if *open == '{' { '}' } else { ']' });
    }
    text
}

#[cfg(test)]
mod tests {
    use super::partial_object;
    use serde_json::json;

    fn read(prefix: &str) -> serde_json::Value {
        serde_json::Value::Object(partial_object(prefix).expect("an object"))
    }

    #[test]
    fn a_whole_object_reads_as_it_is() {
        assert_eq!(
            read(r#"{"command":"ls","description":"List"}"#),
            json!({"command":"ls","description":"List"})
        );
    }

    #[test]
    fn a_string_still_being_written_keeps_what_it_holds() {
        assert_eq!(read(r#"{"filePath":"src/ma"#), json!({"filePath":"src/ma"}));
        assert_eq!(
            read(r#"{"command":"echo \"hi"#),
            json!({"command":"echo \"hi"})
        );
        assert_eq!(read(r#"{"command":"a\"#), json!({"command":"a"}));
    }

    #[test]
    fn a_key_with_no_value_yet_is_left_out() {
        assert_eq!(
            read(r#"{"command":"cargo test","descr"#),
            json!({"command":"cargo test"})
        );
        assert_eq!(
            read(r#"{"command":"cargo test","description":"#),
            json!({"command":"cargo test"})
        );
        assert_eq!(
            read(r#"{"command":"cargo test","#),
            json!({"command":"cargo test"})
        );
        assert_eq!(read(r#"{"pattern":"x","limit":tr"#), json!({"pattern":"x"}));
    }

    #[test]
    fn nested_values_close_with_their_containers() {
        assert_eq!(
            read(r#"{"path":"a.rs","edits":[{"oldString":"x","newString":"y"},{"old"#),
            json!({"path":"a.rs","edits":[{"oldString":"x","newString":"y"}]})
        );
    }

    #[test]
    fn text_that_begins_no_object_reads_as_nothing() {
        assert!(partial_object("").is_none());
        assert!(partial_object("[1,2").is_none());
        assert_eq!(read("{"), json!({}));
    }
}
