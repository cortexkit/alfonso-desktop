//! The words of the Flows tab's counts, apart from any window.

use alfonso_core::panes::persona_config::copies::{Split, Tally};

use super::{active_words, split_words};

fn tally(active: usize, reminders: bool) -> Tally {
    Tally {
        active,
        first: (active > 0).then(|| "first-copy".to_owned()),
        reminders,
    }
}

#[test]
fn a_count_of_active_copies_names_reminders_only_when_each_is_one() {
    assert_eq!(active_words(&tally(0, false)), None, "none says nothing");
    let two = active_words(&tally(2, false)).unwrap();
    assert_eq!(two.words, "2 active");
    assert_eq!(two.first.as_deref(), Some("first-copy"));
    assert_eq!(
        active_words(&tally(1, true)).unwrap().words,
        "1 active reminder"
    );
    assert_eq!(
        active_words(&tally(3, true)).unwrap().words,
        "3 active reminders"
    );
}

#[test]
fn the_split_names_the_kinds_below_and_those_added_separately() {
    let split = Split {
        from_kinds: 3,
        kinds: 10,
        separate: 2,
    };
    assert_eq!(
        split_words(&split),
        "3 from the 10 below \u{b7} 2 added separately"
    );
}
