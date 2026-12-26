//! Which changes of a chat count as a turn that ended.

use super::Turns;

/// What the chat's list says: how often a turn began or ended, and whether one
/// runs.
fn at_rest(turns: u64) -> Option<(u64, bool)> {
    Some((turns, false))
}

fn working(turns: u64) -> Option<(u64, bool)> {
    Some((turns, true))
}

#[test]
fn a_turn_that_ended_is_news_once() {
    let mut turns = Turns::default();
    assert!(!turns.ended_since(1, at_rest(4)), "it was read with that");
    assert!(!turns.ended_since(1, working(5)));
    assert!(!turns.ended_since(1, working(5)));
    assert!(turns.ended_since(1, at_rest(6)));
    assert!(!turns.ended_since(1, at_rest(6)), "it ended once");
}

#[test]
fn a_turn_that_came_and_went_between_two_looks_counts() {
    let mut turns = Turns::default();
    assert!(!turns.ended_since(1, at_rest(2)));
    assert!(turns.ended_since(1, at_rest(4)));
    // One ended and the next one runs already.
    assert!(!turns.ended_since(1, working(5)));
    assert!(turns.ended_since(1, working(7)));
}

/// Read again after a while, under another claim: everything is asked for
/// afresh then, so what ended meanwhile is no news.
#[test]
fn what_ended_while_the_chat_was_not_read_is_no_news_and_what_ends_after_is() {
    let mut turns = Turns::default();
    assert!(!turns.ended_since(1, working(3)));
    assert!(!turns.ended_since(2, None), "nothing was told yet");
    assert!(!turns.ended_since(2, at_rest(4)));
    assert!(!turns.ended_since(2, working(5)));
    assert!(turns.ended_since(2, at_rest(6)));
}
