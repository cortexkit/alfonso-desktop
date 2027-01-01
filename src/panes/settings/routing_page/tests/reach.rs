//! Everything a pointer can do on the page, a key can: Tab, and the arrows
//! where they belong, come to every control on each tab, on each kind of
//! task's page and on the bar, and bring it into sight. Each has a name, and
//! those with a state say it. The windows are the page's own scenes.

use std::collections::BTreeSet;

use alfonso_core::panes::settings::routing_page::save::ApplyAnswer;
use rune::ElementInfo;
use rune::accesskit::{Action, HasPopup, Node, Role, TreeUpdate};

use super::super::super::scroll;
use super::pictures::{ENLARGED, SMALL, WIDE, scene};
use super::*;

/// The scenes with something to press, each kind of it once.
const PAGES: [&str; 11] = [
    "tasks",
    "withdrawn",
    "draft",
    "task",
    "order",
    "reviewers",
    "chats",
    "models",
    "plans",
    "simulation",
    "simulation-long",
];

/// What stands on the page: inside its scroller, or on its bar.
fn on_page(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let pane = pane(rt, FIRST);
    let roots = [scroll(pane, "page"), part_key(pane, "bar")];
    let elements = rt.elements();
    let is_root = |e: &ElementInfo| roots.iter().any(|root| e.key.as_ref() == Some(root));
    let inside = |mut at: usize| loop {
        let Some(up) = elements[at].parent else {
            return false;
        };
        if is_root(&elements[up]) {
            return true;
        }
        at = up;
    };
    let shown = |at: &usize| !elements[*at].exiting && inside(*at);
    (0..elements.len())
        .filter(shown)
        .map(|at| elements[at].clone())
        .collect()
}

fn node<'a>(tree: &'a TreeUpdate, key: &str) -> Option<&'a Node> {
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    nodes.find(|node| node.author_id() == Some(key))
}

/// The controls drawn, by their keys.
fn controls(rt: &Runtime<App>) -> Vec<ElementInfo> {
    on_page(rt).into_iter().filter(|e| e.focusable).collect()
}

/// What a screen reader needs to know of a control besides its name, and
/// whether it is told.
fn says_its_state(node: &Node) -> bool {
    match node.role() {
        Role::Switch | Role::CheckBox | Role::RadioButton | Role::MenuItemRadio => {
            node.toggled().is_some() || node.is_selected().is_some()
        }
        Role::Tab => node.is_selected().is_some(),
        // The marks over the scale: which one 100 stands at.
        Role::Button if node.author_id().is_some_and(|key| key.contains("-mark-")) => {
            node.is_selected().is_some()
        }
        Role::Slider => node.value().is_some_and(|value| !value.is_empty()),
        // A dialog covers the button that opens it, so there is no open state to tell.
        _ => {
            matches!(node.has_popup(), None | Some(HasPopup::Dialog))
                || node.is_expanded().is_some()
        }
    }
}

#[test]
fn every_control_has_a_name_and_says_its_state() {
    for page in PAGES {
        let rt = scene(page, WIDE.0);
        let tree = rt.accessibility_tree();
        let drawn = controls(&rt);
        assert!(!drawn.is_empty(), "{page} has controls");
        for control in drawn {
            let key = control.key.as_deref().unwrap_or_default();
            assert!(!key.is_empty(), "{page}: {} has no key", control.path);
            let node = node(&tree, key).unwrap_or_else(|| panic!("{page}: {key} isn't spoken"));
            let named = node.label().is_some_and(|name| !name.trim().is_empty());
            assert!(named, "{page}: {key} has no name");
            let role = node.role();
            assert!(role != Role::GenericContainer, "{page}: {key} has no role");
            assert!(says_its_state(node), "{page}: {key}, {role:?}, has a state");
        }
        // What a pointer can press, the keyboard can stand on.
        for (_, node) in &tree.nodes {
            let ours = node.author_id().unwrap_or_default();
            if ours.starts_with(&part(&rt, "")) && node.supports_action(Action::Click) {
                assert!(node.supports_action(Action::Focus), "{page}: {ours}");
            }
        }
    }
}

/// Whether Tab leaves `control` to the arrow keys: a tab that isn't shown,
/// or a cell of the table of models, whose own test goes from cell to cell.
fn by_arrows(rt: &Runtime<App>, control: &ElementInfo) -> bool {
    let picked = shown(&rt.state, FIRST).map(|tab| tabs::tab_key(pane(rt, FIRST), tab));
    (control.role == "tab" && control.key != picked) || in_table(control)
}

fn in_table(control: &ElementInfo) -> bool {
    control.path.contains("models-table/")
}

/// How many pictures of the ways to use several sign-ins there are. Tab
/// comes to one of them, the arrow keys go on to the others, and the next Tab
/// to the "?" of the one that the keyboard stands on or of a later one.
const WAYS: usize = 4;

#[test]
fn tab_comes_to_every_control_and_brings_it_into_sight() {
    let mut faults = Vec::new();
    for page in PAGES {
        for (size, _, said) in [WIDE, SMALL, ENLARGED] {
            let mut rt = scene(page, size);
            let start = tabs::tab_key(pane(&rt, FIRST), shown(&rt.state, FIRST).unwrap());
            rt.update(|_, tx| tx.focus(start, true));
            settle(&mut rt, 3);
            let (mut met, mut reached) = (BTreeSet::new(), BTreeSet::new());
            loop {
                let drawn = controls(&rt);
                let Some(at) = drawn.iter().find(|e| e.focused) else {
                    break;
                };
                let key = at.key.clone().unwrap();
                let sees = at.visible[2] > at.rect[2].min(16.) - 1.
                    && at.visible[3] > at.rect[3].min(16.) - 1.;
                if !sees {
                    faults.push(format!("{page}, {said}: {key} is out of sight"));
                }
                for each in &drawn {
                    if !each.disabled && !by_arrows(&rt, each) {
                        met.insert(each.key.clone().unwrap());
                    }
                }
                if in_table(at) {
                    // The table hands the keyboard on to one of its cells.
                    reached.insert(part(&rt, "models-table"));
                }
                let is_way = key.starts_with(&part(&rt, "way-"));
                if !reached.insert(key) {
                    break;
                }
                if is_way {
                    let first = focused(&rt);
                    for _ in 1..WAYS {
                        push(&mut rt, Key::Right);
                        reached.extend(focused(&rt));
                    }
                    for _ in 1..WAYS {
                        push(&mut rt, Key::Left);
                    }
                    assert_eq!(focused(&rt), first, "{page}: the arrows lead back");
                }
                push(&mut rt, Key::Tab);
            }
            let missed: Vec<_> = met.difference(&reached).collect();
            if !missed.is_empty() {
                faults.push(format!("{page}, {said}: no key comes to {missed:?}"));
            }
            assert!(reached.len() > 1, "{page}, {said}: {reached:?}");
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

fn stand_on(rt: &mut Runtime<App>, name: &str) {
    let key = part(rt, name);
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 3);
    assert_eq!(focused(rt), Some(part(rt, name)));
}

/// A press by key leaves the keyboard on its control: while the reply is
/// out, after it, and while the page takes no change at all for a moment.
#[test]
fn the_keyboard_stays_on_a_control_that_is_off_for_a_moment() {
    let mut rt = read();
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        go_to_task(s, pane, DELEGATED, tx);
    });
    refresh(&mut rt);
    let fast = part(&rt, "speed-1");
    stand_on(&mut rt, "speed-1");
    push(&mut rt, Key::Enter);
    assert!(!works(&rt, &part(&rt, "speed-0")), "the reply is out");
    assert_eq!(focused(&rt).as_ref(), Some(&fast));
    answer(&mut rt, &sample(PAGE_CHANGE));
    assert!(works(&rt, &part(&rt, "speed-0")));
    assert_eq!(focused(&rt).as_ref(), Some(&fast));

    push(&mut rt, Key::Enter);
    fail(&mut rt, Failure::Unreachable);
    assert!(!works(&rt, &fast), "nothing can be changed");
    assert!(!works(&rt, &part(&rt, "speed-0")));
    assert_eq!(focused(&rt).as_ref(), Some(&fast));

    let mut rt = drafted();
    for name in ["scale-follow", "scale-slider", "mark-openai/gpt-6.3-astra"] {
        stand_on(&mut rt, name);
        press_never(&mut rt, FIRST);
        fail(&mut rt, Failure::Unreachable);
        assert!(!works(&rt, &part(&rt, name)), "{name}");
        assert_eq!(focused(&rt), Some(part(&rt, name)));
        rt.update(|s, _| {
            let Some(Off::Failed(failed)) = s.data.routing_page.draft().off() else {
                panic!("the change failed");
            };
            presses::try_again(s, FIRST, failed);
        });
        answer(&mut rt, &sample(PAGE_CHANGE));
        assert!(works(&rt, &part(&rt, name)), "{name}");
    }
}

/// Save changes keeps the keyboard while the save runs, and after one that
/// saved nothing. Return pressed again never comes to Discard beside it. Once
/// all is saved the button goes, and the pane has the keyboard.
#[test]
fn the_keyboard_stays_on_save_changes_until_it_goes() {
    let save = super::super::bar::SAVE;
    for answer in [ApplyAnswer::Declined, ApplyAnswer::Applied] {
        let mut rt = drafted();
        let id = super::bar::apply(&mut rt);
        assert_eq!(focused(&rt), Some(part(&rt, save)), "while the save runs");
        let saved = answer == ApplyAnswer::Applied;
        super::bar::reply(&mut rt, source::Answer::Applied(id, answer));
        let here = if saved {
            crate::holder::pane_key(pane(&rt, FIRST))
        } else {
            part(&rt, save)
        };
        assert_eq!(focused(&rt), Some(here), "saved: {saved}");
    }
}

/// Another window changes the draft while the keyboard is on Save changes.
#[test]
fn the_keyboard_stays_on_save_changes_when_the_edits_change() {
    let save = super::super::bar::SAVE;
    let mut rt = drafted();
    stand_on(&mut rt, save);
    press_never(&mut rt, FIRST);
    let mut page = sample(PAGE_CHANGE);
    page["edits"].as_array_mut().unwrap().pop();
    answer(&mut rt, &page);
    assert!(works(&rt, &part(&rt, save)));
    assert_eq!(focused(&rt), Some(part(&rt, save)));
}
