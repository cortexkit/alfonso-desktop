//! Display copies for confirmations. Keys, file operations and signatures
//! always use the original strings, never these labels.

use std::fmt::Write;

pub fn control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Whether `c` draws as itself: neither a control character, an invisible
/// one, nor one that reorders the text around it.
pub(crate) fn shows(c: char) -> bool {
    !control(c)
        && !matches!(c, '\u{00ad}' | '\u{034f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200d}' | '\u{2060}'..='\u{2065}'
            | '\u{206a}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// Distinguish a real control character from the literal text of its code.
/// Ordinary backslashes (in particular Windows paths) stay single.
pub fn confirmation(value: &str) -> String {
    render(value, false)
}

fn render(value: &str, folder: bool) -> String {
    let mut result = String::with_capacity(value.len());
    let mut slashes = 0;
    for (offset, c) in value.char_indices() {
        if c == '\\' {
            slashes += 1;
            result.push(c);
            continue;
        }
        let code = control(c) || (folder && c == '␠');
        if slashes > 0 && (code || value[offset..].starts_with("u{")) {
            result.extend(std::iter::repeat_n('\\', slashes));
        }
        slashes = 0;
        if code {
            write!(result, "\\u{{{:04X}}}", c as u32).unwrap();
        } else {
            result.push(c);
        }
    }
    result
}

/// A folder may be on another operating system. Only a drive or network
/// path uses backslashes as separators; a Unix name can contain one.
pub fn folder(path: &str) -> String {
    let windows = path.starts_with(r"\\")
        || matches!(path.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    let escaped = render(path, true);
    let mut shown = String::with_capacity(escaped.len());
    for segment in escaped.split_inclusive(|c| c == '/' || (windows && c == '\\')) {
        let name = segment
            .strip_suffix(|c| c == '/' || (windows && c == '\\'))
            .unwrap_or(segment);
        let rest = name.trim_start_matches(' ');
        let inner = rest.trim_end_matches(' ');
        shown.extend(std::iter::repeat_n('␠', name.len() - rest.len()));
        shown.push_str(inner);
        shown.extend(std::iter::repeat_n('␠', rest.len() - inner.len()));
        shown.push_str(&segment[name.len()..]);
    }
    shown
}

/// Read each marked space aloud. Literal marks are already escaped.
pub fn spoken(shown: &str) -> String {
    shown.replace('␠', " space ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_codes_and_literals_are_distinct() {
        assert_eq!(
            confirmation("x\n\u{85}\u{2028}\u{2029}\u{202e}\u{2067}\u{61c}"),
            r"x\u{000A}\u{0085}\u{2028}\u{2029}\u{202E}\u{2067}\u{061C}"
        );
        assert_eq!(confirmation(r"\u{202E}"), r"\\u{202E}");
        assert_eq!(confirmation("\\\u{202e}"), r"\\\u{202E}");
        assert_eq!(confirmation(r"C:\Users\Ada"), r"C:\Users\Ada");
    }

    #[test]
    fn only_component_edge_spaces_are_marked() {
        assert_eq!(folder("/  a b/   /c  /"), "/␠␠a b/␠␠␠/c␠␠/");
        assert_eq!(folder("/fixture/project "), "/fixture/project␠");
        assert_eq!(folder("/fixture/project␠"), r"/fixture/project\u{2420}");
        assert_eq!(
            folder(r"/fixture/project\u{2420}"),
            r"/fixture/project\\u{2420}"
        );
        assert_eq!(
            folder(r"D:\New files\ folder \test"),
            r"D:\New files\␠folder␠\test"
        );
        assert_eq!(folder(r"/a\ b/c"), r"/a\ b/c");
        assert_eq!(spoken(&folder(" A  ")).matches("space").count(), 3);
    }
}
