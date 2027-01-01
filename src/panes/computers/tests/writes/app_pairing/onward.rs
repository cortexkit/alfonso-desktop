//! From an unpaired computer to one whose questions the app answers, in one
//! row: each step is one press, nothing goes out without it, and a step's
//! buttons take none before they have been on the screen for the time the
//! input gate asks of a window.

use alfonso_core::panes::computers::pairing as pairing_words;
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::pairing as wire;

use super::*;
use crate::panes::computers::approvals_scenes::{off_view, on_view};
use crate::source::approval_key::TEST_DEVICE_FINGERPRINT;
use crate::source::computer_pairing;

mod steps_in_sight;
mod together;

const TITLE: &str = "Test workshop and Test station are paired.";
const NEXT: &str = "Next, add Alfonso to Test workshop. Then its Fonsos and chats show here.";
const APP_PAIRED: &str = "Alfonso can use Test workshop now.";
const READING: &str = "Reading what Test workshop allows…";
const READY: &str = "Test workshop is ready.";
const NOT_ALLOWED: &str = "Test workshop doesn’t let Test station add apps yet. Run this on Test \
                           workshop, then press Try again:";
const ALLOW: &str = "ck callosum remote-pair allow 11111111111111111111111111111111 \
                     --add-classes phone,app";
const HERE_ID: &str = "11111111111111111111111111111111";
const WINDOW: u64 = 77;

fn id() -> String {
    target_key().fingerprint()
}

fn replies(op: Op) -> Answer {
    match op {
        Op::CallosumPairOpen => Some(Ok(serde_json::to_vec(
            &json!({"window_id": WINDOW, "expires_at_ms": 4_000_000_300_000i64}),
        )
        .unwrap())),
        // The answer waits for the system's own prompt.
        Op::CallosumPairConfirm => None,
        op => answer(op),
    }
}

/// The window with the unpaired computer's row open.
fn unpaired(seen: &CallsSeen) -> Runtime<App> {
    unpaired_in((1220., 1100.), seen)
}

/// The same in a window as large as `size`.
fn unpaired_in(size: (f32, f32), seen: &CallsSeen) -> Runtime<App> {
    let mut rt = pairing_window_in(size, seen, "available", Some(APP));
    rt.update(|s, _| {
        s.computer_call = Some(seen.calls(replies));
        s.data.approval_keys.system = alfonso_core::panes::approval_key::System::Mac;
    });
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    settle(&mut rt, 2);
    rt
}

fn notice(rt: &mut Runtime<App>, step: wire::Step) {
    rt.update(|s, _| {
        let generation = s.data.computer_pairing.generation();
        computer_pairing::arrive(&mut s.data, generation, Ok(step));
    });
    settle(rt, 2);
}

fn code() -> wire::Step {
    wire::Step::Code {
        code: "082 917".into(),
        confirm_by: 4_000_000_120_000,
        peer_confirmed: true,
        takes_place_of: None,
    }
}

fn list(rt: &mut Runtime<App>, state: &str) {
    rt.update(|s, _| {
        if let Some(Ok(list)) = &mut s.data.computers.read {
            list.devices[0].state = state.into();
        }
    });
    settle(rt, 2);
}

/// The computers end paired, as both people said the codes match.
fn computers_paired(rt: &mut Runtime<App>) {
    notice(
        rt,
        wire::Step::Paired {
            name: NAME.into(),
            typed: false,
            took_place_of: None,
        },
    );
    list(rt, "paired");
}

/// Past the time a new step's buttons take no press.
fn read_it(rt: &mut Runtime<App>) {
    rt.frame(0.6);
}

/// A window at the first step after "They match".
fn paired(seen: &CallsSeen) -> Runtime<App> {
    let mut rt = unpaired(seen);
    key(&mut rt, "p");
    notice(&mut rt, code());
    key(&mut rt, "m");
    computers_paired(&mut rt);
    wait_until(&mut rt, TITLE, |rt| shows(rt, TITLE));
    rt
}

/// The account's word that the app was let in.
fn app_granted(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.paired_for_test(vec![id()]);
        account.record_state(joined(Some(PairingState::Finished(
            PairingOutcome::Granted,
        ))));
    });
    settle(rt, 3);
}

/// The computer's approvals, read over a link: nothing is set up there.
fn approvals_read(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let facts = PairingFacts {
            computer: "01".repeat(32),
            device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
            pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
        };
        s.data.approval_keys.test_bind(&id(), &facts, false);
    });
    settle(rt, 2);
}

fn approvals_on(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.data.approval_keys.scene(&id(), on_view(false)));
    settle(rt, 2);
}

fn planned(rt: &Runtime<App>) -> Vec<&'static str> {
    rt.state.data.approval_keys.test_planned()
}

fn connecting(rt: &mut Runtime<App>, seen: &CallsSeen) {
    let notice = json!({"state": "connecting", "attempt_id": ATTEMPT});
    watch(rt, seen, vec![serde_json::to_vec(&notice).unwrap()], false);
}

/// Whether a control a screen reader calls `label` is drawn, pressable or not.
fn drawn(rt: &Runtime<App>, label: &str) -> Option<bool> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "button" && offers(e, label))
        .map(|e| !e.disabled)
}

/// The whole way, `press` standing for the pointer or the keyboard: each step
/// sends one thing for its one press, and the row ends as a paired one's.
fn whole_way(go: impl Fn(&mut Runtime<App>, &str, Key)) {
    let seen = CallsSeen::default();
    let mut rt = unpaired(&seen);
    connecting(&mut rt, &seen);
    let letter = |letter: &str| Key::Text(letter.into());
    assert_eq!(drawn(&rt, "Pair this app"), None, "two ways to pair");
    assert!(!shows(
        &rt,
        "This app isn’t paired with Test workshop, so it can’t show its chats and approvals."
    ));
    go(&mut rt, &format!("Pair with {NAME}"), letter("p"));
    assert_eq!(seen.ops(), [Op::CallosumPairOpen]);
    assert_eq!(drawn(&rt, "Pair this app"), None, "two ways to pair");
    notice(&mut rt, code());
    go(&mut rt, "They match", letter("m"));
    assert_eq!(seen.ops(), [Op::CallosumPairOpen, Op::CallosumPairConfirm]);
    computers_paired(&mut rt);
    assert!(shows(&rt, TITLE) && shows(&rt, NEXT));
    assert_eq!(seen.ops().len(), 2, "a step went out without a press");
    read_it(&mut rt);
    go(&mut rt, "Pair this app", letter("o"));
    assert_eq!(opens(&seen).len(), 1);
    assert!(shows(&rt, CONNECTING), "the app's pairing isn't in the row");
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(CONNECTING))
            .count(),
        1,
        "the app's pairing shows twice"
    );
    app_granted(&mut rt);
    assert!(shows(&rt, APP_PAIRED) && shows(&rt, READING));
    assert_eq!(drawn(&rt, "Set up"), Some(false));
    approvals_read(&mut rt);
    assert_eq!(drawn(&rt, "Set up"), Some(true));
    assert!(planned(&rt).is_empty(), "Set up went out without a press");
    read_it(&mut rt);
    go(&mut rt, "Set up", letter("s"));
    assert_eq!(planned(&rt), ["confirm"]);
    approvals_on(&mut rt);
    assert!(shows(&rt, READY));
    read_it(&mut rt);
    go(&mut rt, "Done", Key::Enter);
    assert!(!shows(&rt, READY));
    assert!(labelled(&rt, &format!("Unpair {NAME}")).is_some());
    assert_eq!(opens(&seen).len(), 1);
}

#[test]
fn onward_the_whole_way_goes_by_pointer() {
    whole_way(|rt, label, _| {
        rt.frame(0.6);
        hit(rt, label);
    });
}

#[test]
fn onward_the_whole_way_goes_by_keyboard_alone() {
    whole_way(|rt, _, key| {
        press(rt, key);
        settle(rt, 2);
    });
}

/// The next step comes up under the pointer that just pressed the last one.
/// Neither the second click of a double click nor any press within the
/// gate's waiting time does anything there; the same press after it does.
#[test]
fn onward_a_double_click_on_they_match_presses_nothing_of_the_next_step() {
    let seen = CallsSeen::default();
    let mut rt = unpaired(&seen);
    key(&mut rt, "p");
    notice(&mut rt, code());
    let at = labelled(&rt, "They match").unwrap();
    click(&mut rt, at);
    computers_paired(&mut rt);
    crate::gate::take_attempted();
    for label in ["Not now", "Pair this app"] {
        let button = labelled(&rt, label).unwrap();
        click(&mut rt, button);
        settle(&mut rt, 1);
    }
    key(&mut rt, "o");
    press(&mut rt, Key::Escape);
    assert!(shows(&rt, TITLE), "Not now took a press at once");
    assert!(
        opens(&seen).is_empty(),
        "Pair this app took a press at once"
    );
    assert!(crate::gate::take_attempted().is_empty());
    read_it(&mut rt);
    key(&mut rt, "o");
    assert_eq!(opens(&seen).len(), 1);
}

/// A press that began on one step's button and ends on the next step's does
/// nothing, however long it was held.
#[test]
fn onward_a_press_held_across_a_step_doesnt_press_the_next() {
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    read_it(&mut rt);
    let [x, y, w, h] = labelled(&rt, "Pair this app").unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    app_granted(&mut rt);
    approvals_read(&mut rt);
    read_it(&mut rt);
    let [left, top, wide, high] = labelled(&rt, "Set up").expect("the next step");
    assert!(
        (left..left + wide).contains(&x) && (top..top + high).contains(&y),
        "the next step isn't under the pointer, so this shows nothing"
    );
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(opens(&seen).is_empty());
    assert!(planned(&rt).is_empty(), "the release pressed Set up");
}

/// "Not now" at each place ends the way there: the row shows what a computer
/// paired that far shows, and nothing is sent.
#[test]
fn onward_not_now_at_each_place_leaves_the_row_as_a_paired_ones() {
    for place in ["paired", "failed", "set up"] {
        for pointer in [true, false] {
            let seen = CallsSeen::default();
            let mut rt = paired(&seen);
            match place {
                "failed" => fail(&mut rt, &seen, "fed_target_unavailable"),
                "set up" => {
                    app_granted(&mut rt);
                    approvals_read(&mut rt);
                }
                _ => {}
            }
            let sent = seen.ops().len();
            read_it(&mut rt);
            if pointer {
                hit(&mut rt, "Not now");
            } else {
                press(&mut rt, Key::Escape);
            }
            settle(&mut rt, 2);
            assert_eq!(drawn(&rt, "Not now"), None, "{place}");
            assert!(
                labelled(&rt, &format!("Unpair {NAME}")).is_some(),
                "{place}: not a paired computer's row"
            );
            // What is left is offered where it was before.
            assert_eq!(
                drawn(&rt, "Pair this app"),
                (place != "set up").then_some(true),
                "{place}"
            );
            assert_eq!(
                drawn(&rt, "Set up…"),
                (place == "set up").then_some(true),
                "{place}"
            );
            assert_eq!(seen.ops().len(), sent, "{place}: Not now sent something");
            assert!(rt.state.panes.computers.account.pairing.is_none());
        }
    }
}

/// The app's pairing fails for Callosum's `reason`.
fn fail(rt: &mut Runtime<App>, seen: &CallsSeen, reason: &str) {
    let failed = json!({"state": "failed", "attempt_id": ATTEMPT, "reason": reason});
    watch(rt, seen, vec![serde_json::to_vec(&failed).unwrap()], false);
    read_it(rt);
    key(rt, "o");
    wait_until(rt, "Try again", |rt| labelled(rt, "Try again").is_some());
}

/// A computer that doesn't let this one add apps gives the command that
/// allows it, which y and the button copy, and a new try in the same place.
#[test]
fn onward_a_refusal_gives_the_command_and_try_again_asks_once_more() {
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    fail(&mut rt, &seen, "fed_not_allowed");
    assert!(shows(&rt, NOT_ALLOWED) && shows(&rt, ALLOW));
    assert!(!shows(&rt, NEXT), "back at the first step");
    assert!(labelled(&rt, pairing_words::COPY_COMMAND).is_some());
    key(&mut rt, pairing_words::COPY_COMMAND_KEY);
    settle(&mut rt, 2);
    assert_eq!(clipboard.content().unwrap().text(), ALLOW);
    assert!(labelled(&rt, "Copied").is_some());
    assert_eq!(opens(&seen).len(), 1);

    connecting(&mut rt, &seen);
    read_it(&mut rt);
    hit(&mut rt, "Try again");
    assert_eq!(opens(&seen).len(), 2);
    wait_until(&mut rt, CONNECTING, |rt| shows(rt, CONNECTING));
    assert!(!shows(&rt, NOT_ALLOWED));
}

/// The refusal that the command doesn't help, and any other, show their own
/// words and no command.
#[test]
fn onward_only_the_refusal_that_means_it_gives_the_command() {
    for reason in ["fed_class_not_allowed", "fed_pairing_busy"] {
        let seen = CallsSeen::default();
        let mut rt = paired(&seen);
        fail(&mut rt, &seen, reason);
        assert!(!shows(&rt, NOT_ALLOWED) && !shows(&rt, ALLOW), "{reason}");
        assert_eq!(labelled(&rt, pairing_words::COPY_COMMAND), None, "{reason}");
    }
}

/// The account library goes on reporting how the last attempt ended until the
/// new one has begun: that is not the new one's end.
#[test]
fn onward_a_new_try_isnt_ended_by_the_last_ones_end() {
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    connecting(&mut rt, &seen);
    read_it(&mut rt);
    key(&mut rt, "o");
    let expired = || {
        joined(Some(PairingState::Finished(PairingOutcome::NotGranted(
            NotGrantedReason::Ended(PairingFailure::Expired),
        ))))
    };
    rt.update(|s, _| s.panes.computers.account.record_state(expired()));
    let words = "The pairing wasn’t confirmed in time. Nothing was paired.";
    wait_until(&mut rt, words, |rt| shows(rt, words));
    assert!(rt.state.panes.computers.account.pairing.is_none());
    connecting(&mut rt, &seen);
    read_it(&mut rt);
    key(&mut rt, "o");
    settle(&mut rt, 3);
    assert_eq!(opens(&seen).len(), 2);
    assert!(!shows(&rt, words), "the last end ended the new try");
    assert!(shows(&rt, CONNECTING));
    // The new one's own end counts, though it is the same.
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.record_state(joined(Some(PairingState::Connecting)));
    });
    settle(&mut rt, 2);
    rt.update(|s, _| s.panes.computers.account.record_state(expired()));
    wait_until(&mut rt, words, |rt| shows(rt, words));
}

/// Closing the row keeps the step, a failed one too. Opened again, its
/// buttons are new on the screen and wait again.
#[test]
fn onward_a_closed_row_keeps_its_step() {
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    read_it(&mut rt);
    press(&mut rt, Key::Left);
    settle(&mut rt, 2);
    assert!(!shows(&rt, TITLE));
    press(&mut rt, Key::Right);
    settle(&mut rt, 2);
    assert!(shows(&rt, TITLE) && shows(&rt, NEXT));
    key(&mut rt, "o");
    assert!(opens(&seen).is_empty(), "a row just opened took a press");
    fail(&mut rt, &seen, "fed_not_allowed");
    press(&mut rt, Key::Left);
    settle(&mut rt, 3);
    press(&mut rt, Key::Right);
    settle(&mut rt, 2);
    assert!(shows(&rt, NOT_ALLOWED), "the failure went with the row");
    assert_eq!(opens(&seen).len(), 1);
}

/// Two windows share a computer's step, and each has its own gate: what one
/// window shows is never pressed from another that doesn't show it, and Not
/// now in one ends it in both.
#[test]
fn onward_two_windows_share_the_step_and_press_for_themselves() {
    const B: &str = "b";
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    let pane = pane_id(&rt);
    rt.update(|s, _| {
        s.open_test_window(B);
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(now);
    });
    read_it(&mut rt);
    let in_b = |rt: &mut Runtime<App>, act: &dyn Fn(&mut App, &mut rune::Tx) -> bool| {
        let mut took = false;
        rt.set_window_key(Some(B));
        rt.update(|s, tx| took = act(s, tx));
        rt.set_window_key(None);
        took
    };
    let o =
        |s: &mut App, tx: &mut rune::Tx| super::super::super::super::onward::key(s, pane, "o", tx);
    assert!(!in_b(&mut rt, &o), "a closed row took the key");
    in_b(&mut rt, &|s, tx| {
        let window = s.windows.id_of(tx.window_key());
        disclose(s, window, pane, &id(), Disclosure::Open);
        true
    });
    // Its row is open now, but the window hasn't drawn the step.
    assert!(in_b(&mut rt, &o));
    assert!(opens(&seen).is_empty(), "a step never seen took a press");
    assert!(shows(&rt, TITLE), "the first window lost its step");
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(!shows(&rt, TITLE));
    assert!(
        !in_b(&mut rt, &o),
        "Not now left the step in the other window"
    );
}

/// A window a script drives shows the steps and sends nothing.
#[test]
fn onward_a_window_a_script_drives_sends_nothing() {
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    let sent = seen.ops().len();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    read_it(&mut rt);
    key(&mut rt, "o");
    hit(&mut rt, "Pair this app");
    app_granted(&mut rt);
    approvals_read(&mut rt);
    read_it(&mut rt);
    key(&mut rt, "s");
    assert_eq!(seen.ops().len(), sent);
    assert!(planned(&rt).is_empty());
}

/// An app that was paired before leaves out its step; a key that is set up
/// too leaves out both.
#[test]
fn onward_a_step_that_is_done_is_left_out() {
    for on in [false, true] {
        let seen = CallsSeen::default();
        let mut rt = unpaired(&seen);
        rt.update(|s, _| {
            s.panes.computers.account.paired_for_test(vec![id()]);
            let view = if on { on_view(false) } else { off_view() };
            s.data.approval_keys.scene(&id(), view);
        });
        key(&mut rt, "p");
        notice(&mut rt, code());
        key(&mut rt, "m");
        computers_paired(&mut rt);
        assert!(!shows(&rt, TITLE) && drawn(&rt, "Pair this app").is_none());
        assert_eq!(shows(&rt, READY), on);
        assert_eq!(shows(&rt, APP_PAIRED), !on);
    }
}

/// An app that isn't in the account joins it from the strip, which sends
/// nothing, and the strip goes on once it is in.
#[test]
fn onward_an_app_outside_the_account_joins_it_first() {
    let seen = CallsSeen::default();
    let mut rt = unpaired(&seen);
    rt.update(|s, _| {
        s.panes.computers.account = Driver::for_test(RuntimeState::NotJoined { reason: None });
    });
    key(&mut rt, "p");
    notice(&mut rt, code());
    key(&mut rt, "m");
    computers_paired(&mut rt);
    let first = "Next, add Alfonso to your account. Then its Fonsos and chats can show here.";
    let finish = "Finish joining your account first, then this goes on.";
    assert!(shows(&rt, TITLE) && shows(&rt, first));
    let sent = seen.ops().len();
    read_it(&mut rt);
    key(&mut rt, "i");
    assert!(shows(&rt, finish), "the join isn't under way");
    assert!(labelled(&rt, "Passkey").is_some(), "no way to sign in");
    // Esc leaves the sign-in, not the way.
    read_it(&mut rt);
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(shows(&rt, first), "leaving the sign-in ended the way");
    assert_eq!(seen.ops().len(), sent);
    rt.update(|s, _| {
        let mut account = Driver::for_test(joined(None));
        account.own = Some(APP.into());
        account.targets_for_test(vec![PairingTarget {
            key: target_key(),
            name: NAME.into(),
            direct: vec![],
            relay: false,
        }]);
        s.panes.computers.account = account;
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, NEXT));
    assert_eq!(drawn(&rt, "Pair this app"), Some(true));
}

/// Unpaired again from the other side, the row offers the pairing anew and
/// not the app's.
#[test]
fn onward_an_unpairing_there_ends_the_way() {
    let seen = CallsSeen::default();
    let mut rt = paired(&seen);
    list(&mut rt, "available");
    settle(&mut rt, 2);
    assert!(!shows(&rt, TITLE));
    assert_eq!(drawn(&rt, "Pair this app"), None);
    assert!(labelled(&rt, &format!("Pair with {NAME}")).is_some());
}

/// The command to type on the other computer is copied by its button or y,
/// which then doesn't copy the pairing id; the button reads "Copied" until
/// the strip changes, and takes no more room for it.
#[test]
fn onward_the_command_is_copied_and_says_so_until_the_strip_changes() {
    let seen = CallsSeen::default();
    let mut rt = unpaired(&seen);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    key(&mut rt, "y");
    assert_eq!(clipboard.content().unwrap().text(), id());
    key(&mut rt, "p");
    notice(
        &mut rt,
        wire::Step::Waiting {
            peer_still_paired: false,
        },
    );
    let command = format!("ck callosum pair --computer {HERE_ID}");
    let copy = labelled(&rt, pairing_words::COPY_COMMAND).expect("Copy beside the command");
    let pane = pane_id(&rt);
    let hints = super::super::super::super::hints(
        &crate::state::InWindow::new(&rt.state, crate::state::FIRST),
        pane,
    );
    assert!(hints.contains(&("y", "Copy the command")));
    key(&mut rt, "y");
    settle(&mut rt, 2);
    assert_eq!(clipboard.content().unwrap().text(), command);
    assert_eq!(labelled(&rt, "Copied"), Some(copy), "the button moved");
    let copies = clipboard.revision();
    click(&mut rt, copy);
    settle(&mut rt, 2);
    assert_eq!(clipboard.revision(), copies + 1);
    rt.frame(5.);
    assert!(labelled(&rt, "Copied").is_some(), "it didn't last");
    notice(
        &mut rt,
        wire::Step::Connecting {
            peer_still_paired: false,
        },
    );
    assert!(labelled(&rt, "Copied").is_none(), "the strip changed");
    assert!(labelled(&rt, pairing_words::COPY_COMMAND).is_some());
    assert_eq!(seen.ops(), [Op::CallosumPairOpen]);
}

/// The card about chats on the other computer leads to the same pairing: its button
/// opens it once, through the gate, with the row under the cursor.
#[test]
fn onward_the_account_card_leads_to_the_same_pairing() {
    let seen = CallsSeen::default();
    let mut rt = pairing_window(&seen, "available", Some(APP));
    rt.update(|s, _| s.computer_call = Some(seen.calls(replies)));
    assert!(shows(
        &rt,
        "Pair with Test workshop to see its chats, permissions and settings too."
    ));
    crate::gate::take_authorized();
    hit(&mut rt, &format!("Pair with {NAME}"));
    assert_eq!(seen.ops(), [Op::CallosumPairOpen]);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(
        (passed[0].kind, passed[0].target.as_str()),
        ("callosum.pairing_computer_open", id().as_str())
    );
    assert!(
        shows(&rt, "Waiting for Test workshop"),
        "the row isn't open"
    );
    assert!(!shows(
        &rt,
        "Pair with Test workshop to see its chats, permissions and settings too."
    ));
}

/// The offer to pair the computers is put away after the app has a pairing.
#[test]
fn onward_the_account_card_stays_true_with_another_computer_paired() {
    let seen = CallsSeen::default();
    let mut rt = pairing_window(&seen, "available", Some(APP));
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.paired_for_test(vec!["ffffffffffffffffffffffffffffffff".into()]);
    });
    settle(&mut rt, 2);
    assert!(!shows(
        &rt,
        "This app can’t open the chats on Test workshop yet."
    ));
}

/// The lines about a missing computer stand under the list while this
/// computer is in the account, with no, one or many computers, and each
/// command is copied by its button. They aren't there before the account's
/// list has arrived.
#[test]
fn onward_a_missing_computer_has_its_commands_under_the_list() {
    let seen = CallsSeen::default();
    let mut left = None;
    for count in [0usize, 1, 6] {
        let mut rt = pairing_window(&seen, "available", Some(APP));
        rt.update(|s, _| {
            if let Some(Ok(list)) = &mut s.data.computers.read {
                let one = list.devices[0].clone();
                list.devices = (0..count)
                    .map(|n| Candidate {
                        fingerprint: format!("{n:032x}"),
                        name: format!("Computer {n}"),
                        ..one.clone()
                    })
                    .collect();
            }
        });
        settle(&mut rt, 3);
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        let ask = top_of(&rt, "Is a computer missing? Run").expect("the question");
        assert!(shows(&rt, "If CortexKit is already set up there, run"));
        assert!(shows(&rt, "ck setup") && shows(&rt, "ck account login --pair"));
        let words = format!("computers-{}-missing", pane_id(&rt));
        let words = crate::screen_tests::rect_of(&rt, &words).unwrap();
        // They keep one place at the left of the page, however many there are.
        assert_eq!(words[0], *left.get_or_insert(words[0]));
        if let Some(last) = count.checked_sub(1) {
            assert!(ask > top_of(&rt, &format!("Computer {last}")).unwrap());
            assert!(!shows(&rt, "No other computer is connected yet."));
        } else {
            let list = top_of(&rt, "No other computer is connected yet.").unwrap();
            assert!(
                ask > list && ask - list < 60.,
                "the lines stand {} points under the empty list",
                ask - list
            );
        }
        for command in ["ck setup", "ck account login --pair"] {
            hit(&mut rt, &format!("Copy {command}"));
            settle(&mut rt, 1);
            assert_eq!(clipboard.content().unwrap().text(), command);
            assert!(labelled(&rt, "Copied").is_some());
        }
        rt.frame(2.1);
        settle(&mut rt, 2);
        assert!(labelled(&rt, "Copied").is_none(), "Copied stayed");
        rt.update(|s, _| {
            if let Some(Ok(list)) = &mut s.data.computers.read {
                list.registry = "waiting".into();
            }
        });
        settle(&mut rt, 2);
        assert!(!shows(&rt, "Is a computer missing? Run"));
    }
    assert!(seen.ops().is_empty());
}
