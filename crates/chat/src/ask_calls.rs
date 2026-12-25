//! What a chat shows of its `ask` calls and of its answers to other
//! Alfonsos: how the ask a call filed stands, the entry a call appended to
//! one, and whom an answer went to.
//!
//! The reads that find these out, by each call's record, are
//! `alfonso-wire`'s, which passes this module on under its own.

use serde::Deserialize;
use serde_json::{Map, Value};

/// How an ask that no longer waits on the person ended, as prefrontal's
/// `ask.get` records it, each with when.
#[derive(Clone, Debug, PartialEq)]
pub enum Closing {
    /// The person answered. `delivered` stays false until prefrontal has
    /// handed the answer to the agent.
    Answered { at: i64, delivered: bool },
    /// The person dismissed it, with the note they left, if any.
    Dismissed { at: i64, note: Option<String> },
    /// It was cancelled before the person answered: the work it was for
    /// ended (prefrontal's word for why, as `cause`), or it was cancelled by
    /// its id, which records no cause.
    Cancelled { at: i64, cause: Option<String> },
    /// Its time to answer ran out and the agent went ahead with its default,
    /// `with`.
    Proceeded { at: i64, with: Option<String> },
}

/// An ask of one Alfonso's that no longer waits on the person, as Prefrontal
/// lists it among the Alfonso's details: what it asked, how it ended, the
/// answer Prefrontal stored, and when it closed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ClosedAsk {
    pub id: String,
    pub question: String,
    /// Prefrontal's word for how it ended, `answered`, `dismissed` or
    /// `expired`; a word this app doesn't know is shown as Prefrontal sent it.
    pub outcome: String,
    /// Present only when the person answered and Prefrontal stored the answer's
    /// text: the option chosen, their own words, or a form's answers.
    pub answer: Option<String>,
    pub closed_at: i64,
}

/// How an ask a card names ended, as `ask.get` read it.
#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    Closed {
        closing: Closing,
        /// The answer's text: an option's label, the person's own words, or
        /// a form's answers.
        answer: Option<String>,
        /// The ask's option labels, to tell an option chosen from words.
        options: Vec<String>,
        form: bool,
    },
    /// Prefrontal no longer keeps the ask.
    Pruned,
}

/// How an ask card's ask stands, for its one state line.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// The ask's id, or how it ended, isn't known yet.
    Checking,
    /// The call failed, or its record names no ask: there is nothing to open.
    NotFiled,
    Open,
    Ended(Ended),
}

/// A form's answers, one pair of question and answer for each, from the
/// one text Prefrontal keeps for an answered form: a line for each question,
/// `- <question> [<its id>]: <answer> (answered)`. Shown as that text, an
/// answered form read as a list with its dashes, ids and marks. `None` when
/// any line is not of that shape, so text this app does not know is shown
/// as it is and never half taken apart. The mark "(answered)" is dropped;
/// any other mark at a line's end says something (an answer nobody gave,
/// say) and stays with its answer.
pub fn form_answers(text: &str) -> Option<Vec<(String, String)>> {
    let mut pairs = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let rest = line.strip_prefix("- ")?;
        // The id is the last bracketed word before ": "; a question may
        // itself hold brackets or a colon.
        let (question, answer) = rest.rmatch_indices("]: ").find_map(|(close, _)| {
            let open = rest[..close].rfind(" [")?;
            let id = &rest[open + 2..close];
            let named = id.starts_with(|c: char| c.is_ascii_lowercase())
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            named.then(|| (&rest[..open], &rest[close + 3..]))
        })?;
        let answer = answer.strip_suffix(" (answered)").unwrap_or(answer);
        pairs.push((question.trim().to_string(), answer.trim().to_string()));
    }
    (!pairs.is_empty()).then_some(pairs)
}

impl Standing {
    /// The state line, as the phone words it, and whether it is in the
    /// accent ink that marks an ask waiting on the person.
    pub fn words(&self) -> (String, bool) {
        let words = match self {
            Self::Checking => "Checking\u{2026}".into(),
            Self::NotFiled => "This ask wasn\u{2019}t filed.".into(),
            Self::Open => return ("Waiting for your answer".into(), true),
            Self::Ended(Ended::Pruned) => "Closed".into(),
            Self::Ended(Ended::Closed {
                closing,
                answer,
                options,
                form,
            }) => match closing {
                Closing::Answered { .. } => match answer {
                    Some(label) if !form && options.contains(label) => {
                        format!("You answered \u{b7} {label}")
                    }
                    _ => "You answered".into(),
                },
                Closing::Dismissed { .. } => "Dismissed".into(),
                Closing::Cancelled { .. } => "Cancelled".into(),
                Closing::Proceeded { with, .. } => match (form, with) {
                    (true, _) => "No answer \u{b7} went ahead with the recommended answers".into(),
                    (false, Some(with)) => format!("No answer \u{b7} went ahead with {with}"),
                    (false, None) => "No answer \u{b7} went ahead".into(),
                },
            },
        };
        (words, false)
    }

    /// Whether a press on the card opens its ask: one that waits on the
    /// person, or one whose ending was read ([`Ended::Closed`]). Before the
    /// standing is known, when the call filed nothing, and when the ask is
    /// gone ([`Ended::Pruned`]), the card is words, as on the phone.
    pub fn opens(&self) -> bool {
        matches!(self, Self::Open | Self::Ended(Ended::Closed { .. }))
    }

    /// The row a closed ask opens from, read only, while the model's list of
    /// closed asks (`Model::closed_asks`) doesn't hold it: what this
    /// standing knows of how the ask ended, under the ask's own `id` and its
    /// `question`. The dialog reads the ask whole once it is open and shows
    /// that in the row's place.
    ///
    /// An ask that stopped waiting between the card's draw and the press has
    /// no known ending yet. Its row says answered, the most common ending,
    /// with no time (`closed_at` 0), until that read lands.
    pub fn closed_row(&self, id: &str, question: &str) -> ClosedAsk {
        let (outcome, answer, closed_at) = match self {
            Self::Ended(Ended::Closed {
                closing, answer, ..
            }) => match closing {
                Closing::Answered { at, .. } => ("answered", answer.clone(), *at),
                Closing::Dismissed { at, .. } | Closing::Cancelled { at, .. } => {
                    ("dismissed", None, *at)
                }
                Closing::Proceeded { at, .. } => ("expired", None, *at),
            },
            _ => ("answered", None, 0),
        };
        ClosedAsk {
            id: id.to_string(),
            question: question.to_string(),
            outcome: outcome.into(),
            answer,
            closed_at,
        }
    }
}

/// What an agent's append call names. Its text locates the entry in the
/// ask's thread; it is not a message to draw in the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Append<'a> {
    pub id: Option<&'a str>,
    pub text: Option<&'a str>,
    /// The written entry's one-based place in the thread, from the tool
    /// reply, when the chat holds it.
    pub position: Option<usize>,
}

/// Reads an append's destination and text from its input. A failed call
/// wrote nothing, while an input with no ask id still names the action.
pub fn append<'a>(
    tool: &str,
    input: &'a Map<String, Value>,
    output: Option<&str>,
    failed: bool,
) -> Option<Append<'a>> {
    let string = |key| input.get(key).and_then(Value::as_str);
    if failed || tool != "ask" || string("action") != Some("append") {
        return None;
    }
    Some(Append {
        id: string("id").filter(|id| !id.trim().is_empty()),
        text: string("text"),
        position: output.and_then(appended_at),
    })
}

/// The place of the entry an append wrote, from prefrontal's reply to it:
/// "<id> · clarification appended (N thread entries). …", where N is the
/// thread's length right after the write ("entries" for every N, 1
/// included). Prefrontal sends that sentence alone, with no structured
/// member, so the number is read from the words, whether the chat holds the
/// sentence bare or inside the reply's JSON. A reply worded any other way
/// gives no place.
fn appended_at(output: &str) -> Option<usize> {
    const BEFORE: &str = "clarification appended (";
    let rest = &output[output.find(BEFORE)? + BEFORE.len()..];
    let (number, after) = rest.split_at(rest.find(|c: char| !c.is_ascii_digit())?);
    after.strip_prefix(" thread entries")?;
    number.parse().ok().filter(|&at| at > 0)
}

/// Where Prefrontal's record of a send says it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    /// The Alfonso the message went to, by its agent id.
    pub agent: String,
    /// The id Prefrontal gave the sent message, when the record names one.
    pub message: Option<String>,
}

/// Whether a `peer_send` call's input answers a message without saying
/// whom it goes to: no `agent`, no `agent_id` and no outside session
/// (`external`), only the id of the message it answers. A missing or empty
/// word counts as not given, as the chat reads it.
pub fn unaddressed(input: &Map<String, Value>) -> bool {
    let word = |name| input.get(name).and_then(Value::as_str).unwrap_or_default();
    word("agent").is_empty()
        && word("agent_id").is_empty()
        && !word("reply_to_pmid").is_empty()
        && !input.contains_key("external")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ask_append_id_and_text_only_if_the_call_did_not_fail() {
        let value = serde_json::json!({"action": "append", "id": "ask_2", "text": "Details"});
        let input = value.as_object().unwrap();
        assert_eq!(append("ask", input, None, true), None);
        assert_eq!(append("other", input, None, false), None);
        assert_eq!(
            append("ask", input, None, false),
            Some(Append {
                id: Some("ask_2"),
                text: Some("Details"),
                position: None,
            })
        );
        for id in [Value::Null, Value::from(""), Value::from(123)] {
            let mut input = input.clone();
            input.insert("askId".into(), Value::from("ask_not_the_input_field"));
            input.insert("ask_id".into(), Value::from("ask_not_the_input_field"));
            input.insert("id".into(), id);
            assert_eq!(append("ask", &input, None, false).unwrap().id, None);
            input.remove("id");
            assert_eq!(append("ask", &input, None, false).unwrap().id, None);
        }
    }

    fn position_from(reply: &str) -> Option<usize> {
        let input = serde_json::json!({"action": "append", "id": "ask_2", "text": "Details"});
        append("ask", input.as_object().unwrap(), Some(reply), false)
            .unwrap()
            .position
    }

    /// Prefrontal's reply to an append that made the thread `entries` long.
    fn appended(entries: &str) -> String {
        format!(
            "ask_2 · clarification appended ({entries}). The user reads it in the ask's thread, \
             in the chat and on the phone, so don't repeat it in your reply."
        )
    }

    #[test]
    fn ask_append_reads_its_place_from_the_reply_bare_or_inside_json() {
        let bare = appended("2 thread entries");
        assert_eq!(position_from(&bare), Some(2));
        let wrapped = serde_json::json!({
            "content": [{"text": bare, "type": "text"}],
            "isError": false,
        });
        assert_eq!(position_from(&wrapped.to_string()), Some(2));
        assert_eq!(position_from(&appended("1 thread entries")), Some(1));
        assert_eq!(position_from(&appended("12 thread entries")), Some(12));
    }

    #[test]
    fn ask_append_accepts_a_reply_without_a_position() {
        assert_eq!(position_from(r#"{}"#), None);
        assert_eq!(position_from("ask_2 · appended."), None);
        // A member prefrontal never sends is not a place.
        assert_eq!(position_from(r#"{"threadLength":2}"#), None);
    }

    #[test]
    fn ask_append_ignores_a_reply_without_a_positive_whole_place() {
        for entries in [
            "1.5 thread entries",
            "0 thread entries",
            "-1 thread entries",
            " thread entries",
            "two thread entries",
            "2 other things",
            "2 thread entry",
            "2",
        ] {
            assert_eq!(position_from(&appended(entries)), None, "{entries}");
        }
    }

    fn closed(closing: Closing, answer: Option<&str>) -> Standing {
        Standing::Ended(Ended::Closed {
            closing,
            answer: answer.map(str::to_string),
            options: Vec::new(),
            form: false,
        })
    }

    /// A card opens an ask that waits and one whose ending is kept, and
    /// nothing else.
    #[test]
    fn a_card_opens_only_an_ask_that_waits_or_whose_ending_is_kept() {
        let answered = Closing::Answered {
            at: 5,
            delivered: true,
        };
        assert!(Standing::Open.opens());
        assert!(closed(answered, None).opens());
        assert!(!Standing::Checking.opens());
        assert!(!Standing::NotFiled.opens());
        assert!(!Standing::Ended(Ended::Pruned).opens());
    }

    /// The row carries the ask's own id and how it ended, with its time. An
    /// ask with no known ending reads as answered at no time.
    #[test]
    fn a_closed_asks_row_says_how_and_when_it_ended() {
        let row = |standing: Standing| standing.closed_row("ask_7", "Which gate?");
        let answered = row(closed(
            Closing::Answered {
                at: 1_700,
                delivered: false,
            },
            Some("The north gate"),
        ));
        assert_eq!(
            (answered.id.as_str(), answered.question.as_str()),
            ("ask_7", "Which gate?")
        );
        assert_eq!(
            (
                answered.outcome.as_str(),
                answered.answer.as_deref(),
                answered.closed_at
            ),
            ("answered", Some("The north gate"), 1_700)
        );
        let ended = |closing| {
            let row = row(closed(closing, Some("kept out")));
            (row.outcome, row.answer, row.closed_at)
        };
        assert_eq!(
            ended(Closing::Dismissed { at: 3, note: None }),
            ("dismissed".into(), None, 3)
        );
        assert_eq!(
            ended(Closing::Cancelled { at: 4, cause: None }),
            ("dismissed".into(), None, 4)
        );
        assert_eq!(
            ended(Closing::Proceeded { at: 6, with: None }),
            ("expired".into(), None, 6)
        );
        let unknown = row(Standing::Open);
        assert_eq!(
            (unknown.outcome.as_str(), unknown.answer, unknown.closed_at),
            ("answered", None, 0)
        );
    }
}

#[cfg(test)]
mod form_answer_tests {
    use super::form_answers;

    #[test]
    fn an_answered_forms_text_is_its_questions_and_answers() {
        let text = "- Approve the slip: is no order held back? [verdict]: Approve (answered)\n- Show a photo [when large]? [photo]: Show the photo (answered)\n- Print it in the kitchen? [kitchen]: Do not print it: not for this cake (recommended)";
        assert_eq!(
            form_answers(text),
            Some(vec![
                (
                    "Approve the slip: is no order held back?".to_string(),
                    "Approve".to_string()
                ),
                (
                    "Show a photo [when large]?".to_string(),
                    "Show the photo".to_string()
                ),
                (
                    "Print it in the kitchen?".to_string(),
                    "Do not print it: not for this cake (recommended)".to_string()
                ),
            ])
        );
    }

    #[test]
    fn text_of_another_shape_is_left_whole() {
        assert_eq!(form_answers("Use the phone's sentences"), None);
        assert_eq!(
            form_answers("- one [a]: yes\nand a line that is not one"),
            None
        );
        assert_eq!(form_answers("- no id here: yes"), None);
        assert_eq!(form_answers(""), None);
    }
}
