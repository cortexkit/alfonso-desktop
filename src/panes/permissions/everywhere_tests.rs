//! The page's rows and dialogs for answers that count on several of the
//! person's computers, drawn from the scenes' made-up list: what each says,
//! that the buttons are reached in the order they stand, and that opening,
//! confirming and lifting send nothing.

use alfonso_core::gate::Gate;
use alfonso_core::panes::computer_check;
use rune::{ElementInfo, Runtime};

use super::everywhere_scenes::waiting_rows;
use super::*;
use crate::dialog::{Dialog, SURFACE, permission_confirm};
use crate::panes::device_approvals::calls::{Calls, requests};
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, keyboard_at, settle, top_of};

const PANE: u64 = 2;
const NO_LINE: &str = "No Fonso may send email with Gmail to anyone at example.com.";

/// The scene `name` with requests recorded and an open gate, so a press
/// that asked for anything would show.
fn page(name: &str) -> Runtime<App> {
    // High enough for every row of the scenes: the list builds only those
    // near sight.
    let mut rt = scene(name, (1440., 1200.));
    rt.update(|s, _| {
        s.computer_calls = Some(Calls::default());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 2);
    let _ = crate::gate::take_attempted();
    rt
}

fn live(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

/// The identity of the listed row `id`.
fn identity(rt: &Runtime<App>, id: &str) -> Identity {
    let held = &rt.state.data.permissions;
    let inventory = held.inventory.as_ref().expect("the list landed");
    let grant = inventory.shown().find(|grant| grant.id == id);
    grant.and_then(Grant::identity).expect("a shared row")
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    live(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn focus(rt: &mut Runtime<App>, key: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.focus(key, false));
    settle(rt, 2);
}

fn says(rt: &Runtime<App>, words: &[&str]) {
    for words in words {
        assert!(top_of(rt, words).is_some(), "{words:?} is not drawn");
    }
}

fn sent_nothing(rt: &Runtime<App>) {
    assert!(requests(rt).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

fn title(rt: &Runtime<App>) -> Option<String> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::PermissionConfirm(_)) => live(rt)
            .into_iter()
            .filter(|e| e.role == "heading")
            .find_map(|e| e.text.filter(|text| text.ends_with('?'))),
        _ => None,
    }
}

#[test]
fn a_waiting_row_a_no_and_a_stopped_row_say_so_and_offer_their_own_buttons() {
    let rt = page("permission-everywhere-page");
    says(
        &rt,
        &[
            "Needs your confirmation on this computer",
            "Confirm\u{2026}",
            "Allow again\u{2026}",
            "Not allowed",
            &format!("Stopped by \u{201c}{NO_LINE}\u{201d}"),
        ],
    );
    // The waiting row's one line also counts its computers and unfolds them.
    says(&rt, &["\u{b7} 1 of 2 confirmed"]);
    let waiting = identity(&rt, "cedar-notion");
    let fold = element(&rt, &shared::disclosure_key(PANE, &waiting));
    assert_eq!(
        fold.label.as_deref(),
        Some(
            "Needs your confirmation on this computer, 1 of 2 confirmed, \
             Notion for Cedar, collapsed"
        )
    );
    let line = top_of(&rt, "Needs your confirmation on this computer").unwrap();
    assert!(fold.rect[1] <= line && line < fold.rect[1] + fold.rect[3]);
    // One waiting row needs no line for several.
    assert!(
        !live(&rt)
            .iter()
            .any(|e| { e.key.as_deref() == Some(shared::ask_all_key(PANE).as_str()) })
    );
    let palette = &rt.state.palette;
    let ink = |words: &str| {
        let found = live(&rt)
            .into_iter()
            .find(|e| e.text.as_deref() == Some(words));
        found.expect(words).text_color.expect("words have an ink")
    };
    assert_eq!(ink("Notion"), palette.ink_3, "it doesn't read as in force");
    assert_eq!(
        ink("Needs your confirmation on this computer"),
        palette.page_warning
    );
    // A "no" offers no Revoke…; a permission that waits still does.
    let revoke = |id: &str| {
        let key = shared::review_key(PANE, &identity(&rt, id));
        live(&rt).iter().any(|e| e.key.as_deref() == Some(&key))
    };
    assert!(!revoke("no-mail-example"));
    assert!(revoke("cedar-notion"));
}

#[test]
fn the_confirmation_banner_leaves_each_card_its_computer_count_and_disclosure() {
    let mut rt = page("permission-everywhere-waiting");
    says(
        &rt,
        &[
            "4 permissions need your confirmation on this computer",
            "1 of 2 confirmed",
        ],
    );
    assert!(top_of(&rt, "Needs your confirmation on this computer").is_none());
    let waiting = identity(&rt, "cedar-notion");
    let fold = shared::disclosure_key(PANE, &waiting);
    let laptop = shared::computer_key(PANE, &waiting, "75bc40e39a2f6d18c4b7e0a3d5f1c8b2");
    let control = element(&rt, &fold);
    assert_eq!(
        control.label.as_deref(),
        Some("1 of 2 confirmed, Notion for Cedar, collapsed")
    );
    assert!(!live(&rt).iter().any(|e| e.key.as_deref() == Some(&laptop)));
    click(&mut rt, control.rect);
    settle(&mut rt, 2);
    assert!(live(&rt).iter().any(|e| e.key.as_deref() == Some(&laptop)));
    sent_nothing(&rt);
}

#[test]
fn the_keyboard_reaches_the_new_buttons_in_the_order_they_stand() {
    let mut rt = page("permission-everywhere-waiting");
    says(
        &rt,
        &[
            "4 permissions need your confirmation on this computer",
            "Confirm all\u{2026}",
        ],
    );
    let mut expected = vec![shared::ask_all_key(PANE)];
    for row in waiting_rows() {
        expected.push(shared::ask_key(PANE, &identity(&rt, &row.id)));
    }
    expected.push(shared::ask_key(PANE, &identity(&rt, "no-mail-example")));
    let top = |key: &str| element(&rt, key).rect[1];
    // The list groups by holder, so its rows need not stand as the scene
    // names them.
    expected.sort_by(|a, b| top(a).total_cmp(&top(b)));
    assert_eq!(expected[0], shared::ask_all_key(PANE));
    focus(&mut rt, &crate::holder::pane_key(PANE));
    let mut met: Vec<String> = Vec::new();
    for _ in 0..60 {
        press(&mut rt, Key::Tab);
        if let Some(at) = keyboard_at(&rt)
            && expected.contains(&at)
        {
            if met.contains(&at) {
                break;
            }
            met.push(at);
        }
    }
    assert_eq!(met, expected);
    sent_nothing(&rt);
}

#[test]
fn confirm_opens_by_return_says_every_sentence_and_sends_nothing() {
    let mut rt = page("permission-everywhere-page");
    let button = shared::ask_key(PANE, &identity(&rt, "cedar-notion"));
    assert_eq!(element(&rt, &button).role, "button");
    focus(&mut rt, &button);
    press(&mut rt, Key::Enter);
    assert_eq!(title(&rt).as_deref(), Some("Confirm this permission?"));
    says(
        &rt,
        &[
            "Cedar may use Notion",
            "studio and laptop",
            "It then counts on all of these computers.",
            computer_check::badge(),
        ],
    );
    assert_eq!(keyboard_at(&rt).as_deref(), Some(SURFACE));
    let main = element(&rt, permission_confirm::CONFIRM);
    assert_eq!(
        main.label.as_deref(),
        Some("Confirm, then verify it\u{2019}s you")
    );
    click(&mut rt, main.rect);
    settle(&mut rt, 2);
    assert!(
        title(&rt).is_some(),
        "it stays until something can be signed"
    );
    let cancel = element(&rt, permission_confirm::CANCEL).rect;
    click(&mut rt, cancel);
    settle(&mut rt, 2);
    assert_eq!(title(&rt), None);
    sent_nothing(&rt);
}

#[test]
fn confirm_all_takes_every_waiting_row() {
    let mut rt = page("permission-everywhere-waiting");
    let button = element(&rt, &shared::ask_all_key(PANE)).rect;
    click(&mut rt, button);
    settle(&mut rt, 2);
    assert_eq!(title(&rt).as_deref(), Some("Confirm 4 permissions?"));
    says(
        &rt,
        &[
            "Cedar may open example.org and everything below it",
            "Cedar may send email with Gmail to zoe@example.org",
            "Marble may open www.example.com only",
            "They then count on all of these computers.",
        ],
    );
    let close = element(&rt, permission_confirm::CANCEL).rect;
    click(&mut rt, close);
    settle(&mut rt, 2);
    assert_eq!(title(&rt), None);
    sent_nothing(&rt);
}

#[test]
fn the_dialog_says_what_left_it_and_why_a_press_came_to_nothing() {
    let rt = page("permission-everywhere-confirm-changed");
    assert_eq!(title(&rt).as_deref(), Some("Confirm 2 permissions?"));
    says(
        &rt,
        &["2 of them changed meanwhile and aren\u{2019}t in here any more."],
    );
    let rt = page("permission-everywhere-confirm-declined");
    says(&rt, &[alfonso_core::panes::approval_key::DECLINED_APPROVAL]);
    sent_nothing(&rt);
}

#[test]
fn a_stopped_row_leads_to_its_no_where_x_does_nothing() {
    let mut rt = page("permission-everywhere-page");
    let line = shared::stopped_key(PANE, &RowId::of(&identity(&rt, "cedar-mail-press")));
    let line = element(&rt, &line);
    assert_eq!(
        line.label.as_deref(),
        Some(
            format!("Stopped by \u{201c}{NO_LINE}\u{201d}: Send email with Gmail for Cedar")
                .as_str()
        )
    );
    click(&mut rt, line.rect);
    settle(&mut rt, 3);
    let reached = rt.state.palette.picked_rule;
    let card = shared::card_key(PANE, &identity(&rt, "no-mail-example"));
    // Rune eases an edge to its new colour over a few frames.
    let mut frames = 0;
    while element(&rt, &card).border_color != Some(reached) {
        assert!(frames < 120, "the row it leads to shows as reached");
        settle(&mut rt, 1);
        frames += 1;
    }
    let other = shared::card_key(PANE, &identity(&rt, "marble-docs"));
    assert_ne!(element(&rt, &other).border_color, Some(reached));
    for key in [Key::Text("x".into()), Key::Delete, Key::Backspace] {
        press(&mut rt, key);
        assert!(rt.state.windows.first().dialog.is_none());
    }
    let again = shared::ask_key(PANE, &identity(&rt, "no-mail-example"));
    focus(&mut rt, &again);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(title(&rt).as_deref(), Some("Let these Fonsos ask again?"));
    says(
        &rt,
        &[
            NO_LINE,
            "This \u{201c}no\u{201d} goes away on studio and laptop. They will ask you the next time.",
            "Allow again",
            computer_check::badge(),
        ],
    );
    sent_nothing(&rt);
}

#[test]
fn a_waiting_rows_line_unfolds_its_computers() {
    let mut rt = page("permission-everywhere-page");
    let waiting = identity(&rt, "cedar-notion");
    let fold = shared::disclosure_key(PANE, &waiting);
    let laptop = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";
    let laptop = shared::computer_key(PANE, &waiting, laptop);
    let drawn = |rt: &Runtime<App>| live(rt).iter().any(|e| e.key.as_deref() == Some(&laptop));
    assert!(!drawn(&rt));
    let rect = element(&rt, &fold).rect;
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert!(drawn(&rt));
    focus(&mut rt, &fold);
    press(&mut rt, Key::Enter);
    assert!(!drawn(&rt));
    sent_nothing(&rt);
}

#[test]
fn a_waiting_row_can_still_be_revoked_with_x() {
    let mut rt = page("permission-everywhere-page");
    focus(&mut rt, &crate::holder::pane_key(PANE));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text("x".into()));
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::PermissionReview(_))
    ));
    sent_nothing(&rt);
}
