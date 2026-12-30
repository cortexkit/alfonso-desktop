//! The copies' homes, joins and counts, replayed from the pinned overview,
//! persona flow list and configuration samples. Where a test needs reads
//! that agree with each other, it rewrites named fields of a pinned sample
//! here in test code; every published file stays as recorded.

use serde_json::{Value, json};

use super::*;
use crate::panes::persona_config::flow_groups::flow_groups;
use crate::panes::persona_config::{Context, Draft, Mode, Save};
use crate::wire::agent_configuration::configuration;
use crate::wire::flows as wire_flows;
use crate::wire::health::ModuleNames;
use crate::wire::persona_flows;

pub(super) const AGENT: &str = "agent_phone_owner";

#[test]
fn moved_copy_with_ended_card_is_not_counted_as_approval() {
    let values = rows(fixture!("flows-phone-v1.14-moved/overview-moved.json"));
    let flows = overview(values).flows;
    assert_eq!(home(&flows[0], None, false, MIDNIGHT).0, Home::Approval);
    assert_ne!(home(&flows[1], None, false, MIDNIGHT).0, Home::Approval);
}
/// 2026-05-01T00:00:00Z, when Basal read the pinned overviews.
pub(super) const MIDNIGHT: i64 = 1_777_593_600_000;
pub(super) const MINUTE: i64 = 60_000;
/// The persona the v1.8 configuration samples name. The composites give
/// the persona list and the copies the same one.
pub(super) const PERSONA: &str = "swe-head";
/// The copy ids the `default_head_configuration` sample claims for its two
/// automatic kinds.
pub(super) const BOARD_COPY: &str = "board-tidy_5439ff4579b8eead";
pub(super) const DOCS_COPY: &str = "sample-docs-proposals-copy";
pub(super) const REMINDER: &str = "remind-at_06b2bde9b081749c";

/// The reply of an agent-configuration-v1.8 sample, as recorded.
pub(super) fn configuration_sample(name: &str) -> Value {
    let samples: Value =
        serde_json::from_str(fixture!("agent-configuration-v1.8/samples.json")).unwrap();
    samples[name]["reply"].clone()
}

pub(super) fn draft(reply: &Value) -> Draft {
    Draft::new(configuration(&serde_json::to_vec(reply).unwrap()).unwrap())
}

/// The flows of a pinned overview, in its order.
pub(super) fn rows(sample: &str) -> Vec<Value> {
    let sample: Value = serde_json::from_str(sample).unwrap();
    sample.get("result").unwrap_or(&sample)["flows"]
        .as_array()
        .unwrap()
        .clone()
}

/// The first flow of a pinned overview.
pub(super) fn first(sample: &str) -> Value {
    rows(sample).remove(0)
}

/// An overview Basal read at `as_of` listing `flows`, read the way the
/// app reads Basal's.
pub(super) fn overview_at(as_of: i64, flows: Vec<Value>) -> Overview {
    let (overview, unreadable) =
        wire_flows::overview(&json!({"as_of_ms": as_of, "flows": flows, "removed_count": 0}))
            .unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    overview
}

pub(super) fn overview(flows: Vec<Value>) -> Overview {
    overview_at(MIDNIGHT, flows)
}

/// The reply of a persona-flows-v1 vector, as recorded.
pub(super) fn list_sample(vector: &str) -> Value {
    let vector: Value = serde_json::from_str(vector).unwrap();
    vector["reply"].clone()
}

pub(super) fn list(reply: &Value) -> List {
    persona_flows::list_reply(&serde_json::to_vec(reply).unwrap()).unwrap()
}

/// `reply`, a recorded persona list, rewritten to be read for this Alfonso
/// and the configuration's persona: `agent_id` and `persona.id`.
pub(super) fn agreeing(mut reply: Value) -> Value {
    reply["result"]["agent_id"] = json!(AGENT);
    reply["result"]["persona"]["id"] = json!(PERSONA);
    reply
}

/// The declaration of `package` in a persona list reply.
pub(super) fn declaration_of<'v>(reply: &'v mut Value, package: &str) -> &'v mut Value {
    reply["result"]["flows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["package"] == package)
        .unwrap()
}

/// list.json, aligned, with its `sample-calendar` declaration (on, may be
/// turned off, one copy) copied for the two automatic kinds of
/// `default_head_configuration`: `package` and `flow_ids` rewritten to
/// each kind's package and the copy id the configuration claims for it.
pub(super) fn declares_both_kinds() -> Value {
    let mut reply = agreeing(list_sample(fixture!("persona-flows-v1/list.json")));
    let calendar = declaration_of(&mut reply, "sample-calendar").clone();
    let flows = reply["result"]["flows"].as_array_mut().unwrap();
    for (package, id) in [("board-tidy", BOARD_COPY), ("docs-proposals", DOCS_COPY)] {
        let mut row = calendar.clone();
        row["package"] = json!(package);
        row["flow_ids"] = json!([id]);
        flows.push(row);
    }
    reply
}

/// The board tidy copy overview-managed-by-persona records, as the copy
/// `default_head_configuration` claims: `flow_id`, `persona.id` and
/// `managed_by.persona_id` rewritten.
pub(super) fn board_copy() -> Value {
    let mut flow = first(fixture!("flows-phone-v1/overview-managed-by-persona.json"));
    flow["flow_id"] = json!(BOARD_COPY);
    flow["persona"]["id"] = json!(PERSONA);
    flow["managed_by"]["persona_id"] = json!(PERSONA);
    flow
}

/// The docs-proposals copy overview-own-docs-proposals records, under the
/// id `default_head_configuration` claims (`flow_id`).
pub(super) fn docs_copy() -> Value {
    let mut flow = first(fixture!("flows-phone-v1/overview-own-docs-proposals.json"));
    flow["flow_id"] = json!(DOCS_COPY);
    flow
}

/// The reminder overview-own-remind-at records, bound to the
/// configuration's persona (`persona.id`), under `id` (`flow_id`).
pub(super) fn reminder(id: &str) -> Value {
    let mut flow = first(fixture!("flows-phone-v1/overview-own-remind-at.json"));
    flow["flow_id"] = json!(id);
    flow["persona"]["id"] = json!(PERSONA);
    flow
}

/// The Alfonso's own weekday check overview-own-cron records, as
/// recorded: no template, no persona.
pub(super) fn custom() -> Value {
    first(fixture!("flows-phone-v1/overview-own-cron.json"))
}

/// The flow a module keeps that overview-managed-by-module records, as
/// recorded: no template, no persona.
pub(super) fn module_flow() -> Value {
    first(fixture!("flows-phone-v1/overview-managed-by-module.json"))
}

/// `default_head_configuration` with its eight provider_missing kinds
/// rewritten as served and on demand (`state`, `runs`): ten available
/// kinds, two automatic and eight on demand.
pub(super) fn ten_kinds() -> Value {
    let mut reply = configuration_sample("default_head_configuration");
    for flow in reply["result"]["flows"].as_array_mut().unwrap() {
        if flow["state"] == "provider_missing" {
            flow["state"] = json!("served");
            flow["runs"] = json!("on_demand");
        }
    }
    reply
}

/// One opening of the Flows tab: the configuration as read, the flow reads
/// held and the marks kept.
pub(super) struct Tab {
    pub agent: &'static str,
    pub draft: Draft,
    pub held: Flows,
    pub groups: FlowGroups,
    pub kept: Kept,
}

impl Tab {
    pub fn new(configuration: &Value, held: Flows) -> Self {
        Self::of(AGENT, configuration, held)
    }

    pub fn of(agent: &'static str, configuration: &Value, held: Flows) -> Self {
        let mut tab = Self {
            agent,
            draft: draft(configuration),
            held,
            groups: FlowGroups::default(),
            kept: Kept::default(),
        };
        tab.regroup();
        tab
    }

    /// Groups the configuration's flows again, with the packages the list
    /// held now has off, as the page does each time it draws.
    pub fn regroup(&mut self) {
        let names = ModuleNames::default();
        let opened = BTreeSet::new();
        let save = Save::default();
        let off = persona_off(self.agent, self.draft.read(), &self.held);
        self.groups = flow_groups(
            Mode::Alfonso,
            &self.draft,
            &Context {
                name: "Clio",
                names: &names,
                runs: &|_: &str| None,
                templates: &[],
                opened: &opened,
                save: &save,
            },
            &off,
        );
    }

    pub fn at(&self, now: i64) -> Copies<'_> {
        copies(&Sources {
            agent: self.agent,
            configuration: self.draft.read(),
            groups: &self.groups,
            held: &self.held,
            kept: &self.kept,
            now,
        })
    }
}

/// The reads held: `overview` for this Alfonso and `list` as its persona
/// list, read once and current.
pub(super) fn held(overview: Option<Overview>, list: Option<List>) -> Flows {
    let mut held = Flows::default();
    if let Some(overview) = overview {
        held.lists.insert(Some(AGENT.into()), Ok(overview));
    }
    if let Some(list) = list {
        held.personas.insert(list.agent_id.clone(), Ok(list));
    }
    held
}

/// The one row of the copy `id`.
pub(super) fn copy<'c>(shown: &'c Copies, id: &str) -> &'c CopyRow<'c> {
    let mut found = shown.rows.iter().filter(|row| row.flow.id == id);
    let row = found.next().unwrap_or_else(|| panic!("no copy {id}"));
    assert!(found.next().is_none(), "{id} shows once");
    row
}

pub(super) fn ids<'c>(rows: impl Iterator<Item = &'c CopyRow<'c>>) -> Vec<&'c str> {
    rows.map(|row| row.flow.id.as_str()).collect()
}

pub(super) fn kind(package: &str, by: By) -> Link {
    Link::Kind {
        package: package.into(),
        by,
    }
}

/// Every switch the tab offers, wherever it stands.
pub(super) fn every_switch<'c>(shown: &'c Copies) -> Vec<&'c Switch> {
    shown
        .rows
        .iter()
        .filter_map(|row| row.switch.as_ref())
        .chain(shown.declared.values())
        .collect()
}

/* ---------------------------------------------------------------- homes */

/// A copy of this Alfonso's overview.json records (its own, whose last run
/// failed), as `id`, with `change` rewriting the fields under test.
fn variant(id: &str, change: impl FnOnce(&mut Value)) -> Value {
    let mut flow = rows(fixture!("flows-phone-v1/overview.json"))
        .into_iter()
        .find(|flow| flow["flow_id"] == "flow-phone-owned")
        .unwrap();
    flow["flow_id"] = json!(id);
    change(&mut flow);
    flow
}

/// The persona binding overview-persona-off records for its copies, which
/// says the persona has them off.
fn persona_off_binding() -> Value {
    first(fixture!("flows-phone-v1/overview-persona-off.json"))["persona"].clone()
}

#[test]
fn every_copy_has_one_home_by_the_first_rule_that_holds() {
    let passed = json!({"repeats": false, "schedule": {"at": "2026-05-01T00:00:00Z"}});
    let flows = vec![
        variant("removed", |flow| flow["state"] = json!("removed")),
        variant("unknown", |flow| flow["state"] = json!("sleeping")),
        variant("reconcile", |flow| flow["state"] = json!("needs_reconcile")),
        // Expiry comes before the owner's pause.
        variant("expired", |flow| {
            flow["expires_at_ms"] = json!(MIDNIGHT);
            flow["state"] = json!("disabled");
            flow["disabled"] = json!({"by": "owner", "reason": null});
        }),
        // A passed instant comes before waiting for approval.
        variant("passed", |flow| {
            flow["when"] = passed.clone();
            flow["state"] = json!("pending_approval");
        }),
        // The owner's pause comes before the persona having it off.
        variant("owner", |flow| {
            flow["state"] = json!("disabled");
            flow["disabled"] = json!({"by": "owner", "reason": "Paused by agent"});
            flow["persona"] = persona_off_binding();
        }),
        variant("by-persona", |flow| {
            flow["state"] = json!("disabled");
            flow["disabled"] = json!({"by": "persona", "reason": "persona_off"});
        }),
        variant("persona-off", |flow| {
            flow["persona"] = persona_off_binding()
        }),
        variant("operator", |flow| {
            flow["state"] = json!("disabled");
            flow["disabled"] = json!({"by": "operator", "reason": null});
        }),
        variant("nobody-said", |flow| flow["state"] = json!("disabled")),
        variant("approval", |flow| flow["state"] = json!("pending_approval")),
        // Waiting for approval comes before a hold.
        variant("approval-held", |flow| {
            flow["state"] = json!("pending_approval");
            flow["install_hold"] = json!({"reason": "catalog_status_stale"});
        }),
        variant("held", |flow| {
            flow["install_hold"] = json!({"reason": "catalog_status_stale"});
        }),
        variant("active", |_| {}),
    ];
    let tab = Tab::new(
        &configuration_sample("default_head_configuration"),
        held(Some(overview(flows)), None),
    );
    let shown = tab.at(MIDNIGHT);
    let homes: Vec<(&str, Home, Option<Attention>)> = shown
        .rows
        .iter()
        .map(|row| (row.flow.id.as_str(), row.home, row.attention.clone()))
        .collect();
    use Attention as Why;
    assert_eq!(
        homes,
        [
            ("active", Home::Active, None),
            ("owner", Home::Paused, None),
            ("approval", Home::Approval, None),
            ("approval-held", Home::Approval, None),
            ("held", Home::OnHold, None),
            ("by-persona", Home::Off, None),
            ("persona-off", Home::Off, None),
            ("unknown", Home::Attention, Some(Why::StateUnknown)),
            ("reconcile", Home::Attention, Some(Why::Reconcile)),
            ("expired", Home::Attention, Some(Why::Expired)),
            ("passed", Home::Attention, Some(Why::TimePassed)),
            (
                "operator",
                Home::Attention,
                Some(Why::Disabled(Some("operator".into())))
            ),
            ("nobody-said", Home::Attention, Some(Why::Disabled(None))),
        ],
        "one home each, sections in order, Basal's order within each"
    );
    assert_eq!(shown.count, Some(1), "only Active counts");
    assert_eq!(Why::StateUnknown.words(), Some(STATE_UNKNOWN));
    assert_eq!(Why::Expired.words(), Some("Ended"));
    assert_eq!(Why::TimePassed.words(), Some("Scheduled time passed"));
}

#[test]
fn overview_persona_off_pauses_the_owners_copy_and_turns_off_the_persona_disabled_one() {
    let recorded = overview(rows(fixture!("flows-phone-v1/overview-persona-off.json")));
    let configuration = configuration_sample("default_head_configuration");
    let mut held = held(None, None);
    held.lists.insert(Some(AGENT.into()), Ok(recorded.clone()));
    held.lists
        .insert(Some("agent_phone_other".into()), Ok(recorded));
    let owner = Tab::of(AGENT, &configuration, held);
    let shown = owner.at(MIDNIGHT);
    assert_eq!(ids(shown.rows.iter()), ["phone-persona_44946cad107a11de"]);
    assert_eq!(
        shown.rows[0].home,
        Home::Paused,
        "even with the persona off"
    );
    assert_eq!(shown.count, Some(0));

    let other = Tab::of("agent_phone_other", &configuration, owner.held);
    let shown = other.at(MIDNIGHT);
    assert_eq!(ids(shown.rows.iter()), ["phone-persona_a0c3dd5f86ad493f"]);
    assert_eq!(shown.rows[0].home, Home::Off);
}

#[test]
fn a_failed_last_run_or_an_open_update_leaves_the_serving_version_active() {
    let failed = rows(fixture!("flows-phone-v1/overview-by-agent.json"))
        .into_iter()
        .find(|flow| flow["flow_id"] == "flow-phone-owned")
        .unwrap();
    // The copy whose newer version waits for approval, rewritten as this
    // Alfonso's (`owner`).
    let mut updating = first(fixture!("flows-phone-v1/overview-catalog-update-open.json"));
    updating["owner"] = json!(AGENT);
    let tab = Tab::new(
        &configuration_sample("default_head_configuration"),
        held(Some(overview(vec![failed, updating])), None),
    );
    let shown = tab.at(MIDNIGHT);
    let homes: Vec<Home> = shown.rows.iter().map(|row| row.home).collect();
    assert_eq!(homes, [Home::Active, Home::Active]);
    assert_eq!(shown.count, Some(2));
    assert_eq!(
        copy(&shown, "flow-phone-owned").last_run,
        Some((1_777_593_600_002, Outcome::Failed))
    );
}

/// overview-own-remind-at runs once at 00:30 and expires at 01:00.
fn remind_at_home(as_of: i64, now: i64) -> (Home, Option<Attention>, Option<usize>) {
    let flows = rows(fixture!("flows-phone-v1/overview-own-remind-at.json"));
    let tab = Tab::new(
        &configuration_sample("default_head_configuration"),
        held(Some(overview_at(as_of, flows)), None),
    );
    let shown = tab.at(now);
    let row = copy(&shown, REMINDER);
    (row.home, row.attention.clone(), shown.count)
}

#[test]
fn a_cancelled_reminder_is_not_a_problem_at_expiry() {
    let mut cancelled = first(fixture!("flows-phone-v1/overview-own-remind-at.json"));
    cancelled["state"] = json!("disabled");
    cancelled["disabled"] = json!({"by":"owner", "reason":"The result arrived early."});
    let tab = Tab::new(
        &configuration_sample("default_head_configuration"),
        held(Some(overview(vec![cancelled])), None),
    );
    let shown = tab.at(MIDNIGHT + 60 * MINUTE);
    assert_eq!(copy(&shown, REMINDER).attention, None);
    assert_eq!(shown.count, Some(0));
}

#[test]
fn the_scheduled_instant_does_not_end_the_catch_up_window() {
    let now = MIDNIGHT + 31 * MINUTE;
    assert_eq!(remind_at_home(now, now), (Home::Active, None, Some(1)));
}

#[test]
fn a_reminder_still_without_a_run_after_time_to_catch_up_needs_attention() {
    let half_past = MIDNIGHT + 30 * MINUTE;
    let one = MIDNIGHT + 60 * MINUTE;
    let active = (Home::Active, None, Some(1));
    // Keep saying why the reminder needs attention after expiry too: expiry
    // doesn't tell the person that the scheduled run never completed.
    let passed = (Home::Attention, Some(Attention::TimePassed), Some(0));
    for (now, expected) in [
        (MIDNIGHT, &active),
        (half_past - 1, &active),
        (half_past, &active),
        (half_past + 3 * MINUTE, &active),
        (half_past + 3 * MINUTE + 1, &passed),
        (one - 1, &passed),
        (one, &passed),
        (one + 1, &passed),
    ] {
        assert_eq!(
            &remind_at_home(MIDNIGHT, now),
            expected,
            "the snapshot read at midnight, kept until {now}"
        );
        assert_eq!(
            &remind_at_home(now, now),
            expected,
            "a snapshot read fresh at {now}"
        );
    }
}

#[test]
fn a_recorded_reminder_outcome_survives_expiry() {
    let ran_at = MIDNIGHT + 31 * MINUTE;
    for (recorded, outcome, home, reason) in [
        ("succeeded", Outcome::Succeeded, Home::History, "Completed"),
        (
            "cancelled",
            Outcome::Other("cancelled"),
            Home::History,
            "Cancelled",
        ),
        ("failed", Outcome::Failed, Home::Attention, "Run failed"),
        (
            "unrecognized",
            Outcome::Other("unrecognized"),
            Home::Attention,
            "State unknown",
        ),
    ] {
        // overview-own-remind-at with a `last_run` after its instant.
        let mut flow = first(fixture!("flows-phone-v1/overview-own-remind-at.json"));
        flow["last_run"] = json!({"at_ms": ran_at, "outcome": recorded});
        let tab = Tab::new(
            &configuration_sample("default_head_configuration"),
            held(Some(overview(vec![flow])), None),
        );
        for minutes in [40, 61] {
            let shown = tab.at(MIDNIGHT + minutes * MINUTE);
            let row = copy(&shown, REMINDER);
            assert_eq!(row.home, home, "{recorded}");
            assert_eq!(row.status_words(), Some(reason));
            assert_eq!(row.last_run, Some((ran_at, outcome)), "{recorded}");
            assert_eq!(shown.count, Some(0));
        }
    }
}

#[test]
fn reminder_history_is_independent_of_the_persona_read_but_keeps_safety_stops_visible() {
    for template in ["remind-at", "cortexkit--flow-remind-at"] {
        for (by, home, status) in [
            ("owner", Home::History, "Cancelled"),
            ("operator", Home::History, "Cancelled"),
            ("auto", Home::Attention, "Stopped automatically"),
        ] {
            let mut flow = reminder(REMINDER);
            flow.as_object_mut().unwrap().remove("persona");
            flow["template"] = json!(template);
            flow["state"] = json!("disabled");
            flow["disabled"] = json!({"by": by, "reason":"Recorded reason"});
            let tab = Tab::new(
                &configuration_sample("default_head_configuration"),
                held(Some(overview(vec![flow])), None),
            );
            for minutes in [26, 34, 61] {
                let shown = tab.at(MIDNIGHT + minutes * MINUTE);
                let row = copy(&shown, REMINDER);
                assert_eq!(
                    (row.home, row.status_words()),
                    (home, Some(status)),
                    "{template} {by}"
                );
                assert!(row.switch.is_none());
                assert_eq!(shown.count, Some(0));
            }
        }
    }
}

/* ---------------------------------------------------------------- joins */

/// The pinned overviews this Alfonso's copies come from, as recorded.
fn recorded_copies() -> Vec<Value> {
    let mut flows = Vec::new();
    for sample in [
        fixture!("flows-phone-v1/overview.json"),
        fixture!("flows-phone-v1/overview-own-docs-proposals.json"),
        fixture!("flows-phone-v1/overview-own-remind-at.json"),
        fixture!("flows-phone-v1/overview-managed-by-module.json"),
        fixture!("flows-phone-v1/overview-managed-by-persona.json"),
        fixture!("flows-phone-v1/overview-persona-off.json"),
    ] {
        flows.extend(rows(sample));
    }
    flows
}

fn joins_nothing(shown: &Copies) {
    assert!(!shown.rows.is_empty());
    for row in &shown.rows {
        assert_eq!(row.link, Link::Unknown, "{}", row.flow.id);
        assert!(!row.reminder && row.switch.is_none() && row.outcome.is_none());
    }
    assert!(every_switch(shown).is_empty());
    assert!(shown.off_declarations.is_empty() && shown.returning.is_empty());
    assert_eq!(shown.tally("board-tidy"), None);
    assert_eq!(shown.split, None);
}

#[test]
fn reads_as_recorded_name_different_alfonsos_and_personas_and_join_nothing() {
    let configuration = configuration_sample("default_head_configuration");
    let recorded = list_sample(fixture!("persona-flows-v1/list.json"));

    // The list read for this Alfonso answers for agent_sample_sage.
    let mut reads = held(Some(overview(recorded_copies())), None);
    reads.personas.insert(AGENT.into(), Ok(list(&recorded)));
    let tab = Tab::new(&configuration, reads);
    joins_nothing(&tab.at(MIDNIGHT));
    assert!(persona_off(AGENT, tab.draft.read(), &tab.held).is_empty());

    // For agent_sample_sage itself, the list names the persona sample-sage
    // and the configuration swe-head.
    let mut reads = held(None, Some(list(&recorded)));
    let mut ours = overview(recorded_copies());
    for flow in &mut ours.flows {
        flow.owner = Some("agent_sample_sage".into());
    }
    reads
        .lists
        .insert(Some("agent_sample_sage".into()), Ok(ours));
    let tab = Tab::of("agent_sample_sage", &configuration, reads);
    joins_nothing(&tab.at(MIDNIGHT));

    // A list with no persona joins nothing either (`persona` rewritten to
    // null), while the same list naming the configuration's persona does.
    let mut no_persona = agreeing(recorded.clone());
    no_persona["result"]["persona"] = Value::Null;
    let tab = Tab::new(
        &configuration,
        held(Some(overview(recorded_copies())), Some(list(&no_persona))),
    );
    joins_nothing(&tab.at(MIDNIGHT));
    let tab = Tab::new(
        &configuration,
        held(
            Some(overview(recorded_copies())),
            Some(list(&agreeing(recorded))),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(
        shown.off_declarations[0].declaration.package, "sample-cleanup",
        "the control: an aligned list does join"
    );
    assert!(shown.declared.contains_key("sample-cleanup"));
}

/// `default_head_configuration` and its board tidy copy, with the persona
/// list's board-tidy declaration giving `flow_ids` as `ids` (left out for
/// `None`).
fn board_tidy_listing(ids: Option<Value>) -> Tab {
    let mut reply = declares_both_kinds();
    let board = declaration_of(&mut reply, "board-tidy");
    match ids {
        Some(ids) => board["flow_ids"] = ids,
        None => {
            board.as_object_mut().unwrap().remove("flow_ids");
        }
    }
    Tab::new(
        &configuration_sample("default_head_configuration"),
        held(Some(overview(vec![board_copy()])), Some(list(&reply))),
    )
}

#[test]
fn the_current_lists_ids_stand_over_the_configurations_even_when_empty() {
    let tab = board_tidy_listing(Some(json!([BOARD_COPY])));
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.link, kind("board-tidy", By::List));
    let switch = row.switch.as_ref().expect("the list links it: its switch");
    assert_eq!(
        (switch.request.clear, switch.state, switch.pressable),
        (false, SwitchState::Ready, true)
    );

    // The list says the declaration has no copies now: the configuration's
    // older id doesn't bring the link back.
    let tab = board_tidy_listing(Some(json!([])));
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.link, Link::Unknown);
    assert!(
        every_switch(&shown)
            .iter()
            .all(|switch| switch.request.package != "board-tidy")
    );

    // The list gives no ids for it: the configuration's say which kind the
    // copy is, and nothing more.
    let tab = board_tidy_listing(None);
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.link, kind("board-tidy", By::Configuration));
    assert!(row.switch.is_none());
    assert!(
        every_switch(&shown)
            .iter()
            .all(|switch| switch.request.package != "board-tidy")
    );
    assert_eq!(shown.tally("board-tidy").unwrap().active, 1);
}

/// Each way the reads claim the board tidy copy that can't all hold. The
/// copy shows once by its own state, with no kind, switch or split.
#[test]
fn a_conflict_keeps_the_copy_once_without_its_kind_switch_or_split() {
    let configuration = configuration_sample("default_head_configuration");
    let both_claim = {
        let mut reply = declares_both_kinds();
        declaration_of(&mut reply, "docs-proposals")["flow_ids"] = json!([DOCS_COPY, BOARD_COPY]);
        reply
    };
    let named_twice = {
        let mut reply = declares_both_kinds();
        declaration_of(&mut reply, "board-tidy")["flow_ids"] = json!([BOARD_COPY, BOARD_COPY]);
        reply
    };
    // The configuration claims it for docs-proposals too, which the list
    // gives no ids for.
    let mut configuration_too = configuration.clone();
    for flow in configuration_too["result"]["flows"].as_array_mut().unwrap() {
        if flow["package"] == "docs-proposals" {
            flow["flow_ids"] = json!([DOCS_COPY, BOARD_COPY]);
        }
    }
    let mut docs_unlisted = declares_both_kinds();
    declaration_of(&mut docs_unlisted, "docs-proposals")
        .as_object_mut()
        .unwrap()
        .remove("flow_ids");
    let mut someone_elses = board_copy();
    someone_elses["audience"] = json!({"kind": "agent", "id": AGENT});
    someone_elses["owner"] = json!("agent_phone_other");
    let mut other_keeper = board_copy();
    other_keeper["managed_by"]["persona_id"] = json!("alfonso");
    let mut module_keeps = board_copy();
    module_keeps["managed_by"] = json!({"kind":"module", "module":"sample"});

    let cases = [
        (
            "two packages claim it",
            &configuration,
            both_claim,
            board_copy(),
        ),
        (
            "one declaration names it twice",
            &configuration,
            named_twice,
            board_copy(),
        ),
        (
            "the configuration claims it for another package",
            &configuration_too,
            docs_unlisted,
            board_copy(),
        ),
        (
            "another Fonso owns it",
            &configuration,
            declares_both_kinds(),
            someone_elses,
        ),
        (
            "another persona keeps it",
            &configuration,
            declares_both_kinds(),
            other_keeper,
        ),
        (
            "a module keeps the copy instead of the persona",
            &configuration,
            declares_both_kinds(),
            module_keeps,
        ),
    ];
    for (case, configuration, reply, flow) in cases {
        let tab = Tab::new(
            configuration,
            held(Some(overview(vec![flow, custom()])), Some(list(&reply))),
        );
        let shown = tab.at(MIDNIGHT);
        let row = copy(&shown, BOARD_COPY);
        assert_eq!(row.link, Link::Conflict, "{case}");
        assert_eq!(row.home, Home::Active, "{case}: by its own state");
        assert!(row.switch.is_none() && row.outcome.is_none(), "{case}");
        assert!(
            every_switch(&shown)
                .iter()
                .all(|switch| switch.request.package != "board-tidy"),
            "{case}: no switch for the package claiming it"
        );
        assert_eq!(shown.count, Some(2), "{case}");
        assert_eq!(
            (shown.tally("board-tidy"), shown.split),
            (None, None),
            "{case}"
        );
    }
}

#[test]
fn repeated_overview_id_does_not_repeat_the_copy_or_authorize_its_switch() {
    let tab = Tab::new(
        &configuration_sample("default_head_configuration"),
        held(
            Some(overview(vec![board_copy(), board_copy(), custom()])),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(
        shown
            .rows
            .iter()
            .filter(|row| row.flow.id == BOARD_COPY)
            .count(),
        1
    );
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.link, Link::Conflict);
    assert!(row.switch.is_none() && row.outcome.is_none());
    assert!(
        every_switch(&shown)
            .iter()
            .all(|switch| switch.request.package != "board-tidy")
    );
    assert_eq!(shown.count, Some(2));
    assert_eq!((shown.tally("board-tidy"), shown.split), (None, None));
}

/// `ten_kinds` with one more on-demand kind, a row of this computer's
/// other flows: `package` carrying `template_id` (left out for `None`).
pub(super) fn with_kind(package: &str, template_id: Option<&str>) -> Value {
    let mut reply = ten_kinds();
    let others = reply["result"]["other"]["flows"].as_array_mut().unwrap();
    let mut row = others[0].clone();
    row["package"] = json!(package);
    row["title"] = json!(package);
    row["checked"] = json!(true);
    match template_id {
        Some(id) => row["template_id"] = json!(id),
        None => {
            row.as_object_mut().unwrap().remove("template_id");
        }
    }
    others.push(row);
    reply
}

#[test]
fn a_copy_joins_its_kind_by_the_template_id_the_rows_carry_never_a_slug() {
    // The long package list.json declares, and the hashed template id it
    // carries for it.
    const LONG: &str = "@cortexkit/a-very-long-package-name-that-needs-hashing";
    const HASHED: &str = "cortexkit--a-very-long-packag_6c425ad00b478de3";
    let copy_of = |id: &str, template: &str| {
        let mut flow = module_flow();
        flow["flow_id"] = json!(id);
        flow["template"] = json!(template);
        flow
    };
    let flows = vec![
        copy_of("hashed", HASHED),
        copy_of(
            "slug",
            "cortexkit--a-very-long-package-name-that-needs-hashing",
        ),
        copy_of("by-package", LONG),
        // overview-copies-and-removed's copy of the plain phone-template.
        rows(fixture!("flows-phone-v1/overview-copies-and-removed.json"))[1].clone(),
    ];
    let reply = agreeing(list_sample(fixture!("persona-flows-v1/list.json")));
    // The configuration carries the hashed id, or leaves it to the list.
    for configured in [Some(HASHED), None] {
        let tab = Tab::new(
            &with_kind(LONG, configured),
            held(Some(overview(flows.clone())), Some(list(&reply))),
        );
        let shown = tab.at(MIDNIGHT);
        assert_eq!(copy(&shown, "hashed").link, kind(LONG, By::Template));
        assert_eq!(copy(&shown, "slug").link, Link::Unknown);
        assert_eq!(copy(&shown, "by-package").link, Link::Unknown);
        assert_eq!(
            copy(&shown, "phone-template_1232fc72ba51bed7").link,
            kind("phone-template", By::Template),
            "a plain package is its own template id"
        );
    }
    // Two different ids for one package join nothing.
    let tab = Tab::new(
        &with_kind(LONG, Some("cortexkit--another")),
        held(Some(overview(flows)), Some(list(&reply))),
    );
    assert_eq!(copy(&tab.at(MIDNIGHT), "hashed").link, Link::Unknown);
}

#[test]
fn a_catalog_reminder_is_one_only_with_its_template_mapped_and_one_instant() {
    const CATALOG: &str = "@cortexkit/flow-remind-at";
    // The reminder overview-own-remind-at records, as a Catalog copy
    // (`template`, `flow_id`, and no persona binding).
    let mut catalog = reminder("catalog-reminder");
    catalog["template"] = json!("cortexkit--flow-remind-at");
    catalog.as_object_mut().unwrap().remove("persona");
    // The v1 Catalog copy details-catalog-template records, which runs
    // every minute, as this Alfonso's (`owner`).
    let mut interval: Value =
        serde_json::from_str(fixture!("flows-phone-v1/details-catalog-template.json")).unwrap();
    interval["owner"] = json!(AGENT);
    let flows = vec![catalog, interval];
    let reply = agreeing(list_sample(fixture!("persona-flows-v1/list.json")));

    let mapped = Tab::new(
        &with_kind(CATALOG, Some("cortexkit--flow-remind-at")),
        held(Some(overview(flows.clone())), Some(list(&reply))),
    );
    let shown = mapped.at(MIDNIGHT);
    let row = copy(&shown, "catalog-reminder");
    assert_eq!(row.link, kind(CATALOG, By::Template));
    assert!(row.reminder);
    let row = copy(&shown, "cortexkit--flow-remind-at_003c4294cb5730d0");
    assert_eq!(row.link, kind(CATALOG, By::Template));
    assert!(!row.reminder, "a copy that repeats is no reminder");

    let unmapped = Tab::new(
        &with_kind(CATALOG, None),
        held(Some(overview(flows)), Some(list(&reply))),
    );
    let shown = unmapped.at(MIDNIGHT);
    let row = copy(&shown, "catalog-reminder");
    assert_eq!(row.link, Link::Unknown);
    assert!(!row.reminder, "one instant alone is no reminder");
}

/* --------------------------------------------------------------- counts */

/// The approved example: two automatic copies the list links, a reminder,
/// the Alfonso's own check and a module's flow, over ten available kinds.
pub(super) fn five_of_ten(extra: Vec<Value>) -> Tab {
    let mut flows = vec![
        board_copy(),
        docs_copy(),
        reminder(REMINDER),
        custom(),
        module_flow(),
    ];
    flows.extend(extra);
    Tab::new(
        &ten_kinds(),
        held(Some(overview(flows)), Some(list(&declares_both_kinds()))),
    )
}

const TEN_PAST: i64 = MIDNIGHT + 10 * MINUTE;

#[test]
fn a_reminder_two_automatic_kinds_and_two_others_are_five_active_of_ten() {
    let tab = five_of_ten(Vec::new());
    let shown = tab.at(TEN_PAST);
    assert_eq!(tab.groups.available.count, Some(10));
    assert_eq!(shown.count, Some(5));
    assert_eq!(
        shown.split,
        Some(Split {
            from_kinds: 3,
            kinds: 10,
            separate: 2
        })
    );
    let links: Vec<&Link> = shown.rows.iter().map(|row| &row.link).collect();
    assert_eq!(
        links,
        [
            &kind("board-tidy", By::List),
            &kind("docs-proposals", By::List),
            &kind("remind-at", By::Template),
            &Link::Separate,
            &Link::Separate,
        ]
    );
    assert!(copy(&shown, REMINDER).reminder);
    assert_eq!(
        shown.tally("board-tidy"),
        Some(Tally {
            active: 1,
            first: Some(BOARD_COPY.into()),
            reminders: false
        })
    );
    assert_eq!(
        shown.tally("watch-file"),
        Some(Tally::default()),
        "zero, known"
    );
    let available = &tab.groups.available;
    assert_eq!(
        shown.group_tally(&available.automatic),
        Some(Tally {
            active: 2,
            first: Some(BOARD_COPY.into()),
            reminders: false
        }),
        "the closed group's count leads to its first copy"
    );
    assert_eq!(
        shown.group_tally(&available.on_demand),
        Some(Tally {
            active: 1,
            first: Some(REMINDER.into()),
            reminders: true
        })
    );

    let tab = five_of_ten(vec![reminder("remind-at_second")]);
    let shown = tab.at(TEN_PAST);
    assert_eq!(tab.groups.available.count, Some(10), "the kinds stay ten");
    assert_eq!(shown.count, Some(6));
    assert_eq!(
        shown.split,
        Some(Split {
            from_kinds: 4,
            kinds: 10,
            separate: 2
        })
    );
    let reminders = shown.tally("remind-at").unwrap();
    assert_eq!((reminders.active, reminders.reminders), (2, true));
}

#[test]
fn a_copy_of_a_kind_available_doesnt_count_suppresses_the_split() {
    // after_catalog_install's board-tidy is provider_missing; the list
    // links its copy.
    let tab = Tab::new(
        &configuration_sample("after_catalog_install"),
        held(
            Some(overview(vec![board_copy(), custom()])),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(copy(&shown, BOARD_COPY).link, kind("board-tidy", By::List));
    assert_eq!(shown.count, Some(2));
    assert_eq!(shown.split, None);
    assert_eq!(
        shown.tally("board-tidy").unwrap().active,
        1,
        "its kind is known"
    );

    // after_changes's remind-at is provider_missing too.
    let tab = Tab::new(
        &configuration_sample("after_changes"),
        held(
            Some(overview(vec![reminder(REMINDER)])),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, REMINDER);
    assert_eq!(row.link, kind("remind-at", By::Template));
    assert!(row.reminder);
    assert_eq!((shown.count, shown.split), (Some(1), None));
}

#[test]
fn a_saved_catalog_addition_has_no_ids_so_its_copy_stays_unlinked() {
    // after_catalog_install saved @example/hello-flow from Ready to add:
    // automatic, with no flow_ids. Its copy, from overview-own-docs-proposals
    // (`flow_id`, `template` rewritten to the addition's template id).
    let mut flow = first(fixture!("flows-phone-v1/overview-own-docs-proposals.json"));
    flow["flow_id"] = json!("example--hello-flow_0001");
    flow["template"] = json!("example--hello-flow");
    let tab = Tab::new(
        &configuration_sample("after_catalog_install"),
        held(
            Some(overview(vec![flow, custom()])),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(copy(&shown, "example--hello-flow_0001").link, Link::Unknown);
    assert_eq!(shown.count, Some(2));
    assert_eq!(shown.split, None);
    assert_eq!(shown.tally("@example/hello-flow"), None);
}

#[test]
fn one_copy_of_unknown_kind_hides_every_kind_and_group_count() {
    // The approved example's reminder, beside a Catalog reminder whose
    // template no row maps (`template` rewritten).
    let mut unjoinable = reminder("catalog-reminder");
    unjoinable["template"] = json!("cortexkit--flow-remind-at");
    let tab = five_of_ten(vec![unjoinable]);
    let shown = tab.at(TEN_PAST);
    assert!(copy(&shown, REMINDER).reminder);
    assert_eq!(copy(&shown, "catalog-reminder").link, Link::Unknown);
    assert_eq!(shown.count, Some(6));
    assert_eq!(shown.tally("remind-at"), None);
    assert_eq!(shown.group_tally(&tab.groups.available.on_demand), None);
    assert_eq!(shown.group_tally(&tab.groups.available.automatic), None);
    assert_eq!(shown.split, None);
}

#[test]
fn none_active_is_zero_only_once_the_reads_are_whole() {
    let tab = Tab::new(
        &ten_kinds(),
        held(
            Some(overview(Vec::new())),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(shown.overview, Read::Read { partial: false });
    assert_eq!(shown.count, Some(0));
    assert_eq!(shown.tally("board-tidy"), Some(Tally::default()));
    assert_eq!(
        shown.split,
        Some(Split {
            from_kinds: 0,
            kinds: 10,
            separate: 0
        })
    );

    let unread = Tab::new(&ten_kinds(), held(None, Some(list(&declares_both_kinds()))));
    let shown = unread.at(MIDNIGHT);
    assert_eq!(shown.overview, Read::Reading);
    assert_eq!(
        (shown.count, shown.tally("board-tidy"), shown.split),
        (None, None, None)
    );

    let mut failed = held(None, Some(list(&declares_both_kinds())));
    failed
        .lists
        .insert(Some(AGENT.into()), Err("Basal didn't answer.".into()));
    let failed = Tab::new(&ten_kinds(), failed);
    let shown = failed.at(MIDNIGHT);
    assert_eq!(shown.overview, Read::Failed("Basal didn't answer."));
    assert_eq!(shown.count, None);

    // overview-membership-unavailable, as recorded: copies for a workspace
    // may be missing.
    let recorded: Value = serde_json::from_str(fixture!(
        "flows-phone-v1/overview-membership-unavailable.json"
    ))
    .unwrap();
    let (partial, _) = wire_flows::overview(&recorded).unwrap();
    let tab = Tab::new(
        &ten_kinds(),
        held(Some(partial), Some(list(&declares_both_kinds()))),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(shown.overview, Read::Read { partial: true });
    assert_eq!(
        (shown.count, shown.tally("board-tidy"), shown.split),
        (None, None, None)
    );
}

/* -------------------------------------------------------- first installs */

/// The first install a pinned recording lists, as this Alfonso's:
/// `owner`, and `audience.id` where it names an audience, rewritten.
pub(super) fn first_install(sample: &str) -> Value {
    let sample: Value = serde_json::from_str(sample).unwrap();
    let mut flow = sample["response"]["result"]["flows"][0].clone();
    flow["owner"] = json!(AGENT);
    if flow["audience"].is_object() {
        flow["audience"]["id"] = json!(AGENT);
    }
    flow
}

pub(super) fn waiting_for_keys() -> Value {
    first_install(fixture!(
        "flows-phone-v1-key-wait/overview-first-waiting.json"
    ))
}

pub(super) fn keys_ended() -> Value {
    first_install(fixture!(
        "flows-phone-v1-key-wait/overview-first-ended.json"
    ))
}

pub(super) fn keys_ran_out() -> Value {
    first_install(fixture!(
        "flows-phone-v1-key-wait/overview-first-deadline.json"
    ))
}

/// The recorded wait, asking for something this app doesn't know.
pub(super) fn unclear() -> Value {
    let mut flow = waiting_for_keys();
    flow["waiting_on"] = json!("weather");
    flow
}

/// The stored copy Basal lists with no version and no reason for it.
pub(super) fn lost_version() -> Value {
    first_install(fixture!(
        "flows-phone-v1-key-wait/overview-revoked-legacy-module.json"
    ))
}

/// The recorded wait without the wait: a first install the person has yet
/// to approve.
pub(super) fn ordinary_approval() -> Value {
    let mut flow = waiting_for_keys();
    flow.as_object_mut().unwrap().remove("waiting_on");
    flow
}

/// Where `flow`, the tab's only copy, stands, the words it stands there
/// with, and how many copies count as active.
fn stands(flow: Value) -> (Home, Option<&'static str>, Option<usize>) {
    let tab = Tab::new(
        &configuration_sample("default_head_configuration"),
        held(Some(overview(vec![flow])), None),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(shown.rows.len(), 1);
    let row = &shown.rows[0];
    (row.home, row.status_words(), shown.count)
}

#[test]
fn retirement_counts_only_copies_that_could_run_again() {
    let active = custom();
    let mut paused = custom();
    paused["flow_id"] = json!("paused");
    paused["state"] = json!("disabled");
    paused["disabled"] = json!({"by": "owner"});
    let mut ended = custom();
    ended["flow_id"] = json!("ended");
    ended["expires_at_ms"] = json!(MIDNIGHT);
    let mut removed = custom();
    removed["flow_id"] = json!("removed");
    removed["state"] = json!("removed");
    let waiting = reminder("waiting");
    let mut done = reminder("done");
    done["last_run"] = json!({"at_ms": MIDNIGHT, "outcome": "succeeded"});
    let held = held(
        Some(overview(vec![
            active.clone(),
            active,
            paused,
            ended,
            removed,
            waiting,
            done,
        ])),
        None,
    );
    assert_eq!(
        retirement_flows(&held, AGENT, None, MIDNIGHT),
        Some(RetirementFlows {
            reminders: vec![MIDNIGHT + 30 * 60 * 1000],
            automations: 2,
        })
    );
    assert_eq!(
        retirement_flows(&Flows::default(), AGENT, None, MIDNIGHT),
        None
    );
}

/// A fact about a copy: what it says, and the change that writes it.
type Change = (&'static str, fn(&mut Value));

/// Facts that place any other copy elsewhere, after the copy as recorded.
const ELSEWHERE: [Change; 6] = [
    ("as recorded", |_| {}),
    ("off by its persona", |flow| {
        flow["persona"] = persona_off_binding();
    }),
    ("past its one time", |flow| {
        flow["when"] = json!({"repeats": false, "schedule": {"at": "2026-05-01T00:00:00Z"}});
    }),
    ("expired", |flow| flow["expires_at_ms"] = json!(MIDNIGHT)),
    ("held", |flow| {
        flow["install_hold"] = json!({"reason": "catalog_status_stale"});
    }),
    ("a reminder that ran", |flow| {
        flow["template"] = json!("remind-at");
        flow["when"] = json!({"repeats": false, "schedule": {"at": "2026-05-01T00:00:00Z"}});
        flow["last_run"] = json!({"at_ms": MIDNIGHT, "outcome": "succeeded"});
    }),
];

#[test]
fn a_first_install_that_waits_was_refused_or_is_unclear_needs_attention_before_anything_else() {
    const WAITING: &str = "Waiting for key access";
    const ENDED: &str = "Not installed. Access to a required key ended or was refused.";
    const RAN_OUT: &str = "Not installed. The time to get key access ran out.";
    for (attempt, words) in [
        (waiting_for_keys(), WAITING),
        (keys_ended(), ENDED),
        (keys_ran_out(), RAN_OUT),
        (unclear(), ATTENTION),
    ] {
        // Stored or not, it stands the same: `projected` removed.
        let mut stored = attempt.clone();
        stored.as_object_mut().unwrap().remove("projected");
        for attempt in [attempt, stored] {
            for (why, change) in ELSEWHERE {
                let mut flow = attempt.clone();
                change(&mut flow);
                assert_eq!(
                    stands(flow),
                    (Home::Attention, Some(words), Some(0)),
                    "{words}, {why}"
                );
            }
        }
    }

    // What an attempt alone is can't be made out from a malformed
    // `projected`, nor from a state no first install has.
    let mut malformed = ordinary_approval();
    malformed["projected"] = json!("yes");
    let mut running = waiting_for_keys();
    running["state"] = json!("enabled");
    for flow in [malformed, running] {
        assert_eq!(
            stands(flow),
            (Home::Attention, Some(ATTENTION), Some(0)),
            "it never counts as active"
        );
    }
}

#[test]
fn a_copy_that_lost_its_version_needs_attention_only_in_place_of_waiting_for_approval() {
    let expected = [
        (Home::Attention, Some(ATTENTION)),
        (Home::Off, None),
        (Home::Attention, Some(TIME_PASSED)),
        (Home::Attention, Some(ENDED)),
        (Home::Attention, Some(ATTENTION)),
        (Home::History, Some("Completed")),
    ];
    for ((why, change), (home, words)) in ELSEWHERE.into_iter().zip(expected) {
        let mut flow = lost_version();
        change(&mut flow);
        assert_eq!(stands(flow), (home, words, Some(0)), "{why}");
    }
}

#[test]
fn an_ordinary_first_approval_waits_for_approval_whether_stored_or_not() {
    let approval = (Home::Approval, None, Some(0));
    assert_eq!(stands(ordinary_approval()), approval);
    let mut stored = ordinary_approval();
    stored.as_object_mut().unwrap().remove("projected");
    assert_eq!(stands(stored), approval);
}
