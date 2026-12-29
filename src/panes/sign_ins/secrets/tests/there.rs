//! The sudo passwords of the person's other computers in the Secrets tab, in
//! a window whose Secrets calls are recorded: each computer has a group of its
//! own, a password there never takes the place of this computer's one of the
//! same name, and a vault without the new operation gets no request.

use super::super::there::id;
use super::super::there_scenes::{GONE, STUDIO, paired, recorded, two_computers};
use super::*;
use crate::test_support::touches::assert_group_headings_keep_clear;

const OWN: &str = "secrets-1-disclose-sudo";
const REMOVED: &str = "ON A COMPUTER THAT WAS REMOVED";
const WORKS_ON_STUDIO: &str = "Password for sudo \u{b7} works only on Mac Studio";
const CANNOT_USE: &str = "This computer can\u{2019}t use it. It\u{2019}s good on Mac Studio alone.";

/// The key of the row of the password `name` of `computer`.
fn row(computer: &str, name: &str) -> String {
    format!("secrets-1-disclose-{}", id(computer, name))
}

/// The Secrets tab listing `list`, before anybody said which computers are
/// paired.
fn listing(list: &Value) -> Runtime<App> {
    let mut rt = window(HOME);
    let sample = serde_json::json!({ "reply": list }).to_string();
    reply(&mut rt, "secret.list", &sample);
    rt
}

/// The same with Mac Studio paired.
fn listed(list: &Value) -> Runtime<App> {
    let mut rt = listing(list);
    rt.update(|s, _| paired(s, "Mac Studio"));
    wait(&mut rt, "Mac Studio's group is drawn", |rt| {
        has_words(rt, "ON MAC STUDIO")
    });
    rt
}

fn opened(rt: &Runtime<App>) -> Option<String> {
    rt.state.panes.sign_ins.secrets.opened.clone()
}

fn top(rt: &Runtime<App>, key: &str) -> f32 {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"))[1]
}

/// Before and after the vault's switch to fleet permissions, also while this
/// computer still catches up with the others.
#[test]
fn every_recorded_list_draws_the_other_computers_password_under_this_ones() {
    for fleet in [false, true] {
        let mut rt = listed(&recorded(fleet));
        let catching_up = alfonso_core::sign_ins::secrets::fleet::CATCHING_UP;
        assert_eq!(has_words(&rt, catching_up), fleet);
        assert!(has_words(&rt, "PASSWORDS FOR SUDO"));
        assert!(has_words(&rt, WORKS_ON_STUDIO));
        let studio = row(STUDIO, "sudo");
        assert!(
            top(&rt, OWN) < top(&rt, &studio),
            "this computer's come first"
        );

        // Two rows of one name: opening one leaves the other closed.
        press(&mut rt, &studio);
        wait(&mut rt, "the password opened", |rt| {
            has_words(rt, CANNOT_USE)
        });
        assert_eq!(opened(&rt), Some(id(STUDIO, "sudo")));
        assert!(has_words(&rt, "For sudo as root"));
        assert!(
            rect_of(&rt, detail::DELETE).is_none(),
            "this vault has not offered deletion for another computer"
        );
        press(&mut rt, OWN);
        wait(&mut rt, "this computer's own opened instead", |rt| {
            !has_words(rt, CANNOT_USE) && rect_of(rt, detail::DELETE).is_some()
        });
        assert_eq!(opened(&rt).as_deref(), Some("sudo"));
        quiet("opening a row sends nothing");
    }
}

/// A computer is called removed only once the paired ones are known, since
/// its password may still be in use.
#[test]
fn a_computer_nobody_knows_is_called_removed_once_the_paired_ones_are_known() {
    let mut rt = listing(&two_computers(false, "sudo"));
    wait(&mut rt, "both groups are drawn", |rt| {
        has_words(rt, "ON ANOTHER COMPUTER")
    });
    assert!(!has_words(&rt, REMOVED));
    rt.update(|s, _| paired(s, "Mac Studio"));
    wait(&mut rt, "each has its own words", |rt| {
        has_words(rt, "ON MAC STUDIO") && has_words(rt, REMOVED)
    });
    assert!(!has_words(&rt, "ON ANOTHER COMPUTER"));
    assert!(top(&rt, &row(STUDIO, "sudo")) < top(&rt, &row(GONE, "sudo")));
    press(&mut rt, &row(GONE, "sudo"));
    wait(&mut rt, "it says that it is of no use here", |rt| {
        has_words(
            rt,
            "This computer can\u{2019}t use it. It\u{2019}s good only on a computer that was removed.",
        )
    });
}

#[test]
fn the_search_finds_them_by_computer_by_name_and_by_sudo() {
    let mut rt = listed(&two_computers(false, "maintenance"));
    let shown = |rt: &Runtime<App>| {
        [
            rect_of(rt, OWN).is_some(),
            rect_of(rt, &row(STUDIO, "maintenance")).is_some(),
            rect_of(rt, &row(GONE, "sudo")).is_some(),
        ]
    };
    for (typed, found) in [
        ("mac studio", [false, true, false]),
        ("maint", [false, true, false]),
        ("removed", [false, false, true]),
        ("sudo", [true, true, true]),
    ] {
        rt.update(|s, _| s.panes.sign_ins.secrets.search = TextEdit::new(typed));
        wait(&mut rt, typed, |rt| shown(rt) == found);
    }
    rt.update(|s, _| s.panes.sign_ins.secrets.search = TextEdit::new("nowhere"));
    wait(&mut rt, "nothing is found", |rt| {
        has_words(rt, "No secrets match \u{201c}nowhere\u{201d}")
    });
}

/// Tab goes from this computer's row to the other computer's, and Return
/// opens and closes it.
#[test]
fn the_keyboard_opens_and_closes_them_as_this_computers_rows() {
    let mut rt = listed(&recorded(false));
    let studio = row(STUDIO, "sudo");
    rt.update(|_, tx| crate::ui::focus(tx, OWN));
    rt.frame(0.);
    key(&mut rt, Key::Tab);
    let focused = |rt: &Runtime<App>| {
        let mut elements = rt.elements().into_iter();
        elements
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    };
    assert_eq!(focused(&rt).as_deref(), Some(studio.as_str()));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened it", |rt| has_words(rt, CANNOT_USE));
    assert_eq!(focused(&rt).as_deref(), Some(studio.as_str()));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return closed it", |rt| !has_words(rt, CANNOT_USE));
    quiet("the keyboard sent nothing");
}

/// This computer has no secret of its own: the page says so and still lists
/// what the others have.
#[test]
fn a_computer_without_secrets_still_lists_the_others() {
    let mut list = recorded(false);
    list["secrets"] = serde_json::json!([]);
    let rt = listed(&list);
    assert!(has_words(&rt, alfonso_core::sign_ins::secrets::EMPTY));
    assert!(has_words(&rt, WORKS_ON_STUDIO));
}

/// The vault was restored onto this computer, with a sudo password that was
/// kept on the earlier one alone: the row says so once, offers to delete it as
/// any own secret, and doesn't offer the other computers.
#[test]
fn an_own_password_that_works_elsewhere_can_only_be_deleted() {
    let words = "This password belongs to another computer and can\u{2019}t be used here. Delete it and store it again.";
    let mut list = recorded(false);
    let members = list["secrets"][0].as_object_mut().unwrap();
    members.remove("sync");
    members.insert("state".into(), "corrupt".into());
    members.insert("unusable_reason".into(), "other_computer".into());
    members.insert("this_computer_only".into(), true.into());
    let mut rt = listed(&list);
    rt.update(|s, _| crate::panes::sign_ins::sync_setting::picture(s, Some(true)));
    press(&mut rt, OWN);
    wait(&mut rt, "the row opened", |rt| {
        rect_of(rt, detail::DELETE).is_some()
    });
    let said = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count();
    assert_eq!(said, 1);
    assert!(!has_words(&rt, alfonso_core::sign_ins::secrets::CORRUPT));
    assert!(rect_of(&rt, &detail::mark_key("sudo")).is_none());
    let mark = alfonso_core::sign_ins::this_computer_only::MARK;
    assert!(!has_words(&rt, mark));
    press(&mut rt, detail::DELETE);
    REQUESTS.with_borrow(|requests| {
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].1["method"], "secret.delete");
        assert_eq!(requests[0].1["params"], serde_json::json!({"name": "sudo"}));
    });
}

#[test]
fn a_vault_without_the_declaration_gets_no_delete_button() {
    let rt = scene_window("secrets-there-opened");
    assert!(has_words(&rt, CANNOT_USE));
    assert!(rect_of(&rt, detail::DELETE).is_none());
    assert!(rect_of(&rt, draw::CONFIRM).is_none());
    assert!(rt.state.panes.sign_ins.secrets.question.is_none());
    assert!(!rt.state.panes.sign_ins.secrets.busy);
}

#[test]
fn the_other_computers_headings_keep_clear_of_their_rows() {
    // As `scene_window` draws it, and narrow enough for the rows to stack.
    for name in ["secrets-there", "secrets-there-narrow"] {
        let rt = scene_window(name);
        assert_group_headings_keep_clear(&rt, (1250., 960.), name, |_| true);
    }
}
