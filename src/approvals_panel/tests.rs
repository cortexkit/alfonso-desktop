use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
use rune::Runtime;

mod priority;

fn window(n: usize, soon: bool, device: bool) -> Runtime<App> {
    let mut rt = window_of((1100., 700.));
    rt.update(move |s, _| scenes::prepare(s, n, soon, device));
    settle(&mut rt, 3);
    rt
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    click(
        rt,
        rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}")),
    );
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn shortcut(rt: &mut Runtime<App>) {
    // Match the shifted Command form the Notices shortcut test supplies.
    press(
        rt,
        Key::Command('P'),
        Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    );
}

fn focused(rt: &mut Runtime<App>) -> Option<String> {
    let mut now = None;
    rt.update(|_, tx| now = tx.focused().map(str::to_owned));
    now
}

fn reached(rt: &Runtime<App>) -> Option<&Target> {
    rt.state
        .windows
        .first()
        .approvals_panel
        .as_ref()?
        .panel
        .reached
        .as_ref()
}

#[test]
fn no_approvals_button_when_none_wait() {
    let mut rt = window(0, false, false);
    assert!(rect_of(&rt, TRIGGER).is_none());
    shortcut(&mut rt);
    assert!(rect_of(&rt, SURFACE).is_none());
}

#[test]
fn the_button_says_one_approval_or_three_approvals() {
    let one = window(1, false, false);
    assert!(top_of(&one, "1 Approval").is_some());
    let three = window(2, false, true);
    assert!(top_of(&three, "3 Approvals").is_some());
    assert!(labelled(&three, "3 approvals waiting").is_some());
}

#[test]
fn approval_button_shows_the_time_only_under_five_minutes() {
    let mut rt = window(1, true, false);
    assert!(labelled(&rt, "1 approvals waiting, 3m left").is_some());
    rt.update(|s, _| {
        let now = s.model.now;
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == "sample-approval-0")
            .unwrap()
            .expires = Some(now + 300_000);
    });
    rt.frame(0.);
    assert!(labelled(&rt, "1 approvals waiting").is_some());
    let [_, button_y, _, button_h] = rect_of(&rt, TRIGGER).unwrap();
    assert!(!rt.elements().iter().any(|e| {
        e.text.as_deref() == Some("5m left") && (button_y..button_y + button_h).contains(&e.rect[1])
    }));
}

#[test]
fn the_title_bar_counts_105_asks_without_approvals_and_opens_asks() {
    let mut rt = window(2, true, true);
    assert!(
        top_of(&rt, "105 Asks").is_some(),
        "the title bar must count only asks"
    );
    hit(&mut rt, "asks");
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Asks");
}

#[test]
fn the_asks_page_lists_no_approval_or_account_card() {
    let mut rt = window(2, true, true);
    hit(&mut rt, "asks");
    let s = &rt.state;
    let first_ask = s
        .model
        .asks
        .iter()
        .find(|ask| ask.kind == alfonso_core::model::AskKind::Ask)
        .unwrap();
    assert!(top_of(&rt, &first_ask.q).is_some());
    assert!(
        top_of(&rt, "Run one command outside the sandbox?").is_none(),
        "approval appeared on the Asks page"
    );
    assert!(top_of(&rt, "Answer in Computers").is_none());
    assert!(top_of(&rt, "YOUR ACCOUNT · 1").is_none());
}

#[test]
fn the_alfonsos_rail_number_still_counts_its_approval() {
    let rt = window(1, false, false);
    let agent = &rt.state.model.agents[0];
    let need = agent.pending.unwrap() + 1;
    let [x, y, w, h] =
        rect_of(&rt, &format!("rail-{}", agent.id)).expect("the Fonso is on the rail");
    let need = need.to_string();
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(need.as_str())
                && (x..x + w).contains(&e.rect[0])
                && (y..y + h).contains(&e.rect[1]))
    );
}

#[test]
fn two_pointer_presses_open_and_close_approvals_without_reaching_a_row() {
    let mut rt = window(2, true, true);
    hit(&mut rt, TRIGGER);
    assert!(rect_of(&rt, SURFACE).is_some());
    assert_eq!(reached(&rt), None);
    hit(&mut rt, TRIGGER);
    assert!(rect_of(&rt, SURFACE).is_none());
}

#[test]
fn the_title_bar_panels_replace_each_other() {
    let mut rt = window(2, true, true);
    hit(&mut rt, crate::notices_panel::TRIGGER);
    assert!(rt.state.windows.first().notices_panel.is_open());
    hit(&mut rt, TRIGGER);
    assert!(!rt.state.windows.first().notices_panel.is_open());
    assert!(rect_of(&rt, SURFACE).is_some());
    hit(&mut rt, crate::notices_panel::TRIGGER);
    assert!(rt.state.windows.first().notices_panel.is_open());
    assert!(rect_of(&rt, SURFACE).is_none());
}

#[test]
fn down_down_return_opens_the_third_approval_in_deadline_order() {
    let mut rt = window(3, true, false);
    shortcut(&mut rt);
    assert_eq!(reached(&rt), Some(&Target::Ask("sample-approval-0".into())));
    for _ in 0..2 {
        press(&mut rt, Key::Down, Mods::default());
    }
    press(&mut rt, Key::Enter, Mods::default());
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == "sample-approval-2")
    );
    assert!(rt.state.windows.first().approvals_panel.is_none());
}

#[test]
fn a_device_row_goes_to_computers_without_opening_a_dialog() {
    let mut rt = window(0, false, true);
    hit(&mut rt, TRIGGER);
    hit(&mut rt, "approval-device-sample-device");
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Computers");
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.windows.first().approvals_panel.is_none());
}

#[test]
fn escape_returns_the_keyboard_to_the_previous_pane() {
    let mut rt = window(1, false, false);
    let pane = crate::holder::pane_key(rt.state.view_of(crate::state::FIRST).root.panes()[0].0);
    rt.update(|_, tx| tx.focus(&pane, false));
    rt.frame(0.);
    shortcut(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some(SURFACE));
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(focused(&mut rt).as_deref(), Some(pane.as_str()));
}

#[test]
fn answering_the_last_approval_closes_the_panel_and_removes_its_button() {
    let mut rt = window(1, true, false);
    shortcut(&mut rt);
    rt.update(|s, _| s.model.asks.retain(|ask| ask.id != "sample-approval-0"));
    rt.frame(0.);
    assert!(rt.state.windows.first().approvals_panel.is_none());
    assert!(rect_of(&rt, TRIGGER).is_none());
    assert!(rect_of(&rt, SURFACE).is_none());
}

#[test]
fn a_row_press_opens_the_existing_dialog_and_leaves_the_gate_record_unchanged() {
    let mut rt = window(1, false, false);
    crate::gate::take_authorized();
    hit(&mut rt, TRIGGER);
    hit(&mut rt, "approval-ask-sample-approval-0");
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == "sample-approval-0")
    );
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn opening_and_closing_approvals_keeps_panes_and_only_changed_bar_values_rebuild() {
    use crate::screen_tests::pane_cells::{builds_of, chrome_builds};
    let mut rt = window(2, true, false);
    let panes: Vec<_> = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .iter()
        .map(|&(id, _)| id)
        .collect();
    let counts = || panes.iter().map(|&id| builds_of(id)).collect::<Vec<_>>();
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(panes[0]), false));
    rt.frame(0.);
    let builds = || chrome_builds("title-bar");
    let before = counts();
    let bar = builds();
    shortcut(&mut rt);
    assert_eq!(counts(), before, "opening the list must not rebuild a pane");
    assert_eq!(builds(), bar + 1);
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(builds(), bar + 1, "the reached row does not change the bar");
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(counts(), before, "closing the list must not rebuild a pane");
    assert_eq!(builds(), bar + 2);
    rt.update(|s, _| {
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == "sample-approval-1")
            .unwrap()
            .q
            .push('!');
    });
    rt.frame(0.);
    assert_eq!(
        builds(),
        bar + 2,
        "a changed question does not change the bar"
    );
    rt.update(|s, _| {
        let now = s.model.now;
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == "sample-approval-0")
            .unwrap()
            .expires = Some(now + 120_000);
    });
    rt.frame(0.);
    assert_eq!(builds(), bar + 3, "a new visible countdown redraws the bar");
    rt.update(|s, _| s.model.agents[0].pending = Some(200));
    rt.frame(0.);
    assert_eq!(builds(), bar + 4, "a new count redraws the bar");
}

#[test]
fn a_large_panel_mounts_only_visible_rows() {
    let mut rt = window(60, true, false);
    shortcut(&mut rt);
    let visible = rt
        .elements()
        .iter()
        .filter(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("approval-ask-"))
        })
        .count();
    assert!(
        (1..50).contains(&visible),
        "mounted {visible} approval rows"
    );
    for _ in 0..20 {
        press(&mut rt, Key::Down, Mods::default());
    }
    let row =
        rect_of(&rt, "approval-ask-sample-approval-20").expect("Down revealed the reached row");
    let viewport = rect_of(&rt, LIST).unwrap();
    assert!(row[1] >= viewport[1] - 1. && row[1] + row[3] <= viewport[1] + viewport[3] + 1.);
}

/// The rectangles and texts of the mark box at the start of `parent`, relative
/// to `parent`'s top-left corner: identical for two cards only when both draw
/// the same mark (a Fonso's creature avatar, or a module's icon disc).
fn mark_signature(
    elements: &[rune::ElementInfo],
    parent_key: &str,
) -> Vec<(i32, i32, i32, i32, Option<String>)> {
    let parent = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(parent_key))
        .expect("parent element drawn");
    let mark_col = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.path
                    .rsplit_once('/')
                    .is_some_and(|(prefix, _)| prefix == parent.path)
        })
        .min_by(|a, b| a.rect[0].total_cmp(&b.rect[0]))
        .expect("mark column is the leftmost child of the row");
    let mark_box = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.path
                    .rsplit_once('/')
                    .is_some_and(|(prefix, _)| prefix == mark_col.path)
        })
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("mark box inside its column");
    let mark_prefix = format!("{}/", mark_box.path);
    let mark_rect = mark_box.rect;
    let mut out: Vec<_> = elements
        .iter()
        .filter(|e| !e.exiting && (e.path == mark_box.path || e.path.starts_with(&mark_prefix)))
        .map(|e| {
            (
                ((e.rect[0] - mark_rect[0]) * 10.).round() as i32,
                ((e.rect[1] - mark_rect[1]) * 10.).round() as i32,
                (e.rect[2] * 10.).round() as i32,
                (e.rect[3] * 10.).round() as i32,
                e.text.clone(),
            )
        })
        .collect();
    out.sort();
    out
}

fn permission_mark(size: (f32, f32)) -> Vec<(i32, i32, i32, i32, Option<String>)> {
    use alfonso_core::wire::consent;

    let mut rt = window_of(size);
    rt.update(|s, _| {
        let perm = consent::card(&serde_json::json!({
            "elicitationId": "perm-same-fonso",
            "kind": "consent",
            "title": "Allow access?",
            "prompt": "Allow access to files?",
            "requesterName": "Browser and Computer Use",
            "subject": {"agentId": s.model.agents[0].id, "label": s.model.agents[0].name},
            "state": "pending",
            "createdAtMs": s.model.now - 60_000,
            "expiresAtMs": s.model.now + 600_000,
            "options": [{"id": "allow", "label": "Allow", "effect": "grant"}],
        }))
        .unwrap();
        scenes::only(s, vec![perm]);
    });
    settle(&mut rt, 4);
    mark_signature(&rt.elements(), "approval-ask-perm-same-fonso")
}

#[test]
fn approvals_panel_draws_fonso_author_with_name_and_creature_and_fallbacks_as_today() {
    for size in [(1440., 900.), (980., 640.)] {
        let perm_mark = permission_mark(size);
        assert!(perm_mark.iter().any(|item| item.2 == 220 && item.3 == 220));

        let mut rt = window_of(size);
        rt.update(|s, _| scenes::flow_authors(s));
        settle(&mut rt, 4);

        let (fonso_id, fonso_name, ids) = {
            let s = &rt.state;
            let cards = scenes::author_cards(s);
            (
                s.model.agents[0].id.clone(),
                s.model.agents[0].name.clone(),
                [
                    cards[0].id.clone(),
                    cards[1].id.clone(),
                    cards[2].id.clone(),
                ],
            )
        };
        let ask_agent = |id: &str| {
            rt.state
                .model
                .asks
                .iter()
                .find(|q| q.id == id)
                .map(|q| q.agent.as_str())
        };
        assert_eq!(ask_agent(&ids[0]), Some(fonso_id.as_str()));
        assert_eq!(ask_agent(&ids[1]), Some(""));
        // An id the fleet doesn't hold is kept, as a permission card's is, and
        // shown nowhere, as the checks below hold.
        assert_eq!(ask_agent(&ids[2]), Some("agent_outside_the_fleet_999"));

        let elements = rt.elements();
        let first_row_key = format!("approval-ask-{}", ids[0]);
        let first_row = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(first_row_key.as_str()))
            .expect("the Fonso-authored flow card is listed");
        assert_eq!(
            mark_signature(&elements, &first_row_key),
            perm_mark,
            "{size:?}: flow card of a Fonso draws the Fonso's creature mark, just like a permission card"
        );
        assert!(
            first_row
                .label
                .as_deref()
                .is_some_and(|label| label.contains(fonso_name.as_str())),
            "row label names the Fonso: {:?}",
            first_row.label
        );

        for fallback_id in [&ids[1], &ids[2]] {
            let key = format!("approval-ask-{fallback_id}");
            let row = elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                .expect("fallback card is listed");
            assert!(
                row.label
                    .as_deref()
                    .is_some_and(|l| l.contains("Automations")),
                "fallback row names Automations: {:?}",
                row.label
            );
            assert!(
                row.label
                    .as_deref()
                    .is_none_or(|l| !l.contains(&fonso_name)),
                "fallback row does not name the Fonso"
            );
            assert_ne!(mark_signature(&elements, &key), perm_mark);
        }
        for element in &elements {
            if element.exiting {
                continue;
            }
            for text in element.text.iter().chain(element.label.iter()) {
                assert!(!text.contains("agent_outside_the_fleet_999"));
            }
        }
        assert!(
            !rt.accessibility_json()
                .to_string()
                .contains("agent_outside_the_fleet_999")
        );
    }
}
