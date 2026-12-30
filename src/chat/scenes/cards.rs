//! Invented arrivals for pictures and window tests, decoded as real chat records.

use alfonso_chat::rows::steps::Thing;
use alfonso_core::wire::notices::NoticeRecord;
use serde_json::{Value, json};

use crate::{chat::levels::Level, state::App};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    Peer,
    Room,
    Work,
    Question,
    Sidekick,
    Approval,
    Ask,
    Flow,
    Notice,
    Mail,
    Module,
    Command,
    Running,
    Watch,
    MissingWork,
    ClosedApproval,
    Unknown,
    Consult,
    Campaign,
    Long,
    Batch,
}

impl Card {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Peer => "peer",
            Self::Room => "room",
            Self::Work => "work",
            Self::Question => "question",
            Self::Sidekick => "sidekick",
            Self::Approval => "approval",
            Self::Ask => "ask",
            Self::Flow => "flow",
            Self::Notice => "notice",
            Self::Mail => "mail",
            Self::Module => "module",
            Self::Command => "command",
            Self::Running => "running",
            Self::Watch => "watch",
            Self::MissingWork => "missing",
            Self::ClosedApproval => "closed",
            Self::Unknown => "unknown",
            Self::Consult => "consult",
            Self::Campaign => "campaign",
            Self::Long => "long",
            Self::Batch => "batch",
        }
    }

    fn message(self) -> String {
        format!("arrival-{}", self.name())
    }

    pub(crate) fn key(self) -> String {
        match self {
            Self::Batch => format!("message-{}:arrival:1", self.message()),
            Self::Ask => format!("message-{}:askAnswer:0", self.message()),
            _ => format!("message-{}:arrival:0", self.message()),
        }
    }
}

pub(crate) const CARDS: &[Card] = &[
    Card::Peer,
    Card::Room,
    Card::Work,
    Card::Question,
    Card::Sidekick,
    Card::Approval,
    Card::Ask,
    Card::Flow,
    Card::Notice,
    Card::Module,
    Card::Command,
    Card::Running,
    Card::Watch,
    Card::Unknown,
    Card::ClosedApproval,
    Card::Consult,
    Card::Campaign,
    Card::Batch,
];

const DELIVERED: &str = "The field notes are ready for the next reader.";
const DIGEST: &str = "One instrument needs a second reading.\n\nThe measurement is due before dusk.\n\nCheck it again or mark it for tomorrow.";
const MESSAGE: &str = "The western marker is in place.\n\nI left **two spares** beside the chart.";
const LOCATE: &str = "Now read the **western marker** before going farther.";

fn long_notice() -> String {
    let long = "NorthernRidgeSpectrophotometerCalibrationReference".repeat(4);
    let mut body = format!(
        "| Instrument | Calibration reference |\n| --- | --- |\n| Ridge | `{long}` |\n\n```text\n{long}\n```\n\n"
    );
    for n in 1..=52 {
        body.push_str(&format!("Line {n}: Compare the marker with the chart.\n"));
    }
    body
}

fn item(kind: &str, refs: Value, at: i64, excerpt: &str) -> Value {
    json!({"kind": kind, "refs": refs, "at": at, "excerpt": excerpt})
}

fn notice(family: &str, title: &str, at: i64, excerpt: &str) -> Value {
    item(
        "notice",
        json!({"family": family, "title": title}),
        at,
        excerpt,
    )
}

fn record(card: Card, at: i64) -> (Vec<Value>, String, Option<NoticeRecord>) {
    use Card::*;
    let (one, delivered) = match card {
        Mail => (
            item(
                "notice",
                json!({"family":"other", "title":"Not the subject", "about":{
                    "kind":"mail", "address":"billing@example.com", "count":1
                }}),
                at,
                "Private delivery instruction",
            ),
            "Private delivery instruction".into(),
        ),
        Peer => {
            let mut one = item(
                "peer_message",
                json!({"id": "pm_marker"}),
                at,
                "The western marker is in place.",
            );
            one["from"] = json!({"agent_id": "agent_orbit", "display_name": "ORBIT"});
            one["to"] = json!({"agent_id": "agent_north", "display_name": "NORTH"});
            (one, MESSAGE.into())
        }
        Room => (
            item(
                "room_post",
                json!({"room": "rm_field", "first_seq": 42, "last_seq": 42}),
                at,
                "ORBIT: The log is ready.",
            ),
            "##field-notes (rm_field)\n\nThe log is ready.".into(),
        ),
        Work | MissingWork | Consult | Campaign => {
            let (id, title) = match card {
                Work => ("wi_field_notes", "Field notes"),
                Consult => ("wi_review", "Chart review"),
                Campaign => ("wi_survey", "Northern survey"),
                _ => (
                    "wi_unlisted",
                    "The Northern Ridge Spectrophotometer Calibration and Remote Measurement Research Dossier",
                ),
            };
            (
                item(
                    "work_result",
                    json!({"item": id, "task": "bg_field_notes"}),
                    at,
                    &format!("{title} — finished"),
                ),
                DELIVERED.into(),
            )
        }
        Question => (
            item(
                "worker_question",
                json!({"ask":"ask_field", "task":"bg_field_notes"}),
                at - 60_000,
                "Should the notes include the original chart?",
            ),
            "Should the notes include the original chart?".into(),
        ),
        Sidekick => (
            item(
                "sidekick_answer",
                json!({"id":"sk_reference"}),
                at,
                "The reference is in the appendix.",
            ),
            "The reference is in the appendix.".into(),
        ),
        Approval | ClosedApproval => (
            item(
                "approval_card",
                json!({"id": if card == Approval {"acc_sample_ridge"} else {"acc_no_longer_waiting"}}),
                at,
                "May I download the public field chart?",
            ),
            "May I download the public field chart?".into(),
        ),
        Ask => (
            item(
                "ask_answer",
                json!({"ask":"ask_sample_ridge", "question":"Which chart?", "answer":{"option":"Western"}, "by":"default"}),
                at,
                "The western chart was selected.",
            ),
            "The western chart was selected.".into(),
        ),
        Flow => (
            notice(
                "flow_digest",
                "Evening checks",
                at,
                "evening-checks: One instrument needs a second reading.",
            ),
            DIGEST.into(),
        ),
        Notice => (
            notice("review", "Field notes", at, "The marker is ready."),
            "The marker is ready.".into(),
        ),
        Module => {
            return (
                vec![],
                "The module finished.\n\nIts **second paragraph** is held, too.".into(),
                Some(NoticeRecord {
                    sender: "example-notifier".into(),
                    view: "nv1:example-notifier:field:1".into(),
                    key: None,
                    data: json!({"text":"The shorter module record."}),
                }),
            );
        }
        Command | Running | Watch => {
            let (kind, view, status) = match card {
                Running => ("still_running", "bash_still_running", "running"),
                Watch => ("watch", "bash_watch", "running"),
                _ => ("finished", "bash_finished", "failed"),
            };
            let mut data = json!({"kind":kind,"status":status,"task_id":"bash-marker","command":"check-markers --ridge west","description":"Check the ridge markers"});
            if card == Command {
                data["duration_ms"] = json!(180000);
                data["exit_code"] = json!(1);
                data["output_cut"] = json!(true);
                data["output_preview"] = json!(
                    (1..=30)
                        .map(|n| format!(
                            "Mark {n:02}: Checked the painted distance from the ridge.\n"
                        ))
                        .collect::<String>()
                );
            } else {
                data["elapsed_ms"] = json!(1200000);
                data["output_cut"] = json!(false);
                data["output_preview"] = json!("Checking the ridge.\n");
                if card == Watch {
                    data["watch_reason"] = json!("pattern_match");
                }
            }
            let record = NoticeRecord {
                sender: "aft".into(),
                view: format!("nv1:aft:{view}:1"),
                key: None,
                data,
            };
            return (
                vec![],
                "The shell reported on a background command.".into(),
                Some(record),
            );
        }
        Unknown => (
            item(
                "a_kind_added_later",
                json!({}),
                at,
                "The morning reading is ready…",
            ),
            String::new(),
        ),
        Long => (
            notice(
                "review",
                &"NorthernRidgeSpectrophotometerCalibrationAndRemoteMeasurementReference".repeat(3),
                at,
                "Readings from the ridge.",
            ),
            long_notice(),
        ),
        Batch => {
            let first = notice("review", "Field checks", at, "The first survey is ready.");
            let second = notice("review", "Next marker", at, "Now read the western marker…");
            let third = notice("review", "Last steps", at, "Finish the chart.");
            let text = format!(
                "The first survey is ready.\n\n{}{LOCATE}\n\nFinish the chart.",
                "Another line in the first survey.\n\n".repeat(40)
            );
            return (vec![first, second, third], text, None);
        }
    };
    (vec![one], delivered, None)
}

/// The deliveries of `cards` at `at`, one message for each as a chat's page
/// gives them, the first numbered `first`, with what is recorded beside the
/// page in `wake` and `noticeRecord`.
pub(crate) fn deliveries(cards: &[Card], at: i64, first: usize) -> Vec<Value> {
    let message = |(index, card): (usize, &Card)| {
        let (items, delivered, module) = record(*card, at);
        let parts: Vec<Value> = if *card == Card::Peer {
            delivered
                .split("\n\n")
                .map(|text| json!({"type":"injected","text":text}))
                .collect()
        } else if delivered.is_empty() {
            vec![]
        } else {
            vec![
                json!({"type":"injected","text":format!("<system-reminder>\n{delivered}\n</system-reminder>")}),
            ]
        };
        // A module's own notice comes from it, and everything else from Prefrontal.
        let sender = module
            .as_ref()
            .map_or("prefrontal", |record| &record.sender);
        let mut message = json!({
            "messageId":card.message(),"ordinal":first+index,"role":"user","createdAtMs":at,
            "notice":{"sender":sender,"deliveredAs":"idle_start"},"parts":parts,
        });
        if !items.is_empty() {
            message["wake"] = json!({"items": items});
        }
        if let Some(module) = module {
            message["noticeRecord"] = json!(module);
        }
        message
    };
    cards.iter().enumerate().map(message).collect()
}

/// Gives the first Fonso the made-up deliveries as its chat, and returns the first.
pub(crate) fn setup(
    s: &mut App,
    cards: &[Card],
    level: Level,
) -> Option<crate::chat::items::Arrival> {
    if !s.sample() {
        return None;
    }
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    s.show_alone(agent.clone());
    let at = s.model.now;
    let page = json!({"messages": deliveries(cards, at, 1)});
    let things =
        super::Sample::of_page(&page).things_at(at, s.zone(), sentences::Language::English);
    let first = things.iter().find_map(|thing| match thing {
        Thing::Item(item) => match &**item {
            crate::chat::items::Item::Arrivals(arrivals) => arrivals.rows.first().cloned(),
            _ => None,
        },
        _ => None,
    });
    super::give_page(s, &agent, &page, level);
    s.pane_focus(None, 2, true);
    first
}

pub(crate) fn picture(s: &mut App, card: Card) {
    let Some(arrival) = setup(s, &[card], Level::Everything) else {
        return;
    };
    let reason = (card == Card::MissingWork).then_some(crate::dialog::work::lookup::NOT_FOUND);
    let page = crate::chat::arrival::page(&arrival, reason.map(str::to_owned), Default::default());
    crate::dialog::words::picture(s, s.windows.first_id(), page, card.key());
}

pub(crate) fn all(s: &mut App) {
    let _ = setup(s, CARDS, Level::Work);
}

pub(crate) fn mail(s: &mut App) {
    let _ = setup(
        s,
        &[Card::Room, Card::Mail, Card::Notice],
        Level::Everything,
    );
}
