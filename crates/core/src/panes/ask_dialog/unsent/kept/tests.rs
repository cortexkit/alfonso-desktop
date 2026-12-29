use std::sync::Arc;

use super::*;
use crate::attachments::Staged;
use crate::drafts::{Drafts, Store, ask_key};
use crate::panes::ask_dialog::unsent::{Due, no_connection};
use crate::panes::room::quote_box::Quoted;
use crate::wire::asks::{Refused, clarify_params};

const ASK: &str = "ask_a";

fn draft(text: &str, quotes: &[&str]) -> Draft {
    Draft {
        text: text.into(),
        quotes: quotes
            .iter()
            .map(|quote| Quoted {
                before: String::new(),
                quote: (*quote).into(),
            })
            .collect(),
    }
}

/// The request of a question to a paired computer with one photo, half
/// uploaded.
fn send() -> PhotoSend {
    let photo = Staged {
        name: "gate.png".into(),
        mime: "image/png".into(),
        bytes: Arc::from(&b"a picture"[..]),
    };
    let params = clarify_params(ASK, "> The gate\n\nWhich one?", 1_700);
    let mut send = PhotoSend::new(Op::CoreAskClarify, params, vec![photo]);
    send.computer = Some("ab12".into());
    send.uploads = vec![Upload::Done("att_1".into())];
    send
}

fn saved(state: &Unsent) -> SavedQuestion {
    let (draft, later) = (draft("Which one?", &["The gate"]), draft("And when?", &[]));
    SavedQuestion::of(&draft, &later, 3, &send(), state)
}

/// How a question whose last try came back with `refused` stands.
fn after(refused: &Refused) -> Unsent {
    let mut state = Unsent::sent();
    state.failed(refused);
    state
}

fn lost() -> Refused {
    Refused {
        maybe_sent: true,
        ..Refused::new("No answer.")
    }
}

/// A folder of this test's own, gone when the test ends.
struct Config(std::path::PathBuf);

impl Config {
    fn new(name: &str) -> Self {
        let name = format!("alfonso-asked-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Saves `question` and reads the file back as the next start does.
    fn round(&self, question: SavedQuestion) -> Drafts {
        let (mut store, _) = Store::open(&self.0);
        let mut drafts = Drafts::default();
        drafts.set(&ask_key(ASK, "question"), question.words());
        drafts.set_question(ASK, Some(question));
        store.save(drafts).unwrap();
        Store::open(&self.0).1.unwrap()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.0.join(crate::drafts::FILE)).unwrap()
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_question_that_waited_comes_back_as_the_same_request_and_waits_again() {
    let config = Config::new("waits");
    let mut busy = no_connection();
    busy.wait.as_mut().unwrap().retry_after = Some(Duration::from_secs(41));
    let read = config.round(saved(&after(&busy)));
    let mut back = read.questions[ASK].restored().unwrap();
    assert_eq!(back.send, send());
    assert_eq!(back.draft, draft("Which one?", &["The gate"]));
    assert_eq!(back.later, draft("And when?", &[]));
    assert_eq!(back.length, 3);
    assert_eq!(back.state, after(&busy));
    assert_eq!(back.state.due(10.), Due::At(51.));
    assert!(!config.text().contains(r#""bytes""#), "the photo's bytes");
}

/// A try on its way when the app ended may have arrived, also the app's own
/// try of a question that had waited until then.
#[test]
fn only_a_question_that_certainly_was_not_taken_goes_by_itself_after_a_restart() {
    let mut again = after(&no_connection());
    again.goes_by_itself();
    let mut pressed = after(&no_connection());
    pressed.pressed();
    for state in [Unsent::sent(), again, pressed, after(&lost())] {
        let mut back = saved(&state).restored().unwrap().state;
        assert!(!back.certainly_not_taken(), "{state:?}");
        back.go_now();
        assert_eq!(back.due(f64::MAX), Due::Never, "{state:?}");
    }
    let refused = after(&Refused {
        answered: true,
        ..Refused::new("This ask does not take photos.")
    });
    let mut back = saved(&refused).restored().unwrap().state;
    assert_eq!(back, refused);
    back.go_now();
    assert_eq!(back.due(f64::MAX), Due::Never);
}

/// Every version before this one read an entry of the file as one of these,
/// by its members, and one entry it couldn't read lost it the whole file.
#[test]
fn an_older_alfonso_reads_the_question_as_a_draft_with_all_its_words() {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Old {
        Text(String),
        Quoting { text: String, quotes: Vec<Quoted> },
    }
    let config = Config::new("older");
    let read = config.round(saved(&after(&no_connection())));
    let words = draft("Which one?\n\nAnd when?", &["The gate"]);
    assert_eq!(read.messages[&ask_key(ASK, "question")], words);
    let mut old: std::collections::BTreeMap<String, Old> =
        serde_json::from_str(&config.text()).unwrap();
    match old.remove(&ask_key(ASK, "question")).unwrap() {
        Old::Quoting { text, quotes } => assert_eq!(Draft { text, quotes }, words),
        Old::Text(text) => panic!("the quote is gone: {text}"),
    }
    assert!(old.is_empty());

    // What that version saves has no question on its way any more.
    let entry = serde_json::json!({ "ask_a/question": { "text": "Which one?", "quotes": [] } });
    let read = Drafts::decode(&entry.to_string()).unwrap();
    assert!(read.questions.is_empty());
    assert_eq!(read.messages["ask_a/question"].text, "Which one?");
}

#[test]
fn a_question_whose_photo_is_gone_comes_back_as_words_alone() {
    let config = Config::new("photo");
    config.round(saved(&after(&no_connection())));
    std::fs::remove_dir_all(config.0.join("drafts-files")).unwrap();
    let read = Store::open(&config.0).1.unwrap();
    assert_eq!(read.questions[ASK].restored(), None);
    let words = &read.messages[&ask_key(ASK, "question")];
    assert_eq!(words.text, "Which one?\n\nAnd when?");
}

#[test]
fn what_is_written_since_is_no_change_to_the_question() {
    let one = saved(&after(&no_connection()));
    let mut other = one.clone();
    other.later = draft("Or later?", &[]);
    assert!(one.stands_as(&other));
    assert!(!one.stands_as(&saved(&after(&lost()))));
}
