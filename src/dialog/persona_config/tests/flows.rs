//! The Flows tab in a window, on Prefrontal's pinned v1.8
//! `default_head_configuration` and the copies the scenes hold for it
//! ([`flow_scenes`]): its sections in order, Active and Available open with
//! their groups closed, a count that brings its first copy into view, a
//! list Rune builds only near sight, what stays open, scrolled and focused
//! across tabs, the hire form's preview, and what a screen reader hears.

use alfonso_core::panes::persona_config::copies::Home;
use alfonso_core::panes::persona_config::{Mode, Tab};
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Hint, HintKind};
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::tests::default_reply;
use crate::dialog::persona_config::flow_scenes::{self, BOARD_COPY, DOCS_COPY};
use crate::dialog::persona_config::flows::{
    self as tab, Entry, Group, Part, Section, copy_key, facts_key, group_count_key, group_key,
    press_key, section_key,
};
use crate::screen_tests::rect_of;
use crate::shown::Shown;

/// The details of the sample Alfonso, open, with Prefrontal answering the
/// configuration read with `default_head_configuration`; then the page on
/// its Flows tab, holding the copies with `extra` more custom schedules
/// before them.
pub(super) fn flows_window(extra: usize) -> (Runtime<App>, String) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op != Op::CoreAgentConfiguration {
                return default_reply(&seen, op, params);
            }
            seen.borrow_mut().push((op, params));
            Ok(flow_scenes::configuration_reply().to_string().into_bytes())
        }));
    });
    show(&mut rt, &id);
    wait_for(&mut rt, "what it is made of", |rt| {
        crate::dialog::details::tests::made_of_shown(rt)
    });
    crate::dialog::details::tests::turn_to(
        &mut rt,
        alfonso_core::panes::details_dialog::window::Part::Tools,
    );
    wait_for(&mut rt, "the page's read", |rt| {
        page_open(rt)
            && opened(&rt.state, crate::state::FIRST).is_some_and(|page| page.draft.is_some())
    });
    show_tab(&mut rt, Tab::Flows);
    let agent = id.clone();
    rt.update(move |s, _| flow_scenes::hold_reads(s, &agent, extra));
    wait_for(&mut rt, "the board copy's row", |rt| {
        rect_of(rt, &press_key(&copy_key(BOARD_COPY))).is_some() || extra > 0
    });
    (rt, id)
}

/// Changes the recorded answer without bypassing the configuration owner's
/// read. The wrapped recorder still counts all of the dialog's calls.
pub(super) fn reread(s: &mut App, agent: &str, reply: Value) {
    let revision = reply["result"]["revision"].as_u64();
    let bytes = serde_json::to_vec(&reply).unwrap();
    let mut record = s.data.agent_dialogs.calls.take().expect("recorded calls");
    s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
        let answer = record(op, params);
        if op == Op::CoreAgentConfiguration {
            Ok(bytes.clone())
        } else {
            answer
        }
    }));
    source::hinted(
        &mut s.data,
        &Hint {
            agent: agent.into(),
            kind: HintKind::Resync,
            revision,
        },
    );
}

/// The tab's list as the first window's page has it now.
pub(super) fn entries(rt: &Runtime<App>) -> Vec<Entry> {
    tab::entries(&rt.state, opened(&rt.state, crate::state::FIRST).unwrap())
}

fn sections(entries: &[Entry]) -> Vec<Section> {
    entries
        .iter()
        .filter_map(|entry| match &entry.part {
            Part::Heading(heading) => Some(heading.section),
            _ => None,
        })
        .collect()
}

/// The element keyed `key`, as drawn now.
pub(super) fn drawn(rt: &Runtime<App>, key: &str) -> Option<rune::ElementInfo> {
    element(rt, |e| e.key.as_deref() == Some(key))
}

/// The Flows panel's viewport: its top and its height.
fn viewport(rt: &Runtime<App>) -> (f32, f32) {
    let [_, y, _, h] = rect_of(rt, &list_key(Tab::Flows)).expect("the Flows panel");
    (y, h)
}

/// Whether the element keyed `key` stands wholly inside the panel.
fn in_sight(rt: &Runtime<App>, key: &str) -> bool {
    let (top, height) = viewport(rt);
    rect_of(rt, key).is_some_and(|[_, y, _, h]| y >= top - 0.5 && y + h <= top + height + 0.5)
}

const ORDER: [Section; 11] = [
    Section::Active,
    Section::Paused,
    Section::Approval,
    Section::OnHold,
    Section::Off,
    Section::Attention,
    Section::History,
    Section::Ready,
    Section::Available,
    Section::OtherChoices,
    Section::Unavailable,
];

/// The sections show in their set order, each drawn below the one before; a
/// section with nothing in it is left out, except Active and Available.
#[test]
fn the_sections_keep_their_order_and_empty_ones_are_hidden() {
    let (rt, _) = flows_window(0);
    let shown = sections(&entries(&rt));
    let mut expected: Vec<Section> = ORDER.to_vec();
    expected.retain(|section| shown.contains(section));
    assert_eq!(shown, expected, "in the approved order");
    for always in [Section::Active, Section::Available] {
        assert!(shown.contains(&always), "{always:?} always shows");
    }
    for empty in [Section::Approval, Section::OnHold, Section::Ready] {
        assert!(
            !shown.contains(&empty),
            "{empty:?} has nothing and is hidden"
        );
    }
    assert!(
        shown.contains(&Section::Paused),
        "the owner's pause has its section"
    );
    assert!(
        shown.contains(&Section::OtherChoices),
        "phone-template is another choice"
    );
    assert!(
        shown.contains(&Section::Unavailable),
        "eight kinds can't be served"
    );
    let tops: Vec<f32> = shown
        .iter()
        .filter_map(|section| rect_of(&rt, &press_key(&section_key(*section))).map(|at| at[1]))
        .collect();
    assert!(tops.len() >= 2, "headings drawn: {tops:?}");
    assert!(
        tops.is_sorted(),
        "each heading below the one before: {tops:?}"
    );
}

/// Active's copies and Available show as the tab opens; Automatic starts
/// closed, its heading counting its active copies, and opens and closes on
/// its own, by pointer and by key.
#[test]
fn active_and_available_show_and_a_closed_group_counts_its_active_copies() {
    let (mut rt, _) = flows_window(0);
    for id in [BOARD_COPY, DOCS_COPY] {
        assert!(
            drawn(&rt, &press_key(&copy_key(id))).is_some(),
            "{id} shows under Active"
        );
    }
    let automatic = press_key(&group_key(Group::Automatic));
    assert_eq!(drawn(&rt, &automatic).unwrap().expanded, Some(false));
    // Both copies the persona keeps are of Automatic's kinds; whichever of
    // them is active now, on the window's clock, is counted.
    let counted = entries(&rt)
        .into_iter()
        .find_map(|entry| match entry.part {
            Part::Group(head) if head.group == Group::Automatic => head.active,
            _ => None,
        })
        .expect("Automatic counts its active copies");
    assert!(counted.words.ends_with(" active"), "{}", counted.words);
    let total = drawn(&rt, &group_count_key(Group::Automatic)).expect("the group's total");
    assert_eq!(total.label, Some(format!("Automatic, {}", counted.words)));
    let board = Item::flow("board-tidy");
    assert!(
        drawn(&rt, &control_key(&board, "check")).is_none(),
        "the group's kinds wait until it opens"
    );
    press_row(&mut rt, &automatic);
    wait_for(&mut rt, "the group's kinds", |rt| {
        drawn(rt, &control_key(&board, "check")).is_some()
    });
    assert_eq!(drawn(&rt, &automatic).unwrap().expanded, Some(true));
    assert!(
        drawn(&rt, &group_count_key(Group::Automatic)).is_none(),
        "an open group's kinds count their own copies"
    );
    let kind_count = drawn(&rt, &control_key(&board, "active")).expect("the kind's count");
    assert_eq!(kind_count.label.as_deref(), Some("board-tidy, 1 active"));
    // From the keyboard: Space on the group's heading closes it again.
    rt.update(|_, tx| crate::ui::focus(tx, automatic.clone()));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    wait_for(&mut rt, "the group closed", |rt| {
        drawn(rt, &control_key(&board, "check")).is_none()
    });
    let rows = entries(&rt);
    assert!(rows.iter().any(|entry| matches!(&entry.part,
        Part::Group(head) if head.group == Group::Automatic && !head.open)));
    assert!(rows.iter().any(|entry| matches!(&entry.part,
        Part::Heading(heading) if heading.section == Section::Active && heading.open)));
    // The extra Off rows can put Active outside the mounted rows when
    // Automatic scrolls into view. Check its control back at the top.
    rt.key(KeyEvent::from(Key::Home));
    wait_for(&mut rt, "the Active heading back in view", |rt| {
        in_sight(rt, &press_key(&section_key(Section::Active)))
    });
    assert!(
        drawn(&rt, &press_key(&section_key(Section::Active)))
            .is_some_and(|heading| heading.expanded == Some(true)),
        "closing a group leaves Active open"
    );
}

/// Kinds in two groups open and close each apart from the other. The
/// pinned `after_catalog_install` read has one automatic and one on demand.
#[test]
fn automatic_and_on_demand_open_independently() {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/agent-configuration-v1.8/samples.json"
    ))
    .unwrap();
    let (mut rt, id) = flows_window(0);
    rt.update(move |s, _| reread(s, &id, samples["after_catalog_install"]["reply"].clone()));
    let (automatic, on_demand) = (
        press_key(&group_key(Group::Automatic)),
        press_key(&group_key(Group::OnDemand)),
    );
    wait_for(&mut rt, "the newer read's groups", |rt| {
        drawn(rt, &on_demand).is_some()
    });
    let hello = control_key(&Item::flow("@example/hello-flow"), "check");
    let fixture = control_key(&Item::flow("phone-template"), "check");
    assert!(drawn(&rt, &hello).is_none() && drawn(&rt, &fixture).is_none());
    press_row(&mut rt, &on_demand);
    wait_for(&mut rt, "On demand's kind", |rt| {
        drawn(rt, &fixture).is_some()
    });
    assert!(drawn(&rt, &hello).is_none(), "Automatic stays closed");
    press_row(&mut rt, &automatic);
    wait_for(&mut rt, "Automatic's kind", |rt| {
        drawn(rt, &hello).is_some()
    });
    press_row(&mut rt, &on_demand);
    wait_for(&mut rt, "On demand closed", |rt| {
        drawn(rt, &fixture).is_none()
    });
    assert!(drawn(&rt, &hello).is_some(), "Automatic stays open");
}

/// A press on a closed group's total brings its first active copy into
/// view though Rune hadn't built it, opening Active if it was closed, and
/// gives that copy the keyboard; the group stays closed, and the copy's
/// open disclosure keeps its words.
#[test]
fn a_count_brings_an_unbuilt_copy_into_view_without_turning_its_group() {
    let (mut rt, _) = flows_window(40);
    // The docs copy's disclosure open, and Active closed.
    rt.update(|s, tx| tab::turn_copy(s, DOCS_COPY, tx));
    rt.update(|s, tx| tab::turn_section(s, Section::Active, tx));
    settle(&mut rt, 3);
    let total = group_count_key(Group::Automatic);
    wait_for(&mut rt, "the group's total", |rt| {
        drawn(rt, &total).is_some()
    });
    rt.update(|_, tx| crate::ui::focus(tx, total.clone()));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
    let board = press_key(&copy_key(BOARD_COPY));
    wait_for(&mut rt, "the board copy in sight", |rt| {
        in_sight(rt, &board)
    });
    let entries = entries(&rt);
    assert!(
        entries.iter().any(|entry| matches!(
            &entry.part,
            Part::Heading(heading) if heading.section == Section::Active && heading.open
        )),
        "Active opened for it"
    );
    assert!(
        entries.iter().any(|entry| matches!(
            &entry.part,
            Part::Group(head) if head.group == Group::Automatic && !head.open
        )),
        "the group stays closed"
    );
    let focused = element(&rt, |e| e.focused).and_then(|e| e.key);
    assert_eq!(
        focused.as_deref(),
        Some(board.as_str()),
        "the keyboard goes with the view"
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.key == facts_key(DOCS_COPY)),
        "the docs copy's disclosure is still open"
    );
}

/// With ten times the copies, every disclosure open, Rune builds only the
/// items near sight: none lies further from the panel's viewport than the
/// overscan Rune keeps on each side, and the same again for how far that
/// window may trail the viewport before Rune moves it, at the top and
/// after a scroll down.
#[test]
fn ten_times_the_rows_build_only_near_sight() {
    let (mut rt, _) = flows_window(60);
    let ids: Vec<String> = entries(&rt)
        .iter()
        .filter_map(|entry| match &entry.part {
            Part::Copy(copy) => Some(copy.id.clone()),
            _ => None,
        })
        .collect();
    assert!(ids.len() > 60, "{} copies", ids.len());
    for id in &ids {
        let id = id.clone();
        rt.update(move |s, tx| tab::turn_copy(s, &id, tx));
    }
    settle(&mut rt, 6);
    let keys: Vec<String> = entries(&rt).into_iter().map(|entry| entry.key).collect();
    let check = |rt: &Runtime<App>| {
        let (top, height) = viewport(rt);
        let reach = 2. * tab::OVERSCAN * height + 1.;
        let built: Vec<(String, [f32; 4])> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.key.as_ref().is_some_and(|key| keys.contains(key)))
            .map(|e| (e.key.unwrap(), e.rect))
            .collect();
        assert!(!built.is_empty(), "items are built");
        assert!(
            built.len() < keys.len() / 2,
            "{} of {} built",
            built.len(),
            keys.len()
        );
        for (key, [_, y, _, h]) in built {
            assert!(
                y + h >= top - reach && y <= top + height + reach,
                "{key} at {y}..{} is beyond the overscan of {top}..{}",
                y + h,
                top + height
            );
        }
    };
    check(&rt);
    let [x, y, w, h] = rect_of(&rt, &list_key(Tab::Flows)).unwrap();
    for _ in 0..6 {
        rt.wheel(x + w / 2., y + h / 2., -h);
        settle(&mut rt, 2);
    }
    settle(&mut rt, 4);
    check(&rt);
}

/// The arrows move among the rows' controls, Home and End to the first and
/// the last, bringing an unbuilt row into view; the keyboard's ring shows,
/// a pointer's doesn't.
#[test]
fn the_arrows_reach_an_unbuilt_row_and_only_the_keyboard_shows_a_ring() {
    let (mut rt, _) = flows_window(40);
    let first = press_key(&section_key(Section::Active));
    press(&mut rt, &first);
    assert!(
        !drawn(&rt, &first).unwrap().focus_visible,
        "no ring for the pointer"
    );
    press(&mut rt, &first);
    rt.update(|_, tx| crate::ui::focus(tx, first.clone()));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::End));
    settle(&mut rt, 3);
    let last = entries(&rt)
        .iter()
        .rev()
        .find_map(Entry::control)
        .expect("a last control");
    wait_for(&mut rt, "the last control focused", |rt| {
        drawn(rt, &last).is_some_and(|e| e.focused)
    });
    assert!(
        drawn(&rt, &last).unwrap().focus_visible,
        "the keyboard's ring shows"
    );
    assert!(in_sight(&rt, &last));
    rt.key(KeyEvent::from(Key::Home));
    wait_for(&mut rt, "the first control focused", |rt| {
        drawn(rt, &first).is_some_and(|e| e.focused)
    });
    rt.key(KeyEvent::from(Key::Down));
    let next = press_key(&copy_key("phone-own-cron-0"));
    wait_for(&mut rt, "the first copy focused", |rt| {
        drawn(rt, &next).is_some_and(|e| e.focused && e.focus_visible)
    });
}

/// What is open, where the list was and the control that held the
/// keyboard all come back when Flows is shown again after another tab.
#[test]
fn disclosure_scroll_and_focus_come_back_after_another_tab() {
    let (mut rt, _) = flows_window(30);
    rt.update(|s, tx| tab::turn_copy(s, DOCS_COPY, tx));
    rt.update(|s, tx| tab::turn_group(s, Group::Automatic, tx));
    settle(&mut rt, 3);
    let copy = press_key(&copy_key("phone-own-cron-12"));
    let copy_top = |rt: &Runtime<App>| rect_of(rt, &copy).map(|at| at[1]);
    rt.update(|_, tx| {
        tx.scroll_into_view_in(list_key(Tab::Flows), copy_key("phone-own-cron-12"));
    });
    wait_for(&mut rt, "a copy in sight", |rt| in_sight(rt, &copy));
    rt.update(|_, tx| crate::ui::focus(tx, copy.clone()));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Down));
    let below = press_key(&copy_key("phone-own-cron-13"));
    wait_for(&mut rt, "the next copy focused", |rt| {
        drawn(rt, &below).is_some_and(|e| e.focused)
    });
    let before = copy_top(&rt).unwrap();
    show_tab(&mut rt, Tab::Skills);
    show_tab(&mut rt, Tab::Flows);
    wait_for(&mut rt, "the list where it was", |rt| {
        copy_top(rt).is_some_and(|at| (at - before).abs() < 0.5)
    });
    let entries = entries(&rt);
    assert!(
        entries
            .iter()
            .any(|entry| entry.key == facts_key(DOCS_COPY))
    );
    assert!(entries.iter().any(|entry| matches!(
        &entry.part,
        Part::Group(head) if head.group == Group::Automatic && head.open
    )));
    rt.key(KeyEvent::from(Key::Tab));
    wait_for(&mut rt, "the keyboard back on the copy", |rt| {
        drawn(rt, &below).is_some_and(|e| e.focused)
    });
}

/// From the hire form, the preview lists what the configuration makes
/// available and nothing that runs: no copies, no count of active ones and
/// no control that changes anything. A template's locked inputs are never
/// fields.
#[test]
fn the_preview_shows_the_configuration_only() {
    let (mut rt, _) = flows_window(0);
    let read = alfonso_core::wire::agent_configuration::configuration(
        &serde_json::to_vec(&flow_scenes::configuration_reply()).unwrap(),
    )
    .unwrap();
    rt.update(move |s, tx| {
        let mut preview = Opened::preview("Sage", None, read);
        preview.tab = Tab::Flows;
        preview.flows.turn(tab::group_part(Group::Automatic));
        cover(s, preview, SAVE, tx);
    });
    settle(&mut rt, 4);
    let page = opened(&rt.state, crate::state::FIRST).unwrap();
    assert_eq!(page.mode, Mode::Preview);
    let entries = tab::entries(&rt.state, page);
    assert!(!entries.is_empty());
    for entry in &entries {
        match &entry.part {
            Part::Copy(_) | Part::Facts(_) | Part::Declaration(_) => {
                panic!("a copy in the preview: {}", entry.key)
            }
            Part::Heading(heading) => assert!(
                !matches!(
                    heading.section,
                    Section::Active | Section::Paused | Section::Off
                ),
                "{:?} in the preview",
                heading.section
            ),
            Part::Group(head) => assert_eq!(head.active, None, "no active count"),
            Part::Kind(kind) | Part::Choice(kind) => {
                assert_eq!(kind.active, None, "no active count");
                assert!(!kind.row.checkable, "nothing changes in the preview");
                assert!(kind.row.install.is_none());
            }
            Part::Notice { .. } => {}
        }
    }
    wait_for(&mut rt, "the preview's kinds", |rt| {
        drawn(rt, &control_key(&Item::flow("board-tidy"), "check")).is_some()
    });
    assert!(
        element(&rt, |e| e.key.as_deref().is_some_and(|key| {
            key.starts_with("persona-config-flow-") && key.contains("-setting")
        }))
        .is_none(),
        "no field for a template's inputs"
    );
}

/// A screen reader hears a copy's words and where it stands, a section's
/// and a group's title with whether it is open, and a kind's check with its
/// title, its package and its count.
#[test]
fn a_screen_reader_hears_the_words_and_the_state() {
    let (rt, id) = flows_window(0);
    let name = rt.state.agent(&id).unwrap().name.clone();
    let board = drawn(&rt, &press_key(&copy_key(BOARD_COPY))).unwrap();
    assert_eq!(board.role, "button");
    assert_eq!(board.expanded, Some(false));
    let label = board.label.unwrap();
    assert!(label.ends_with(&format!("Active for {name}.")), "{label}");
    assert!(!label.contains(". ."), "{label}");
    let paused = entries(&rt)
        .into_iter()
        .find_map(|entry| match entry.part {
            Part::Copy(copy) if copy.home == Home::Paused => Some(copy.id),
            _ => None,
        })
        .expect("the owner's paused copy");
    let paused = drawn(&rt, &press_key(&copy_key(&paused))).unwrap();
    assert!(paused.label.unwrap().ends_with("Paused."));
    let active = drawn(&rt, &press_key(&section_key(Section::Active))).unwrap();
    assert_eq!(active.expanded, Some(true));
    assert!(
        active
            .label
            .unwrap()
            .starts_with(&format!("Active for {name}, "))
    );
    let automatic = drawn(&rt, &press_key(&group_key(Group::Automatic))).unwrap();
    assert_eq!(automatic.expanded, Some(false));
    assert!(automatic.label.unwrap().starts_with("Automatic, 2"));
}

#[test]
fn tab_does_not_restore_a_count_that_disappeared_while_the_page_was_away() {
    let (mut rt, agent) = flows_window(0);
    let count = group_count_key(Group::Automatic);
    assert!(drawn(&rt, &count).unwrap().focusable);
    rt.update(|_, tx| crate::ui::focus(tx, count.clone()));
    settle(&mut rt, 2);
    assert!(drawn(&rt, &count).unwrap().focused);
    show_tab(&mut rt, Tab::Skills);
    rt.update(|s, _| {
        let empty = flow_scenes::overview_reply(Vec::new());
        let (overview, _) = alfonso_core::wire::flows::overview(&empty["result"]).unwrap();
        Shown::apply(&mut s.data.flows, |held| {
            held.lists.insert(Some(agent.clone()), Ok(overview));
            true
        });
    });
    show_tab(&mut rt, Tab::Flows);
    let heading = press_key(&group_key(Group::Automatic));
    assert!(drawn(&rt, &heading).is_some());
    assert!(drawn(&rt, &count).is_none());
    rt.key(KeyEvent::from(Key::Tab));
    settle(&mut rt, 4);
    assert!(
        element(&rt, |e| e.focused
            && e.focusable
            && e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("persona-config-flows-")))
        .is_some(),
        "Tab failed to enter the list after its previous control disappeared"
    );
}

#[test]
fn repeated_package_across_groups_has_unique_rows_and_no_toggle() {
    let (mut rt, agent) = flows_window(0);
    let mut read = flow_scenes::configuration_reply();
    let mut other = board_flow(&read);
    other["checked"] = json!(false);
    read["result"]["other"]["flows"]
        .as_array_mut()
        .unwrap()
        .push(other);
    rt.update(move |s, tx| {
        reread(s, &agent, read);
        tab::turn_group(s, Group::Automatic, tx);
    });
    settle(&mut rt, 3);
    let mut rows = Vec::new();
    for entry in entries(&rt) {
        if let Part::Kind(kind) | Part::Choice(kind) = &entry.part
            && kind.row.item == Item::flow("board-tidy")
        {
            assert!(!kind.row.checkable);
            rows.push((entry.key, tab::check_key(kind)));
        }
    }
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].0, rows[1].0, "two rows share one virtual-list key");
    assert_ne!(rows[0].1, rows[1].1, "two rows share one checkbox key");
}

fn board_flow(read: &Value) -> Value {
    read["result"]["flows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|flow| flow["package"] == "board-tidy")
        .unwrap()
        .clone()
}

/// The default_head read with `board-tidy` listed a second time among this
/// computer's other flows, unchecked, so its package can't be told apart,
/// and a package literally named `board-tidy-1`: the key a numbered copy of
/// `board-tidy` would have taken if numbers were added to the package.
/// `reversed` lists the persona's flows the other way round.
fn with_a_numbered_namesake(reversed: bool) -> Value {
    let mut read = flow_scenes::configuration_reply();
    let board = board_flow(&read);
    let mut again = board.clone();
    again["checked"] = json!(false);
    read["result"]["other"]["flows"]
        .as_array_mut()
        .unwrap()
        .push(again);
    let mut namesake = board;
    namesake["package"] = json!("board-tidy-1");
    namesake["title"] = json!("board-tidy-1");
    namesake.as_object_mut().unwrap().remove("flow_ids");
    let flows = read["result"]["flows"].as_array_mut().unwrap();
    flows.push(namesake);
    if reversed {
        flows.reverse();
    }
    read
}

/// Every key the list's items and their controls are drawn with.
fn every_key(entries: &[Entry]) -> Vec<String> {
    let mut keys = Vec::new();
    for entry in entries {
        keys.push(entry.key.clone());
        keys.extend(entry.controls());
        if let Part::Kind(kind) | Part::Choice(kind) = &entry.part {
            keys.extend([
                tab::check_key(kind),
                tab::count_key(kind),
                tab::install_key(kind),
            ]);
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

/// A package named like a numbered row of a repeated package keeps its own
/// row and check, apart from both rows of the package listed twice: no two
/// items or controls share a key, in the list or as drawn, and the
/// namesake keeps its keys when the configuration lists its flows in
/// another order.
#[test]
fn a_package_named_like_a_numbered_row_keeps_keys_of_its_own() {
    let (mut rt, agent) = flows_window(0);
    let hold = |rt: &mut Runtime<App>, read: Value| {
        let agent = agent.clone();
        rt.update(move |s, _| reread(s, &agent, read));
        settle(rt, 3);
    };
    hold(&mut rt, with_a_numbered_namesake(false));
    rt.update(|s, tx| tab::turn_group(s, Group::Automatic, tx));
    settle(&mut rt, 3);
    let namesake = "persona-config-flows-kind-board-tidy-1";
    let namesake_check = control_key(&Item::flow("board-tidy-1"), "check");
    let check = |rt: &Runtime<App>| {
        let entries = entries(rt);
        let mut seen = std::collections::BTreeSet::new();
        for entry in &entries {
            assert!(seen.insert(entry.key.clone()), "{} twice", entry.key);
        }
        let mut controls = std::collections::BTreeSet::new();
        for entry in &entries {
            if let Part::Kind(kind) | Part::Choice(kind) = &entry.part {
                assert!(
                    controls.insert(tab::check_key(kind)),
                    "{} twice",
                    tab::check_key(kind)
                );
            }
        }
        let keys = every_key(&entries);
        assert!(keys.iter().any(|key| key == namesake), "the namesake's row");
        assert!(keys.contains(&namesake_check), "the namesake's check");
        let repeated: Vec<&Entry> = entries
            .iter()
            .filter(|entry| {
                matches!(&entry.part, Part::Kind(kind) | Part::Choice(kind)
                    if kind.row.item == Item::flow("board-tidy"))
            })
            .collect();
        assert_eq!(repeated.len(), 2, "both rows of the repeated package");
        for entry in repeated {
            assert!(entry.controls().is_empty(), "{} is read-only", entry.key);
        }
        let mut drawn_keys = std::collections::BTreeMap::new();
        for element in rt.elements() {
            if let Some(key) = element
                .key
                .filter(|key| key.starts_with("persona-config-flow"))
                && !element.exiting
            {
                *drawn_keys.entry(key).or_insert(0) += 1;
            }
        }
        let twice: Vec<_> = drawn_keys.iter().filter(|(_, n)| **n > 1).collect();
        assert!(twice.is_empty(), "drawn twice: {twice:?}");
    };
    rt.update(|_, tx| tx.scroll_into_view_in(list_key(Tab::Flows), namesake));
    wait_for(&mut rt, "the namesake's row", |rt| {
        drawn(rt, &namesake_check).is_some()
    });
    check(&rt);
    hold(&mut rt, with_a_numbered_namesake(true));
    check(&rt);
}
