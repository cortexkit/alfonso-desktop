use alfonso_core::panes::reader as rules;
use alfonso_core::wire::artifacts::{Address, Content};
use rune::{Key, KeyEvent, Mods, Runtime};
use std::time::Duration;

use crate::screen_tests::{click, next_frame_due, recessed, rect_of, settle, top_of, window_of};
use crate::source::reader_reads::{self, Wants};
use crate::state::App;

/// The reader pane of the Artifacts place's default layout.
const READER: u64 = 2;

mod other_window;

/// A 1400-by-1080 window on the Artifacts place set up by `scene`.
fn window(scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1400., 1080.));
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 3);
    rt
}

fn shows_key(rt: &Runtime<App>, key: &str) -> bool {
    rect_of(rt, key).is_some()
}

/// How many times the words `words` are drawn.
fn drawn(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(words) && !e.exiting)
        .count()
}

fn starts_with(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(words))
    })
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    press(rt, Key::Text(letter.into()));
}

fn focus_reader(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(READER), false));
    rt.frame(0.);
}

/// The review the file-review scene shows, as held.
fn review(rt: &Runtime<App>) -> alfonso_core::wire::reviews::Detail {
    rt.state.data.reviews.by_id["rv_documents_newer"]
        .detail
        .clone()
        .unwrap()
}

#[test]
fn an_empty_list_leaves_nothing_to_read() {
    let rt = window(crate::reader_empty_scene);
    assert!(top_of(&rt, "No artifacts yet").is_some());
    assert!(top_of(&rt, rules::NOTHING_PICKED).is_some());
    assert!(
        !recessed(&rt, READER),
        "the reader keeps the ordinary sheet"
    );
}

#[test]
fn the_list_picks_its_first_row_and_a_press_shows_another_in_the_reader() {
    let mut rt = window(|s| {
        crate::live_reader_readings(s);
        s.show_view_keyed("Artifacts");
    });
    assert!(
        top_of(&rt, rules::NOTHING_PICKED).is_none(),
        "the reader shows the first row when none is picked"
    );
    assert_eq!(
        drawn(&rt, "planting.md"),
        1,
        "only the list's card names it"
    );
    let card = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("planting.md") && !e.exiting)
        .unwrap();
    click(&mut rt, card.rect);
    settle(&mut rt, 1);
    assert_eq!(
        drawn(&rt, "planting.md"),
        2,
        "the reader's title names it too"
    );
    assert!(shows_key(&rt, "reader-markdown-art_scene_document"));
    assert!(!recessed(&rt, READER));
}

#[test]
fn each_kind_of_row_draws_what_core_says() {
    let rt = window(|s| crate::reader_scene(s, "art_scene_document"));
    assert!(shows_key(&rt, "reader-markdown-art_scene_document"));
    assert!(top_of(&rt, "Planting the north bed").is_some());

    let rt = window(|s| crate::reader_scene(s, "art_0000000000000004"));
    assert!(shows_key(&rt, "reader-picture-art_0000000000000004"));

    let rt = window(|s| crate::reader_scene(s, "art_0000000000000003"));
    assert!(top_of(&rt, "https://example.com/document").is_some());
    let open = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(rules::OPEN_LINK) && !e.exiting)
        .expect("the link opens by a control");
    assert_eq!(open.role, "link");

    let rt = window(|s| crate::reader_scene(s, "art_0000000000000005"));
    assert!(starts_with(
        &rt,
        "This file is of type application/octet-stream, "
    ));

    let rt = window(|s| crate::reader_scene(s, "rv_documents_newer"));
    assert!(shows_key(&rt, "reader-2-versions"));
    assert!(top_of(&rt, "Now").is_none(), "the newest round has no copy");
    assert!(starts_with(&rt, "This is round 3\u{2019}s version."));
    assert!(top_of(&rt, "NOTES \u{b7} 4 OPEN OF 4").is_some());
    assert!(
        starts_with(&rt, "the Fonso") || starts_with(&rt, "You"),
        "a note's thread shows who wrote each reply"
    );

    let rt = window(|s| crate::reader_scene(s, "rv_documents_diff"));
    assert!(top_of(&rt, "Changes from ed8aa699 to 1a202a39").is_some());
    // The least confident file leads, with its lines numbered.
    let first = rect_of(&rt, "reader-2-file-0").unwrap();
    let second = rect_of(&rt, "reader-2-file-1").unwrap();
    assert!(first[1] < second[1]);
    assert!(top_of(&rt, "low confidence").unwrap() < second[1]);
    assert!(shows_key(&rt, "reader-2-file-0-line-0-0"));
    assert!(top_of(&rt, "+3").is_some() && top_of(&rt, "\u{2212}1").is_some());
}

#[test]
fn a_file_is_read_once_and_only_while_the_reader_shows_it() {
    let mut rt = window(|s| {
        crate::reader_scene(s, "art_0000000000000002");
        // Nothing of the document read yet.
        s.data.artifacts.showing_content(&[]);
    });
    let wanted = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .panes
            .reader
            .wanted(&rt.state.readers_shown(crate::state::FIRST))
    };
    assert_eq!(wanted(&rt), Wants::default(), "a link has nothing to read");
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    rt.update(move |s, _| {
        s.windows
            .first_mut()
            .panes
            .artifacts
            .pick(&key, "art_scene_document")
    });
    settle(&mut rt, 1);
    let wants = wanted(&rt);
    assert_eq!(wants.content, ["art_scene_document"]);
    let address = Address::Artifact("art_scene_document".into());
    let due = reader_reads::due(&rt.state.data, &wants, None);
    assert_eq!(
        due.content,
        std::slice::from_ref(&address),
        "shown and not held: read it"
    );
    rt.update(move |s, _| reader_reads::begin(&mut s.data, &due));
    assert!(
        reader_reads::due(&rt.state.data, &wants, None)
            .content
            .is_empty(),
        "a read on its way is not asked for again"
    );
    rt.update(move |s, _| {
        s.data.apply_reader_content(
            address.key(),
            Content::Bytes {
                mime: "text/markdown".into(),
                bytes: std::sync::Arc::new(b"# Read".to_vec()),
                sealed: true,
                at: std::time::Instant::now(),
            },
        )
    });
    assert!(
        reader_reads::due(&rt.state.data, &wants, None)
            .content
            .is_empty(),
        "a sealed file once read is not read again"
    );
}

/// The files of an older round can stay in sight while those of the newest
/// can't be read: without a word, they would pass for the newest.
#[test]
fn a_code_change_whose_newest_files_cant_be_read_says_so_above_the_older_ones() {
    use alfonso_core::wire::reviews::{FILES_NOT_KEPT, Unread};

    let mut rt = window(|s| crate::reader_scene(s, "rv_documents_diff"));
    rt.update(|s, _| {
        let refused = Err(Unread::ForGood(FILES_NOT_KEPT.into()));
        s.data
            .apply_review_changes("rv_documents_diff".into(), refused, false);
    });
    settle(&mut rt, 1);
    assert!(
        top_of(&rt, FILES_NOT_KEPT).is_none(),
        "the newest round's files are the ones that show"
    );

    let rt = window(crate::reader_files_not_kept);
    let said = top_of(&rt, FILES_NOT_KEPT).expect("the reason is said");
    assert!(said < rect_of(&rt, "reader-2-file-0").unwrap()[1]);
}

/// Two windows on Artifacts show two reviews, and one can stand first there
/// for hours: the other's is read as well, and its code change's files.
#[test]
fn every_review_in_sight_is_read_with_its_files() {
    let mut rt = window(crate::reader_empty_scene);
    let views = &rt.state.windows.first().panes.reader;
    for (pane, review, round) in [(READER, "rv_first", 1), (READER + 1, "rv_second", 2)] {
        let mut wants = Wants::default();
        wants.add_review(review);
        wants.add_changes(review, round);
        views.want(pane, wants);
    }
    let wants = views.wanted(&[READER, READER + 1]);
    let due = reader_reads::due(&rt.state.data, &wants, None);
    assert_eq!(due.reviews, ["rv_first", "rv_second"]);
    assert_eq!(
        due.changes,
        [
            ("rv_first".to_owned(), 1, None),
            ("rv_second".to_owned(), 2, None),
        ]
    );
    rt.update(move |s, _| reader_reads::begin(&mut s.data, &due));
    assert_eq!(
        reader_reads::due(&rt.state.data, &wants, None),
        reader_reads::Due::default(),
        "each is on its way once"
    );
}

/// A file picked shows in the reader in the frame of the pick, after that
/// frame's poll has run, and reads start only from a poll. So the frame
/// that draws it asks at once for the next frame, whose poll sends the
/// read, though nothing else wakes the window. (A press on its card reads
/// it sooner, as the button goes down: see
/// `a_press_reads_and_decodes_its_row_as_the_button_goes_down`. This is a
/// pick with no press, as a link to a file or another window makes.)
#[test]
fn a_picked_file_is_read_by_the_poll_of_the_frame_right_after_it_shows() {
    let mut rt = window(|s| {
        crate::reader_scene(s, "art_0000000000000002");
        // Nothing of the document read yet.
        s.data.artifacts.showing_content(&[]);
    });
    let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let calls = sent.clone();
    rt.update(move |s, _| s.panes.reader.calls = Some(calls));
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty(), "a link has nothing to read");
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    rt.update(move |s, _| {
        s.windows
            .first_mut()
            .panes
            .artifacts
            .pick(&key, "art_scene_document")
    });
    rt.frame(0.);
    assert_eq!(
        drawn(&rt, "planting.md"),
        2,
        "the reader shows the picked file in the frame of the pick"
    );
    assert!(
        sent.borrow().is_empty(),
        "the pick's own poll ran before the reader showed the file"
    );
    assert!(
        next_frame_due(&rt),
        "the frame that showed the file asked for no next frame, so its read waits for something else to wake the window"
    );
    rt.frame(0.);
    assert_eq!(
        *sent.borrow(),
        [Address::Artifact("art_scene_document".into())],
        "the next frame's poll sends the read"
    );
}

#[test]
fn the_version_chips_v_and_c_and_n_and_p_move_the_picks() {
    let mut rt = window(|s| crate::reader_scene(s, "rv_documents_newer"));
    let picks = |rt: &Runtime<App>| {
        let detail = review(rt);
        let reader = &rt.state.panes.reader;
        let versions = rules::versions(&detail);
        let (version, changes) = rules::picked_version(&detail, &versions, &reader.versions)
            .map(|(v, c)| (v.artifact.clone(), c))
            .unwrap();
        let note = rules::picked_note(&detail, &reader.versions, &reader.notes).map(|n| n.id);
        (version, changes, note)
    };
    assert_eq!(
        picks(&rt),
        ("<snapshot-artifact-2>".into(), false, Some("n1".into()))
    );
    let older = rect_of(&rt, "reader-2-version-1").expect("two versions show");
    click(&mut rt, older);
    assert_eq!(picks(&rt).0, "<snapshot-artifact-1>");
    let since = rect_of(&rt, "reader-2-changes-since").expect("an older version switches");
    click(&mut rt, since);
    assert!(picks(&rt).1, "a press shows what changed since");
    settle(&mut rt, 1);
    assert!(shows_key(&rt, "reader-2-version-changes"));
    focus_reader(&mut rt);
    letter(&mut rt, "c");
    assert!(!picks(&rt).1, "c switches back to the version as it was");
    letter(&mut rt, "v");
    assert_eq!(picks(&rt).0, "<snapshot-artifact-2>", "v goes round");
    letter(&mut rt, "n");
    assert_eq!(picks(&rt).2.as_deref(), Some("n2"));
    letter(&mut rt, "n");
    letter(&mut rt, "p");
    assert_eq!(picks(&rt).2.as_deref(), Some("n2"));
    let card = rect_of(&rt, "reader-2-note-n4").expect("every note shows");
    click(&mut rt, card);
    assert_eq!(picks(&rt).2.as_deref(), Some("n4"), "a press picks a note");
}

#[test]
fn a_review_comparison_stays_in_plain_lines_and_n_steps_to_the_next_note() {
    let mut rt = window(|s| crate::reader_scene(s, "rv_documents_newer"));
    focus_reader(&mut rt);
    letter(&mut rt, "v");
    letter(&mut rt, "c");
    let plain = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| {
            e.path.contains("/reader-2-version-changes/")
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("@@ "))
        })
    };
    let note = |rt: &Runtime<App>| {
        let reader = &rt.state.panes.reader;
        rules::picked_note(&review(rt), &reader.versions, &reader.notes)
            .unwrap()
            .id
    };
    assert!(plain(&rt), "the comparison draws a plain diff hunk");
    assert!(!shows_key(&rt, "reader-comparison-bar"));
    assert_eq!(note(&rt), "n1");
    letter(&mut rt, "n");
    assert_eq!(note(&rt), "n2");
    assert!(
        plain(&rt),
        "stepping to another note leaves the comparison as plain lines"
    );
}

/// The Artifacts place in a low window, with no row pressed yet, and its list's
/// key.
fn unpressed() -> (Runtime<App>, String) {
    let mut rt = window_of((1400., 420.));
    let list = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let key = list.clone();
    rt.update(move |s, _| {
        *key.borrow_mut() = crate::live_reader_readings(s);
        s.show_view_keyed("Artifacts");
    });
    settle(&mut rt, 4);
    (rt, list.take())
}

/// A long Markdown file sent `minutes` after those of the scene.
fn send_file(rt: &mut Runtime<App>, list: &str, id: &str, minutes: i64) {
    let words = (1..=80).map(|n| format!("## Part {n}\n\nWords of {id}.\n\n"));
    let words: String = words.collect();
    let body = serde_json::json!({ "result": { "nextCursor": null, "items": [{
        "artifact_id": id, "title": format!("{id}.md"), "mime": "text/markdown",
        "byte_count": words.len(), "sealed": true, "kind": "file",
        "created_at": 1_700_000_000_000_i64 + minutes * 60_000,
    }]}});
    let body = serde_json::to_vec(&body).unwrap();
    let (page, unreadable) = alfonso_core::wire::artifacts::decode_artifact_list(&body).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let (list, id) = (list.to_owned(), id.to_owned());
    rt.update(move |s, _| {
        s.data.artifacts.set_content(
            Address::Artifact(id).key(),
            Content::Bytes {
                mime: "text/markdown".into(),
                bytes: std::sync::Arc::new(words.into_bytes()),
                sealed: true,
                at: std::time::Instant::now(),
            },
        );
        s.data.artifacts.apply_page(&list, false, Ok(page), &[]);
    });
    settle(rt, 4);
}

/// The id of the row the reader shows.
fn reading(rt: &Runtime<App>) -> String {
    let own = format!("reader-{READER}-of-");
    let mut keys = rt.elements().into_iter().filter_map(|element| element.key);
    keys.find_map(|key| key.strip_prefix(&own).map(str::to_owned))
        .expect("the reader shows a row")
}

/// A new file stands first in the list. The one being read stays, also when
/// nobody pressed its row.
#[test]
fn a_new_file_never_takes_the_place_of_the_one_being_read() {
    let (mut rt, list) = unpressed();
    let read = reading(&rt);
    for (at, id) in ["art_first_new", "art_second_new"].into_iter().enumerate() {
        send_file(&mut rt, &list, id, 10 * (at as i64 + 1));
        assert!(top_of(&rt, &format!("{id}.md")).is_some(), "it is listed");
        assert_eq!(reading(&rt), read);
    }
}

/// The place in a file that was scrolled belongs to that file.
#[test]
fn another_row_opens_at_its_top() {
    let (mut rt, list) = unpressed();
    let scrolled = |rt: &Runtime<App>| {
        let own = rt.state.windows.first().panes.reader.scrolled.borrow();
        own[&READER].get()
    };
    for (id, minutes) in [("art_long_one", 10), ("art_long_two", 20)] {
        send_file(&mut rt, &list, id, minutes);
    }
    let pick = |rt: &mut Runtime<App>, id: &'static str| {
        let list = list.clone();
        rt.update(move |s, tx| {
            let window = tx.window_key().map(str::to_owned);
            let own = s.windows.get_mut(window.as_deref());
            own.panes.artifacts.pick(&list, id);
        });
        settle(rt, 4);
        assert_eq!(reading(rt), id);
    };
    pick(&mut rt, "art_long_one");
    rt.update(|_, tx| tx.scroll_to_instant("reader-2", 0., 900.));
    settle(&mut rt, 3);
    assert_eq!(scrolled(&rt)[0], 900.);
    pick(&mut rt, "art_long_two");
    assert_eq!(scrolled(&rt)[0], 0.);
    assert!(
        top_of(&rt, "Part 1").is_some(),
        "its first words are in sight"
    );
}

#[test]
fn reader_timing_logs_a_picture_once_after_decode_not_after_read() {
    use std::time::{Duration, Instant};

    const ID: &str = "art_0000000000000004";
    for decodes in [false, true] {
        let opened = Instant::now();
        reader_reads::TEST_TIME.set(Some(opened));
        let mut rt = window_of((1400., 500.));
        let mut bytes = None;
        rt.update(|s, _| {
            crate::reader_scene(s, ID);
            let Some(Content::Bytes { bytes: sample, .. }) = s.data.artifacts.shown_content(ID)
            else {
                panic!("the scene supplies a PNG");
            };
            // An intact PNG header does not mean the image has decoded.
            bytes = Some(if decodes {
                sample.clone()
            } else {
                std::sync::Arc::new(sample[..24].to_vec())
            });
            s.data.artifacts.showing_content(&[]);
            s.data.artifacts.showing_content(&[ID.to_owned()]);
        });
        settle(&mut rt, 1);
        reader_reads::TEST_TIME.set(Some(opened + Duration::from_millis(500)));
        let logs = alfonso_core::log::capture(|| {
            rt.update(|s, _| {
                s.data.apply_reader_content(
                    ID.into(),
                    Content::Bytes {
                        mime: "image/png".into(),
                        bytes: bytes.take().unwrap(),
                        sealed: true,
                        at: Instant::now(),
                    },
                );
            });
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                rt.frame(0.);
                if rt.state.panes.reader.pictures.decoded(ID) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "waiting for the reader image cache to finish"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            settle(&mut rt, 3);
        });
        let matching: Vec<_> = logs
            .iter()
            .filter(|line| line.contains(&format!("reader: {ID}:")))
            .collect();
        assert_eq!(matching.len(), usize::from(decodes), "{matching:?}");
        if decodes {
            assert!(matching[0].contains("drawn in 500 ms"));
            // The bytes were held when the reader opened, and the draw that
            // asked for the decode came half a second later.
            assert!(
                matching[0].contains("500 ms from the bytes to drawn: 500 ms before the decode was asked for, 0 ms waiting for a decoder"),
                "{matching:?}"
            );
        }
        reader_reads::TEST_TIME.set(None);
    }
}

#[test]
fn the_artifact_picture_opens_held_bytes_and_returns_to_the_same_reader() {
    use alfonso_core::history::Document;

    const ID: &str = "art_0000000000000004";
    const PREVIEW: &str = "reader-picture-art_0000000000000004";
    let mut rt = window_of((1400., 500.));
    rt.update(|s, _| crate::reader_scene(s, ID));
    let address = Address::Artifact(ID.into()).key();
    let Some(Content::Bytes { bytes, .. }) = rt.state.data.artifacts.shown_content(&address) else {
        panic!("the artifact picture should already be held");
    };
    let bytes = bytes.clone();
    focus_reader(&mut rt);
    // Pictures decode off the window's thread and can wait behind other
    // tests' work in a full parallel run; the deadline only guards a hang.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        rt.frame(0.);
        if rt
            .state
            .windows
            .first()
            .panes
            .reader
            .scrolled
            .borrow()
            .get(&READER)
            .is_some_and(|scroll| scroll.get()[1] > 0.)
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "waiting for the artifact image to fill the short pane"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rt.update(|_, tx| tx.scroll_to_instant("reader-2", 0., 32.));
    rt.frame(0.);
    let preview = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.key.as_deref() == Some(PREVIEW)
                && element.label.as_deref() == Some(rules::OPEN_IMAGE)
                && element.role == "button"
                && element.visible[3] > 0.
        })
        .expect("a visible, labelled image button")
        .visible;
    let location = rect_of(&rt, PREVIEW).unwrap();
    let before = rt.state.windows.first().panes.reader.scrolled.borrow()[&READER].get();
    assert!(
        before[0] > 0.,
        "verify restoration from a nonzero scroll position"
    );
    let mut focus_before = None;
    rt.update(|_, tx| focus_before = tx.focused().map(str::to_owned));
    click(&mut rt, preview);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while rect_of(&rt, "reader-zoom-tools").is_none() {
        rt.frame(0.);
        assert!(
            std::time::Instant::now() < deadline,
            "waiting for the full picture reader"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(matches!(&*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Document(view))
            if matches!(&view.original, Document::Held { bytes: original, .. }
                if original.as_ref() == bytes.as_slice())));
    assert!(
        rt.state.documents.reads.is_empty(),
        "opening held bytes starts no document read"
    );
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rect_of(&rt, PREVIEW), Some(location));
    assert_eq!(
        rt.state.windows.first().panes.reader.scrolled.borrow()[&READER].get(),
        before
    );
    let mut focus_after = None;
    rt.update(|_, tx| focus_after = tx.focused().map(str::to_owned));
    assert_eq!(focus_after, focus_before);

    rt.update(|_, tx| tx.focus(PREVIEW, true));
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Document(_))
    ));
}

/// A picture the reader stops showing, and no longer reads ahead, stays
/// decoded for a while, so going back to its file shows it at once, and is
/// let go once no reader in any window has shown it for that long; the
/// window asks to be woken then.
#[test]
fn a_picture_the_reader_left_is_let_go_a_while_later() {
    use super::pictures::KEEP_FOR;
    use std::time::{Duration, Instant};

    let opened = Instant::now();
    reader_reads::TEST_TIME.set(Some(opened));
    let mut rt = window(|s| pictures_scene(s, 0, |_| true));
    let ids = |at: &[usize]| at.iter().map(|at| picture_id(*at)).collect::<Vec<_>>();
    assert_eq!(
        kept(&rt),
        ids(&[0, 1]),
        "the one picked and the one after it"
    );
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    rt.update(move |s, _| {
        s.windows
            .first_mut()
            .panes
            .artifacts
            .pick(&key, &picture_id(PICTURES - 1))
    });
    settle(&mut rt, 2);
    assert!(shows_key(&rt, "reader-picture-art_pic_4"));
    assert_eq!(
        kept(&rt),
        ids(&[0, 1, 3, 4]),
        "the first two kept a while after the reader left them"
    );
    let due = rt.wake_deadline().expect("a wake for when the pictures go");
    assert!(
        due <= rt.state.gate_clock + KEEP_FOR.as_secs_f64(),
        "the next wake, at {due}, comes after the pictures are due to go"
    );
    reader_reads::TEST_TIME.set(Some(opened + KEEP_FOR - Duration::from_millis(1)));
    rt.frame(KEEP_FOR.as_secs_f64() - 0.001);
    assert_eq!(
        kept(&rt),
        ids(&[0, 1, 3, 4]),
        "still kept a moment before then"
    );
    reader_reads::TEST_TIME.set(Some(opened + KEEP_FOR));
    rt.frame(0.001);
    assert_eq!(kept(&rt), ids(&[3, 4]));
    reader_reads::TEST_TIME.set(None);
}

/// A PNG of 400 by 300 pixels in one colour, `seed` telling each apart.
fn png(seed: u8) -> Vec<u8> {
    png_of(seed, 400, 300)
}

/// A PNG of `width` by `height` pixels in one colour, `seed` telling each
/// apart.
fn png_of(seed: u8, width: u32, height: u32) -> Vec<u8> {
    use image::ImageEncoder;
    let rgba = [seed, 80, 160, 255].repeat((width * height) as usize);
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
        .unwrap();
    png
}

/// Sets the bytes of picture `at` of [`pictures_scene`] to `bytes`.
fn hold_picture(s: &mut App, at: usize, bytes: Vec<u8>) {
    s.data.artifacts.set_content(
        Address::Artifact(picture_id(at)).key(),
        Content::Bytes {
            mime: "image/png".into(),
            bytes: std::sync::Arc::new(bytes),
            sealed: true,
            at: std::time::Instant::now(),
        },
    );
}

/// Whether the reader draws the picture at `key`, rather than only keeping
/// its place.
fn draws_pixels(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|element| {
        !element.exiting
            && element.key.as_deref() == Some(key)
            && element.test_id.as_deref() == Some(super::PIXELS_DRAWN)
    })
}

/// Frames until `shown` holds, for at most 30 seconds.
fn frames_until(rt: &mut Runtime<App>, what: &str, shown: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !shown(rt) {
        assert!(
            std::time::Instant::now() < deadline,
            "waited 30 s for {what}"
        );
        rt.frame(0.);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A picture taller than Rune decodes whole, which left the reader's frame
/// empty, shows, made for the reader's column; one the decoders can't read
/// says so in words once its decode has failed, never an empty frame.
#[test]
fn a_tall_picture_shows_and_one_that_can_t_be_read_says_why() {
    let mut rt = window(|s| {
        crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
        pictures_scene(s, 0, |_| false);
        hold_picture(s, 0, png_of(1, 600, 9000));
        hold_picture(s, 1, b"\x89PNG\r\n\x1a\nnot a picture".to_vec());
    });
    // Once decoded, the reader is built again and draws it at its shape.
    frames_until(&mut rt, "the tall picture drawn at its shape", |rt| {
        draws_pixels(rt, "reader-picture-art_pic_0")
            && rect_of(rt, "reader-picture-art_pic_0").is_some_and(|shown| shown[3] > 500.)
    });
    assert!(
        top_of(&rt, rules::PICTURE_TOO_LARGE_TO_OPEN).is_none(),
        "the tall picture shows"
    );
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    let logs = alfonso_core::log::capture(|| {
        rt.update(move |s, _| {
            s.windows
                .first_mut()
                .panes
                .artifacts
                .pick(&key, &picture_id(1))
        });
        frames_until(&mut rt, "the words of a picture that can't be read", |rt| {
            top_of(rt, rules::PICTURE_UNREADABLE).is_some()
        });
        settle(&mut rt, 3);
    });
    let logged: Vec<_> = logs
        .iter()
        .filter(|line| line.contains("picture: "))
        .collect();
    assert_eq!(logged.len(), 1, "logged once: {logged:?}");
}

/// The picture picked and the one read ahead beside it are made for the
/// reader's column, not decoded whole: a 2560 by 1600 picture in a column
/// some 680 points wide decodes at most 1024 pixels a side.
#[test]
fn pictures_read_ahead_are_made_for_the_reader_s_column() {
    let mut rt = window(|s| {
        crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
        pictures_scene(s, 0, |_| false);
    });
    // The bytes arrive once the reader is laid out, as a read's do; the
    // poll that sees them decodes both before the reader draws again.
    rt.update(|s, _| {
        hold_picture(s, 0, png_of(0, 2560, 1600));
        hold_picture(s, 1, png_of(1, 2560, 1600));
    });
    frames_until(&mut rt, "both pictures to decode", |rt| {
        let pictures = &rt.state.panes.reader.pictures;
        (0..2).all(|at| pictures.size_of(&picture_id(at)).is_some())
    });
    for at in 0..2 {
        let made = rt.state.panes.reader.pictures.size_of(&picture_id(at));
        let [w, h] = made.unwrap();
        assert!(w <= 1024 && h <= 1024, "{} made {w}x{h}", picture_id(at));
    }
}

/// A picture whose decode finishes after the reader was built, as one can
/// between a frame's poll and its build, leaves the reader kept as it was,
/// the same as the reader built again, until a poll has seen the picture
/// decoded; that poll builds the reader again, drawing the picture in the
/// place that has had its shape from the start.
#[test]
fn a_picture_decoded_after_the_reader_was_built_is_drawn_in_its_place_at_the_next_poll() {
    use std::time::Instant;

    const ID: &str = "art_pic_0";
    let key = format!("reader-picture-{ID}");
    for attempt in 1.. {
        let mut rt = window(|s| {
            crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
            pictures_scene(s, 0, |_| false);
        });
        // Larger than a screenshot, so its decode nearly always outlasts
        // the frame that asks for it. A run where it didn't, and the
        // picture was laid out decoded, is started again.
        rt.update(|s, _| hold_picture(s, 0, png_of(1, 5120, 3200)));
        frames_until(&mut rt, "the decode to be asked for", |rt| {
            rt.state.panes.reader.pictures.span_of(ID).is_some()
        });
        let drawn = rect_of(&rt, &key).expect("the reader shows the picture");
        let [_, _, w, h] = drawn;
        assert!(
            w > 0. && (h - w * 3200. / 5120.).abs() < 1.,
            "its place has its shape before it decoded: {w} by {h}"
        );
        if draws_pixels(&rt, &key) {
            assert!(
                attempt < 10,
                "every decode finished within the frame that asked for it"
            );
            continue;
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        while !rt.state.panes.reader.pictures.decoded(ID) {
            assert!(Instant::now() < deadline, "the picture decodes");
            std::thread::sleep(Duration::from_millis(2));
        }
        // The reader is kept in a frame that takes nothing new, so a debug
        // build compares it with the reader built again.
        let built = crate::screen_tests::pane_cells::builds_of(READER);
        crate::screen_tests::assert_kept_fresh(
            &mut rt,
            |_| {},
            "the picture decoded after the reader was built",
        );
        assert_eq!(
            crate::screen_tests::pane_cells::builds_of(READER),
            built,
            "the reader was kept"
        );
        rt.frame(0.);
        assert!(draws_pixels(&rt, &key), "drawn once a poll saw it decoded");
        assert_eq!(rect_of(&rt, &key), Some(drawn), "nothing moved");
        return;
    }
}

/// The file viewer opens a picture taller than Rune decodes whole as a
/// preview made for its frame; zoomed to its full size, it shows the tiles
/// of the picture in view and one round them, and no others.
#[test]
fn the_file_viewer_zooms_a_tall_picture_in_tiles() {
    let mut rt = window(|s| {
        pictures_scene(s, 0, |_| false);
        hold_picture(s, 0, png_of(1, 600, 9000));
    });
    let [x, y, w, _] = rect_of(&rt, "reader-picture-art_pic_0").expect("the reader shows it");
    // The picture runs far below the window: pressed near its top.
    click(&mut rt, [x, y, w, 100.]);
    settle(&mut rt, 3);
    let tiles = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("tile-")))
            .count()
    };
    let fitted = rect_of(&rt, "reader-picture").expect("the viewer shows the picture");
    assert!(fitted[3] > 100., "fitted to its frame: {fitted:?}");
    assert_eq!(tiles(&rt), 0, "fitted, the preview is sharp enough");
    click(&mut rt, fitted);
    settle(&mut rt, 3);
    let shown = tiles(&rt);
    // The picture is two tiles wide and 18 high; the frame shows a few
    // rows of them at full size, with a row round them, and no more.
    assert!((2..=16).contains(&shown), "{shown} tiles");
}

/// How many pictures [`pictures_scene`] lists.
const PICTURES: usize = 5;

fn picture_id(at: usize) -> String {
    format!("art_pic_{at}")
}

/// The Artifacts place listing [`PICTURES`] pictures one after another,
/// `art_pic_0` and on, with the reader on the one at `picked`. Those that
/// `held` names have their bytes held.
fn pictures_scene(s: &mut App, picked: usize, held: impl Fn(usize) -> bool) {
    use serde_json::json;
    use std::sync::Arc;

    crate::live_reader_readings(s);
    let records = (0..PICTURES)
        .map(|at| {
            json!({
                "artifact_id": picture_id(at), "title": format!("picture-{at}.png"),
                "mime": "image/png", "byte_count": 1000, "sealed": true, "kind": "file",
                "created_at": 1_800_000_000_000_i64,
            })
        })
        .collect();
    let key = crate::place_pages(s, records);
    for at in (0..PICTURES).filter(|at| held(*at)) {
        s.data.artifacts.set_content(
            Address::Artifact(picture_id(at)).key(),
            Content::Bytes {
                mime: "image/png".into(),
                bytes: Arc::new(png(at as u8)),
                sealed: true,
                at: std::time::Instant::now(),
            },
        );
    }
    s.windows
        .scene_mut()
        .panes
        .artifacts
        .pick(&key, &picture_id(picked));
    s.show_view_keyed("Artifacts");
}

/// Where the list's card of the row `id` is drawn.
fn card_of(rt: &Runtime<App>, id: &str) -> [f32; 4] {
    let key = format!("-{id}");
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("artifact-") && k.ends_with(&key))
        })
        .unwrap_or_else(|| panic!("the list shows {id}"))
        .rect
}

fn kept(rt: &Runtime<App>) -> Vec<String> {
    let mut kept = rt.state.panes.reader.pictures.kept();
    kept.sort();
    kept
}

/// A test's stand-in connection: the reads a poll starts ahead.
fn reads_ahead(rt: &mut Runtime<App>) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
    let ahead = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (calls, ahead_calls) = (std::rc::Rc::default(), ahead.clone());
    rt.update(move |s, _| {
        s.panes.reader.calls = Some(calls);
        s.panes.reader.ahead_calls = Some(ahead_calls);
    });
    ahead
}

/// The pictures beside the one picked decode ahead, so a press on one
/// shows it in the frame of the press, decoded before the press.
#[test]
fn a_picture_beside_the_one_picked_shows_in_the_frame_of_the_press() {
    use std::time::{Duration, Instant};

    let opened = Instant::now();
    reader_reads::TEST_TIME.set(Some(opened));
    let mut rt = window(|s| pictures_scene(s, 2, |_| true));
    assert_eq!(
        kept(&rt),
        (1..4).map(picture_id).collect::<Vec<_>>(),
        "the picture picked and the one either side are decoded"
    );
    let pictures = &rt.state.panes.reader.pictures;
    let asked = pictures.span_of("art_pic_3").unwrap().asked;
    reader_reads::TEST_TIME.set(Some(opened + Duration::from_secs(1)));
    let card = card_of(&rt, "art_pic_3");
    click(&mut rt, card);
    let shown = rect_of(&rt, "reader-picture-art_pic_3").expect("the press shows it");
    assert!(
        shown[3] > 0.,
        "drawn at its size in the frame of the press: {shown:?}"
    );
    assert_eq!(
        rt.state
            .panes
            .reader
            .pictures
            .span_of("art_pic_3")
            .unwrap()
            .asked,
        asked,
        "decoded before the press, not at it"
    );
    reader_reads::TEST_TIME.set(None);
}

/// As the button goes down on a card, before the release picks it, its
/// file is read and its picture decoded; a press released elsewhere picks
/// nothing and leaves them warm.
#[test]
fn a_press_reads_and_decodes_its_row_as_the_button_goes_down() {
    // Its read: the row's bytes are not held.
    let mut rt = window(|s| pictures_scene(s, 0, |at| at != 4));
    let ahead = reads_ahead(&mut rt);
    settle(&mut rt, 2);
    assert!(
        !ahead.borrow().contains(&picture_id(4)),
        "{:?}",
        ahead.borrow()
    );
    let [x, y, w, h] = card_of(&rt, "art_pic_4");
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.frame(0.);
    assert!(
        ahead.borrow().contains(&picture_id(4)),
        "the read starts as the button goes down: {:?}",
        ahead.borrow()
    );
    // Its decode: the row's bytes are held.
    let mut rt = window(|s| pictures_scene(s, 0, |_| true));
    assert!(!kept(&rt).contains(&picture_id(4)), "{:?}", kept(&rt));
    let [x, y, w, h] = card_of(&rt, "art_pic_4");
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.frame(0.);
    assert!(kept(&rt).contains(&picture_id(4)), "{:?}", kept(&rt));
    // Released off the card: nothing picked, the picture still kept.
    rt.pointer_move(x + w / 2., y + h * 3.);
    rt.pointer_up(x + w / 2., y + h * 3.);
    settle(&mut rt, 2);
    assert!(shows_key(&rt, "reader-picture-art_pic_0"));
    assert!(!shows_key(&rt, "reader-picture-art_pic_4"));
    assert!(kept(&rt).contains(&picture_id(4)), "{:?}", kept(&rt));
}

/// A key that picks the next row starts its read in the key's own frame,
/// not in the frame after the reader shows it.
#[test]
fn a_key_that_picks_a_row_starts_its_read_in_its_own_frame() {
    let mut rt = window(|s| crate::reader_scene(s, "art_0000000000000004"));
    let ahead = reads_ahead(&mut rt);
    settle(&mut rt, 2);
    let list = card_of(&rt, "art_0000000000000004");
    click(&mut rt, list);
    settle(&mut rt, 2);
    let before = ahead.borrow().len();
    press(&mut rt, Key::Down);
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    let picked = rt.state.windows.first().panes.artifacts.held(&key);
    let picked = picked.expect("the key picked a row").to_owned();
    assert_ne!(picked, "art_0000000000000004");
    assert_eq!(
        ahead.borrow()[before..],
        [picked],
        "the read of the row the key picked starts in the key's frame"
    );
}

/// Park Rune's decode workers in the wakers of separate probe images. The
/// reader's request then stays queued until the test drops the release sender.
fn pause_picture_decoders() -> (std::sync::mpsc::Sender<()>, Vec<rune::Pixels>) {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let (release, parked) = mpsc::channel();
    let parked = Mutex::new(parked);
    let (entered, wait) = mpsc::channel();
    let cache = rune::ImageCache::new(Arc::new(move || {
        entered.send(()).ok();
        parked
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .ok();
    }));
    let probes: Vec<_> = (0..workers).map(|_| rune::Pixels::new()).collect();
    for probe in &probes {
        // Larger than the 64 by 64 pixels Rune handles on the calling thread.
        cache.rgba_into(probe, 65, 65, vec![0; 65 * 65 * 4]);
    }
    for _ in &probes {
        wait.recv_timeout(Duration::from_secs(30))
            .expect("the decoder parked");
    }
    (release, probes)
}

/// A decode must not change a kept frame after that frame's poll. The
/// next poll publishes its pixels, and that frame logs the open.
#[test]
fn a_picture_decoded_between_frames_is_drawn_by_the_next_frame() {
    use std::time::{Duration, Instant};

    const ID: &str = "art_pic_0";
    const LIMIT: Duration = Duration::from_secs(30);
    let opened = Instant::now();
    reader_reads::TEST_TIME.set(Some(opened));
    let mut rt = window(|s| {
        crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
        pictures_scene(s, 0, |_| false);
    });
    let image = png(1);
    let (release, _probes) = pause_picture_decoders();
    rt.update(move |s, _| hold_picture(s, 0, image));
    let deadline = Instant::now() + LIMIT;
    let watch = loop {
        rt.frame(0.);
        if let Some(watch) = rt.state.panes.reader.pictures.watch_of(ID) {
            break watch;
        }
        assert!(Instant::now() < deadline, "the frame asks for the decode");
    };
    let key = format!("reader-picture-{ID}");
    let place = rect_of(&rt, &key).expect("the reader shows the picture's place");
    assert!(!draws_pixels(&rt, &key));
    assert_eq!(watch.span().decoded, None, "the decode is still parked");
    let built = crate::screen_tests::pane_cells::builds_of(READER);
    drop(release);
    assert!(
        watch.wait_for_decode(LIMIT).is_some(),
        "the image cache's waker stamps the decode"
    );

    // Let the next build keep the last poll's state even though Rune's
    // pixels have changed, as when a decode lands just after a real poll.
    crate::screen_tests::assert_kept_fresh(&mut rt, |_| {}, "picture decoded after the poll");
    assert_eq!(
        crate::screen_tests::pane_cells::builds_of(READER),
        built,
        "the reader was kept"
    );
    assert_eq!(
        rt.state.windows.first().panes.reader.open_pending(READER),
        Some(true)
    );

    reader_reads::TEST_TIME.set(Some(opened + Duration::from_millis(500)));
    let logs = alfonso_core::log::capture(|| {
        rt.frame(0.);
        assert_eq!(
            rt.state.windows.first().panes.reader.open_pending(READER),
            Some(true),
            "the timing must still be waiting for the draw hook, not ended by a poll"
        );
        // The windowless runtime doesn't report a drawn frame. Deliver the
        // same callback native windows use, before another poll can log it.
        crate::windows::frame_drawn(&rt);
    });
    let [_, _, w, h] = rect_of(&rt, &key).expect("the reader shows it");
    assert!(
        w > 0. && (h - w * 3. / 4.).abs() < 1.,
        "drawn at its shape by the next frame: {w} by {h}"
    );
    assert!(draws_pixels(&rt, &key));
    assert_eq!([w, h], [place[2], place[3]], "its place kept its size");
    assert_eq!(
        rt.state.windows.first().panes.reader.open_pending(READER),
        Some(false),
        "the window's draw hook ends the picture timing without another poll"
    );
    assert!(
        logs.iter()
            .any(|line| line.contains(&format!("reader: {ID}: drawn in 500 ms"))),
        "{logs:?}"
    );
    reader_reads::TEST_TIME.set(None);
}

/// One open timed in a window with no screen: the reader picks a file
/// whose bytes arrive at `asked`; Rune's decoders make its picture for the
/// reader's column; frames run until one has drawn it at its shape.
struct FirstFrame {
    /// The bytes arriving to the frame that drew the picture.
    total: Duration,
    /// Its decode, as the decode clock stamped it.
    decode: alfonso_core::panes::reader_timing::DecodeSpan,
    asked: std::time::Instant,
    /// The size the picture was made at, and the side of the square the
    /// reader asked for.
    made: [u32; 2],
    side: u32,
}

/// Times the reader from `bytes` of type `mime` arriving to the first
/// frame that draws them as a picture ([`FirstFrame`]).
fn first_frame(mime: &str, bytes: std::sync::Arc<Vec<u8>>) -> FirstFrame {
    use std::time::Instant;

    let mut rt = window(|s| {
        crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
        pictures_scene(s, 0, |_| false);
    });
    let id = picture_id(0);
    let mime = mime.to_owned();
    let asked = Instant::now();
    let held = id.clone();
    rt.update(move |s, _| {
        s.data.artifacts.set_content(
            Address::Artifact(held).key(),
            Content::Bytes {
                mime,
                bytes,
                sealed: true,
                at: Instant::now(),
            },
        );
    });
    let key = format!("reader-picture-{id}");
    let deadline = asked + Duration::from_secs(60);
    loop {
        rt.frame(0.);
        if draws_pixels(&rt, &key) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the picture was never drawn: the reader's column {:?}, made {:?}, drawn {:?}",
            rt.state.panes.reader.frame.get(),
            rt.state.panes.reader.pictures.size_of(&id),
            rect_of(&rt, &key),
        );
        std::thread::yield_now();
    }
    let total = asked.elapsed();
    let pictures = &rt.state.panes.reader.pictures;
    let side = match rt.state.data.artifacts.shown_content(&id) {
        Some(Content::Bytes { bytes, .. }) => {
            super::preview_side(rt.state.panes.reader.frame.get(), bytes)
        }
        _ => 0,
    };
    FirstFrame {
        total,
        decode: pictures.span_of(&id).expect("the reader kept its picture"),
        asked,
        made: pictures.size_of(&id).expect("decoded"),
        side,
    }
}

/// The pictures the budgets are measured on: a screenshot, a 12-megapixel
/// photo, a full-page capture 15850 pixels tall, and an 8000 by 8000 scan.
fn budget_pictures() -> Vec<(&'static str, &'static str, std::sync::Arc<Vec<u8>>)> {
    use super::pictures::tests::{photo, screenshot};
    vec![
        (
            "2560x1600 screenshot PNG",
            "image/png",
            screenshot(2560, 1600, 1),
        ),
        ("4000x3000 photo JPEG", "image/jpeg", photo(4000, 3000, 2)),
        (
            "3440x15850 page PNG",
            "image/png",
            screenshot(3440, 15850, 3),
        ),
        ("8000x8000 PNG", "image/png", screenshot(8000, 8000, 4)),
    ]
    .into_iter()
    .map(|(name, mime, bytes)| (name, mime, std::sync::Arc::new(bytes)))
    .collect()
}

/// The middle of three opens of each budget picture, with each phase,
/// printed; and how long Rune takes to decode it whole, which the reader
/// no longer waits for.
fn measure_budgets() -> Vec<(&'static str, Duration)> {
    use std::time::Instant;

    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let mut medians = Vec::new();
    for (name, mime, bytes) in budget_pictures() {
        eprintln!("{name}: {} KB", bytes.len() / 1024);
        let mut runs: Vec<FirstFrame> = (0..3).map(|_| first_frame(mime, bytes.clone())).collect();
        runs.sort_by_key(|run| run.total);
        for run in &runs {
            let span = run.decode;
            let at = |stamp: Option<Instant>| {
                stamp.map_or(f64::NAN, |at| ms(at.saturating_duration_since(run.asked)))
            };
            eprintln!(
                "  first frame {:.1} ms: decode asked at {:.1}, a decoder took it at {:.1}, decoded and scaled to {}x{} (for a {}-pixel square) at {:.1}, seen by a poll at {:.1}",
                ms(run.total),
                ms(span.asked.saturating_duration_since(run.asked)),
                at(span.started),
                run.made[0],
                run.made[1],
                run.side,
                at(span.decoded),
                at(span.framed),
            );
        }
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let start = Instant::now();
        let whole = cache.load(std::sync::Arc::<[u8]>::from(bytes.as_slice()));
        let size = whole.wait();
        eprintln!(
            "  decoded whole by Rune instead: {:.1} ms ({size:?})",
            ms(start.elapsed())
        );
        medians.push((name, runs[1].total));
    }
    medians
}

/// The budgets from the bytes arriving to the frame that draws them: a
/// screenshot and a 12-megapixel photo within 60 ms, a page 15850 pixels
/// tall within 250 ms. Run alone, in release, by name with `--ignored
/// --nocapture`: other tests decoding beside it take its decoders.
#[test]
#[ignore = "a timing budget: run alone, in release"]
fn budget_pictures_reach_their_first_frame_in_time() {
    let medians = measure_budgets();
    let budget = |name: &str| match name {
        "2560x1600 screenshot PNG" | "4000x3000 photo JPEG" => Some(Duration::from_millis(60)),
        "3440x15850 page PNG" => Some(Duration::from_millis(250)),
        _ => None,
    };
    let over: Vec<_> = medians
        .iter()
        .filter(|(name, total)| budget(name).is_some_and(|budget| *total > budget))
        .collect();
    assert!(over.is_empty(), "over budget: {over:?}");
}
