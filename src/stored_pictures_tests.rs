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
fn an_entry_without_a_picture_is_counted_and_a_chat_reads_it_again_only_after_a_pause() {
    use say_media::Missing;
    let mut store = StoredPictures::default();
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    store.chat_failed("away", Missing::ForNow, start);
    store.chat_failed("gone", Missing::ForGood, start);
    store.put("letter", Held::Other { mime: None }, NO_PICTURE);
    assert_eq!(store.bytes, 3 * NO_PICTURE);
    assert!(store.ask_needs("away") && store.ask_needs("gone") && !store.ask_needs("letter"));

    assert!(store.chat_needs("away"));
    assert!(!store.chat_may_read("away", after(29)) && store.chat_may_read("away", after(30)));
    for id in ["gone", "letter"] {
        assert!(!store.chat_needs(id) && !store.chat_may_read(id, after(1_000_000)));
    }
    // The pauses grow, up to five minutes.
    let mut now = 0;
    for pause in [60, 120, 240, 300, 300] {
        now += 1_000;
        store.chat_failed("away", Missing::ForNow, after(now));
        assert!(!store.chat_may_read("away", after(now + pause - 1)));
        assert!(store.chat_may_read("away", after(now + pause)));
    }
    assert_eq!(store.bytes, 3 * NO_PICTURE, "a try adds no entry");
    store.again.0.all_at_once();
    assert!(store.chat_may_read("away", after(now)));

    // Let go of while it is out of sight, it is read as if for the first time.
    store.chat_failed("away", Missing::ForNow, after(now));
    store.fit(0, &HashSet::new());
    assert!(store.chat_may_read("away", after(now)) && store.ask_needs("letter"));
}
