//! Disconnected sample pictures; the synthetic replies go through the live
//! decoders.

use alfonso_core::wire::{
    flows::{self, GroupKey, Page, StateFilter, Tab},
    persona_flows,
};
use rune::TextEdit;
use serde_json::{Value, json};

use super::App;
use crate::panes::sign_ins::flow_key_scenes::{self as keys, Look};

/// One of Basal's recordings of a version that waits for its keys or was
/// refused them, in the folders `fixtures/flows-phone-v1-*`.
macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!("../../../fixtures/flows-phone-v1-", $name, ".json"))
    };
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("flows-restore", |s| {
        super::restore::scene(s, None, false, false)
    }),
    ("flows-restore-ready", |s| {
        super::restore::scene(s, Some(super::restore::Row::CanGoOn), false, false)
    }),
    ("flows-restore-reminders", |s| {
        super::restore::scene(s, Some(super::restore::Row::Reminders), false, false)
    }),
    ("flows-restore-changed", |s| {
        super::restore::scene(s, None, true, false)
    }),
    ("flows-restore-paired", |s| {
        super::restore::scene(s, None, false, true)
    }),
    ("flows-story-rest", |s| story(s, "rest")),
    ("flows-story-group", |s| story(s, "group")),
    ("flows-story-persona", |s| story(s, "persona")),
    ("flows-story-templates", |s| story(s, "templates")),
    ("flows-story-search", |s| story(s, "search")),
    ("flows-story-failed", |s| story(s, "failed")),
    ("flows-story-removed", |s| story(s, "removed")),
    ("flows-story-missing-metadata", missing_metadata),
    ("flows-story-long", long),
    ("flows-story-fleet", |s| fleet(s, Fleet::Rest)),
    ("flows-story-fleet-group", |s| fleet(s, Fleet::Group)),
    ("flows-story-fleet-persona", |s| fleet(s, Fleet::Persona)),
    ("flows-story-fleet-wide", |s| fleet(s, Fleet::Wide)),
    ("flows-story-fleet-templates", |s| {
        fleet(s, Fleet::Templates)
    }),
    ("flows-managed", |s| managed(s, false)),
    ("flows-reminders", reminders),
    ("flows-ended-automation", |s| ends_at(s, END_TIME, END_TIME)),
    ("flows-managed-long", |s| managed(s, true)),
    ("flows-picker", |s| picker(s, "")),
    ("flows-picker-typed", |s| picker(s, "ck")),
    ("flows-picker-none", |s| picker(s, "xyz")),
    ("flows-picker-long", picker_long),
    ("flows-group", |s| group(s, InGroup::Some)),
    ("flows-group-empty", |s| group(s, InGroup::Empty)),
    ("flows-group-empty-long", |s| group(s, InGroup::EmptyLong)),
    ("flows-first-needs-key", |s| {
        attempt(s, recorded!("connect-needed/overview-first-waiting"), None);
    }),
    ("flows-first-waiting", |s| {
        attempt(s, recorded!("key-wait/overview-first-waiting"), None);
    }),
    ("flows-first-ended", |s| {
        attempt(s, recorded!("key-wait/overview-first-ended"), None);
    }),
    ("flows-first-deadline", |s| {
        attempt(s, recorded!("key-wait/overview-first-deadline"), None);
    }),
    ("flows-update-needs-key", |s| {
        let details = recorded!("connect-needed/details-update-waiting");
        attempt(
            s,
            recorded!("connect-needed/overview-update-waiting"),
            Some(details),
        );
    }),
    ("flows-update-waiting", |s| {
        let details = recorded!("key-wait/details-update-waiting");
        attempt(
            s,
            recorded!("key-wait/overview-update-waiting"),
            Some(details),
        );
    }),
    ("flows-update-ended", |s| {
        let details = recorded!("key-wait/details-update-ended");
        attempt(
            s,
            recorded!("key-wait/overview-update-ended"),
            Some(details),
        );
    }),
    ("flows-update-deadline", |s| {
        let details = recorded!("key-wait/details-update-deadline");
        attempt(
            s,
            recorded!("key-wait/overview-update-deadline"),
            Some(details),
        );
    }),
    ("flows-first-long", |s| {
        attempt_long(s, recorded!("connect-needed/overview-first-waiting"));
    }),
    ("flows-update-long", |s| {
        attempt_long(s, recorded!("connect-needed/overview-update-waiting"));
    }),
    // The same first install and update on the computer that filed them, so
    // their key has its button, and what the button's form shows.
    ("flows-key-first", |s| single_key(s, Look::Button)),
    ("flows-key-update", |s| {
        let details = recorded!("connect-needed/details-update-waiting");
        attempt(
            s,
            recorded!("connect-needed/overview-update-waiting"),
            Some(details),
        );
        keys::show(s, Look::Button);
    }),
    ("flows-key-waits", |s| single_key(s, Look::Waiting)),
    ("flows-key-single", |s| single_key(s, Look::Form)),
    ("flows-key-values", |s| values_key(s, Look::Form)),
    ("flows-key-has-key", |s| single_key(s, Look::HasKey)),
    ("flows-key-too-many", |s| single_key(s, Look::TooMany)),
    ("flows-key-name", |s| single_key(s, Look::Name)),
    ("flows-key-named", |s| single_key(s, Look::Named)),
    ("flows-key-named-long", |s| single_key(s, Look::NamedLong)),
    ("flows-key-values-name", |s| values_key(s, Look::Name)),
    ("flows-key-lost", |s| single_key(s, Look::Lost)),
];

/// The recorded first install that waits for a single key.
fn single_key(s: &mut App, look: Look) {
    attempt(s, recorded!("connect-needed/overview-first-waiting"), None);
    keys::show(s, look);
}

/// The same install, asking for a key of several values instead.
fn values_key(s: &mut App, look: Look) {
    let recorded = recorded!("connect-needed/overview-first-waiting");
    let mut reply: Value = serde_json::from_str(recorded).expect("a recorded reply");
    let asked = &mut reply["response"]["result"]["flows"][0]["connect_needed"][0];
    asked["provider"] = "appstoreconnect".into();
    asked["name"] = "appstoreconnect".into();
    attempt(s, &reply.to_string(), None);
    keys::show(s, look);
}

pub(crate) fn story(s: &mut App, name: &str) {
    // The sample companies, flows and their words are synthetic. Basal supplies
    // the same fields for the real place; the window does not substitute these.
    let data: Value = serde_json::from_slice(include_bytes!("story_replies.json"))
        .expect("synthetic flow replies");
    let data = &data[name];
    let shown = flows::overview(&data["overview"]).expect("storyboard overview");
    assert!(shown.1.is_empty(), "{:?}", shown.1);
    s.model.now = shown.0.as_of;
    s.show_view_keyed("Flows");
    let held = &mut s.data.flows;
    held.apply_list(None, Ok(shown));
    let catalog = flows::templates(&data["catalog"]).expect("storyboard templates");
    assert!(!catalog.is_empty());
    held.templates = Some(Ok(catalog));
    if let Some(picked) = data["picked"].as_str() {
        super::rules::pick(held, picked.into());
        held.apply_details(picked.into(), flows::details(&data["detail"]));
    }
    if let Some(template) = data["opened"]["Template"].as_str() {
        held.opened.insert(GroupKey(template.into()));
    }
    if let Some(persona) = data["opened"]["Persona"].as_object() {
        let package = persona["package"].as_str().unwrap();
        let id = persona["id"].as_str().unwrap();
        held.opened.insert(GroupKey(package.into()));
        let list = json!({"result":{"agent_id":"Abel","persona":{"id":id,"sha256":"synthetic"},"flows":[{
            "package":package,"kind":"instance","state":"off","off":true,"declared_version":1,
        }]}});
        held.personas.insert(
            "Abel".into(),
            persona_flows::list_reply(&serde_json::to_vec(&list).unwrap()),
        );
    }
    if let Some(template) = data["template"].as_str() {
        held.tab = Tab::Templates;
        held.picked_template = Some(template.into());
    }
    if let Some(query) = data["search"].as_str() {
        let own = &mut s.windows.scene_mut().panes.flows;
        own.query = TextEdit::new(query);
        own.search_scene = true;
    }
    if data["failed"] == true {
        held.filter = StateFilter::Failed;
    }
    if data["removed"].is_object() {
        held.show_removed = true;
        let pages = held.removed.entry(None).or_default();
        assert_eq!(pages.begin(false), Some(Page::First));
        pages.apply(Page::First, flows::overview(&data["removed"]));
    }
}

pub(crate) fn missing_metadata(s: &mut App) {
    let overview = serde_json::from_slice(include_bytes!(
        "../../../fixtures/flows-phone-v1/overview-copies-and-removed.json"
    ))
    .unwrap();
    let answer = flows::overview(&overview).unwrap();
    s.model.now = answer.0.as_of;
    s.show_view_keyed("Flows");
    let held = &mut s.data.flows;
    held.apply_list(None, Ok(answer));
    let catalog = serde_json::from_slice(include_bytes!(
        "../../../fixtures/flows-phone-v1/templates.json"
    ))
    .unwrap();
    held.templates = Some(flows::templates(&catalog));
    held.opened.insert(GroupKey("phone-persona".into()));
    held.opened.insert(GroupKey("phone-template".into()));
}

pub(crate) fn long(s: &mut App) {
    story(s, "group");
    let name = "ThisIsAVeryLongWordThatMustWrapWithoutPushingTheCountOrChipOffTheRow";
    let text = format!("{} — what one copy does.", name.repeat(2));
    let held = &mut s.data.flows;
    for template in held.templates.as_mut().unwrap().as_mut().unwrap() {
        template.title = Some(name.repeat(2));
        template.purpose = Some(text.clone());
    }
    for flow in &mut held.lists.get_mut(&None).unwrap().as_mut().unwrap().flows {
        flow.title = name.repeat(2);
        flow.purpose = text.clone();
        if let Some(display) = &mut flow.display.name {
            display.text = flow.title.clone();
        }
    }
    for details in held
        .details
        .values_mut()
        .filter_map(|reply| reply.as_mut().ok())
    {
        details.flow.purpose = text.clone();
    }
}

pub(super) const END_TIME: i64 = 1_777_593_600_000;

pub(super) fn ends_at(s: &mut App, now: i64, end: i64) {
    let agent = s.model.agents[0].id.clone();
    let row = json!({
        "flow_id": "daily-check-in", "title": "Daily check-in", "state": "enabled", "version": 1,
        "purpose": "Checks for changes that need your attention.",
        "trigger": "daily at 09:47", "owner": agent,
        "audience": {"kind": "agent", "id": agent},
        "expires_at_ms": end,
        "when": {"repeats": true, "schedule": {"cron": "47 9 * * *", "tz": "UTC"}},
        "last_run": {"at_ms": end - 3_600_000, "outcome": "succeeded"},
        "allowed_actions": ["uninstall"],
    });
    s.model.now = now;
    s.show_view_keyed("Flows");
    let held = &mut s.data.flows;
    held.apply_list(
        None,
        flows::overview(&json!({"as_of_ms": now, "flows": [&row]})),
    );
    super::rules::pick(held, "daily-check-in".into());
    let mut detail = row;
    detail["runs"] = json!([{
        "run_id": "daily-check-in-last-run", "outcome": "succeeded", "trigger": "schedule",
        "admitted_at_ms": end - 3_600_000,
    }]);
    held.apply_details("daily-check-in".into(), flows::details(&detail));
}

/// Two reminders of one Fonso at different times, and a third whose time went
/// by while it was paused. The first is picked, so its details say what it
/// is about.
fn reminders(s: &mut App) {
    let now = 1_777_593_600_000_i64;
    let agent = s.model.agents[0].id.clone();
    let row = |id: &str, note: &str, at: &str| {
        json!({
            "flow_id": id, "title": "Reminder", "state": "enabled", "version": 7,
            "purpose": "Wake a Fonso once at a requested time.", "trigger": format!("at {at}"),
            "template": "reminder", "params": {"note": note, "at": at},
            "made_by": {"kind": "agent", "agent_id": agent}, "owner": agent,
            "audience": {"kind": "agent", "id": agent},
            "expires_at_ms": now + 172_800_000,
            "when": {"repeats": false, "schedule": {"at": at}},
            "allowed_actions": ["pause", "uninstall"],
        })
    };
    let rows = [
        row(
            "reminder_06b2bde9",
            "Pay the electricity bill. The invoice is in the kitchen folder, and the \
             amount has to match the meter reading from Monday.",
            "2026-05-01T18:00:00Z",
        ),
        row(
            "reminder_41c0aa17",
            "Call the dentist",
            "2026-05-01T19:30:00Z",
        ),
        row(
            "reminder_9e52f3d8",
            "Water the plants",
            "2026-04-30T18:00:00Z",
        ),
    ];
    let picked = rows[0].clone();
    let shown = flows::overview(&json!({"as_of_ms": now, "flows": rows, "removed_count": 0}))
        .expect("three reminders");
    assert!(shown.1.is_empty(), "{:?}", shown.1);
    s.model.now = now;
    s.show_view_keyed("Flows");
    let held = &mut s.data.flows;
    held.apply_list(None, Ok(shown));
    held.templates = Some(flows::templates(&json!({"templates": [{
        "name": "reminder", "title": "Reminder", "version": 7, "copies": 3,
        "purpose": "Wake a Fonso once at a requested time.",
        "params": [{"name": "note", "title": "Note"}, {"name": "at", "title": "When"}],
    }]})));
    super::rules::pick(held, "reminder_06b2bde9".into());
    held.apply_details("reminder_06b2bde9".into(), flows::details(&picked));
    held.opened.insert(GroupKey("reminder".into()));
}

/// Basal's samples of who keeps a copy in place, in one list: a copy a
/// persona keeps, its group open; one a module keeps, picked, so its details
/// say why it can't be uninstalled; and two copies Alfonsos made
/// themselves. `long` gives the module a name too long for one line.
fn managed(s: &mut App, long: bool) {
    let samples: [&[u8]; 4] = [
        include_bytes!("../../../fixtures/flows-phone-v1/overview-managed-by-persona.json"),
        include_bytes!("../../../fixtures/flows-phone-v1/overview-managed-by-module.json"),
        include_bytes!("../../../fixtures/flows-phone-v1/overview-own-remind-at.json"),
        include_bytes!("../../../fixtures/flows-phone-v1/overview-own-docs-proposals.json"),
    ];
    let mut rows = Vec::new();
    for sample in samples {
        let sample: Value = serde_json::from_slice(sample).expect("pinned overview");
        rows.extend(sample["flows"].as_array().expect("pinned flows").clone());
    }
    let kept = rows[1].clone();
    let picked = kept["flow_id"].as_str().expect("a flow id").to_owned();
    let overview =
        flows::overview(&json!({"as_of_ms":1777593600000_i64,"flows":rows,"removed_count":0}))
            .expect("pinned overview");
    assert!(overview.1.is_empty(), "{:?}", overview.1);
    s.model.now = overview.0.as_of;
    s.show_view_keyed("Flows");
    let name = if long {
        "ThisIsAVeryLongModuleNameThatMustWrapInsideTheDetails".repeat(2)
    } else {
        "Magic Context".into()
    };
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
                {"module_id":"magic-context","display_name":name,"roles":[],"control_ops":[]},
            ]}))
            .expect("module names"),
        ));
    let held = &mut s.data.flows;
    held.apply_list(None, Ok(overview));
    held.templates = Some(Ok(Vec::new()));
    held.opened.insert(GroupKey("board-tidy".into()));
    super::rules::pick(held, picked.clone());
    held.apply_details(picked, flows::details(&kept));
}

/// The recorded overview `reply` at the first Alfonso in the rail, its one
/// flow picked, with what the recording `details` says of it in full. The
/// app's clock stands five seconds before the recorded keys' time is up.
fn attempt(s: &mut App, reply: &str, details: Option<&str>) {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    // The recordings' Alfonso is not one of the sample's.
    let result = |recording: &str| -> Value {
        let named = recording.replace("agent_0123456789abcdef", &agent);
        let mut value: Value = serde_json::from_str(&named).expect("a recorded reply");
        value["response"]["result"].take()
    };
    let answer = flows::overview(&result(reply)).expect("a recorded overview");
    assert!(answer.1.is_empty(), "{:?}", answer.1);
    let picked = answer.0.flows[0].id.clone();
    s.clock.pin_sample_at(115_000);
    s.model.now = answer.0.as_of;
    s.show_view_keyed("Flows");
    let held = &mut s.data.flows;
    super::rules::change_scope(held, Some(agent.clone()));
    held.apply_list(Some(agent.clone()), Ok(answer));
    held.templates = Some(Ok(Vec::new()));
    super::rules::pick(held, picked.clone());
    if let Some(details) = details {
        held.apply_details(picked, flows::details(&result(details)));
    }
}

/// [`attempt`] with long words wherever Basal's own words go.
fn attempt_long(s: &mut App, reply: &str) {
    let word = "AVeryLongWordThatMustWrapWithoutPushingAnythingOutOfSight";
    let mut long: Value = serde_json::from_str(reply).expect("a recorded reply");
    let row = &mut long["response"]["result"]["flows"][0];
    row["title"] = format!("Title{word}{word}").into();
    row["purpose"] = format!("Purpose {word} {word} and what it does").into();
    let asked = if row["update_pending"].is_object() {
        &mut row["update_pending"]["connect_needed"][0]
    } else {
        &mut row["connect_needed"][0]
    };
    asked["name"] = format!("connection-{word}{word}").into();
    attempt(s, &long.to_string(), None);
}

/// The fleet-shaped list with the Alfonso picker open under its button and
/// `query` typed into its search field.
fn picker(s: &mut App, query: &str) {
    fleet(s, Fleet::Rest);
    open_picker(s, query);
}

fn open_picker(s: &mut App, query: &str) {
    let pane = s
        .windows
        .scene()
        .view
        .root
        .panes()
        .iter()
        .find(|(_, kind)| *kind == crate::views::Component::Flows)
        .map(|(id, _)| *id)
        .expect("the Flows place shows its list");
    let opened = super::controls::scope_picker(s, pane);
    *s.windows.scene_mut().picker = crate::ui::picker::Window::scene(opened, query);
}

/// An Alfonso with a name too long for its row, picked, so the button and
/// the picker's row both have to make it give way.
fn picker_long(s: &mut App) {
    fleet(s, Fleet::Rest);
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    if let Some(named) = s.model.agents.iter_mut().find(|one| one.id == agent) {
        named.name = "ThisIsAVeryLongAlfonsoNameThatMustGiveWayInTheButtonAndTheRow".into();
    }
    super::rules::change_scope(&mut s.data.flows, Some(agent));
    open_picker(s, "");
}

/// What a picture of the fleet-shaped sample shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fleet {
    /// The list at rest, with nothing picked.
    Rest,
    /// The board tidies' group open.
    Group,
    /// One Alfonso's board tidy picked, a flow its persona gives it.
    Persona,
    /// A flow for every Alfonso, installed on its own, picked.
    Wide,
    /// The same flow, with its list of module requests collapsed.
    Actions,
    /// The Templates tab, with nothing picked.
    Templates,
}

pub(crate) const BOARD_HYGIENE: &str = "board-hygiene";

pub(crate) fn board_hygiene(s: &mut App) {
    fleet(s, Fleet::Actions);
}

/// Flows shaped as Basal sends a real fleet's: one board tidy given by two
/// personas that share the title "Alfonso", template copies some of which
/// name the persona that approves them, templates Basal sends without a
/// title or an icon, a purpose nine lines long in the narrow list, and a
/// flow for every Alfonso installed on its own. The words are synthetic and
/// go through the live decoders.
fn fleet(s: &mut App, shown: Fleet) {
    let data: Value = serde_json::from_slice(include_bytes!("fleet_replies.json"))
        .expect("synthetic fleet replies");
    let overview = flows::overview(&data["overview"]).expect("fleet overview");
    assert!(overview.1.is_empty(), "{:?}", overview.1);
    s.model.now = overview.0.as_of;
    s.show_view_keyed("Flows");
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &serde_json::from_value(data["modules"].clone()).expect("fleet module names"),
        ));
    let held = &mut s.data.flows;
    held.apply_list(None, Ok(overview));
    held.templates = Some(flows::templates(&data["catalog"]));
    let picked = match shown {
        Fleet::Persona => Some("board-tidy_mc"),
        Fleet::Wide | Fleet::Actions => Some(BOARD_HYGIENE),
        _ => None,
    };
    if let Some(picked) = picked {
        super::rules::pick(held, picked.into());
        held.apply_details(picked.into(), flows::details(&data["details"][picked]));
    }
    if matches!(shown, Fleet::Group | Fleet::Persona) {
        held.opened.insert(GroupKey("board-tidy".into()));
    }
    if shown == Fleet::Persona {
        let list = json!({"result":{"agent_id":"Mae","persona":{"id":"alfonso","sha256":"synthetic"},"flows":[{
            "package":"board-tidy","kind":"instance","state":"on","off":false,"declared_version":3,
        }]}});
        held.personas.insert(
            "Mae".into(),
            persona_flows::list_reply(&serde_json::to_vec(&list).unwrap()),
        );
    }
    if shown == Fleet::Wide {
        super::rules::toggle_calls(held, BOARD_HYGIENE, "prefrontal");
    }
    if shown == Fleet::Templates {
        held.tab = Tab::Templates;
    }
}

/// What a picture of a Flows pane in an Alfonso's group shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InGroup {
    /// Mae's flows, with some of them removed.
    Some,
    /// No flow for Mae.
    Empty,
    /// No flow for Mae, named too long for one line.
    EmptyLong,
}

/// Mae's Focus page with Flows in place of its Board, tall enough for the
/// search and the state filter, and of its Timeline, too short for them.
/// Every Alfonso's flows are the fleet-shaped sample's; Mae's are the ones
/// Basal's read for Mae would hold of them: its own board tidy and reminder,
/// and the flow for every Alfonso.
fn group(s: &mut App, shown: InGroup) {
    use crate::views::Component;

    fleet(s, Fleet::Rest);
    let data: Value = serde_json::from_slice(include_bytes!("fleet_replies.json"))
        .expect("synthetic fleet replies");
    let mine = [
        "board-tidy_mc",
        "remind-at_0a1b2c3d4e5f6071",
        "board-hygiene",
    ];
    let rows: Vec<Value> = match shown {
        InGroup::Some => data["overview"]["flows"]
            .as_array()
            .expect("fleet flows")
            .iter()
            .filter(|flow| mine.contains(&flow["flow_id"].as_str().unwrap_or_default()))
            .cloned()
            .collect(),
        InGroup::Empty | InGroup::EmptyLong => Vec::new(),
    };
    let removed = if shown == InGroup::Some { 2 } else { 0 };
    let read = json!({
        "as_of_ms": data["overview"]["as_of_ms"],
        "flows": rows,
        "removed_count": removed,
    });
    let answer = flows::overview(&read).expect("Mae's overview");
    assert!(answer.1.is_empty(), "{:?}", answer.1);
    s.data.flows.apply_list(Some("Mae".into()), Ok(answer));
    if shown == InGroup::EmptyLong
        && let Some(named) = s.model.agents.iter_mut().find(|one| one.id == "Mae")
    {
        named.name = "ThisIsAVeryLongAlfonsoNameThatMustWrapInTheEmptyLook".into();
    }
    s.show_view_keyed("Focus");
    let mut root = s.windows.scene().view.root.clone();
    let group = root.groups()[0].0;
    root.set_agent(group, "Mae");
    for kind in [Component::Board, Component::Timeline] {
        let pane = root
            .panes()
            .into_iter()
            .find(|(_, component)| *component == kind)
            .expect("the Focus page holds it")
            .0;
        assert!(root.set_component(pane, Component::Flows));
    }
    s.set_shown_root(root);
    *s.windows.scene_mut().focus = "Mae".into();
}
