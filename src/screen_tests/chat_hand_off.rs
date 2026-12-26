//! A voice call's hand-off in the chat, from the samples recorded in
//! `fixtures/phone-reader-simple-hand-off-v6/`. The person spoke to the
//! Fonso on a call twice. The call module's record of their words came
//! for the first hand-off (`m3`); no record came for the second (`m7`).
//! Between the two, the Fonso answered with `say`.

use alfonso_chat::list::sample::Sample;
use alfonso_core::wire::transcript::Key;
use rune::Runtime;
use serde_json::Value;

use super::{settle, window_of};
use crate::{chat::levels::Level, chat::scenes::reply, state::App, state::FIRST};

const FULL: &[u8] =
    include_bytes!("../../fixtures/phone-reader-simple-hand-off-v6/02-full-page.json");
const RECORDS: &[u8] =
    include_bytes!("../../fixtures/phone-reader-simple-hand-off-v6/03-hand-off-records.json");

const SAID: &str = "Is the release ready to tag?";
/// What stands with words that the person said on a call.
const CAPTION: &str = "Said on a call";
const FALLBACK: &str = "From your call";
/// The call module's framing for the Alfonso, around the person's words.
const FRAME_HEAD: &str = "The person said on the call:";
const FRAME_TAIL: &str = "Answer with say, replying to this message.";
/// The Alfonso's answer with `say`, after the first hand-off.
const ANSWER: &str = "Yes, the release is ready to tag.";

/// A hand-off reads the same at each of them.
const LEVELS: [Level; 4] = [
    Level::Conversation,
    Level::Activity,
    Level::Work,
    Level::Everything,
];

/// A window on the recorded chat. `said` takes the place of the person's words in the
/// record of the first hand-off.
struct Call {
    rt: Runtime<App>,
    agent: String,
    chat: Key,
    sample: Sample,
}

impl Call {
    fn new() -> Self {
        let mut rt = window_of((1250., 1060.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let sample = Sample::of_page(&reply(FULL));
        let chat = ("broca".into(), "alfonso:head".into());
        rt.update(|s, tx| {
            s.show_alone(agent.clone());
            crate::chat::served::lives_in(s, &agent, &chat);
            s.data.hold_chat_list(&chat, &sample);
            tx.focus(crate::holder::pane_key(2), false);
        });
        Self {
            rt,
            agent,
            chat,
            sample,
        }
    }

    /// What was recorded of the hand-offs arrives, with these words of the person's.
    fn is_recorded(&mut self, said: Option<&str>) {
        let mut records: Value = reply(RECORDS);
        if let Some(said) = said {
            records["notices"]["m3"]["data"]["said"] = said.into();
        }
        let answer = self.sample.knows(&records);
        let chat = &self.chat;
        self.rt.update(|s, _| s.data.hear_chat_list(chat, &answer));
    }

    fn at(&mut self, level: Level) -> &Runtime<App> {
        let agent = &self.agent;
        self.rt.update(|s, _| s.chat_pick(FIRST, agent, level));
        settle(&mut self.rt, 6);
        super::all_words_out(&mut self.rt);
        &self.rt
    }

    fn keys(&self) -> Vec<String> {
        self.rt
            .state
            .chat_reader(FIRST, 2, &self.agent)
            .unwrap()
            .row_keys()
    }
}

/// Where the words stand, from the top.
fn top(rt: &Runtime<App>, words: &str) -> f32 {
    super::top_of(rt, words).unwrap_or_else(|| panic!("nothing says {words:?}"))
}

/// Whether some element `rt` draws has exactly the words `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether some element `rt` draws holds the call module's framing.
fn shows_framing(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && [e.text.as_deref(), e.label.as_deref()]
                .into_iter()
                .flatten()
                .any(|words| words.contains(FRAME_HEAD) || words.contains(FRAME_TAIL))
    })
}

/// Each stands in its message's place: after the person's first message, around the
/// Fonso's answer to the first call.
#[test]
fn a_hand_off_is_the_persons_words_from_the_call_at_every_level() {
    let mut call = Call::new();
    call.is_recorded(None);
    for level in LEVELS {
        let rt = call.at(level);
        assert!(shows(rt, CAPTION), "{level:?}");
        let places = ["Morning.", SAID, ANSWER, FALLBACK].map(|words| top(rt, words));
        assert!(places.is_sorted(), "{level:?}: {places:?}");
        assert!(!shows_framing(rt), "{level:?} draws the framing");
    }
}

#[test]
fn without_a_record_a_hand_off_says_only_where_it_came_from() {
    let mut call = Call::new();
    for level in LEVELS {
        let rt = call.at(level);
        let elements = rt.elements().into_iter();
        let lines = elements.filter(|e| !e.exiting && e.text.as_deref() == Some(FALLBACK));
        assert_eq!(lines.count(), 2, "{level:?}");
        assert!(!shows_framing(rt), "{level:?}");
    }
}

/// The record can come after the hand-off is drawn. Its words then take the line's
/// place, and no row goes or comes.
#[test]
fn the_record_arriving_keeps_every_row() {
    for level in LEVELS {
        let mut call = Call::new();
        assert!(!shows(call.at(level), SAID), "{level:?}");
        let keys = call.keys();
        call.is_recorded(None);
        assert!(shows(call.at(level), SAID), "{level:?}");
        assert_eq!(call.keys(), keys, "{level:?}");
    }
}

// Words said over several lines keep their lines, all of them.
#[test]
fn a_hand_off_said_over_several_lines_shows_every_line() {
    let said = "first\nsecond\nthird\nfourth\nfifth\nsixth\nseventh";
    let mut call = Call::new();
    call.is_recorded(Some(said));
    for level in LEVELS {
        assert!(shows(call.at(level), said), "{level:?}");
    }
}
