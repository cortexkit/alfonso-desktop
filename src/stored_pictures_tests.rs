use super::*;
use crate::screen_tests::window_of;

fn small(side: u32) -> Small {
    Small {
        png: attachments::sample_png(side, side).into(),
        size: (4 * side, 3 * side),
    }
}

fn held(store: &StoredPictures) -> Vec<String> {
    let mut held: Vec<_> = store.pictures().into_iter().collect();
    held.sort();
    held
}

#[test]
fn the_picture_used_longest_ago_goes_first_and_its_size_stays() {
    let mut rt = window_of((400., 300.));
    rt.frame(0.);
    let creatures = Shown::peek(&rt.state.creatures);
    let mut store = StoredPictures::default();
    for id in ["first", "second", "third"] {
        store.keep(id, &small(50), creatures);
    }
    let one = store.bytes / 3;
    assert!(one >= 8 * 50 * 50, "decoded pixels count: {one}");
    let shown = |ids: &[&str]| {
        ids.iter()
            .map(|id| (*id).to_owned())
            .collect::<HashSet<_>>()
    };

    store.fit(3 * one, &shown(&["first"]));
    assert_eq!(held(&store), ["first", "second", "third"]);
    store.keep("fourth", &small(50), creatures);
    store.fit(3 * one, &shown(&[]));
    assert_eq!(held(&store), ["first", "fourth", "third"], "first was used");
    assert_eq!(store.size("second"), Some((200, 150)));

    store.fit(one, &shown(&["third", "first"]));
    assert_eq!(held(&store), ["first", "third"], "what is on screen stays");
    store.fit(one, &shown(&["third"]));
    assert_eq!(held(&store), ["third"]);
    assert_eq!(store.bytes, one);
    store.fit(0, &shown(&[]));
    assert_eq!(store.bytes, 0);
}

#[test]
fn an_entry_without_a_picture_is_counted_and_read_again_only_for_an_ask() {
    let mut store = StoredPictures::default();
    store.put("unread", Held::Unreadable, NO_PICTURE);
    store.put("letter", Held::Other { mime: None }, NO_PICTURE);
    assert!(!store.chat_needs("unread") && !store.chat_needs("letter"));
    assert!(store.ask_needs("unread") && !store.ask_needs("letter"));
    store.fit(0, &HashSet::new());
    assert!(store.chat_needs("unread") && store.ask_needs("letter"));
}
