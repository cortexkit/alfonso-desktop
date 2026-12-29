//! The mixed list of several computers, and the details of a flow that runs
//! on another one.

use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::clock::Zone;
use crate::wire::SnapshotEvent;
use crate::wire::flows::{Changed, GroupKey, Standing, StateFilter, There, Toggle, Trouble};

const REEF: &str = "reef-fingerprint";
const NOON: i64 = 1_777_593_600_000;

fn at() -> NameClock {
    NameClock {
        now: NOON,
        zone: Zone::Utc,
    }
}

/// A row as basal lists it.
fn row(id: &str, title: &str, more: Value) -> Value {
    let mut row = json!({
        "flow_id": id, "title": title, "state": "enabled", "version": 1, "owner": "abel",
        "allowed_actions": ["pause", "uninstall"],
    });
    let more = more.as_object().unwrap().clone();
    row.as_object_mut().unwrap().extend(more);
    row
}

fn read(rows: Vec<Value>) -> (Overview, Vec<String>) {
    crate::wire::flows::overview(&json!({ "flows": rows })).unwrap()
}

fn here(rows: Vec<Value>) -> Flows {
    let mut held = Flows::default();
    held.apply_list(None, Ok(read(rows)));
    held
}

fn reef(rows: Vec<Value>) -> There {
    let mut there = There::new(1);
    there.over_link(Some(7), NOON);
    there.take(&None, SnapshotEvent::Read(Ok(read(rows))), None, NOON);
    there
}

fn both<'a>(here: &'a Flows, there: &'a There) -> Sources<'a> {
    let mut sources = Sources::here(here);
    sources.named = true;
    sources.list[0].name = "Mini";
    sources.list.push(Source {
        computer: Some(REEF),
        name: "Reef",
        held: &there.flows,
        standing: there.standing(&here.scope),
    });
    sources
}

fn shown(place: &Flows, sources: &Sources<'_>) -> List {
    let (model, modules) = (Model::sample(0), ModuleNames::default());
    list_over(place, sources, &model, &modules, "", at()).unwrap_or_else(|_| panic!("a list"))
}

/// Each item as "key: words".
fn lines(list: &List) -> Vec<String> {
    let words = |item: &ListItem| match item {
        ListItem::Flow(card) => format!("{} | {}", card.title, card.place.as_deref().unwrap()),
        ListItem::Group(group) => {
            format!("{} {} | {:?}", group.title, group.count, group.place)
        }
        ListItem::Behind { words, .. } => words.clone(),
        ListItem::Note(words) => words.clone(),
        ListItem::Empty(_) => "empty".into(),
        _ => "other".into(),
    };
    list.items
        .iter()
        .map(|item| format!("{}: {}", item.key(), words(item)))
        .collect()
}

#[test]
fn two_computers_with_the_same_ids_are_one_list_of_rows_told_apart() {
    let place = here(vec![
        row("a", "Digest", json!({})),
        row("c", "Tidy", json!({})),
    ]);
    let there = reef(vec![
        row("a", "Digest", json!({})),
        row("b", "Watch", json!({})),
    ]);
    let list = shown(&place, &both(&place, &there));
    assert_eq!(list.count, 4);
    assert_eq!(
        lines(&list),
        [
            "flow-a: Digest | on Mini",
            "flow 16:reef-fingerprint-a: Digest | on Reef",
            "flow 16:reef-fingerprint-b: Watch | on Reef",
            "flow-c: Tidy | on Mini",
        ]
    );
}

/// Copies of one package are one group over all computers. It names a
/// computer only while all of them run there.
#[test]
fn a_group_goes_over_the_computers_and_names_one_only_for_all_its_copies() {
    let copy = |id| row(id, "", json!({"template": "remind"}));
    let mut place = here(vec![copy("a")]);
    let alone = reef(vec![row("z", "Other", json!({}))]);
    let list = shown(&place, &both(&place, &alone));
    assert_eq!(
        lines(&list)[0],
        "group-remind: remind 1 reminder | Some(\"on Mini\")"
    );

    let mixed = reef(vec![copy("a")]);
    place.opened.insert(GroupKey("remind".into()));
    let list = shown(&place, &both(&place, &mixed));
    assert_eq!(
        lines(&list),
        [
            "group-remind: remind 2 reminders | None",
            "flow-a: a | on Mini",
            "flow 16:reef-fingerprint-a: a | on Reef",
        ]
    );
}

#[test]
fn a_pick_on_one_computer_is_never_the_same_id_on_another() {
    let mut place = here(vec![row("a", "Here", json!({}))]);
    let there = reef(vec![row("a", "There", json!({}))]);
    let model = Model::sample(0);
    let selection = Selection {
        query: "",
        alone: false,
        clock: at(),
    };
    for (computer, title) in [(Some(REEF), "There"), (None, "Here")] {
        pick_on(&mut place, computer, "a".into());
        let sources = both(&place, &there);
        let (source, flow) = picked_over(&place, &sources, &model, selection).unwrap();
        assert_eq!((source.computer, flow.title.as_str()), (computer, title));
        let list = shown(&place, &sources);
        let picked: Vec<_> = (list.items.iter())
            .filter_map(|item| match item {
                ListItem::Flow(card) if card.picked => Some(card.computer.as_deref()),
                _ => None,
            })
            .collect();
        assert_eq!(picked, [computer]);
    }
    // A pick on a computer that is no longer paired names no flow here.
    pick_on(&mut place, Some("gone"), "a".into());
    assert!(picked_over(&place, &both(&place, &there), &model, selection).is_none());
}

/// Four things keep a computer's flows out, or keep them from being today's.
/// Each has its own words, and none of them reads as having no flows.
#[test]
fn a_computer_that_gave_nothing_says_why_and_never_that_there_is_nothing() {
    let place = here(vec![]);
    let said = |there: &There| lines(&shown(&place, &both(&place, there)));
    let line = |words: &str| vec![format!("behind {REEF}: {words}")];

    let mut there = There::new(1);
    assert_eq!(said(&there), line("Reading the automations on Reef…"));
    there.unreached(&None);
    assert_eq!(
        said(&there),
        line("Reef didn’t answer. Its automations aren’t in this list.")
    );
    for (trouble, words) in [
        (
            Trouble::NotShared,
            "Reef doesn’t share its automations with this computer.",
        ),
        (
            Trouble::TooOld,
            "Update CortexKit on Reef to see its automations here.",
        ),
        (
            Trouble::AppTooOld,
            "This Alfonso is too old to connect to Reef. Update Alfonso.",
        ),
    ] {
        let mut there = reef(vec![row("a", "Gone with the access", json!({}))]);
        there.take(
            &None,
            SnapshotEvent::Read(Err("no".into())),
            Some(trouble),
            NOON,
        );
        assert_eq!(said(&there), line(words));
    }
    let mut there = reef(vec![row("a", "Digest", json!({}))]);
    there.over_link(None, NOON + 1);
    let kept = said(&there);
    assert_eq!(kept.len(), 2, "its rows stay: {kept:?}");
    assert_eq!(
        kept[1],
        line("Reef didn’t answer. Its automations are from 00:00.")[0]
    );
    assert_eq!(said(&reef(vec![])), ["note: empty"], "read, and none");
}

#[test]
fn another_days_time_names_the_day() {
    let standing = Standing::NoAnswer {
        since: Some(NOON - 86_400_000),
    };
    assert_eq!(
        standing_line("Reef", standing, at()).unwrap(),
        "Reef didn’t answer. Its automations are from 30 Apr 00:00."
    );
}

/// Nobody waits for a slow computer, and this one's own failure keeps no
/// other's flows away.
#[test]
fn each_computers_flows_show_without_the_others() {
    let mut place = Flows::default();
    let there = reef(vec![row("a", "Digest", json!({}))]);
    let first = lines(&shown(&place, &both(&place, &there)));
    assert_eq!(first[1], "behind here: Reading the automations on Mini…");
    place.apply_list(None, Err("Automations didn’t answer in time.".into()));
    let failed = lines(&shown(&place, &both(&place, &there)));
    assert_eq!(
        failed,
        [
            "flow 16:reef-fingerprint-a: Digest | on Reef",
            "behind here: Automations didn’t answer in time.",
        ]
    );
}

#[test]
fn search_and_filter_go_over_every_computer() {
    let mut place = here(vec![row("a", "Digest", json!({}))]);
    let there = reef(vec![row("b", "Digest there", json!({"state": "disabled"}))]);
    let (model, modules) = (Model::sample(0), ModuleNames::default());
    let sources = both(&place, &there);
    let found = list_over(&place, &sources, &model, &modules, "there", at());
    assert_eq!(lines(&found.ok().unwrap()).len(), 1);
    place.filter = StateFilter::Paused;
    let paused = lines(&shown(&place, &both(&place, &there)));
    assert_eq!(
        paused,
        ["flow 16:reef-fingerprint-b: Digest there | on Reef"]
    );
}

/// A long computer name is cut in the row and whole to a screen reader.
#[test]
fn a_long_computer_name_is_cut_and_the_title_never() {
    let place = here(vec![]);
    let title = "A long title that says what the flow does every single morning";
    let there = reef(vec![row("a", title, json!({}))]);
    let name = "The very old laptop in the kitchen of the summer house";
    let mut sources = both(&place, &there);
    sources.list[1].name = name;
    let list = shown(&place, &sources);
    let ListItem::Flow(card) = &list.items[0] else {
        panic!("a row");
    };
    assert_eq!(card.title, title);
    assert!(card.quiet().ends_with(" · on The very old laptop in the…"));
    assert!(card.spoken().contains(name));
}

fn details_of<'a>(place: &'a Flows, there: &'a There, model: &Model) -> DetailView<'a> {
    let selection = Selection {
        query: "",
        alone: false,
        clock: at(),
    };
    let clocks = Clocks {
        now: NOON,
        app: NOON,
        instant: Instant::now(),
        zone: Zone::Utc,
    };
    let modules = ModuleNames::default();
    details_over(
        place,
        &both(place, there),
        selection,
        model,
        &modules,
        clocks,
    )
    .unwrap_or_else(|_| panic!("the picked flow"))
}

#[test]
fn the_details_name_the_computer_and_switch_the_buttons_off_while_it_is_away() {
    let model = Model::sample(0);
    let mut place = here(vec![row("a", "Here", json!({}))]);
    let mut there = reef(vec![row(
        "a",
        "There",
        json!({"install_hold": {"reason": "catalog_status_stale"}}),
    )]);
    pick_on(&mut place, Some(REEF), "a".into());
    let buttons = |view: &DetailView<'_>| {
        let mut enabled = Vec::new();
        for section in &view.sections {
            match section {
                Section::Toggle(control) => enabled.push(control.enabled),
                Section::Uninstall(control) => {
                    assert!(control.hint.contains("on Reef"), "{}", control.hint);
                    enabled.push(control.enabled);
                }
                _ => {}
            }
        }
        enabled
    };
    let behind = |view: &DetailView<'_>| {
        view.sections.iter().find_map(|section| match section {
            Section::Behind(words) => Some(words.clone()),
            _ => None,
        })
    };
    let view = details_of(&place, &there, &model);
    assert_eq!(
        (view.on.as_deref(), &*view.title),
        (Some("On Reef"), "There")
    );
    assert_eq!(buttons(&view), [true, true]);
    assert_eq!(behind(&view), None);
    let held = view.sections.iter().any(|section| {
        matches!(section, Section::Facts(facts)
            if facts.iter().any(|fact| fact.value.starts_with("Waiting for Reef to confirm")))
    });
    assert!(held, "the hold names the computer it waits on");

    there.over_link(None, NOON);
    let view = details_of(&place, &there, &model);
    assert_eq!(buttons(&view), [false, false]);
    assert_eq!(
        behind(&view).unwrap(),
        "Reef didn’t answer. Its automations are from 00:00."
    );
}

/// A flow there that waits for a key says where to add it, and offers no way
/// to add it here.
#[test]
fn a_flow_that_waits_for_a_key_there_says_where_to_add_it() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/flows-phone-v1-key-wait/overview-first-waiting.json"
    ))
    .unwrap();
    let rows = recorded["response"]["result"]["flows"]
        .as_array()
        .unwrap()
        .clone();
    let model = Model::sample(0);
    let mut place = here(vec![]);
    let there = reef(rows);
    let waits = there.flows.lists[&None].as_ref().unwrap();
    let waiting: Vec<_> = (waits.flows.iter())
        .filter(|flow| flow.first_attempt() == Some(FirstAttempt::WaitingForKeys))
        .map(|flow| flow.id.clone())
        .collect();
    assert!(!waiting.is_empty(), "the recording has one");
    for id in waiting {
        pick_on(&mut place, Some(REEF), id);
        let view = details_of(&place, &there, &model);
        assert_eq!(view.key_deadline, None);
        let mut said = None;
        for section in &view.sections {
            match section {
                Section::Facts(facts) => assert!(facts.iter().all(|fact| fact.key.is_none())),
                Section::DoThere(words) => said = Some(words.as_str()),
                _ => {}
            }
        }
        assert_eq!(said, Some("Do this on Reef or on your phone."));
    }
}

#[test]
fn how_a_change_there_went_is_said_with_the_computers_name() {
    let pause = Act::Toggle(Toggle::Pause);
    let refused = |code: &str, busy| Changed::Refused {
        code: code.into(),
        busy,
    };
    for (act, changed, words) in [
        (
            pause,
            Changed::NotSent(Trouble::NoAnswer),
            "Couldn’t reach Reef. Nothing was sent.",
        ),
        (
            pause,
            Changed::NotSent(Trouble::NotShared),
            "Reef doesn’t share its automations with this computer. Nothing was sent.",
        ),
        (
            pause,
            refused("wrong_state", false),
            "Reef refused to pause the automation.",
        ),
        (
            Act::Uninstall,
            refused("store_busy", true),
            "A service on Reef is starting or busy. Try again in a moment.",
        ),
        (
            Act::Uninstall,
            refused("not_found", false),
            "This automation is gone.",
        ),
        (
            Act::Uninstall,
            Changed::Unanswered,
            "Reef didn’t answer. The automation is still installed.",
        ),
    ] {
        assert_eq!(changed_words("Reef", act, &changed), words);
    }
}
