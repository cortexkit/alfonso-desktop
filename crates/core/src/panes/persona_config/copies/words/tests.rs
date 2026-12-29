//! The words each copy of the Flows tab says, replayed from the pinned
//! overview samples. Where a test needs a fact no sample records, it
//! rewrites named fields of a pinned sample here in test code; every
//! published file stays as recorded.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::tests::{
    AGENT, BOARD_COPY, DOCS_COPY, MIDNIGHT, MINUTE, PERSONA, REMINDER, Tab, agreeing, board_copy,
    configuration_sample, copy, custom, docs_copy, draft, first, five_of_ten, held, keys_ended,
    list, list_sample, module_flow, overview, reminder, rows, waiting_for_keys, with_kind,
};
use super::*;
use crate::clock::Zone;
use crate::panes::flows::schedule_words;
use crate::panes::persona_config::flow_groups::flow_groups;
use crate::panes::persona_config::{Context, Mode, Save};
use crate::wire::flows::{Flows, Schedule, templates};

const NAME: &str = "Clio";
/// Another Alfonso, whose name the model knows.
const ALMA: &str = "agent_alma";
/// The owners the watch and the Catalog update samples record.
const WATCHER: &str = "agent_watch";
const CATALOG_OWNER: &str = "agent_0123456789abcdef";
/// The viewer's calendar: UTC, at the midnight Basal read the samples.
const CLOCK: NameClock = NameClock {
    now: MIDNIGHT,
    zone: Zone::Utc,
};

/// The module names the daemon's catalog gives.
fn names() -> ModuleNames {
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({"generation": 1, "modules": [
            {"module_id": "prefrontal", "display_name": "Agent Coordination", "roles": [], "control_ops": []},
            {"module_id": "magic-context", "display_name": "Magic Context", "roles": [], "control_ops": []}
        ]}))
        .unwrap(),
    )
}

/// The words of the copy `id` as `tab` shows it at `now`, to a viewer in
/// the UTC calendar whose time zone is named `zone_name`.
fn words_in(tab: &Tab, id: &str, now: i64, zone_name: &str) -> CopyWords {
    let names = names();
    let shown = tab.at(now);
    let other = |agent: &str| (agent == ALMA).then(|| "Alma".to_owned());
    copy_words(
        copy(&shown, id),
        &Wording {
            agent: tab.agent,
            name: NAME,
            agent_name: &other,
            names: &names,
            configuration: tab.draft.read(),
            held: &tab.held,
            clock: NameClock {
                now,
                zone: Zone::Utc,
            },
            zone_name,
        },
    )
}

fn words(tab: &Tab, id: &str) -> CopyWords {
    words_in(tab, id, MIDNIGHT, "UTC")
}

/// The tab of `agent`, whose overview lists `flows`, with no persona list
/// read, over default_head_configuration as recorded.
fn alone(agent: &'static str, flows: Vec<Value>) -> Tab {
    let mut held = Flows::default();
    held.lists.insert(Some(agent.into()), Ok(overview(flows)));
    Tab::of(
        agent,
        &configuration_sample("default_head_configuration"),
        held,
    )
}

/// The words of `flow`, the one copy in this Alfonso's tab.
fn only(flow: Value) -> CopyWords {
    let id = flow["flow_id"].as_str().unwrap().to_owned();
    words(&alone(AGENT, vec![flow]), &id)
}

/// Basal's templates, read the way the app reads them.
fn catalog_of(rows: Value) -> Option<Result<Vec<Template>, String>> {
    Some(templates(&json!({ "templates": rows })))
}

fn titled(name: &str, title: &str) -> Value {
    json!({"name": name, "title": title, "version": 1, "params": []})
}

fn without(mut flow: Value, member: &str) -> Value {
    flow.as_object_mut().unwrap().remove(member);
    flow
}

/* ------------------------------------------------------------- titles */

/// The copy of phone-template overview-copies-and-removed names "Quick for
/// Owner", whose author title is its flow id.
const QUICK: &str = "phone-template_1232fc72ba51bed7";

fn quick() -> Value {
    rows(fixture!("flows-phone-v1/overview-copies-and-removed.json"))[1].clone()
}

#[test]
fn a_copy_is_titled_by_its_name_then_its_template_then_its_author_then_its_id() {
    // Basal's name, its time part written in the viewer's calendar.
    let timed = rows(fixture!("flows-phone-v1/overview-copies-and-removed.json"))[2].clone();
    let shown = only(timed);
    assert_eq!(
        (shown.title.as_str(), shown.id_title),
        ("Quick for Owner at 00:30", false)
    );

    // "Quick for Owner" with an author title (`title`), and a title for
    // phone-template among Basal's templates: three titles that differ.
    let mut differing = quick();
    differing["title"] = json!("Check quickly");
    let with_template = |flow: &Value| {
        let mut tab = alone(AGENT, vec![flow.clone()]);
        tab.held.templates = catalog_of(json!([titled("phone-template", "Quick check")]));
        words(&tab, QUICK)
    };
    let shown = with_template(&differing);
    assert_eq!(
        (shown.title.as_str(), shown.id_title),
        ("Quick for Owner", false)
    );
    // The author's title and the package stay in the disclosure, and in
    // what a screen reader says.
    assert_eq!(
        shown.fact(WHAT_IT_DOES),
        Some("Check quickly. A test flow.")
    );
    assert_eq!(
        shown.fact(FROM),
        Some("Agent Coordination \u{b7} phone-template v1")
    );
    let spoken = shown.spoken();
    for said in ["Quick for Owner", "Check quickly", "phone-template v1"] {
        assert!(spoken.contains(said), "{said}: {spoken}");
    }

    // A blank name gives way to the template's title.
    differing["name"]["text"] = json!("  ");
    let shown = with_template(&differing);
    assert_eq!(shown.title, "Quick check");
    assert_eq!(
        shown.fact(WHAT_IT_DOES),
        Some("Check quickly. A test flow.")
    );

    // Without a template title, the author's, said once.
    let shown = only(differing.clone());
    assert_eq!(
        (shown.title.as_str(), shown.id_title),
        ("Check quickly", false)
    );
    assert_eq!(shown.fact(WHAT_IT_DOES), Some("A test flow."));

    // An author title that is only the flow id is no title: the id shows,
    // smaller.
    differing["title"] = json!(QUICK);
    let shown = only(differing);
    assert_eq!((shown.title.as_str(), shown.id_title), (QUICK, true));
    assert_eq!(shown.fact(WHAT_IT_DOES), Some("A test flow."));
}

/// The id and the purpose of the first installs flows-phone-v1-key-wait
/// records, each titled by its id.
const INSTALL: &str = "example--flow-watch_fa0c99df808d3088";
const INSTALL_PURPOSE: &str = "Review or install a catalog flow";

#[test]
fn a_first_install_with_no_flow_stored_is_called_by_its_title_its_purpose_or_what_it_is() {
    // Each title Basal may send in place of a name.
    for title in [
        Some(json!(INSTALL)),
        Some(json!("")),
        Some(json!("  ")),
        Some(Value::Null),
        None,
    ] {
        for recorded in [waiting_for_keys(), keys_ended()] {
            let mut flow = without(recorded, "title");
            if let Some(title) = &title {
                flow["title"] = title.clone();
            }
            let shown = only(flow.clone());
            assert_eq!(
                (shown.title.as_str(), shown.id_title),
                (INSTALL_PURPOSE, false),
                "titled {title:?}"
            );
            assert_eq!(shown.fact(WHAT_IT_DOES), None, "the purpose is said once");
            assert_eq!(shown.spoken().matches(INSTALL_PURPOSE).count(), 1);
            assert!(!shown.spoken().contains(INSTALL), "{}", shown.spoken());

            for purpose in [json!(" "), Value::Null] {
                flow["purpose"] = purpose;
                let shown = only(flow.clone());
                assert_eq!(
                    (shown.title.as_str(), shown.id_title),
                    ("Automation", false)
                );
                assert_eq!(shown.fact(WHAT_IT_DOES), None);
                assert!(!shown.spoken().contains(INSTALL), "{}", shown.spoken());
            }
        }
    }

    // A real title stays the heading, and the purpose is said below it.
    let mut named = waiting_for_keys();
    named["title"] = json!("Catalog watch");
    let shown = only(named.clone());
    assert_eq!(
        (shown.title.as_str(), shown.id_title),
        ("Catalog watch", false)
    );
    assert_eq!(shown.fact(WHAT_IT_DOES), Some(INSTALL_PURPOSE));
    named["purpose"] = Value::Null;
    let shown = only(named);
    assert_eq!(shown.title, "Catalog watch");
    assert_eq!(shown.fact(WHAT_IT_DOES), None);

    // Its template's title says what the package is, not this install.
    let mut templated = waiting_for_keys();
    templated["template"] = json!("phone-template");
    let mut tab = alone(AGENT, vec![templated]);
    tab.held.templates = catalog_of(json!([titled("phone-template", "Quick check")]));
    assert_eq!(words(&tab, INSTALL).title, INSTALL_PURPOSE);
}

#[test]
fn a_stored_first_install_keeps_its_own_title_and_purpose() {
    let shown = only(without(waiting_for_keys(), "projected"));
    assert_eq!((shown.title.as_str(), shown.id_title), (INSTALL, true));
    assert_eq!(shown.fact(WHAT_IT_DOES), Some(INSTALL_PURPOSE));
}

#[test]
fn the_author_title_leads_what_it_does_without_doubling_its_words() {
    let mut flow = quick();
    flow["title"] = json!("Check quickly!");
    assert_eq!(
        only(flow.clone()).fact(WHAT_IT_DOES),
        Some("Check quickly! A test flow."),
        "no second stop after the author's own"
    );
    flow["title"] = json!("A test flow");
    assert_eq!(
        only(flow.clone()).fact(WHAT_IT_DOES),
        Some("A test flow."),
        "the same words are said once"
    );
    flow["title"] = json!("Check quickly");
    flow["purpose"] = json!("  ");
    assert_eq!(only(flow).fact(WHAT_IT_DOES), Some("Check quickly"));
}

#[test]
fn without_a_template_title_a_copy_shows_its_author_title_or_its_id() {
    let templates = || catalog_of(json!([titled("phone-persona", "Docs helper flow")]));
    // overview-own-docs-proposals: no template Basal lists, so its
    // author's title.
    let mut tab = alone(
        AGENT,
        vec![first(fixture!(
            "flows-phone-v1/overview-own-docs-proposals.json"
        ))],
    );
    tab.held.templates = templates();
    let shown = words(&tab, "docs-proposals_a2d07d61b3922cc4");
    assert_eq!(
        (shown.title.as_str(), shown.id_title),
        ("Review docs proposals", false)
    );
    assert_eq!(shown.fact(FROM), Some("Clio \u{b7} docs-proposals v1"));

    // overview-persona-off: its author's title is its id. No row of the
    // configuration lists its persona's package, so even a template named
    // like the package gives it no title.
    const OFF: &str = "phone-persona_44946cad107a11de";
    let persona_off = rows(fixture!("flows-phone-v1/overview-persona-off.json"));
    let mut tab = alone(AGENT, persona_off.clone());
    tab.held.templates = templates();
    let shown = words(&tab, OFF);
    assert_eq!((shown.title.as_str(), shown.id_title), (OFF, true));

    // A configuration row listing the package maps it: a plain package is
    // its own template id.
    let mut tab = Tab::new(
        &with_kind("phone-persona", None),
        held(Some(overview(persona_off)), None),
    );
    tab.held.templates = templates();
    assert_eq!(words(&tab, OFF).title, "Docs helper flow");
}

#[test]
fn a_persona_copy_finds_its_template_through_the_id_the_rows_carry() {
    // The long package persona-flows-v1/list.json declares, and the hashed
    // template id it carries for it.
    const LONG: &str = "@cortexkit/a-very-long-package-name-that-needs-hashing";
    const HASHED: &str = "cortexkit--a-very-long-packag_6c425ad00b478de3";
    const NOTES: &str = "module-notes_88ff8d5c0b603ca1";
    // overview-managed-by-module's flow, bound to the long package
    // (`persona`).
    let mut flow = module_flow();
    flow["persona"] = json!({
        "id": PERSONA, "package": LONG, "source_kind": "module",
        "module": "prefrontal", "off": false, "reason": null
    });
    let catalog = || {
        catalog_of(json!([
            titled(HASHED, "Long flow"),
            titled(
                "cortexkit--a-very-long-package-name-that-needs-hashing",
                "A slug"
            ),
            titled(LONG, "By package"),
        ]))
    };
    let reply = agreeing(list_sample(fixture!("persona-flows-v1/list.json")));
    let title = |configuration: &Value, listed: bool| {
        let read = listed.then(|| list(&reply));
        let mut tab = Tab::new(
            configuration,
            held(Some(overview(vec![flow.clone()])), read),
        );
        tab.held.templates = catalog();
        words(&tab, NOTES).title
    };
    // The configuration carries the hashed id, or leaves it to the list.
    assert_eq!(title(&with_kind(LONG, Some(HASHED)), false), "Long flow");
    assert_eq!(title(&with_kind(LONG, None), true), "Long flow");
    // Two different ids for the package find no template.
    assert_eq!(
        title(&with_kind(LONG, Some("cortexkit--another")), true),
        "File module notes"
    );
    // Nor does a package no row lists: no id is made up from it.
    assert_eq!(
        title(&configuration_sample("default_head_configuration"), false),
        "File module notes"
    );
}

/* ------------------------------------------------------------ sources */

#[test]
fn each_pinned_copy_says_where_it_comes_from_in_the_ruled_order() {
    // A persona keeps it: by the keeper's title, with its maker beside it
    // in the disclosure.
    let shown = only(first(fixture!(
        "flows-phone-v1/overview-managed-by-persona.json"
    )));
    assert_eq!(shown.source.as_deref(), Some("From Alfonso persona"));
    assert_eq!(
        shown.fact(FROM),
        Some("Alfonso persona \u{b7} made by Agent Coordination \u{b7} board-tidy v1")
    );
    // A module keeps it, and made it: said once.
    let shown = only(module_flow());
    assert_eq!(shown.source.as_deref(), Some("From Magic Context"));
    assert_eq!(shown.fact(FROM), Some("Magic Context"));
    // The Alfonso made these from templates. own-remind-at has no list to
    // verify its kind, so it is no reminder.
    for (sample, package) in [
        (
            fixture!("flows-phone-v1/overview-own-remind-at.json"),
            "remind-at v1",
        ),
        (
            fixture!("flows-phone-v1/overview-own-docs-proposals.json"),
            "docs-proposals v1",
        ),
        (
            fixture!("flows-phone-v1/overview-first-match.json"),
            "phone-first-match v1",
        ),
    ] {
        let shown = only(first(sample));
        assert_eq!(shown.source.as_deref(), Some("From Clio"), "{package}");
        assert_eq!(
            shown.fact(FROM),
            Some(format!("Clio \u{b7} {package}").as_str())
        );
    }
    // own-cron records no maker, and its owner isn't taken for one.
    let shown = only(custom());
    assert_eq!((shown.source.as_deref(), shown.fact(FROM)), (None, None));
    // The person added the watch's copy.
    let watch: Value =
        serde_json::from_str(fixture!("flows-phone-v1/overview-watch.json")).unwrap();
    let tab = alone(WATCHER, vec![watch["read"]["flows"][1].clone()]);
    let shown = words(&tab, "watch-synthetic-copy_d6ffc411bf932ad6");
    assert_eq!(shown.source.as_deref(), Some(ADDED_BY_YOU));
    assert_eq!(
        shown.fact(FROM),
        Some("Added by you \u{b7} watch-synthetic-copy v1")
    );
    // Agent Coordination installed the Catalog's copy.
    let tab = alone(
        CATALOG_OWNER,
        vec![first(fixture!(
            "flows-phone-v1/overview-catalog-update-open.json"
        ))],
    );
    let shown = words(&tab, "example--flow-watch_fa0c99df808d3088");
    assert_eq!(shown.source.as_deref(), Some("From Agent Coordination"));
}

#[test]
fn a_linked_copy_comes_from_the_persona_and_a_conflicting_one_says_nothing() {
    let tab = five_of_ten(Vec::new());
    // The board copy the list links, which its persona keeps.
    let shown = words(&tab, BOARD_COPY);
    assert_eq!(shown.source.as_deref(), Some("From Alfonso persona"));
    // The docs-proposals copy the list links names no persona: the
    // persona, with the maker Basal recorded beside it.
    let shown = words(&tab, DOCS_COPY);
    assert_eq!(shown.source.as_deref(), Some(FROM_PERSONA));
    assert_eq!(
        shown.fact(FROM),
        Some("The persona \u{b7} made by Clio \u{b7} docs-proposals v1")
    );
    // The reminder its template maps to remind-at.
    assert_eq!(
        words(&tab, REMINDER).source.as_deref(),
        Some("Reminder set by Clio")
    );

    // board_copy listed twice with rows that differ (`state`): its reads
    // conflict, so nothing says where it comes from.
    let mut paused = board_copy();
    paused["state"] = json!("disabled");
    let shown = words(&alone(AGENT, vec![board_copy(), paused]), BOARD_COPY);
    assert_eq!(shown.source, None);
    assert_eq!(shown.fact(FROM), Some("board-tidy v1"));
}

#[test]
fn a_persona_maker_and_keeper_are_named_as_basal_records_them() {
    // A title already ending in "persona" isn't given the word again.
    let mut flow = board_copy();
    flow["managed_by"]["title"] = json!("SWE head persona");
    assert_eq!(only(flow).source.as_deref(), Some("From SWE head persona"));
    // Without the keeper's title, the binding's, for the same persona; a
    // binding to another persona lends none.
    let mut flow = without(board_copy(), "managed_by");
    flow["managed_by"] = json!({"kind": "persona", "persona_id": PERSONA});
    flow["persona"]["title"] = json!("Docs Helper");
    assert_eq!(
        only(flow.clone()).source.as_deref(),
        Some("From Docs Helper persona")
    );
    flow["persona"]["id"] = json!("another");
    assert_eq!(only(flow).source.as_deref(), Some(FROM_PERSONA));

    // The Alfonso's own flow from no template and no persona: own-cron
    // with a maker (`made_by`).
    let mut flow = custom();
    flow["made_by"] = json!({"kind": "agent", "agent_id": AGENT});
    assert_eq!(
        only(flow.clone()).source.as_deref(),
        Some("Custom automation by Clio")
    );
    // Another Alfonso, by its name when it is known; else nothing.
    flow["made_by"]["agent_id"] = json!(ALMA);
    assert_eq!(
        only(flow.clone()).source.as_deref(),
        Some("Custom automation by Alma")
    );
    flow["made_by"]["agent_id"] = json!("agent_unknown");
    assert_eq!(only(flow).source, None);

    // A keeper this app can't name leaves the maker to say.
    let mut flow = docs_copy();
    flow["managed_by"] = json!({"kind": "something_new"});
    assert_eq!(only(flow).source.as_deref(), Some("From Clio"));
}

/* -------------------------------------------------------- when it runs */

fn schedule(value: Value) -> Schedule {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_simple_interval_reads_as_every_so_often() {
    let read =
        |interval: &str| schedule_words(&schedule(json!({ "interval": interval })), CLOCK, "UTC");
    for (interval, said) in [
        ("1m", "Every minute"),
        ("5m", "Every 5 minutes"),
        ("1s", "Every second"),
        ("30s", "Every 30 seconds"),
        ("1h", "Every hour"),
        ("2h", "Every 2 hours"),
        ("1d", "Every day"),
        ("3d", "Every 3 days"),
    ] {
        assert_eq!(read(interval).as_deref(), Some(said), "{interval}");
    }
    for interval in [
        "1h30m",
        "PT5M",
        "0m",
        "m",
        "",
        "5",
        "5w",
        "-5m",
        "+5m",
        "5 m",
        "1.5h",
        "\u{ff15}m",
    ] {
        assert_eq!(read(interval), None, "{interval}");
    }
}

#[test]
fn one_instant_reads_in_the_viewers_calendar() {
    // The viewer's zone name doesn't matter to an instant.
    let at = |at: &str| schedule_words(&schedule(json!({ "at": at })), CLOCK, "Europe/Madrid");
    assert_eq!(
        at("2026-05-02T10:00:00Z").as_deref(),
        Some("Tomorrow at 10:00")
    );
    assert_eq!(
        at("2026-05-01T00:30:00Z").as_deref(),
        Some("1 May at 00:30")
    );
    assert_eq!(
        at("2026-05-03T09:00:00+02:00").as_deref(),
        Some("3 May at 07:00"),
        "the instant's own offset isn't the viewer's"
    );
    assert_eq!(
        at("2027-01-05T08:00:00Z").as_deref(),
        Some("5 Jan 2027 at 08:00")
    );
    assert_eq!(at("tomorrow at ten"), None);
    // overview-own-remind-at reads by its instant, not its trigger words.
    let shown = only(first(fixture!(
        "flows-phone-v1/overview-own-remind-at.json"
    )));
    assert_eq!(shown.when.as_deref(), Some("1 May at 00:30"));
}

#[test]
fn a_cron_at_one_time_of_day_keeps_its_wall_time_and_names_a_zone_unlike_the_viewers() {
    // overview-own-cron: 30 9 * * 1-5 in Europe/Madrid.
    let tab = alone(AGENT, vec![custom()]);
    for (viewer, said) in [
        ("Europe/Madrid", "Weekdays at 09:30"),
        ("UTC", "Weekdays at 09:30 (Europe/Madrid)"),
        ("America/New_York", "Weekdays at 09:30 (Europe/Madrid)"),
    ] {
        let shown = words_in(&tab, "phone-own-cron", MIDNIGHT, viewer);
        assert_eq!(shown.when.as_deref(), Some(said), "{viewer}");
        assert_eq!(
            (shown.cadence, shown.glyph),
            (Some(REPEATING_SCHEDULE), Glyph::Clock)
        );
    }
    // A cron naming no zone runs in UTC.
    let bare = schedule(json!({"cron": "0 8 * * *"}));
    assert_eq!(
        schedule_words(&bare, CLOCK, "UTC").as_deref(),
        Some("Daily at 08:00")
    );
    assert_eq!(
        schedule_words(&bare, CLOCK, "Europe/Madrid").as_deref(),
        Some("Daily at 08:00 (UTC)")
    );
    // An interval, and one day of the week, read as on the Flows page.
    for (cron, said) in [
        ("*/5 * * * *", "Every 5 minutes"),
        ("0 8 * * 1", "Every Monday at 08:00"),
    ] {
        let cron = schedule(json!({"cron": cron, "tz": "UTC"}));
        assert_eq!(schedule_words(&cron, CLOCK, "UTC").as_deref(), Some(said));
    }
    // No other shape reads in words.
    for cron in [
        "0 8 1 * *",
        "0 8 * * 1-6",
        "0 8 * * MON-FRI",
        "0 8,20 * * *",
        "60 8 * * *",
        "0 24 * * *",
        "0 8 * * * *",
        "0 8 * *",
    ] {
        let cron = schedule(json!({"cron": cron, "tz": "UTC"}));
        assert_eq!(schedule_words(&cron, CLOCK, "UTC"), None, "{cron:?}");
    }
    let two = schedule(json!({"cron": "0 8 * * *", "interval": "5m"}));
    assert_eq!(schedule_words(&two, CLOCK, "UTC"), None);
}

#[test]
fn a_known_event_reads_in_words() {
    // overview-managed-by-persona runs on plexus's pull_request_review.
    let shown = only(first(fixture!(
        "flows-phone-v1/overview-managed-by-persona.json"
    )));
    assert_eq!(
        (shown.when.as_deref(), shown.cadence, shown.glyph),
        (
            Some("A pull request gets feedback"),
            Some(EVERY_MATCHING_EVENT),
            Glyph::Pulse
        )
    );
    assert_eq!(shown.fact(RUNS), Some("on plexus pull_request_review"));
    // Magic Context's memory keeper list, by the event identity
    // catalog-flow-view-v1/keeper-v1-initial.json pins: own-docs-proposals
    // rewritten to run on it (`when.events`, `trigger`).
    let mut keeper = first(fixture!("flows-phone-v1/overview-own-docs-proposals.json"));
    keeper["when"]["events"] = json!([{"module": "magic-context", "name": "memory_keeper_list"}]);
    keeper["trigger"] = json!("on magic-context memory_keeper_list");
    let shown = only(keeper);
    assert_eq!(
        shown.when.as_deref(),
        Some("When Magic Context sends its memory review")
    );
    assert_eq!(
        shown.fact(RUNS),
        Some("on magic-context memory_keeper_list")
    );
}

#[test]
fn what_has_no_short_words_reads_as_basals_trigger() {
    const RAW: &str = "cron 30 9 * * 1-5, Europe/Madrid";
    let said = |flow: Value| {
        let shown = only(flow);
        (shown.when, shown.cadence, shown.glyph)
    };
    // Without run facts, from an older Basal, the trigger's schedule still
    // reads in words, but nothing is said of how often it repeats.
    assert_eq!(
        said(without(custom(), "when")),
        (
            Some("Weekdays at 09:30 (Europe/Madrid)".into()),
            None,
            Glyph::Neutral
        )
    );
    // A cron of another shape (own-cron's `cron` and `trigger` rewritten).
    let mut monthly = custom();
    monthly["when"]["schedule"]["cron"] = json!("0 9 1 * *");
    monthly["trigger"] = json!("cron 0 9 1 * *, Europe/Madrid");
    assert_eq!(
        said(monthly),
        (
            Some("cron 0 9 1 * *, Europe/Madrid".into()),
            Some(REPEATING_SCHEDULE),
            Glyph::Clock
        )
    );
    // A schedule and events together (own-cron with `when.events`).
    let mut both = custom();
    both["when"]["events"] = json!([{"module": "plexus", "name": "pull_request_review"}]);
    assert_eq!(said(both), (Some(RAW.into()), None, Glyph::Neutral));
    // Magic Context's docs proposals, which no pinned sample records yet:
    // own-docs-proposals rewritten to run on it (`when.events`, `trigger`).
    let mut proposal = first(fixture!("flows-phone-v1/overview-own-docs-proposals.json"));
    proposal["when"]["events"] = json!([{"module": "magic-context", "name": "docs_proposal"}]);
    proposal["trigger"] = json!("on magic-context docs_proposal");
    assert_eq!(
        said(proposal.clone()),
        (
            Some("An event from Context and Memory Manager: docs_proposal".into()),
            Some(EVERY_MATCHING_EVENT),
            Glyph::Pulse
        )
    );
    // More than one event, even known ones.
    proposal["when"]["events"] = json!([
        {"module": "plexus", "name": "pull_request_review"},
        {"module": "magic-context", "name": "memory_keeper_list"}
    ]);
    assert_eq!(
        said(proposal),
        (
            Some("on magic-context docs_proposal".into()),
            Some(EVERY_MATCHING_EVENT),
            Glyph::Pulse
        )
    );
}

#[test]
fn a_first_match_ending_and_an_expiry_are_said_apart_from_when_it_runs() {
    let first_match = || first(fixture!("flows-phone-v1/overview-first-match.json"));
    let shown = only(first_match());
    assert_eq!(shown.when.as_deref(), Some("A pull request gets feedback"));
    assert_eq!(shown.ends, Some(FIRST_MATCH));
    assert_eq!(shown.cadence, None, "nothing says it repeats without end");
    assert_eq!(shown.fact(ENDS), Some("1 May at 01:00"));
    assert!(shown.spoken().contains(FIRST_MATCH));
    // An ending this app doesn't know is still an ending, said in no words.
    let mut other = first_match();
    other["ends"] = json!("after_three");
    let shown = only(other);
    assert_eq!((shown.ends, shown.cadence), (None, None));
    // With no ending declared, it runs on every matching event.
    let shown = only(without(first_match(), "ends"));
    assert_eq!(
        (shown.ends, shown.cadence),
        (None, Some(EVERY_MATCHING_EVENT))
    );
}

/* ------------------------------------------------------------ the bell */

#[test]
fn only_a_verified_reminder_rings_the_bell() {
    // The reminder five_of_ten's configuration maps by template id.
    let shown = words(&five_of_ten(Vec::new()), REMINDER);
    assert_eq!(
        (shown.glyph, shown.cadence, shown.source.as_deref()),
        (
            Glyph::Bell,
            Some(ONE_TIME_REMINDER),
            Some("Reminder set by Clio")
        )
    );
    assert_eq!(shown.when.as_deref(), Some("1 May at 00:30"));
    // The same copy with nothing to verify its kind runs once all the same.
    let shown = only(first(fixture!(
        "flows-phone-v1/overview-own-remind-at.json"
    )));
    assert_eq!(
        (shown.glyph, shown.cadence, shown.source.as_deref()),
        (Glyph::Clock, Some(ONE_TIME_SCHEDULE), Some("From Clio"))
    );

    // A Catalog reminder, with and without its template id mapped: the
    // reminder overview-own-remind-at records as a Catalog copy
    // (`template`, `flow_id`, and no persona binding).
    const CATALOG: &str = "@cortexkit/flow-remind-at";
    let mut catalog = without(reminder("catalog-reminder"), "persona");
    catalog["template"] = json!("cortexkit--flow-remind-at");
    // The v1 Catalog copy details-catalog-template records, which runs every
    // minute, as this Alfonso's (`owner`).
    let mut interval: Value =
        serde_json::from_str(fixture!("flows-phone-v1/details-catalog-template.json")).unwrap();
    interval["owner"] = json!(AGENT);
    let reply = agreeing(list_sample(fixture!("persona-flows-v1/list.json")));
    for (mapping, glyph, cadence, source) in [
        (
            Some("cortexkit--flow-remind-at"),
            Glyph::Bell,
            ONE_TIME_REMINDER,
            "Reminder set by Clio",
        ),
        (None, Glyph::Clock, ONE_TIME_SCHEDULE, "From Clio"),
    ] {
        let tab = Tab::new(
            &with_kind(CATALOG, mapping),
            held(
                Some(overview(vec![catalog.clone(), interval.clone()])),
                Some(list(&reply)),
            ),
        );
        let shown = words(&tab, "catalog-reminder");
        assert_eq!(
            (shown.glyph, shown.cadence, shown.source.as_deref()),
            (glyph, Some(cadence), Some(source)),
            "{mapping:?}"
        );
        // A copy that repeats is never a reminder.
        let shown = words(&tab, "cortexkit--flow-remind-at_003c4294cb5730d0");
        assert_eq!(
            (shown.when.as_deref(), shown.cadence, shown.glyph),
            (Some("Every minute"), Some(REPEATING_SCHEDULE), Glyph::Clock)
        );
    }
}

/* ---------------------------------------------------------- disclosure */

#[test]
fn the_disclosure_lists_what_is_reported_and_never_reads_a_missing_run_as_none() {
    // overview-own-remind-at with a run after its instant (`last_run`).
    let remind_at = || first(fixture!("flows-phone-v1/overview-own-remind-at.json"));
    let ran = |outcome: &str| {
        let mut flow = remind_at();
        flow["last_run"] = json!({"at_ms": MIDNIGHT + 35 * MINUTE, "outcome": outcome});
        only(flow)
    };
    let shown = ran("failed");
    let labels: Vec<&str> = shown.facts.iter().map(|fact| fact.label).collect();
    assert_eq!(labels, [WHAT_IT_DOES, FROM, RUNS, ENDS, LAST_RUN]);
    assert_eq!(shown.fact(WHAT_IT_DOES), Some("A test flow."));
    assert_eq!(shown.fact(FROM), Some("Clio \u{b7} remind-at v1"));
    assert_eq!(shown.fact(RUNS), Some("at 2026-05-01 00:30:00 UTC"));
    assert_eq!(shown.fact(ENDS), Some("1 May at 01:00"));
    assert_eq!(shown.fact(LAST_RUN), Some("Failed \u{b7} 1 May at 00:35"));
    assert_eq!(
        ran("succeeded").fact(LAST_RUN),
        Some("Succeeded \u{b7} 1 May at 00:35")
    );
    assert_eq!(
        ran("timed_out").fact(LAST_RUN),
        Some("Timed out \u{b7} 1 May at 00:35")
    );

    // No run recorded, or one this app can't read: no Last run at all,
    // never a claim that it hasn't run.
    for last_run in [
        None,
        Some(Value::Null),
        Some(json!({"at_ms": MIDNIGHT + 35 * MINUTE})),
        Some(json!({"outcome": "failed"})),
        Some(json!("yesterday")),
    ] {
        let mut flow = without(remind_at(), "last_run");
        if let Some(last_run) = &last_run {
            flow["last_run"] = last_run.clone();
        }
        let shown = only(flow);
        assert_eq!(shown.fact(LAST_RUN), None, "{last_run:?}");
        let said: Vec<&str> = shown.facts.iter().map(|fact| fact.value.as_str()).collect();
        assert!(
            !said.iter().any(|value| value.contains("run yet")),
            "{said:?}"
        );
        assert!(!shown.spoken().contains("run yet"));
    }

    // A package without a version stands alone; with neither and no
    // source, there is no From.
    assert_eq!(
        only(without(remind_at(), "version")).fact(FROM),
        Some("Clio \u{b7} remind-at")
    );
    assert_eq!(only(custom()).fact(FROM), None);
}

#[test]
fn no_addition_is_said_to_require_approval_without_a_fact_establishing_it() {
    // No reply this app reads says a Catalog addition needs approval, so no
    // Ready row says it.
    let names = ModuleNames::default();
    let opened = BTreeSet::new();
    let save = Save::default();
    for sample in [
        "installed_unlisted_catalog_flow",
        "existing_alfonso_catalog_unavailable",
    ] {
        let draft = draft(&configuration_sample(sample));
        let groups = flow_groups(
            Mode::Alfonso,
            &draft,
            &Context {
                name: NAME,
                names: &names,
                runs: &|_: &str| Some(true),
                templates: &[],
                opened: &opened,
                save: &save,
            },
            &BTreeSet::new(),
        );
        assert!(!groups.ready.is_empty(), "{sample}");
        for kind in &groups.ready {
            let row = &kind.row;
            let said = [
                Some(row.title.as_str()),
                row.tag.map(|tag| tag.words()),
                row.summary.as_deref(),
                row.note.as_ref().map(|note| note.text.as_str()),
            ];
            assert!(
                !said
                    .iter()
                    .flatten()
                    .any(|words| words.contains("approval")),
                "{sample}: {said:?}"
            );
        }
    }
}
