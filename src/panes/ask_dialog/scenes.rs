//! Sample ask conversations, files and photo tiles for off-screen pictures.

use alfonso_core::model::{
    Answered, Ask, AskOption, Attached, Attachment, ClosedAsk, Closing, Question, QuestionKind,
    ThreadEntry,
};
use alfonso_core::panes::ask_dialog::{self as rules, AskLayout, photos};

use super::{ANSWER, Dialog};
use crate::{AskScene, Scene as NamedScene, ask_scene, chat::files, state::App};

pub(crate) const SERIF_SCENES: &[NamedScene] = &[
    ("serif-chat-open-ask", chat_open_ask_for_serif),
    ("ask-serif-languages", ask_serif_languages),
];

/// A chat pane on its own with an open question card standing in full, beside
/// the answered ask that follows it.
fn chat_open_ask_for_serif(s: &mut App) {
    if !s.sample() {
        return;
    }
    let Ok(mut sample) = crate::chat::sample::named("asks") else {
        return;
    };
    let Some(last) = sample
        .items
        .iter()
        .position(|item| matches!(item, crate::chat::items::Item::Ask(card) if card.id == "a2"))
    else {
        return;
    };
    sample.items.truncate(last + 1);
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|a| a.id.clone())
    else {
        return;
    };
    s.show_alone(agent.clone());
    let chat = crate::chat::pane::Chat::from_sample(sample, crate::chat::levels::Level::Everything);
    s.put_chat(&agent, chat);
}

/// The ask dialog over the Needs place, with a question holding Turkish,
/// Polish, Greek and Cyrillic words side by side.
fn ask_serif_languages(s: &mut App) {
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Plain);
    let Some(ask) = s.model.asks.last_mut() else {
        return;
    };
    ask.q = "Which wording should the sign show — Turkish ‘Şeker, ılık su’ (ğ, ı, İ, ş), Polish ‘Źródło i światło’ (ą, ć, ł, ś, ź, ż), Greek ‘Καλημέρα κόσμε’ (ά, έ, ή, ώ, ς) or Russian ‘Привет, ёлка и соль’ (ё, ж, и, л, с)?"
        .into();
    let id = ask.id.clone();
    s.close_dialog(s.windows.first_id());
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

pub(crate) const APPROVAL_SCENES: &[crate::Scene] = &[
    ("approval-flow-explanation-cut", cut_flow_explanation),
    ("approval-preview", email_preview),
    ("approval-typed-sudo", typed_sudo),
    ("approval-consent-dry-run", |s| consent_dry_run(s, false)),
    ("approval-consent-dry-run-details", |s| {
        consent_dry_run(s, true)
    }),
];

/// Which pinned card the sample opens.
#[derive(Clone, Copy)]
pub(crate) enum ApprovalScene {
    Ordinary,
    Danger,
    Typed,
    Vault,
    VaultBatch,
    Long,
    Flow,
    FlowUpdate,
    /// Cingulate's browser consent card, from its sample replies in
    /// fixtures/consent-phone-v1: an ordinary card, without the flow and
    /// package layout, carrying a preview of what it will send.
    Consent,
}

pub(crate) enum Scene {
    Answer,
    Form,
    Refused,
    Wide,
    Narrow,
    Split,
    Long,
}

pub(crate) fn show(s: &mut App, scene: Scene) {
    if !s.sample() {
        return;
    }
    let form = matches!(scene, Scene::Form);
    ask_scene(
        s,
        if form {
            AskScene::Form
        } else {
            AskScene::Plain
        },
    );
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let id = opened.id.clone();
    let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == id) else {
        return;
    };
    ask.answer_photos = true;
    if let Some(form) = &mut ask.form {
        form.questions
            .retain(|question| matches!(question.kind, QuestionKind::Text));
        form.questions.truncate(1);
    } else {
        ask.q = "Should the observatory send out this month’s map, or keep it for another round of review?".into();
        ask.context = Some("Three people walked the route with the new map and marked the turns that could still be clearer. The notes, visitor counts and sign review are together in the packet. Sending it now gives the guides a week to plan their walks before the open day; holding it gives the volunteers more time to check the narrow path near the lake.".into());
        ask.why = Some("The guides will use the selected map to decide how many people to take out together. The narrow path can be left out without changing the rest of the walk.".into());
        ask.scope = Some(
            "The observatory’s printed trail map and the notes for the volunteer guides.".into(),
        );
        ask.default = Some("Keep the current map".into());
        ask.options = [
            "Send the new map",
            "Send it without the lakeside path",
            "Keep the current map",
        ]
        .into_iter()
        .enumerate()
        .map(|(at, label)| AskOption {
            label: label.into(),
            grant: false,
            rec: at == 0,
            id: None,
            danger: false,
            detail: None,
        })
        .collect();
    }
    if matches!(scene, Scene::Long) {
        ask.q = format!(
            "Could we keep this title legible when the column is narrow? {}",
            "LongUnbrokenTitle".repeat(8)
        );
        ask.why = Some(format!(
            "Why it matters: {}",
            "LongUnbrokenReason".repeat(8)
        ));
    }
    let agent = ask.agent.clone();
    if matches!(scene, Scene::Long)
        && let Some(agent) = s.model.agents.iter_mut().find(|row| row.id == agent)
    {
        agent.name = "LongUnbrokenAskerName".repeat(12);
    }
    super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    let count = match scene {
        Scene::Form => 1,
        Scene::Refused => 4,
        _ => 3,
    };
    let staged = (0..count)
        .map(|at| {
            let name = if matches!(scene, Scene::Long) {
                format!("{at}{}.png", "LongUnbrokenPhotoName".repeat(8))
            } else {
                format!("Photo {}.png", at + 1)
            };
            let file = photos::stage(&name, image(at)).expect("the scene draws a small picture");
            files::scene_picture(s, &file);
            file
        })
        .collect();
    s.panes
        .ask_dialog
        .kept
        .entry((id, ANSWER.into()))
        .or_default()
        .staged = staged;
    let layout = AskLayout::default();
    s.panes.ask_dialog.layout = match scene {
        Scene::Wide => layout.with_width(rules::WIDEST),
        Scene::Narrow => layout.with_width(rules::NARROWEST),
        Scene::Split => layout.with_right(0.5 - 2. * rules::SHARE_STEP),
        Scene::Long => layout.with_width(rules::TWO_COLUMNS),
        _ => layout,
    };
    if matches!(scene, Scene::Refused)
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog
    {
        opened.exchange.failure = Some(photos::TOO_MANY.into());
    }
}

/// The ask dialog as wide as the window allows, with the attached file's
/// column taking most of it, as a person who reads a long document beside
/// an ask sets it.
pub(crate) fn widen_for_reading(s: &mut App) {
    s.panes.ask_dialog.layout = AskLayout::default()
        .with_width(rules::WIDEST)
        .with_right(rules::RIGHT_MOST - rules::SHARE_STEP);
}

/// Sets the ask dialog's width and the share of its columns, for tests.
#[cfg(test)]
pub(crate) fn lay_out(s: &mut App, layout: AskLayout) {
    s.panes.ask_dialog.layout = layout;
}

/// The sample question opened again after its answer was refused while it
/// was closed.
pub(crate) fn refused_while_closed(s: &mut App) {
    refused_answer(s);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        let failure = &mut opened.exchange.failure;
        *failure = failure.as_deref().map(rules::answer::not_sent);
    }
}

pub(crate) fn refused_answer(s: &mut App) {
    use alfonso_core::wire::{Op, asks};
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Plain);
    let refusal = serde_json::from_value(serde_json::json!({
        "code": "zz_unknown_code", "message": "A made-up refusal"
    }))
    .expect("a written refusal");
    let refused = asks::send_outcome(
        Op::CoreAskAnswer,
        Err(subc_client_rs::CallError::Module(refusal)),
    )
    .unwrap_err();
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.exchange.failure = Some(refused.reason);
    }
}

/// The sample question after this computer refused its Dismiss as an
/// operation it doesn't know: an older Agent Coordination.
pub(crate) fn dismiss_refused_here(s: &mut App) {
    use alfonso_core::wire::{Op, asks};
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Plain);
    let refusal = serde_json::from_value(serde_json::json!({
        "code": "unknown_method", "message": "unknown method 'ask.resolve_user_ask_checked'"
    }))
    .expect("a written refusal");
    let refused = asks::send_outcome(
        Op::CoreAskDismissChecked,
        Err(subc_client_rs::CallError::Module(refusal)),
    )
    .unwrap_err();
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.exchange.failure = Some(refused.reason);
    }
}

/// The sample question listed by a paired computer called `name`, whose
/// catalog lacks the checked Dismiss: Dismiss is turned off and the foot
/// says why.
pub(crate) fn dismiss_withheld_paired(s: &mut App, name: &str) {
    use alfonso_core::wire::asks::Pending;
    use alfonso_core::wire::computers::{Device, Inventory};
    use alfonso_core::wire::snapshot::Update;
    const SHED: &str = "shed-fingerprint";
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Plain);
    s.data.scene_paired(SHED);
    s.data.computers.inventory = Some(Inventory {
        fingerprint: None,
        name: None,
        unpaired_hub: None,
        local_network_refused: false,
        devices: vec![Device {
            fingerprint: SHED.into(),
            name: Some(name.into()),
            platform: None,
            class: "computer".into(),
            trust: None,
            tunnel: "established".into(),
            carrier: None,
            last_seen: None,
            shares: None,
            remote_pairing: None,
            vault_held: None,
            pairing_release_build: None,
            proof: None,
            hub_conflict: None,
            ..Device::default()
        }],
        ..Inventory::default()
    });
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let id = opened.id.clone();
    let Some(ask) = s.model.asks.iter().find(|ask| ask.id == id).cloned() else {
        return;
    };
    let row = Pending {
        asker_agent: Some(ask.agent.clone()),
        ask,
        hire_decision: None,
        asker_session: None,
        head_agent: None,
        settled: false,
        deliver: None,
        revision: 1,
        reply_deliver: Vec::new(),
        revision_deliver: None,
        review_notice: None,
    };
    crate::shown::Shown::apply(&mut s.data.asks, |held| {
        held.apply_there(
            SHED,
            Update::All {
                rows: vec![row],
                at: None,
            },
        );
        true
    });
    crate::source::dismiss_offers::scene_lacks(&mut s.data, SHED);
    let at = s.data.ask_at(&id);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.write_at = Some(at);
    }
}

/// The names list at the caret of a sample question, before anyone picks a name.
pub(crate) fn names(s: &mut App, long: bool) {
    if !s.sample() {
        return;
    }
    if long {
        show(s, Scene::Long);
    } else {
        ask_scene(s, AskScene::Plain);
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    crate::composer_mentions::scene(
        s,
        crate::composer_mentions::BoxAt::Ask {
            ask: opened.id.clone(),
            field: super::MentionField::Question,
        },
        Some("Could @"),
    );
}

/// A question with a quote in the sample, never a send or a saved draft.
pub(crate) fn quote(s: &mut App) {
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Plain);
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let id = opened.id.clone();
    let which = s.windows.first_id();
    let draft = super::field_editor(s, which, &id, super::ASKED);
    draft.add("The north gate closes before sunset.");
    draft
        .after
        .insert("Can we update the map to show the other entrance?");
    super::publish_field(s, which, &id, super::ASKED);
}

/// A question's answer and clarification boxes with drafts in them.
pub(crate) const QUESTION_DRAFT_SCENES: &[NamedScene] = &[
    ("ask-answer-new-line", answer_new_line),
    (
        "ask-form-clarification-new-line",
        form_clarification_new_line,
    ),
    ("ask-question-three", |s| question_draft(s, false, false)),
    ("ask-question-limit", |s| question_draft(s, true, false)),
    ("ask-question-limit-photos", |s| {
        question_draft(s, true, true)
    }),
    ("ask-question-voice", voice_question),
];

/// A half-written answer with its keyboard hints visible, without sending it.
fn answer_new_line(s: &mut App) {
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Plain);
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let ask = opened.id.clone();
    s.input.plain = alfonso_core::input::KeyChoice::NewLine;
    crate::composer_mentions::scene(
        s,
        crate::composer_mentions::BoxAt::Ask {
            ask,
            field: super::MentionField::OwnWords,
        },
        Some("Yes, but only under two conditions:\n"),
    );
}

fn form_clarification_new_line(s: &mut App) {
    if !s.sample() {
        return;
    }
    ask_scene(s, AskScene::Form);
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let ask = opened.id.clone();
    s.input.plain = alfonso_core::input::KeyChoice::NewLine;
    crate::composer_mentions::scene(
        s,
        crate::composer_mentions::BoxAt::Ask {
            ask,
            field: super::MentionField::Question,
        },
        Some("Could you clarify the retry window?\n"),
    );
}

/// The sample ask's question box recording a voice message.
fn voice_question(s: &mut App) {
    question_draft(s, false, false);
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let id = opened.id.clone();
    let agent = s
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .map(|ask| ask.agent.clone());
    let spot = crate::voice::Spot {
        at: crate::voice::VoiceBox::Ask {
            ask: id,
            answer: false,
        },
        alfonso: agent,
        prefix: super::parts::QUESTION.into(),
        field: super::parts::QUESTION.into(),
    };
    crate::voice::scenes::show(s, spot, Some(crate::voice::scenes::recording()));
}

/// A draft question on the trail-map ask, with a short or overflowing draft.
pub(super) fn question_draft(s: &mut App, long: bool, with_photos: bool) {
    if !s.sample() {
        return;
    }
    let mut ask = long_ask(s, 3);
    ask.answer_photos = with_photos;
    let id = ask.id.clone();
    let seen = ask.thread.last().map(|entry| entry.at_ms);
    show_long(s, ask, rules::WIDTH, seen);
    let mut words = "Is the map final?\nCan we mark the steps?\nWho checks the print?".to_owned();
    if long {
        for line in [
            "",
            "I walked the loop again.",
            "The red gate is easy to find.",
            "The turn by the wall is not.",
            "Can we mark it with an arrow?",
            "",
            "The slope gets steep there.",
            "Could the key show the grade?",
            "The old key only shows steps.",
            "Can we show a rest stop too?",
            "",
            "The guides liked the upper path.",
            "They asked about the benches.",
            "Are both of them still there?",
            "I only saw the one by the gate.",
            "",
            "Should we mark the water tap?",
            "Is it open before ten?",
            "What about the side entrance?",
            "Can we avoid sending people there?",
            "",
            "The PDF looks clear on my phone.",
            "Can we test it on a small screen?",
            "Can someone try a paper copy?",
            "I can bring one in tomorrow.",
            "",
            "One last thing about the legend:",
            "Could we name the meeting place?",
            "It is called the red gate locally.",
            "Would that fit on the map?",
        ] {
            words.push('\n');
            words.push_str(line);
        }
    }
    let which = s.windows.first_id();
    super::field_editor(s, which, &id, super::ASKED)
        .after
        .insert(&words);
    super::publish_field(s, which, &id, super::ASKED);
    if with_photos {
        stage_question_photos(s, &id);
    }
}

pub(super) fn stage_question_photos(s: &mut App, id: &str) {
    stage_photos(s, id, super::ASKED);
}

/// Two pictures ready to go with field `field` of ask `id`.
pub(super) fn stage_photos(s: &mut App, id: &str, field: &str) {
    let staged = ["Trail marking.png", "Gate sign.png"]
        .into_iter()
        .enumerate()
        .map(|(at, name)| {
            let file = photos::stage(name, image(at)).expect("the scene draws a small picture");
            files::scene_picture(s, &file);
            file
        })
        .collect();
    s.panes
        .ask_dialog
        .kept
        .entry((id.into(), field.into()))
        .or_default()
        .staged = staged;
}

pub(super) const FIRST_NEW: usize = 4;

pub(super) fn clarification(now: i64) -> Vec<ThreadEntry> {
    let dialogue = [
        (
            "user",
            "Can a group use the lakeside gate before opening time?",
        ),
        (
            "agent",
            "The gate is unlocked, but the lakeside path is still muddy after rain.",
        ),
        (
            "user",
            "Would the upper route avoid the mud and still pass the old observatory?",
        ),
        (
            "agent",
            "Yes. The loop adds six minutes and stays wide enough for the whole group.",
        ),
        (
            "agent",
            "I’ve checked the upper route with the guides. The revised map now marks both turns and identifies the steep stretch before the observatory.",
        ),
        ("user", "Thanks. Which note should I give the first group?"),
        (
            "agent",
            "Tell them to meet by the red gate. The printed route and the elevation profile are in the attachments.",
        ),
        ("user", "Does that also work for the afternoon group?"),
        (
            "agent",
            "Yes. We can keep the same route throughout the day.",
        ),
    ];
    // From `FIRST_NEW` on every entry is the agent's, taken in turn from its
    // lines above: a reply the person has written under is not new, so the
    // person's own lines end before the first new one.
    let replies: Vec<&str> = dialogue
        .iter()
        .filter(|(who, _)| *who == "agent")
        .map(|(_, text)| *text)
        .collect();
    let first = replies
        .iter()
        .position(|text| *text == dialogue[FIRST_NEW].1)
        .expect("the first new entry is the agent's");
    (0..25)
        .map(|at| {
            let (who, text) = if at < FIRST_NEW {
                dialogue[at]
            } else {
                ("agent", replies[(first + at - FIRST_NEW) % replies.len()])
            };
            ThreadEntry {
                who: who.into(),
                text: text.into(),
                at_ms: now - (25 - at as i64) * 30_000,
                attachments: Vec::new(),
                delivered_ms: None,
            }
        })
        .collect()
}

/// One conversation at several widths, with the same words and files.
pub(crate) fn long_ask(s: &mut App, files: usize) -> Ask {
    ask_scene(s, AskScene::Plain);
    s.close_dialog(s.windows.first_id());
    let mut ask = s.model.asks.pop().expect("the sample ask");
    ask.q = "Should we publish **the observatory’s revised trail map** before the open day, or give the volunteer guides another week to check the accessible route?\nPlease keep the printed and online editions together.".into();
    ask.context = Some("The guides walked the upper route twice after rain and checked where a group can safely stop. The lakeside branch is shorter but narrows to single file by the old gate. The printed map, elevation profile and field notes give the guides both routes.".into());
    ask.why = Some("A shared route lets the last group leave before the gate closes, without asking the guides to choose while they are walking. The note the printer uses is titled ObservatoryAccessibilityAndWayfindingReview.".into());
    for (option, title) in ask
        .options
        .iter_mut()
        .zip(["Publish the map", "Keep it for another review"])
    {
        option.label = title.into();
    }
    // Keep the printed times identical when the same sample is captured later.
    ask.thread = clarification(1_785_240_000_000);
    let titles = [
        "Trail map.pdf",
        "Route.png",
        "ObservatoryAccessibilityAndWayfindingReview.md",
        "VolunteerGuideLettersAndAnnotatedComments.txt",
        "ViewFromTheUpperSwitchbackAcrossTheLake.png",
        "NotesOnTheOpenDayAndTheRouteAfterHeavyRain.md",
    ];
    let mimes = [
        "application/pdf",
        "image/png",
        "text/markdown",
        "text/plain",
        "image/png",
        "text/markdown",
    ];
    ask.attachments = (0..files)
        .map(|at| Attachment {
            index: at,
            title: titles[at].into(),
            what: Attached::File {
                artifact: format!("observatory-file-{at}"),
                mime: Some(mimes[at].into()),
                bytes: Some(1024 * (at as u64 + 1)),
                source_path: None,
                attached_at_ms: None,
                earlier: Vec::new(),
            },
        })
        .collect();
    ask
}

/// A thread with the size and varied Markdown of a conversation that ran for hours.
#[cfg(test)]
pub(crate) fn busy_thread(s: &mut App) -> Ask {
    let mut ask = long_ask(s, 3);
    let dialogue = std::mem::take(&mut ask.thread);
    ask.thread = (0..155)
        .map(|at| {
            let mut entry = dialogue[at % dialogue.len()].clone();
            if at >= FIRST_NEW {
                entry.who = "agent".into();
            }
            entry.at_ms = 1_785_240_000_000 + at as i64 * 60_000;
            entry.text = format!("{} (route check {})", entry.text, at + 1);
            let detail = "The **upper trail** is open. Check the printed map before leaving the gate, and tell the next guide which path the group took.";
            for _ in 0..(at % 20 + 1) {
                entry.text.push_str("\n\n");
                entry.text.push_str(detail);
            }
            if at % 9 == 8 {
                entry.attachments.push(alfonso_core::model::Photo {
                    artifact_id: format!("observatory-thread-photo-{at}"),
                    title: format!("Trail check {}.png", at + 1),
                    mime: Some("image/png".into()),
                    byte_count: None,
                    width: None,
                    height: None,
                });
            }
            entry
        })
        .collect();
    ask
}

/// An ask whose thread holds a question and its answer, `words`, open in its dialog.
pub(crate) fn answered_by(s: &mut App, words: &str) {
    let mut ask = long_ask(s, 0);
    (ask.why, ask.scope, ask.context) = (None, None, None);
    ask.thread.truncate(2);
    ask.thread[0].text = "What do the four of them cost?".into();
    ask.thread[1].text = words.to_owned();
    show_long(s, ask, 1_600., None);
}

/// An ask that says why it is asked in `words`, open in its dialog.
pub(crate) fn explained_by(s: &mut App, words: &str) {
    let mut ask = long_ask(s, 0);
    (ask.why, ask.scope) = (None, None);
    ask.thread.clear();
    ask.context = Some(words.to_owned());
    show_long(s, ask, 1_600., None);
}

pub(crate) fn show_long(s: &mut App, ask: Ask, width: f32, seen: Option<i64>) {
    let id = ask.id.clone();
    s.model.asks.push(ask);
    s.panes.ask_dialog.layout = AskLayout::default().with_width(width);
    assert!(super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.seen = seen;
    }
}

fn thread(s: &mut App, width: f32, files: usize, at_top: bool) {
    if !s.sample() {
        return;
    }
    let ask = long_ask(s, files);
    let seen = ask.thread[FIRST_NEW - 1].at_ms;
    show_long(s, ask, width, Some(seen));
    if at_top && let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog {
        opened.opening.set(false);
    }
}

pub(crate) fn conversation(s: &mut App, two: bool, at_top: bool) {
    thread(s, if two { rules::WIDTH } else { 740. }, 3, at_top);
}

pub(crate) fn overflow(s: &mut App) {
    thread(s, rules::NARROWEST, 6, false);
}

/// The same set of files for the narrow and wide strip pictures.
pub(crate) fn chip_strip(s: &mut App, width: f32, form: bool) {
    if !s.sample() {
        return;
    }
    let mut ask = long_ask(s, 3);
    ask.attachments.clear();
    for at in 0..13 {
        let (subject, ext, mime) = if at % 2 == 0 {
            ("Trail", "png", "image/png")
        } else {
            ("Notes", "md", "text/markdown")
        };
        ask.attachments.push(Attachment {
            index: at,
            title: if at == 12 {
                format!("{subject}ObservatoryAccessibilityAndWayfindingReview.{ext}")
            } else {
                format!("{subject} {:02}.{ext}", at + 1)
            },
            what: Attached::File {
                artifact: format!("observatory-trail-file-{at}"),
                mime: Some(mime.into()),
                bytes: Some(1024 * (at as u64 + 1)),
                source_path: None,
                attached_at_ms: None,
                earlier: Vec::new(),
            },
        });
    }
    if form {
        ask_scene(s, AskScene::Form);
        s.close_dialog(s.windows.first_id());
        ask.form = s.model.asks.pop().expect("the sample form").form;
        if let Some(agent) = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == ask.agent)
        {
            agent.name = "ObservatoryAccessibilityAndWayfindingReviewCoordinator".into();
        }
    }
    let seen = ask.thread[FIRST_NEW - 1].at_ms;
    show_long(s, ask, width, Some(seen));
    s.panes.ask_dialog.layout = s.panes.ask_dialog.layout.with_right(rules::RIGHT_MOST);
}

pub(super) fn closed_record(s: &mut App, ask: Ask, at: Option<usize>, land: bool) {
    use crate::chat::items::{Opens, ThreadPlace};

    let row = ClosedAsk {
        id: ask.id.clone(),
        question: ask.q.clone(),
        outcome: "dismissed".into(),
        answer: None,
        closed_at: s.model.now,
        ..ClosedAsk::default()
    };
    if let Some(at) = at {
        s.model
            .closed_asks
            .entry(ask.agent.clone())
            .or_default()
            .push(row.clone());
        super::open_at_from_chat(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &ask.agent,
            &Opens {
                ask: row.id.clone(),
                outcome: row.outcome.clone(),
                answer: None,
                closed_at: row.closed_at,
            },
            &row.question,
            ThreadPlace {
                text: Some(ask.thread[at].text.clone()),
                position: None,
                at_ms: ask.thread[at].at_ms,
            },
        );
    } else {
        super::open_closed(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &ask.agent,
            &row,
        );
    }
    if land {
        let closing = Closing::Dismissed {
            at: row.closed_at,
            note: None,
        };
        super::land_closed(s, &row.id, Ok(Some((ask, closing))));
    }
}

pub(crate) fn closed_thread(s: &mut App, below: bool) {
    if !s.sample() {
        return;
    }
    let ask = long_ask(s, 3);
    s.panes.ask_dialog.layout = AskLayout::default().with_width(740.);
    closed_record(s, ask, below.then_some(FIRST_NEW), true);
}

pub(super) fn with_approval_explanation(s: &mut App) -> Ask {
    let id = crate::approval_sample(s, crate::ApprovalScene::Long);
    s.data.approvals.cards.get_mut(&id).expect("the sample approval card").explanation =
        Some(alfonso_core::wire::consent::AuthorText {
            label: "Context".into(),
            text: "The editor opens a local preview so the captions and page breaks can be checked before the storyboard goes to the printer. It uses the current export and does not change the original storyboard. ".repeat(36),
        });
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    s.model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .expect("the sample approval")
        .clone()
}

pub(crate) fn approval_explanation(s: &mut App) {
    if s.sample() {
        let ask = with_approval_explanation(s);
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &ask.id,
        );
    }
}

pub(crate) const CUT_FLOW_EXPLANATION: &str = "Count the jobs waiting in the main queue.\nCompare the count with the last reading.\nLeave a note when the total changes.\nKeep the last count if the queue cannot be reached.\nCheck again on the next scheduled run.";

fn cut_flow_explanation(s: &mut App) {
    let id = crate::approval_sample(s, ApprovalScene::Flow);
    s.data
        .approvals
        .cards
        .get_mut(&id)
        .unwrap()
        .explanation
        .as_mut()
        .unwrap()
        .text = CUT_FLOW_EXPLANATION.into();
    super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

/// What an email write would send, in the shape Plexus gives a card's
/// preview: each of the write's arguments by name, one after another.
pub(crate) const LONG_EMAIL: &str = "body: Hi Dana,\n\nThanks for walking the new trail map with us on Saturday. The guides marked three turns that could still be clearer, and the volunteers would like one more week to check the narrow path near the lake before the open day.\n\nWe can send the map as it is, with a note on the lakeside path, or print it without that stretch and add it back once it is checked. Either way the guides would have the final copy by Thursday, so they can plan their walks.\n\nThe visitor counts and the sign review are in the packet. Let me know which you prefer and I will send it to the printer the same afternoon.\n\nThanks,\nSam\nsubject: Trail map for the open day\nto: dana@example.org";

/// The pinned card with a preview, made to send a long email.
pub(super) fn with_email_preview(s: &mut App) -> String {
    let id = crate::approval_sample(s, ApprovalScene::Consent);
    let card = s
        .data
        .approvals
        .cards
        .get_mut(&id)
        .expect("the sample approval card");
    card.prompt = "Send this email from your work account?".into();
    card.requester = "Plexus".into();
    card.target = Some("dana@example.org".into());
    card.target_kind = None;
    card.facts = vec![("Action".into(), "Send email".into())];
    card.preview = Some(alfonso_core::wire::consent::Preview {
        label: "Will send".into(),
        text: LONG_EMAIL.into(),
    });
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    id
}

fn email_preview(s: &mut App) {
    let id = with_email_preview(s);
    super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

/// The recorded card that asks for the password a command needs.
fn typed_sudo(s: &mut App) {
    let reply = include_bytes!(
        "../../../fixtures/local-secret-cards-served-v1.3/sudo-typed-desktop-get-pending.json"
    );
    // The recording's placeholders, in the words of the sample's own people.
    let mut said = String::from_utf8(reply.to_vec()).expect("a recorded reply");
    for (recorded, sample) in [
        ("\"ALF\"", "\"Clio\""),
        ("fake-computer", "studio"),
        ("for alice", "for ada"),
        ("outside AFT\u{27}s sandbox", "outside the sandbox"),
        ("-- id\"", "-- apt-get install cups\""),
        ("/work/project", "/home/ada/bakery-orders"),
        (
            "Inspect the fake deployment",
            "Install the printer service for the order slips",
        ),
        (
            "The fake change succeeds",
            "The kitchen printer appears in the list",
        ),
        ("\"unknown\"", "\"yes\""),
    ] {
        said = said.replace(recorded, sample);
    }
    let mut record: serde_json::Value = serde_json::from_str(&said).expect("a recorded reply");
    if let Some(result) = record.get_mut("result") {
        record = result.take();
    }
    record["createdAtMs"] = s.model.now.into();
    record["expiresAtMs"] = (s.model.now + 600_000).into();
    super::sandbox_scenes::install(s, &record);
}

/// Cingulate's browser consent card with a dry run and the code it would run.
/// No ordinary card in the sample replies under fixtures/ carries either, so
/// both are set here in memory, with made-up words; one line holds a long
/// address with no break in it, to show that the dry run's lines wrap.
/// `details` opens Details and the source inside it.
fn consent_dry_run(s: &mut App, details: bool) {
    use alfonso_core::wire::consent::{DryRun, Source};

    let id = crate::approval_sample(s, ApprovalScene::Consent);
    let card = s.data.approvals.cards.get_mut(&id).unwrap();
    card.dry_run = Some(DryRun::Structured {
        summary: "Opening the page in a private tab worked; nothing was signed in.".into(),
        would: vec![
            "Would read https://docs.example.org/reference/configuration/AdvancedOptionsForSelfHostedDeployments".into(),
            "Would copy the page’s text, without its pictures".into(),
        ],
        problems: vec!["The page asked to show notifications, and was refused".into()],
    });
    card.source = Some(Source {
        language: Some("python".into()),
        text: "page = browser.open(\"https://docs.example.org/reference/configuration\")\nprint(page.text)".into(),
    });
    super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    if details {
        super::picture_approval_folds(s, crate::state::SCENE, true, false);
    }
}

fn image(at: usize) -> Vec<u8> {
    let drawing = match at {
        0 => {
            r##"<path fill="#f3efe2" d="M0 0h64v64H0z"/><path fill="none" stroke="#838da1" d="M0 13h64m-64 8h64m-64 8h64m-64 8h64m-64 8h64m-64 8h64"/>"##
        }
        1 => {
            r##"<path fill="#222637" d="M0 0h64v64H0z"/><path fill="none" stroke="#65a1d3" stroke-width="5" d="M10 64V29m8 35V34m8 30V48m8 16V43"/><path fill="none" stroke="#c59e8b" stroke-width="5" d="M42 64V51m8 13V25m8 39V39"/>"##
        }
        2 => {
            r##"<path fill="#f8f7f3" d="M0 0h64v64H0z"/><circle fill="#e15e48" cx="32" cy="32" r="21"/><path fill="#ffffff" d="M27 27h10v10H27z"/>"##
        }
        _ => {
            r##"<path fill="#d0dfdf" d="M0 0h64v64H0z"/><path fill="#4a7863" d="M0 64V46l16-19 16 17 17-29 15 26v23z"/>"##
        }
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">{drawing}</svg>"#
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
    let mut raster = resvg::tiny_skia::Pixmap::new(64, 64).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut raster.as_mut(),
    );
    raster.encode_png().unwrap()
}

#[derive(Clone, Copy)]
pub(crate) enum ThreadPhotos {
    Pictures,
    Waiting,
    Mixed,
    Sending,
    Closed,
    LongNames,
}

/// Synthetic route cards and landscape swatches, not files from an actual ask.
pub(crate) fn thread_photos(s: &mut App, scene: ThreadPhotos) {
    use alfonso_core::model::Photo;

    if !s.sample() {
        return;
    }
    let mut ask = long_ask(s, 0);
    ask.q = "Should we publish the observatory’s revised trail map before the open day, or give the volunteer guides another week to check the accessible route?".into();
    ask.context = None;
    ask.why = None;
    ask.scope = None;
    ask.thread.truncate(2);
    ask.thread[0].text = "Which of these should go on the printed route card?".into();
    ask.thread[1].text = "Use the portrait one and this new key to the trail.".into();
    ask.thread[0].at_ms = s.model.now - 120_000;
    ask.thread[1].at_ms = s.model.now - 60_000;
    let files = (0..4).map(preview_image).collect::<Vec<_>>();
    let photo = |at: usize, file: &alfonso_core::attachments::Staged| Photo {
        artifact_id: format!("route-card-{at}"),
        title: file.name.clone(),
        mime: Some(file.mime.clone()),
        byte_count: Some(file.bytes.len() as u64),
        width: None,
        height: None,
    };
    let mut pointers: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(at, file)| photo(at, file))
        .collect();
    let layout = AskLayout::default();
    if matches!(scene, ThreadPhotos::LongNames) {
        ask.q = format!(
            "{}?",
            "ObservatoryAccessibilityAndWayfindingReview".repeat(8)
        );
        ask.why = Some("GuideNotesForTheUpperSwitchbackAfterRain".repeat(8));
        if let Some(agent) = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == ask.agent)
        {
            agent.name = "CartographerAndOpenDayCoordinator".repeat(8);
        }
        s.panes.ask_dialog.layout = layout.with_width(rules::TWO_COLUMNS);
    } else {
        s.panes.ask_dialog.layout = layout;
    }
    let id = ask.id.clone();
    match scene {
        ThreadPhotos::Sending => ask.thread.clear(),
        ThreadPhotos::Closed => {
            ask.thread.clear();
            ask.answer = Some("Use the landscape and portrait together.".into());
            ask.answer_attachments = pointers[..2].to_vec();
        }
        ThreadPhotos::Mixed | ThreadPhotos::LongNames => {
            pointers[1].title = if matches!(scene, ThreadPhotos::LongNames) {
                format!(
                    "{}.pdf",
                    "VolunteerGuideLettersAndAnnotatedComments".repeat(8)
                )
            } else {
                "Guide’s notes.pdf".into()
            };
            pointers[1].mime = Some("application/pdf".into());
            pointers[2].title = "Missing view.png".into();
            ask.thread[0].attachments = pointers[..3].to_vec();
            ask.thread.truncate(1);
        }
        ThreadPhotos::Pictures | ThreadPhotos::Waiting => {
            ask.thread[0].attachments = pointers[..3].to_vec();
            ask.thread[1].attachments = pointers[3..].to_vec();
        }
    }
    if matches!(scene, ThreadPhotos::Closed) {
        closed_record(s, ask.clone(), None, false);
        let closing = Closing::Answered {
            at: s.model.now,
            delivered: true,
        };
        super::land_closed(s, &id, Ok(Some((ask, closing))));
    } else {
        s.model.asks.push(ask);
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    }
    let now = s.model.now;
    let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    match scene {
        ThreadPhotos::Waiting => {}
        ThreadPhotos::Sending => {
            opened.pending = Some(("Can you check these two routes?".into(), 0, now));
            opened.exchange.start(false);
            opened.follow_send.set(true);
            opened
                .thread_photos
                .scene_pending(files.into_iter().take(2).collect());
        }
        ThreadPhotos::Closed | ThreadPhotos::Pictures => {
            for (pointer, file) in pointers.into_iter().zip(files) {
                opened
                    .thread_photos
                    .scene_stored(&pointer.artifact_id, Some(file));
            }
        }
        ThreadPhotos::Mixed | ThreadPhotos::LongNames => {
            opened
                .thread_photos
                .scene_stored(&pointers[0].artifact_id, files.into_iter().next());
            opened
                .thread_photos
                .scene_stored(&pointers[2].artifact_id, None);
        }
    }
}

pub(crate) fn preview_image(at: usize) -> alfonso_core::attachments::Staged {
    use alfonso_core::attachments::Staged;
    let (w, h, top, bottom, line) = match at {
        0 => (180, 96, [237, 217, 177], [168, 105, 75], [105, 71, 94]),
        1 => (92, 144, [197, 222, 233], [87, 135, 155], [244, 217, 123]),
        2 => (164, 84, [237, 200, 219], [145, 107, 166], [111, 93, 142]),
        _ => (136, 76, [208, 224, 193], [128, 165, 111], [244, 232, 172]),
    };
    let mut raster = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
    let mut noise = 51_120_743_u32;
    for y in 0..h {
        for x in 0..w {
            let hill = h / 2 + (x / 3).abs_diff(w / 6) % (h / 3);
            let rgb = if x.abs_diff(w / 2 + (h - y) / 4) < 3 && y >= h / 3 {
                line
            } else if y >= hill {
                bottom
            } else {
                top
            };
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let tint = if at == 1 {
                (noise >> 27) as i32 - 16
            } else {
                0
            };
            let at = 4 * (y * w + x) as usize;
            for (dst, src) in raster.data_mut()[at..at + 3].iter_mut().zip(rgb) {
                *dst = (src + tint).clamp(0, 255) as u8;
            }
            raster.data_mut()[at + 3] = 255;
        }
    }
    let bytes = raster.encode_png().unwrap();
    if at == 1 {
        let jpeg = photos::stage("Portrait.png", bytes).unwrap();
        assert_eq!(jpeg.mime, "image/jpeg");
        jpeg
    } else {
        let name = [
            "Western ridge.png",
            "",
            "Lakeside gate.png",
            "Trail key.png",
        ][at.min(3)];
        Staged {
            name: name.into(),
            mime: "image/png".into(),
            bytes: bytes.into(),
        }
    }
}

/// The pinned form after an earlier round: its first question answered with
/// a long question and a long answer, and the agent's recommendation taken
/// for the second, so the Earlier answers card has to wrap both.
pub(crate) fn form_after_a_round(s: &mut App) {
    ask_scene(s, AskScene::Form);
    let Some(form) = s.model.asks.last_mut().and_then(|ask| ask.form.as_mut()) else {
        return;
    };
    let mut answered: Vec<Question> = form.questions.drain(..2).collect();
    answered[0].title = "What happens to an order placed while the shop is closing?".into();
    if let QuestionKind::Single(options) = &mut answered[0].kind {
        options[0].label = "It waits, then prints by itself".into();
    }
    let first = match &answered[0].kind {
        QuestionKind::Single(options) => serde_json::Value::String(options[0].id.clone()),
        _ => serde_json::Value::Null,
    };
    let second = answered[1].recommended.clone().unwrap_or_default();
    form.earlier = vec![
        (
            answered.remove(0),
            Answered {
                value: first,
                recommended: false,
            },
        ),
        (
            answered.remove(0),
            Answered {
                value: second,
                recommended: true,
            },
        ),
    ];
}
