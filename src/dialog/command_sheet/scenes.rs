//! Pinned Occipital replies for pictures of the list and sheet, with writes off.

use std::time::Instant;

use alfonso_core::panes::command_sheet as rules;
use alfonso_core::wire::commands::{self, Arg, ErrorBody, Failure, ListReply, Subject};
use alfonso_core::wire::summarizer::{Cause, Ended, How, State, Summarizer, WaitOn, Wrapup};
use alfonso_core::wire::transcript::{Key, Readable};
use serde_json::json;

use super::{Dialog, open, open_with_rest, opened_mut};
use crate::composer_mentions::{self, BoxAt};
use crate::state::App;

pub(super) const DETAILS: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/02-details-opencode2.json");
pub(super) const LIST: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/14-list-opencode2.json");
pub(super) const FLUSH: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/06-preview-flush.json");
pub(super) const UNAVAILABLE: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/13-preview-flush-unavailable.json");
pub(super) const STATUS: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/07-preview-status.json");
pub(super) const AFT: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/16-preview-aft-status-opencode2.json");
pub(super) const WRAPUP: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/19-preview-wrapup-opencode2.json");
pub(super) const DONE: &[u8] =
    include_bytes!("../../../fixtures/phone-commands-v4/11-run-flush-scheduled.json");

pub(crate) enum Scene {
    Slash,
    Narrowed,
    SlashArgument,
    Prefilled,
    ReadOnly,
    Aft,
    Setting,
    Hold,
    Holding,
    Answered,
    Refused,
    Unavailable,
    Palette,
    PaletteTyped,
    Long,
}

pub(super) fn chat(s: &mut App) -> (String, Key, u64) {
    let agent = crate::dialog::agent_scenes::agent(s, true);
    *s.windows.scene_mut().focus = agent.clone();
    s.show_alone(agent.clone());
    let chat = s.data.chat_of(&agent).expect("the sample session");
    let page = crate::chat::scenes::quote_page();
    crate::chat::scenes::hold_page(s, &chat, &page);
    let pane = s
        .windows
        .scene()
        .view
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| component.is_chat())
        .unwrap()
        .0;
    (agent, chat, pane)
}

pub(super) fn listed(s: &mut App, chat: &Key, list: ListReply) -> Subject {
    let all = &mut s.data.commands.all;
    let now = Instant::now();
    let details = commands::decode_subject(DETAILS).unwrap().unwrap();
    let subject = Subject::session(details.clone());
    let lookup = all.subject_request(chat, Readable::Ready, now).unwrap();
    all.begin_subject(&lookup);
    all.apply_subject(&lookup, Ok(Some(details)), now);
    let request = all.list_request(&subject, now).unwrap();
    all.begin_list(&request);
    all.apply_list(&request, Ok(list), now);
    subject
}

fn recorded_preview(module: &str, id: &str) -> Option<&'static [u8]> {
    Some(match (module, id) {
        ("aft", "status") => AFT,
        ("magic-context", "flush") => FLUSH,
        ("magic-context", "status") => STATUS,
        ("magic-context", "wrapup") => WRAPUP,
        _ => return None,
    })
}

#[cfg(test)]
pub(super) fn preview(
    s: &mut App,
    params: &commands::AppPreviewRequest,
    answer: commands::Preview,
) {
    let all = &mut s.data.commands.all;
    all.invalidate(&params.subject);
    let now = all.preview(params).map_or_else(
        || Instant::now() - commands::PREVIEW_INTERVAL,
        |held| held.started() + commands::PREVIEW_INTERVAL,
    );
    let request = all.preview_request(params, now).unwrap();
    all.begin_preview(&request, now);
    all.apply_preview(&request, Ok(answer));
}

pub(crate) fn draw(s: &mut App, scene: Scene) {
    s.windows.scene_mut().gate.look_only();
    let (agent, chat, pane) = self::chat(s);
    let mut list = commands::decode_list(LIST).unwrap();
    let mut module = "magic-context".to_string();
    let id = match scene {
        Scene::ReadOnly | Scene::Aft => "status",
        Scene::Setting | Scene::Prefilled => "wrapup",
        _ => "flush",
    };
    if matches!(scene, Scene::Aft) {
        module = "aft".into();
    }
    if matches!(scene, Scene::Long) {
        let long =
            "AnIntricateNameWithNoSpacesThatShouldNeverPushTheControlsOutsideTheSheet".repeat(2);
        let item = list
            .commands
            .iter_mut()
            .find(|entry| entry.command.id == "flush")
            .unwrap();
        module =
            "a-module-with-an-unusually-long-name-that-still-keeps-the-title-in-its-place".into();
        item.module.clone_from(&module);
        item.command.title = long.clone();
        item.command.args = vec![
            serde_json::from_value::<Arg>(json!({"label":long, "kind":"number", "key":"number"}))
                .unwrap(),
        ];
    }
    let subject = listed(s, &chat, list.clone());
    if matches!(
        scene,
        Scene::Slash
            | Scene::Narrowed
            | Scene::SlashArgument
            | Scene::Palette
            | Scene::PaletteTyped
    ) {
        // Opening the palette refreshes what it holds; land the recorded replies after that.
        if matches!(scene, Scene::Palette | Scene::PaletteTyped) {
            crate::panes::commands::open(s, s.windows.first_id());
            if matches!(scene, Scene::PaletteTyped) {
                crate::panes::commands::scene_query(s, "context");
            }
        } else {
            let query = match scene {
                Scene::Narrowed => "/fl",
                Scene::SlashArgument => "/ctx-wrapup 2",
                _ => "/",
            };
            composer_mentions::scene(s, BoxAt::Chat { pane, agent }, Some(query));
        }
        for item in list.commands {
            if let Some(params) = rules::params(&subject, &item.module, &item.command)
                && let Some(body) = recorded_preview(&item.module, &item.command.id)
            {
                if matches!(scene, Scene::SlashArgument) && item.command.id == "wrapup" {
                    // The first half of what the command says it does, which
                    // the list shows without cutting it.
                    let mut preview = keeping_two(body);
                    preview["result"]["effect"] =
                        json!("Older messages become summaries over one or more model runs");
                    insert_preview(s, &params, &serde_json::to_vec(&preview).unwrap());
                } else {
                    insert_preview(s, &params, body);
                }
            }
        }
        return;
    }
    assert!(
        open_with_rest(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &chat,
            (&module, id),
            &agent,
            None,
            matches!(scene, Scene::Prefilled).then_some("2"),
        )
        .is_some()
    );
    let params = opened_mut(s, s.windows.first_id()).and_then(|opened| opened.params.clone());
    if let Some(params) = &params {
        let body = if matches!(scene, Scene::Unavailable) {
            UNAVAILABLE
        } else {
            recorded_preview(&module, id).unwrap()
        };
        if matches!(scene, Scene::Prefilled) {
            insert_preview(s, params, &serde_json::to_vec(&keeping_two(body)).unwrap());
        } else {
            insert_preview(s, params, body);
        }
    }
    if matches!(scene, Scene::Holding) {
        opened_mut(s, s.windows.first_id())
            .unwrap()
            .picture_progress = Some(0.49);
    }
    if matches!(scene, Scene::Answered | Scene::Refused) {
        let request = s.data.commands.all.run_request(&params.unwrap()).unwrap();
        s.data.commands.all.begin_run(&request);
        let result = if matches!(scene, Scene::Answered) {
            commands::decode(DONE)
        } else {
            Err(Failure::Refused(ErrorBody::new(
                "command_outcome_unknown",
                "no answer was received",
            )))
        };
        s.data.commands.all.apply_run(&request.request_id, result);
        if let Some(Dialog::CommandSheet(opened)) = &mut *s.windows.scene_mut().dialog {
            opened.attempt = Some(request.request_id);
        }
    }
}

/// The recorded preview `body` for a chat that keeps two messages, not the
/// recording's default of twenty.
fn keeping_two(body: &[u8]) -> serde_json::Value {
    let mut preview: serde_json::Value = serde_json::from_slice(body).unwrap();
    preview["result"]["facts"][0]["value"] = json!(1217);
    preview["result"]["facts"][2]["value"] = json!(2);
    preview
}

fn insert_preview(s: &mut App, params: &commands::AppPreviewRequest, body: &[u8]) {
    let all = &mut s.data.commands.all;
    let now = Instant::now() - commands::PREVIEW_INTERVAL;
    let request = all.preview_request(params, now).unwrap();
    all.begin_preview(&request, now);
    all.apply_preview(&request, commands::decode(body));
}

/// Pictures of what Magic Context's summarizer is doing, in each of its states:
/// in the "Summarize history" sheet, in the Context pane, and in the chat's
/// message box.
pub(crate) const SUMMARIZER_SCENES: &[crate::Scene] = &[
    ("chat-command-summarize-running", |s| {
        sheet_story(s, Story::Running)
    }),
    ("chat-command-summarize-waiting", |s| {
        sheet_story(s, Story::Waiting)
    }),
    ("chat-command-summarize-failed", |s| {
        sheet_story(s, Story::Failed)
    }),
    ("chat-command-summarize-finished", |s| {
        sheet_story(s, Story::Finished)
    }),
    ("chat-command-summarize-background", |s| {
        sheet_story(s, Story::Background)
    }),
    ("pane-context-summarizer-running", |s| {
        pane_story(s, Story::Running)
    }),
    ("pane-context-summarizer-waiting", |s| {
        pane_story(s, Story::Waiting)
    }),
    ("pane-context-summarizer-failed", |s| {
        pane_story(s, Story::Failed)
    }),
    ("pane-context-summarizer-finished", |s| {
        pane_story(s, Story::Finished)
    }),
    ("pane-context-summarizer-background", |s| {
        pane_story(s, Story::Background)
    }),
    ("pane-context-summarizer-no-model", |s| {
        pane_story(s, Story::NoModel)
    }),
    ("chat-summarizer-running", |s| chat_story(s, Story::Running)),
    ("chat-summarizer-waiting", |s| chat_story(s, Story::Waiting)),
    ("chat-summarizer-failed", |s| chat_story(s, Story::Failed)),
    ("chat-summarizer-paused", |s| chat_story(s, Story::Paused)),
    ("chat-summarizer-background", |s| {
        chat_story(s, Story::Background)
    }),
    ("chat-summarizer-no-model", |s| {
        chat_story(s, Story::NoModel)
    }),
];

/// The states pictured: a "Summarize history" run of 880 messages, 340 done
/// after one model run, then waiting on an account, paused after a failed run,
/// and finished after four; and Magic Context summarizing on its own with 212
/// messages to go, or paused until the chat's next message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Story {
    Running,
    Waiting,
    Failed,
    Paused,
    Finished,
    Background,
    NoModel,
}

/// `hour`:`minute` on the model's day, in the pictures' calendar (UTC).
fn today_at(s: &App, hour: i64, minute: i64) -> i64 {
    const DAY: i64 = 86_400_000;
    let now = s.fleet_model().now;
    now - now.rem_euclid(DAY) + (hour * 60 + minute) * 60_000
}

fn summarizer_of(s: &App, story: Story) -> Summarizer {
    let run = |done_messages, runs_done, ended| {
        Some(Wrapup {
            started_ms: today_at(s, 13, 8),
            total_messages: 880,
            done_messages,
            runs_done,
            ended,
        })
    };
    let (state, waiting, wrapup) = match story {
        Story::Running => (State::Running, 540, run(340, 1, None)),
        Story::Waiting => (
            State::Waiting {
                on: WaitOn::Account,
                until_ms: Some(today_at(s, 14, 30)),
            },
            540,
            run(340, 1, None),
        ),
        Story::Failed => (
            State::Paused {
                until_ms: Some(today_at(s, 13, 14)),
            },
            540,
            run(340, 1, None),
        ),
        Story::Paused => (State::Paused { until_ms: None }, 212, None),
        Story::Finished => (
            State::Idle,
            0,
            run(
                880,
                4,
                Some(Ended {
                    how: How::Finished,
                    at_ms: today_at(s, 13, 10),
                }),
            ),
        ),
        Story::Background => (State::Running, 212, None),
        Story::NoModel => (
            State::Paused {
                until_ms: Some(today_at(s, 11, 8)),
            },
            36,
            None,
        ),
    };
    Summarizer {
        cause: (story == Story::NoModel).then(|| Cause::NoModel { message: Some(
            "The pay-per-use key for \"anthropic\" could take this job, but it is used only when a model is named; this can be allowed in the AI Model Routing settings.".into()
        ) }),
        state,
        unsummarized_messages: Some(waiting),
        unsummarized_tokens: Some(waiting * 940),
        wrapup,
    }
}

/// Holds `story`'s summarizer as the read of `chat`'s, naming the chat's
/// runner first, as a live window learns it, so the chat has a Magic
/// Context reference.
pub(super) fn hold_story(s: &mut App, chat: &Key, story: Story) {
    if s.data.runners.context_ref(chat.clone()).is_none() {
        s.data
            .runners
            .answered(chat.clone(), Ok(None), None, Instant::now());
    }
    let session = s
        .data
        .runners
        .context_ref(chat.clone())
        .expect("a named chat");
    let summarizer = summarizer_of(s, story);
    s.data.apply_summarizer(&session, summarizer);
}

/// The "Summarize history" sheet: before its run for Magic Context
/// summarizing on its own, and after its accepted run for the others.
fn sheet_story(s: &mut App, story: Story) {
    s.windows.scene_mut().gate.look_only();
    let (agent, chat, _) = self::chat(s);
    listed(s, &chat, commands::decode_list(LIST).unwrap());
    hold_story(s, &chat, story);
    let keep = if story == Story::Background {
        "20"
    } else {
        "0"
    };
    let scene = s.windows.first_id();
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(scene),
        &chat,
        "magic-context",
        "wrapup",
        &agent,
        None
    ));
    // The picture shows the sheet with how many recent messages it keeps
    // already typed into its one setting.
    opened_mut(s, scene).expect("the opened sheet").fields[0] =
        super::Field::new(commands::Given::Typed(keep.into()));
    let params = opened_mut(s, scene)
        .and_then(|opened| opened.params.clone())
        .unwrap();
    insert_preview(s, &params, WRAPUP);
    if story == Story::Background {
        return;
    }
    // No sample pins what a "Summarize history" run answers besides its
    // outcome, so the picture's acceptance carries no facts.
    let all = &mut s.data.commands.all;
    let request = all.run_request(&params).unwrap();
    all.begin_run(&request);
    all.apply_run(
        &request.request_id,
        commands::decode(br#"{"result":{"outcome":"scheduled"}}"#),
    );
    if let Some(opened) = opened_mut(s, scene) {
        opened.attempt = Some(request.request_id);
    }
}

/// The live Context pane on Magic Context's pinned replies, with the
/// summarizer's line under the meter.
fn pane_story(s: &mut App, story: Story) {
    let Some(agent) = crate::live_context_readings(s) else {
        return;
    };
    let chat = s.data.chat_of(&agent).expect("the pinned home");
    if story == Story::NoModel {
        // A quarter of an hour before the time it tries again.
        s.model.now = today_at(s, 10, 53);
        used_context(s, &chat);
    }
    hold_story(s, &chat, story);
    s.show_pane_alone(agent, crate::views::Component::Context);
}

/// Fills `chat`'s context as weeks of work leave it. The pinned replies have a
/// chat of a few words, whose times are a moment after 1970.
fn used_context(s: &mut App, chat: &Key) {
    const HOUR: i64 = 3_600_000;
    let session = s
        .data
        .runners
        .context_ref(chat.clone())
        .expect("a named chat");
    let now = s.model.now;
    let held = s
        .data
        .breakdown(&session)
        .and_then(|read| read.as_ref().ok());
    let mut breakdown = held.expect("the pinned breakdown").clone();
    for (count, tokens) in [
        (&mut breakdown.total, 142_300),
        (&mut breakdown.window, 200_000),
    ] {
        count.as_mut().expect("the pinned count").tokens = Some(tokens);
    }
    s.data.breakdowns.apply(&session, Ok(breakdown));
    let held = s.data.meta(&session).and_then(|read| read.as_ref().ok());
    let mut meta = held.expect("the pinned meta").clone();
    meta.compartment_count = 38;
    meta.newest_compartment_at_ms = Some(now - 5 * HOUR);
    meta.queued_stamp_count = 12;
    meta.memory_block_count = 64;
    meta.cache_ttl = Some("1h".into());
    meta.last_response_time_ms = Some(now - HOUR / 5);
    s.data.metas.apply(&session, Ok(meta));
}

/// The design sample's chat with the summarizer's words in its message box.
fn chat_story(s: &mut App, story: Story) {
    s.windows.scene_mut().gate.look_only();
    let (_, chat, _) = self::chat(s);
    hold_story(s, &chat, story);
}

#[cfg(test)]
pub(super) fn reversible(command: &mut commands::Command) {
    command.effects = vec!["reversible".into()];
}
