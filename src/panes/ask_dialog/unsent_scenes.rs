//! Sample threads whose last question Agent Coordination hasn't taken: one
//! that waits to go out by itself, one that was refused, one whose answer
//! was lost, one that waits with its photos, and one whose words and reason
//! are long. Nothing is sent: each picture sets the dialog as the last try
//! would leave it.

use alfonso_core::panes::ask_dialog::unsent;
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::{self, Refused};
use alfonso_core::wire::unsent::Wait;

use super::{ASKED, Dialog, open, scenes};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-unsent-waiting", |s| show(s, Picture::Waiting)),
    ("ask-unsent-busy", |s| show(s, Picture::Busy)),
    ("ask-unsent-no-link", |s| show(s, Picture::NoLink)),
    ("ask-unsent-refused", |s| show(s, Picture::Refused)),
    ("ask-unsent-lost", |s| show(s, Picture::Lost)),
    ("ask-unsent-photo", |s| show(s, Picture::Photo)),
    ("ask-unsent-box", |s| show(s, Picture::Box)),
    ("ask-unsent-long", |s| show(s, Picture::Long)),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    /// Agent Coordination isn't running.
    Waiting,
    /// Agent Coordination is starting or busy.
    Busy,
    /// The app has no connection to this computer's services.
    NoLink,
    Refused,
    Lost,
    /// Waiting, with two photos.
    Photo,
    /// Waiting, with the next question already written in the box.
    Box,
    Long,
}

const QUESTION: &str =
    "The turn by the old wall still isn\u{2019}t on the map. Can you add it before noon?";

/// A try that found Agent Coordination not running.
fn not_running() -> Refused {
    let reason = "Agent Coordination isn\u{2019}t running right now.";
    Refused {
        wait: Some(Wait {
            reason: reason.into(),
            unreachable: false,
            retry_after: None,
        }),
        ..Refused::new(reason)
    }
}

/// A try whose answer never came back.
pub(super) fn lost() -> Refused {
    asks::send_outcome(
        Op::CoreAskClarify,
        Err(subc_client_rs::CallError::OutcomeUnknown(
            "lost reply".into(),
        )),
    )
    .unwrap_err()
}

fn refused(reason: String) -> Refused {
    Refused {
        answered: true,
        ..Refused::new(reason)
    }
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    let mut ask = scenes::long_ask(s, 0);
    ask.thread.truncate(2);
    ask.answer_photos = true;
    let id = ask.id.clone();
    s.model.asks.push(ask);
    open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    let came_back = match picture {
        Picture::Waiting | Picture::Photo | Picture::Box => not_running(),
        Picture::Busy => {
            let mut busy = not_running();
            if let Some(wait) = &mut busy.wait {
                wait.reason = alfonso_core::wire::BUSY_WRITE.into();
            }
            busy
        }
        Picture::NoLink => unsent::no_connection(),
        Picture::Refused => refused("This ask does not take photos.".into()),
        Picture::Lost => lost(),
        Picture::Long => refused("TheReasonIsOneLongUnbrokenWord".repeat(9)),
    };
    let words = if picture == Picture::Long {
        "OneLongUnbrokenWordOfAQuestion".repeat(9)
    } else {
        QUESTION.to_owned()
    };
    write(s, &id, &words);
    if picture == Picture::Photo {
        scenes::stage_question_photos(s, &id);
    }
    let at = s.model.now - 120_000;
    came_back_with(s, &id, at, &came_back);
    if picture == Picture::Box {
        write(s, &id, "And who prints the copies for the guides?");
    }
}

/// Writes `words` in the box of ask `id`, as typing does.
fn write(s: &mut App, id: &str, words: &str) {
    let window = s.windows.first_id();
    super::field_editor(s, window, id, ASKED)
        .after
        .insert(words);
    super::publish_field(s, window, id, ASKED);
}

/// Shows what the box of ask `id`, open in the first window, holds as a
/// question sent at `at` whose try came back with `refused`.
pub(super) fn came_back_with(s: &mut App, id: &str, at: i64, refused: &Refused) {
    let length = s.model.asks.iter().find(|ask| ask.id == id);
    let length = length.map_or(0, |ask| ask.thread.len());
    super::send::start_question(s, id, length, at);
    let Some(question) = s.panes.ask_dialog.sent_questions.get_mut(id) else {
        return;
    };
    question.state.failed(refused);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.show_question(question, &s.chat_files);
        opened.follow_send.set(true);
    }
}
