use rune::accesskit::Role;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::OPEN;
use crate::panes::permissions::{history, scenes};
use crate::screen_tests::{click, labelled, top_of, window_starting};
use crate::state::{App, FIRST};

const ALLOWED: &str =
    "Garden shed’s permissions aren’t shown here, because this app isn’t paired with it.";
const HISTORY: &str =
    "Garden shed’s answers aren’t shown here, because this app isn’t paired with it.";

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn wait(rt: &mut Runtime<App>, description: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..10 {
        if ready(rt) {
            return;
        }
        rt.frame(0.);
    }
    panic!("missing {description}");
}

#[test]
fn permissions_unpaired_notice_links_to_computers_by_keyboard_and_for_a_screen_reader() {
    for (scene, words, tab) in [
        (
            scenes::unpaired_computer as fn(&mut App),
            ALLOWED,
            "Allowed now",
        ),
        (history::scenes::unpaired_computer, HISTORY, "History"),
    ] {
        let mut rt = window_starting((1440., 900.), move |s| {
            scene(s);
            s.show_view_keyed("Permissions");
        });
        wait(&mut rt, words, |rt| top_of(rt, words).is_some());
        let tree = rt.accessibility_tree();
        let link = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Link && node.label() == Some(OPEN))
            .expect("a named Computers link in the accessibility tree")
            .0;

        let tab = labelled(&rt, tab).expect("the selected tab");
        click(&mut rt, tab);
        for _ in 0..10 {
            if rt.accessibility_tree().focus == link {
                break;
            }
            press(&mut rt, Key::Tab);
        }
        assert_eq!(rt.accessibility_tree().focus, link, "Tab reaches the link");
        press(&mut rt, Key::Enter);
        wait(&mut rt, "the Computers page", |rt| {
            rt.state.view_of(FIRST).id == crate::views::COMPUTERS_PLACE
        });
    }
}

#[test]
fn permissions_unpaired_notice_waits_for_the_tab_to_read_its_list() {
    for (scene, words) in [
        (scenes::unpaired_computer as fn(&mut App), ALLOWED),
        (history::scenes::unpaired_computer, HISTORY),
    ] {
        let mut rt = window_starting((1440., 900.), move |s| {
            scene(s);
            if words == ALLOWED {
                s.data.permissions.inventory = None;
            } else {
                s.data.answer_history.lists = Default::default();
            }
        });
        wait(&mut rt, "Permissions tabs", |rt| {
            labelled(rt, "History").is_some()
        });
        assert!(top_of(&rt, words).is_none());
        assert!(
            !rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| { node.role() == Role::Link && node.label() == Some(OPEN) })
        );
    }
}
