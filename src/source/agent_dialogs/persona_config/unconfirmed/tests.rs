use alfonso_core::panes::persona_config::abilities::{Change, ChangeKind};
use alfonso_core::wire::ability_access::{self as wire, State};

use super::super::{PairedAccess, apply_abilities};
use super::*;
use crate::dialog::persona_config::ability_scenes::{CALENDAR, reply as sample};
use crate::state::App;

const AGENT: &str = "unconfirmed-fonso";
const WORDS: &str = "Access is off. Apple Mail may still finish an email.";

/// One Fonso followed on this computer, with no read of it made yet.
fn app() -> App {
    let mut s = App::with_config(Default::default(), None, true);
    s.data.decide_for_test(AGENT);
    Shown::quiet(&mut s.data.configurations)
        .reads
        .insert(AGENT.into(), Followed::default());
    s
}

/// The paired computer `computer`, over the link numbered `link`.
fn paired(computer: &str, link: u64) -> AccessAt {
    AccessAt::Paired(PairedAccess {
        computer: computer.into(),
        binding: 1,
        link,
        offers: 1,
    })
}

/// The pinned list with Calendar in `state`, and whether its removal is
/// open.
fn calendar(state: State, withdrawing: bool) -> Listing {
    let mut list = wire::listing(sample("list.none").as_bytes()).expect("the pinned list");
    list.abilities[0].state = state;
    list.abilities[0].withdrawing = withdrawing;
    list
}

/// Starts a read of the list at `at`, as a poll does, and gives its number.
fn start(s: &mut App, at: &AccessAt) -> u64 {
    let held = Shown::quiet(&mut s.data.configurations);
    held.serial += 1;
    let followed = held.reads.get_mut(AGENT).expect("the Fonso is followed");
    followed.abilities_asked = held.serial;
    followed.abilities_due = false;
    followed.abilities_in_flight = true;
    followed.abilities_tried = Some(at.clone());
    held.serial
}

fn land(s: &mut App, at: &AccessAt, number: u64, read: Result<Listing, String>) {
    let from = (at.clone(), number);
    apply_abilities(&mut s.data, AGENT, from, read, Default::default());
}

/// Reads the list at `at`, start to end.
fn read(s: &mut App, at: &AccessAt, read: Result<Listing, String>) {
    let number = start(s, at);
    land(s, at, number, read);
}

/// The revoke of Calendar, sent to `at`, is answered: off, not confirmed.
fn answer(s: &mut App, at: &AccessAt) {
    let change = Change {
        ability: CALENDAR.into(),
        kind: ChangeKind::Revoke,
    };
    let said = Ok(Switched::Unconfirmed(Some(WORDS.into())));
    let answer = Answer::Ability(at.clone(), change, said);
    answered(&mut s.data, AGENT, "a page closed since", answer);
}

/// The line under Calendar in the list held, on the computer it is from.
fn line(s: &App) -> Option<String> {
    let held = &*s.data.configurations;
    let followed = held.of(AGENT)?;
    let row = &followed.abilities.as_ref()?[0];
    assert!(row.state != State::Granted || !row.unconfirmed());
    held.unconfirmed(AGENT, followed.abilities_at.as_ref()?)
        .line(row)
        .map(str::to_owned)
}

/// Whether the list held has Calendar on.
fn on(s: &App) -> bool {
    let list = s.data.configurations.of(AGENT).unwrap();
    list.abilities.as_ref().unwrap()[0].state == State::Granted
}

/// The answer shows the row off at once. A read that began before it, and
/// one that failed, leave the line and the row as the answer said; a later
/// read ends the line once it no longer says the removal is open.
#[test]
fn an_earlier_and_a_failed_read_keep_the_line_and_a_later_one_ends_it() {
    let (mut s, here) = (app(), AccessAt::Here);
    read(&mut s, &here, Ok(calendar(State::Granted, false)));
    let earlier = start(&mut s, &here);
    answer(&mut s, &here);
    assert_eq!((line(&s).as_deref(), on(&s)), (Some(WORDS), false));
    land(&mut s, &here, earlier, Ok(calendar(State::Granted, false)));
    assert_eq!((line(&s).as_deref(), on(&s)), (Some(WORDS), false));
    read(&mut s, &here, Err("no answer".into()));
    assert_eq!((line(&s).as_deref(), on(&s)), (Some(WORDS), false));
    read(&mut s, &here, Ok(calendar(State::None, true)));
    assert_eq!(line(&s).as_deref(), Some(WORDS));
    read(&mut s, &here, Ok(calendar(State::None, false)));
    assert_eq!((line(&s), on(&s)), (None, false));
    assert!(s.data.configurations.unconfirmed.is_empty());
}

/// Reads of this computer and of another paired one say nothing of the
/// workshop's answer, in whichever order the Fonso is seen there. A read of
/// the workshop does, over any link to it.
#[test]
fn only_the_computer_that_answered_can_end_its_line() {
    let mut s = app();
    let workshop = paired("workshop", 1);
    read(&mut s, &workshop, Ok(calendar(State::Granted, false)));
    answer(&mut s, &workshop);
    assert_eq!(line(&s).as_deref(), Some(WORDS));
    for elsewhere in [AccessAt::Here, paired("shed", 2)] {
        read(&mut s, &elsewhere, Ok(calendar(State::Granted, false)));
        assert_eq!((line(&s), on(&s)), (None, true), "{elsewhere:?}");
        // Its own removal there, too, is its own.
        read(&mut s, &elsewhere, Ok(calendar(State::None, true)));
        assert_ne!(line(&s).as_deref(), Some(WORDS), "{elsewhere:?}");
        read(&mut s, &elsewhere, Ok(calendar(State::None, false)));
    }
    let relinked = paired("workshop", 3);
    read(&mut s, &relinked, Ok(calendar(State::None, true)));
    assert_eq!(line(&s).as_deref(), Some(WORDS));
    read(&mut s, &relinked, Ok(calendar(State::None, false)));
    assert_eq!(line(&s), None);
}

/// The words outlast the list they came over: a Fonso let go and followed
/// again shows them over the next list that says the removal is open.
#[test]
fn the_words_are_kept_while_no_page_follows_the_fonso() {
    let mut s = app();
    Shown::quiet(&mut s.data.configurations).reads.remove(AGENT);
    answer(&mut s, &AccessAt::Here);
    Shown::quiet(&mut s.data.configurations)
        .reads
        .insert(AGENT.into(), Followed::default());
    read(&mut s, &AccessAt::Here, Ok(calendar(State::None, true)));
    assert_eq!(line(&s).as_deref(), Some(WORDS));
}

/// What a poll at `now` makes of the row that waits: when to poll next, and
/// whether a read is due.
fn polled(s: &mut App, now: f64) -> (Option<f64>, bool) {
    note_ended(&mut s.data, now);
    let next = read_waiting_again(&mut s.data, AGENT, now);
    let held = Shown::peek(&s.data.configurations);
    (next, held.reads[AGENT].abilities_due)
}

/// While the row waits, a read is due 15 seconds after the last one ended,
/// whether that one answered or failed; none while one is due or on its
/// way, and none once the row waits no more. Check again asks for one at
/// once, and for none beside the one on its way.
#[test]
fn a_waiting_row_has_the_list_read_15_seconds_after_the_last_read_ended() {
    let (mut s, here) = (app(), AccessAt::Here);
    let open = || Ok(calendar(State::None, true));
    read(&mut s, &here, open());
    assert_eq!(polled(&mut s, 100.), (Some(115.), false));
    assert_eq!(polled(&mut s, 114.9), (Some(115.), false));
    assert_eq!(polled(&mut s, 115.), (Some(115.), true));
    assert_eq!(polled(&mut s, 115.1), (None, true), "one is due");
    let number = start(&mut s, &here);
    assert_eq!(polled(&mut s, 140.), (None, false), "one is on its way");
    check_again(&mut s.data, AGENT);
    assert_eq!(polled(&mut s, 141.), (None, false), "that one is the check");
    land(&mut s, &here, number, Err("no answer".into()));
    assert_eq!(polled(&mut s, 150.), (Some(165.), false), "a failed read");
    check_again(&mut s.data, AGENT);
    assert_eq!(polled(&mut s, 151.), (None, true), "a press asks at once");
    read(&mut s, &here, Ok(calendar(State::None, false)));
    assert_eq!(polled(&mut s, 200.), (None, false));
    assert_eq!(polled(&mut s, 300.), (None, false), "nothing waits");
}
