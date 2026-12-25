//! Picking a folder of a paired computer for a session without a project,
//! in the app's folder browser over the form.

use super::computers::{offering, ready, window};
use super::*;
use crate::rail::quick_folder::CHOOSE;
use crate::rail::quick_form::{ANY_FOLDER, OWN_FOLDER_WORDS, PICKED_FOLDER};
use crate::screen_tests::sessions_rail::comparison::{bytes, pair_ledgers};
use crate::source::quick_sessions::readiness::NEEDS;
use crate::source::quick_sessions::recorders::personas_reply;
use crate::source::reach::fake::Recorder as Ledger;
use alfonso_core::wire::Op;
use alfonso_core::wire::quick_sessions::described;

const HOME: &str = r"C:\Users\ada";
const RECIPES: &str = r"C:\Users\ada\Recipes";

/// A paired computer that opens sessions without a project, with a home
/// folder that holds one folder, and shares its folders where `shares`.
fn studio(shares: bool) -> Arc<Ledger> {
    let mut ops = NEEDS.to_vec();
    if shares {
        ops.push(Op::CoreFolderBrowse);
    }
    let link = offering(&ops);
    let mut personas = personas_reply();
    described::offers_without_project(&mut personas["result"]);
    link.replace_reply_when("session.personas", json!({}), &bytes(&personas));
    let page = |name: &str, path: &str, folders: Value| {
        bytes(
            &json!({"result": {"name": name, "path": path, "parents": [],
            "folders": folders, "total": 1}}),
        )
    };
    let browse = Op::CoreFolderBrowse.name();
    let places = json!({"result": {"places": [{"kind": "home", "label": "Home", "path": HOME}]}});
    link.reply_when(
        browse,
        json!({"path": HOME}),
        page("ada", HOME, json!([{"name": "Recipes", "path": RECIPES}])),
    );
    link.reply_when(
        browse,
        json!({"path": RECIPES}),
        page("Recipes", RECIPES, json!([])),
    );
    // The first reply that fits is given, and this one fits any read.
    link.reply_when(browse, json!({}), bytes(&places));
    link
}

fn on(link: &Arc<Ledger>) -> Desk {
    let mut rig = window();
    pair_ledgers(&mut rig, &[("fa", Some(A), Some(link))]);
    rig.until("Studio ready", |rig| {
        ready(rig, A) && rig.rail(1).is_some_and(|rail| rail.ready)
    });
    let id = open(&mut rig);
    Desk {
        rig,
        a: Recorder::new(),
        id,
    }
    .on_studio()
}

fn browsing(desk: &Desk) -> bool {
    element(&desk.rig.rt, CHOOSE).is_some()
}

#[test]
fn a_folder_of_a_paired_computer_is_picked_in_its_browser_and_sent_as_it_came() {
    let link = studio(true);
    let _held = link.pause_reply("session.open");
    let mut desk = on(&link);
    assert!(drawn_text(&desk.rig.rt, OWN_FOLDER_WORDS));
    desk.clicks(ANY_FOLDER);
    for row in 0..2 {
        // The home folder first, then the folder in it, by keyboard.
        let shown = ["Home", "Recipes"][row];
        desk.rig.until(shown, |rig| {
            element(&rig.rt, "quick-folder-row-0")
                .and_then(|row| row.label)
                .is_some_and(|label| label.starts_with(shown))
        });
        press(&mut desk.rig.rt, Key::Down);
        press(&mut desk.rig.rt, Key::Enter);
    }
    desk.rig.until("the folder listed whole", |rig| {
        element(&rig.rt, "quick-folder-row-0").is_none()
            && element(&rig.rt, CHOOSE).is_some_and(|choose| !choose.disabled)
    });
    desk.clicks(CHOOSE);
    desk.rig.settle();
    assert!(!browsing(&desk));
    assert_eq!(desk.says(PICKED_FOLDER), Some(format!("Folder, {RECIPES}")));
    desk.types("Hello");
    desk.send();
    let sent = |link: &Ledger| -> Vec<Value> {
        link.asked()
            .into_iter()
            .filter(|asked| asked.method == "session.open")
            .map(|asked| asked.params)
            .collect()
    };
    desk.rig.until("the open", |_| !sent(&link).is_empty());
    let sent = sent(&link);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["folder"], RECIPES);
    assert!(sent[0].get("project_id").is_none());
}

/// Escape leaves the form as it was, and so does the end of the link the
/// folders came over, which closes the browser.
#[test]
fn the_browser_closes_with_nothing_picked() {
    let link = studio(true);
    let mut desk = on(&link);
    desk.clicks(ANY_FOLDER);
    desk.rig.settle();
    assert!(browsing(&desk));
    press(&mut desk.rig.rt, Key::Escape);
    desk.rig.settle();
    assert!(!browsing(&desk));
    assert_eq!(shown(&desk.rig), Some(desk.id));
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(ANY_FOLDER));

    desk.clicks(ANY_FOLDER);
    desk.rig.settle();
    assert!(browsing(&desk));
    pair_ledgers(&mut desk.rig, &[("fa", Some(A), Some(&studio(true)))]);
    desk.rig.until("the browser closed", |rig| {
        element(&rig.rt, CHOOSE).is_none()
    });
    assert_eq!(desk.form().picks().folder, None);
}

/// A computer that doesn't share its folders offers only the session's own.
#[test]
fn a_computer_that_keeps_its_folders_to_itself_offers_no_browser() {
    let desk = on(&studio(false));
    assert!(drawn_text(&desk.rig.rt, OWN_FOLDER_WORDS));
    assert!(element(&desk.rig.rt, ANY_FOLDER).is_none());
}
