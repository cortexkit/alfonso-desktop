//! The Flows tab in a window, the way a person goes through it: every overlap
//! of a copy's states shown in the one section it belongs to, a copy's
//! disclosure opened by pointer and another by key each on its own, Tab into
//! the list and Return on its rows, Escape back to the details, the window
//! resized to each of the test sizes with the list inside its panel and
//! legible, and the Flows place's own choices left as they were by everything
//! the tab does but Open in Flows.

use std::collections::BTreeSet;

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::panes::persona_config::copies::Home;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::flows::{drawn, entries, flows_window};
use super::*;
use crate::dialog::persona_config::flow_scenes::{self, BOARD_COPY, DOCS_COPY};
use crate::dialog::persona_config::flows::{
    self as tab, Group, Part, ROWS, Section, copy_key, facts_key, group_count_key, open_key,
    press_key, section_key,
};
use crate::screen_tests::{rect_of, settle};
use crate::shown::Shown;

const CRON: &str = include_str!("../../../../fixtures/flows-phone-v1/overview-own-cron.json");

/// A copy for the overlap tests: Basal's pinned `overview-own-cron` row
/// (a custom schedule the Alfonso made, enabled), owned by `agent`, with
/// the id `id` and the fields `change` rewrites.
fn overlap(agent: &str, id: &str, change: impl FnOnce(&mut Value)) -> Value {
    let sample: Value = serde_json::from_str(CRON).expect("the pinned overview");
    let mut row = sample.get("result").unwrap_or(&sample)["flows"][0].clone();
    row["flow_id"] = json!(id);
    row["owner"] = json!(agent);
    change(&mut row);
    row
}

/// Paused by its owner.
fn paused_by_owner(row: &mut Value) {
    row["state"] = json!("disabled");
    row["disabled"] = json!({"by": "owner", "reason": "Paused by agent"});
}

/// Held by Prefrontal, as Basal's pinned `overview-held` row is.
fn held(row: &mut Value) {
    row["install_hold"] =
        json!({"reason": "catalog_status_stale", "since_ms": 1_777_593_540_000_i64});
}

/// Expired long before any clock a window reads.
fn expired(row: &mut Value) {
    row["expires_at_ms"] = json!(1);
}

/// The section a copy at `home` is listed under.
fn section_of(home: Home) -> Section {
    match home {
        Home::Active => Section::Active,
        Home::Paused => Section::Paused,
        Home::Approval => Section::Approval,
        Home::OnHold => Section::OnHold,
        Home::Off => Section::Off,
        Home::Attention => Section::Attention,
        Home::History => Section::History,
    }
}

/// Where the list has the copy `id` now: the section above it and its
/// home, none while it isn't listed.
fn listed(rt: &Runtime<App>, id: &str) -> Option<(Section, Home)> {
    let mut section = None;
    for entry in entries(rt) {
        match entry.part {
            Part::Heading(heading) => section = Some(heading.section),
            Part::Copy(copy) if copy.id == id => return Some((section?, copy.home)),
            _ => {}
        }
    }
    None
}

/// One overlap: the copy's id, the home it must find, and the fields
/// rewritten on the pinned row to make it.
type Overlap = (&'static str, Home, fn(&mut Value));

/// A copy whose states overlap is listed once, in the one section the
/// first state that applies gives it, in this order: expired, then paused
/// by its owner, then waiting for approval, then held, then on. A failed
/// last run leaves an enabled copy active, and a state this app doesn't
/// know, Basal's reconciling and another's disabling each need attention.
/// Active's count counts exactly the copies under it.
#[test]
fn every_overlap_of_states_shows_a_copy_once_in_its_own_section() {
    let (mut rt, agent) = flows_window(0);
    let cases: [Overlap; 9] = [
        ("overlap-failed-run", Home::Active, |row| {
            row["last_run"] = json!({"at_ms": 1_777_593_600_002_i64, "outcome": "failed"});
        }),
        ("overlap-held", Home::OnHold, held),
        ("overlap-held-and-paused", Home::Paused, |row| {
            held(row);
            paused_by_owner(row);
        }),
        ("overlap-held-awaiting-approval", Home::Approval, |row| {
            held(row);
            row["state"] = json!("pending_approval");
        }),
        ("overlap-expired-and-paused", Home::Attention, |row| {
            expired(row);
            paused_by_owner(row);
        }),
        ("overlap-expired-and-held", Home::Attention, |row| {
            expired(row);
            held(row);
        }),
        ("overlap-reconcile", Home::Attention, |row| {
            row["state"] = json!("needs_reconcile");
        }),
        ("overlap-unknown-state", Home::Attention, |row| {
            row["state"] = json!("rehearsing");
        }),
        ("overlap-operator", Home::Attention, |row| {
            row["state"] = json!("disabled");
            row["disabled"] = json!({"by": "operator", "reason": null});
        }),
    ];
    let mut flows = flow_scenes::copies_flows(&agent, 0);
    flows.extend(
        cases
            .iter()
            .map(|(id, _, change)| overlap(&agent, id, change)),
    );
    let (overview, _) =
        alfonso_core::wire::flows::overview(&flow_scenes::overview_reply(flows)["result"])
            .expect("the composite overview reads");
    let scope = Some(agent.clone());
    rt.update(move |s, _| {
        Shown::apply(&mut s.data.flows, |held| {
            held.lists.insert(scope, Ok(overview));
            true
        });
    });
    settle(&mut rt, 3);
    for (id, home, _) in &cases {
        assert_eq!(
            listed(&rt, id),
            Some((section_of(*home), *home)),
            "{id} is listed once, under its own section"
        );
        let rows = entries(&rt)
            .iter()
            .filter(|entry| entry.key == copy_key(id))
            .count();
        assert_eq!(rows, 1, "{id} has one row");
    }
    let entries = entries(&rt);
    let active_rows = entries
        .iter()
        .filter(|entry| matches!(&entry.part, Part::Copy(copy) if copy.home == Home::Active))
        .count();
    let heading = entries
        .iter()
        .find_map(|entry| match &entry.part {
            Part::Heading(heading) if heading.section == Section::Active => Some(heading.clone()),
            _ => None,
        })
        .expect("Active's heading");
    assert_eq!(heading.count, Some(active_rows.to_string()));
}

#[test]
fn reminder_history_opens_by_key_and_keeps_the_cancellation_reason() {
    let (mut rt, agent) = flows_window(0);
    let mut flows = flow_scenes::copies_flows(&agent, 0);
    let mut reminder = flows
        .iter()
        .find(|row| row["template"] == "remind-at")
        .unwrap()
        .clone();
    let id = "early-result";
    reminder["flow_id"] = json!(id);
    reminder["state"] = json!("disabled");
    reminder["disabled"] = json!({"by":"owner", "reason":"The test finished early."});
    expired(&mut reminder);
    flows.push(reminder);
    let (overview, unreadable) =
        alfonso_core::wire::flows::overview(&flow_scenes::overview_reply(flows)["result"]).unwrap();
    assert!(unreadable.is_empty());
    let heading = section_key(Section::History);
    let control = press_key(&heading);
    rt.update(|s, _| {
        Shown::apply(&mut s.data.flows, |held| {
            held.lists.insert(Some(agent), Ok(overview));
            true
        });
    });
    settle(&mut rt, 3);
    assert!(entries(&rt).iter().any(|entry| matches!(&entry.part, Part::Heading(h) if h.section == Section::History && h.title == "History" && h.count.as_deref() == Some("1") && !h.open)));
    assert_eq!(listed(&rt, id), None);
    rt.update(|_, tx| tx.scroll_into_view_in(list_key(Tab::Flows), heading));
    wait_for(&mut rt, "the History heading", |rt| {
        drawn(rt, &control).is_some()
    });
    rt.update(|_, tx| tx.focus(&control, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
    wait_for(&mut rt, "the cancelled reminder", |rt| {
        listed(rt, id) == Some((Section::History, Home::History))
    });
    let item = press_key(&copy_key(id));
    rt.update(|_, tx| tx.scroll_into_view_in(list_key(Tab::Flows), copy_key(id)));
    wait_for(&mut rt, "the cancellation label", |rt| {
        drawn(rt, &item).is_some_and(|node| {
            node.label
                .as_deref()
                .is_some_and(|label| label.contains("Cancelled") && !label.contains("Expired"))
        })
    });
    rt.update(|_, tx| tx.focus(&item, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
    wait_for(&mut rt, "the cancellation reason", |rt| {
        text(rt, "The test finished early.")
    });
}

/// A copy's disclosure opens by pointer, another's by Return from the
/// keyboard, and each opens and closes on its own; Tab from the tab strip
/// goes into the list, to the control that last held the keyboard there.
#[test]
fn pointer_and_keyboard_open_disclosures_each_on_its_own() {
    let (mut rt, _) = flows_window(0);
    let board = press_key(&copy_key(BOARD_COPY));
    let docs = press_key(&copy_key(DOCS_COPY));
    let open = |rt: &Runtime<App>, id: &str| entries(rt).iter().any(|e| e.key == facts_key(id));
    press(&mut rt, &board);
    wait_for(&mut rt, "the board copy open", |rt| open(rt, BOARD_COPY));
    assert_eq!(drawn(&rt, &board).unwrap().expanded, Some(true));
    assert!(
        !drawn(&rt, &board).unwrap().focus_visible,
        "no ring for the pointer"
    );
    assert!(!open(&rt, DOCS_COPY));

    let to = docs.clone();
    rt.update(move |_, tx| tx.focus(&to, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
    wait_for(&mut rt, "the docs copy open", |rt| open(rt, DOCS_COPY));
    assert!(open(&rt, BOARD_COPY), "the pointer's stays open");
    assert!(
        drawn(&rt, &docs).unwrap().focus_visible,
        "the keyboard's ring"
    );
    rt.key(KeyEvent::from(Key::Enter));
    wait_for(&mut rt, "the docs copy closed", |rt| !open(rt, DOCS_COPY));
    assert!(open(&rt, BOARD_COPY), "closing one leaves the other");

    // From the strip, Tab goes back to the row that held the keyboard.
    let strip = tab_key(Tab::Flows);
    rt.update(move |_, tx| tx.focus(&strip, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Tab));
    wait_for(&mut rt, "the keyboard back on the docs copy", |rt| {
        drawn(rt, &docs).is_some_and(|e| e.focused)
    });
    press(&mut rt, &board);
    wait_for(&mut rt, "the board copy closed", |rt| !open(rt, BOARD_COPY));
}

/// Escape on the Flows tab leaves by the page's existing way out: the page
/// closes over the details, nothing is sent, and a new opening shows its
/// copies closed again.
#[test]
fn escape_closes_the_page_back_to_the_details_and_sends_nothing() {
    let (mut rt, _) = flows_window(0);
    rt.update(|s, tx| tab::turn_copy(s, BOARD_COPY, tx));
    settle(&mut rt, 2);
    let board = press_key(&copy_key(BOARD_COPY));
    let to = board.clone();
    rt.update(move |_, tx| tx.focus(&to, true));
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    rt.key(KeyEvent::from(Key::Escape));
    wait_for(&mut rt, "the details again", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
    assert!(
        crate::gate::take_attempted().is_empty(),
        "Escape asks the gate nothing"
    );
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut rt, crate::dialog::details::MADE_OF);
    wait_for(&mut rt, "the page again", page_open);
    show_tab(&mut rt, Tab::Flows);
    wait_for(&mut rt, "the board copy's row", |rt| {
        drawn(rt, &board).is_some()
    });
    assert_eq!(
        drawn(&rt, &board).unwrap().expanded,
        Some(false),
        "a new opening starts closed"
    );
}

/// The window sizes tested, and the wide sample's window.
const SIZES: [(f32, f32); 4] = [(980., 640.), (1280., 800.), (1440., 1000.), (1728., 1080.)];

/// The smallest type the tab sets words in: its chips' 11.5 pt.
const SMALLEST: f32 = 11.5;

/// What breaks the list's containment or legibility as drawn now: an item
/// or its words reaching past the panel's sides, words smaller than the
/// tab's smallest type, or a control a person can press drawn too small to
/// aim at. Also gives how many of the list's elements were looked at, and
/// how many of them hold words, so a check of nothing can't pass.
fn uncontained(rt: &Runtime<App>, at: (f32, f32)) -> (Vec<String>, usize, usize) {
    let [x, _, w, _] = rect_of(rt, &list_key(Tab::Flows)).expect("the Flows panel");
    let elements = rt.elements();
    let rows = elements
        .iter()
        .position(|e| !e.exiting && e.key.as_deref() == Some(ROWS))
        .expect("the list's rows");
    let in_list = |mut at: usize| loop {
        match elements[at].parent {
            Some(up) if up == rows => return true,
            Some(up) => at = up,
            None => return false,
        }
    };
    let (mut broken, mut looked, mut worded) = (Vec::new(), 0, 0);
    for (index, e) in elements.iter().enumerate() {
        if e.exiting || e.rect[2] <= 0. || e.rect[3] <= 0. || !in_list(index) {
            continue;
        }
        looked += 1;
        let what = e
            .key
            .clone()
            .or(e.text.clone())
            .unwrap_or_else(|| e.path.clone());
        let [ex, _, ew, _] = e.rect;
        if ex < x - 0.5 || ex + ew > x + w + 0.5 {
            broken.push(format!(
                "{at:?}: {what} at {ex}..{} is outside {x}..{}",
                ex + ew,
                x + w
            ));
        }
        if let (Some(words), Some(style)) = (&e.text, &e.text_style)
            && !words.trim().is_empty()
        {
            worded += 1;
            if style.size < SMALLEST - 0.01 {
                broken.push(format!("{at:?}: {words:?} is set at {} pt", style.size));
            }
        }
        if e.focusable && !e.disabled && (e.rect[2] < 12. || e.rect[3] < 12.) {
            broken.push(format!("{at:?}: the control {what} is {:?}", e.rect));
        }
    }
    (broken, looked, worded)
}

/// Adds what [`uncontained`] finds now to `broken`, after making sure it
/// looked at a list's worth of elements and words.
fn check_contained(rt: &Runtime<App>, at: (f32, f32), broken: &mut Vec<String>) {
    let (found, looked, worded) = uncontained(rt, at);
    assert!(
        looked >= 20 && worded >= 10,
        "{at:?}: only {looked} elements and {worded} words were checked"
    );
    broken.extend(found);
}

/// Resized to each of these sizes, the list stays inside its panel and legible,
/// a copy's open disclosure with its switch and its link included; what is open
/// and the control holding the keyboard stay as they were, and the arrows still
/// move on from it.
#[test]
fn resizing_keeps_the_list_inside_its_panel_legible_and_where_it_was() {
    let (mut rt, id) = flows_window(0);
    rt.update(move |s, _| s.data.decide_for_test(&id));
    rt.update(|s, tx| tab::turn_copy(s, BOARD_COPY, tx));
    rt.update(|s, tx| tab::turn_group(s, Group::Automatic, tx));
    settle(&mut rt, 3);
    let heading = press_key(&section_key(Section::Active));
    let to = heading.clone();
    rt.update(move |_, tx| tx.focus(&to, true));
    settle(&mut rt, 2);
    let mut broken = Vec::new();
    for size in SIZES {
        rt.set_viewport(size, 1.);
        settle(&mut rt, 4);
        assert!(
            drawn(&rt, &heading).is_some_and(|e| e.focused),
            "{size:?}: the keyboard stays on Active's heading"
        );
        assert!(
            entries(&rt).iter().any(|e| e.key == facts_key(BOARD_COPY)),
            "{size:?}: the disclosure stays open"
        );
        check_contained(&rt, size, &mut broken);
        // The disclosure's switch and link, brought into sight.
        let facts = facts_key(BOARD_COPY);
        rt.update(move |_, tx| tx.scroll_into_view_in(list_key(Tab::Flows), facts));
        settle(&mut rt, 3);
        let panel = rect_of(&rt, &list_key(Tab::Flows)).unwrap();
        let switch = tab::switch_key(&alfonso_core::panes::persona_config::copies::Host::Copy(
            BOARD_COPY.into(),
        ));
        for key in [switch, open_key(BOARD_COPY)] {
            let [kx, ky, kw, kh] =
                rect_of(&rt, &key).unwrap_or_else(|| panic!("{size:?}: {key} is drawn"));
            let [px, py, pw, ph] = panel;
            assert!(
                kx >= px - 0.5
                    && kx + kw <= px + pw + 0.5
                    && ky >= py - 0.5
                    && ky + kh <= py + ph + 0.5,
                "{size:?}: {key} at {:?} lies outside the panel {panel:?}",
                [kx, ky, kw, kh]
            );
        }
        check_contained(&rt, size, &mut broken);
        let to = heading.clone();
        rt.update(move |_, tx| tx.focus(&to, true));
        settle(&mut rt, 2);
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
    rt.key(KeyEvent::from(Key::Down));
    settle(&mut rt, 3);
    assert!(
        element(&rt, |e| e.focused && e.focus_visible)
            .and_then(|e| e.key)
            .is_some_and(|key| key != heading),
        "the arrows move on from the heading"
    );
}

/// What the Flows place shows and has picked: its scope, tab, filter, the
/// flow and template picked, and its removed flows.
type Place = (
    Option<String>,
    alfonso_core::wire::flows::Tab,
    alfonso_core::wire::flows::StateFilter,
    Option<String>,
    Option<String>,
    bool,
    BTreeSet<Option<String>>,
);

fn place(s: &App) -> Place {
    let held = &s.data.flows;
    (
        held.scope.clone(),
        held.tab,
        held.filter,
        held.picked.clone(),
        held.picked_template.clone(),
        held.show_removed,
        held.removed.keys().cloned().collect(),
    )
}

/// The Flows place on its Templates tab with a filter, its removed flows
/// shown and a flow and a template picked: opening and closing sections,
/// groups and disclosures, a count's jump, scrolling, the keyboard and
/// another tab on the page leave all of it as it was. Only Open in Flows,
/// the one press here that goes to the place, changes it, to show the
/// copy picked there.
#[test]
fn the_tab_leaves_the_flows_places_filter_templates_removed_and_pick_alone() {
    let (mut rt, id) = flows_window(20);
    let agent = id.clone();
    rt.update(move |s, _| {
        s.data.decide_for_test(&agent);
        let held = Shown::quiet(&mut s.data.flows);
        held.tab = alfonso_core::wire::flows::Tab::Templates;
        held.filter = alfonso_core::wire::flows::StateFilter::Paused;
        held.show_removed = true;
        held.picked = Some("phone-own-cron-3".into());
        held.picked_template = Some("remind-at".into());
    });
    settle(&mut rt, 2);
    let before = place(&rt.state);
    rt.update(|s, tx| tab::turn_section(s, Section::Active, tx));
    rt.update(|s, tx| tab::turn_section(s, Section::Active, tx));
    rt.update(|s, tx| tab::turn_copy(s, DOCS_COPY, tx));
    settle(&mut rt, 3);
    let total = group_count_key(Group::Automatic);
    let group = tab::group_key(Group::Automatic);
    rt.update(move |_, tx| tx.scroll_into_view_in(list_key(Tab::Flows), group));
    wait_for(&mut rt, "the group's total", |rt| {
        drawn(rt, &total).is_some()
    });
    let to = total.clone();
    rt.update(move |_, tx| tx.focus(&to, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    let [x, y, w, h] = rect_of(&rt, &list_key(Tab::Flows)).unwrap();
    rt.wheel(x + w / 2., y + h / 2., -h);
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Down));
    show_tab(&mut rt, Tab::Skills);
    show_tab(&mut rt, Tab::Flows);
    settle(&mut rt, 3);
    assert!(place(&rt.state) == before, "the Flows place is as it was");

    let opening = opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .opening
        .clone();
    rt.update(|s, tx| tab::turn_copy(s, BOARD_COPY, tx));
    settle(&mut rt, 2);
    assert!(
        place(&rt.state) == before,
        "a disclosure changes nothing there"
    );
    rt.update(move |s, tx| tab::open_in_flows(s, &opening, BOARD_COPY, tx));
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none(), "the page closed");
    assert_eq!(
        place(&rt.state).3.as_deref(),
        Some(BOARD_COPY),
        "Open in Flows picks the copy"
    );
}
