//! The Permissions page with paired computers, driven through its window:
//! what it reads, how a press by pointer or keyboard reaches one computer's
//! row and no other's, what a late or lost answer changes, and that nothing
//! moves or is built again for nothing.

use alfonso_core::panes::permissions::elsewhere::Reach;
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use rune::{Key, KeyEvent, Mods, PhysicalKeyCode};

use super::*;
use crate::holder::pane_key;
use crate::panes::permissions::elsewhere::{card_key, revoke_key};
use crate::panes::permissions::tests::hardware_key;
use crate::screen_tests::kept_rows::List;
use crate::screen_tests::{click, pane_cells, rect_of, settle, top_of};
use crate::source::permission_reads::elsewhere::written;
use crate::views::Component;

const PANE: u64 = 2;

/// An ordinary permission `id` that `module` holds for the module `holder`,
/// for `subject`.
fn row(id: &str, holder: &str, subject: &str) -> Value {
    json!({
        "id": id, "module": "plexus", "scope": "action_rule",
        "subject_label": subject, "scope_label": "to anyone", "granted_at_ms": 1,
        "holder": {"kind": "module", "module_id": holder, "label": holder},
    })
}

fn listing(version: &str, rows: &[Value]) -> Value {
    plexus_list(version, &Value::Array(rows.to_vec()))
}

/// A computer that lists `rows` and takes their revokes.
fn computer(rows: &[Value]) -> Arc<Recorder> {
    let computer = Recorder::new();
    computer
        .reply(LIST, success(&listing("one", rows)))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    computer.offer(&ROWS);
    computer
}

impl Rig {
    /// The page alone in the settled window, holding the keyboard, with
    /// `rows` as this computer's own.
    fn page(&mut self, rows: &[Value]) {
        let own = permissions::inventory(&listing("here", rows));
        self.rt.update(move |s, tx| {
            crate::pane_outside(s, Component::Permissions);
            s.data.apply_permission_inventory(own);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            tx.focus(pane_key(PANE), false);
        });
        settle(&mut self.rt, 3);
    }

    fn ready(&mut self, machines: &[&'static str]) {
        let machines = machines.to_vec();
        self.until("every computer's rows", move |s| {
            machines.iter().all(|machine| current(s, machine))
        });
        settle(&mut self.rt, 3);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.rt.frame(0.);
    }

    fn press(&mut self, key: &str) {
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.rt, rect);
        settle(&mut self.rt, 2);
    }

    /// The red button of the question on top; none while there is none.
    fn confirm(&self) -> Option<String> {
        self.rt
            .elements()
            .iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key.clone())
            .find(|key| key.starts_with("permission-review-revoke-"))
    }

    /// Whether another computer's row says that it counts only there.
    fn says_where(&self) -> bool {
        self.says("To anyone, only on this computer")
    }

    fn says(&self, words: &str) -> bool {
        top_of(&self.rt, words).is_some()
    }
}

#[test]
fn standing_permissions_keep_paired_rows_until_a_requested_reread_answers() {
    use crate::test_support::waiting::hold_reply;

    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[]);
    rig.ready(&[WORKSHOP_BOX]);
    let card = card_key(PANE, WORKSHOP_BOX, &rig.row(WORKSHOP_BOX, "7"));
    let draw = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(card.as_str()))
    };
    let before = draw(&rig.rt).expect("the paired permission");
    assert_eq!(before.opacity, 1.);
    let asked = lists(&workshop).len();
    workshop.replace_reply_when(LIST, json!({}), &success(&listing("two", &[])));
    let release = hold_reply(&workshop, LIST);
    rig.rt.update(|s, _| {
        s.data.retry_paired_permissions(WORKSHOP_BOX);
        s.wake_for_poll();
    });
    rig.until("the paired reread is held", |_| {
        lists(&workshop).len() > asked
    });
    settle(&mut rig.rt, 3);
    let held = draw(&rig.rt).expect("the previous permission is still drawn");
    assert_eq!((held.path, held.rect), (before.path, before.rect));
    assert_eq!(held.opacity, 0.55);
    release();
    rig.until("the new list replaces the old row", |s| {
        rows(s, WORKSHOP_BOX).is_empty()
    });
    settle(&mut rig.rt, 3);
    assert!(draw(&rig.rt).is_none());
}

/// One click on another computer's row asks, naming the computer, and sends
/// nothing. The question's own button passes the gate once, for exactly that
/// computer and row, and that computer alone gets the one revoke. Its fresh
/// list then takes the row away.
#[test]
fn a_click_asks_and_the_answer_goes_to_that_computer_once() {
    let shared_id = row("7", "Cedar", "Notion");
    let workshop = computer(std::slice::from_ref(&shared_id));
    let shed = computer(std::slice::from_ref(&shared_id));
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.page(&[row("7", "Cedar", "Notion")]);
    rig.ready(&[WORKSHOP_BOX, SHED_BOX]);
    assert!(rig.says_where());
    let grant = rig.row(WORKSHOP_BOX, "7");
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    rig.press(&revoke_key(PANE, WORKSHOP_BOX, &grant));
    let confirm = rig.confirm().expect("the question");
    assert!(crate::gate::take_attempted().is_empty(), "it only asks");
    assert!(writes(&workshop, REVOKE).is_empty());

    workshop.replace_reply_when(LIST, json!({}), &success(&listing("two", &[])));
    rig.press(&confirm);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0], revoke_operation(WORKSHOP_BOX, &grant));
    rig.until("the row gone from the workshop", |s| {
        rows(s, WORKSHOP_BOX).is_empty()
    });
    settle(&mut rig.rt, 3);
    assert_eq!(
        writes(&workshop, REVOKE),
        [json!({"id": "7", "module": "plexus"})]
    );
    assert!(writes(&shed, REVOKE).is_empty());
    assert!(rig.confirm().is_none(), "the question closed");
    let last = lists(&workshop).pop().unwrap();
    assert!(last.get("since_version").is_none(), "the whole list");
    assert!(rect_of(&rig.rt, &card_key(PANE, WORKSHOP_BOX, &grant)).is_none());
    let left = rig.row(SHED_BOX, "7");
    assert!(rect_of(&rig.rt, &card_key(PANE, SHED_BOX, &left)).is_some());
}

/// The arrows go through one list. With the same id on this computer and two
/// others, the key acts on the one reached.
#[test]
fn the_keyboard_revokes_the_row_it_reached_among_three_with_one_id() {
    let same = row("7", "Cedar", "Notion");
    let workshop = computer(std::slice::from_ref(&same));
    let shed = computer(std::slice::from_ref(&same));
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.page(&[same]);
    rig.ready(&[WORKSHOP_BOX, SHED_BOX]);
    crate::gate::take_authorized();
    rig.key(Key::Home);
    rig.key(Key::Down);
    rig.key(Key::Down);
    rig.key(Key::Text("x".into()));
    settle(&mut rig.rt, 2);
    let confirm = rig.confirm().expect("the question");
    let focused = confirm.clone();
    rig.rt.update(move |_, tx| tx.focus(focused, true));
    rig.rt.frame(0.);
    hardware_key(&mut rig.rt, Key::Enter, PhysicalKeyCode::Enter);
    rig.until("the shed's revoke", |_| writes(&shed, REVOKE).len() == 1);
    let grant = rig.row(SHED_BOX, "7");
    assert_eq!(
        crate::gate::take_authorized(),
        [revoke_operation(SHED_BOX, &grant)]
    );
    rig.idle();
    assert_eq!(writes(&shed, REVOKE).len(), 1);
    assert!(writes(&workshop, REVOKE).is_empty());
    assert!(
        rig.here.asked().iter().all(|asked| asked.method != REVOKE),
        "nor this computer"
    );
}

/// The workshop is paired anew, under another key, while its answer to a
/// revoke is on its way. It is another computer then: the answer says
/// nothing of its rows, which come from a fresh list, and a question asked
/// about the earlier one sends nothing.
#[test]
fn an_answer_from_before_a_computer_was_paired_anew_counts_for_nothing() {
    let rows_there = [row("7", "Cedar", "Notion"), row("8", "Cedar", "Gmail")];
    let workshop = computer(&rows_there);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[]);
    rig.ready(&[WORKSHOP_BOX]);
    let (seven, eight) = (rig.row(WORKSHOP_BOX, "7"), rig.row(WORKSHOP_BOX, "8"));
    let answer = workshop.pause_reply(REVOKE);
    rig.press(&revoke_key(PANE, WORKSHOP_BOX, &seven));
    let confirm = rig.confirm().expect("the question");
    rig.press(&confirm);
    rig.until("the revoke on its way", |_| {
        writes(&workshop, REVOKE).len() == 1
    });
    assert_eq!(
        outcome(&rig.rt.state, WORKSHOP_BOX, &seven),
        Some(Revoke::Sending)
    );
    rig.press(&revoke_key(PANE, WORKSHOP_BOX, &eight));
    let stale = rig.confirm().expect("a question about the other row");

    let again = computer(&rows_there);
    rig.pair(&[("workshop-paired-anew", WORKSHOP_BOX, &again)]);
    rig.until("the new pairing's own list", |s| {
        !lists(&again).is_empty() && current(s, WORKSHOP_BOX)
    });
    settle(&mut rig.rt, 2);
    if rect_of(&rig.rt, &stale).is_some() {
        rig.press(&stale);
    }
    answer.send(()).unwrap();
    rig.idle();
    assert_eq!(outcome(&rig.rt.state, WORKSHOP_BOX, &seven), None);
    assert_eq!(rows(&rig.rt.state, WORKSHOP_BOX).len(), 2);
    assert_eq!(writes(&workshop, REVOKE).len(), 1);
    assert!(writes(&again, REVOKE).is_empty(), "nothing is sent again");
}

/// The answer to a revoke is lost. The row says that it may still count, the
/// app sends nothing again, and one fresh whole list of that computer settles
/// it: the row it still has can be revoked once more by a press of its own.
#[test]
fn a_lost_answer_is_settled_by_a_fresh_list() {
    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    workshop.replace_answer(
        REVOKE,
        json!({}),
        Err(PairedError::Failed(PairedFailure::AnswerGone)),
    );
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[]);
    rig.ready(&[WORKSHOP_BOX]);
    let grant = rig.row(WORKSHOP_BOX, "7");
    let list = workshop.pause_reply(LIST);
    let read = lists(&workshop).len();
    let revoke = revoke_key(PANE, WORKSHOP_BOX, &grant);
    rig.press(&revoke);
    let confirm = rig.confirm().expect("the question");
    rig.press(&confirm);
    rig.until("the lost answer", |s| {
        outcome(s, WORKSHOP_BOX, &grant) == Some(Revoke::Unknown)
    });
    settle(&mut rig.rt, 2);
    assert!(rig.says(&Revoke::Unknown.words()));
    // The button keeps its place, and asks nothing while the answer is open.
    rig.press(&revoke);
    assert!(rig.confirm().is_none());
    list.send(()).unwrap();
    rig.until("the row settled", |s| {
        outcome(s, WORKSHOP_BOX, &grant).is_none()
    });
    rig.idle();
    assert_eq!(lists(&workshop).len(), read + 1, "one list");
    assert!(lists(&workshop)[read].get("since_version").is_none());
    assert_eq!(writes(&workshop, REVOKE).len(), 1, "sent once");
    assert!(rect_of(&rig.rt, &revoke).is_some());
}

/// A list that says what the one before did builds neither the pane nor any
/// row again.
#[test]
fn a_read_that_brings_the_same_builds_nothing() {
    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[row("1", "Cedar", "Gmail")]);
    rig.ready(&[WORKSHOP_BOX]);
    rig.idle();
    let counts = |rig: &Rig| {
        (
            written(&rig.rt.state.data),
            pane_cells::builds_of(PANE),
            List::Permissions.count(),
        )
    };
    let before = counts(&rig);
    let read = lists(&workshop).len();
    rig.want(WORKSHOP_BOX, 90);
    rig.until("another read", |s| {
        lists(&workshop).len() == read + 1 && current(s, WORKSHOP_BOX)
    });
    rig.idle();
    assert_eq!(lists(&workshop)[read]["since_version"], "one");
    assert_eq!(counts(&rig), before);
}

/// Another computer's answer puts a row above the one under the pointer. It
/// stays under the pointer, though the list was too short to scroll.
#[test]
fn the_row_under_the_pointer_stays_when_another_computer_answers() {
    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    let list = workshop.pause_reply(LIST);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[row("1", "Cedar", "Gmail"), row("2", "Marble", "Calendar")]);
    rig.until("the read on its way", |_| lists(&workshop).len() == 1);
    settle(&mut rig.rt, 3);
    let card = "permission-2-1";
    let [x, y, w, h] = rect_of(&rig.rt, card).expect("Marble's card");
    rig.rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rig.rt, 2);
    list.send(()).unwrap();
    rig.ready(&[WORKSHOP_BOX]);
    settle(&mut rig.rt, 5);
    assert!(rig.says_where(), "the row came in");
    let now = rect_of(&rig.rt, card).expect("Marble's card")[1];
    assert!((now - y).abs() < 0.5, "from {y} to {now}");

    // Away from the list, the room under it goes.
    rig.rt.pointer_move(1., 1.);
    rig.rt.update(|_, tx| tx.blur());
    settle(&mut rig.rt, 3);
    let kept = rect_of(&rig.rt, card).expect("Marble's card")[1];
    assert!(kept >= y, "the list starts at its top again");
}

/// Rows of a computer that isn't connected stay, with a line over the list,
/// and take no press.
#[test]
fn the_rows_of_a_computer_that_went_stay_and_take_no_press() {
    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[row("1", "Cedar", "Gmail")]);
    rig.ready(&[WORKSHOP_BOX]);
    let grant = rig.row(WORKSHOP_BOX, "7");
    rig.rt.update(|s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]);
    });
    rig.until("the workshop away", |s| {
        s.data
            .permissions_elsewhere()
            .iter()
            .all(|held| held.reach == Reach::Away)
    });
    settle(&mut rig.rt, 3);
    let revoke = revoke_key(PANE, WORKSHOP_BOX, &grant);
    let rect = rect_of(&rig.rt, &revoke).expect("its place");
    click(&mut rig.rt, rect);
    settle(&mut rig.rt, 2);
    assert!(rig.confirm().is_none());
    rig.key(Key::Home);
    rig.key(Key::Down);
    rig.key(Key::Text("x".into()));
    settle(&mut rig.rt, 2);
    assert!(rig.confirm().is_none());
    assert!(writes(&workshop, REVOKE).is_empty());
}

#[test]
fn the_page_reads_only_while_in_sight() {
    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.idle();
    assert!(lists(&workshop).is_empty());

    rig.page(&[row("1", "Cedar", "Gmail")]);
    rig.ready(&[WORKSHOP_BOX]);
    assert_eq!(lists(&workshop).len(), 1);

    let shed = computer(&[row("8", "Cedar", "Calendar")]);
    rig.rt
        .update(|s, _| crate::pane_outside(s, Component::Quotas));
    rig.pair(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.idle();
    assert!(lists(&shed).is_empty());

    rig.page(&[row("1", "Cedar", "Gmail")]);
    rig.ready(&[SHED_BOX]);
    assert_eq!(lists(&shed).len(), 1);
}

#[test]
fn a_computer_that_never_answers_does_not_hold_up_the_others() {
    let workshop = computer(&[row("7", "Cedar", "Notion")]);
    let _unanswered = workshop.pause_reply(LIST);
    let shed = computer(&[row("8", "Cedar", "Calendar")]);
    shed.offer(&[Op::PermissionsList]);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.page(&[row("1", "Cedar", "Gmail")]);

    rig.until(
        "one peer's reply while the other is still on its way",
        |s| lists(&workshop).len() == 1 && current(s, SHED_BOX),
    );
    rig.idle();
    assert!(rig.says("Gmail"));
    assert!(rig.says("Calendar"));
    assert!(!rig.says("Notion"));
    assert!(
        rig.rt
            .state
            .data
            .permissions_elsewhere()
            .iter()
            .any(|one| { one.machine == SHED_BOX && one.reach == Reach::ReadOnly })
    );
    let grant = rig.row(SHED_BOX, "8");
    assert!(rect_of(&rig.rt, &revoke_key(PANE, SHED_BOX, &grant)).is_none());
    assert_eq!(lists(&workshop).len(), 1);
    assert_eq!(lists(&shed).len(), 1);
    for read in [&workshop, &shed].into_iter().flat_map(|peer| lists(peer)) {
        assert_eq!(
            read["clientFeatures"],
            json!([
                "email-scope",
                "email-scope-replies",
                "last-read-permissions",
                "incomplete-permissions",
                "permissions-catalog-state",
                "permissions-went-back",
                "permissions-sign",
            ])
        );
    }
}

/// A permission for several computers that only another computer lists opens
/// its review there. Its narrow choice is that computer, by its name, and the
/// removal goes there once, in the form that names the whole row.
#[test]
fn a_permission_of_several_computers_is_removed_on_the_computer_that_lists_it() {
    let entry = |machine: &str, here: bool| {
        json!({
            "machine_id": machine, "name": machine, "name_source": "paired", "reason": null,
            "result_at_ms": 5, "revision": 1, "state": "applied", "this_computer": here,
        })
    };
    let mut shared = row("4", "Cedar", "Calendar");
    shared["fleet"] = json!({
        "computers": [entry(WORKSHOP_BOX, true), entry(SHED_BOX, false)],
        "grant_id": "7c1f".repeat(8), "record_digest": "a93e".repeat(16),
        "row_key": "calendar", "revoke_all": true,
    });
    let workshop = computer(&[shared]);
    workshop.replace_reply_when(
        REVOKE,
        json!({}),
        &success(&json!({"results": [
            {"module": "plexus", "id": "4", "row_key": "calendar", "outcome": "pending"},
        ]})),
    );
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.page(&[]);
    rig.ready(&[WORKSHOP_BOX]);
    let control = |rig: &Rig| {
        let elements = rig.rt.elements();
        let keys = elements.iter().filter(|element| !element.exiting);
        keys.filter_map(|element| element.key.clone())
            .find(|key| key.starts_with("permission-review-row-"))
    };
    let review = control(&rig).expect("Revoke…");
    rig.press(&review);
    assert!(rig.says("Revoke this permission?"));
    rig.press("permission-review-this_computer");
    let name = crate::panes::permissions::elsewhere::with(&rig.rt.state, WORKSHOP_BOX, |one| {
        Some(one.name.to_owned())
    })
    .unwrap();
    assert!(rig.says(&format!("Revoke this on {name}?")));
    crate::gate::take_authorized();
    let confirm = rig.confirm().expect("its button");
    rig.press(&confirm);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert!(passed[0].target.contains(WORKSHOP_BOX));
    rig.until("the removal and the list after it", |_| {
        writes(&workshop, REVOKE).len() == 1 && lists(&workshop).len() == 2
    });
    assert_eq!(
        writes(&workshop, REVOKE),
        [json!({"scope": "this_computer", "targets": [{
            "module": "plexus", "id": "4", "row_key": "calendar",
            "grant_id": "7c1f".repeat(8),
        }]})]
    );
    assert!(lists(&workshop)[1].get("since_version").is_none());
}
