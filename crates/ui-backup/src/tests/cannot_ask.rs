//! Refusals that say this computer can't ask "Verify it's you": Set up… stands
//! under them where the service can set that up. What was chosen or typed stays
//! through it, and once the computer can ask the refusal goes with nothing sent
//! again.

use alfonso_core::panes::setup::operator_prompt::BUTTON;
use alfonso_desktop::test_support::{names, verify_set_up, visit_setup_sheet};
use alfonso_desktop::ui::setup_offer::show_as_required;
use rune::TextEdit;

use super::*;

const COMPUTER: &str = "00000000000000000000000000000001";
const RESTORE: &str = "backup-dialog-restore-setup-operator-prompt";

fn unavailable(reason: &str) -> CallError {
    CallError::Module(subc_protocol::ErrorBody {
        code: "operator_presence_unavailable".into(),
        message: "engram's own words".into(),
        detail: Some(json!({"reason": reason})),
    })
}

fn press(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| gate_later(s, 1.));
    rt.frame(1.);
    let at = boxed(rt, id).unwrap_or_else(|| panic!("{id} is drawn"));
    click(rt, at);
    settle(rt, 3);
}

/// The restore dialog of the sample's one part, refused for `reason`.
fn restore_refused(engram: &Engram, reason: &str) -> Runtime<App> {
    let mut rt = live(engram);
    rt.update(|s, tx| {
        show_as_required(s);
        super::super::open_point(s, tx.window_key(), COMPUTER, 1);
    });
    until(&mut rt, |rt| boxed(rt, "button:restore:0").is_some());
    press(&mut rt, "button:restore:0");
    until(&mut rt, |rt| boxed(rt, "button:restore").is_some());
    engram.answer(Err(unavailable(reason)));
    press(&mut rt, "button:restore");
    until(&mut rt, |rt| {
        rt.state
            .data
            .backup
            .start
            .as_ref()
            .is_some_and(|start| !start.out)
    });
    settle(&mut rt, 2);
    rt
}

#[test]
fn backup_restore_keeps_its_folder_through_set_up_and_waits_for_another_press() {
    let engram = Engram::default();
    let mut rt = restore_refused(&engram, "setup_required");
    assert_shows(&rt, &[CANNOT, BUTTON]);
    visit_setup_sheet(&mut rt, RESTORE);
    assert!(shows(&rt, &restored_shown()));
    let sent = engram.sent(Op::BackupRestoreStart);
    assert_eq!(sent.len(), 1);
    rt.update(|s, tx| {
        tx.focus(RESTORE, true);
        verify_set_up(s);
    });
    until(&mut rt, |rt| rect_of(rt, RESTORE).is_none());
    settle(&mut rt, 5);
    // The dialog as before the press, and the keyboard on its Restore….
    assert!(shows(&rt, &restored_shown()));
    assert!(!shows(&rt, BUTTON));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("backup-dialog-restore"));
    assert_eq!(engram.sent(Op::BackupRestoreStart).len(), 1);
    engram.answer(Ok(reply("restore-start")));
    press(&mut rt, "button:restore");
    until(&mut rt, |rt| boxed(rt, "job").is_some());
    let again = engram.sent(Op::BackupRestoreStart);
    assert_eq!(again.len(), 2);
    assert_eq!(again[1]["targetRoot"], sent[0]["targetRoot"]);
    assert_ne!(again[1]["requestKey"], sent[0]["requestKey"]);
}

/// A check nobody answered, or a no, is no reason to set anything up, and it
/// stays said when the service's word changes.
#[test]
fn backup_restore_that_timed_out_or_was_declined_offers_no_set_up() {
    for reason in ["timeout", "declined"] {
        let engram = Engram::default();
        let mut rt = restore_refused(&engram, reason);
        let words = "Verify it\u{2019}s you couldn\u{2019}t be shown, so nothing was restored.";
        assert_shows(&rt, &[words]);
        assert_eq!(rect_of(&rt, RESTORE), None, "{reason}");
        rt.update(|s, _| verify_set_up(s));
        settle(&mut rt, 5);
        assert_shows(&rt, &[words]);
    }
}

/// Without that setup in the service the words stay as they were, with its
/// advice after them.
#[test]
fn backup_a_refusal_the_service_cannot_mend_has_its_advice_and_no_button() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        scenes::cannot_ask(s, "delete");
        verify_set_up(s);
    });
    until(&mut rt, |rt| boxed(rt, "delete-box").is_some());
    let write = rt.state.data.backup.delete.as_ref().unwrap().write.clone();
    let words = write.unwrap().failure.unwrap();
    assert!(
        words.starts_with("Verify it\u{2019}s you couldn\u{2019}t be shown"),
        "{words}"
    );
    assert!(!shows(&rt, BUTTON));
}

/// Everything the page has refused goes together, and nothing else with it.
#[test]
fn backup_every_refusal_goes_once_this_computer_can_ask() {
    for (what, control) in [
        ("pause", "toggle"),
        ("cancel", "job-button:cancel"),
        ("delete", "delete-confirm"),
        ("older", "older-confirm"),
        ("export", "export-confirm"),
        ("limit", "limit-save"),
        ("move", "recovery"),
        ("remove", "finish-removal-66666666666666666666666666666666"),
    ] {
        // Tall enough for the last card of the right column.
        let mut rt = window_of((1400., 1300.));
        rt.update(move |s, _| {
            scenes::cannot_ask(s, what);
            settle_gate(s, FIRST);
        });
        until(&mut rt, |rt| boxed(rt, "head").is_some());
        settle(&mut rt, 3);
        let control = format!("backup-{}-{control}", pane(&rt));
        let set_up = format!("{control}-setup-operator-prompt");
        assert!(
            rect_of(&rt, &set_up).is_some(),
            "{what} offers no Set up\u{2026}"
        );
        // It is said once, and nothing beside it says that the computer asks.
        assert_shows(&rt, &[CANNOT]);
        assert!(!names::says(&rt, "couldn\u{2019}t be shown"), "{what}");
        assert!(
            !shows(&rt, alfonso_core::panes::backup::ASKS_CHECK),
            "{what}"
        );
        visit_setup_sheet(&mut rt, &set_up);
        let to = set_up.clone();
        rt.update(move |s, tx| {
            tx.focus(to, true);
            verify_set_up(s);
        });
        until(&mut rt, |rt| rect_of(rt, &set_up).is_none());
        settle(&mut rt, 4);
        assert!(!shows(&rt, BUTTON), "{what}");
        assert!(!shows(&rt, CANNOT), "{what}");
        // The box, the field and the row stand, with the button to press again.
        assert!(rect_of(&rt, &control).is_some(), "{what} lost its button");
        assert_eq!(keyboard_at(&rt), Some(control), "{what}");
        if what == "limit" {
            let field = own(&rt.state, FIRST).limit.as_ref().unwrap();
            assert_eq!(field.text, "5");
        }
    }
}

/// The limit typed stands through the setup, and only another press sends it.
#[test]
fn backup_the_limit_typed_stays_and_is_sent_again_only_by_the_person() {
    let engram = Engram::default();
    let mut rt = live(&engram);
    rt.update(|s, _| {
        show_as_required(s);
        own_mut(s, FIRST).limit = Some(TextEdit::new("0.5"));
    });
    settle(&mut rt, 2);
    engram.answer(Err(unavailable("setup_required")));
    press(&mut rt, "button:limit-save");
    let set_up = format!("backup-{}-limit-save-setup-operator-prompt", pane(&rt));
    until(&mut rt, |rt| rect_of(rt, &set_up).is_some());
    visit_setup_sheet(&mut rt, &set_up);
    rt.update(|s, _| verify_set_up(s));
    until(&mut rt, |rt| rect_of(rt, &set_up).is_none());
    settle(&mut rt, 5);
    assert_eq!(engram.sent(Op::BackupQuotaSet).len(), 1);
    engram.answer(Ok(scenes::v5_reply("quota-lower")));
    press(&mut rt, "button:limit-save");
    until(&mut rt, |rt| boxed(rt, "limit-field").is_none());
    assert_eq!(
        engram.sent(Op::BackupQuotaSet),
        [
            json!({"quotaBytes": 500_000_000}),
            json!({"quotaBytes": 500_000_000})
        ]
    );
}

/// A refused export whose restore point is replaced stands on the page without
/// its box, still with Set up….
#[test]
fn backup_an_export_refused_before_its_point_was_replaced_keeps_set_up() {
    let engram = Engram::default();
    let listed = |id: &str| {
        json!({"result": {"items": [{
            "computer": COMPUTER, "thisComputer": true, "generation": 1,
            "manifestId": id, "capturedAt": scenes::SAMPLED, "state": "kept"
        }]}})
    };
    *engram.point_reply.lock().unwrap() = Some(listed("first-backup"));
    let mut rt = live(&engram);
    rt.update(|s, tx| {
        show_as_required(s);
        super::super::open_point(s, tx.window_key(), COMPUTER, 1);
    });
    until(&mut rt, |rt| boxed(rt, "button:export").is_some());
    press(&mut rt, "button:export");
    until(&mut rt, |rt| boxed(rt, "button:export-confirm").is_some());
    engram.answer(Err(unavailable("setup_required")));
    press(&mut rt, "button:export-confirm");
    until(&mut rt, |rt| shows(rt, BUTTON));
    *engram.point_reply.lock().unwrap() = Some(listed("next-backup"));
    rt.update(|s, _| {
        let mut overview = s.data.backup.overview.clone().unwrap();
        overview.used_bytes = Some(overview.used_bytes.unwrap_or_default() + 1);
        deliver_for_test(s, Event::Overview(overview));
    });
    until(&mut rt, |rt| boxed(rt, "opened").is_none());
    let page = pane_key(pane(&rt));
    let set_up = format!("{page}-setup-operator-prompt");
    until(&mut rt, |rt| rect_of(rt, &set_up).is_some());
    tab::enter(&mut rt);
    assert_eq!(
        tab::press(&mut rt, Key::Tab),
        format!("backup-{}-toggle", pane(&rt))
    );
    assert_eq!(tab::press(&mut rt, Key::Tab), set_up);
    visit_setup_sheet(&mut rt, &set_up);
    let to = set_up.clone();
    rt.update(move |s, tx| {
        tx.focus(to, true);
        verify_set_up(s);
    });
    until(&mut rt, |rt| rect_of(rt, &set_up).is_none());
    settle(&mut rt, 3);
    assert_eq!(keyboard_at(&rt), Some(page));
    assert_eq!(engram.sent(Op::BackupExportStart).len(), 1);
}

const TURN_ON: &str = "button:setup-turn-on-setup-operator-prompt";
const CANNOT: &str =
    "This computer can\u{2019}t ask you to verify it\u{2019}s you, so nothing was changed.";

/// The card that turns on backup says it once, with Set up…, and no more once
/// this computer can ask, also when engram repeats how the last try ended.
#[test]
fn backup_the_setup_card_offers_set_up_and_forgets_that_try() {
    let ended = |key: &str| {
        json!({"state": "off", "sentence": "Backup is off on this computer.", "setup": {
            "state": "off", "invitation": "invited", "reason": "nobody_can_confirm",
            "requestKey": key,
        }})
    };
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        scenes::setup::show(s, "off");
        show_as_required(s);
        settle_gate(s, FIRST);
        notice(s, ended("first"));
    });
    until(&mut rt, |rt| rect_of(rt, TURN_ON).is_some());
    assert_shows(&rt, &[CANNOT, BUTTON]);
    assert!(!names::says(&rt, "Nothing here can check"));
    rt.update(|s, tx| {
        own_mut(s, tx.window_key()).setup_choice.limit =
            alfonso_core::panes::backup::setup::Limit::Ten;
    });
    visit_setup_sheet(&mut rt, TURN_ON);
    rt.update(|s, tx| {
        tx.focus(TURN_ON, true);
        verify_set_up(s);
    });
    until(&mut rt, |rt| rect_of(rt, TURN_ON).is_none());
    rt.update(move |s, _| notice(s, ended("first")));
    settle(&mut rt, 4);
    assert!(!names::says(&rt, "verify it\u{2019}s you, so nothing"));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("button:setup-turn-on"));
    let limit = own(&rt.state, FIRST).setup_choice.limit;
    assert_eq!(limit, alfonso_core::panes::backup::setup::Limit::Ten);
    // The next try can end the same way, and says so.
    rt.update(move |s, _| {
        show_as_required(s);
        notice(s, ended("second"));
    });
    until(&mut rt, |rt| shows(rt, CANNOT));
}

/// A copied computer's card has it too. A paired computer's card keeps its
/// words: nothing of that computer is set up from here.
#[test]
fn backup_only_this_computers_card_offers_set_up() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        scenes::setup::show(s, "copied-nobody-can-confirm");
        show_as_required(s);
    });
    until(&mut rt, |rt| shows(rt, BUTTON));
    assert_shows(&rt, &[CANNOT]);
    let own = "button:setup-own-backup-setup-operator-prompt";
    assert!(rect_of(&rt, own).is_some());

    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        scenes::setup::show(s, "other-dialog");
        show_as_required(s);
        let peer = s.data.backup.peers.values_mut().next().unwrap();
        let mut setup = peer.standing.setup().unwrap().clone();
        setup.reason = Some(alfonso_core::panes::backup::setup::Reason::NobodyCanConfirm);
        peer.standing.notice(Some(setup));
    });
    until(&mut rt, |rt| {
        names::says(rt, "Nothing here can check that it\u{2019}s you.")
    });
    assert!(!shows(&rt, BUTTON));
}
