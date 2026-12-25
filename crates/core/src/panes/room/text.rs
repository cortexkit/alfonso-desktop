//! Words, dates, and folded text on a room post.

use crate::clock::Zone;
use chrono::Datelike as _;

use crate::wire::rooms::{AnswerChannel, VerifiedWords};

/// Names joined the way a sentence lists them: "Alma", "Alma and Stella", "Alma,
/// Stella and Bruno", and past three, "Alma, Stella and 6 others".
pub fn names(names: &[String]) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for name in names {
        if !unique.contains(&name.as_str()) {
            unique.push(name);
        }
    }
    match unique.as_slice() {
        [] => "Someone".into(),
        [one] => (*one).into(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()),
    }
}

/// The sentence for a run of room events of one `kind`: `authors` caused
/// them, `targets` are who they acted on, and `reasons` their reasons.
pub fn system_line(
    kind: &str,
    authors: &[String],
    targets: &[String],
    reasons: &[String],
) -> String {
    let who = names(authors);
    match kind {
        "enter" | "joined" => format!("{who} joined"),
        // Prefrontal records a member the person removed as that member
        // leaving, for the reason `removed_by_operator`.
        "leave" if !reasons.is_empty() && reasons.iter().all(|r| r == "removed_by_operator") => {
            format!("You removed {who}")
        }
        "leave" => format!("{who} left"),
        "invite" if targets.is_empty() => format!("{who} invited members"),
        "invite" => format!("{who} invited {}", names(targets)),
        "stage_release" => format!("{who} gave up the floor"),
        "starting" => "The meeting is starting".into(),
        "meeting_started" => "The meeting started".into(),
        "adjourn" if authors.is_empty() => "The room was adjourned".into(),
        "adjourn" => format!("{who} adjourned the room"),
        "cancelled" | "canceled" => "The meeting was cancelled".into(),
        "seat_failed" => "A member couldn\u{2019}t join".into(),
        other => {
            let spaced = other.replace('_', " ");
            if authors.is_empty() {
                let mut chars = spaced.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            } else {
                format!("{who} \u{b7} {spaced}")
            }
        }
    }
}

/// The verb for a reaction, as in "Alma agreed".
pub fn reaction_verb(kind: &str) -> String {
    match kind {
        "ACK" => "acknowledged".into(),
        "ACK_AGREE" => "agreed".into(),
        "ACK_DISAGREE" => "disagreed".into(),
        "ACK_ABSTAIN" => "abstained".into(),
        other => other.to_lowercase().replace('_', " "),
    }
}

/// A day as the room names it: "Today", "Yesterday", the weekday within the
/// past week, and otherwise the date.
pub fn day(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(day), Some(today)) = (zone.at(ms), zone.at(now)) else {
        return String::new();
    };
    let days = (today.date_naive() - day.date_naive()).num_days();
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.format("%A").to_string(),
        _ if day.year() == today.year() => day.format("%a %-d %b").to_string(),
        _ => day.format("%-d %b %Y").to_string(),
    }
}

/* ------------------------------------------------------------ post text */

/// A citation's presentation, kept separate from the agent's Markdown.
#[derive(Clone, Debug, PartialEq)]
pub struct VerifiedQuote {
    pub caption: String,
    /// The full source question and timestamp, when there is one.
    pub tooltip: String,
    pub question: Option<String>,
    pub text: String,
    /// The full spoken description, including who quoted the words.
    pub label: String,
}

/// The words and provenance the room shows for a verified citation.
pub fn verified_quote(
    words: &VerifiedWords,
    person: Option<&str>,
    agent: &str,
    zone: Zone,
) -> VerifiedQuote {
    let (caption, tooltip, question, text) = match words {
        VerifiedWords::UserMessage { text, .. } => {
            let caption = person
                .filter(|name| !name.trim().is_empty())
                .map_or_else(|| "Your words".into(), |name| format!("{name}'s words"));
            (caption.clone(), caption, None, text.clone())
        }
        VerifiedWords::Ask {
            question,
            answer,
            answered_at,
            channel,
            ..
        } => {
            let device = verified_channel(*channel);
            let first_line = question.lines().next().unwrap_or("");
            let caption = format!("Your answer to: {first_line}{device}");
            let when = zone
                .at(*answered_at)
                .map(|time| time.format("%-d %b %Y at %H:%M:%S %Z").to_string())
                .unwrap_or_else(|| "—".into());
            (caption, format!("{question}\n{when}"), None, answer.clone())
        }
        VerifiedWords::AskClarification {
            question,
            text,
            clarified_at,
            channel,
            ..
        } => {
            let name = person
                .filter(|name| !name.trim().is_empty())
                .unwrap_or("You");
            let device = verified_channel(*channel);
            let caption = format!("{name} clarified{device}");
            let when = zone
                .at(*clarified_at)
                .map(|time| time.format("%-d %b %Y at %H:%M:%S %Z").to_string())
                .unwrap_or_else(|| "—".into());
            (
                caption,
                format!("{question}\n{when}"),
                Some(question.clone()),
                text.clone(),
            )
        }
    };
    let label = match &question {
        Some(question) => format!("{caption}, quoted by {agent}: {question}\n{text}"),
        None => format!("{caption}, quoted by {agent}: {text}"),
    };
    VerifiedQuote {
        caption,
        tooltip,
        question,
        text,
        label,
    }
}

fn verified_channel(channel: Option<AnswerChannel>) -> &'static str {
    match channel {
        Some(AnswerChannel::Phone) => " · on the phone",
        Some(AnswerChannel::DesktopApp) => " · on the desktop",
        Some(AnswerChannel::Apps) => " · in the apps",
        None => "",
    }
}

/// Copy the whole post without trimming or shortening the words
/// Prefrontal verified.
pub fn copied_post(text: &str, quotes: &[VerifiedQuote]) -> String {
    let mut copy = text.to_string();
    for quote in quotes {
        copy.push_str("\n\n");
        copy.push_str(&quote.caption);
        copy.push('\n');
        if let Some(question) = &quote.question {
            copy.push_str(question);
            copy.push('\n');
        }
        copy.push_str(
            &quote
                .text
                .split('\n')
                .map(|line| format!("> {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    copy
}

/// A post's text without its author's name in front: agents start their
/// posts with "NAME → ", which the room already shows above the post. Only
/// an exact match of one of `authors` is removed.
pub fn body_text<'a>(text: &'a str, authors: &[String]) -> &'a str {
    for name in authors.iter().filter(|name| !name.is_empty()) {
        for arrow in [" \u{2192} ", " -> "] {
            if let Some(rest) = text
                .strip_prefix(name.as_str())
                .and_then(|rest| rest.strip_prefix(arrow))
            {
                return rest;
            }
        }
    }
    text
}

/// The first line of a post for the quote above a reply: its first line of
/// text, without bold and code marks or a leading heading, quote or list
/// mark, and at most 90 characters.
pub fn excerpt(text: &str, authors: &[String]) -> String {
    const LIMIT: usize = 90;
    let line = body_text(text, authors)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("```"))
        .unwrap_or("");
    let mut plain = line.replace("**", "").replace("__", "").replace('`', "");
    while let Some(first) = plain.chars().next().filter(|c| "#>-*".contains(*c)) {
        plain = plain[first.len_utf8()..].trim_start().to_string();
    }
    if plain.chars().count() <= LIMIT {
        return plain;
    }
    let cut: String = plain.chars().take(LIMIT - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// How much of a long post shows before "Show more": about four short
/// paragraphs, as on the phone. A post drawn whole would push every other
/// post out of sight, and many room posts run past a thousand characters.
const FOLDED: usize = 520;
/// A post is folded only when the rest is worth a press: folding a post just
/// over the budget would hide a line or two behind a button.
const SLACK: usize = 160;

/// A post's text split at blank lines, except inside ``` fences, each block
/// with roughly how much space it takes in characters: a line that starts a
/// list item, a heading or a table row costs a little extra for the line it
/// starts, as the iOS app counts it.
fn blocks(text: &str) -> Vec<(String, usize)> {
    let mut blocks = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut code = false;
    let mut flush = |lines: &mut Vec<&str>| {
        if lines.is_empty() {
            return;
        }
        let size = lines
            .iter()
            .map(|line| {
                let start = line.trim_start();
                let item = start.starts_with("- ")
                    || start.starts_with("* ")
                    || start.starts_with("+ ")
                    || start.starts_with('#')
                    || start.split_once(". ").is_some_and(|(n, _)| {
                        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
                    });
                let extra = if start.starts_with('|') {
                    40
                } else if item {
                    20
                } else {
                    0
                };
                line.chars().count() + extra
            })
            .sum();
        blocks.push((lines.join("\n"), size));
        lines.clear();
    };
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
        }
        if !code && line.trim().is_empty() {
            flush(&mut lines);
        } else {
            lines.push(line);
        }
    }
    flush(&mut lines);
    blocks
}

/// The part of a long post that shows while it is folded, or `None` when the
/// post shows whole. The first block always shows, even when it alone runs
/// past the budget.
pub fn folded(text: &str) -> Option<String> {
    let blocks = blocks(text);
    if blocks.iter().map(|(_, size)| size).sum::<usize>() <= FOLDED + SLACK {
        return None;
    }
    let mut shown = Vec::new();
    let mut used = 0;
    for (block, size) in &blocks {
        if !shown.is_empty() && used + size > FOLDED {
            break;
        }
        shown.push(block.as_str());
        used += size;
    }
    (shown.len() < blocks.len()).then(|| shown.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_words_captions_keep_the_question_device_and_answer_time() {
        let mut words = VerifiedWords::Ask {
            ask_id: "ask".into(),
            question: "Ship the patch?\nOnly the reviewed changes.".into(),
            options: Vec::new(),
            answer: "**Yes**\n<scope>".into(),
            answered_at: 1_700_000_001_000,
            channel: None,
        };
        for (channel, suffix) in [
            (None, ""),
            (Some(AnswerChannel::Phone), " · on the phone"),
            (Some(AnswerChannel::DesktopApp), " · on the desktop"),
            (Some(AnswerChannel::Apps), " · in the apps"),
        ] {
            let VerifiedWords::Ask {
                channel: device, ..
            } = &mut words
            else {
                unreachable!()
            };
            *device = channel;
            let quote = verified_quote(&words, None, "Host", crate::clock::Zone::Local);
            assert_eq!(
                quote.caption,
                format!("Your answer to: Ship the patch?{suffix}")
            );
            assert!(
                quote
                    .tooltip
                    .starts_with("Ship the patch?\nOnly the reviewed changes.\n")
            );
            assert!(quote.tooltip.contains("2023 at "));
            let time = quote
                .tooltip
                .lines()
                .last()
                .unwrap()
                .split_once(" at ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap();
            assert_eq!(
                time.matches(':').count(),
                2,
                "the tooltip includes the time"
            );
            assert_eq!(quote.text, "**Yes**\n<scope>");
        }
    }

    #[test]
    fn verified_words_clarification_copy_and_label_keep_question_and_exact_words() {
        let question = "Which checks should run?\nOnly the reviewed changes.";
        let text = " **Which environment?**\n\n[not a link](https://example.org) <scope>\n";
        for (channel, suffix) in [
            (None, ""),
            (Some(AnswerChannel::Phone), " · on the phone"),
            (Some(AnswerChannel::DesktopApp), " · on the desktop"),
            (Some(AnswerChannel::Apps), " · in the apps"),
        ] {
            let words = VerifiedWords::AskClarification {
                ask_id: "ask".into(),
                question: question.into(),
                text: text.into(),
                clarified_at: 1_700_000_003_000,
                channel,
            };
            let quote = verified_quote(&words, Some("Ada"), "Host", crate::clock::Zone::Local);
            assert_eq!(quote.caption, format!("Ada clarified{suffix}"));
            assert_eq!(quote.question.as_deref(), Some(question));
            assert_eq!(quote.text, text);
            assert_eq!(
                quote.label,
                format!("Ada clarified{suffix}, quoted by Host: {question}\n{text}")
            );
            assert!(quote.tooltip.starts_with(&format!("{question}\n")));
            assert!(quote.tooltip.contains("2023 at "));
            assert_eq!(
                copied_post("Agent's post", std::slice::from_ref(&quote)),
                format!(
                    "Agent's post\n\nAda clarified{suffix}\n{question}\n>  **Which environment?**\n> \n> [not a link](https://example.org) <scope>\n> "
                )
            );
            assert!(!quote.label.contains("answer"));
            for person in [None, Some(""), Some("  ")] {
                assert_eq!(
                    verified_quote(&words, person, "Host", crate::clock::Zone::Local).caption,
                    format!("You clarified{suffix}")
                );
            }
        }
    }

    #[test]
    fn verified_words_copy_keeps_all_lines_and_the_persons_name() {
        let words = VerifiedWords::UserMessage {
            message_id: "message".into(),
            part_index: 0,
            text: " **literal**\n\n<scope>\n".into(),
        };
        let named = verified_quote(&words, Some("Ada"), "Host", crate::clock::Zone::Local);
        let unnamed = verified_quote(&words, None, "Host", crate::clock::Zone::Local);
        assert_eq!(named.caption, "Ada's words");
        assert_eq!(unnamed.caption, "Your words");
        assert_eq!(
            named.label,
            "Ada's words, quoted by Host:  **literal**\n\n<scope>\n"
        );
        assert_eq!(
            copied_post("Agent's **text**", &[named, unnamed]),
            "Agent's **text**\n\nAda's words\n>  **literal**\n> \n> <scope>\n> \n\nYour words\n>  **literal**\n> \n> <scope>\n> "
        );
        assert_eq!(copied_post("Ordinary post", &[]), "Ordinary post");
        let long = VerifiedWords::UserMessage {
            message_id: "long".into(),
            part_index: 0,
            text: "x".repeat(3_000),
        };
        assert!(
            copied_post(
                "Post",
                &[verified_quote(
                    &long,
                    None,
                    "Host",
                    crate::clock::Zone::Local
                )]
            )
            .ends_with(&"x".repeat(3_000))
        );
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_read_as_a_sentence() {
        assert_eq!(names(&[]), "Someone");
        assert_eq!(names(&strings(&["Alma", "Alma"])), "Alma");
        assert_eq!(names(&strings(&["Alma", "Stella"])), "Alma and Stella");
        assert_eq!(
            names(&strings(&["Alma", "Stella", "Mae"])),
            "Alma, Stella and Mae"
        );
        assert_eq!(
            names(&strings(&["Alma", "Stella", "Mae", "Ava", "Abel"])),
            "Alma, Stella and 3 others"
        );
    }

    #[test]
    fn the_authors_name_in_front_of_a_post_goes() {
        assert_eq!(
            body_text("Alma \u{2192} done.", &strings(&["Alma"])),
            "done."
        );
        assert_eq!(body_text("Alma -> done.", &strings(&["Alma"])), "done.");
        // Only the author's own name.
        assert_eq!(
            body_text("Stella \u{2192} done.", &strings(&["Alma"])),
            "Stella \u{2192} done."
        );
    }

    #[test]
    fn a_quote_is_the_first_plain_line() {
        let text = "Alma \u{2192} ```\ncode\n```\n## **Shipped** `core`\nmore";
        assert_eq!(excerpt(text, &strings(&["Alma"])), "code");
        assert_eq!(excerpt("## **Shipped** `core`\nmore", &[]), "Shipped core");
        let long = "word ".repeat(40);
        let quote = excerpt(&long, &[]);
        assert_eq!(quote.chars().count(), 90);
        assert!(quote.ends_with('\u{2026}'));
    }

    #[test]
    fn a_long_post_folds_after_its_first_blocks() {
        let paragraph = "x".repeat(300);
        let post = format!("{paragraph}\n\n{paragraph}\n\n{paragraph}");
        let shown = folded(&post).expect("a 900-character post folds");
        assert_eq!(shown, paragraph, "only what fits the budget shows");
        // Just over the budget is not worth a press.
        assert_eq!(folded(&"y".repeat(600)), None);
        // A long first block shows whole.
        let first = "z".repeat(900);
        assert_eq!(folded(&format!("{first}\n\nshort")), Some(first));
    }

    #[test]
    fn code_stays_one_block_through_its_blank_lines() {
        let post = "```\na\n\nb\n```";
        assert_eq!(blocks(post).len(), 1);
    }

    #[test]
    fn events_and_activity_read_in_words() {
        use crate::model::last_activity;

        assert_eq!(
            system_line("enter", &strings(&["Alma", "Mae"]), &[], &[]),
            "Alma and Mae joined"
        );
        assert_eq!(
            system_line(
                "leave",
                &strings(&["Alma"]),
                &[],
                &strings(&["removed_by_operator"])
            ),
            "You removed Alma"
        );
        assert_eq!(
            system_line("invite", &strings(&["Alma"]), &strings(&["Mae"]), &[]),
            "Alma invited Mae"
        );
        assert_eq!(system_line("room_opened", &[], &[], &[]), "Room opened");
        assert_eq!(
            last_activity(10 * 60_000, 0, crate::clock::Zone::Local),
            "10 min ago"
        );
        assert_eq!(
            last_activity(30_000, 0, crate::clock::Zone::Local),
            "just now"
        );
        assert_eq!(
            last_activity(9 * 86_400_000, 0, crate::clock::Zone::Local),
            "last week"
        );
    }
}
