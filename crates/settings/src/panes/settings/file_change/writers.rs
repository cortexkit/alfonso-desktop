//! Only the service can connect an edit to a file. Names come from the
//! current list of Fonsos, not the command description or the card's requester.

use crate::wire::settings::authors::{Attribution, By, Writers};
use phone_approval::{At, Author, CardText, ChangedBy, Fonso, Who};
use sentences::{Language, Piece, Sentence};
use std::ops::Range;

pub struct Lines {
    pub authors: Vec<Line>,
    pub others: Option<String>,
}

pub struct Line {
    pub agent: Option<String>,
    pub show_id: bool,
    pub text: String,
    pub name: Option<Range<usize>>,
    pub quote: Option<String>,
}

pub(super) fn at(notes: &Attribution, index: usize) -> Option<Writers> {
    let (file, authors) = notes.field(index)?;
    let authors = authors.cloned().collect::<Vec<_>>();
    (!authors.is_empty() || file.others).then_some(Writers {
        authors,
        others: file.others,
    })
}

pub fn lines(
    file: &Writers,
    language: Language,
    resolve: impl Fn(&str) -> Option<(String, bool)>,
) -> Lines {
    // An unknown kind of note is not evidence that a command ran.
    // Keep the other notes and mark this part of the change unexplained.
    let known = file.authors.iter().filter(|a| a.by != By::Unknown);
    let mut ids = Vec::new();
    let authors: Vec<_> = known
        .clone()
        .map(|author| {
            let who = match &author.agent_id {
                None => {
                    ids.push(false);
                    Who::QuickSession { project: None }
                }
                Some(id) => {
                    let known = resolve(id);
                    let needs_id = known.as_ref().is_none_or(|(_, unique)| !unique);
                    ids.push(needs_id);
                    let of = Fonso {
                        id: id.clone(),
                        name: known.map(|(name, _)| name),
                        needs_id,
                    };
                    if author.worker {
                        Who::Worker { of, title: None }
                    } else {
                        Who::Fonso(of)
                    }
                }
            };
            let wrote = author
                .description
                .as_deref()
                .filter(|text| !text.trim().is_empty() && text.chars().count() <= 300)
                .map(phone_approval::line)
                .map(|text| CardText {
                    text,
                    at: At::AsWritten,
                });
            Author {
                who,
                by_command: author.by == By::Command,
                wrote,
            }
        })
        .collect();
    let others = file.others || authors.len() != file.authors.len();
    let words = approval_words::changed_by(&ChangedBy { authors, others }, language);
    Lines {
        authors: words
            .authors
            .iter()
            .zip(known)
            .zip(ids)
            .map(|((words, author), show_id)| Line {
                agent: author.agent_id.clone(),
                show_id,
                text: sentences::text(&words.line),
                name: name_span(&words.line),
                quote: words.wrote.as_ref().map(sentences::text),
            })
            .collect(),
        others: words.others.as_ref().map(sentences::text),
    }
}

// Match the name piece, not an earlier occurrence of the same words.
fn name_span(line: &Sentence) -> Option<Range<usize>> {
    let mut at = 0;
    for piece in &line.pieces {
        match piece {
            Piece::Words(words) => at += words.len(),
            Piece::Name { text, .. } => return Some(at..at + text.len()),
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_session_and_a_missing_or_ambiguous_name_stay_distinct() {
        let file = serde_json::from_value(serde_json::json!({"authors":[
            {"by":"tool"},
            {"by":"command", "agent_id":"not-in-the-list"},
            {"by":"tool", "agent_id":"two-of-one-name"}
        ]}))
        .unwrap();
        let shown = lines(&file, Language::English, |id| {
            (id == "two-of-one-name").then(|| ("Cedar".into(), false))
        });
        let [quick, unknown, repeated] = shown.authors.as_slice() else {
            panic!("expected three writers")
        };
        assert!(
            quick.agent.is_none() && !quick.show_id && quick.text.contains("quick session"),
            "{}",
            quick.text
        );
        assert!(
            unknown.show_id && unknown.text.contains("command"),
            "{}",
            unknown.text
        );
        assert!(
            repeated.show_id && repeated.text.contains("Cedar"),
            "{}",
            repeated.text
        );
        assert!(shown.others.is_none());
    }

    #[test]
    fn an_unknown_source_does_not_name_a_command_or_guess_a_writer() {
        let file = serde_json::from_value(serde_json::json!({"authors":[
            {"agent_id":"unidentified", "by":"new_source", "description":"not a command"},
            {"by":"tool", "agent_id":"known"}
        ]}))
        .unwrap();
        let shown = lines(&file, Language::English, |id| {
            assert_eq!(id, "known");
            Some(("Cedar".into(), true))
        });
        assert_eq!(shown.authors.len(), 1);
        assert_eq!(shown.authors[0].text, "Changed by Cedar");
        assert!(shown.authors[0].quote.is_none());
        assert_eq!(
            shown.others.as_deref(),
            Some("A person or another program changed it, too.")
        );
    }

    #[test]
    fn a_worker_command_is_not_an_edit_and_the_description_is_quoted() {
        let recording: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../../../fixtures/config-settings-v1/plan-authors.json"
        ))
        .unwrap();
        let plan =
            crate::wire::settings::decode_plan(&serde_json::to_vec(&recording["reply"]).unwrap())
                .unwrap();
        let notes = Attribution::from_plan(&plan).unwrap();
        let lines = |i| {
            lines(&at(&notes, i).unwrap(), Language::English, |id| {
                Some((
                    if id.starts_with("agent_1") {
                        "Cedar"
                    } else {
                        "Juniper"
                    }
                    .to_owned(),
                    true,
                ))
            })
        };
        let first = lines(0);
        assert_eq!(first.authors[0].text, "Changed by Cedar");
        assert_eq!(
            &first.authors[0].text[first.authors[0].name.clone().unwrap()],
            "Cedar"
        );
        assert_eq!(
            first.authors[1].text,
            "Changed while a command of one of Juniper’s workers ran."
        );
        assert_eq!(
            first.authors[1].quote.as_deref(),
            Some("The worker wrote: “Tidy the settings”")
        );
        assert!(first.others.is_none());
        assert_eq!(
            lines(1).others.as_deref(),
            Some("A person or another program changed it, too.")
        );
        assert!(lines(2).authors.is_empty());
        assert_eq!(
            lines(2).others.as_deref(),
            Some("It isn’t known who changed it.")
        );
    }
}
