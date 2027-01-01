//! Named pictures of the chat. These use the built-in design sample and put pretend
//! sends straight into the outbox, never into the path a person's Send press takes.

use alfonso_chat::list::follow::Failure;
use alfonso_core::attachments::{self, Staged};
use alfonso_core::panes::chat_files::Target;
use alfonso_core::wire::context::{self, SessionRef, States};
use alfonso_core::wire::outbox::{self, SendState};
use alfonso_core::wire::transcript;
use serde_json::{Value, json};

use super::levels::Level;
use crate::source::chat_list::Sample;
use crate::state::App;
use crate::views::{self, Component};

pub(crate) mod archived;
pub(crate) mod call_card;
pub(crate) mod cards;
mod context_recording;
pub(crate) mod held_waits;
pub(crate) mod model_gone;
pub(crate) mod model_list;
#[cfg(feature = "tooling")]
pub(crate) mod opening;
#[cfg(any(test, feature = "tooling"))]
pub(crate) mod readme;
pub(crate) mod restore_folder;
mod ring;
pub(crate) mod running_call;
pub(crate) mod say_video;
pub(crate) mod speed;
pub(crate) mod video;
#[cfg(test)]
#[cfg(test)]
pub(crate) use context_recording::marks_messages;
#[cfg(test)]
pub(crate) use context_recording::{hold_chat, marks_states};
pub(crate) use context_recording::{marks_scene, not_sent_scene};
pub(crate) use ring::{Ring, ring};

const DOCUMENT: &str =
    "Observatory field notes, measurements and calibration references for the northern ridge.csv";
const LAND: [&str; 4] = ["#c0d7b7", "#ebce9a", "#a8ced9", "#d7bac7"];

pub(crate) fn show(s: &mut App) -> Option<String> {
    if !s.sample() {
        return None;
    }
    let id = crate::rail::order(&s.model, None).first()?.id.clone();
    s.show_alone(id.clone());
    Some(id)
}

fn image(s: &mut App, name: &str, index: usize) -> Staged {
    let file =
        attachments::stage(name, map_png(360, 240, index)).expect("built-in example picture");
    super::files::scene_picture(s, &file);
    file
}

pub(crate) fn map_png(width: u32, height: u32, index: usize) -> Vec<u8> {
    // An illustrated map for the sample, without any real chat or local file.
    let land = LAND[index % LAND.len()];
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 360 240" preserveAspectRatio="none">
        <path fill="{land}" d="M0 0h360v240H0z"/>
        <path fill="none" stroke="#f5f8df" stroke-width="7" d="M-5 176Q89 131 123 153T233 112T370 150M38-5Q140 54 118 71T181 118T151 260M287-5Q249 54 219 68T239 249"/>
        <path fill="none" stroke="#679fbb" stroke-width="15" d="M-4 110Q50 74 116 93T247 72T360 38"/>
        <path fill="none" stroke="#58715f" stroke-width="3" d="M69 198l44-65 36 15 38-41 52 25 43-24"/>
        <circle fill="#925746" cx="187" cy="107" r="10"/>
        <circle fill="#e9f1dd" cx="187" cy="107" r="4"/>
        </svg>"##
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
    let mut map = resvg::tiny_skia::Pixmap::new(width, height).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut map.as_mut(),
    );
    map.encode_png().unwrap()
}

fn pair(s: &mut App) -> Vec<Staged> {
    vec![
        image(s, "Observatory map.png", 0),
        attachments::stage(DOCUMENT, b"where,when\nridge,dusk".to_vec()).unwrap(),
    ]
}

pub fn mixed(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let files = pair(s);
    s.composer_mut(&agent).unwrap().files.staged = files;
    s.chat_draft(s.windows.first_id(), &agent)
        .insert("Can you compare the map with the field notes?");
}

fn length_note(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let key = ("broca", "sample-build-log");
    let residence = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": key.0, "session": key.1, "state": "active"}
    }))
    .expect("sample residence");
    s.data.residences.rows.insert(agent.clone(), residence);
    s.data.scene_chat_limit(65_536, s.clock.now());
    let report = "Checking the workspace\nCompiling the build tools\nWriting the new index\n";
    let words = format!("Here is the build log:\n\n{}", report.repeat(1_060));
    s.chat_draft(s.windows.first_id(), &agent).insert(&words);
}

pub fn too_long(s: &mut App) {
    length_note(s);
}

pub fn too_long_attach(s: &mut App) {
    length_note(s);
}

pub fn too_long_refused(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let key = ("broca".into(), "sample-build-log".into());
    let mut sent = outbox::new_sent(
        &agent,
        &key,
        "Here is the build log I pasted into the chat.".into(),
        Vec::new(),
        s.model.now,
        false,
        None,
    );
    sent.state = SendState::TooLong(outbox::size::TooLong {
        bytes: 77 * 1024,
        max: 65_536,
    });
    s.data.outbox.sent.push(sent);
}

pub fn staged_picture_open(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let photo = image(s, "Observatory map.png", 0);
    s.composer_mut(&agent)
        .unwrap()
        .files
        .staged
        .push(photo.clone());
    s.chat_draft(s.windows.first_id(), &agent)
        .insert("Can you compare the map with the field notes?");
    super::files::open_staged(s, &photo, None);
}

pub(crate) fn running_session(s: &mut App, agent: &str) -> transcript::Key {
    let key = ("opencode2".to_string(), "ses_stop".to_string());
    let row = serde_json::json!({
        "agentId": agent,
        "residence": {"harness": key.0, "state": "active", "session": key.1},
        "activity": "busy",
    });
    let row = serde_json::from_value(row).expect("a row of the fleet reads");
    s.data.residences.rows.insert(agent.into(), row);
    hold_page(s, &key, &reply(MESSAGES));
    key
}

/// A recorded chat's newest page, for a scene that is about something beside
/// its messages.
const MESSAGES: &[u8] =
    include_bytes!("../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json");

/// A recorded reply, without the `result` around it.
pub(crate) fn reply(recorded: &[u8]) -> Value {
    let mut reply: Value = serde_json::from_slice(recorded).expect("a recorded reply reads");
    match reply.get_mut("result") {
        Some(result) => result.take(),
        None => reply,
    }
}

/// The first of the messages that a recorded page lists as waiting or given back.
pub(crate) fn queued(recorded: &[u8]) -> transcript::QueuedSend {
    let first = reply(recorded)["queuedSends"][0].take();
    serde_json::from_value(first).expect("the page lists a message")
}

/// Gives the Fonso `agent` the chat of a recorded page, at `level`. It is a
/// saved chat: it reads as on the day its newest message was written.
pub(crate) fn give_page(s: &mut App, agent: &str, page: &Value, level: Level) {
    s.hold_saved_chat(agent, page);
    s.chat_pick(s.windows.first_id(), agent, level);
}

/// Holds the chat of a recorded page as its list.
pub(crate) fn hold_page(s: &mut App, chat: &transcript::Key, page: &Value) -> Sample {
    let sample = Sample::of_page(page);
    s.data.hold_chat_list(chat, &sample);
    sample
}

/// Installs a recorded session's facts without following it or sending to it.
pub(crate) fn running_turn(s: &mut App, agent: &str) -> transcript::Key {
    let key = running_session(s, agent);
    hold_page(s, &key, &running_page());
    key
}

/// The page of [`running_turn`].
pub(crate) fn running_page() -> Value {
    let recorded = include_bytes!("../../fixtures/phone-session-facts-v4/newest-page-model.json");
    let mut page = reply(MESSAGES);
    let facts = reply(recorded);
    for (name, fact) in facts.as_object().expect("a page has members") {
        if name != "messages" {
            page[name] = fact.clone();
        }
    }
    page
}

pub(crate) fn retrying_run(s: &mut App, agent: &str, received: i64, length: i64) {
    let key = running_session(s, agent);
    let recorded = reply(include_bytes!(
        "../../fixtures/phone-reader-run-awaits-v3/15-details-provider-retry.json"
    ));
    let mut page = reply(MESSAGES);
    page["lastRun"] = recorded["lastRun"].clone();
    // While the runner waits for its provider, no call runs.
    let rows = page["messages"].as_array_mut().expect("a page has rows");
    rows.retain(|row| row["messageId"] != "m7");
    let wait = &mut page["lastRun"]["awaits"];
    let since = wait["sinceMs"].as_i64().expect("the run waits to retry");
    wait["nextMs"] = (since + length).into();
    page["activity"] = "busy".into();
    let sample = Sample::of_page(&page);
    s.data.hold_chat_list_at(&key, &sample, received);
    s.project_recorded_chat();
}

/// A run paused at a spending limit, as Chat Views passes it
/// (`phone-reader-spend-limit-v1`), with its approval card open or not, two
/// hours and fourteen minutes before the limit resets.
pub fn spend_paused(s: &mut App, card: bool) {
    let Some(agent) = show(s) else { return };
    let key = running_session(s, &agent);
    let recorded: &[u8] = if card {
        include_bytes!(
            "../../fixtures/phone-reader-spend-limit-v1/01-last-run-paused-card-open.json"
        )
    } else {
        include_bytes!("../../fixtures/phone-reader-spend-limit-v1/02-last-run-paused-no-card.json")
    };
    let facts: serde_json::Value =
        serde_json::from_slice(recorded).expect("the recorded run reads");
    let run: transcript::LastRun =
        serde_json::from_value(facts["lastRun"].clone()).expect("the recorded run reads");
    let reset = run
        .spend_limit
        .as_ref()
        .map(|limit| limit.resets_at_ms)
        .expect("the run names its limit");
    s.pin_sample_time(reset - (2 * 60 + 14) * 60_000);
    let mut page = reply(MESSAGES);
    page["lastRun"] = facts["lastRun"].clone();
    hold_page(s, &key, &page);
    s.project_recorded_chat();
}

pub fn retrying(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let received = s.app_clock_ms();
    s.pin_sample_time(received + 4_500);
    retrying_run(s, &agent, received, 12_000);
}

pub enum ComposerStop {
    Ready,
    Draft,
    Stopping,
    FailedLong,
}

pub fn composer_stop(s: &mut App, scene: ComposerStop) {
    let Some(agent) = show(s) else { return };
    let key = running_turn(s, &agent);
    match scene {
        ComposerStop::Ready => {}
        ComposerStop::Draft => s
            .chat_draft(s.windows.first_id(), &agent)
            .insert("Compare it with the eastern ridge, too."),
        ComposerStop::Stopping => {
            s.data.stops.entry(key).or_default().begin("r1");
        }
        ComposerStop::FailedLong => {
            let who = s.model.agents.iter_mut().find(|a| a.id == agent).unwrap();
            who.name = "Observatory calibration and long-range field research coordinator".into();
            who.model = "NorthernRidgeMultispectralScientificMeasurementAndSurveyModel".repeat(3);
            let stop = s.data.stops.entry(key).or_default();
            let request = stop.begin("r1");
            stop.answer(
                &request,
                Err(transcript::StopFailed {
                    reason: format!(
                        "{} did not answer before the connection closed",
                        "ObservatoryNorthRidgeMeasurementAndCalibrationRunner".repeat(4)
                    ),
                    maybe_sent: true,
                }),
            );
        }
    }
}

/// The focused Alfonso held on a paired computer called Workshop, with a
/// turn running there. `Waiting` while that computer's link has not
/// answered; `Workshop` once it is read from there, with one message that
/// can't be sent there yet and a new draft in the box.
pub enum Paired {
    Waiting,
    Workshop,
}

pub fn paired(s: &mut App, scene: Paired) {
    let Some(agent) = show(s) else { return };
    let key = running_turn(s, &agent);
    let read = matches!(scene, Paired::Workshop);
    s.data.scene_away(&agent, "Workshop", read, &key);
    if read {
        let mut sent = alfonso_core::wire::outbox::new_sent(
            &agent,
            &key,
            "Are the eastern ridge readings in yet?".into(),
            Vec::new(),
            s.model.now,
            false,
            None,
        );
        sent.state = alfonso_core::wire::outbox::SendState::Elsewhere;
        s.data.outbox.sent.push(sent);
        s.chat_draft(s.windows.first_id(), &agent)
            .insert("Compare it with the eastern ridge, too.");
    }
}

/// The Focus page of the Alfonso it shows, held on the paired computer
/// Workshop and read from there, as every pane of it is.
pub fn focus_paired(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.show_page("Focus");
    let agent = s.windows.scene().focus.to_string();
    let key = running_session(s, &agent);
    s.data.scene_away(&agent, "Workshop", true, &key);
}

pub enum Destination {
    Unconfirmed,
    NotLinked,
    Offline,
}

/// A Fonso lives elsewhere. The panes about its session have nothing, as
/// after a real move. Only a confirmed location can name Birch.
pub fn moved_away(s: &mut App, destination: Destination) {
    if !s.sample() {
        return;
    }
    s.show_page("Focus");
    let agent = s.windows.scene().focus.to_string();
    s.data
        .scene_birch(Some(crate::source::moved_away::BIRCH[2]));
    let mut place = s.data.scene_on_birch(&agent);
    match destination {
        Destination::Unconfirmed => {
            place.holder_box = None;
            s.data.places.by_agent.insert(agent.clone(), place.clone());
        }
        Destination::NotLinked => (),
        Destination::Offline => {
            let heard = s.model.now - 3 * 3_600_000;
            s.data.scene_birch_off(&agent, heard);
        }
    }
    let place = place.named(&s.data.machines());
    let model = &mut s.model;
    model.boards.remove(&agent);
    model.work.remove(&agent);
    model.timeline.remove(&agent);
    model.closed_asks.remove(&agent);
    model.cache.remove(&agent);
    model.context.remove(&agent);
    model.asks.retain(|ask| ask.agent != agent);
    if let Some(row) = model.agents.iter_mut().find(|row| row.id == agent) {
        row.place = Some(place);
    }
    message_waits_for_birch(s, &agent);
}

/// Has the last message of `agent`'s sample chat be one the person sent to
/// Birch while the app reached it, and that never left. The app then says of
/// it what it says of every such message.
fn message_waits_for_birch(s: &mut App, agent: &str) {
    let mut sample = super::sample::named("whole").expect("the sample chat");
    let Some(super::items::Item::User(last)) = sample.items.pop() else {
        panic!("the sample ends with a message of the person's");
    };
    let key = ("opencode2".into(), "moved-to-birch".into());
    let now = s.model.now;
    let mut sent = outbox::new_sent(agent, &key, last.text, Vec::new(), now, false, None)
        .to_computer(Some(crate::source::moved_away::BIRCH[1]), None);
    sent.id = last.id;
    let id = sent.id.clone();
    s.data.outbox.sent.push(sent);
    s.data.outbox.unreached(&id, "no link".into());
    let marked = alfonso_core::wire::unsent::MARK_AFTER.as_secs_f64();
    for at in [0., marked] {
        s.data.outbox.due_retries_at(at, now);
    }
    let chat = super::pane::Chat::from_sample(sample, Level::Everything);
    s.put_chat(agent, chat);
}

/// An Alfonso held on Workshop that asks the person nothing, in a group
/// with every pane whose reads depend on where it is held: the chat, board,
/// timeline, delegated work, open asks, model steps and artifacts, each
/// read from Workshop as from this computer.
pub fn focus_paired_panes(s: &mut App) {
    use alfonso_core::views::{Axis, Child, Extent, Node};
    if !s.sample() {
        return;
    }
    let Some(agent) = crate::rail::order(&s.model, None)
        .iter()
        .find(|agent| s.model.open_asks(Some(agent.id.as_str())).is_empty())
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    let part = |node| Child {
        node,
        size: Extent::Fr(1.),
    };
    let column = |panes: &[(u64, Component)]| {
        part(Node::Split {
            axis: Axis::Column,
            children: panes
                .iter()
                .map(|&(id, component)| part(Node::pane(id, component)))
                .collect(),
        })
    };
    s.show_page("Focus");
    s.show_alone(agent.clone());
    s.set_shown_root(Node::Group {
        id: 1,
        agent: agent.clone(),
        root: Box::new(Node::Split {
            axis: Axis::Row,
            children: vec![
                part(Node::pane(2, Component::Chat)),
                column(&[
                    (3, Component::Board),
                    (4, Component::Asks),
                    (5, Component::Cache),
                ]),
                column(&[(6, Component::Timeline), (7, Component::Work)]),
                column(&[(8, Component::Artifacts), (9, Component::Reader)]),
            ],
        }),
    });
    let key = running_session(s, &agent);
    s.data.scene_away(&agent, "Workshop", true, &key);
}

pub(crate) enum ModelLine {
    Named,
    Unnamed,
    Formed,
    Letter,
    Long,
}

pub(crate) fn model_line(s: &mut App, scene: ModelLine) {
    let _ = model_line_at(s, scene, 420.);
}

pub(crate) fn model_line_at(s: &mut App, scene: ModelLine, pane_width: f32) -> Option<String> {
    use alfonso_core::wire::{details::Details, head_model::Selection, model_names};
    use std::time::Instant;

    let agent = show(s)?;
    let (provider, model) = match scene {
        ModelLine::Named => ("anthropic", "claude-sonnet-4-5"),
        ModelLine::Unnamed => ("poe", "google/veo-3"),
        ModelLine::Formed => ("openai", "gpt-6.1-sol"),
        ModelLine::Letter => ("sakana", "tiny-fish-2-1"),
        ModelLine::Long => ("anthropic", "long-context-model"),
    };
    s.data.details.by_agent.insert(
        agent.clone(),
        Details {
            head: Some((
                "sample-runner".into(),
                Selection {
                    provider: provider.into(),
                    model: model.into(),
                    variant: Some("xhigh".into()),
                    service_tier: Some("standard".into()),
                },
            )),
            ..Details::default()
        },
    );
    let id = model_names::id(model, Some(provider));
    let reply = match scene {
        ModelLine::Named | ModelLine::Unnamed => Some(model_names::names(include_bytes!(
            "../../fixtures/phone-reader-model-names-v1/01-names.json"
        ))),
        ModelLine::Long => {
            pane_at(s, pane_width);
            Some(Ok(model_names::Names::from([(
                id.clone(),
                Some(model_names::ModelName {
                    name: "LongContextMultispectralObservatoryCalibrationAndSurveyFamily".repeat(3),
                    provider: None,
                    variant: None,
                }),
            )])))
        }
        ModelLine::Formed | ModelLine::Letter => None,
    };
    if let Some(reply) = reply {
        let now = Instant::now();
        s.data.begin_model_names(&[id], now);
        s.data.finish_model_names(reply, now);
    }
    s.chat_draft(s.windows.first_id(), &agent)
        .insert("Compare it with the eastern ridge, too.");
    Some(agent)
}

/// What the fallback round scenes show on the model line beside Send.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Round {
    /// The plan's model, with no round in force.
    Plan,
    /// Another model answers for now: the line names it, with the badge.
    Active,
    /// The same, with the explanation of a refusal on record open.
    Explain,
    /// The explanation of a round whose refusal has no category on record.
    Unknown,
    /// Long names in every place a name goes, in a narrow pane, with the
    /// explanation open.
    Long,
}

/// The model line beside Send while the plan's model, Claude Opus 5.5, is
/// stood in for by Claude Opus 4.8, as the idle round Model Runner
/// recorded puts it (Occipital's samples in
/// `fixtures/phone-reader-fallback-round-v2`), with the session's facts
/// installed straight into its transcript, never read or sent. With
/// `narrow`, the chat shares the page with its board, as the model line's
/// narrow scene does.
pub(crate) fn fallback_round(s: &mut App, scene: Round, narrow: bool) {
    use alfonso_core::wire::{details::Details, head_model::Selection, model_names};
    use std::time::Instant;

    let Some(agent) = show(s) else { return };
    let (plan, answering) = ("claude-opus-5-5", "claude-opus-4-8");
    s.data.details.by_agent.insert(
        agent.clone(),
        Details {
            head: Some((
                "sample-runner".into(),
                Selection {
                    provider: "anthropic".into(),
                    model: plan.into(),
                    variant: Some("xhigh".into()),
                    service_tier: Some("standard".into()),
                },
            )),
            ..Details::default()
        },
    );
    let (requested, answered) = (
        model_names::id(plan, Some("anthropic")),
        model_names::id(answering, Some("anthropic")),
    );
    // An idle session with a recorded page, whose facts name the round.
    let key = ("broca".to_string(), "alfonso:s1".to_string());
    let row = serde_json::json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": key.0, "session": key.1, "state": "active"},
    });
    let row = serde_json::from_value(row).expect("a row of the fleet reads");
    s.data.residences.rows.insert(agent.clone(), row);
    let mut page = reply(MESSAGES);
    if scene != Round::Plan {
        page["fallback"] = json!({
            "requested": requested, "answered": answered, "sinceMs": 1_800_000_000_000_u64,
            "until": "idle", "untilMs": 1_800_000_300_000_u64, "remainingReplies": 9,
        });
        if scene != Round::Unknown {
            page["fallback"]["category"] = "cyber".into();
        }
    }
    hold_page(s, &key, &page);
    if narrow {
        narrow_pane(s);
    }
    if scene == Round::Long {
        let long = "ObservatoryCalibrationAndMeasurementOfTheFarNorthernRidge";
        let now = Instant::now();
        let ids = [requested, answered];
        s.data.begin_model_names(&ids, now);
        s.data.finish_model_names(
            Ok(ids
                .iter()
                .map(|id| {
                    let name = model_names::ModelName {
                        name: format!("{id} {long}{long}"),
                        provider: None,
                        variant: None,
                    };
                    (id.clone(), Some(name))
                })
                .collect()),
            now,
        );
    }
    let which = s.windows.first_id();
    s.chat_draft(which, &agent)
        .insert("Compare it with the eastern ridge, too.");
    if matches!(scene, Round::Explain | Round::Unknown | Round::Long) {
        let pane = s.windows.scene().view.root.panes()[0].0;
        let help = super::fallback::hovered(s, &agent, pane);
        s.chat_box_mut(which, &agent).unwrap().model_help = help;
    }
}

pub fn four(s: &mut App) {
    narrow(s, 4);
}

pub fn wrap(s: &mut App) {
    narrow(s, 8);
}

fn narrow(s: &mut App, count: usize) {
    let Some(agent) = show(s) else { return };
    narrow_pane(s);
    let files = (0..count)
        .map(|index| image(s, &format!("Map {}.png", index + 1), index))
        .collect();
    s.composer_mut(&agent).unwrap().files.staged = files;
}

pub(crate) fn narrow_pane(s: &mut App) {
    pane_at(s, 420.);
}

pub(crate) fn pane_at(s: &mut App, wide: f32) {
    let chat = s.windows.scene().view.root.clone();
    s.set_shown_root(views::Node::Split {
        axis: views::Axis::Row,
        children: vec![
            views::Child {
                node: chat,
                size: views::Extent::Px(wide + 2. * crate::shell::PANE_INSET),
            },
            views::Child {
                node: views::Node::Pane {
                    id: 3,
                    component: Component::Board,
                    tabs: Vec::new(),
                    chat_detail: None,
                },
                size: views::Extent::Fr(1.),
            },
        ],
    });
}

/// Two files from before a restart, one of which is gone.
pub fn file_gone(s: &mut App) {
    use alfonso_core::wire::outbox::SavedFile;

    let Some(agent) = show(s) else { return };
    let files = pair(s);
    let sha256 = "0".repeat(64);
    let gone = serde_json::json!({
        "name": "Harbour survey.pdf", "mime": "application/pdf", "sha256": sha256
    });
    let gone: SavedFile = serde_json::from_value(gone).expect("a kept file");
    let files_held = &mut s.composer_mut(&agent).unwrap().files;
    files_held.staged = files;
    files_held.lost = vec![gone];
}

pub fn left_out(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let files = pair(s);
    if let Some(agent) = s.model.agents.iter_mut().find(|a| a.id == agent) {
        agent.name = "Observatory’s long-range field research and calibration coordinator".into();
        agent.model =
            "Observatory long-context image analysis and scientific measurement model".into();
    }
    let chat = s.composer_mut(&agent).unwrap();
    chat.files.staged = files;
    let types = vec![String::from("image/png"), String::from("application/pdf")];
    let _ = chat.files.by_type(
        vec![(
            "Northern ridge full-resolution sensor calibration and tracking workbook.zip".into(),
            Vec::new(),
            None,
        )],
        Target {
            writes_chat: true,
            accepts: Some(&types),
            elsewhere: Some("The observatory’s calibration computer".into()),
        },
    );
}

pub fn drag_over(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let pane = s.windows.scene().view.root.panes()[0].0;
    let which = s.windows.first_id();
    s.chat_box_mut(which, &agent).unwrap().file_over = Some(pane);
}

fn with_standing(s: &mut App, state: SendState) {
    let Some(agent) = show(s) else { return };
    let key = ("broca".into(), "sample-chat-files".into());
    let files = pair(s);
    let mut sent = outbox::new_sent(
        &agent,
        &key,
        "Can you compare the map with the field notes?".into(),
        files,
        s.model.now,
        false,
        None,
    );
    sent.state = state;
    s.data.outbox.sent.push(sent);
}

pub fn sending(s: &mut App) {
    with_standing(s, SendState::Sending);
}
pub fn send_waiting_on_move(s: &mut App) {
    with_standing(s, SendState::DeferredByMove);
}
pub fn sent(s: &mut App) {
    with_standing(s, SendState::Taken);
}

pub(crate) const REFUSED_CHAT_ID: &str = "sample-refusal";

pub(crate) enum Refusal {
    Passing,
    Timed,
    Final,
    Unknown,
    Account,
    Narrow,
    Long,
    Doctor,
    DoctorNarrow,
    ServiceCause,
    AccountReset,
}

/// Puts a pretend refused message in the sample chat. Nothing is sent.
pub(crate) fn refusal(s: &mut App, scene: Refusal) {
    let Some(agent) = show(s) else { return };
    let key = ("broca".into(), "sample-refusals".into());
    let long = matches!(scene, Refusal::Long);
    let words = if long {
        let word = "ObservatoryCalibrationAndMeasurementOfTheFarNorthernRidge";
        if let Some(row) = s.model.agents.iter_mut().find(|row| row.id == agent) {
            row.name = word.into();
            row.model = word.repeat(2);
        }
        format!("Did we keep {word} beside the new build?")
    } else {
        "Did the printer script keep the old slips beside the new ones?".into()
    };
    let mut sent = outbox::new_sent(&agent, &key, words, Vec::new(), s.model.now, false, None);
    sent.id = REFUSED_CHAT_ID.into();
    sent.state = match scene {
        Refusal::Final | Refusal::Long => {
            SendState::HostRefused(Some("This Fonso’s runner refused the message.".into()))
        }
        Refusal::Unknown => {
            SendState::HostRefused(Some(alfonso_core::wire::outbox::UNKNOWN_REFUSAL.into()))
        }
        Refusal::Doctor | Refusal::DoctorNarrow | Refusal::ServiceCause | Refusal::AccountReset => {
            SendState::Taken
        }
        Refusal::Account => {
            SendState::TryLater("this Fonso’s model accounts are at their limit".into())
        }
        _ => SendState::TryLater("a service on this computer is starting or busy".into()),
    };
    let minutes = match scene {
        Refusal::Timed => Some(4 * 60 + 12),
        Refusal::Account => Some(4 * 60 + 40),
        _ => None,
    };
    sent.not_before = minutes.map(|minutes| s.clock.now() + minutes * 60_000);
    s.data.outbox.sent.push(sent);
    if matches!(scene, Refusal::Doctor | Refusal::DoctorNarrow) {
        let mut refusal = queued(include_bytes!(
            "../../fixtures/phone-reader-send-host-refused-v1/02-newest-page.json"
        ));
        refusal.client_message_id = REFUSED_CHAT_ID.into();
        s.data
            .outbox
            .apply_queue_entry(REFUSED_CHAT_ID, &refusal, s.model.now);
    }
    if matches!(scene, Refusal::ServiceCause | Refusal::AccountReset) {
        let now = s.model.now;
        let mut reply = serde_json::json!({"clientMessageId": REFUSED_CHAT_ID, "state": "unsent",
            "endedAtMs": now, "reason": "error"});
        match scene {
            Refusal::ServiceCause => {
                reply["detail"] = serde_json::json!({"causes": [{"module": "llm-runner",
                    "code": "key_refused", "group": "sign_in",
                    "values": {"provider": {"id": "anthropic"}}}]});
            }
            Refusal::AccountReset => {
                reply["runnerCode"] = "account_limit_exhausted".into();
                reply["poolReset"] = serde_json::json!({"accounts": 2, "limitWindow": "five_hour",
                    "resetsAtMs": now + 4 * 60_000});
            }
            _ => unreachable!(),
        }
        let refusal = serde_json::from_value(reply).expect("message refusal");
        s.data
            .outbox
            .apply_queue_entry(REFUSED_CHAT_ID, &refusal, now);
    }
    if matches!(scene, Refusal::Narrow | Refusal::DoctorNarrow) {
        pane_at(s, 320.);
    }
}

/// How Occipital didn't take a message, for a picture of each.
pub(crate) enum Unsent {
    /// Occipital couldn't be reached.
    Unreachable,
    /// Occipital was starting or busy.
    Busy,
    /// The model's accounts were at their limit, for a while the runner named.
    Account,
    /// Refused for a reason waiting won't change.
    Refused,
    /// Its answer was lost.
    Lost,
}

/// Puts a message Occipital didn't take in the sample chat, as the answer
/// `scene` names lands on it. A message that waits shows its line as it
/// does once it has waited a while. Nothing is sent.
pub(crate) fn unsent(s: &mut App, scene: Unsent) {
    let Some(agent) = show(s) else { return };
    let key = ("broca".into(), "sample-refusals".into());
    let mut sent = outbox::new_sent(
        &agent,
        &key,
        "Did the printer script keep the old slips beside the new ones?".into(),
        Vec::new(),
        s.model.now,
        false,
        None,
    );
    sent.id = REFUSED_CHAT_ID.into();
    s.data.outbox.sent.push(sent);
    let (state, unreachable) = match scene {
        Unsent::Unreachable => (
            SendState::TryLater(
                concat!(
                    alfonso_core::module_name!(OCCIPITAL),
                    " can\u{2019}t be reached right now."
                )
                .into(),
            ),
            true,
        ),
        Unsent::Busy => (
            SendState::TryLater("a service on this computer is starting or busy".into()),
            false,
        ),
        Unsent::Account => (
            SendState::TryLater("this Fonso\u{2019}s model accounts are at their limit".into()),
            false,
        ),
        Unsent::Refused => (SendState::NotSent("this Fonso is paused".into()), false),
        Unsent::Lost => (SendState::Unknown("no answer came back".into()), false),
    };
    let wait = matches!(scene, Unsent::Account).then(|| std::time::Duration::from_secs(280));
    // The time the sample window shows, so its times of day follow from it.
    let wall = s.clock.now();
    s.data.outbox.apply_delivery_at(
        REFUSED_CHAT_ID,
        outbox::Delivery {
            state,
            refusal: None,
            uploads: Vec::new(),
            id: REFUSED_CHAT_ID.into(),
            wait,
            renew: false,
            holder_changed: false,
            unreachable,
            for_now: matches!(scene, Unsent::Busy | Unsent::Account).then_some(outbox::ForNow {
                account: matches!(scene, Unsent::Account),
                until: None,
                model_list: None,
                named: wait,
            }),
        },
        wall,
    );
    // What comes due is not sent: a picture's window sends nothing.
    s.data.outbox.due_retries_at(0., wall);
    s.data
        .outbox
        .due_retries_at(alfonso_core::wire::unsent::MARK_AFTER.as_secs_f64(), wall);
}

pub(crate) const WAITING_MESSAGES: [&str; 3] = [
    "Use the trail map from yesterday’s walk.",
    "Include the notes from the northern ridge.",
    "Leave the lakeside path for another review.",
];

pub fn waiting(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let key = running_turn(s, &agent);
    for words in WAITING_MESSAGES {
        let mut sent = outbox::new_sent(
            &agent,
            &key,
            words.into(),
            Vec::new(),
            s.model.now,
            true,
            None,
        );
        sent.state = SendState::Taken;
        sent.steer = true;
        sent.into_turn = true;
        s.data.outbox.sent.push(sent);
    }
}

/// The status bar while the person types in the chat's message box, with no
/// message waiting and with messages that wait for the turn to end.
pub(crate) const TYPING_SCENES: &[crate::Scene] = &[
    ("chat-typing", |s| typing(s, false)),
    ("chat-typing-waiting", |s| typing(s, true)),
];

/// A draft in the message box, which holds the keyboard. `waiting` adds two
/// messages that wait for the running turn to end, which Send now can send.
fn typing(s: &mut App, waiting: bool) {
    let Some(agent) = show(s) else { return };
    if waiting {
        wait_behind_the_turn(s, &agent);
    }
    s.chat_draft(crate::state::SCENE, &agent)
        .insert("Compare it with the eastern ridge, too.");
    crate::composer_mentions::scene(
        s,
        crate::composer_mentions::BoxAt::Chat { pane: 2, agent },
        None,
    );
}

/// A running turn from a recorded page that lists two messages as movable
/// into it, and those two messages waiting behind it in the outbox.
fn wait_behind_the_turn(s: &mut App, agent: &str) {
    let key = ("broca".to_string(), "ses_head".to_string());
    let row = serde_json::json!({
        "agentId": agent,
        "activity": "busy",
        "residence": {"harness": key.0, "session": key.1, "state": "active"},
    });
    let row = serde_json::from_value(row).expect("a row of the fleet reads");
    s.data.residences.rows.insert(agent.into(), row);
    let mut page = reply(include_bytes!(
        "../../fixtures/phone-reader-send-held-v1/06-page-taken.json"
    ));
    page["activity"] = "busy".into();
    page["sender"] = json!({"modes": ["steer"], "promote": true});
    let mut sample = Sample::of_page(&page);
    let _ = sample.waits(&waiting_in(&page, &WAITING_MESSAGES));
    s.data.hold_chat_list(&key, &sample);
    for (index, (id, words)) in ["c-first", "c-second"]
        .into_iter()
        .zip(WAITING_MESSAGES)
        .enumerate()
    {
        let mut sent = outbox::new_sent(
            agent,
            &key,
            words.into(),
            Vec::new(),
            s.model.now + index as i64,
            false,
            None,
        );
        sent.id = id.into();
        sent.state = SendState::Taken;
        s.data.outbox.sent.push(sent);
    }
}

/// The messages that `page` lists as waiting, with their words, as entries.
pub(crate) fn waiting_in(page: &Value, words: &[&str]) -> Vec<Value> {
    let sends = page["queuedSends"].as_array().into_iter().flatten();
    let entries = sends.zip(words).map(|(send, words)| {
        let mut content = send.clone();
        content["text"] = (*words).into();
        content["parts"] = json!([{"type": "text", "text": words}]);
        json!({
            "id": send["clientMessageId"], "kind": "person", "simple": true,
            "state": "waiting", "content": content,
        })
    });
    entries.collect()
}

pub fn unlocking(s: &mut App) {
    let Some(agent) = show(s) else { return };
    s.chats.remove(&agent);
    let key = ("broca".into(), "ses_unlocking".into());
    let row = serde_json::json!({
        "agentId": agent,
        "residence": {"harness": key.0, "state": "active", "session": key.1},
        "activity": "idle",
    });
    s.data.residences.rows.insert(
        agent,
        serde_json::from_value(row).expect("a row of the fleet reads"),
    );
    let locked = Failure::Refused {
        code: "key_unavailable".into(),
        message: "The sample chat’s key is still loading".into(),
        detail: None,
    };
    s.data.refuse_chat_list(&key, locked);
}

pub(crate) fn quote_page() -> Value {
    reply(include_bytes!(
        "../../fixtures/phone-reader-say-v3/01-newest-page.json"
    ))
}

/// The transcript and quote are from a recorded page. The draft and any
/// staged file are local to the picture, as when they are typed or picked.
pub fn quoting(s: &mut App, two: bool, staged: bool, long: bool) {
    let Some(agent) = show(s) else { return };
    let page = quote_page();
    give_page(s, &agent, &page, Level::Conversation);
    let which = s.windows.first_id();
    s.draw_chat_lists();
    let passage = s
        .newest_reply(which, 2, &agent)
        .expect("the recorded reply has words");
    let own = &mut s.chat_box_mut(which, &agent).unwrap().editor.draft;
    own.add(&passage);
    if two {
        own.after.insert("A comment under the first quote.");
        own.add(&passage);
        own.after.insert("And one under the second.");
    }
    let word = "ObservatoryCalibrationAndMeasurementOfTheFarNorthernRidge";
    if long {
        own.add(&word.repeat(8));
    }
    s.publish_chat_draft(which, &agent);
    let chat = s.composer_mut(&agent).unwrap();
    if staged {
        chat.files
            .staged
            .push(attachments::stage(DOCUMENT, b"where,when\nridge,dusk".to_vec()).unwrap());
    }
    if long {
        chat.files.note = Some(format!("Couldn’t attach {}.zip.", word.repeat(3)));
        if let Some(who) = s.model.agents.iter_mut().find(|who| who.id == agent) {
            who.name = word.to_owned();
            who.model = word.repeat(2);
        }
    }
    crate::composer_mentions::scene(
        s,
        crate::composer_mentions::BoxAt::Chat { pane: 2, agent },
        None,
    );
}

/// A chat reply carries a landscape and a portrait, with notes and a web link.
pub fn say_media(s: &mut App) {
    let Some(agent) = show(s) else { return };
    let mut page = reply(include_bytes!(
        "../../fixtures/phone-reader-say-v3/07-exact-read-with-records.json"
    ));
    let messages = page["messages"].as_array_mut().into_iter().flatten();
    let parts = messages.filter_map(|message| message["parts"].as_array_mut());
    let mut parts = parts.flatten();
    let said = parts
        .find(|part| part["type"] == "message")
        .expect("a message the Fonso sent");
    said["text"] =
        "Here are the two maps from the northern ridge, with the measurements and the field guide."
            .into();
    said["replyTo"] = Value::Null;
    let long = "ObservatoryCalibrationAndMeasurementReferencesForTheFarNorthernRidge";
    let pictures = [
        ("scene-ridge", [390, 240], format!("{long}Landscape.png")),
        ("scene-trail", [210, 320], format!("{long}Portrait.png")),
    ];
    let mut media: Vec<Value> = pictures
        .iter()
        .map(|(id, [w, h], name)| {
            json!({"kind": "image", "artifact": id, "name": name, "width": w, "height": h})
        })
        .collect();
    media.push(json!({
        "kind": "file", "artifact": "scene-measurements",
        "name": format!("{long}FieldMeasurements.csv"), "byteCount": 8345,
    }));
    media.push(json!({
        "kind": "link", "title": format!("{long}FieldGuide"),
        "url": "https://example.com/field-guide",
    }));
    said["media"] = media.into();
    for (n, (id, [w, h], _)) in pictures.into_iter().enumerate() {
        super::say_media::scene_picture(s, id, map_png(w, h, n), [w, h]);
    }
    give_page(s, &agent, &page, Level::Conversation);
}

/// What the Model fallback scenes show of the models.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fallback {
    /// The catalog names both models, as when the app holds their names.
    Named,
    /// No name is held, so each model shows as its stored id.
    Ids,
    /// Both models have long names with no space to break at.
    Long,
}

/// The recorded replies of [`model_fallback`], as a page. They were recorded
/// before replies said that they are the answer to the person, and these are.
pub(crate) fn fallback_page() -> Value {
    let mut page = reply(include_bytes!(
        "../../fixtures/phone-reader-fallback-reason-v2/01-newest-page.json"
    ));
    let messages = page["messages"].as_array_mut().into_iter().flatten();
    for reply in messages.filter(|message| message["role"] == "assistant") {
        reply["replyMethod"] = "text".into();
    }
    page
}

/// Replies another model wrote after the one asked for refused, as
/// Occipital served them (`phone-reader-fallback-reason-v2`): one for each
/// reason it records, and one with no reason. Each has the note saying so
/// under it.
pub(crate) fn model_fallback(s: &mut App, scene: Fallback) {
    use alfonso_core::wire::model_names::ModelName;
    let Some(agent) = show(s) else { return };
    let mut page = fallback_page();
    let long = "ObservatoryCalibrationAndMeasurementOfTheFarNorthernRidge";
    let mut names = vec![
        ("claude-opus-4-8".to_string(), "Claude Opus 4.8".to_string()),
        ("claude-opus-5-5".to_string(), "Claude Opus 5.5".to_string()),
    ];
    if scene == Fallback::Long {
        for (id, name) in &mut names {
            let model = format!("{id}-{long}");
            let messages = page["messages"].as_array_mut().into_iter().flatten();
            for fallback in messages.filter_map(|m| m.get_mut("modelFallback")) {
                for stored in ["requested", "answered"] {
                    if fallback[stored] == **id {
                        fallback[stored] = model.as_str().into();
                    }
                }
            }
            *id = model;
            *name = format!("{name} {long}{long}");
        }
    }
    if scene != Fallback::Ids {
        s.data
            .model_names
            .extend(names.into_iter().map(|(id, name)| {
                let named = ModelName {
                    name,
                    provider: Some("Anthropic".into()),
                    variant: None,
                };
                (id, Some(named))
            }));
    }
    give_page(s, &agent, &page, Level::Conversation);
}

pub(crate) fn recorded_failures() -> Value {
    let mut page = reply(include_bytes!(
        "../../fixtures/phone-reader/opencode-failed-assistant.json"
    ));
    let messages = page["messages"].as_array_mut();
    let messages = messages.expect("recorded failed replies");
    messages.sort_by_key(|message| message["ordinal"].as_u64());
    page
}

pub fn what_it_said(s: &mut App, long: bool) {
    let Some(agent) = show(s) else { return };
    let mut page = recorded_failures();
    // The sample's message words are blanked in its file. Draw a short invented
    // exchange over its text parts instead, leaving the failed replies' errors
    // and each row's place and role as recorded.
    let cake_chat = [
        "Can you look up a cake recipe for me?",
        "I’ll look up a simple chocolate cake recipe for you.",
        "Please go on.",
    ];
    let mut lines = cake_chat.into_iter();
    let messages = page["messages"].as_array_mut().into_iter().flatten();
    let parts = messages.filter_map(|message| message["parts"].as_array_mut());
    for part in parts.flatten().filter(|part| part["type"] == "text") {
        let line = lines.next().unwrap_or("Looking up a cake recipe now.");
        part["text"] = line.into();
    }
    if long {
        let long = "ObservatoryPreviewAccessibilityCalibrationForTheFarNorthernRange".repeat(3);
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == agent)
            .unwrap()
            .name = long.clone();
        let last = page["messages"]
            .as_array_mut()
            .and_then(|all| all.last_mut());
        last.unwrap()["error"]["message"] =
            format!("The runner could not load {long} before it was time to answer.").into();
    }
    give_page(s, &agent, &page, Level::Conversation);
    let window = s.windows.first_id();
    s.sync_chat_panes(window);
    s.edit_chat_reader(window, 2, &agent, super::pane::PaneChat::toggle_newest_said);
    s.pane_focus(None, 2, true);
}

/// Shows the header and panel in a single chat, at a narrow size, or in
/// two chats reading the same messages at different detail levels.
pub fn detail(s: &mut App, scene: u8) {
    use super::levels::{Detail, Level};
    let Some(agent) = show(s) else { return };
    let first = match scene {
        2 | 3 | 6 => Level::Work,
        5 => Level::Conversation,
        _ => Level::Activity,
    };
    let view = s
        .chats
        .get(&agent)
        .map(|_| super::sample::named("whole").unwrap());
    if let Some(design) = view {
        s.put_chat(&agent, super::pane::Chat::from_sample(design, first));
    }
    let mut tree = s.windows.scene().view.root.clone();
    let (_, root) = tree.group_mut(1).unwrap();
    root.set_chat_detail(
        2,
        Detail {
            level: (scene != 1).then_some(first),
            ..Detail::default()
        },
    );
    if matches!(scene, 4 | 5) {
        let one = root.clone();
        let mut two = views::Node::pane(
            3,
            if scene == 5 {
                Component::Chat
            } else {
                Component::Board
            },
        );
        two.set_chat_detail(
            3,
            Detail {
                level: Some(Level::Everything),
                ..Detail::default()
            },
        );
        *root = alfonso_core::views::row(vec![
            (
                one,
                if scene == 4 {
                    views::Extent::Px(480.)
                } else {
                    views::Extent::Fr(1.)
                },
            ),
            (two, views::Extent::Fr(1.)),
        ]);
    }
    s.set_shown_root(tree);
    if scene == 3 {
        let mut view = Level::Work.view();
        view.time = true;
        view.lines = true;
        s.chat_levels.set(Level::Work, view);
    }
    if scene == 6 {
        let long = "ObservatoryCalibrationAndMeasurementOfTheFarNorthernRidge";
        if let Some(agent) = s.model.agents.iter_mut().find(|one| one.id == agent) {
            agent.name = long.repeat(3);
            agent.model = long.repeat(2);
        }
        s.edit_shown(|page| page.set_title(long.repeat(2)));
    }
    if matches!(scene, 1 | 2 | 3 | 6) {
        let binding = super::binding::of(s.windows.first_id(), 2, &agent);
        *s.windows.scene_mut().chat_detail_open =
            Some(super::detail::Opened::new(2, binding, scene != 1));
    }
    s.sync_chat_panes(s.windows.first_id());
}

/// The recorded chat in which the person spoke to the Alfonso on a voice
/// call twice: the call module's record holds their words from the first
/// time, and no record came for the second. The left pane shows the
/// conversation alone and the right one everything, so the picture holds
/// both forms of a hand-off.
pub fn hand_off(s: &mut App) {
    use super::levels::{Detail, Level};
    let Some(agent) = show(s) else { return };
    let page = reply(include_bytes!(
        "../../fixtures/phone-reader-simple-hand-off-v6/02-full-page.json"
    ));
    let records = reply(include_bytes!(
        "../../fixtures/phone-reader-simple-hand-off-v6/03-hand-off-records.json"
    ));
    let chat = s.saved_chat_of(&agent);
    let mut sample = Sample::of_page(&page);
    let _ = sample.knows(&records);
    s.data.hold_chat_list(&chat, &sample);
    let mut tree = s.windows.scene().view.root.clone();
    let (_, root) = tree.group_mut(1).unwrap();
    root.set_chat_detail(
        2,
        Detail {
            level: Some(Level::Conversation),
            ..Detail::default()
        },
    );
    let one = root.clone();
    let mut two = views::Node::pane(3, Component::Chat);
    two.set_chat_detail(
        3,
        Detail {
            level: Some(Level::Everything),
            ..Detail::default()
        },
    );
    *root = alfonso_core::views::row(vec![
        (one, views::Extent::Fr(1.)),
        (two, views::Extent::Fr(1.)),
    ]);
    s.set_shown_root(tree);
    s.sync_chat_panes(s.windows.first_id());
}

/// Gives the first Alfonso on the rail one message of the person's for each
/// way a message can stand before its chat holds it, so a picture can show
/// them all. Nothing is sent: each is made as a message with nowhere to go
/// and then set to the state it shows.
pub(crate) fn sent_states(s: &mut App) {
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    let stand = [
        ("Is the release ready to tag?", SendState::Sending),
        ("And the notes?", SendState::Taken),
        (
            "Ship it when the checks pass.",
            SendState::NotSent(alfonso_core::wire::reconnect::NO_LINK_REASON.into()),
        ),
        ("Did the build pass?", SendState::Unconfirmed),
        ("Start the rollout.", SendState::DeferredByMove),
    ];
    for (words, state) in stand {
        let sent = outbox::refused(&agent, words.into(), Vec::new(), "", s.model.now);
        let id = sent.id.clone();
        s.data.outbox.sent.push(sent);
        s.data.outbox.set_state(&id, state);
    }
}

/// Gives the Focus page's Alfonso a chat whose owner refuses apps a read.
pub(crate) fn not_readable(s: &mut App) {
    use alfonso_core::wire::{Op, transcript::NotReadable};
    use serde_json::json;

    s.show_page("Focus");
    let agent = s.windows.scene().focus.clone();
    let key = ("broca".into(), "sample-unreadable-chat".into());
    let row = json!({"agentId": agent, "activity": "idle", "residence": {
        "harness": key.0, "session": key.1, "state": "active"
    }});
    s.data.residences.rows.insert(
        agent,
        serde_json::from_value(row).expect("sample residence"),
    );
    let refusal = NotReadable::from_code(
        Op::OccipitalTranscriptPage.name(),
        NotReadable::CODE,
        "the sample chat’s owner has not allowed apps to read it",
    )
    .unwrap();
    s.data.refuse_chat_read(&key, refusal);
    let refusal = Failure::Refused {
        code: NotReadable::CODE.into(),
        message: "the sample chat’s owner has not allowed apps to read it".into(),
        detail: None,
    };
    s.data.refuse_chat_list(&key, refusal);
}
