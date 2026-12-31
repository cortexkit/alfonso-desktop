//! The Settings protection page's scenes, over the Settings scenes' list of
//! modules like a real computer's (`fleet.rs`): the page off and on, what
//! waits, the notice that offers the protection, the reviews of turning it on
//! and off, and a module's page with everything an update can bring to a
//! setting. The replies are Subconscious's pinned samples
//! (`fixtures/config-stamp-v1`, `fixtures/config-settings-v1`) with these
//! modules' settings in place of their own. Since when it is on, and where a
//! program comes from, no pinned sample says yet: the scenes add both in the
//! form the service has announced.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::approval::{Answer, Approval, Planned, Read, Request, Served};
use alfonso_core::panes::settings::file_change::Read as WaitingRead;
use alfonso_core::wire::settings::approval::{ApprovalStatus, Turn, decode_approval};
use alfonso_core::wire::settings::file_change::decode_status;
use alfonso_core::wire::settings::{DraftKey, Level, PlanView, decode_plan};
use serde_json::{Value, json};

use super::super::approval_page;
use super::{file_change, fleet};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::App;

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/config-stamp-v1/", $name))
    };
}

macro_rules! sample_025_40 {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/core-0.25.40-pretag/config-settings-v1/",
            $name
        ))
    };
}

/// The recorded sentence of a computer whose service can't ask yet.
const CANT_ASK: &str = "CortexKit can't ask whether it's you yet. Set it up with `ck setup \
     operator-prompt`. It needs your administrator password once.";

pub(in crate::panes::settings) const CARD_NOT_SENT_SAMPLE: &[u8] = include_bytes!(
    "../../../../fixtures/config-plan-programs-v1-pretag/settings-card-not-sent.json"
);

pub(crate) const APPROVAL_SCENES: &[crate::Scene] = &[
    ("settings-approval-off", |s| {
        page(s, status(sample!("status-unstamped.json")))
    }),
    ("settings-approval-on", |s| {
        page(s, since(sample!("status-stamped.json"), true))
    }),
    ("settings-approval-no-card", |s| {
        let mut reply = body(sample!("status-stamped.json"));
        reply["status"]["pending_settings_card_reason"] =
            json!("no approving device to send the card to");
        page(s, decode_approval(reply.to_string().as_bytes()).unwrap());
    }),
    ("settings-approval-only-this-computer", |s| {
        let rows: Vec<Value> = serde_json::from_slice(CARD_NOT_SENT_SAMPLE).unwrap();
        let details = rows
            .iter()
            .find(|row| row["pending_settings_card_code"] == "only_this_computer")
            .unwrap();
        card_not_sent(s, details);
    }),
    ("settings-approval-offer", |s| {
        page(s, status(sample!("status-unstamped.json")));
        offer(s);
        s.windows.scene_mut().panes.settings.page = Page::Module("magic-context".into());
    }),
    ("settings-approval-on-waiting", |s| {
        page(s, two_wait());
        file_change::install_fonsos_change(s);
    }),
    ("settings-project-waits-everywhere", |s| {
        file_change::project_waits(s, false)
    }),
    ("settings-project-file-review", file_change::project_review),
    ("settings-approval-project-files", |s| {
        page(s, since(sample!("status-stamped.json"), true));
        file_change::project_files(s, true);
    }),
    ("settings-approval-not-known", |s| {
        page(s, status(sample!("status-stamped.json")));
        read(s, Err("no answer".into()), None);
    }),
    ("settings-approval-cant-ask", |s| {
        page(s, status(sample!("status-unstamped.json")));
        read(
            s,
            Ok(status(sample!("status-unstamped.json"))),
            Some(json!({"state": "setup_required", "reason": "rule_missing", "message": CANT_ASK})),
        );
    }),
    ("settings-approval-turn-on", |s| turn_on(s, &settings())),
    (
        "settings-approval-turn-on-not-standard",
        turn_on_not_standard,
    ),
    ("settings-approval-turn-on-standard", |s| {
        page(s, status(sample!("status-unstamped.json")));
        let reply = body(sample!("stamp-plan.standard.json"));
        let plan = decode_plan(reply.to_string().as_bytes()).unwrap();
        review(s, Planned::Plan(Box::new(plan)));
    }),
    ("settings-approval-turn-on-checking", |s| {
        turn_on(s, &settings());
        press(s, None, None);
    }),
    ("settings-approval-turn-on-declined", |s| {
        turn_on(s, &settings());
        press(s, Some(Answer::Declined), None);
    }),
    ("settings-approval-turn-on-changed", |s| {
        turn_on(s, &settings());
        let again = Planned::Plan(Box::new(stamp(&settings())));
        press(s, Some(Answer::Changed), Some(again));
    }),
    ("settings-approval-turn-on-unreadable", |s| {
        page(s, status(sample!("status-unstamped.json")));
        if let Some(Ok(modules)) = &mut s.data.settings.modules
            && let Some(row) = modules
                .modules
                .iter_mut()
                .find(|row| row.module_id == "magic-context")
        {
            row.file_error = serde_json::from_value(json!({
                "code": "path_invalid",
                "message": "configuration input must be a regular non-symlink file",
                "path": "/Users/example/.config/cortexkit/magic-context.jsonc",
            }))
            .ok();
        }
        review(s, Planned::Unreadable("It can’t be read.".into()));
    }),
    ("settings-approval-turn-on-long", |s| turn_on(s, &long())),
    ("settings-approval-turn-off", |s| {
        page(s, two_wait());
        file_change::install_fonsos_change(s);
        review(s, Planned::Plan(Box::new(unstamp(&changes()))));
    }),
    ("settings-approval-turn-off-nothing", |s| {
        page(s, status(sample!("status-stamped.json")));
        review(s, Planned::Plan(Box::new(unstamp(&[]))));
    }),
    ("settings-approval-waiting-part", waiting_part),
    ("settings-approval-only-waiting-part", only_waiting_part),
    ("settings-approval-notes", update_notes),
];

/// The page on with two settings changed in modules that run and one part
/// (Chat Views) off whose changed settings the plan leaves out. The plan's
/// view is the pinned 0.25.40 sample's, with `settings_file_change` added as
/// `config.plan_get` adds it and these two settings in place of its one.
fn waiting_part(s: &mut App) {
    page(s, since(sample!("status-stamped.json"), true));
    let mut view: Value = serde_json::from_slice::<Value>(sample_025_40!(
        "plan-waiting-module.json"
    ))
    .unwrap()["reply"]["view"]
        .clone();
    view["plan"]["changeset"]["fields"] = json!([
        row("magic-context", "/clock_note", json!("30m"), json!("1h")),
        row(
            "aft",
            "/restrict_to_project_root",
            json!(true),
            json!(false)
        ),
    ]);
    view["settings_file_change"] = json!({
        "label": "A settings file changed",
        "files": [
            file_change::file("magic-context", "magic-context.jsonc"),
            file_change::file("aft", "aft.jsonc"),
        ]
    });
    let plan = decode_plan(
        json!({"op": "config.plan_get", "view": view})
            .to_string()
            .as_bytes(),
    )
    .expect("the pinned waiting-part plan reads");
    file_change::install_plan(s, plan);
}

/// The page on when only a part that doesn't run has changed settings: the
/// pinned `nothing_to_approve` sample's plan view unchanged.
fn only_waiting_part(s: &mut App) {
    page(s, since(sample!("status-stamped.json"), true));
    let view: Value = serde_json::from_slice::<Value>(sample_025_40!(
        "plan-nothing-to-approve.json"
    ))
    .unwrap()["reply"]["view"]
        .clone();
    let plan = decode_plan(
        json!({"op": "config.plan", "view": view})
            .to_string()
            .as_bytes(),
    )
    .expect("the pinned nothing-to-approve plan reads");
    file_change::install_plan(s, plan);
}

/// The settings of `file_change::fonsos_plan`, which wait in the files.
fn changes() -> [Value; 3] {
    [
        row("magic-context", "/clock_note", json!("30m"), json!("1h")),
        row("magic-context", "/rerank/top_n", json!(20), json!(10)),
        row(
            "aft",
            "/restrict_to_project_root",
            json!(true),
            json!(false),
        ),
    ]
}

fn body(bytes: &[u8]) -> Value {
    serde_json::from_slice::<Value>(bytes).unwrap()["reply"].clone()
}

fn status(sample: &[u8]) -> ApprovalStatus {
    decode_approval(body(sample).to_string().as_bytes()).unwrap()
}

/// [`status`] with the time approval was last turned on or off, or with none
/// where it never was.
fn since(sample: &[u8], on: bool) -> ApprovalStatus {
    let mut reply = body(sample);
    // 24 December 2026, 14:05 UTC.
    let at = on.then_some(1_798_121_100_000_i64);
    reply["status"]["approval"] = json!({"on": on, "since_ms": at});
    decode_approval(reply.to_string().as_bytes()).unwrap()
}

/// The computer never had approval turned on or off, and can ask "Verify
/// it's you", so the protection is offered.
pub(crate) fn offer(s: &mut App) {
    read(
        s,
        Ok(since(sample!("status-unstamped.json"), false)),
        Some(json!({"state": "ready", "message": "Verify it’s you works on this computer."})),
    );
}

/// Approval is on, and AFT's program file isn't the approved one. The
/// sentence is the recorded one of a refused start.
fn two_wait() -> ApprovalStatus {
    let check = body(include_bytes!(
        "../../../../fixtures/config-program-check-v1/needs-approval.json"
    ));
    let mut waits = check["modules"][0]["stopped"].clone();
    waits["module_id"] = json!("aft");
    let mut reply = body(sample!("status-hand-edited.json"));
    reply["status"]["waiting_programs"] = json!([waits]);
    reply["status"]["approval"] = json!({"on": true, "since_ms": 1_798_121_100_000_i64});
    decode_approval(reply.to_string().as_bytes()).unwrap()
}

fn change(s: &mut App, with: impl FnOnce(&mut Approval)) {
    Shown::apply(&mut s.data.settings_approval, |inbox| {
        with(&mut inbox.page);
        true
    });
}

/// Answers the read the page is due, as a live read would.
fn read(s: &mut App, status: Result<ApprovalStatus, String>, prompt: Option<Value>) {
    change(s, |page| {
        page.recheck();
        if let Some(Request::Read { serial }) = page.begin_read() {
            page.read_answered(
                serial,
                Read {
                    served: Served::Yes,
                    status,
                    prompt: prompt.map(|prompt| serde_json::from_value(prompt).unwrap()),
                    can_turn_on: true,
                },
            );
        }
    });
}

/// The page on a computer where approval stands as `status` says.
fn page(s: &mut App, status: ApprovalStatus) {
    fleet::page(s, Page::Approval);
    fleet::named_today(s);
    if let Some(Ok(modules)) = &mut s.data.settings.modules {
        modules.stamped = status.on == Some(true);
    }
    read(s, Ok(status), None);
}

/// A change with a plan to review, though the service sent no card and does
/// not count the plan among the proposals.
pub(in crate::panes::settings) fn card_not_sent(s: &mut App, details: &Value) {
    let mut reply = body(sample!("status-stamped.json"));
    reply["status"]["pending_proposals"] = json!(0);
    reply["status"]
        .as_object_mut()
        .unwrap()
        .extend(details.as_object().unwrap().clone());
    let body = serde_json::to_vec(&reply).unwrap();
    page(s, decode_approval(&body).unwrap());
    let card = decode_status(&body).unwrap();
    let waiting = &mut s.data.settings_waiting.waiting;
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    crate::source::settings_waiting::take_status_read(
        &mut s.data,
        serial,
        WaitingRead::Plan(Box::new(file_change::fonsos_plan(false))),
        card.no_card_code,
    );
}

/// Opens the review as the page's button does, answered with `planned`.
/// Nothing is sent: the scene answers each call itself.
fn review(s: &mut App, planned: Planned) {
    change(s, |page| {
        let turn = page.offer().map_or(Turn::On, |(turn, _)| turn);
        if let Some(Request::Plan { review, .. }) = page.open(turn) {
            page.planned(review, planned);
        }
    });
    let window = s.windows.first_id();
    s.open_dialog(
        window,
        Dialog::SettingsApproval(approval_page::SWITCH.to_owned()),
    );
}

/// Presses the review's button as the gate would let it through, and
/// answers it with `answer`, and the list read again after it with `again`.
fn press(s: &mut App, answer: Option<Answer>, again: Option<Planned>) {
    change(s, |page| {
        let operation = page.operation().expect("the review can be pressed");
        page.send(&operation);
        let next = answer.and_then(|answer| page.answered(&operation.target, answer));
        if let (Some(Request::Plan { review, .. }), Some(again)) = (next, again) {
            page.planned(review, again);
        }
    });
}

fn turn_on(s: &mut App, fields: &[Value]) {
    page(s, status(sample!("status-unstamped.json")));
    review(s, Planned::Plan(Box::new(stamp(fields))));
}

fn turn_on_not_standard(s: &mut App) {
    page(s, status(sample!("status-unstamped.json")));
    let mut reply = body(sample!("stamp-plan.not-standard.json"));
    let differences = reply["view"]["not_standard"].as_array_mut().unwrap();
    // The sample lists /settings_changes below the differences, but not /proxy.
    differences.extend([
        json!({
            "code": "setting_changed", "module_id": "daemon", "setting": "/settings_changes",
            "message": "CortexKit has another value for /settings_changes than Setup writes.",
            "file": "/home/example/cortexkit/daemon.jsonc"
        }),
        json!({
            "code": "setting_changed", "module_id": "daemon", "setting": "/proxy",
            "message": "CortexKit is set to use a proxy. Setup cannot tell whether it wrote that setting or whether another program wrote it later.",
            "file": "/home/example/cortexkit/settings-for-this-computer/working-configuration/network/daemon.jsonc"
        }),
    ]);
    let plan = decode_plan(reply.to_string().as_bytes()).unwrap();
    review(s, Planned::Plan(Box::new(plan)));
}

fn row(module: &str, path: &str, old: Value, new: Value) -> Value {
    json!({
        "apply": "live", "module_id": module, "path": path, "project_id": null,
        "old": {"kind": "value", "value": old}, "old_source": "default",
        "new": {"kind": "value", "value": new}, "new_source": "user", "reasons": []
    })
}

/// The settings that differ from their defaults on the scenes' computer: a
/// saved key among them, whose value the service hides.
fn settings() -> Vec<Value> {
    let set = |module, path, value| row(module, path, Value::Null, value);
    let mut key = set("magic-context", "/embedding/api_key", Value::Null);
    key["new"] =
        body(sample!("stamp.json"))["view"]["plan"]["changeset"]["fields"][1]["new"].clone();
    vec![
        set("aft", "/restrict_to_project_root", json!(true)),
        set("broca", "/bus_run_events_enabled", json!(true)),
        set("magic-context", "/clock_note", json!("1h")),
        set(
            "magic-context",
            "/embedding/provider",
            json!("openai-compatible"),
        ),
        key,
        set("magic-context", "/rerank/top_n", json!(10)),
    ]
}

/// Long words wherever a name or a value goes, and enough settings at their
/// defaults that only the rows near sight are built.
fn long() -> Vec<Value> {
    let set = |module: &str, path: &str, value| row(module, path, Value::Null, value);
    let mut rows = vec![
        set(
            "aft",
            "/a_setting_whose_name_goes_on_long_enough_to_need_the_whole_width_of_the_review",
            json!("https://models.example.org/a-store-address-long-enough-to-run-past-the-edge"),
        ),
        set(
            "aft",
            "/guidance",
            json!(
                "Answer in short sentences, name every file by its whole path, and say what \
                 you left out. "
                    .repeat(4)
            ),
        ),
    ];
    rows.extend((0..200).map(|at| {
        let mut row = set("aft", &format!("/limits/tool_{at:03}"), json!(at * 10));
        // The first review names what has its default as well.
        if at >= 6 {
            row["new_source"] = json!("default");
        }
        row
    }));
    rows
}

/// The recorded plan of `config.stamp` for the scenes' modules.
fn stamp(fields: &[Value]) -> PlanView {
    plan(sample!("stamp.json"), fields)
}

/// The recorded plan of `config.unstamp` with `fields` as what changes.
fn unstamp(fields: &[Value]) -> PlanView {
    plan(sample!("unstamp.json"), fields)
}

fn plan(sample: &[u8], fields: &[Value]) -> PlanView {
    let mut reply = body(sample);
    let changeset = &mut reply["view"]["plan"]["changeset"];
    changeset["fields"] = json!(fields);
    let checksum = changeset["apply_plan"]["reviewed_programs"]["a"].clone();
    changeset["apply_plan"]["reviewed_programs"] = fleet::today()
        .map(|module| (module.to_owned(), checksum.clone()))
        .collect::<serde_json::Map<_, _>>()
        .into();
    // Some modules have a second program. All of them come from a release but
    // the Model Runner, which was built on this computer.
    let programs = fleet::today()
        .filter(|module| *module != "broca")
        .map(|module| (module, ""));
    let second = fleet::today()
        .filter(|module| *module != "broca")
        .take(7)
        .map(|module| (module, "-helper"));
    reply["view"]["programs"] = programs
        .chain(second)
        .map(|(module, end)| {
            json!({"module_id": module, "name": format!("ck-{module}{end}"),
                "path": format!("/Users/example/.local/share/cortexkit/bin/ck-{module}{end}"),
                "bytes": 24_117_248, "sha256": checksum, "version": "1.4.0", "origin": "release",
                "signer": {"state": "signed", "name": "Developer ID Application: CortexKit",
                    "team": "ABCDE12345"}})
        })
        .chain([json!({"module_id": "broca", "name": "ck-broca",
            "path": "/Users/example/Projects/model-runner/target/release/ck-broca",
            "bytes": 61_341_696, "sha256": checksum, "origin": "development",
            "signer": {"state": "unsigned"}})])
        .collect::<Vec<_>>()
        .into();
    decode_plan(reply.to_string().as_bytes()).unwrap()
}

/// Magic Context's page after an update brought a setting, suggested another
/// value, no longer took one, and left a line of the file waiting. The
/// sentences are the recorded ones about these settings. Three settings that
/// stand between them are left out, so one picture holds all four.
fn update_notes(s: &mut App) {
    const LEFT_OUT: [&str; 3] = [
        "/execute_threshold_percentage",
        "/execute_threshold_tokens",
        "/keep_reasoning_tokens",
    ];
    fleet::magic_context(s);
    fleet::named_today(s);
    read(s, Ok(status(sample!("status-hand-edited.json"))), None);
    file_change::install(
        s,
        json!([row(
            "magic-context",
            "/language",
            json!(""),
            json!("English")
        )]),
        json!([file_change::file("magic-context", "magic-context.jsonc")]),
    );
    let notes = json!([
        {"code": "kept", "path": "/clock_note", "source": "earlier_version",
         "suggested": "15m", "version": "0.50.0",
         "message": "Version 0.50.0 suggests 15m instead of 30m."},
        {"code": "replaced", "path": "/history_budget_percentage", "version": "0.50.0",
         "message": "Version 0.50.0 doesn’t accept 0.9 any more, so 0.15 applies."},
        {"code": "new", "path": "/keep_subagents", "version": "0.50.0",
         "message": "New in version 0.50.0."},
        {"code": "waiting", "path": "/language", "version": "0.50.0",
         "message": "Your settings file sets this, and the setting is new in version 0.50.0. \
                     The line isn’t used until you approve it in Alfonso."},
    ]);
    let key = DraftKey::new("magic-context", Level::User);
    let mut show = Driver::level_reads(&s.data)
        .shown(&s.data.settings, &key)
        .expect("the scenes' modules have their settings read")
        .clone();
    show.notes = serde_json::from_value(notes).unwrap();
    let mut schema = s.data.settings.schemas["magic-context"]
        .as_ref()
        .expect("the scenes' modules have their schemas read")
        .clone();
    schema
        .fields
        .retain(|field| !LEFT_OUT.contains(&field.pointer.as_str()));
    super::super::sample::install(s, (schema, show));
}
