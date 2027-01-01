//! Instructions for the command line aren't actions the app offers.

fn word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn has_command(value: &str) -> bool {
    value.match_indices(['c', 'C']).any(|(at, _)| {
        value[at..]
            .get(..2)
            .is_some_and(|ck| ck.eq_ignore_ascii_case("ck"))
            && !value[..at].ends_with(word)
            && value[at + 2..]
                .trim_start_matches(['`', '"', '\'', '’', '”'])
                .strip_prefix(char::is_whitespace)
                .is_some_and(|rest| rest.trim_start().trim_start_matches('-').starts_with(word))
    })
}

fn apostrophes(value: &str) -> String {
    value
        .char_indices()
        .map(|(at, ch)| {
            if ch == '\'' && value[..at].ends_with(word) && value[at + 1..].starts_with(word) {
                '’'
            } else {
                ch
            }
        })
        .collect()
}

fn sentence_end(ch: char, rest: &str) -> bool {
    ch == '\n'
        || (matches!(ch, '.' | '!' | '?')
            && (rest.is_empty() || rest.starts_with(char::is_whitespace)))
}

/// A delimiter inside a quoted argument belongs to the command rather than
/// to the prose around it. Apostrophes inside words aren't quotes.
fn unquoted(value: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut quote = None;
    value.char_indices().filter(move |&(at, ch)| {
        if ch == '\'' && value[..at].ends_with(word) && value[at + 1..].starts_with(word) {
            return quote.is_none();
        }
        if let Some(end) = quote {
            if ch == end {
                quote = None;
            }
            return false;
        }
        let end = match ch {
            '`' | '"' | '\'' => Some(ch),
            '“' => Some('”'),
            '‘' => Some('’'),
            _ => None,
        };
        quote = end.filter(|end| value[at + ch.len_utf8()..].contains(*end));
        quote.is_none()
    })
}

/// Keeps the descriptive clauses of CortexKit's update text, not the ones
/// that ask someone to use the command line.
pub fn without_command(value: &str) -> String {
    if !has_command(value) {
        return apostrophes(value);
    }
    let mut result = String::new();
    let mut start = 0;
    for (at, ch) in unquoted(value) {
        let next = at + ch.len_utf8();
        if sentence_end(ch, &value[next..]) {
            append(&mut result, &value[start..next]);
            start = next;
        }
    }
    append(&mut result, &value[start..]);
    apostrophes(result.trim())
}

fn append(result: &mut String, sentence: &str) {
    let sentence = sentence.trim();
    if sentence.is_empty() {
        return;
    }
    let mut kept = String::new();
    if has_command(sentence) {
        let mut start = 0;
        for (at, ch) in unquoted(sentence) {
            if matches!(ch, ';' | ',' | ':') {
                clause(&mut kept, &sentence[start..at], ch);
                start = at + 1;
            }
        }
        clause(&mut kept, &sentence[start..], ' ');
        let kept_before_punctuation = kept.trim_end_matches([' ', ',', ';', ':']);
        if kept_before_punctuation.is_empty() {
            return;
        }
        let mut chars = kept_before_punctuation.chars();
        let first = chars.next().expect("the sentence has words");
        kept = first.to_uppercase().collect::<String>() + chars.as_str();
        if !kept.ends_with(['.', '?', '!']) {
            kept.push('.');
        }
    } else {
        kept.push_str(sentence);
    }
    if !result.is_empty() {
        result.push(' ');
    }
    result.push_str(&kept);
}

fn clause(kept: &mut String, value: &str, delimiter: char) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    let lower = value.to_ascii_lowercase();
    let tail = lower.trim_end_matches(['.', '?', '!']);
    let fragment = matches!(tail, "too" | "instead")
        || kept.is_empty()
            && (lower.starts_with("then ") || (delimiter == ',' && lower.starts_with("to ")));
    let preface = [" and run ", " or run ", " then run "]
        .into_iter()
        .filter_map(|join| lower.find(join))
        .find(|at| has_command(&value[*at..]));
    let value = preface.map_or(value, |at| &value[..at]);
    if !fragment && !has_command(value) {
        if !kept.is_empty() {
            kept.push(' ');
        }
        kept.push_str(value);
        kept.push(delimiter);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn served_update_sentences_leave_out_terminal_instructions() {
        for (said, expected) in [
            (
                "The extension for your own Chrome couldn't be checked or was changed by hand; run ck setup cerebellum.",
                "The extension for your own Chrome couldn’t be checked or was changed by hand.",
            ),
            ("Run ck upgrade to finish.", ""),
            ("Run `ck upgrade` to finish.", ""),
            ("Run ‘ck setup cerebellum’!", ""),
            (
                "Use \"ck --json upgrade\"; the update is waiting.",
                "The update is waiting.",
            ),
            (
                "Run `ck setup --name \"data, local\"`; nothing was changed.",
                "Nothing was changed.",
            ),
            (
                "CortexKit couldn't verify the update and run ck upgrade.",
                "CortexKit couldn’t verify the update.",
            ),
            (
                " Check  CortexKit; ck-auth is ready.  ",
                " Check  CortexKit; ck-auth is ready.  ",
            ),
            (
                "CortexKit can't check right now.",
                "CortexKit can’t check right now.",
            ),
            (
                "Version 1.1.0 is ready. To get a newer one, run ck upgrade.",
                "Version 1.1.0 is ready.",
            ),
            ("Run ck setup to repair CortexKit, then try again.", ""),
        ] {
            assert_eq!(without_command(said), expected, "{said}");
        }
    }

    #[test]
    fn served_update_fixture_words_keep_only_what_the_app_can_show() {
        let read = |fixture: &str| serde_json::from_str::<serde_json::Value>(fixture).unwrap();
        let plan = read(fixture!(
            "ck-upgrade-run-v1/review-recovery-needed-unknown-plan.json"
        ));
        assert_eq!(
            without_command(plan["error"]["sentence"].as_str().unwrap()),
            "The last update was cut off before it was finished."
        );
        let prompt = read(fixture!(
            "server-describe-operator-prompt-v1/setup-required-old-rule.json"
        ));
        assert_eq!(
            without_command(prompt["operator_prompt"]["message"].as_str().unwrap()),
            "CortexKit can ask whether it’s you only at this computer’s own screen. It needs your administrator password once."
        );
        let repair = read(fixture!("ck-app-open-after-setup-v1/download_changed.json"));
        assert_eq!(
            without_command(repair["sentence"].as_str().unwrap()),
            "The download that setup kept to check Alfonso was changed. Nothing was changed."
        );
    }
}
