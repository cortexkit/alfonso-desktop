//! Where each declaration's one Turn on or Turn off stands, the rows of
//! declarations with no copy, the mark a Turn on leaves until its copy
//! returns, and how the persona list's freshness withholds switches.

use serde_json::{Value, json};

use super::tests::*;
use super::*;
use crate::wire::persona_flows::{ConfiguredAt, Failure, ListScope};

const CALENDAR: &str = "sample-calendar";
const CLEANUP: &str = "sample-cleanup";
const OPTIONAL_OFF: &str = "sample-optional-off";
/// The copy id list-after-disable still names for its sample-calendar.
const CALENDAR_COPY: &str = "sample-calendar_61666885b4a4d111";

/// The copy overview-persona-off records as disabled by the persona, as
/// this Alfonso's copy `id` of the configuration's persona's `package`:
/// `flow_id`, `owner`, `persona.id`, `persona.package` and `managed_by`
/// (the persona keeps it, not the module it records) rewritten.
fn persona_disabled(id: &str, package: &str) -> Value {
    let mut flow = rows(fixture!("flows-phone-v1/overview-persona-off.json")).remove(1);
    flow["flow_id"] = json!(id);
    flow["owner"] = json!(AGENT);
    flow["persona"]["id"] = json!(PERSONA);
    flow["persona"]["package"] = json!(package);
    flow["managed_by"] = persona_keeps();
    flow
}

/// The copy overview-persona-off records as paused by its owner, this
/// Alfonso: `flow_id`, `persona.id`, `persona.package` and `managed_by`
/// rewritten as for [`persona_disabled`].
fn owner_paused(id: &str, package: &str) -> Value {
    let mut flow = first(fixture!("flows-phone-v1/overview-persona-off.json"));
    flow["flow_id"] = json!(id);
    flow["persona"]["id"] = json!(PERSONA);
    flow["persona"]["package"] = json!(package);
    flow["managed_by"] = persona_keeps();
    flow
}

/// The keeper overview-managed-by-persona records, as the configuration's
/// persona (`persona_id`).
fn persona_keeps() -> Value {
    board_copy()["managed_by"].clone()
}

/// list-after-disable, aligned, with `change` rewriting what the test
/// names.
fn after_disable(change: impl FnOnce(&mut Value)) -> Value {
    let mut reply = agreeing(list_sample(fixture!(
        "persona-flows-v1/list-after-disable.json"
    )));
    change(&mut reply);
    reply
}

/// `reply` gains a declaration of `package` copied from its sample-calendar
/// one, off or on, claiming `ids`.
fn declare(reply: &mut Value, package: &str, off: bool, ids: Value) {
    let mut row = declaration_of(reply, CALENDAR).clone();
    row["package"] = json!(package);
    row["off"] = json!(off);
    row["can_turn_on"] = json!(off);
    row["can_turn_off"] = json!(!off);
    row["state"] = json!(if off { "off" } else { "on" });
    row["flow_ids"] = ids;
    reply["result"]["flows"].as_array_mut().unwrap().push(row);
}

fn default_head() -> Value {
    configuration_sample("default_head_configuration")
}

fn package_switches<'c>(shown: &'c Copies, package: &str) -> Vec<&'c Switch> {
    every_switch(shown)
        .into_iter()
        .filter(|switch| switch.request.package == package)
        .collect()
}

#[test]
fn only_the_direction_offered_by_the_persona_is_available_on_both_pages() {
    let raw = agreeing(list_sample(fixture!("persona-flows-v1/list.json")));
    let read = list(&raw);
    let tab = Tab::new(
        &default_head(),
        held(Some(overview(vec![])), Some(read.clone())),
    );
    let shown = tab.at(MIDNIGHT);
    for (name, enabled, clear) in [
        ("sample-cleanup", true, true),
        ("sample-optional-off", true, true),
        ("sample-mandatory", false, false),
        (CALENDAR, true, false),
    ] {
        let declaration = read.flows.iter().find(|row| row.package == name).unwrap();
        assert_eq!(declaration.off, clear);
        assert_eq!(
            crate::panes::flows::switchable(declaration),
            enabled,
            "{name}"
        );
        if clear {
            let switches = package_switches(&shown, name);
            assert_eq!(switches.len(), 1, "{name}");
            assert!(switches[0].request.clear && switches[0].pressable);
        }
    }
}

#[test]
fn a_switch_needs_prefrontal_to_say_explicitly_it_may_be_turned_off() {
    for (said, offered) in [
        (json!(true), true),
        (json!(false), false),
        (Value::Null, false),
    ] {
        let mut reply = declares_both_kinds();
        let board = declaration_of(&mut reply, "board-tidy");
        if said.is_null() {
            board.as_object_mut().unwrap().remove("can_turn_off");
        } else {
            board["can_turn_off"] = said.clone();
        }
        let tab = Tab::new(
            &default_head(),
            held(Some(overview(vec![board_copy()])), Some(list(&reply))),
        );
        let shown = tab.at(MIDNIGHT);
        let row = copy(&shown, BOARD_COPY);
        assert_eq!(
            row.link,
            kind("board-tidy", By::List),
            "the row stays: {said}"
        );
        assert_eq!(row.switch.is_some(), offered, "can_turn_off {said}");
        assert_eq!(
            package_switches(&shown, "board-tidy").len(),
            usize::from(offered)
        );
    }
}

#[test]
fn the_switch_stands_on_the_first_copy_that_may_carry_it_never_a_paused_one() {
    const PAUSED: &str = "phone-persona_a";
    const OFF: &str = "phone-persona_b";
    let reply = after_disable(|reply| declare(reply, "phone-persona", true, json!([PAUSED, OFF])));
    let tab = Tab::new(
        &default_head(),
        held(
            Some(overview(vec![
                owner_paused(PAUSED, "phone-persona"),
                persona_disabled(OFF, "phone-persona"),
            ])),
            Some(list(&reply)),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    let paused = copy(&shown, PAUSED);
    assert_eq!((paused.home, paused.switch.as_ref()), (Home::Paused, None));
    assert_eq!(
        paused.outcome,
        Some(SwitchState::Ready),
        "it shows the one outcome"
    );
    let off = copy(&shown, OFF);
    assert_eq!(off.home, Home::Off);
    let switch = off
        .switch
        .clone()
        .expect("the first copy that may carry it");
    assert_eq!(switch.host, Host::Copy(OFF.into()));
    assert!(switch.request.clear && switch.pressable, "Turn on");
    assert_eq!(package_switches(&shown, "phone-persona").len(), 1);
    assert!(
        shown
            .off_declarations
            .iter()
            .all(|row| row.declaration.package != "phone-persona")
    );

    // Its owner pauses that copy too before a queued press lands: the
    // press finds no switch where it was pressed, and none stands anywhere.
    let mut paused_too = owner_paused(OFF, "phone-persona");
    paused_too["owner"] = json!(AGENT);
    let tab = Tab::new(
        &default_head(),
        held(
            Some(overview(vec![
                owner_paused(PAUSED, "phone-persona"),
                paused_too,
            ])),
            Some(list(&reply)),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(shown.switch_at(&switch.host), None);
    assert!(package_switches(&shown, "phone-persona").is_empty());
}

/// after_changes with its checked, optional phone-template row as the
/// persona's declaration of phone-persona, claiming the copy `id`
/// (`package`, `flow_ids`).
fn phone_persona_kind(id: &str) -> Value {
    let mut configuration = configuration_sample("after_changes");
    for flow in configuration["result"]["flows"].as_array_mut().unwrap() {
        if flow["package"] == "phone-template" {
            flow["package"] = json!("phone-persona");
            flow["flow_ids"] = json!([id]);
        }
    }
    configuration
}

#[test]
fn a_persona_off_kind_whose_copy_its_owner_paused_carries_its_switch_on_its_off_row() {
    const PAUSED: &str = "phone-persona_a";
    let configuration = phone_persona_kind(PAUSED);
    let reply = after_disable(|reply| declare(reply, "phone-persona", true, json!([PAUSED])));
    let tab = Tab::new(
        &configuration,
        held(
            Some(overview(vec![owner_paused(PAUSED, "phone-persona")])),
            Some(list(&reply)),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    let off: Vec<&str> = tab
        .groups
        .off
        .iter()
        .map(|kind| kind.row.item.id.as_str())
        .collect();
    assert_eq!(off, ["phone-persona"], "one declaration row, in Off");
    assert!(
        tab.groups.off[0].row.checkable,
        "with its configuration check"
    );
    let paused = copy(&shown, PAUSED);
    assert_eq!(paused.home, Home::Paused);
    assert_eq!(paused.link, kind("phone-persona", By::List));
    assert!(paused.switch.is_none());
    let switch = &shown.declared["phone-persona"];
    assert_eq!(switch.host, Host::Declaration("phone-persona".into()));
    assert!(switch.request.clear && switch.pressable, "Turn on");
    assert_eq!(package_switches(&shown, "phone-persona").len(), 1);
    assert!(
        shown
            .off_declarations
            .iter()
            .all(|row| row.declaration.package != "phone-persona")
    );
}

fn off_rows<'c>(shown: &'c Copies) -> Vec<&'c str> {
    shown
        .off_declarations
        .iter()
        .map(|row| row.declaration.package.as_str())
        .collect()
}

#[test]
fn a_declaration_has_a_row_and_switch_of_its_own_only_when_it_surely_has_no_copy() {
    let complete = || Some(overview(vec![custom()]));
    let tab = Tab::new(
        &default_head(),
        held(complete(), Some(list(&after_disable(|_| {})))),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(off_rows(&shown), [CALENDAR, CLEANUP, OPTIONAL_OFF]);
    for package in [CALENDAR, CLEANUP, OPTIONAL_OFF] {
        let switch = &shown.declared[package];
        assert!(
            switch.request.clear && switch.pressable,
            "{package}: Turn on"
        );
    }
    // sample-reminder is on, with no copy and no mark: nothing of its own.
    assert!(shown.returning.is_empty());
    assert!(package_switches(&shown, "sample-reminder").is_empty());
    assert!(!shown.declared.contains_key("sample-reminder"));

    // While the overview is unread, failed or partial, all three still show,
    // and none has a switch.
    let partial = {
        let mut overview = overview(vec![custom()]);
        overview.membership_unknown = true;
        overview
    };
    for (case, overview, failed) in [
        ("unread", None, false),
        ("failed", None, true),
        ("partial", Some(partial), false),
    ] {
        let mut reads = held(overview, Some(list(&after_disable(|_| {}))));
        if failed {
            reads
                .lists
                .insert(Some(AGENT.into()), Err("Basal didn't answer.".into()));
        }
        let tab = Tab::new(&default_head(), reads);
        let shown = tab.at(MIDNIGHT);
        assert_eq!(
            off_rows(&shown),
            [CALENDAR, CLEANUP, OPTIONAL_OFF],
            "{case}"
        );
        assert!(shown.declared.is_empty(), "{case}");
    }

    // A list that gives no ids for it: the row shows, with no switch.
    let reply = after_disable(|reply| {
        declaration_of(reply, CALENDAR)
            .as_object_mut()
            .unwrap()
            .remove("flow_ids");
    });
    let tab = Tab::new(&default_head(), held(complete(), Some(list(&reply))));
    let shown = tab.at(MIDNIGHT);
    assert_eq!(off_rows(&shown), [CALENDAR, CLEANUP, OPTIONAL_OFF]);
    assert!(!shown.declared.contains_key(CALENDAR));

    // Its copy is still listed: the copy stands for it, and carries it.
    let tab = Tab::new(
        &default_head(),
        held(
            Some(overview(vec![persona_disabled(CALENDAR_COPY, CALENDAR)])),
            Some(list(&after_disable(|_| {}))),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(off_rows(&shown), [CLEANUP, OPTIONAL_OFF]);
    let row = copy(&shown, CALENDAR_COPY);
    assert_eq!(
        (row.home, &row.link),
        (Home::Off, &kind(CALENDAR, By::List))
    );
    assert!(
        row.switch
            .as_ref()
            .is_some_and(|switch| switch.request.clear)
    );
}

#[test]
fn a_declaration_of_two_copies_has_one_switch_and_one_outcome() {
    const A: &str = "sample-calendar_a";
    const B: &str = "sample-calendar_b";
    let reply = after_disable(|reply| declaration_of(reply, CALENDAR)["flow_ids"] = json!([A, B]));
    let tab_with = |flows: Vec<Value>| {
        Tab::new(
            &default_head(),
            held(Some(overview(flows)), Some(list(&reply))),
        )
    };

    let only_a = tab_with(vec![persona_disabled(A, CALENDAR)]);
    let shown = only_a.at(MIDNIGHT);
    assert_eq!(
        off_rows(&shown),
        [CLEANUP, OPTIONAL_OFF],
        "a copy is present: no row of its own"
    );
    assert_eq!(
        package_switches(&shown, CALENDAR)[0].host,
        Host::Copy(A.into())
    );

    let mut both = tab_with(vec![
        persona_disabled(A, CALENDAR),
        persona_disabled(B, CALENDAR),
    ]);
    let shown = both.at(MIDNIGHT);
    assert_eq!(package_switches(&shown, CALENDAR).len(), 1);
    assert_eq!(
        package_switches(&shown, CALENDAR)[0].host,
        Host::Copy(A.into())
    );
    assert_eq!(copy(&shown, B).outcome, Some(SwitchState::Ready));
    let request = package_switches(&shown, CALENDAR)[0].request.clone();
    both.held.begin_persona_write(&request).unwrap();
    let shown = both.at(MIDNIGHT);
    let switch = copy(&shown, A).switch.as_ref().unwrap();
    assert_eq!(
        (switch.state, switch.pressable),
        (SwitchState::Sending, false)
    );
    assert_eq!(
        copy(&shown, B).outcome,
        Some(SwitchState::Sending),
        "the one busy outcome"
    );

    let neither = tab_with(vec![custom()]);
    let shown = neither.at(MIDNIGHT);
    assert_eq!(off_rows(&shown), [CALENDAR, CLEANUP, OPTIONAL_OFF]);
    assert_eq!(
        package_switches(&shown, CALENDAR)[0].host,
        Host::Declaration(CALENDAR.into())
    );
}

/* -------------------------------------------- the mark and freshness */

fn configured(revision: u64) -> ListScope {
    ListScope {
        binding: Some(1),
        configuration: Some(ConfiguredAt {
            persona: PERSONA.into(),
            version: Some("2".into()),
            revision: Some(revision),
        }),
    }
}

/// A tab whose persona list `reply` was read once, in order, as a page in
/// sight reads it, over an overview read in full listing `flows`.
fn read_once(configuration: &Value, reply: &Value, flows: Vec<Value>) -> Tab {
    let mut reads = Flows::default();
    assert!(!reads.persona_scope(AGENT, configured(0)));
    let read = reads.begin_persona(AGENT).unwrap();
    reads.apply_persona(AGENT.into(), read, Ok(list(reply)));
    reads.lists.insert(Some(AGENT.into()), Ok(overview(flows)));
    Tab::new(configuration, reads)
}

/// Lands a persona list read begun now.
fn reread(tab: &mut Tab, reply: &Value) {
    let read = tab.held.begin_persona(AGENT).unwrap();
    tab.held.apply_persona(AGENT.into(), read, Ok(list(reply)));
    tab.regroup();
}

#[test]
fn a_turn_on_keeps_one_waiting_row_until_a_later_list_names_the_returned_copy() {
    const RETURNED: &str = "sample-calendar_returned";
    let mut tab = read_once(&default_head(), &after_disable(|_| {}), vec![custom()]);
    let shown = tab.at(MIDNIGHT);
    let switch = shown.declared[CALENDAR].clone();
    assert_eq!(switch.host, Host::Declaration(CALENDAR.into()));
    assert!(switch.request.clear);

    // Turn on, pressed on the declaration's own row: the page marks it.
    tab.kept.keep(CALENDAR, PERSONA);
    let sent = tab.held.begin_persona_write(&switch.request).unwrap();
    assert!(
        !tab.kept.settle(AGENT, &tab.held),
        "judged only after the answer"
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(
        off_rows(&shown),
        [CALENDAR, CLEANUP, OPTIONAL_OFF],
        "the list still says off"
    );
    assert_eq!(shown.declared[CALENDAR].state, SwitchState::Sending);
    assert!(shown.returning.is_empty());

    let read = tab
        .held
        .persona_written(&switch.request, sent, false)
        .unwrap();
    let after_clear = agreeing(list_sample(fixture!(
        "persona-flows-v1/list-after-clear.json"
    )));
    tab.held
        .apply_persona(AGENT.into(), read, Ok(list(&after_clear)));
    assert!(!tab.kept.settle(AGENT, &tab.held), "on, with no copy yet");
    let shown = tab.at(MIDNIGHT);
    assert_eq!(off_rows(&shown), [CLEANUP, OPTIONAL_OFF]);
    let returning: Vec<&str> = shown
        .returning
        .iter()
        .map(|row| row.declaration.package.as_str())
        .collect();
    assert_eq!(returning, [CALENDAR], "one row in Needs attention");
    assert_eq!(
        Attention::Returning.words(),
        Some("Waiting for the automation to return")
    );
    let switch = &shown.declared[CALENDAR];
    assert!(
        !switch.request.clear && switch.pressable,
        "its Turn off stays"
    );
    assert_eq!(shown.count, Some(1), "the row is no copy");

    // The copy returns in the overview, before any list names it.
    let mut returned = board_copy();
    returned["flow_id"] = json!(RETURNED);
    returned["persona"]["package"] = json!(CALENDAR);
    tab.held.apply_list(
        Some(AGENT.into()),
        Ok((overview(vec![custom(), returned]), Vec::new())),
    );
    assert!(
        tab.held.persona_followup(AGENT, !tab.kept.is_empty()),
        "its list is due"
    );
    assert!(!tab.kept.settle(AGENT, &tab.held));
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, RETURNED);
    assert_eq!((row.home, &row.link), (Home::Active, &Link::Unknown));
    assert!(row.switch.is_none());
    assert_eq!(shown.returning.len(), 1);
    assert_eq!((shown.count, shown.split), (Some(2), None));

    // A list begun after that names it: the copy replaces the row, once.
    let mut carries = after_clear.clone();
    let calendar = declaration_of(&mut carries, CALENDAR);
    calendar["flow_ids"] = json!([RETURNED]);
    calendar["state"] = json!("on");
    reread(&mut tab, &carries);
    assert!(tab.kept.settle(AGENT, &tab.held));
    assert!(tab.kept.is_empty());
    let shown = tab.at(MIDNIGHT);
    assert!(shown.returning.is_empty());
    let row = copy(&shown, RETURNED);
    assert_eq!(row.link, kind(CALENDAR, By::List));
    assert!(
        row.switch
            .as_ref()
            .is_some_and(|switch| !switch.request.clear)
    );
    assert_eq!(shown.count, Some(2));

    // A later list that names no copy doesn't bring the row back.
    reread(&mut tab, &after_clear);
    assert!(!tab.kept.settle(AGENT, &tab.held));
    assert!(tab.at(MIDNIGHT).returning.is_empty());
}

#[test]
fn a_mark_goes_when_its_declaration_is_off_again_or_gone_or_the_persona_changes() {
    for (case, change) in [
        ("off again", json!("off")),
        ("gone", Value::Null),
        ("another persona", json!("persona")),
    ] {
        let after_clear = agreeing(list_sample(fixture!(
            "persona-flows-v1/list-after-clear.json"
        )));
        let mut tab = read_once(&default_head(), &after_clear, vec![custom()]);
        tab.kept.keep(CALENDAR, PERSONA);
        assert!(!tab.kept.settle(AGENT, &tab.held));
        assert_eq!(tab.at(MIDNIGHT).returning.len(), 1, "{case}");
        let mut later = after_clear.clone();
        match change.as_str() {
            Some("off") => {
                let calendar = declaration_of(&mut later, CALENDAR);
                calendar["off"] = json!(true);
                calendar["can_turn_off"] = json!(false);
                calendar["can_turn_on"] = json!(true);
                calendar["state"] = json!("off");
            }
            Some(_) => later["result"]["persona"]["id"] = json!("another"),
            None => later["result"]["flows"]
                .as_array_mut()
                .unwrap()
                .retain(|row| row["package"] != CALENDAR),
        }
        reread(&mut tab, &later);
        assert!(tab.kept.settle(AGENT, &tab.held), "{case}");
        assert!(
            tab.kept.is_empty() && tab.at(MIDNIGHT).returning.is_empty(),
            "{case}"
        );
    }
}

#[test]
fn a_new_revision_withholds_switches_until_a_list_begun_after_it() {
    let mut tab = read_once(&default_head(), &declares_both_kinds(), vec![board_copy()]);
    assert!(copy(&tab.at(MIDNIGHT), BOARD_COPY).switch.is_some());

    assert!(tab.held.persona_scope(AGENT, configured(1)));
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.link, kind("board-tidy", By::List), "its facts stay");
    assert!(
        every_switch(&shown).is_empty(),
        "no switch from the older list"
    );
    assert_eq!(shown.tally("board-tidy"), None);
    assert_eq!(shown.count, Some(1));

    reread(&mut tab, &declares_both_kinds());
    let shown = tab.at(MIDNIGHT);
    assert!(
        copy(&shown, BOARD_COPY)
            .switch
            .as_ref()
            .is_some_and(|switch| switch.pressable)
    );
    assert_eq!(shown.tally("board-tidy").unwrap().active, 1);
}

#[test]
fn a_later_list_from_a_changed_persona_revision_stands_and_an_earlier_reads_answer_is_dropped() {
    let mut tab = read_once(&default_head(), &declares_both_kinds(), vec![board_copy()]);
    let earlier = tab.held.begin_persona(AGENT).unwrap();
    // A Turn on of the cleanup begins a later read when it answers.
    let cleanup = tab.at(MIDNIGHT).declared[CLEANUP].request.clone();
    let sent = tab.held.begin_persona_write(&cleanup).unwrap();
    let later = tab.held.persona_written(&cleanup, sent, false).unwrap();
    // The later list comes from the persona's next revision (`persona.sha256`
    // rewritten), which no longer lets board-tidy be turned off.
    let mut revised = declares_both_kinds();
    revised["result"]["persona"]["sha256"] = json!("revised");
    declaration_of(&mut revised, "board-tidy")["can_turn_off"] = json!(false);
    tab.held
        .apply_persona(AGENT.into(), later, Ok(list(&revised)));
    assert!(copy(&tab.at(MIDNIGHT), BOARD_COPY).switch.is_none());

    assert!(
        !tab.held
            .apply_persona(AGENT.into(), earlier, Ok(list(&declares_both_kinds()))),
        "the earlier read's late answer is dropped"
    );
    let shown = tab.at(MIDNIGHT);
    assert!(copy(&shown, BOARD_COPY).switch.is_none());
    let held = tab.held.persona_held(AGENT).list.unwrap();
    assert_eq!(held.persona.as_ref().unwrap().sha256, "revised");

    // A later list naming no persona withholds every join.
    let mut no_persona = declares_both_kinds();
    no_persona["result"]["persona"] = Value::Null;
    reread(&mut tab, &no_persona);
    let shown = tab.at(MIDNIGHT);
    assert_eq!(copy(&shown, BOARD_COPY).link, Link::Unknown);
    assert!(every_switch(&shown).is_empty());
}

#[test]
fn a_failed_reread_shows_beside_the_waiting_switch_and_never_as_refused() {
    let mut tab = read_once(&default_head(), &declares_both_kinds(), vec![board_copy()]);
    let request = copy(&tab.at(MIDNIGHT), BOARD_COPY)
        .switch
        .as_ref()
        .unwrap()
        .request
        .clone();
    let sent = tab.held.begin_persona_write(&request).unwrap();
    let state = |tab: &Tab| {
        let shown = tab.at(MIDNIGHT);
        let switch = copy(&shown, BOARD_COPY).switch.clone().unwrap();
        (switch.state, switch.pressable)
    };
    assert_eq!(state(&tab), (SwitchState::Sending, false));
    let read = tab.held.persona_written(&request, sent, false).unwrap();
    assert_eq!(
        state(&tab),
        (SwitchState::Awaiting { failed: false }, false)
    );
    tab.held
        .apply_persona(AGENT.into(), read, Err(Failure::Unanswered));
    assert_eq!(
        state(&tab),
        (SwitchState::Awaiting { failed: true }, false),
        "the read failed: no reissue, no refusal"
    );
    let shown = tab.at(MIDNIGHT);
    assert_eq!(copy(&shown, BOARD_COPY).link, kind("board-tidy", By::List));
    assert_eq!(
        shown.tally("board-tidy"),
        None,
        "no count from the kept list"
    );

    reread(&mut tab, &declares_both_kinds());
    assert_eq!(state(&tab), (SwitchState::Ready, true));

    // Prefrontal refuses the next press itself.
    let sent = tab.held.begin_persona_write(&request).unwrap();
    tab.held.persona_written(&request, sent, true).unwrap();
    assert_eq!(state(&tab), (SwitchState::Refused, true));
}

/* ------------------------------------------- keepers and repeated ids */

#[test]
fn a_copy_whose_keeper_cant_be_read_names_its_kind_but_carries_no_switch() {
    // The board tidy copy with a keeper of a kind this app doesn't know
    // (`managed_by` rewritten), beside the docs-proposals copy.
    let mut unreadable = board_copy();
    unreadable["managed_by"] = json!({"kind": "steward", "id": "sample"});
    let flows = vec![unreadable, docs_copy()];
    let tab = Tab::new(
        &default_head(),
        held(
            Some(overview(flows.clone())),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.link, kind("board-tidy", By::List));
    assert!(row.switch.is_none());
    assert!(package_switches(&shown, "board-tidy").is_empty());
    let docs = copy(&shown, DOCS_COPY);
    assert!(
        docs.switch.is_some(),
        "the other declaration keeps its switch"
    );

    // Turned off by the persona: its Off row has no switch while the copy
    // may still be there.
    let mut off = declares_both_kinds();
    let board = declaration_of(&mut off, "board-tidy");
    board["off"] = json!(true);
    board["can_turn_off"] = json!(false);
    board["can_turn_on"] = json!(true);
    board["state"] = json!("off");
    let tab = Tab::new(
        &default_head(),
        held(Some(overview(flows)), Some(list(&off))),
    );
    let shown = tab.at(MIDNIGHT);
    let off_kinds: Vec<&str> = tab
        .groups
        .off
        .iter()
        .map(|kind| kind.row.item.id.as_str())
        .collect();
    assert_eq!(off_kinds, ["board-tidy"]);
    assert_eq!(copy(&shown, BOARD_COPY).home, Home::Off);
    assert!(package_switches(&shown, "board-tidy").is_empty());
}

#[test]
fn a_module_kept_on_demand_copy_joins_its_kind_by_template_and_no_persona_switch_takes_it() {
    // The reminder, kept by a module (`managed_by` rewritten), while the
    // list declares remind-at too: on, with no copies, and switchable.
    let mut kept_by_module = reminder(REMINDER);
    kept_by_module["managed_by"] = json!({"kind": "module", "module": "prefrontal"});
    let mut reply = declares_both_kinds();
    declare(&mut reply, "remind-at", false, json!([]));
    let tab = Tab::new(
        &ten_kinds(),
        held(Some(overview(vec![kept_by_module])), Some(list(&reply))),
    );
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, REMINDER);
    assert_eq!(row.link, kind("remind-at", By::Template));
    assert!(row.reminder);
    assert!(row.switch.is_none() && row.outcome.is_none());
    assert!(package_switches(&shown, "remind-at").is_empty());
    assert_eq!(
        shown.split,
        Some(Split {
            from_kinds: 1,
            kinds: 10,
            separate: 0
        })
    );
}

#[test]
fn an_id_listed_with_different_rows_shows_once_with_its_state_unknown() {
    let mut paused = board_copy();
    paused["state"] = json!("disabled");
    paused["disabled"] = json!({"by": "owner", "reason": null});
    let tab = Tab::new(
        &default_head(),
        held(
            Some(overview(vec![board_copy(), paused.clone(), docs_copy()])),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(
        (row.home, &row.attention, &row.link),
        (
            Home::Attention,
            &Some(Attention::StateUnknown),
            &Link::Conflict
        )
    );
    assert!(row.switch.is_none() && row.outcome.is_none());
    assert!(package_switches(&shown, "board-tidy").is_empty());
    let docs = copy(&shown, DOCS_COPY);
    assert_eq!(docs.link, kind("docs-proposals", By::List));
    assert!(
        docs.switch.is_some(),
        "the other declaration keeps its switch"
    );
    assert_eq!(shown.count, Some(1));

    // Only the second of the rows is this Alfonso's (`audience` and `owner`
    // of the first rewritten): that one shows, still of unknown state.
    let mut elsewhere = board_copy();
    elsewhere["audience"] = json!({"kind": "agent", "id": "agent_phone_other"});
    elsewhere["owner"] = json!("agent_phone_other");
    let tab = Tab::new(
        &default_head(),
        held(
            Some(overview(vec![elsewhere, paused])),
            Some(list(&declares_both_kinds())),
        ),
    );
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, BOARD_COPY);
    assert_eq!(row.flow.disabled, Some((Some("owner".into()), None)));
    assert_eq!(
        (row.home, &row.attention, &row.link),
        (
            Home::Attention,
            &Some(Attention::StateUnknown),
            &Link::Conflict
        )
    );
    assert!(package_switches(&shown, "board-tidy").is_empty());
}

#[test]
fn a_repeated_id_lends_its_declaration_no_switch_and_doesnt_replace_its_mark() {
    // list-after-disable's sample-calendar, whose one copy the overview
    // lists twice.
    let twice = vec![
        persona_disabled(CALENDAR_COPY, CALENDAR),
        persona_disabled(CALENDAR_COPY, CALENDAR),
        custom(),
    ];
    let tab = Tab::new(
        &default_head(),
        held(Some(overview(twice)), Some(list(&after_disable(|_| {})))),
    );
    let shown = tab.at(MIDNIGHT);
    let row = copy(&shown, CALENDAR_COPY);
    assert_eq!((row.home, &row.link), (Home::Off, &Link::Conflict));
    assert!(package_switches(&shown, CALENDAR).is_empty());
    assert_eq!(
        off_rows(&shown),
        [CLEANUP, OPTIONAL_OFF],
        "a copy is listed: no row of its own"
    );
    assert!(
        shown.declared[CLEANUP].pressable,
        "the other declaration keeps its own"
    );

    // Turned on here, and the returned copy's id is listed twice: that
    // can't stand for the declaration, so the mark stays, with no switch.
    const RETURNED: &str = "sample-calendar_returned";
    let mut returned = board_copy();
    returned["flow_id"] = json!(RETURNED);
    returned["persona"]["package"] = json!(CALENDAR);
    let mut carries = agreeing(list_sample(fixture!(
        "persona-flows-v1/list-after-clear.json"
    )));
    declaration_of(&mut carries, CALENDAR)["flow_ids"] = json!([RETURNED]);
    let mut tab = Tab::new(
        &default_head(),
        held(
            Some(overview(vec![returned.clone(), returned, custom()])),
            Some(list(&carries)),
        ),
    );
    tab.kept.keep(CALENDAR, PERSONA);
    assert!(!tab.kept.settle(AGENT, &tab.held));
    let shown = tab.at(MIDNIGHT);
    assert_eq!(shown.returning.len(), 1);
    assert_eq!(copy(&shown, RETURNED).link, Link::Conflict);
    assert!(package_switches(&shown, CALENDAR).is_empty());
}

/// `flow` as the copy `id` the configuration's persona keeps: `flow_id`
/// and `managed_by` rewritten.
fn kept_by_persona(mut flow: Value, id: &str) -> Value {
    flow["flow_id"] = json!(id);
    flow["managed_by"] = persona_keeps();
    flow
}

/// The first installs that carry no switch, each with what it is.
fn unsettled_installs() -> [(&'static str, Value); 5] {
    let mut malformed = waiting_for_keys();
    malformed["projected"] = json!(1);
    [
        ("waiting", waiting_for_keys()),
        ("ended", keys_ended()),
        ("timed out", keys_ran_out()),
        ("unclear", unclear()),
        ("malformed", malformed),
    ]
}

#[test]
fn a_first_install_that_waits_was_refused_or_is_unclear_never_carries_the_switch() {
    const FIRST: &str = "phone-persona_a";
    const SECOND: &str = "phone-persona_b";
    const PACKAGE: &str = "phone-persona";
    for (what, attempt) in unsettled_installs() {
        // `projected` removed: stored or not, it carries none.
        let mut stored = attempt.clone();
        stored.as_object_mut().unwrap().remove("projected");
        for (attempt, off) in [
            (attempt.clone(), false),
            (attempt, true),
            (stored.clone(), false),
            (stored, true),
        ] {
            let what = format!("{what}, declaration off: {off}");
            let attempt = kept_by_persona(attempt, FIRST);
            let reply = after_disable(|reply| declare(reply, PACKAGE, off, json!([FIRST, SECOND])));

            // Alone, and the declaration has no row of its own: nowhere.
            let tab = Tab::new(
                &default_head(),
                held(Some(overview(vec![attempt.clone()])), Some(list(&reply))),
            );
            let shown = tab.at(MIDNIGHT);
            let row = copy(&shown, FIRST);
            assert_eq!(row.link, kind(PACKAGE, By::List), "{what}");
            assert_eq!(
                (row.home, row.switch.as_ref(), row.outcome),
                (Home::Attention, None, None),
                "{what}"
            );
            assert!(package_switches(&shown, PACKAGE).is_empty(), "{what}");

            // Listed before another copy of the declaration, it leaves that
            // copy its switch.
            let mut other = board_copy();
            other["flow_id"] = json!(SECOND);
            other["persona"]["package"] = json!(PACKAGE);
            let tab = Tab::new(
                &default_head(),
                held(Some(overview(vec![attempt, other])), Some(list(&reply))),
            );
            let shown = tab.at(MIDNIGHT);
            assert_eq!(copy(&shown, FIRST).switch, None, "{what}");
            let switches = package_switches(&shown, PACKAGE);
            assert_eq!(switches.len(), 1, "{what}");
            assert_eq!(switches[0].host, Host::Copy(SECOND.into()), "{what}");
            assert_eq!(switches[0].request.clear, off, "{what}");
            assert!(switches[0].pressable, "{what}");
        }
    }
}

#[test]
fn a_persona_off_kind_whose_first_install_is_unsettled_turns_on_from_its_off_row() {
    const FIRST: &str = "phone-persona_a";
    const PACKAGE: &str = "phone-persona";
    let reply = after_disable(|reply| declare(reply, PACKAGE, true, json!([FIRST])));
    for (what, attempt) in unsettled_installs() {
        let flows = vec![kept_by_persona(attempt, FIRST)];
        let tab = Tab::new(
            &phone_persona_kind(FIRST),
            held(Some(overview(flows)), Some(list(&reply))),
        );
        let shown = tab.at(MIDNIGHT);
        let row = copy(&shown, FIRST);
        assert_eq!((row.home, row.switch.as_ref()), (Home::Attention, None));
        let switches = package_switches(&shown, PACKAGE);
        assert_eq!(switches.len(), 1, "{what}");
        assert_eq!(switches[0].host, Host::Declaration(PACKAGE.into()));
        assert!(
            switches[0].request.clear && switches[0].pressable,
            "{what}: Turn on"
        );
    }
}

#[test]
fn a_copy_that_lost_its_version_keeps_its_declarations_switch() {
    const FIRST: &str = "phone-persona_a";
    const PACKAGE: &str = "phone-persona";
    for (off, home) in [(false, Home::Attention), (true, Home::Off)] {
        let reply = after_disable(|reply| declare(reply, PACKAGE, off, json!([FIRST])));
        let flows = vec![kept_by_persona(lost_version(), FIRST)];
        let tab = Tab::new(
            &default_head(),
            held(Some(overview(flows)), Some(list(&reply))),
        );
        let shown = tab.at(MIDNIGHT);
        let row = copy(&shown, FIRST);
        assert_eq!(row.home, home);
        let switch = row.switch.as_ref().expect("a stored copy keeps its switch");
        assert_eq!(switch.request.clear, off);
        assert!(switch.pressable);
    }
}
