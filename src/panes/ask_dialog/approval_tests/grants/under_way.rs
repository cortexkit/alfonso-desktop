//! A vault card's grant when the app closes between its two writes, seen from
//! a second app over the same folder.

use super::*;
use crate::approvals_under_way::folder::Folder;

/// The card open in an app that keeps its approvals in `folder`.
fn started(folder: &Folder) -> (Runtime<App>, String, Wire, VaultLog) {
    let (mut rt, id, ordinary) = window(ApprovalScene::Vault, true);
    let starts = folder.starts();
    rt.update(move |s, _| {
        s.test_clock = Some(Rc::new(std::cell::Cell::new(s.model.now)));
        starts(s);
    });
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    (rt, id, ordinary, log)
}

fn neither_answer(rt: &Runtime<App>) -> bool {
    [grant_index(rt), decline_index(rt)]
        .into_iter()
        .all(|option| rect_of(rt, &send::option_key(option)).is_none())
}

fn button(rt: &Runtime<App>) -> Option<String> {
    let shown = rt.elements().into_iter();
    let mut shown = shown.filter(|e| !e.exiting && e.key.as_deref() == Some(VAULT_RETRY));
    shown.next()?.label
}

/// Leaves an app that closed after `granted`, or before the vault answered,
/// and returns what it had sent.
fn closed(folder: &Folder, granted: bool) -> Vec<(Op, Vec<u8>)> {
    let (mut rt, _, _, log) = started(folder);
    let request = first_request(&rt);
    grant(&mut rt);
    if granted {
        vault_reply(&mut rt, &log, grant_reply(&request));
    }
    let sent = log.borrow().sent.clone();
    assert_eq!(sent.len(), 1 + usize::from(granted));
    sent
}

#[test]
fn a_vault_card_goes_on_after_a_start_with_one_press_of_one_button() {
    for granted in [false, true] {
        let folder = Folder::new(&format!("vault-{granted}"));
        let sent = closed(&folder, granted);
        let stage = if granted { "granted" } else { "asked" };
        assert_eq!(folder.stage().as_deref(), Some(stage));

        let (mut rt, id, ordinary, log) = started(&folder);
        assert!(neither_answer(&rt), "{stage}");
        let words = if granted {
            "Send the answer again"
        } else {
            "Try again"
        };
        assert_eq!(button(&rt).as_deref(), Some(words));
        let _ = crate::gate::take_authorized();
        grant(&mut rt);
        let decline = rules::option_number(decline_index(&rt));
        number(&mut rt, &decline);
        number(&mut rt, &decline);
        assert!(log.borrow().sent.is_empty() && ordinary.borrow().is_empty());
        assert!(crate::gate::take_authorized().is_empty());

        let option = opened(&rt).taken.options[grant_index(&rt)].clone();
        hit(&mut rt, VAULT_RETRY, 0.);
        assert_eq!(
            crate::gate::take_authorized(),
            [approval::operation(&id, &option.label)],
            "one press, the card's Allow"
        );
        if !granted {
            assert_eq!(log.borrow().sent, sent, "the same bytes");
            // The pressed button keeps its place, and takes no second press.
            assert_eq!(button(&rt).as_deref(), Some(words));
            hit(&mut rt, VAULT_RETRY, 0.);
            assert!(crate::gate::take_authorized().is_empty());
            assert_eq!(log.borrow().sent, sent, "one question at a time");
            let request = first_request(&rt);
            vault_reply(&mut rt, &log, grant_reply(&request));
        }
        {
            let log = log.borrow();
            let (op, answer) = log.sent.last().unwrap();
            assert_eq!(*op, Op::ConsentAnswer);
            let answer: Value = serde_json::from_slice(answer).unwrap();
            assert_eq!(
                answer["params"],
                json!({
                    "choiceId": "allow",
                    "clientFeatures": ["secret-use-approval"],
                    "elicitationId": id,
                })
            );
            if granted {
                assert_eq!(log.sent, sent[1..], "the answer alone");
            }
        }
        assert_eq!(folder.stage().as_deref(), Some("granted"));
        vault_reply(&mut rt, &log, Ok(br#"{"ok":true}"#.to_vec()));
        assert!(rt.state.windows.first().dialog.is_none());
        assert_eq!(folder.stage(), None, "the answer arrived");
    }
}

/// An entry another program wrote for a card nobody pressed offers Try again,
/// and that is all: the vault, which never granted the request, says no. No
/// answer goes, and the card has both of its answers again.
#[test]
fn a_planted_entry_grants_nothing_and_leaves_the_card_as_it_was() {
    let folder = Folder::new("vault-planted");
    closed(&folder, false);
    let entries = folder.entries();
    let planted = Folder::new("vault-planted-elsewhere");
    planted.plant(&entries);
    let (mut rt, _, ordinary, log) = started(&planted);
    let request = first_request(&rt);
    assert_eq!(button(&rt).as_deref(), Some("Try again"));
    hit(&mut rt, VAULT_RETRY, 0.);
    let no = json!({"results": [
        {"request_id": request, "outcome": "refused", "code": "approval_invalid"}
    ]});
    vault_reply(&mut rt, &log, Ok(serde_json::to_vec(&no).unwrap()));
    assert!(top_of(&rt, "Nothing was allowed. Allow it again.").is_some());
    assert_eq!(button(&rt), None);
    assert!(rect_of(&rt, &send::option_key(grant_index(&rt))).is_some());
    assert!(rect_of(&rt, &send::option_key(decline_index(&rt))).is_some());
    assert_eq!(vault_ops(&log), [Op::VaultSecretApprove]);
    assert!(ordinary.borrow().is_empty());
    assert_eq!(planted.stage(), None);
    grant(&mut rt);
    let sent = &log.borrow().sent;
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0].1, sent[1].1, "a new envelope");
}

/// A file that can't be read holds nothing, and the next grant is kept again.
/// The start's own check sets it aside, as it does every file's
/// (`state::saved_files`).
#[test]
fn an_unreadable_file_leaves_the_card_as_any_other() {
    let folder = Folder::new("vault-unreadable");
    let file = folder.path().join(alfonso_core::approvals_under_way::FILE);
    std::fs::write(&file, "[{half").unwrap();
    let (mut rt, _, _, _log) = started(&folder);
    assert!(!neither_answer(&rt) && button(&rt).is_none());
    grant(&mut rt);
    assert_eq!(folder.stage().as_deref(), Some("asked"));
}

/// Only the person's own window reads the file or writes it. One that only
/// looks leaves even an entry past its time where it is.
#[test]
fn a_window_that_only_looks_neither_reads_nor_writes_the_file() {
    let folder = Folder::new("vault-looks");
    closed(&folder, false);
    let mut entry = folder.entries().remove(0);
    entry["until"] = json!(1);
    folder.plant(std::slice::from_ref(&entry));
    let start = |looks_only| {
        App::with_config(
            crate::state::Options::default(),
            Some(folder.path()),
            looks_only,
        )
    };
    let app = start(true);
    app.saves.wait(std::time::Duration::from_secs(20));
    assert_eq!(folder.entries(), [entry]);
    let app = start(false);
    app.saves.wait(std::time::Duration::from_secs(20));
    assert!(
        folder.entries().is_empty(),
        "the person's own window tidies it"
    );
}
