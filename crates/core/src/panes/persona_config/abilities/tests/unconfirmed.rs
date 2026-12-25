//! An ability turned off while something of it may still finish: its row
//! shows off, with a quiet line, until a list read after the answer no
//! longer says its removal is open.

use subc_client_rs::CallError;

use super::*;
use crate::wire::Op;
use crate::wire::ability_access::{Switched, listed, switch_answer};

const WORDS: &str = "Access is off. Apple Mail may still finish an email or draft that was \
                     already handed to it.";

/// The recorded replies to `method` in `recording`, in order, as they come
/// on the wire.
fn replies(recording: &str, method: &str) -> Vec<Vec<u8>> {
    let all: Vec<Value> = serde_json::from_str(recording).unwrap();
    all.iter()
        .filter(|exchange| exchange["request"]["method"] == method)
        .map(|exchange| serde_json::to_vec(&exchange["response"]).unwrap())
        .collect()
}

/// The words of the answer `body` to a revoke.
fn words_of(body: Vec<u8>) -> Option<String> {
    match switch_answer(Op::AbilityAccessRevoke, Ok(body)) {
        Ok(Switched::Unconfirmed(words)) => words,
        other => panic!("not an unconfirmed answer: {other:?}"),
    }
}

/// The words of the recorded answer to a revoke.
fn words() -> Option<String> {
    let recording = fixture!("apple-mail-withdrawals-1222b-pretag/withdrawals-unconfirmed.json");
    words_of(replies(recording, "ability_access.revoke").remove(0))
}

const MAIL_DRAFTS: &str = "@cortexkit/ability-mail-drafts";

/// The two recorded lists after Mail Drafts was turned off: while its email
/// is still with Apple Mail, and once that is over.
fn recorded_lists() -> [Vec<Ability>; 2] {
    let recording = fixture!("apple-mail-withdrawals-1222b-pretag/withdrawal-list.json");
    let lists = replies(recording, "ability_access.list");
    let lists: Vec<_> = lists.iter().map(|body| listed(body).unwrap()).collect();
    lists.try_into().expect("two recorded lists")
}

/// Each ability with a line under its row, and the line.
fn lines(list: &[Ability], unconfirmed: &Unconfirmed) -> Vec<(String, String)> {
    let held = BTreeMap::new();
    let read = Read {
        unconfirmed,
        ..read(list, &held)
    };
    let Body::Rows(rows) = section(&read, &Abilities::new()).body else {
        panic!("the list has rows")
    };
    rows.into_iter()
        .filter_map(|row| Some((row.ability, row.unconfirmed?)))
        .collect()
}

/// The pinned list with Calendar in `state`, and whether its removal is
/// open.
fn calendar(state: State, withdrawing: bool) -> Vec<Ability> {
    let mut list = list(false);
    list[0].state = state;
    list[0].withdrawing = withdrawing;
    list
}

fn row(list: &[Ability], unconfirmed: &Unconfirmed, draft: &Abilities) -> AbilityRow {
    let held = BTreeMap::new();
    let read = Read {
        unconfirmed,
        ..read(list, &held)
    };
    row_of(&section(&read, draft), CALENDAR).clone()
}

/// Calendar on, turned off in the draft and its revoke on its way.
fn revoking(list: &[Ability]) -> (Abilities, Change) {
    let mut draft = Abilities::new();
    assert!(draft.toggle(list, CALENDAR));
    let changes = draft.changes(&read(list, &BTreeMap::new()));
    draft.start(&changes);
    let [change] = &changes[..] else {
        panic!("one revoke, not {changes:?}");
    };
    (draft, change.clone())
}

/// The answer takes the change out of the draft, as for any revoke that did
/// its work. The row shows off, with the service's words and no refusal,
/// and can be turned on again.
#[test]
fn the_answer_shows_the_row_off_with_the_services_words_and_no_refusal() {
    let mut list = calendar(State::Granted, false);
    let (mut draft, change) = revoking(&list);
    let mut open = Unconfirmed::new();
    open.answered(CALENDAR, words(), 4, Some(&mut list));
    assert_eq!(
        draft.finish_unconfirmed(&change),
        Some(Finished {
            done: true,
            read_choices: false,
        })
    );
    let shown = row(&list, &open, &draft);
    assert_eq!(shown.unconfirmed.as_deref(), Some(WORDS));
    assert_eq!((shown.check, shown.checkable), (Check::Off, true));
    assert_eq!((shown.changed, shown.refused), (false, None));
    let held = BTreeMap::new();
    assert_eq!(draft.pending(&read(&list, &held)), AbilitySave::default());
    assert_eq!(
        section(&read(&list, &held), &draft).count.as_deref(),
        Some("0 of 3 on")
    );
    // Somebody turning it on again later is no change left in this draft.
    let again = calendar(State::Granted, false);
    assert_eq!(draft.pending(&read(&again, &held)), AbilitySave::default());
    // Turning it on again is an ordinary turn-on, over the same line.
    assert!(draft.toggle(&list, CALENDAR));
    let ticked = row(&list, &open, &draft);
    assert_eq!(ticked.check, Check::On);
    assert_eq!(ticked.unconfirmed.as_deref(), Some(WORDS));
    // An answer to a call that isn't on its way changes nothing.
    assert_eq!(draft.finish_unconfirmed(&change), None);
}

/// Only a list whose read began after the answer ends the line, by no
/// longer saying the removal is open or by having the ability on. One that
/// began before it, or that still says so, keeps it, with the words the
/// answer gave.
#[test]
fn only_a_read_that_began_after_the_answer_ends_the_line() {
    let draft = Abilities::new();
    for (what, read, list, stands) in [
        (
            "an earlier read, on",
            4,
            calendar(State::Granted, false),
            true,
        ),
        (
            "an earlier read, off",
            3,
            calendar(State::None, false),
            true,
        ),
        ("a later read, open", 5, calendar(State::None, true), true),
        ("a later read, over", 5, calendar(State::None, false), false),
        (
            "a later read, on",
            5,
            calendar(State::Granted, false),
            false,
        ),
        (
            "a later read, on, with the member",
            5,
            calendar(State::Granted, true),
            false,
        ),
    ] {
        let mut open = Unconfirmed::new();
        open.answered(CALENDAR, words(), 4, None);
        let mut list = list;
        open.listed(read, &mut list);
        let shown = row(&list, &open, &draft);
        assert_eq!(
            shown.unconfirmed.as_deref(),
            stands.then_some(WORDS),
            "{what}"
        );
        assert_eq!(open.is_empty(), !stands, "{what}");
        if stands {
            assert_eq!(shown.check, Check::Off, "{what}");
        }
    }
}

/// A list that doesn't name the ability shows no row, and keeps the words
/// for one that does.
#[test]
fn a_list_without_the_ability_keeps_the_words_for_one_that_names_it() {
    let mut open = Unconfirmed::new();
    open.answered(CALENDAR, words(), 4, None);
    let mut without = calendar(State::None, true);
    without.remove(0);
    open.listed(5, &mut without);
    let mut back = calendar(State::None, true);
    open.listed(6, &mut back);
    let shown = row(&back, &open, &Abilities::new());
    assert_eq!(shown.unconfirmed.as_deref(), Some(WORDS));
}

/// The recorded list alone, as after a lost answer or a restart of the app,
/// says in its own words that Mail Drafts isn't confirmed, under that row
/// and no other. The next list has neither member, and no line.
#[test]
fn the_recorded_list_says_the_line_by_itself_until_the_email_is_done() {
    let [open, over] = recorded_lists();
    let said = [(MAIL_DRAFTS.to_owned(), WORDS.to_owned())];
    assert_eq!(lines(&open, &NONE_OPEN), said);
    assert!(lines(&over, &NONE_OPEN).is_empty());
    // The same two lists after an answer: the first keeps the line, the
    // second ends it and leaves nothing of the answer behind.
    let mut answered = Unconfirmed::new();
    answered.answered(MAIL_DRAFTS, words(), 4, None);
    let [mut open, mut over] = recorded_lists();
    answered.listed(5, &mut open);
    assert_eq!(lines(&open, &answered), said);
    answered.listed(6, &mut over);
    assert!(lines(&over, &answered).is_empty());
    assert!(answered.is_empty());
}

/// An Apple Mail call that timed out answers the same once. Asked again,
/// nothing is left to wait for, and the answer is an ordinary turn-off's;
/// the list read after the first answer ends the line the same way.
#[test]
fn a_timed_out_call_is_unconfirmed_once_and_then_simply_off() {
    let recording = fixture!("apple-mail-withdrawals-1222b-pretag/withdrawal-timed-out.json");
    let [first, again]: [Vec<u8>; 2] = replies(recording, "ability_access.revoke")
        .try_into()
        .expect("two recorded answers");
    let first = words_of(first);
    assert_eq!(first.as_deref(), Some(WORDS));
    assert_eq!(
        switch_answer(Op::AbilityAccessRevoke, Ok(again)),
        Ok(Switched::To(State::None))
    );
    let mut open = Unconfirmed::new();
    let [_, mut over] = recorded_lists();
    open.answered(MAIL_DRAFTS, first, 4, Some(&mut over));
    assert_eq!(
        lines(&over, &open),
        [(MAIL_DRAFTS.to_owned(), WORDS.to_owned())]
    );
    let [_, mut over] = recorded_lists();
    open.listed(5, &mut over);
    assert!(lines(&over, &open).is_empty());
}

/// The answer's words come before the list's own, which stand in when the
/// answer gave none that can be shown.
#[test]
fn the_answers_words_come_before_the_lists() {
    let mut list = calendar(State::None, true);
    list[0].message = Some("The list's words.".into());
    let shown = |words: Option<String>| {
        let mut open = Unconfirmed::new();
        open.answered(CALENDAR, words, 4, None);
        row(&list, &open, &Abilities::new()).unconfirmed
    };
    assert_eq!(shown(words()).as_deref(), Some(WORDS));
    assert_eq!(shown(None).as_deref(), Some("The list's words."));
    // Beside no open removal a message says nothing.
    for mut list in [calendar(State::None, false), calendar(State::Granted, true)] {
        list[0].message = Some("The list's words.".into());
        assert_eq!(row(&list, &NONE_OPEN, &Abilities::new()).unconfirmed, None);
    }
}

/// With words that can be shown neither from the answer nor from the list,
/// the row says so in the app's own.
#[test]
fn without_usable_words_the_line_is_the_apps_own() {
    let own = "Access is off. Something that was already under way may still finish.";
    let list = calendar(State::None, true);
    let draft = Abilities::new();
    let shown = row(&list, &NONE_OPEN, &draft);
    assert_eq!(shown.unconfirmed.as_deref(), Some(own));
    let mut open = Unconfirmed::new();
    open.answered(CALENDAR, None, 4, None);
    let shown = row(&list, &open, &draft);
    assert_eq!(shown.unconfirmed.as_deref(), Some(own));
    let granted = calendar(State::Granted, true);
    assert_eq!(row(&granted, &NONE_OPEN, &draft).unconfirmed, None);
}

/// A revoke whose answer was lost, or that was refused, says so until the
/// list has the ability off and not confirmed: then only that is said, and
/// nothing claims it stays on.
#[test]
fn a_lost_or_refused_turn_off_gives_way_to_the_line_the_list_brings() {
    let lost = CallError::OutcomeUnknown("the connection closed".into());
    let lost = switch_answer(Op::AbilityAccessRevoke, Err(lost)).unwrap_err();
    assert!(matches!(lost, Refusal::Unknown(_)));
    for (refusal, before) in [
        (lost, "Its check shows what mac-garden has now."),
        (Refusal::NotSaved, "Calendar stays on"),
    ] {
        let mut list = calendar(State::Granted, false);
        let (mut draft, change) = revoking(&list);
        draft.finish_after(&change, Err(refusal), 0);
        let refused = row(&list, &NONE_OPEN, &draft).refused.expect("a refusal");
        assert!(refused.contains(before), "{refused}");
        list = calendar(State::None, true);
        let shown = row(&list, &NONE_OPEN, &draft);
        assert_eq!(shown.unconfirmed.as_deref(), Some(NOT_CONFIRMED));
        assert_eq!((shown.check, shown.refused), (Check::Off, None));
    }
}
