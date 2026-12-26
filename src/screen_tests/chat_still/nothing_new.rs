//! The line over a chat whose rows are there while nothing new comes to it.

use alfonso_chat::list::words::STANDS_STILL;

use super::listed::{Played, VIEWPORT, recorded};
use super::*;

#[test]
fn a_chat_that_gets_nothing_new_says_so_over_its_rows_until_it_does() {
    let (opened, _) = recorded("anthropic");
    let mut played = Played::new(&opened, Level::Everything);
    let chat = played.chat.clone();
    // The rows above the viewport are scrolled out of sight.
    let rows = |rt: &Runtime<App>| {
        let [_, top, _, height] = rect_of(rt, VIEWPORT).expect("the chat is drawn");
        let elements = rt.elements().into_iter();
        let rows = elements.filter(|e| !e.exiting && e.path.contains("/rows-2/"));
        let in_sight = rows.filter(|e| (top..top + height).contains(&e.rect[1]));
        in_sight.filter(|e| e.text.is_some()).count()
    };
    let still = |played: &mut Played, still: bool| {
        let chat = &chat;
        played
            .rt
            .update(|s, _| s.data.chat_stands_still_now(chat, still));
        settle(&mut played.rt, 3);
    };
    assert!(top_of(&played.rt, STANDS_STILL).is_none());
    assert!(rows(&played.rt) > 0);

    still(&mut played, true);
    let line = top_of(&played.rt, STANDS_STILL).expect("the line");
    let top = rect_of(&played.rt, VIEWPORT).expect("the chat stays")[1];
    assert!(line < top, "it stands over the rows");
    assert!(rows(&played.rt) > 0, "the rows stay");

    still(&mut played, false);
    assert!(top_of(&played.rt, STANDS_STILL).is_none());
    assert!(rows(&played.rt) > 0);
}
