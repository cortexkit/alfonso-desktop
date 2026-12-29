//! What the asking Fonso did with an ask's files that the person hasn't seen
//! yet: it answered their notes on one, or replaced one. The ask's card in
//! every list and the rows in the ask both say so. An answer to notes on a
//! document no current file points to gets a row of its own.

use crate::artifacts_list::SeenReviews;
use crate::model::{Ask, AskReview, Attached, Attachment};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileNews<'a> {
    /// Notes have an answer that this computer hasn't shown.
    pub answered: bool,
    /// The version those notes are on, by its artifact id. None for an ask
    /// whose review names no file.
    pub on: Option<&'a str>,
    /// The file was replaced since the person read it.
    pub changed: bool,
}

impl<'a> FileNews<'a> {
    /// Of `ask`'s file `attachment`. `last_opened` is the version of it that
    /// this computer opened last, by its artifact id.
    pub fn of_file(
        ask: &'a Ask,
        attachment: &Attachment,
        last_opened: Option<&str>,
        seen: &SeenReviews,
    ) -> Self {
        let Attached::File {
            artifact, earlier, ..
        } = &attachment.what
        else {
            return Self::default();
        };
        let is_earlier = |id: &str| earlier.iter().any(|version| version.artifact == id);
        let noted = || (ask.reviews.iter()).filter_map(|review| review.artifact.as_deref());
        let on_earlier = || noted().any(is_earlier);
        let on_current = || noted().any(|on| on == artifact);
        // Someone who wrote notes has read the version they are on, on this
        // computer or on another device.
        let read_earlier = match last_opened {
            Some(last) => is_earlier(last),
            None => on_earlier() && !on_current(),
        };
        let on = ask
            .reviews
            .iter()
            .filter(|review| is_news(review, seen))
            .filter_map(|review| review.artifact.as_deref())
            .find(|on| on == artifact || is_earlier(on));
        Self {
            answered: on.is_some(),
            on,
            changed: read_earlier,
        }
    }

    /// Of `ask` as a whole: of all its files, and of answers that no file row
    /// can claim. `last_opened` answers by a file's place among them.
    pub fn of_ask<'o>(
        ask: &'a Ask,
        last_opened: impl Fn(usize) -> Option<&'o str>,
        seen: &SeenReviews,
    ) -> Self {
        let start = Self {
            answered: loose_answer(ask, seen).is_some_and(|answer| answer.is_new),
            ..Self::default()
        };
        ask.attachments.iter().fold(start, |all, file| {
            let news = Self::of_file(ask, file, last_opened(file.index), seen);
            Self {
                answered: all.answered || news.answered,
                on: all.on.or(news.on),
                changed: all.changed || news.changed,
            }
        })
    }

    /// What the ask's card says of it, `name` being the Fonso's. A card has one
    /// short line for it, so both together are said more briefly than in a
    /// notice.
    pub fn on_card(self, name: &str) -> Option<String> {
        match (self.answered, self.changed) {
            (true, true) => Some(format!("{name} answered with a new version")),
            (answered, changed) => words(name, answered, changed),
        }
    }
}

/// Whether the Fonso answered a note of `review` since it was shown here.
fn is_news(review: &AskReview, seen: &SeenReviews) -> bool {
    (review.answered_at).is_some_and(|at| seen.is_new(&review.id, at))
}

/// That the Fonso `name` answered the person's notes, changed the document, or
/// both. None when it did neither.
pub fn words(name: &str, answered: bool, changed: bool) -> Option<String> {
    Some(match (answered, changed) {
        (true, true) => format!("{name} answered your notes and changed the document"),
        (true, false) => answered_words(name),
        (false, true) => format!("{name} changed the document"),
        (false, false) => return None,
    })
}

fn answered_words(name: &str) -> String {
    format!("{name} answered your notes")
}

/// The answers to the person's notes as a file's own row says them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub words: String,
    /// The earlier version that the notes are on, by its artifact id, which a
    /// press on the words opens. None when they are on the version that the row
    /// itself opens.
    pub earlier: Option<String>,
}

/// The mark on a file's chip, where the Fonso's name has no room.
pub const ANSWERED_CHIP: &str = "Notes answered";

/// `news` for the row of `attachment`, when notes on it were answered.
pub fn answered_on(news: FileNews<'_>, attachment: &Attachment, name: &str) -> Option<Answered> {
    let on = news.on?;
    let is_current = matches!(&attachment.what, Attached::File { artifact, .. } if artifact == on);
    let words = answered_words(name);
    Some(if is_current {
        Answered {
            words,
            earlier: None,
        }
    } else {
        Answered {
            words: format!("{words} on the earlier version"),
            earlier: Some(on.to_owned()),
        }
    })
}

/// An answer that belongs on the question rather than on one of its file rows.
pub struct LooseAnswer<'a> {
    pub review: &'a AskReview,
    pub at: i64,
    pub is_new: bool,
}

impl LooseAnswer<'_> {
    pub fn words(&self, name: &str) -> String {
        let words = answered_words(name);
        if self.review.artifact.is_some() {
            format!("{words} on an earlier document")
        } else {
            words
        }
    }
}

/// Keep the newest unread answer reachable until all have been read. After
/// that, the row can still open the document with the newest answer.
pub fn loose_answer<'a>(ask: &'a Ask, seen: &SeenReviews) -> Option<LooseAnswer<'a>> {
    ask.reviews
        .iter()
        .filter_map(|review| {
            let at = review.answered_at?;
            let claimed = review.artifact.as_deref().is_some_and(|on| {
                ask.attachments.iter().any(|file| {
                    matches!(&file.what, Attached::File { artifact, earlier, .. }
                        if artifact == on || earlier.iter().any(|version| version.artifact == on))
                })
            });
            (!claimed).then(|| LooseAnswer {
                review,
                at,
                is_new: seen.is_new(&review.id, at),
            })
        })
        .max_by_key(|answer| (answer.is_new, answer.at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FileVersion;

    fn seen(review: &str, at: i64) -> SeenReviews {
        let mut seen = SeenReviews::default();
        seen.open(review, at);
        seen
    }

    fn version(artifact: &str) -> FileVersion {
        serde_json::from_value(serde_json::json!({"artifactId": artifact, "byteCount": 1})).unwrap()
    }

    /// An ask with one document, whose earlier versions are `earlier`, and the
    /// reviews `reviews` as id, version and time of the last answer.
    fn ask(earlier: &[&str], reviews: &[(&str, &str, Option<i64>)]) -> Ask {
        let mut ask = crate::model::Model::sample(0).asks.remove(0);
        ask.attachments = vec![Attachment {
            index: 0,
            title: "The plan".into(),
            what: Attached::File {
                artifact: "now".into(),
                mime: Some("text/markdown".into()),
                bytes: Some(10),
                source_path: None,
                attached_at_ms: Some(1),
                earlier: earlier.iter().map(|id| version(id)).collect(),
            },
        }];
        ask.reviews = (reviews.iter())
            .map(|(id, artifact, answered_at)| AskReview {
                id: (*id).into(),
                artifact: Some((*artifact).into()),
                answered_at: *answered_at,
            })
            .collect();
        ask
    }

    fn news(ask: &Ask, last: Option<&str>, seen: &SeenReviews) -> (bool, bool) {
        let news = FileNews::of_ask(ask, |_| last, seen);
        assert_eq!(
            news,
            FileNews::of_file(ask, &ask.attachments[0], last, seen)
        );
        (news.answered, news.changed)
    }

    #[test]
    fn an_answer_to_a_note_is_news_until_it_was_shown_here() {
        let ask = ask(&[], &[("rv", "now", Some(50))]);
        let never = SeenReviews::default();
        assert_eq!(news(&ask, Some("now"), &never), (true, false));
        assert_eq!(news(&ask, Some("now"), &seen("rv", 49)), (true, false));
        assert_eq!(news(&ask, Some("now"), &seen("rv", 50)), (false, false));
        let mut silent = ask.clone();
        silent.reviews[0].answered_at = None;
        assert_eq!(news(&silent, Some("now"), &never), (false, false));
    }

    #[test]
    fn a_new_version_is_news_for_who_read_an_earlier_one() {
        let never = SeenReviews::default();
        let plain = ask(&["before"], &[]);
        // Never read: the ask itself is what's new.
        assert_eq!(news(&plain, None, &never), (false, false));
        assert_eq!(news(&plain, Some("before"), &never), (false, true));
        assert_eq!(news(&plain, Some("now"), &never), (false, false));
        // Read on the phone, where the notes were written.
        let noted = ask(&["before"], &[("rv", "before", Some(50))]);
        assert_eq!(news(&noted, None, &never), (true, true));
        assert_eq!(news(&noted, Some("now"), &seen("rv", 60)), (false, false));
        let again = ask(&["before"], &[("rv", "before", None), ("rv2", "now", None)]);
        assert_eq!(news(&again, None, &never), (false, false));
    }

    #[test]
    fn a_loose_answer_marks_the_ask_but_no_file() {
        for artifact in [None, Some("elsewhere".into())] {
            let mut ask = ask(&[], &[("rv", "now", Some(50))]);
            ask.reviews[0].artifact = artifact;
            let never = SeenReviews::default();
            let row = loose_answer(&ask, &never).unwrap();
            let expected = if ask.reviews[0].artifact.is_some() {
                "THALAMUS answered your notes on an earlier document"
            } else {
                "THALAMUS answered your notes"
            };
            assert_eq!(row.words("THALAMUS"), expected);
            assert!(row.is_new);
            assert_eq!(
                FileNews::of_ask(&ask, |_| None, &never).on_card("THALAMUS"),
                Some("THALAMUS answered your notes".into())
            );
            assert_eq!(
                FileNews::of_file(&ask, &ask.attachments[0], None, &never),
                FileNews::default()
            );
            let read = seen("rv", 50);
            assert!(!loose_answer(&ask, &read).unwrap().is_new);
            assert_eq!(FileNews::of_ask(&ask, |_| None, &read), FileNews::default());
        }
    }

    #[test]
    fn loose_answers_prefer_the_newest_unread_document() {
        let ask = ask(
            &["before"],
            &[
                ("new-loose", "new-name", Some(60)),
                ("unanswered", "separate", None),
                ("old-loose", "old-name", Some(50)),
                ("linked-earlier", "before", Some(80)),
                ("linked-current", "now", Some(90)),
            ],
        );
        let of = |seen: &SeenReviews| {
            let whole = FileNews::of_ask(&ask, |_| None, seen);
            let loose = loose_answer(&ask, seen).unwrap();
            (loose.review.id.as_str(), loose.is_new, whole.answered)
        };
        let mut read = SeenReviews::default();
        read.open("linked-earlier", 80);
        read.open("linked-current", 90);
        assert_eq!(of(&read), ("new-loose", true, true));
        read.open("new-loose", 60);
        assert_eq!(of(&read), ("old-loose", true, true));
        read.open("old-loose", 50);
        assert_eq!(of(&read), ("new-loose", false, false));
    }

    #[test]
    fn the_words_name_the_fonso_and_what_it_did() {
        let of = |answered, changed| words("THALAMUS", answered, changed);
        assert_eq!(of(false, false), None);
        assert_eq!(of(true, false).unwrap(), "THALAMUS answered your notes");
        assert_eq!(of(false, true).unwrap(), "THALAMUS changed the document");
        assert_eq!(
            of(true, true).unwrap(),
            "THALAMUS answered your notes and changed the document"
        );
    }

    #[test]
    fn a_file_s_row_opens_the_version_that_the_answered_notes_are_on() {
        let never = SeenReviews::default();
        let row = |on: &str| {
            let ask = ask(&["before"], &[("rv", on, Some(50))]);
            let file = &ask.attachments[0];
            answered_on(
                FileNews::of_file(&ask, file, None, &never),
                file,
                "THALAMUS",
            )
            .unwrap()
        };
        assert_eq!(
            row("now"),
            Answered {
                words: "THALAMUS answered your notes".into(),
                earlier: None
            }
        );
        assert_eq!(
            row("before"),
            Answered {
                words: "THALAMUS answered your notes on the earlier version".into(),
                earlier: Some("before".into())
            }
        );
    }
}
