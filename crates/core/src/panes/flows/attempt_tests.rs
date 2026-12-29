//! What the Flows list and details say of an attempt to install a version,
//! over every one of basal's recordings of one. A case they don't hold is a
//! recording with the one change its test names.

use serde_json::{Value, json};

use crate::wire::flows::{self, StateFilter};
use crate::wire::persona_flows::ListScope;

use super::*;

const JUNIPER: &str = "agent_0123456789abcdef";
const PHONE: &str = "agent_phone_owner";
const FLOW: &str = "example--flow-watch_fa0c99df808d3088";
const KEY_WAIT: &str = "flows-phone-v1-key-wait/";
const CONNECT: &str = "flows-phone-v1-connect-needed/";
/// When every recorded key can no longer be added.
const DEADLINE: i64 = 120_000;

const ENDED: &str = "Not installed. Access to a required key ended or was refused.";
const RAN_OUT: &str = "Not installed. The time to get key access ran out.";
const PURPOSE: &str = "Review or install a catalog flow";

fn reply(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    let mut value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    match value.pointer_mut("/response/result") {
        Some(result) => result.take(),
        None => value,
    }
}

fn model() -> Model {
    let mut model = Model::sample(0);
    for (agent, (id, name)) in model
        .agents
        .iter_mut()
        .zip([(JUNIPER, "Juniper"), (PHONE, "Iris")])
    {
        agent.id = id.into();
        agent.name = name.into();
    }
    model
}

/// The names the daemon's catalog gives the modules the recordings name.
fn modules() -> ModuleNames {
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
            {"module_id":"prefrontal","display_name":"Agent Coordination","roles":[],"control_ops":[]},
            {"module_id":"magic-context","display_name":"Memory","roles":[],"control_ops":[]},
        ]}))
        .unwrap(),
    )
}

/// The place showing `reply` as a read brings it.
fn read(reply: &Value) -> Flows {
    let mut held = Flows::default();
    held.apply_list(None, flows::overview(reply));
    held.picked = Some(FLOW.into());
    held
}

/// The place showing `reply` as a change its watch gives notice of, over a
/// flow of the same id that runs.
fn noticed(reply: &Value) -> Flows {
    let mut held = Flows::default();
    held.picked = Some(FLOW.into());
    let mut before = self::reply("flows-phone-v1/overview-catalog-update-open.json");
    before["flows"][0]
        .as_object_mut()
        .unwrap()
        .remove("update_pending");
    for (body, digest) in [(&before, "before"), (reply, "after")] {
        let frame = json!({"frame": "snapshot", "digest": digest, "body": body});
        let event = flows::overview_notice(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert!(held.snapshot_changes(&None, &event), "{digest}");
        assert_eq!(held.apply_event(None, event), None, "{digest}");
    }
    held
}

fn at(now: i64) -> NameClock {
    NameClock {
        now,
        zone: Zone::Utc,
    }
}

fn cards(held: &Flows, model: &Model, now: i64) -> Vec<Card> {
    let list = list(held, model, &modules(), "", at(now)).unwrap();
    list.items
        .into_iter()
        .filter_map(|item| match item {
            ListItem::Flow(card) => Some(card),
            _ => None,
        })
        .collect()
}

fn only_card(held: &Flows, model: &Model, now: i64) -> Card {
    let mut cards = cards(held, model, now);
    assert_eq!(cards.len(), 1);
    cards.remove(0)
}

fn view<'a>(held: &'a Flows, model: &Model, now: i64) -> DetailView<'a> {
    let selection = Selection {
        query: "",
        alone: true,
        clock: at(now),
    };
    let clocks = Clocks {
        // Only the app's own clock ends a key's time, so the model's may be
        // any earlier.
        now: 0,
        app: now,
        instant: Instant::now(),
        zone: Zone::Utc,
    };
    details_at(held, selection, model, &modules(), clocks).unwrap()
}

fn facts<'a>(view: &'a DetailView<'_>) -> Vec<(&'a str, &'a str)> {
    view.sections
        .iter()
        .filter_map(|section| match section {
            Section::Facts(facts) => Some(facts),
            _ => None,
        })
        .flatten()
        .inspect(|fact| assert_eq!(fact.spoken, format!("{}: {}", fact.label, fact.value)))
        // A line that names a Fonso says which one, for the avatar before it.
        .inspect(|fact| {
            // "Juniper", or "Juniper, its owner".
            let name = fact.value.split(", ").next().unwrap();
            let named = ["Juniper", "Iris"].contains(&name);
            assert_eq!(fact.agent.is_some(), named, "{}", fact.spoken);
        })
        .map(|fact| (&*fact.label, fact.value.as_str()))
        .collect()
}

fn fact<'a>(view: &'a DetailView<'_>, label: &str) -> Option<&'a str> {
    facts(view)
        .into_iter()
        .find(|(at, _)| *at == label)
        .map(|(_, value)| value)
}

/// What is said of one recorded first install that has no flow stored.
fn first(state: &str, line: &str, version: u64, key: Option<&str>) -> Said {
    let mut facts = vec![
        ("State", state.to_owned()),
        ("Reaches", "Juniper".into()),
        ("Schedule", "Every minute".into()),
        ("Owner", "Juniper".into()),
        ("Requested", format!("Version {version}")),
    ];
    facts.extend(key.map(|key| ("Key needed", key.to_owned())));
    Said {
        title: PURPOSE,
        purpose: None,
        chip: None,
        status: format!("{line} · Reaches Juniper"),
        update: None,
        facts,
    }
}

/// What is said of one recorded update beside the version 1 that runs.
fn update(fact: &str, line: &str, key: Option<&str>) -> Said {
    let mut facts = vec![
        ("State", "Running".to_owned()),
        ("Update", fact.into()),
        ("Came from", "Installed by Agent Coordination".into()),
        ("Reaches", "Juniper".into()),
        ("Runs", "Every minute".into()),
        ("Owner", "Juniper".into()),
        ("Version", "1".into()),
        ("Last run", "No completed runs".into()),
    ];
    facts.extend(key.map(|key| ("Key needed", key.to_owned())));
    Said {
        title: "Catalog fixture",
        purpose: Some(PURPOSE),
        chip: Some("Installed by Agent Coordination"),
        status: "Running · Reaches Juniper · No completed runs".into(),
        update: Some(line.to_owned()),
        facts,
    }
}

struct Said {
    title: &'static str,
    purpose: Option<&'static str>,
    chip: Option<&'static str>,
    status: String,
    update: Option<String>,
    facts: Vec<(&'static str, String)>,
}

impl Said {
    fn spoken(&self) -> String {
        [
            Some(self.title),
            self.chip,
            self.purpose,
            Some(self.status.as_str()),
            self.update.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(". ")
    }

    /// Checks the list row and the details of the one flow in `held`.
    fn check(&self, held: &Flows, model: &Model, now: i64, tone: Tone, case: &str) {
        let card = only_card(held, model, now);
        assert_eq!(card.title, self.title, "{case}");
        assert!(!card.small_title, "{case}");
        assert_eq!(card.purpose.as_deref(), self.purpose, "{case}");
        assert_eq!(card.status, self.status, "{case}");
        assert_eq!(card.update, self.update, "{case}");
        assert_eq!(card.tone, tone, "{case}");
        assert_eq!(
            card.chip.as_ref().map(|chip| chip.label.as_str()),
            self.chip,
            "{case}"
        );
        assert_eq!(card.spoken(), self.spoken(), "{case}");

        let view = view(held, model, now);
        assert_eq!(view.title, self.title, "{case}");
        assert_eq!(view.purpose, self.purpose, "{case}");
        let said = facts(&view);
        let expected: Vec<_> = self
            .facts
            .iter()
            .map(|(label, value)| (*label, value.as_str()))
            .collect();
        assert_eq!(said, expected, "{case}");
    }
}

/// Every recorded overview, as a read brings it and as a change the watch
/// gives notice of, before a key's deadline and exactly at it.
#[test]
fn every_recorded_attempt_reads_the_same_in_list_and_details() {
    let model = model();
    let waiting = |version: u64, key: Option<&str>| {
        first(
            "Waiting for key access",
            "Waiting for key access",
            version,
            key,
        )
    };
    let update_waits = |key: Option<&str>| {
        update(
            "Version 2 is waiting for key access.",
            "Update waiting for key access",
            key,
        )
    };
    let refused = |fact: &str| {
        update(
            &format!("Update {}", lower(fact)),
            "Update not installed",
            None,
        )
    };
    let openai = Some("OpenAI");
    type Case<'a> = (
        &'a str,
        &'a str,
        Tone,
        &'a dyn Fn(Option<&str>) -> Said,
        Option<&'a str>,
    );
    let cases: [Case<'_>; 13] = [
        (
            KEY_WAIT,
            "first-waiting",
            Tone::Muted,
            &|key| waiting(1, key),
            None,
        ),
        (
            KEY_WAIT,
            "first-ended",
            Tone::Warning,
            &|key| first(ENDED, "Not installed", 1, key),
            None,
        ),
        (
            KEY_WAIT,
            "first-deadline",
            Tone::Warning,
            &|key| first(RAN_OUT, "Not installed", 1, key),
            None,
        ),
        (
            KEY_WAIT,
            "update-waiting",
            Tone::Running,
            &update_waits,
            None,
        ),
        (
            KEY_WAIT,
            "update-ended",
            Tone::Running,
            &|_| refused(ENDED),
            None,
        ),
        (
            KEY_WAIT,
            "update-deadline",
            Tone::Running,
            &|_| refused(RAN_OUT),
            None,
        ),
        (
            CONNECT,
            "first-waiting",
            Tone::Muted,
            &|key| waiting(1, key),
            openai,
        ),
        (
            CONNECT,
            "two-connections-one-granted",
            Tone::Muted,
            &|key| waiting(1, key),
            Some("OpenAI · openai-second"),
        ),
        (
            CONNECT,
            "replacement-attempt",
            Tone::Muted,
            &|key| waiting(2, key),
            openai,
        ),
        (
            CONNECT,
            "bound-unavailable",
            Tone::Muted,
            &|key| waiting(1, key),
            None,
        ),
        (
            CONNECT,
            "update-waiting",
            Tone::Running,
            &update_waits,
            openai,
        ),
        (
            CONNECT,
            "granted-mid-wait",
            Tone::Running,
            &update_waits,
            None,
        ),
        (
            CONNECT,
            "deadline",
            Tone::Running,
            &|_| refused(RAN_OUT),
            None,
        ),
    ];
    for (dir, name, tone, said, key) in cases {
        let reply = reply(&format!("{dir}overview-{name}.json"));
        for (how, held) in [("read", read(&reply)), ("watch", noticed(&reply))] {
            let case = format!("{dir}{name}, {how}");
            let before = DEADLINE - 1;
            said(key).check(&held, &model, before, tone, &case);
            // At the deadline the key alone goes: the wait, the version that
            // runs and everything else read as they did.
            said(None).check(&held, &model, DEADLINE, tone, &case);
            let deadline = |now| view(&held, &model, now).key_deadline;
            assert_eq!(deadline(before), key.map(|_| DEADLINE), "{case}");
            assert_eq!(deadline(DEADLINE), None, "{case}");
        }
    }
}

/// "Not installed. …" as it reads after "Update".
fn lower(words: &str) -> String {
    words.replacen("Not", "not", 1)
}

/// The recorded stored copy whose version was revoked. Nothing says why it
/// has none, so nothing is said of a key, a refusal or a request to approve,
/// and it stays a flow like any other.
#[test]
fn a_stored_copy_with_no_version_needs_attention_and_keeps_its_details_and_controls() {
    let model = model();
    let reply = reply(&format!("{KEY_WAIT}overview-revoked-legacy-module.json"));
    let id = "revoked-legacy_0c427ec7aab89ed4";
    for mut held in [read(&reply), noticed(&reply)] {
        let card = only_card(&held, &model, 0);
        assert_eq!(card.title, id, "a stored flow keeps its own title");
        assert_eq!(
            card.status,
            "Needs attention · Reaches Iris · No completed runs"
        );
        assert_eq!((card.tone, card.update), (Tone::Warning, None));
        assert_eq!(
            card.chip.map(|chip| chip.label).as_deref(),
            Some("Installed by Memory")
        );
        let shown = view(&held, &model, 0);
        assert_eq!(fact(&shown, "State"), Some("Needs attention"));
        assert_eq!(fact(&shown, "Version"), None);
        assert!(
            shown
                .sections
                .iter()
                .any(|section| matches!(section, Section::Notice(Notice::Reading))),
            "its details are read"
        );
        assert!(held.begin_details(id));
        assert!(
            view(&held, &model, 0)
                .sections
                .iter()
                .any(|section| matches!(section, Section::Kept(_)))
        );
    }
    // Its version's own check gives way to its persona having it off.
    let mut off = reply.clone();
    off["flows"][0]["persona"] = json!({
        "package": "p", "id": "alfonso", "source_kind": "module", "off": true
    });
    let off = read(&off);
    let flow = off.lists[&None].as_ref().unwrap().flows[0].clone();
    assert_eq!(display_state(&flow, &model), "Turned off for Iris");
}

/// The four recorded reads in full: the overview's facts stay as they are
/// whatever the details say, and each past install says only its own reason.
#[test]
fn the_recorded_details_add_the_history_and_change_nothing_the_overview_says() {
    let model = model();
    let cases = [
        (
            KEY_WAIT,
            "update-waiting",
            "Version 2 is waiting for key access.",
            vec!["Version 1 · approved · asked by Juniper · decided 1 Jan 00:00"],
        ),
        (
            CONNECT,
            "update-waiting",
            "Version 2 is waiting for key access.",
            vec!["Version 1 · approved · asked by Juniper · decided 1 Jan 00:00"],
        ),
        (
            KEY_WAIT,
            "update-ended",
            "Update not installed. Access to a required key ended or was refused.",
            vec![
                "Version 2 · not installed · asked by Juniper · decided 1 Jan 00:00",
                "Version 1 · approved · asked by Juniper · decided 1 Jan 00:00",
            ],
        ),
        (
            KEY_WAIT,
            "update-deadline",
            "Update not installed. The time to get key access ran out.",
            vec![
                "Version 2 · not installed · asked by Juniper · decided 1 Jan 00:02",
                "Version 1 · approved · asked by Juniper · decided 1 Jan 00:00",
            ],
        ),
    ];
    for (dir, name, words, installs) in cases {
        let mut held = read(&reply(&format!("{dir}overview-{name}.json")));
        let full = reply(&format!("{dir}details-{name}.json"));
        held.apply_details(FLOW.into(), flows::details(&full));
        let view = view(&held, &model, 0);
        assert_eq!(fact(&view, "Update"), Some(words), "{dir}{name}");
        assert_eq!(fact(&view, "State"), Some("Running"), "{dir}{name}");
        assert_eq!(fact(&view, "Version"), Some("1"), "{dir}{name}");
        assert_eq!(fact(&view, "Last run"), None, "the runs say it");
        let rows = view
            .sections
            .iter()
            .find_map(|section| match section {
                Section::Installs { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        assert_eq!(*rows, installs, "{dir}{name}");
        assert!(
            view.sections
                .iter()
                .any(|section| matches!(section, Section::Uninstall(_))),
            "{dir}{name}"
        );
    }
    // A version declined for any other reason keeps its words.
    let mut full = reply(&format!("{KEY_WAIT}details-update-ended.json"));
    full["installs"][0]["reason"] = json!("declined_by_person");
    let mut held = read(&reply(&format!("{KEY_WAIT}overview-update-ended.json")));
    held.apply_details(FLOW.into(), flows::details(&full));
    let view = view(&held, &model, 0);
    assert!(view.sections.iter().any(|section| {
        matches!(section, Section::Installs { rows, .. }
            if rows[0] == "Version 2 · declined · asked by Juniper · decided 1 Jan 00:00")
    }));
}

/// The details of an update list a key to add from the overview alone.
#[test]
fn a_late_read_in_full_offers_no_key_and_takes_none_away() {
    let model = model();
    let full = reply(&format!("{CONNECT}details-update-waiting.json"));
    let mut held = read(&reply(&format!("{CONNECT}overview-granted-mid-wait.json")));
    held.apply_details(FLOW.into(), flows::details(&full));
    assert_eq!(fact(&view(&held, &model, 0), "Key needed"), None);
    let mut held = read(&reply(&format!("{CONNECT}overview-update-waiting.json")));
    let mut without = full;
    without["update_pending"] = Value::Null;
    held.apply_details(FLOW.into(), flows::details(&without));
    assert_eq!(fact(&view(&held, &model, 0), "Key needed"), Some("OpenAI"));
}

#[test]
fn updates_the_person_or_the_vault_must_answer_name_the_waiting_version() {
    let model = model();
    for (name, words) in [
        ("open", "Version 4 is waiting for approval."),
        ("vault-failed", "Version 5 needs a key from the vault."),
    ] {
        let mut reply = reply(&format!(
            "flows-phone-v1/overview-catalog-update-{name}.json"
        ));
        for (state, status) in [
            ("enabled", "Running · Reaches Juniper · No completed runs"),
            ("disabled", "Paused · Reaches Juniper · No completed runs"),
        ] {
            reply["flows"][0]["state"] = json!(state);
            let held = read(&reply);
            let card = only_card(&held, &model, 0);
            assert_eq!(card.update.as_deref(), Some(words), "{name}");
            assert_eq!(card.status, status, "{name}");
            assert_eq!(
                card.spoken(),
                format!(
                    "Catalog v3. Installed by Agent Coordination. {PURPOSE}. {status}. {words}"
                ),
                "{name}"
            );
            let view = view(&held, &model, 0);
            assert_eq!(fact(&view, "Update"), Some(words), "{name}");
            assert_eq!(fact(&view, "Version"), Some("3"), "{name}");
            assert_eq!(fact(&view, "Key needed"), None, "{name}");
        }
    }
}

/// The list's state filters, tone, hold, last run and controls follow the
/// version that runs, whatever its update does.
#[test]
fn an_update_leaves_what_is_said_of_the_running_version_alone() {
    let model = model();
    let filters = |held: &mut Flows| {
        STATE_FILTERS.map(|(filter, _)| {
            held.filter = filter;
            let shown = cards(held, &model, 0).len();
            held.filter = StateFilter::All;
            shown
        })
    };
    type Change = (&'static str, fn(&mut Value));
    let changes: [Change; 4] = [
        ("running", |_| {}),
        ("paused", |row| {
            row["state"] = json!("disabled");
            row["disabled"] = json!({"by": "operator"});
        }),
        ("held", |row| {
            row["install_hold"] = json!({"reason": "catalog_status_stale"});
        }),
        ("failed", |row| {
            row["last_run"] = json!({"at_ms": 1, "outcome": "failed"});
        }),
    ];
    let quiet = {
        let mut reply = reply(&format!("{CONNECT}overview-update-waiting.json"));
        let row = reply["flows"][0].as_object_mut().unwrap();
        row.remove("update_pending").unwrap();
        reply
    };
    let mut waiting = Vec::new();
    for file in ["update-waiting", "update-ended", "update-deadline"] {
        waiting.push(reply(&format!("{KEY_WAIT}overview-{file}.json")));
    }
    let mut unclear = quiet.clone();
    unclear["flows"][0]["update_pending"] = json!("soon");
    waiting.push(unclear);
    for (case, change) in changes {
        let said = |reply: &Value| {
            let mut reply = reply.clone();
            change(&mut reply["flows"][0]);
            let mut held = read(&reply);
            let card = only_card(&held, &model, 0);
            let flow = held.lists[&None].as_ref().unwrap().flows[0].clone();
            let mut rest = facts(&view(&held, &model, 0))
                .into_iter()
                .filter(|(label, _)| *label != "Update")
                .map(|(label, value)| format!("{label}: {value}"))
                .collect::<Vec<_>>();
            rest.extend([card.status, format!("{:?}", card.tone)]);
            rest.extend(card.hold.clone());
            let updates = card.update.is_some();
            (rest, filters(&mut held), uninstallable(&flow), updates)
        };
        let (rest, shown, removable, updates) = said(&quiet);
        assert!(!updates && removable, "{case}");
        for reply in &waiting {
            assert_eq!(
                said(reply),
                (rest.clone(), shown, removable, true),
                "{case}"
            );
        }
    }
}

/// The recorded waiting first install with one change, and what its row and
/// details then offer.
fn changed(name: &str, change: impl FnOnce(&mut Value)) -> Flows {
    let mut reply = reply(name);
    change(&mut reply["flows"][0]);
    read(&reply)
}

fn first_waiting(change: impl FnOnce(&mut Value)) -> Flows {
    changed(&format!("{CONNECT}overview-first-waiting.json"), change)
}

/// Whether the details wait for a full read, and offer any control.
fn offered(held: &Flows, model: &Model) -> (bool, bool) {
    let view = view(held, model, 0);
    let any = |of: fn(&Section<'_>) -> bool| view.sections.iter().any(of);
    (
        any(|section| matches!(section, Section::Notice(Notice::Reading))),
        any(|section| {
            matches!(
                section,
                Section::Toggle(_)
                    | Section::Uninstall(_)
                    | Section::PersonaSwitch(_)
                    | Section::ActionFailed(_)
            )
        }),
    )
}

#[test]
fn only_a_stored_flow_has_details_to_read_and_controls() {
    let model = model();
    let unkept = |row: &mut Value| {
        row.as_object_mut().unwrap().remove("managed_by").unwrap();
    };
    let marked = first_waiting(unkept);
    let unmarked = first_waiting(|row| {
        unkept(row);
        row.as_object_mut().unwrap().remove("projected").unwrap();
    });
    let malformed = first_waiting(|row| {
        unkept(row);
        row["projected"] = json!("yes");
    });
    for (case, mut held, stored, state) in [
        ("marked", marked, false, "Waiting for key access"),
        ("unmarked", unmarked, true, "Waiting for key access"),
        ("malformed", malformed, false, "Needs attention"),
    ] {
        assert_eq!(held.details_due(FLOW), stored, "{case}");
        // What an earlier copy left behind is no part of an attempt alone.
        held.failed = Some((FLOW.into(), "It said no.".into()));
        held.details
            .insert(FLOW.into(), Err("This flow is gone.".into()));
        let flow = held.lists[&None].as_ref().unwrap().flows[0].clone();
        assert_eq!(uninstallable(&flow), stored, "{case}");
        assert_eq!(offered(&held, &model).1, stored, "{case}");
        held.details.clear();
        assert_eq!(offered(&held, &model).0, stored, "{case}");
        let view = view(&held, &model, 0);
        assert_eq!(fact(&view, "State"), Some(state), "{case}");
        assert_eq!(
            fact(&view, "Key needed"),
            (case == "marked").then_some("OpenAI"),
            "{case}"
        );
        // Nothing is installed to say who did, or to have run.
        let card = only_card(&held, &model, 0);
        assert_eq!(card.chip.is_some(), stored, "{case}");
        assert_eq!(card.status.contains("No completed runs"), stored, "{case}");
        assert_eq!(fact(&view, "Came from").is_some(), stored, "{case}");
        assert_eq!(fact(&view, "Last run").is_some(), stored, "{case}");
        let named = named_agents(&held, &flow);
        assert_eq!(named, [JUNIPER], "{case}");
    }
    // A plain first approval asks for nothing but its answer.
    for stored in [false, true] {
        let approval = changed(&format!("{KEY_WAIT}overview-first-waiting.json"), |row| {
            unkept(row);
            row["projected"] = json!(!stored);
            row["waiting_on"] = Value::Null;
        });
        let card = only_card(&approval, &model, 0);
        assert!(
            card.status
                .starts_with("Waiting for approval · Reaches Juniper")
        );
        assert_eq!(card.tone, Tone::Approval);
        assert_eq!(offered(&approval, &model), (stored, stored));
    }
}

/// Agent Coordination's switch for a persona's flow stands on a stored copy
/// alone.
#[test]
fn an_attempt_alone_offers_no_persona_switch() {
    let model = model();
    let list = |held: &mut Flows| {
        let vector: Value = serde_json::from_str(fixture!("persona-flows-v1/list.json")).unwrap();
        let mut list =
            crate::wire::persona_flows::list_reply(&serde_json::to_vec(&vector["reply"]).unwrap())
                .unwrap();
        list.agent_id = JUNIPER.into();
        let row = list
            .flows
            .iter()
            .find(|row| switchable(row))
            .unwrap()
            .clone();
        let persona = list.persona.as_ref().unwrap().id.clone();
        held.persona_scope(
            JUNIPER,
            ListScope {
                binding: Some(1),
                configuration: None,
            },
        );
        let read = held.begin_persona(JUNIPER).unwrap();
        held.apply_persona(JUNIPER.into(), read, Ok(list));
        (row.package, persona)
    };
    let (package, persona) = list(&mut Flows::default());
    for stored in [false, true] {
        let mut held = first_waiting(|row| {
            row["projected"] = json!(!stored);
            row["persona"] = json!({
                "package": package, "id": persona, "source_kind": "module", "off": true
            });
        });
        list(&mut held);
        let flow = &held.lists[&None].as_ref().unwrap().flows[0];
        assert_eq!(persona_switch(&held, flow, &model).is_some(), stored);
        // Its wait is what its row says, not that it is off.
        assert_eq!(display_state(flow, &model), "Waiting for key access");
        for (filter, shown) in [
            (StateFilter::All, 1),
            (StateFilter::Running, 0),
            (StateFilter::Paused, 0),
        ] {
            held.filter = filter;
            let shown_now = list_of(
                &held,
                &Sources::here(&held),
                Listed {
                    scope: &None,
                    group: None,
                    query: "",
                    filter,
                },
                &model,
                &modules(),
                at(0),
            )
            .unwrap()
            .items
            .iter()
            .any(|item| matches!(item, ListItem::Group(_)));
            assert_eq!(usize::from(shown_now), shown, "{filter:?}");
        }
    }
}

#[test]
fn an_attempt_without_a_readable_version_names_none() {
    let model = model();
    let held = first_waiting(|row| row["version"] = Value::Null);
    let shown = view(&held, &model, 0);
    assert_eq!(
        facts(&shown),
        [
            ("State", "Waiting for key access"),
            ("Reaches", "Juniper"),
            ("Schedule", "Every minute"),
            ("Owner", "Juniper"),
        ]
    );
    let held = changed(&format!("{CONNECT}overview-update-waiting.json"), |row| {
        row["update_pending"]
            .as_object_mut()
            .unwrap()
            .remove("version")
            .unwrap();
    });
    let card = only_card(&held, &model, 0);
    assert_eq!(card.update.as_deref(), Some("Needs attention"));
    assert!(
        card.spoken()
            .ends_with("No completed runs. Needs attention")
    );
    let shown = view(&held, &model, 0);
    assert_eq!(fact(&shown, "Update"), Some("Needs attention"));
    assert_eq!(fact(&shown, "Version"), Some("1"), "the one that runs");
    assert_eq!(fact(&shown, "Key needed"), None);
}

#[test]
fn an_unclear_attempt_needs_attention_and_asks_for_no_key() {
    let model = model();
    let first = first_waiting(|row| row["install_decline_reason"] = json!("keys_ended"));
    let item = reply(&format!("{CONNECT}overview-update-waiting.json"))["flows"][0]
        ["update_pending"]["connect_needed"]
        .clone();
    let vault = changed(
        "flows-phone-v1/overview-catalog-update-vault-failed.json",
        |row| {
            row["update_pending"]["waiting_on"] = json!("keys");
            row["update_pending"]["connect_needed"] = item.clone();
        },
    );
    let card_only = changed("flows-phone-v1/overview-catalog-update-open.json", |row| {
        row["update_pending"]["connect_needed"] = item.clone();
    });
    for (case, held, label) in [
        ("first", first, "State"),
        ("vault", vault, "Update"),
        ("card", card_only, "Update"),
    ] {
        let view = view(&held, &model, 0);
        assert_eq!(fact(&view, label), Some("Needs attention"), "{case}");
        assert_eq!(fact(&view, "Key needed"), None, "{case}");
        assert_eq!(view.key_deadline, None, "{case}");
        let card = only_card(&held, &model, 0);
        if label == "State" {
            assert_eq!(card.status, "Needs attention · Reaches Juniper");
            assert_eq!(card.tone, Tone::Warning);
        } else {
            assert_eq!(card.update.as_deref(), Some("Needs attention"), "{case}");
            assert_eq!(card.tone, Tone::Running, "{case}");
        }
    }
}

/// A flow listed twice still waits, but asks for no key in either row.
#[test]
fn a_flow_listed_twice_keeps_its_wait_and_asks_for_no_key() {
    let model = model();
    let mut reply = reply(&format!("{CONNECT}overview-first-waiting.json"));
    let row = reply["flows"][0].clone();
    reply["flows"].as_array_mut().unwrap().push(row);
    let held = read(&reply);
    for card in cards(&held, &model, 0) {
        assert_eq!(card.status, "Waiting for key access · Reaches Juniper");
    }
    let view = view(&held, &model, 0);
    assert_eq!(fact(&view, "State"), Some("Waiting for key access"));
    assert_eq!(fact(&view, "Key needed"), None);
}

#[test]
fn a_projected_first_install_is_called_by_its_name_its_purpose_or_what_it_is() {
    let model = model();
    let said = |title: Value, purpose: Value| {
        let held = first_waiting(|row| {
            row["title"] = title.clone();
            row["purpose"] = purpose.clone();
        });
        let card = only_card(&held, &model, 0);
        let view = view(&held, &model, 0);
        assert_eq!(view.title, card.title, "{title} {purpose}");
        assert_eq!(view.purpose, card.purpose.as_deref(), "{title} {purpose}");
        assert!(!card.small_title && !view.small_title);
        let start = match &card.purpose {
            Some(purpose) => format!("{}. {purpose}. ", card.title),
            None => format!("{}. ", card.title),
        };
        assert_eq!(
            card.spoken(),
            format!("{start}Waiting for key access · Reaches Juniper")
        );
        // The list finds it by what it is called.
        let found = list(&held, &model, &modules(), &card.title.to_uppercase(), at(0)).unwrap();
        assert!(matches!(found.items.last(), Some(ListItem::Flow(_))));
        (card.title, card.purpose)
    };
    let id = || json!(FLOW);
    for fallback in [
        Value::Null,
        json!(""),
        json!("  "),
        id(),
        json!(format!(" {FLOW} ")),
    ] {
        assert_eq!(
            said(fallback.clone(), json!(PURPOSE)),
            (PURPOSE.into(), None),
            "{fallback}"
        );
        for purpose in [Value::Null, json!(""), json!(" \n")] {
            assert_eq!(
                said(fallback.clone(), purpose),
                ("Automation".into(), None),
                "{fallback}"
            );
        }
    }
    assert_eq!(
        said(json!("Weekly digest"), json!(PURPOSE)),
        ("Weekly digest".into(), Some(PURPOSE.into()))
    );
    assert_eq!(
        said(json!("Weekly digest"), Value::Null),
        ("Weekly digest".into(), None)
    );
    // Every other row keeps the title it had, an id among them.
    let stored = first_waiting(|row| row["projected"] = json!(false));
    let card = only_card(&stored, &model, 0);
    assert_eq!(
        (card.title.as_str(), card.purpose.as_deref()),
        (FLOW, Some(PURPOSE))
    );
    let serving = changed(&format!("{CONNECT}overview-update-waiting.json"), |row| {
        row["title"] = id();
    });
    let card = only_card(&serving, &model, 0);
    assert_eq!(
        (card.title.as_str(), card.purpose.as_deref()),
        (FLOW, Some(PURPOSE))
    );
}

#[test]
fn a_needed_key_is_named_by_its_provider_and_by_its_own_name_when_that_says_more() {
    let held = first_waiting(|_| {});
    let asked = held.keys_needed(&None, FLOW, 0).remove(0);
    let named = |provider: &str, name: Option<&str>, described: Option<&str>| {
        let mut asked = asked.clone();
        asked.key.provider = provider.into();
        asked.key.name = name.map(str::to_owned);
        let fact = key_fact(asked.clone(), described);
        assert_eq!(fact.label, "Key needed");
        assert_eq!(fact.spoken, format!("Key needed: {}", fact.value));
        assert_eq!(fact.key, Some(asked));
        fact.value
    };
    for (provider, name, described, words) in [
        ("openai", Some("openai"), None, "OpenAI"),
        ("openai", None, None, "OpenAI"),
        ("openai", Some("  "), None, "OpenAI"),
        ("openai", Some("OpenAI"), None, "OpenAI"),
        (
            "openai",
            Some("openai-second"),
            None,
            "OpenAI · openai-second",
        ),
        ("acme-cloud", Some("acme-cloud"), None, "Acme Cloud"),
        ("acme-cloud", Some("work"), Some("ACME"), "ACME · work"),
        ("acme-cloud", Some("ACME"), Some("ACME"), "ACME"),
        ("acme-cloud", None, Some("  "), "Acme Cloud"),
    ] {
        assert_eq!(
            named(provider, name, described),
            words,
            "{provider} {name:?}"
        );
    }
}

/// A row that stands for an attempt alone is read as the overview has it
/// now, whichever copy its id named before.
#[test]
fn an_attempt_and_a_stored_flow_under_one_id_never_share_what_is_shown() {
    let model = model();
    let attempt = flows::overview(&reply(&format!("{CONNECT}overview-first-waiting.json")));
    let stored = flows::overview(&reply(&format!("{KEY_WAIT}overview-update-ended.json")));
    let full = reply(&format!("{KEY_WAIT}details-update-ended.json"));
    let mut held = Flows::default();
    held.apply_list(None, stored.clone());
    pick(&mut held, FLOW.into());
    held.apply_details(FLOW.into(), flows::details(&full));
    held.armed = Some((FLOW.into(), Instant::now()));
    let whole = |held: &Flows| {
        view(held, &model, 0)
            .sections
            .iter()
            .any(|section| matches!(section, Section::Installs { .. }))
    };
    assert!(whole(&held));

    held.apply_list(None, attempt);
    let shown = view(&held, &model, 0);
    assert_eq!(shown.title, PURPOSE);
    assert_eq!(shown.sections.len(), 1, "the overview's facts and no more");
    assert_eq!(fact(&shown, "Key needed"), Some("OpenAI"));

    held.apply_list(None, stored);
    assert!(!whole(&held), "the earlier copy's history");
    assert_eq!(offered(&held, &model), (true, true));
    let flow = &held.lists[&None].as_ref().unwrap().flows[0];
    assert!(!armed(&held, flow, Instant::now()));
}
