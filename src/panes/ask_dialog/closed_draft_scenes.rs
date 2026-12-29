//! Sample questions that closed while the person was writing to them, and
//! the list of closed questions with one that keeps a draft. Nothing is
//! sent: the picture after a send puts the dialog into the state a real send
//! would leave it in.

use alfonso_core::model::{ClosedAsk, QuestionKind};
use alfonso_core::panes::ask_dialog::AskLayout;

use super::closed_draft::{self, Slot};
use super::{ANSWER, ASKED, Dialog, scenes};
use crate::state::App;
use crate::{AskScene, ask_scene};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-closed-draft-before", |s| show(s, Picture::Before)),
    ("ask-closed-draft-photos", |s| show(s, Picture::Photos)),
    ("ask-closed-draft-words", |s| show(s, Picture::Words)),
    ("ask-closed-draft-photos-alone", |s| {
        show(s, Picture::PhotosAlone)
    }),
    ("ask-closed-draft-answer", |s| show(s, Picture::Answer)),
    ("ask-closed-draft-sent", |s| show(s, Picture::Sent)),
    ("ask-closed-draft-discard", |s| show(s, Picture::Discard)),
    ("ask-closed-draft-long", |s| show(s, Picture::Long)),
    ("ask-closed-draft-again", |s| show(s, Picture::Again)),
    ("ask-closed-draft-form", |s| form(s, false)),
    ("ask-closed-draft-form-box", |s| form(s, true)),
    ("ask-closed-draft-list", list),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    /// The question is still open, with the words and pictures that
    /// [`Self::Photos`] shows once it closed.
    Before,
    /// It closed with words and two pictures in the box.
    Photos,
    Words,
    PhotosAlone,
    /// It closed while the person wrote an answer in their own words.
    Answer,
    Sent,
    /// Discard asks first.
    Discard,
    /// A narrow dialog and a long name.
    Long,
    /// Opened again later from the list of closed questions.
    Again,
}

const WORDS: &str = "Before I pick one: does the upper route still pass the old \
    observatory? The first picture shows the turn I mean, and the second the \
    sign that points the wrong way.";

/// Writes `words` in field `field` of ask `id`, as typing does.
fn write(s: &mut App, id: &str, field: &str, words: &str) {
    let window = s.windows.first_id();
    super::field_editor(s, window, id, field)
        .after
        .insert(words);
    super::keep_field(s, window, id, field);
}

/// Question `id` leaves the list, as it does when its Fonso closes it.
fn leaves(s: &mut App, id: &str) {
    s.model.asks.retain(|ask| ask.id != id);
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    let mut ask = scenes::long_ask(s, 0);
    ask.thread.truncate(2);
    ask.answer_photos = true;
    let id = ask.id.clone();
    if picture == Picture::Long {
        if let Some(agent) = s.model.agents.iter_mut().find(|row| row.id == ask.agent) {
            agent.name = "ObservatoryAccessibilityAndWayfindingReviewCoordinator".into();
        }
        s.panes.ask_dialog.layout = AskLayout::default().with_width(620.);
    }
    let closed = ask.clone();
    s.model.asks.push(ask);
    super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    match picture {
        Picture::PhotosAlone => {}
        Picture::Answer => write(s, &id, ANSWER, "Send it, but leave the lakeside path out."),
        _ => write(s, &id, ASKED, WORDS),
    }
    if !matches!(picture, Picture::Words | Picture::Answer) {
        scenes::stage_question_photos(s, &id);
    }
    if picture == Picture::Before {
        return;
    }
    leaves(s, &id);
    closed_draft::settle(s, s.windows.first_id());
    match picture {
        Picture::Sent => closed_draft::picture_sent(s, Slot::Question),
        Picture::Discard => closed_draft::picture_discarding(s, Slot::Question),
        Picture::Again => {
            closed_draft::close(s, &id);
            s.close_dialog(s.windows.first_id());
            scenes::closed_record(s, closed, None, true);
        }
        _ => {}
    }
}

/// A form that closed with answers and pictures in it; `asking` as well
/// with a question half written in the box beside it.
fn form(s: &mut App, asking: bool) {
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Form);
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let id = opened.id.clone();
    let written: Vec<String> = opened
        .taken
        .form
        .iter()
        .flat_map(|form| &form.questions)
        .filter(|question| matches!(question.kind, QuestionKind::Text | QuestionKind::LongText))
        .filter_map(super::field_name)
        .collect();
    for (field, words) in written.iter().zip([
        "The upper path, past the red gate.",
        "Two guides, and one of them should know the short way down.",
    ]) {
        super::replace_field(s, &id, field, words);
    }
    scenes::stage_photos(s, &id, ANSWER);
    if asking {
        write(s, &id, ASKED, "Which of the two gates opens first?");
    }
    leaves(s, &id);
}

/// The Asks pane's Closed list, where one question keeps a draft.
fn list(s: &mut App) {
    if !s.sample() {
        return;
    }
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    let now = s.model.now;
    let row =
        |id: &str, question: &str, outcome: &str, answer: Option<&str>, hours: i64| ClosedAsk {
            id: id.into(),
            question: question.into(),
            outcome: outcome.into(),
            answer: answer.map(str::to_owned),
            closed_at: now - hours * 3_600_000,
            ..ClosedAsk::default()
        };
    s.model.closed_asks.insert(
        agent.clone(),
        vec![
            row(
                "ask_kept",
                "Should the observatory send out this month\u{2019}s map, or keep it for another round of review?",
                "dismissed",
                None,
                1,
            ),
            row(
                "ask_done",
                "Which paper should the printed map use?",
                "answered",
                Some("The heavier one, it survives rain."),
                5,
            ),
        ],
    );
    s.drafts.set_text(
        &alfonso_core::drafts::ask_key("ask_kept", ASKED),
        WORDS.into(),
    );
    s.show_pane_alone(agent, crate::views::Component::Asks);
    crate::panes::asks::scene_closed(s, 2);
}
