//! The command list and links to a page or a setting. A row offered while
//! the answer was held, and pressed after it was lost, does nothing: by a
//! pointer on the row as it was drawn, by Return on the row still picked,
//! or after the list closed but before the press was carried out. A press
//! carried out once a denial, another account's answer, a sign-out or the
//! answer's deadline had come does nothing either, even when it came while
//! the press waited; a renewal of the same answer keeps it. A link to
//! a withheld page, or to a setting of the group, opens and reveals
//! nothing, and an edit through it changes nothing.

use super::*;

/// A window on another place, away from Settings, holding a positive
/// answer its visit to Settings got.
fn away_with_answer() -> (Runtime<App>, offline::Watch) {
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    rt.update(|s, tx| s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx));
    settle(&mut rt, 3);
    assert!(!on_settings(&rt));
    assert!(proof(&rt).is_some(), "the answer outlives the visit");
    (rt, watch)
}

fn on_settings(rt: &Runtime<App>) -> bool {
    settings_pane(&rt.state, FIRST).is_some()
}

fn pending_under_a() -> (Runtime<App>, offline::Watch) {
    let (mut rt, watch) = away_with_answer();
    rt.update(|s, _| s.open_test_window("B"));
    rt.set_window_key(Some("B"));
    rt.update(|s, tx| s.open_view_keyed(SETTINGS_PLACE, tx));
    rt.set_window_key(None);
    settle(&mut rt, 3);
    assert!(settings_pane(&rt.state, Some("B")).is_some());
    assert!(!on_settings(&rt));
    prefrontal_row(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(rt.state.windows.first().pending_command.is_some());
    (rt, watch)
}

#[test]
fn remote_command_waits_for_the_denial_already_in_the_inbox() {
    let (mut rt, _watch) = pending_under_a();
    rt.update(|s, _| {
        assert!(offline::answer(
            &mut s.data,
            &reply(Some(false), Some(ACCOUNT), START)
        ))
    });
    settle(&mut rt, 4);
    assert_eq!(proof(&rt), None);
    assert!(
        !on_settings(&rt),
        "the command navigated before the denial landed"
    );
}

#[test]
fn remote_command_belongs_to_the_original_account() {
    for (account, same) in [(ACCOUNT, true), ("00000000000000bb", false)] {
        let (mut rt, _watch) = pending_under_a();
        let first = proof(&rt).unwrap();
        clock(&rt).set(START + 10);
        rt.update(|s, _| assert!(offline::answer(&mut s.data, &positive(account, START + 10))));
        rt.frame(0.);
        assert!(rt.state.windows.first().pending_command.is_some());
        assert_eq!(proof(&rt).unwrap() == first, same);
        settle(&mut rt, 4);
        assert_eq!(
            on_settings(&rt),
            same,
            "the command must not follow the account switch"
        );
    }
}

/// The wall clock goes back to before the time a renewal of the same
/// account was checked at. That renewal proves nothing at this time: it
/// retires the answer before the command picked under that answer is
/// carried out.
#[test]
fn remote_command_waits_for_a_renewal_checked_after_the_clock() {
    let (mut rt, _watch) = pending_under_a();
    clock(&rt).set(START + 20);
    rt.frame(0.);
    assert!(rt.state.windows.first().pending_command.is_some());
    clock(&rt).set(START + 5);
    rt.update(|s, _| assert!(offline::answer(&mut s.data, &positive(ACCOUNT, START + 10))));
    settle(&mut rt, 4);
    assert_eq!(proof(&rt), None);
    assert!(!on_settings(&rt), "the command used the answer it renews");
}

/// The answer's deadline passes before the command is carried out. A
/// renewal of the same account taken then follows an expired answer rather
/// than continuing it, so it is a new answer, and the command picked under
/// the old one does nothing.
#[test]
fn remote_command_ends_with_its_answers_deadline() {
    let (mut rt, _watch) = pending_under_a();
    clock(&rt).set(START + VALID);
    rt.update(|s, _| {
        assert!(offline::answer(
            &mut s.data,
            &positive(ACCOUNT, START + VALID)
        ))
    });
    settle(&mut rt, 4);
    assert!(proof(&rt).is_some(), "the renewal is held");
    assert!(!on_settings(&rt), "the command outlived its answer");
}

/// The computer's own account signs out, in the account's inbox before
/// the command is carried out: the answer goes with it, and the command
/// does nothing.
#[test]
fn remote_command_waits_for_the_account_change_already_in_the_inbox() {
    use alfonso_fed::RuntimeState;
    let (mut rt, _watch) = pending_under_a();
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.own = Some("local-a".into());
        account.queue_states_for_test(vec![
            (
                RuntimeState::Joined {
                    device_list_revision: 1,
                    pairing: None,
                },
                vec![],
            ),
            (RuntimeState::NotJoined { reason: None }, vec![]),
        ]);
    });
    settle(&mut rt, 4);
    assert_eq!(proof(&rt), None);
    assert!(
        !on_settings(&rt),
        "the command navigated before the sign-out landed"
    );
}

/// The command list, typed into until Prefrontal's row is the only one.
fn prefrontal_row(rt: &mut Runtime<App>) -> [f32; 4] {
    let label = command_label(rt, PREFRONTAL);
    command_list(rt, &label);
    rt.elements()
        .into_iter()
        .find(|e| e.role == "option" && !e.exiting && e.label.as_ref() == Some(&label))
        .expect("the list offers Prefrontal's page")
        .rect
}

/// Return reaching the list's own key handler before any poll
/// noticed the loss.
fn enter_before_the_poll(s: &mut App, tx: &mut rune::Tx) {
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    assert!(crate::panes::commands::key(s, &enter, tx));
}

/// Return on a row picked before the answer was lost, taken before any
/// poll refreshed the list, does nothing: the list stays open, then drops
/// the row. A pointer where the row was drawn does nothing either. A press
/// the list closed for, whose page was withheld before it was carried out,
/// leaves the window where it is. The same press with the answer held
/// opens the page.
#[test]
fn a_command_pressed_after_its_page_was_withheld_does_nothing() {
    // Return on the row still picked, before the list is refreshed.
    let (mut rt, watch) = away_with_answer();
    prefrontal_row(&mut rt);
    rt.update(|s, tx| {
        watch.end(&mut s.data);
        enter_before_the_poll(s, tx);
    });
    settle(&mut rt, 3);
    assert!(commands_open(&rt), "the list stays open");
    assert!(!on_settings(&rt), "the window stays where it was");
    assert!(
        !command_rows(&rt).contains(&command_label(&rt, PREFRONTAL)),
        "the list drops the row"
    );

    // A pointer where the row was drawn.
    let (mut rt, watch) = away_with_answer();
    let row = prefrontal_row(&mut rt);
    rt.update(|s, _| watch.end(&mut s.data));
    click(&mut rt, row);
    settle(&mut rt, 3);
    assert!(commands_open(&rt), "the list stays open");
    assert!(!on_settings(&rt));

    // Return with the answer held closes the list; the answer is lost
    // before the press is carried out.
    let (mut rt, watch) = away_with_answer();
    prefrontal_row(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(rt.state.windows.first().dialog.is_none(), "the list closed");
    assert!(rt.state.windows.first().pending_command.is_some());
    rt.update(|s, _| watch.end(&mut s.data));
    settle(&mut rt, 4);
    assert!(rt.state.windows.first().pending_command.is_none());
    assert!(!on_settings(&rt), "the window stays where it was");

    // With the answer held the same press opens the page.
    let (mut rt, _watch) = away_with_answer();
    prefrontal_row(&mut rt);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| on_settings(rt) && control(rt, LIMIT));
    assert_eq!(own_page(&rt), Page::Module(PREFRONTAL.into()));
}

/// Return made after the answer's deadline on the wall clock, before any
/// poll noticed it, finds the row withheld: the list stays open.
#[test]
fn a_command_pressed_after_the_answers_deadline_does_nothing() {
    let (mut rt, _watch) = away_with_answer();
    prefrontal_row(&mut rt);
    let wall = clock(&rt);
    rt.update(|s, tx| {
        wall.set(START + VALID);
        enter_before_the_poll(s, tx);
    });
    assert_eq!(proof(&rt), None);
    settle(&mut rt, 3);
    assert!(commands_open(&rt), "the list stays open");
    assert!(!on_settings(&rt));
}

/// Without the answer a link to Remote Builds, to Prefrontal or to the
/// group's list opens nothing; one to a setting of the group on AFT's page
/// opens the page but picks and reveals nothing hidden; and an edit there
/// is not taken. A search match taken after the answer was lost opens
/// nothing. With the answer each link opens its page.
#[test]
fn links_to_withheld_places_open_reveal_and_edit_nothing() {
    use crate::panes::settings::{open, open_at, stage};
    let mut rt = fleet(Page::Appearance);
    let workers = Page::Values(AFT.into(), WORKERS.into());
    for page in [
        Page::Module(MOTOR.into()),
        Page::Module(PREFRONTAL.into()),
        workers.clone(),
    ] {
        let to = page.clone();
        rt.update(move |s, tx| open(s, to, tx));
        settle(&mut rt, 3);
        assert_eq!(own_page(&rt), Page::Appearance, "{page:?}");
    }
    rt.update(|s, tx| open_at(s, workers.clone(), "/remote_exec/workers/0", tx));
    settle(&mut rt, 3);
    assert_eq!(own_page(&rt), Page::Appearance);
    rt.update(|s, tx| open_at(s, Page::Module(AFT.into()), LIMIT, tx));
    wait_for(&mut rt, |rt| control(rt, LOCAL));
    assert!(!control(&rt, LIMIT) && !shows(&rt, "Remote run limit"));
    rt.update(|s, _| {
        stage(s, FIRST, &key(AFT), LIMIT, EditAction::Set(json!(9)));
        stage(s, FIRST, &key(AFT), LOCAL, EditAction::Set(json!(9)));
    });
    assert_eq!(
        change(&rt, AFT, LIMIT),
        None,
        "the hidden setting isn't edited"
    );
    assert_eq!(change(&rt, AFT, LOCAL), Some(EditAction::Set(json!(9))));

    // A match found with the answer and taken after it was lost.
    let watch = grant(&mut rt);
    search(&mut rt, "Remote run limit");
    let hit = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.role == "link"
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Remote run limit"))
        })
        .expect("the search finds the group's setting")
        .rect;
    rt.update(|s, _| watch.end(&mut s.data));
    click(&mut rt, hit);
    settle(&mut rt, 3);
    assert!(!control(&rt, LIMIT));
    assert!(matches!(own_page(&rt), Page::Module(_) | Page::Appearance));
    assert_ne!(own_page(&rt), Page::Module(PREFRONTAL.into()));

    // With the answer each link opens its page.
    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, positive(ACCOUNT, START));
    for page in [Page::Module(MOTOR.into()), workers] {
        let to = page.clone();
        rt.update(move |s, tx| open(s, to, tx));
        wait_for(&mut rt, |rt| own_page(rt) == page);
    }
    rt.update(|s, tx| open_at(s, Page::Module(AFT.into()), LIMIT, tx));
    wait_for(&mut rt, |rt| control(rt, LIMIT));
}
