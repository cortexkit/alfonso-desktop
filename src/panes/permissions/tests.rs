use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, land, requests};
use crate::screen_tests::{click, recessed, rect_of, settle, top_of, window_of};
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::Recorder;
use alfonso_core::gate::{Gate, Press};
use alfonso_core::model::Source;
use alfonso_core::wire::permissions::{Inventory, InventoryRead, inventory};
use alfonso_core::wire::{Link, Op};
use rune::accesskit::Action;
use rune::{PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;
use subc_client_rs::CallError;

mod catalog_state;

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// What Approvals' recorded answer says a removal waits for while an email
/// of the rule is still with Apple Mail.
pub(super) const WAITS: &str = "The rule is removed. Apple Mail may still finish an email or draft \
                                that was already handed to it.";

/// What the computer check says for an ordinary permission's Revoke.
pub(crate) const SUMMARY: &str = "Revoke the selected permission";

/// Has the window's computer checks go to a recorded connection, linked
/// and on epoch 8, and forgets what the gate saw until then.
pub(crate) fn record_checks(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        // A linked window reads the account's device approvals at once.
        // One read just landed keeps that read, which no test here is
        // about, out of the recorded requests.
        s.data.device_approvals.begin_read();
        s.data
            .device_approvals
            .landed(Ok((Vec::new().into(), Vec::new())));
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
}

/// Gives the window a connection that takes queued changes, as a live
/// window's does, so a test can land several between two polls.
pub(crate) fn connect(rt: &mut Runtime<App>) -> LinkControl {
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    settle(rt, 3);
    assert!(rt.state.data.link.is_connected());
    link
}

/// Queues a change from the connection; the window's next poll takes it.
pub(crate) fn queue(
    rt: &Runtime<App>,
    change: impl FnOnce(&mut crate::source::Data) + Send + 'static,
) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

pub(crate) fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

/// Each check's words and whether its answer may stand for later actions,
/// as the connection was given them.
pub(crate) fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    recorder(rt)
        .asks
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

/// The kind of each press that passed the gate for a write since the last
/// call.
pub(crate) fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

/// Each line said, with the window that said it.
pub(crate) fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

pub(crate) fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
pub(crate) fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    recorder(rt).asks[at].answer(outcome, now)
}

/// The last check asked said `summary` and passed nothing at the gate
/// before its answer; this confirms it and draws the frame that takes the
/// answer.
pub(crate) fn confirm_last(rt: &mut Runtime<App>, summary: &str) {
    let asked = summaries(rt);
    assert_eq!(
        asked.last(),
        Some(&(summary.to_owned(), false)),
        "the press asked {asked:?}"
    );
    assert_eq!(
        crate::gate::take_attempted(),
        [],
        "the gate was asked before the check was confirmed"
    );
    assert_eq!(crate::gate::take_authorized(), []);
    assert!(answer(rt, asked.len() - 1, confirmed()));
    rt.frame(0.);
    assert_eq!(admitted(rt), [Press::Assistive]);
}

/// A key with its physical key behind it, as the person's own keyboard
/// gives it, and its release.
pub(crate) fn hardware_key(rt: &mut Runtime<App>, key: Key, code: PhysicalKeyCode) {
    let event = KeyEvent {
        key,
        mods: Mods::default(),
    };
    rt.key_with(event.clone(), code, None);
    rt.frame(0.);
    rt.physical_key_input(
        PhysicalInput::Key {
            key: code,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: false,
            repeat: false,
        },
        event,
        None,
    );
    rt.frame(0.);
}

#[test]
fn permissions_draw_the_pinned_inventory_and_the_fold_limits_the_cursor() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_permission_readings(s);
        crate::pane_outside(s, Component::Permissions);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    assert!(recessed(&rt, 2));
    let missing = top_of(
        &rt,
        "Service Connections couldn’t be read, so its permissions aren’t shown.",
    )
    .unwrap();
    assert!(missing < top_of(&rt, "Dangerous").unwrap());
    assert!(top_of(&rt, "Given to workers · 1").is_some());
    assert!(
        rect_of(&rt, "permission-2-4").is_none(),
        "the worker starts folded"
    );
    assert!(
        rt.elements().iter().any(|e| {
            e.key.as_deref() == Some("permission-revoke-2-0")
                && e.role == "button"
                && e.label.as_deref().is_some_and(|label| {
                    label.starts_with("Revoke: ") && label.len() > "Revoke: ".len()
                })
        }),
        "every revoke says what it takes back"
    );
    let reached = |rt: &Runtime<App>, index| {
        let key = super::cards::face_key(&format!("permission-2-{index}"));
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&key) && e.fill.a > 0.01)
    };
    let wait_for_highlight = |rt: &mut Runtime<App>, index, expected| {
        // The highlight eases in or out when a key changes the selection.
        for _ in 0..90 {
            if reached(rt, index) == expected {
                return;
            }
            rt.frame(1. / 60.);
        }
        assert_eq!(
            reached(rt, index),
            expected,
            "highlight on permission {index}"
        );
    };
    for (key, index) in [
        (Key::Down, 0),
        (Key::Text("j".into()), 1),
        (Key::Right, 2),
        (Key::Text("l".into()), 3),
        (Key::Left, 2),
        (Key::Text("h".into()), 1),
        (Key::Up, 0),
        (Key::End, 3),
        (Key::Text("k".into()), 2),
        (Key::Home, 0),
    ] {
        press(&mut rt, key);
        wait_for_highlight(&mut rt, index, true);
    }
    press(&mut rt, Key::Text("e".into()));
    wait_for_highlight(&mut rt, 0, false);
    assert!(rect_of(&rt, "permission-2-4").is_some());
    press(&mut rt, Key::End);
    wait_for_highlight(&mut rt, 4, true);
    press(&mut rt, Key::Home);
    let fold = rect_of(&rt, "permission-workers-2").unwrap();
    click(&mut rt, fold);
    assert!(
        rect_of(&rt, "permission-2-4").is_none(),
        "the heading is also a pointer control"
    );
    assert_eq!(
        rt.state.windows.first().panes.permissions.cursor.get(&2),
        Some(&Some(0)),
        "the pointer fold leaves the cursor where it was"
    );
    wait_for_highlight(&mut rt, 0, false);
}

/// The pinned list in the pane alone, holding the keyboard, with requests
/// recorded, an open gate, and the computer check on a recorded connection.
fn with_revoke() -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_permission_readings(s);
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    record_checks(&mut rt);
    rt
}

fn revoke_request(id: &str) -> (Op, serde_json::Value) {
    (
        Op::PermissionsRevoke,
        json!({"method":"permissions.revoke", "params":{"id":id,"module":"cerebellum"}}),
    )
}

#[test]
fn permissions_removal_note_is_reviewed_before_an_ordinary_revoke() {
    for changed in [false, true] {
        let mut rt = with_revoke();
        let agent = rt.state.model.agents[0].id.clone();
        let mut list = super::scenes::note_list(&agent);
        rt.update(|s, _| s.data.apply_permission_inventory(inventory(&list)));
        press(&mut rt, Key::Home);
        press(&mut rt, Key::Delete);
        for _ in 0..120 {
            if top_of(&rt, super::scenes::REMOVAL_NOTE).is_some() {
                break;
            }
            rt.frame(1. / 60.);
        }
        assert!(top_of(&rt, super::scenes::REMOVAL_NOTE).is_some());
        assert!(top_of(&rt, rules::ON_ALL_COMPUTERS).is_none());
        assert!(requests(&rt).is_empty());
        let Some(crate::dialog::Dialog::PermissionNote(review)) =
            rt.state.windows.first().dialog.as_ref()
        else {
            panic!("the ordinary row opened a note review");
        };
        let button = crate::dialog::permission_review::revoke_key(review.serial(), 0);
        let rect = rect_of(&rt, &button).expect("Revoke in the question");
        if changed {
            list["version"] = json!("changed-note");
            list["modules"][0]["grants"][0]["removal_note"] = json!("A different consequence.");
            rt.update(|s, _| s.data.apply_permission_inventory(inventory(&list)));
            for _ in 0..120 {
                if top_of(&rt, rules::INVALIDATED).is_some() {
                    break;
                }
                rt.frame(1. / 60.);
            }
            assert!(!rt.accessibility_action(&button, Action::Click, None));
            assert!(requests(&rt).is_empty());
            assert!(top_of(&rt, rules::INVALIDATED).is_some());
        } else {
            click(&mut rt, rect);
            settle(&mut rt, 2);
            assert_eq!(
                requests(&rt),
                [(
                    Op::PermissionsRevoke,
                    json!({"method":"permissions.revoke", "params":{"id":"team-rules-example", "module":"team-rules"}})
                )]
            );
        }
    }
}

#[test]
fn permissions_installed_module_denial_names_the_id_before_removing_the_block() {
    let mut rt = with_revoke();
    let list = super::scenes::installed_module_list();
    rt.update(|s, _| s.data.apply_permission_inventory(inventory(&list)));
    press(&mut rt, Key::End);
    press(&mut rt, Key::Delete);
    let name = "For: Key Guard (key-guard), a module you installed";
    for _ in 0..120 {
        if top_of(&rt, name).is_some() {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(top_of(&rt, name).is_some());
    assert!(requests(&rt).is_empty());
    let Some(crate::dialog::Dialog::PermissionNote(review)) =
        rt.state.windows.first().dialog.as_ref()
    else {
        panic!("the denied permission opened a question");
    };
    let key = crate::dialog::permission_review::revoke_key(review.serial(), 0);
    let button = rect_of(&rt, &key).expect("Remove rule in the question");
    click(&mut rt, button);
    assert_eq!(
        requests(&rt),
        [(
            Op::PermissionsRevoke,
            json!({"method":"permissions.revoke", "params":{"id":"chat-key-guard-deny", "module":"prefrontal"}})
        )]
    );
}

/// The provider's words stand on the row as they came, and the row can still
/// be removed.
#[test]
fn a_module_that_does_not_work_in_the_chats_says_so_on_its_row() {
    let mut rt = with_revoke();
    let list = super::scenes::module_problem_list();
    rt.update(|s, _| s.data.apply_permission_inventory(inventory(&list)));
    rt.frame(1. / 60.);
    let words = list["modules"][0]["grants"][0]["problem"]["text"]
        .as_str()
        .unwrap();
    assert!(top_of(&rt, words).is_some());
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Delete);
    rt.frame(1. / 60.);
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::PermissionNote(_))
    ));
}

#[test]
fn a_failed_device_check_keeps_the_mail_block_and_refreshes_once() {
    let mut rt = with_revoke();
    let agent = rt.state.model.agents[0].id.clone();
    let holder = json!({"kind":"agent","agent_id":agent});
    let page = json!({"version":"apple-deny", "modules":[{"module":"cerebellum","status":"ok","grants":[
        {"module":"cerebellum","id":"apple-mail-deny","effect":"deny","holder":holder,"subject_label":"Block email","scope_label":"Block email from this account","granted_at_ms":10000},
        {"module":"cerebellum","id":"apple-mail-allow","holder":holder,"subject_label":"Send email","scope_label":"Send email from this account","granted_at_ms":5000}
    ]}]});
    rt.update(|s, _| {
        assert!(
            s.data
                .permissions
                .apply_read(alfonso_core::wire::permissions::inventory(&page))
        );
    });
    settle(&mut rt, 4);
    let held = &rt.state.data.permissions;
    let at = (0..2)
        .find(|i| {
            rules::picked(held, None, Default::default(), Some(*i))
                .unwrap()
                .id
                == "apple-mail-deny"
        })
        .unwrap();
    let denial = rules::picked(held, None, Default::default(), Some(at)).unwrap();
    let allow = rules::picked(held, None, Default::default(), Some(1 - at)).unwrap();
    use alfonso_core::wire::permissions::Effect;
    assert_eq!(denial.effect, Effect::Deny);
    assert_eq!(allow.effect, Effect::Allow);
    assert!(rules::revocable(held, &denial));
    assert!(top_of(&rt, "Block email").is_some());
    assert!(top_of(&rt, "Block email from this account").is_some());
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some("Not allowed"))
            .count(),
        1
    );
    assert_eq!(Op::PermissionsRevoke.module(), "cingulate");
    assert!(requests(&rt).is_empty());
    press(&mut rt, if at == 0 { Key::Home } else { Key::End });
    let button = rect_of(&rt, &format!("permission-revoke-2-{at}")).unwrap();
    click(&mut rt, button);
    assert_eq!(requests(&rt), [revoke_request("apple-mail-deny")]);
    land(
        &mut rt,
        Ok(br#"{"result":{"outcome":"refused","code":"operator_confirmation_declined"}}"#.to_vec()),
    );
    let kept = format!(
        "Not removed. {}.",
        alfonso_core::panes::computer_check::DID_NOT_COMPLETE
    );
    assert!(top_of(&rt, &kept).is_some());
    assert!(rules::revocable(&rt.state.data.permissions, &denial));
    assert!(top_of(&rt, "Not allowed").is_some());
    assert_eq!(
        requests(&rt),
        [
            revoke_request("apple-mail-deny"),
            (
                Op::PermissionsList,
                json!({"method":"permissions.list_all","params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"],"since_version":"apple-deny"}})
            )
        ]
    );
}

#[test]
fn a_replacement_in_the_same_position_requires_its_own_selection() {
    for (redraw, key) in [
        (true, Key::Text("x".into())),
        (false, Key::Delete),
        (false, Key::Backspace),
    ] {
        let mut rt = with_revoke();
        press(&mut rt, Key::Down);
        let mut page: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/permissions-v1/list-all-unreachable.json"
        ))
        .unwrap();
        let reply = &mut page["reply"];
        reply["version"] = "replacement".into();
        let row = reply["modules"][0]["grants"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == "grt_02")
            .unwrap();
        row["id"] = "grt_92".into();
        row["subject_label"] = "Replacement".into();
        rt.update(|s, _| {
            assert!(
                s.data
                    .permissions
                    .apply_read(alfonso_core::wire::permissions::inventory(reply))
            );
        });
        let held = &rt.state.data.permissions;
        let now = rules::picked(held, None, Default::default(), Some(0)).unwrap();
        assert_eq!(now.id, "grt_92");
        assert!(rules::revocable(held, &now));
        if redraw {
            settle(&mut rt, 3);
            assert!(top_of(&rt, "Replacement").is_some());
        }
        crate::gate::take_authorized();
        press(&mut rt, key.clone());
        assert!(requests(&rt).is_empty(), "{key:?} sent {:?}", requests(&rt));
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(summaries(&mut rt), [], "{key:?} asked for another grant");

        press(&mut rt, Key::Home);
        press(&mut rt, key.clone());
        assert!(requests(&rt).is_empty(), "{key:?} sent before the check");
        confirm_last(&mut rt, SUMMARY);
        assert_eq!(requests(&rt), [revoke_request("grt_92")]);
        assert_eq!(
            crate::gate::take_authorized(),
            [rules::revoke_operation(&now_grant(&rt, 0))]
        );
    }
}

/// The permission pane 2 lists at `at` now, outside any group with the
/// workers folded.
fn now_grant(rt: &Runtime<App>, at: usize) -> Grant {
    rules::picked(
        &rt.state.data.permissions,
        None,
        Default::default(),
        Some(at),
    )
    .unwrap()
}

#[test]
fn restored_permissions_need_a_press_on_the_current_notice() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| scenes::restored(s));
    settle(&mut rt, 4);
    let notice = rt
        .state
        .data
        .permissions
        .inventory
        .as_ref()
        .unwrap()
        .restored
        .unwrap();
    let target = crate::source::permission_reads::paired::dismissal::Target::for_notice(
        &rt.state.data,
        None,
        notice,
    )
    .expect("current local notice");
    let key = format!(
        "dismiss-permission-restored-2-here-{}-{}-Some({})",
        notice.noticed_at_ms,
        notice.to_ms,
        target.binding()
    );
    let button = rect_of(&rt, &key).expect("Dismiss on the restored inventory");
    assert!(
        rt.elements()
            .iter()
            .any(
                |entry| entry.text.as_deref().is_some_and(|text| text.contains(
                    "The permissions on this computer were restored from 20 December 2026."
                ))
            )
    );
    crate::gate::take_authorized();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    click(&mut rt, button);
    assert!(crate::gate::take_authorized().is_empty());
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().presses = Default::default();
    });
    click(&mut rt, button);
    assert_eq!(crate::gate::take_authorized(), [target.operation()]);
    assert_eq!(
        rt.state
            .data
            .permissions
            .inventory
            .as_ref()
            .unwrap()
            .restored,
        Some(notice)
    );
    let mut next: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-went-back-v1/list-local-desktop.json"
    ))
    .unwrap();
    next["reply"]["went_back"]["noticed_at_ms"] = (notice.noticed_at_ms + 1).into();
    next["reply"]["version"] = "restored-again".into();
    rt.update(|s, _| scenes::land(s, &next["reply"]));
    settle(&mut rt, 3);
    assert!(!target.current(&rt.state.data));
    assert!(rect_of(&rt, &key).is_none());
}

#[test]
fn permission_card_revoke_gates_one_request_and_holds_its_place_while_sending() {
    let mut rt = with_revoke();
    press(&mut rt, Key::Down);
    let button_key = "permission-revoke-2-0";
    let button = rect_of(&rt, button_key).expect("Revoke on the reached row");

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    click(&mut rt, button);
    assert!(
        requests(&rt).is_empty(),
        "Revoke sent past an unsettled gate"
    );

    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        // A new click run, independent of the one while the gate was closed.
        *s.windows.first_mut().presses = Default::default();
    });
    click(&mut rt, button);
    assert_eq!(requests(&rt), [revoke_request("grt_02")]);
    assert_eq!(
        rect_of(&rt, button_key),
        Some(button),
        "the disabled button stays put"
    );
    click(&mut rt, button);
    assert_eq!(requests(&rt), [revoke_request("grt_02")], "double click");

    land(
        &mut rt,
        Ok(br#"{"result":{"outcome":"stopping"}}"#.to_vec()),
    );
    assert!(top_of(&rt, "Revoked. Stopping the work that used it…").is_some());
    assert!(
        rect_of(&rt, button_key).is_some(),
        "the inventory still holds the row"
    );
}

#[test]
fn a_second_revoke_key_while_the_first_call_is_out_does_not_send() {
    let mut rt = with_revoke();
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    assert!(requests(&rt).is_empty(), "sent before the check");
    confirm_last(&mut rt, SUMMARY);
    assert_eq!(requests(&rt), [revoke_request("grt_02")]);
    assert!(rect_of(&rt, "permission-revoke-2-0").is_some());

    // A separate press, not a held key. The first call is still unanswered.
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    press(&mut rt, Key::Text("x".into()));
    assert_eq!(requests(&rt), [revoke_request("grt_02")]);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(summaries(&mut rt).len(), 1, "a busy grant asked again");

    // Only that grant is busy.
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Backspace);
    confirm_last(&mut rt, SUMMARY);
    assert_eq!(
        requests(&rt),
        [revoke_request("grt_02"), revoke_request("grt_04")]
    );
}

#[test]
fn a_shared_permission_never_sends_the_single_target_removal_from_the_keyboard() {
    let mut rt = with_revoke();
    let recorded: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap();
    let mut reply = recorded["reply"].clone();
    let mut ordinary = reply["modules"][0]["grants"][0].clone();
    ordinary.as_object_mut().unwrap().remove("fleet");
    ordinary["id"] = json!("ordinary");
    ordinary["subject_label"] = json!("Another permission");
    reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .push(ordinary);
    rt.update(move |s, _| {
        s.data
            .apply_permission_inventory(alfonso_core::wire::permissions::inventory(&reply));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    press(&mut rt, Key::Down);
    assert_eq!(
        rt.state.windows.first().panes.permissions.cursor.get(&2),
        Some(&Some(0))
    );
    press(&mut rt, Key::Delete);
    assert!(requests(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(summaries(&mut rt), [], "opening the review asked");
    // On a shared row the key only opens its review, which Escape closes
    // with nothing sent.
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::PermissionReview(_))
    ));
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(requests(&rt).is_empty());
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    assert!(requests(&rt).is_empty(), "sent before the check");
    confirm_last(&mut rt, SUMMARY);
    assert_eq!(
        requests(&rt),
        [(
            Op::PermissionsRevoke,
            json!({"method":"permissions.revoke","params":{"module":"plexus","id":"ordinary"}})
        )]
    );
}

#[test]
fn each_revoke_key_targets_the_reached_row_and_held_keys_do_not_send_again() {
    for key in [Key::Text("x".into()), Key::Delete, Key::Backspace] {
        let mut rt = with_revoke();
        press(&mut rt, key.clone());
        assert!(requests(&rt).is_empty(), "no row reached");
        assert_eq!(summaries(&mut rt), [], "no row reached");
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Down);
        press(&mut rt, key.clone());
        assert!(requests(&rt).is_empty(), "sent before the check");
        confirm_last(&mut rt, SUMMARY);
        assert_eq!(requests(&rt), [revoke_request("grt_04")]);
        rt.repeat_key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
        assert_eq!(
            requests(&rt),
            [revoke_request("grt_04")],
            "a held key sent again"
        );
        assert_eq!(summaries(&mut rt).len(), 1, "a held key asked again");
    }
}

#[test]
fn every_revoke_outcome_reads_again_and_only_the_read_can_remove_a_row() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    let version = &fixture["reply"]["version"];
    for (index, (reply, words)) in [
        (
            Ok(br#"{"result":{"outcome":"revoked"}}"#.to_vec()),
            "Revoked.",
        ),
        (
            Ok(br#"{"result":{"outcome":"already_gone"}}"#.to_vec()),
            "Revoked.",
        ),
        (
            Ok(br#"{"result":{"outcome":"stopping"}}"#.to_vec()),
            "Revoked. Stopping the work that used it…",
        ),
        (
            Ok(br#"{"result":{"outcome":"refused","code":"not_a_provider"}}"#.to_vec()),
            "That module no longer holds permissions.",
        ),
        (
            Err(CallError::OutcomeUnknown("lost reply".into())),
            "The module didn’t answer, so this may not be revoked.",
        ),
        // An outcome this app doesn't know reads as one that may not have
        // happened, as a lost reply does.
        (
            Ok(br#"{"result":{"outcome":"postponed"}}"#.to_vec()),
            "The module didn’t answer, so this may not be revoked.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rt = with_revoke();
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Delete);
        confirm_last(&mut rt, SUMMARY);
        land(&mut rt, reply);
        assert_eq!(
            requests(&rt),
            [
                revoke_request("grt_02"),
                (
                    Op::PermissionsList,
                    json!({"method":"permissions.list_all", "params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"],"since_version":version}})
                ),
            ],
            "a revoke outcome always reads, never writes again"
        );
        assert!(top_of(&rt, words).is_some());
        assert!(
            top_of(&rt, "Whole computer").is_some(),
            "the revoke doesn't take out the row"
        );
        let still_listed = index == 0;
        let read = if still_listed {
            json!({"version":version,"unchanged":true})
        } else {
            let mut read = fixture["reply"].clone();
            read["version"] = "after-revoke".into();
            read["modules"][0]["grants"]
                .as_array_mut()
                .unwrap()
                .remove(1);
            read
        };
        land(
            &mut rt,
            Ok(serde_json::to_vec(&json!({"result": read})).unwrap()),
        );
        assert_eq!(top_of(&rt, "Whole computer").is_some(), still_listed);
        assert_eq!(top_of(&rt, words).is_some(), still_listed);
        if !still_listed {
            // The row below stands under the pointer now. A press that was
            // meant for the one before must not take it, too.
            press(&mut rt, Key::Home);
            let next = rect_of(&rt, "permission-revoke-2-0").expect("the next row's Revoke");
            let sent = requests(&rt).len();
            let asked = summaries(&mut rt).len();
            click(&mut rt, next);
            press(&mut rt, Key::Delete);
            settle(&mut rt, 2);
            assert_eq!(
                requests(&rt).len(),
                sent,
                "a press took the row that moved up"
            );
            assert_eq!(summaries(&mut rt).len(), asked, "a press asked about it");
        }
    }
}

#[test]
fn permissions_distinguish_unread_failure_empty_and_stale() {
    let mut rt = window_of((760., 170.));
    rt.update(|s, _| {
        crate::pane_outside(s, Component::Permissions);
        s.model.source = Source::Live;
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(!recessed(&rt, 2));
    const REASON: &str = "Approvals didn’t answer in time.";
    rt.update(|s, _| s.data.apply_permission_inventory(Err(REASON.into())));
    rt.frame(0.);
    assert!(top_of(&rt, REASON).is_some());
    assert!(!recessed(&rt, 2));
    rt.update(|s, _| {
        s.data
            .apply_permission_inventory(Ok((InventoryRead::Full(Inventory::default()), vec![])));
    });
    rt.frame(0.);
    assert!(
        top_of(
            &rt,
            "No standing permissions. Fonsos ask each time they need one."
        )
        .is_some()
    );
    assert!(top_of(&rt, REASON).is_none());
    assert!(
        recessed(&rt, 2),
        "a successful empty inventory takes the list form"
    );
    // Fit both the first card and the footer, which lies below the cards.
    rt.set_viewport((760., 800.), 1.);
    rt.update(|s, _| {
        crate::live_permission_readings(s);
        s.data.permissions.apply_read(Err(REASON.into()));
    });
    rt.frame(0.);
    assert!(rect_of(&rt, "permission-2-0").is_some());
    assert!(
        top_of(
            &rt,
            "Showing the permissions as last read. The latest read failed."
        )
        .is_some()
    );
}

/// The permission cards pane 2 draws, by their place in its list.
fn cards(rt: &Runtime<App>) -> Vec<usize> {
    let mut cards: Vec<usize> = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            e.key
                .as_deref()?
                .strip_prefix("permission-2-")?
                .parse()
                .ok()
        })
        .collect();
    cards.sort_unstable();
    cards.dedup();
    cards
}

/// In an Alfonso's group the pane lists only what that Alfonso and its
/// workers hold: a grant another Alfonso holds is left out, where outside
/// any group it is listed with the rest. The module that couldn't be read
/// is named in both, by its plain name.
#[test]
fn permissions_in_a_group_list_only_its_alfonsos_grants() {
    let mut rt = window_of((900., 900.));
    rt.update(|s, _| crate::permission_group_scene(s));
    settle(&mut rt, 3);
    let order = crate::rail::order(&rt.state.model, None);
    let [first, second] = [0, 1].map(|at| order[at].name.clone());
    let holder = |rt: &Runtime<App>, name: &str| {
        rect_of(rt, &format!("permission-holder-2-0-{name}")).is_some()
    };
    assert!(holder(&rt, &first), "the group's Fonso's grants are listed");
    assert!(!holder(&rt, &second), "another Fonso's grant is left out");
    assert_eq!(
        cards(&rt),
        [0, 1, 2],
        "its three grants; its worker's is folded"
    );
    assert!(top_of(&rt, "Given to workers · 1").is_some());
    let missing = "Service Connections couldn’t be read, so its permissions aren’t shown.";
    assert!(top_of(&rt, missing).is_some());

    rt.update(|s, _| crate::pane_outside(s, Component::Permissions));
    settle(&mut rt, 3);
    assert!(holder(&rt, &first) && holder(&rt, &second));
    assert_eq!(cards(&rt), [0, 1, 2, 3], "outside a group, every grant");
    assert!(top_of(&rt, missing).is_some());
}

#[test]
fn a_long_site_keeps_its_access_level_above_the_scope_and_away_from_revoke() {
    let subject = "verylongsubdomain.collects-observations.from-the-northern-ridge.example.org and its subdomains: Edit";
    let scope = "Eligible public sites in the agent browser. Ends early if Browser and Computer Use restarts.";
    // Keep the permission narrow enough to require several lines even
    // when it has a whole page rather than a column beside Computers.
    let mut rt = window_of((620., 640.));
    rt.update(|s, _| {
        crate::live_permission_readings(s);
        let held = s.data.permissions.inventory.as_mut().unwrap();
        held.grants.retain(|grant| grant.id == "grt_04");
        let [site] = held.grants.as_mut_slice() else {
            panic!("the timed website example")
        };
        assert!(site.danger);
        site.subject = subject.into();
        site.scope = scope.into();
        s.show_view_keyed("Permissions");
    });
    settle(&mut rt, 6);
    let els = rt.elements();
    let bounds = |words: &str| {
        els.iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("missing {words}"))
            .rect
    };
    let [x, y, w, h] = bounds(subject);
    let [_, sy, _, sh] = bounds(scope);
    let [danger, dy, dw, _] = bounds("Dangerous");
    let [button, ..] = els
        .iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("permission-revoke-"))
        })
        .unwrap()
        .rect;
    assert!(
        h > 2. * 13. * LINE_HEIGHT,
        "a truncated title could hide Edit: {w} × {h}"
    );
    assert!(x + w <= button && danger + dw <= button);
    assert!(dy >= sy + sh - 0.5, "the warning stands below the scope");
    assert!(sy >= y + h - 0.5 && sh >= TEXT.line_height);
    assert!(sy + sh < 640.);
}

#[test]
fn a_permission_scope_can_break_a_long_word_in_a_narrow_card() {
    let mut rt = window_of((250., 520.));
    let scope = "AnUnbrokenPermissionScopeFromASampleModule";
    rt.update(|s, _| {
        crate::live_permission_readings(s);
        let inventory = s.data.permissions.inventory.as_mut().unwrap();
        let grant = inventory
            .grants
            .iter_mut()
            .find(|grant| grant.danger)
            .unwrap();
        grant.scope = scope.into();
        crate::pane_outside(s, Component::Permissions);
    });
    settle(&mut rt, 3);
    let scope_box = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(scope))
        .unwrap()
        .rect;
    assert!(
        scope_box[3] > 30.,
        "the unbroken scope uses more than one line"
    );
}

const VIEWPORT: &str = "permissions-2";
const LONG_PERMISSIONS: usize = 300;
const HOLDERS: usize = 12;
const SIZE: (f32, f32) = (1728., 1080.);

fn long_permissions(size: (f32, f32)) -> Runtime<App> {
    use alfonso_core::wire::permissions::{Effect, Holder};

    let mut rt = window_of(size);
    rt.update(|s, tx| {
        let grants = (0..LONG_PERMISSIONS)
            .map(|i| Grant {
                id: format!("test-permission-{i:03}"),
                module: "cerebellum".into(),
                subject: format!("Test permission {i:03}"),
                scope: "a made-up application".into(),
                removal_note: None,
                problem: None,
                scope_kind: None,
                card_ref: None,
                holder: Holder::Agent {
                    id: format!("Test holder {:02}", i / (LONG_PERMISSIONS / HOLDERS)),
                    workers: false,
                },
                effect: Effect::Allow,
                granted_at: s.model.now,
                expires_at: None,
                ends_with_holder: false,
                revoke_pending: false,
                shared: None,
                aliased: false,
                danger: false,
                methods: Vec::new(),
                waiting: false,
                stopped_by: None,
                plugin: None,
                service: None,
                ends_with_row: None,
                dependents: Vec::new(),
                line: None,
            })
            .collect();
        s.data.permissions.apply_read(Ok((
            InventoryRead::Full(Inventory {
                grants,
                ..Inventory::default()
            }),
            Vec::new(),
        )));
        crate::pane_outside(s, Component::Permissions);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 4);
    rt
}

fn mounted_elements(rt: &Runtime<App>) -> usize {
    let elements = rt.elements();
    let pane = elements
        .iter()
        .find(|el| el.key.as_deref() == Some(&pane_key(2)))
        .unwrap();
    elements
        .iter()
        .filter(|el| {
            el.path == pane.path
                || el
                    .path
                    .strip_prefix(&pane.path)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .count()
}

fn a11y_at<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| a11y_at(child, key))
}

fn card_build_bound(height: f32) -> usize {
    // The shortest test card has three single-line labels. Holder headings
    // take up space but add no cards. Allow one partly visible boundary card.
    (height / (CARD_LINE_HEIGHT + GAP)).ceil() as usize + 1
}

#[test]
fn long_permissions_build_only_cards_in_sight() {
    let mut rt = long_permissions(SIZE);
    let viewport_h = rect_of(&rt, VIEWPORT).unwrap()[3];
    let bound = card_build_bound(viewport_h);
    rt.state.windows.first().panes.permissions.built.set(0);
    rt.update(|s, _| {
        // Count the cards a rebuild makes, not the ones a kept pane reuses.
        let _: &mut alfonso_core::model::Model = &mut s.model;
    });
    rt.frame(0.);
    let built = rt.state.windows.first().panes.permissions.built.get();
    eprintln!(
        "Permissions built {built} of {LONG_PERMISSIONS} cards; bound {bound}; {} pane elements",
        mounted_elements(&rt)
    );
    assert!(
        built > 0 && built <= bound,
        "built {built} cards, expected 1–{bound}"
    );
}

#[test]
fn permission_step_reveals_the_reached_card_and_its_revoke_in_the_same_frame() {
    let mut rt = long_permissions(SIZE);
    let [_, top, _, height] = rect_of(&rt, VIEWPORT).unwrap();
    let bottom = top + height;
    let below = (0..LONG_PERMISSIONS)
        .find(|&i| rect_of(&rt, &card_key(2, i)).is_none_or(|r| r[1] >= bottom))
        .unwrap();
    rt.update(|s, _| {
        let at = Some(below - 1);
        let grant = rules::picked(&s.data.permissions, None, Default::default(), at);
        s.windows.first_mut().panes.permissions.reach(2, at, grant);
    });
    rt.frame(0.);
    press(&mut rt, Key::Down);
    assert_eq!(
        rt.state.windows.first().panes.permissions.cursor[&2],
        Some(below)
    );
    let [_, y, _, h] =
        rect_of(&rt, &card_key(2, below)).expect("the reached card is built in the key's frame");
    assert!(
        y >= top && y + h <= bottom + 0.01,
        "reached card {y}..{} is outside the viewport {top}..{bottom}",
        y + h
    );
    let reached_revoke = format!("permission-revoke-2-{below}");
    let elements = rt.elements();
    let control = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(&reached_revoke))
        .expect("the Revoke control is built");
    assert!(
        elements
            .iter()
            .any(|e| e.path.starts_with(&format!("{}/", control.path))
                && e.text.as_deref() == Some("Revoke")
                && e.opacity > 0.)
    );
}

#[test]
fn permission_revoke_key_sends_the_unbuilt_grant_once_and_ignores_repeat() {
    let mut rt = long_permissions(SIZE);
    rt.update(|s, _| {
        s.model.source = Source::Live;
        let grant = rules::picked(&s.data.permissions, None, Default::default(), Some(299));
        s.windows
            .first_mut()
            .panes
            .permissions
            .reach(2, Some(299), grant);
        s.computer_calls = Some(Calls::default());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    rt.frame(0.);
    record_checks(&mut rt);
    assert!(rect_of(&rt, "permission-2-299").is_none());
    let key = KeyEvent {
        key: Key::Delete,
        mods: Mods::default(),
    };
    rt.repeat_key(key.clone());
    rt.frame(0.);
    assert!(
        requests(&rt).is_empty(),
        "a repeat sent before any direct key"
    );
    assert_eq!(summaries(&mut rt), [], "a repeat asked");
    press(&mut rt, key.key.clone());
    assert!(requests(&rt).is_empty(), "sent before the check");
    confirm_last(&mut rt, SUMMARY);
    assert_eq!(
        requests(&rt),
        [revoke_request("test-permission-299")],
        "the key sends the unbuilt grant once its check is confirmed"
    );
    rt.repeat_key(key);
    rt.frame(0.);
    assert_eq!(
        requests(&rt),
        [revoke_request("test-permission-299")],
        "a repeat sent again"
    );
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, Key::Delete);
    assert_eq!(
        requests(&rt),
        [revoke_request("test-permission-299")],
        "a script sent a revoke"
    );
    assert_eq!(summaries(&mut rt).len(), 1, "a repeat or a script asked");
}

fn scroll_offset(rt: &Runtime<App>) -> f32 {
    let tree = rt.accessibility_json();
    a11y_at(&tree, VIEWPORT).unwrap()["scroll"][1]
        .as_f64()
        .unwrap() as f32
}

fn assert_windowed_rows(rt: &Runtime<App>, at: &str) -> usize {
    let [_, y, _, h] = rect_of(rt, VIEWPORT).unwrap();
    let built = rt.state.windows.first().panes.permissions.built.get();
    let bound = card_build_bound(h);
    assert!(
        built <= bound,
        "at {at}: built {built} cards, expected at most {bound}"
    );
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| el.role == "listitem" && !el.exiting)
        .map(|el| el.rect)
        .collect();
    rows.sort_by(|a, b| a[1].total_cmp(&b[1]));
    assert!(
        rows.len() <= bound + HOLDERS,
        "at {at}: too many mounted rows: {}",
        rows.len()
    );
    assert!(!rows.is_empty());
    assert!(
        rows[0][1] <= y + GAP + 1.,
        "at {at}: blank above the first built row: {:?} below {y}",
        rows[0]
    );
    for pair in rows.windows(2) {
        let gap = pair[1][1] - (pair[0][1] + pair[0][3]);
        assert!(
            gap <= GAP + 1.,
            "at {at}: uncovered space between built rows: {gap}"
        );
    }
    let last = rows.last().unwrap();
    assert!(
        last[1] + last[3] >= y + h - GAP - 1.,
        "at {at}: blank below the last built row: {:?} above {}",
        last,
        y + h
    );
    rows.len()
}

fn assert_scroll_and_redraw_are_windowed(rt: &mut Runtime<App>, at: &str) {
    assert_windowed_rows(rt, at);
    // Check the ordinary redraw as well as the scroll-only remount. A retry
    // in the ordinary layout can otherwise build every row to fill an edge.
    rt.state.windows.first().panes.permissions.built.set(0);
    rt.update(|s, _| {
        let _: &mut alfonso_core::model::Model = &mut s.model;
    });
    rt.frame(0.);
    assert_windowed_rows(rt, at);
}

#[test]
fn permission_wheel_jump_builds_rows_across_the_viewport_in_one_frame() {
    let mut rt = long_permissions(SIZE);
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    rt.state.windows.first().panes.permissions.built.set(0);
    rt.wheel(x + w / 2., y + h / 2., -3. * h);
    rt.frame(0.);
    let scroll = scroll_offset(&rt);
    assert!(
        scroll > h,
        "wheel moved only {scroll} points over a {h}-point viewport"
    );
    let rows = assert_windowed_rows(&rt, "the wheel jump");
    eprintln!(
        "Permissions wheel moved {scroll} points over a {h}-point viewport; {rows} rows mounted"
    );
}

fn long_row_key(rt: &Runtime<App>, i: usize) -> String {
    let grant = &rt.state.data.permissions.inventory.as_ref().unwrap().grants[i];
    card_row_key(2, &grant.module, &grant.id)
}

#[test]
fn permission_spacing_keeps_one_point_scrolls_and_row_boundaries_windowed() {
    let mut rt = long_permissions(SIZE);
    let start_key = long_row_key(&rt, 3);
    let end_key = long_row_key(&rt, 8);
    let [_, top, _, height] = rect_of(&rt, VIEWPORT).unwrap();
    let start = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&start_key))
        .unwrap()
        .target;
    let end = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&end_key))
        .unwrap()
        .target;

    rt.state.windows.first().panes.permissions.built.set(0);
    rt.update_if(|_, tx| {
        tx.scroll_key_to(&start_key, 0.);
        false
    });
    rt.frame(0.);
    assert!((rect_of(&rt, &start_key).unwrap()[1] - top).abs() <= 0.5);
    assert_scroll_and_redraw_are_windowed(&mut rt, "a row beginning at the viewport's top");

    let offset = scroll_offset(&rt);
    for point in 1..=start[3].ceil() as u32 {
        rt.state.windows.first().panes.permissions.built.set(0);
        rt.update_if(|_, tx| {
            tx.scroll_to_instant(VIEWPORT, 0., offset + point as f32);
            false
        });
        rt.frame(0.);
        assert!((scroll_offset(&rt) - offset - point as f32).abs() <= 0.5);
        assert_scroll_and_redraw_are_windowed(
            &mut rt,
            &format!("{point} points past a row boundary"),
        );
    }

    // Align the row's end with the viewport without needing to mount the
    // next row, which begins just beyond it.
    rt.state.windows.first().panes.permissions.built.set(0);
    let bottom_key = long_row_key(&rt, 14);
    rt.update_if(|_, tx| {
        tx.scroll_key_to(&bottom_key, height - start[3]);
        false
    });
    rt.frame(0.);
    let [_, y, _, h] = rect_of(&rt, &bottom_key).unwrap();
    assert!((y + h - top - height).abs() <= 0.5);
    assert_scroll_and_redraw_are_windowed(&mut rt, "a row ending at the viewport's bottom");

    // Make the viewport exactly as high as the distance between the rows.
    let both = end[1] - start[1];
    rt.set_viewport((SIZE.0, SIZE.1 - height + both), 1.);
    // The rail measures its new height on the frame after a resize and may
    // fold places into More then; let that settle, so the count below is
    // only what the scroll builds.
    rt.frame(0.);
    rt.frame(0.);
    rt.state.windows.first().panes.permissions.built.set(0);
    rt.update_if(|_, tx| {
        tx.scroll_key_to(&start_key, 0.);
        false
    });
    rt.frame(0.);
    let [_, top, _, height] = rect_of(&rt, VIEWPORT).unwrap();
    assert!((rect_of(&rt, &start_key).unwrap()[1] - top).abs() <= 0.5);
    let last_key = long_row_key(&rt, 7);
    let [_, y, _, h] = rect_of(&rt, &last_key).unwrap();
    assert!((y + h - top - height).abs() <= 0.5);
    assert_scroll_and_redraw_are_windowed(&mut rt, "row boundaries at both edges");
    eprintln!(
        "Permissions checked {} one-point scrolls and all three boundary alignments",
        start[3].ceil()
    );
}

#[test]
fn permission_first_measurement_of_a_wrapped_card_keeps_its_scroll_anchor() {
    let mut rt = long_permissions((1100., 1000.));
    let index = 125;
    let key = long_row_key(&rt, index);
    let [_, top, _, _] = rect_of(&rt, VIEWPORT).unwrap();
    assert!(rect_of(&rt, &key).is_none());
    let line = "AnUnbrokenScopeForAMadeUpPermission".repeat(14);
    rt.update(|s, tx| {
        s.data.permissions.inventory.as_mut().unwrap().grants[index].scope = line;
        tx.scroll_key_to(&key, 24.);
    });
    rt.frame(0.);
    let [_, y, _, h] = rect_of(&rt, &key).expect("the previously unmeasured card is built");
    assert!(h > CARD_LINE_HEIGHT + GAP + 12. * LINE_HEIGHT);
    assert!((y - top - 24.).abs() <= 0.5);
    rt.update(|_, _| {});
    rt.frame(0.);
    assert_eq!(rect_of(&rt, &key).unwrap()[1], y);

    rt.update(|s, _| {
        s.data
            .permissions
            .inventory
            .as_mut()
            .unwrap()
            .grants
            .remove(0);
    });
    rt.frame(0.);
    assert_eq!(
        rect_of(&rt, &key).unwrap()[1],
        y,
        "removing a grant above the viewport doesn't move the measured card"
    );
    assert_eq!(
        rect_of(&rt, &card_key(2, index - 1)).unwrap()[1],
        y + BORDER_LINE
    );
}

#[test]
fn permission_screen_reader_gets_list_size_positions_and_only_built_rows() {
    let rt = long_permissions(SIZE);
    let tree = rt.accessibility_json();
    let list = a11y_at(&tree, "permission-rows-2").unwrap();
    assert_eq!(list["role"], "list");
    assert_eq!(list["name"], "Permissions");
    assert_eq!(list["setSize"], LONG_PERMISSIONS + HOLDERS);
    let built = list["children"].as_array().unwrap();
    assert!(!built.is_empty() && built.len() < LONG_PERMISSIONS);
    for (i, row) in built.iter().enumerate() {
        assert_eq!(row["role"], "list-item");
        assert_eq!(row["position"], i + 1);
    }
    let revoke = a11y_at(&built[1], "permission-revoke-2-0").unwrap();
    assert_eq!(revoke["role"], "button");
    // The row is named by its permission and its holder, and the button names
    // the action rather than repeating the holder’s name.
    let (what, who) = built[1]["name"].as_str().unwrap().split_once(", ").unwrap();
    assert_eq!(
        revoke["name"],
        format!("Revoke: {what}, A made-up application")
    );
    // An agent the app has no name for is a Fonso in the heading and row.
    assert_eq!(built[0]["name"], "A Fonso", "the heading over it");
    assert_eq!(who, "A Fonso");
    assert!(a11y_at(list, "permission-revoke-2-299").is_none());
}

#[test]
fn permission_tab_reaches_built_revoke_buttons_in_card_order() {
    let mut rt = long_permissions(SIZE);
    press(&mut rt, Key::Down);
    let elements = rt.elements();
    assert!(
        elements
            .iter()
            .any(|el| el.key.as_deref() == Some("permission-revoke-2-0"))
    );
    assert!(
        elements
            .iter()
            .filter(|el| el
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-revoke-2-")))
            .all(|el| el.focusable)
    );
    let mut buttons = Vec::new();
    for _ in 0..20 {
        press(&mut rt, Key::Tab);
        if let Some(key) = rt
            .elements()
            .into_iter()
            .find(|el| el.focused)
            .and_then(|el| el.key)
            && key.starts_with("permission-revoke-2-")
        {
            buttons.push(key);
            if buttons.len() == 2 {
                break;
            }
        }
    }
    assert_eq!(buttons, ["permission-revoke-2-0", "permission-revoke-2-1"]);
}

/// A Revoke pressed after a read changed the grant under it revokes the
/// grant the card shows now: the kept pane was built again by the read, and
/// the gate passed exactly the operation that went out.
#[test]
fn revoke_after_a_read_changes_the_grant_revokes_the_grant_shown() {
    use crate::screen_tests::pane_cells::{after_change, assert_kept};
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    let mut rt = with_revoke();
    press(&mut rt, Key::Down);
    let button = rect_of(&rt, "permission-revoke-2-0").expect("Revoke on the reached row");
    assert_kept(&mut rt);
    // The read that lands names the reached row's grant differently.
    let mut read = fixture["reply"].clone();
    read["version"] = "renamed".into();
    for grant in read["modules"][0]["grants"].as_array_mut().unwrap() {
        if grant["id"] == "grt_02" {
            grant["id"] = "grt_92".into();
        }
    }
    let built = after_change(&mut rt, |s| {
        s.data
            .permissions
            .apply_read(alfonso_core::wire::permissions::inventory(&read));
    });
    assert_eq!(built, [2], "the read built the Permissions pane again");
    crate::gate::take_authorized();
    click(&mut rt, button);
    let passed = crate::gate::take_authorized();
    assert_eq!(requests(&rt), [revoke_request("grt_92")]);
    assert_eq!(passed.len(), 1);
    assert_eq!(
        passed[0].target, "cerebellum/grt_92",
        "the gate passed {passed:?}"
    );
}

#[test]
fn kept_rows_permissions() {
    use crate::screen_tests::kept_rows::List;

    let mut rt = long_permissions(SIZE);
    assert!(top_of(&rt, "Test permission 000").is_some());
    assert!(top_of(&rt, "Test permission 299").is_none());
    let rows = List::Permissions.measure(&mut rt, "permissions", Some(2));
    let before = List::Permissions.count();
    let scope = "Revised permission scope";
    rt.update(|s, _| {
        let mut inventory = s.data.permissions.inventory.clone().unwrap();
        inventory.grants[0].scope = scope.into();
        s.data
            .permissions
            .apply_read(Ok((InventoryRead::Full(inventory), Vec::new())));
    });
    settle(&mut rt, 4);
    assert!(List::Permissions.count() > before);
    assert!(top_of(&rt, scope).is_some());
    rows.assert_kept();
}

/// The pane as cingulate serves it with a saved revoke waiting on its one
/// row, with replies landed by hand and an open gate, as [`with_revoke`].
fn with_saved_revoke() -> Runtime<App> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/served-list-all-revoke-pending.json"
    ))
    .unwrap();
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        s.model.source = Source::Live;
        s.model.now = fixture["now_ms"].as_i64().unwrap();
        s.data
            .permissions
            .apply_read(alfonso_core::wire::permissions::inventory(
                &fixture["reply"],
            ));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    rt
}

/// A pending revoke keeps its dimmed button. A screen reader reads the state,
/// and no key revokes it a second time.
#[test]
fn a_row_with_a_saved_revoke_says_revoke_pending_and_takes_no_revoke() {
    let mut rt = with_saved_revoke();
    press(&mut rt, Key::Down);
    assert!(top_of(&rt, "TextEdit").is_some(), "the row is listed");
    assert!(top_of(&rt, "Revoke pending").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("permission-revoke-2-0") && !e.focusable),
        "the disabled button remains in place"
    );
    let tree = rt.accessibility_json();
    let list = a11y_at(&tree, "permission-rows-2").unwrap();
    assert!(
        list["children"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["role"] == "list-item" && row["description"] == "Revoke pending"),
        "the row's state is read with it: {list}"
    );
    for key in [Key::Text("x".into()), Key::Delete, Key::Backspace] {
        press(&mut rt, key);
    }
    assert!(requests(&rt).is_empty(), "no second revoke from the row");
}

/// A revoke answered `pending` puts a notice over the list, a status a
/// screen reader announces, and reads the list again. It names this
/// computer only while another is paired, and stays while the module that
/// holds the grant is down and none of its rows are listed.
#[test]
fn a_pending_revoke_names_the_wait_over_the_list_and_reads_again() {
    const ALONE: &str = "Revoke pending. Browser and Computer Use applies it as soon as it can.";
    const PAIRED: &str =
        "Revoke pending on Studio. Browser and Computer Use applies it as soon as it can.";
    let pending: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/served-revoke-pending.json"
    ))
    .unwrap();
    let reply = serde_json::to_vec(&json!({ "result": pending["reply"] })).unwrap();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    for paired in [false, true] {
        let mut rt = with_revoke();
        if paired {
            rt.update(|s, _| {
                s.data.links.stand_in(&[("fp-juniper", "box-juniper")], []);
                *s.data.this_computer = Some("Studio".into());
            });
        }
        let (notice, other) = if paired {
            (PAIRED, ALONE)
        } else {
            (ALONE, PAIRED)
        };
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Delete);
        confirm_last(&mut rt, SUMMARY);
        assert!(top_of(&rt, notice).is_none(), "no notice before the answer");
        land(&mut rt, Ok(reply.clone()));
        assert_eq!(
            requests(&rt),
            [
                revoke_request("grt_02"),
                (
                    Op::PermissionsList,
                    json!({"method":"permissions.list_all", "params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"]}})
                ),
            ],
            "a pending revoke requests the full list once, never writes again"
        );
        assert!(top_of(&rt, notice).is_some(), "paired: {paired}");
        assert!(top_of(&rt, other).is_none(), "paired: {paired}");
        let viewport = rect_of(&rt, VIEWPORT).unwrap();
        let at = rect_of(&rt, "permission-saved-2-0").expect("the notice");
        assert!(
            at[1] + at[3] <= viewport[1] + 0.5,
            "the notice {at:?} stands over the scrolling list {viewport:?}"
        );
        assert!(
            top_of(&rt, "Revoke pending").is_some(),
            "the row says so too"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("permission-revoke-2-0") && !e.focusable)
        );
        let tree = rt.accessibility_json();
        let status = a11y_at(&tree, "permission-saved-2-0").unwrap();
        assert_eq!(status["role"], "status", "{status}");
        assert_eq!(status["name"], notice, "{status}");
        assert!(
            status["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "live-polite")),
            "announced when it appears: {status}"
        );
        press(&mut rt, Key::Delete);
        assert_eq!(requests(&rt).len(), 2, "the key takes no second revoke");
        assert_eq!(summaries(&mut rt).len(), 1, "the key asked again");

        // The module that holds the grant is down: none of its rows are
        // listed, and the notice is what still says the revoke waits.
        let mut down = fixture["reply"].clone();
        down["version"] = "holder-down".into();
        down["modules"][0] = json!({"module": "cerebellum", "status": "unreachable"});
        land(
            &mut rt,
            Ok(serde_json::to_vec(&json!({ "result": down })).unwrap()),
        );
        assert!(top_of(&rt, "Whole computer").is_none(), "its rows are gone");
        assert!(
            top_of(&rt, notice).is_some(),
            "the notice stays while its module is down"
        );
    }
}

/// Approvals' recorded removal, from its first list to its last, with
/// another computer paired. The answer's own words are the whole notice in
/// place of the usual sentence, and the notice goes by itself with the row,
/// in the list after the holder confirmed the removal. One removal is sent.
#[test]
fn a_recorded_removals_words_are_the_notice_until_its_row_is_gone() {
    use super::scenes::{on_the_wire, recorded_removal};

    let case = recorded_removal();
    let before = case["inventory_before_revoke"].clone();
    let mut rt = with_revoke();
    rt.update(move |s, _| {
        s.data.links.stand_in(&[("fp-juniper", "box-juniper")], []);
        *s.data.this_computer = Some("Studio".into());
        s.data
            .apply_permission_inventory(alfonso_core::wire::permissions::inventory(&before));
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    confirm_last(&mut rt, SUMMARY);
    let sent = requests(&rt);
    assert_eq!(
        sent.last(),
        Some(&(
            Op::PermissionsRevoke,
            json!({"method": "permissions.revoke", "params": case["revoke"]["request"]})
        ))
    );
    land(&mut rt, Ok(on_the_wire(&case["revoke"]["reply"])));
    let notices = |rt: &Runtime<App>| {
        let mut said = Vec::new();
        for el in rt.elements() {
            let notice = |key: &str| key.starts_with("permission-saved-");
            if !el.exiting && el.key.as_deref().is_some_and(notice) {
                said.extend(el.text);
            }
        }
        said
    };
    assert_eq!(notices(&rt), [WAITS]);
    assert!(top_of(&rt, "Revoke pending").is_some(), "the row says so");
    land(&mut rt, Ok(on_the_wire(&case["inventory_revoke_pending"])));
    assert_eq!(notices(&rt), [WAITS]);
    assert!(top_of(&rt, "Revoke pending").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("permission-revoke-2-0") && !e.focusable)
    );

    rt.update(|s, _| s.data.force_permission_read(false));
    settle(&mut rt, 2);
    land(
        &mut rt,
        Ok(on_the_wire(&case["inventory_after_confirmation"])),
    );
    assert_eq!(notices(&rt), Vec::<String>::new());
    assert!(top_of(&rt, "Revoke pending").is_none());
    let revokes = requests(&rt)
        .iter()
        .filter(|(op, _)| *op == Op::PermissionsRevoke)
        .count();
    assert_eq!(revokes, 1);
}

/// The pinned list as `edit` leaves its grants, under the inventory
/// version `version`, landed as a list read lands.
fn landed(
    version: &'static str,
    edit: impl FnOnce(&mut Vec<Value>),
) -> impl FnOnce(&mut crate::source::Data) + Send + 'static {
    let mut page: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    let reply = &mut page["reply"];
    reply["version"] = version.into();
    edit(reply["modules"][0]["grants"].as_array_mut().unwrap());
    let reply = reply.clone();
    move |data| {
        data.permissions
            .apply_read(alfonso_core::wire::permissions::inventory(&reply));
    }
}

/// The pinned list with its grants in reverse order: another permission
/// takes the first place among those the pane lists, and no grant changes.
fn reversed(version: &'static str) -> impl FnOnce(&mut crate::source::Data) + Send + 'static {
    landed(version, |grants| grants.reverse())
}

/// The pinned list with the first grant's subject, a row the tests here
/// never revoke, renamed.
fn another_row_edited(
    version: &'static str,
) -> impl FnOnce(&mut crate::source::Data) + Send + 'static {
    landed(version, |grants| {
        for grant in grants.iter_mut().filter(|grant| grant["id"] == "grt_01") {
            grant["subject_label"] = "Another subject".into();
        }
    })
}

/// The agent holding every permission in the pinned list.
pub(crate) const HOLDER: &str = "agent-alf";

/// Gives the fleet's own list the agents `named`, each with its name, from
/// a pinned identity row, and lets the window build its model from it.
pub(crate) fn name_agents(rt: &mut Runtime<App>, named: &'static [(&'static str, &'static str)]) {
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
    queue(rt, move |data| {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
        ))
        .unwrap();
        let mut reply = fixture[0]["reply"]["result"].clone();
        let entry = reply["agents"][2].clone();
        reply["agents"] = named
            .iter()
            .map(|(id, name)| {
                let mut row = entry.clone();
                row["agentId"] = json!(id);
                row["displayName"] = json!(name);
                row
            })
            .collect();
        let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
        let Presence::Present(agents) = reply.agents else {
            panic!("expected the identities")
        };
        data.fleet.replace(agents);
    });
    settle(rt, 4);
    for (id, name) in named {
        assert_eq!(rt.state.data.fleet.name(id), Some(*name));
    }
}

/// Queues the fleet's own list renaming the agent `id` to `name`.
pub(crate) fn rename_agent(rt: &Runtime<App>, id: &'static str, name: &'static str) {
    queue(rt, move |data| {
        data.fleet.agents.get_mut(id).unwrap().display_name = name.into();
    });
}

/// The person's own pointer or keyboard revokes at once. A screen reader's
/// press on a row's button, whether the arrows reached that row or not, and
/// a key with no physical key behind it each ask one computer check, and
/// the gate passes the revoke only once that check is confirmed.
#[test]
fn a_revoke_asks_the_computer_check_unless_the_person_pressed_it_themselves() {
    for case in [
        "pointer",
        "pointer on an unreached row",
        "physical key",
        "logical key",
        "screen reader",
        "screen reader on an unreached row",
    ] {
        let mut rt = with_revoke();
        press(&mut rt, Key::Down);
        let at = usize::from(case.ends_with("unreached row"));
        let grant = now_grant(&rt, at);
        let button = format!("permission-revoke-2-{at}");
        match case {
            "pointer" | "pointer on an unreached row" => {
                let rect = rect_of(&rt, &button).expect("the row's Revoke is drawn");
                click(&mut rt, rect);
            }
            "physical key" => hardware_key(&mut rt, Key::Delete, PhysicalKeyCode::Delete),
            "logical key" => press(&mut rt, Key::Delete),
            _ => {
                assert!(
                    rt.accessibility_action(&button, Action::Click, None),
                    "{case}"
                );
                rt.frame(0.);
            }
        }
        let operation = [rules::revoke_operation(&grant)];
        if case.starts_with("pointer") || case == "physical key" {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_eq!(crate::gate::take_authorized(), operation, "{case}");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        } else {
            assert!(requests(&rt).is_empty(), "{case} sent before the check");
            confirm_last(&mut rt, SUMMARY);
            assert_eq!(crate::gate::take_authorized(), operation, "{case}");
        }
        assert_eq!(requests(&rt), [revoke_request(&grant.id)], "{case}");
        settle(&mut rt, 6);
        assert_eq!(requests(&rt).len(), 1, "{case} sent again");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
        assert!(summaries(&mut rt).len() <= 1, "{case}");
    }
}

/// How a waiting check came out: whether it ended before its answer, and
/// then what one confirmed answer did.
fn assert_check_ended(rt: &mut Runtime<App>, ends: bool, grant: &Grant, case: &str) {
    assert_eq!(recorder(rt).asks[0].cancelled(), ends, "{case}");
    assert_eq!(answer(rt, 0, confirmed()), !ends, "{case}");
    settle(rt, 4);
    if ends {
        assert!(requests(rt).is_empty(), "{case} sent");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(admitted(rt), [], "{case}");
    } else {
        assert_eq!(requests(rt), [revoke_request(&grant.id)], "{case}");
        assert_eq!(
            crate::gate::take_authorized(),
            [rules::revoke_operation(grant)],
            "{case}"
        );
        assert_eq!(admitted(rt), [Press::Assistive], "{case}");
    }
    assert_eq!(spoken(rt), [], "{case}");
}

/// A paired computer's program is named over its group by its newest grant
/// that carries a name, so another row can rename the heading over the
/// pressed grant without changing that grant. A screen reader's waiting
/// check ends when that name changes, read straight into the window or
/// arriving, and also when it changes and changes back in one batch of
/// arrivals; the same list again leaves it to finish.
#[test]
fn the_displayed_program_name_on_another_grant_is_part_of_a_pending_revoke() {
    fn program(label: &'static str) -> impl FnOnce(&mut Data) + Send + 'static {
        landed(label, |grants| {
            grants.retain(|row| row["id"] == "grt_01" || row["id"] == "grt_02");
            for row in grants {
                row["holder"] = json!({"kind":"federated", "pairing_id":"oak", "selector":"all"});
                if row["id"] == "grt_01" {
                    row["holder"]["label"] = label.into();
                }
            }
        })
    }
    for case in [
        "identical",
        "another name",
        "another name read straight in",
        "changed back",
    ] {
        let mut rt = with_revoke();
        let _link = connect(&mut rt);
        queue(&rt, program("Oak · Calendar"));
        settle(&mut rt, 4);
        assert!(top_of(&rt, "Oak · Calendar").is_some());
        let grant = now_grant(&rt, 0);
        assert_eq!(grant.id, "grt_02");
        assert!(rt.accessibility_action("permission-revoke-2-0", Action::Click, None));
        rt.frame(0.);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
        if case == "another name read straight in" {
            // Not an arrival: the window's own check at its next poll
            // finds it.
            rt.update(|s, _| program("Oak · Planner")(&mut s.data));
        } else {
            if case != "identical" {
                queue(&rt, program("Oak · Planner"));
            }
            if case != "another name" {
                queue(&rt, program("Oak · Calendar"));
            }
        }
        rt.frame(0.);
        assert_eq!(now_grant(&rt, 0), grant);
        let name = if case.starts_with("another name") {
            "Oak · Planner"
        } else {
            "Oak · Calendar"
        };
        assert!(top_of(&rt, name).is_some());
        assert_check_ended(&mut rt, case != "identical", &grant, case);
    }
}

/// A key's check binds the permission the arrows reached, in its place in
/// that pane, for the agent whose group the pane sits in, if any, under the
/// name over its holder's group. A read that puts another permission in
/// that place ends the check, and so does one that a second read in the
/// same batch undoes before the window polls, a rename of its holder undone
/// the same way, the arrows moving to another row, the pane put in a group
/// about one agent, or another pane in its place. The same list again, an
/// edit of another row, the rename of another agent, the keyboard moving to
/// another part of the window, or the arrows moving away and back between
/// two polls leave the check to finish.
#[test]
fn a_keys_check_ends_when_another_permission_takes_its_place() {
    for case in [
        "reordered",
        "reordered and back",
        "holder renamed and back",
        "arrows moved away",
        "pane put in its holder's group",
        "another pane in its place",
        "same list again",
        "another row edited",
        "another agent renamed",
        "focus moves",
        "arrows away and back",
    ] {
        let mut rt = with_revoke();
        let _link = connect(&mut rt);
        name_agents(&mut rt, &[(HOLDER, "Dana"), ("agent-other", "Riley")]);
        assert!(
            top_of(&rt, "Dana").is_some(),
            "the holder's heading names Dana"
        );
        press(&mut rt, Key::Down);
        let grant = now_grant(&rt, 0);
        press(&mut rt, Key::Delete);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
        match case {
            // Read straight into the window's data, so the window's own
            // check at its next poll, not an arrival, finds it.
            "reordered" => rt.update(|s, _| reversed("reversed")(&mut s.data)),
            "reordered and back" => {
                queue(&rt, reversed("reversed"));
                queue(&rt, landed("back", |_| {}));
            }
            "holder renamed and back" => {
                rename_agent(&rt, HOLDER, "Interim name");
                rename_agent(&rt, HOLDER, "Dana");
            }
            "arrows moved away" => press(&mut rt, Key::Down),
            // The same permissions in the same places, now listed in a
            // group about the agent that holds them all.
            "pane put in its holder's group" => rt.update(|s, _| {
                s.set_shown_root(crate::views::Node::Group {
                    id: 9,
                    agent: HOLDER.into(),
                    root: Box::new(crate::views::Node::pane(2, Component::Permissions)),
                });
            }),
            "another pane in its place" => rt.update(|s, _| {
                s.set_shown_root(crate::views::Node::pane(4, Component::Permissions));
            }),
            "same list again" => {
                queue(&rt, landed("again", |_| {}));
                queue(&rt, landed("again and again", |_| {}));
            }
            "another row edited" => queue(&rt, another_row_edited("edited")),
            "another agent renamed" => rename_agent(&rt, "agent-other", "Interim name"),
            "focus moves" => {
                let other = rt
                    .elements()
                    .into_iter()
                    .filter(|e| e.focusable && !e.exiting)
                    .filter_map(|e| e.key)
                    .find(|key| *key != pane_key(2))
                    .expect("another part of the window takes the keyboard");
                rt.update(move |_, tx| tx.focus(other, false));
            }
            _ => rt.update(|s, _| {
                let workers = s.windows.first().panes.permissions.workers;
                let [away, back] =
                    [1, 0].map(|at| rules::picked(&s.data.permissions, None, workers, Some(at)));
                s.windows
                    .first_mut()
                    .panes
                    .permissions
                    .reach(2, Some(1), away);
                s.windows
                    .first_mut()
                    .panes
                    .permissions
                    .reach(2, Some(0), back);
            }),
        }
        rt.frame(0.);
        let ends = matches!(
            case,
            "reordered"
                | "reordered and back"
                | "holder renamed and back"
                | "arrows moved away"
                | "pane put in its holder's group"
                | "another pane in its place"
        );
        assert_check_ended(&mut rt, ends, &grant, case);
    }
}

/// A press on a row's button, by a screen reader on a row the arrows never
/// reached, binds that grant in that place but not the arrows: a read that
/// moves another permission into its place ends the check, even when a
/// second read in the same batch moves it back; the same list again, an
/// edit of another row and the arrows moving leave it to finish.
#[test]
fn a_buttons_check_binds_its_grant_in_its_place_but_not_the_arrows() {
    for case in [
        "moved away",
        "moved away and back",
        "same list again",
        "another row edited",
        "arrows move",
    ] {
        let mut rt = with_revoke();
        let _link = connect(&mut rt);
        let grant = now_grant(&rt, 1);
        assert!(rt.accessibility_action("permission-revoke-2-1", Action::Click, None));
        rt.frame(0.);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
        match case {
            "moved away" => rt.update(|s, _| reversed("reversed")(&mut s.data)),
            "moved away and back" => {
                queue(&rt, reversed("reversed"));
                queue(&rt, landed("back", |_| {}));
            }
            "same list again" => {
                queue(&rt, landed("again", |_| {}));
                queue(&rt, landed("again and again", |_| {}));
            }
            "another row edited" => queue(&rt, another_row_edited("edited")),
            _ => {
                for _ in 0..3 {
                    press(&mut rt, Key::Down);
                }
                assert_eq!(
                    rt.state.windows.first().panes.permissions.cursor[&2],
                    Some(2)
                );
            }
        }
        rt.frame(0.);
        let ends = case.starts_with("moved away");
        assert_check_ended(&mut rt, ends, &grant, case);
    }
}

/// The person's own press on a Revoke while a key's check waits, on the
/// same row or another, ends that check first and is the only revoke: the
/// check's answer, when it comes, finds nothing waiting for it.
#[test]
fn a_direct_revoke_ends_a_waiting_check_and_revokes_once() {
    for at in [0, 1] {
        let mut rt = with_revoke();
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Delete);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
        let target = now_grant(&rt, at);
        let rect = rect_of(&rt, &format!("permission-revoke-2-{at}")).unwrap();
        click(&mut rt, rect);
        assert!(recorder(&mut rt).asks[0].cancelled(), "row {at}");
        assert_eq!(admitted(&mut rt), [Press::Direct], "row {at}");
        assert_eq!(
            crate::gate::take_authorized(),
            [rules::revoke_operation(&target)],
            "row {at}"
        );
        assert_eq!(requests(&rt), [revoke_request(&target.id)], "row {at}");
        assert!(!answer(&mut rt, 0, confirmed()), "row {at}");
        settle(&mut rt, 6);
        assert_eq!(requests(&rt), [revoke_request(&target.id)], "row {at}");
        assert_eq!(crate::gate::take_authorized(), [], "row {at}");
        assert_eq!(admitted(&mut rt), [], "row {at}");
        assert_eq!(spoken(&mut rt), [], "row {at}");
        assert_eq!(summaries(&mut rt).len(), 1, "row {at}");
    }
}

/// The flow Flow details shows from the pinned flow list.
const FLOW: &str = "flow-phone-owned";
/// Flow details' Uninstall button on [`flow_beside_permissions`]'s page.
const UNINSTALL: &str = "flow-3-uninstall";

/// What Flow details sent, each write with its request.
type Placed = Rc<std::cell::RefCell<Vec<(Op, Value)>>>;

/// Flow details beside the pinned permissions on one page, both reading
/// live data, with the computer check on a recorded connection. The second
/// value collects what Flow details sends.
fn flow_beside_permissions() -> (Runtime<App>, Placed) {
    use crate::views::{Axis, Child, Extent, Node};
    let mut rt = window_of((1728., 1080.));
    let placed = Rc::new(std::cell::RefCell::new(Vec::new()));
    let calls = placed.clone();
    rt.update(move |s, tx| {
        crate::live_permission_readings(s);
        crate::live_flows_readings(s);
        crate::pane_outside(s, Component::Permissions);
        let pane = |id, component| Child {
            node: Node::pane(id, component),
            size: Extent::Fr(1.),
        };
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: vec![
                pane(3, Component::FlowDetails),
                pane(2, Component::Permissions),
            ],
        });
        s.computer_calls = Some(Calls::default());
        s.place_write_calls = Some(Box::new(move |op: Op, params: Value| {
            calls.borrow_mut().push((op, params));
            None
        }));
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 4);
    record_checks(&mut rt);
    (rt, placed)
}

/// A click on the element `key`, near its left or right end, so two clicks
/// on it are never one double click.
fn click_edge(rt: &mut Runtime<App>, key: &str, left: bool) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, [x + if left { 8. } else { w - 8. }, y, 0., h]);
}

/// Two controls that both ask the computer check, Uninstall in Flow details
/// and Revoke in Permissions, on one page: the person's own press on either
/// while the other's check waits ends that check first and is the only
/// write, and the check's answer, when it comes, finds nothing waiting.
#[test]
fn a_direct_press_on_one_checked_control_ends_the_others_waiting_check() {
    use alfonso_core::panes::flows::uninstall_operation;
    for waiting in ["revoke", "uninstall"] {
        let (mut rt, placed) = flow_beside_permissions();
        let grant = now_grant(&rt, 0);
        if waiting == "revoke" {
            press(&mut rt, Key::Down);
            press(&mut rt, Key::Delete);
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
            // Readying Uninstall reads only, and leaves the check open.
            click_edge(&mut rt, UNINSTALL, true);
            assert!(rt.state.data.flows.armed.is_some(), "Uninstall is readied");
            assert!(
                !recorder(&mut rt).asks[0].closed(),
                "readying Uninstall ended the check"
            );
            click_edge(&mut rt, UNINSTALL, false);
            assert_eq!(
                *placed.borrow(),
                [(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
            );
            assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
            assert!(requests(&rt).is_empty());
        } else {
            for _ in 0..2 {
                assert!(rt.accessibility_action(UNINSTALL, Action::Click, None));
                rt.frame(0.);
            }
            assert_eq!(
                summaries(&mut rt),
                [("Uninstall the automation Synthetic flow".to_owned(), false)]
            );
            let rect = rect_of(&rt, "permission-revoke-2-0").unwrap();
            click(&mut rt, rect);
            assert_eq!(requests(&rt), [revoke_request(&grant.id)]);
            assert_eq!(
                crate::gate::take_authorized(),
                [rules::revoke_operation(&grant)]
            );
            assert!(placed.borrow().is_empty());
        }
        assert!(
            recorder(&mut rt).asks[0].cancelled(),
            "{waiting}: the check still waits"
        );
        assert_eq!(admitted(&mut rt), [Press::Direct], "{waiting}");
        assert!(!answer(&mut rt, 0, confirmed()), "{waiting}");
        settle(&mut rt, 6);
        assert_eq!(
            requests(&rt).len() + placed.borrow().len(),
            1,
            "{waiting}: wrote again"
        );
        assert_eq!(crate::gate::take_authorized(), [], "{waiting}");
        assert_eq!(admitted(&mut rt), [], "{waiting}");
        assert_eq!(spoken(&mut rt), [], "{waiting}");
        assert_eq!(summaries(&mut rt).len(), 1, "{waiting}");
    }
}

/// The recorded listing of saved keys shared across computers shows the
/// key a Fonso holds for itself and its workers under a heading of its
/// own, right before the same key it holds alone, then the flow's.
#[test]
fn a_key_for_a_fonso_and_its_workers_is_drawn_under_its_own_heading() {
    let mut rt = window_of((1280., 800.));
    let agent = crate::rail::order(&rt.state.model, None)[0].clone();
    let reply = super::scenes::workers_reply(&agent.id);
    rt.update(move |s, _| {
        s.data
            .permissions
            .apply_read(alfonso_core::wire::permissions::inventory(&reply));
        crate::pane_outside(s, Component::Permissions);
    });
    settle(&mut rt, 3);
    let name = agent.name;
    let headings = [
        format!("{name} and its workers"),
        name,
        "The automation flow_web_index, version 3".to_owned(),
    ];
    for heading in &headings[..2] {
        let key = format!("permission-holder-avatar-2-0-{heading}");
        let face = rect_of(&rt, &key).expect("the known holder's avatar");
        let words = rt
            .elements()
            .into_iter()
            .find(|element| element.text.as_deref() == Some(heading))
            .expect("the holder's heading");
        assert!(face[0] + face[2] <= words.rect[0]);
        assert!(((face[1] + face[3] / 2.) - (words.rect[1] + words.rect[3] / 2.)).abs() < 1.);
    }
    let mut drawn: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let text = element.text?;
            headings.contains(&text).then(|| (element.rect[1], text))
        })
        .collect();
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    let drawn: Vec<String> = drawn.into_iter().map(|(_, text)| text).collect();
    assert_eq!(drawn, headings, "each heading once, in this order");

    let retired = "retired-fonso";
    let reply = super::scenes::workers_reply(retired);
    rt.update(move |s, _| {
        s.data
            .permissions
            .apply_read(alfonso_core::wire::permissions::inventory(&reply));
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, retired).is_none(), "its id is no name");
    for heading in ["A Fonso and its workers", "A Fonso"] {
        assert!(top_of(&rt, heading).is_some());
        assert!(
            rect_of(&rt, &format!("permission-holder-avatar-2-0-{heading}")).is_none(),
            "a Fonso absent from the fleet has no avatar"
        );
    }
}
