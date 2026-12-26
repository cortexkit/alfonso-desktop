use std::time::{Duration, Instant};

use rune::Runtime;

use super::{scenes::*, *};
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

fn wait(rt: &mut Runtime<App>, state: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        settle(rt, 1);
        if ready(rt) {
            return;
        }
        assert!(Instant::now() < deadline, "the window did not show {state}");
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn opened(rt: &Runtime<App>) -> &Opened {
    active(&rt.state, crate::state::FIRST)
        .and_then(|view| view.folder.as_ref())
        .expect("folder view")
}

#[test]
fn folder_view_window_states() {
    for (scene, size) in [
        (FolderScene::Rest, (1244., 776.)),
        (FolderScene::Inside, (1244., 776.)),
        (FolderScene::Narrow, (1244., 636.)),
        (FolderScene::Many, (1244., 576.)),
        (FolderScene::Refused, (1244., 416.)),
    ] {
        let mut rt = window_of(size);
        rt.update(move |s, _| folder_scene(s, scene));
        match scene {
            FolderScene::Rest => {
                wait(&mut rt, "the root listing", |rt| {
                    rect_of(rt, "folder-preview-empty").is_some()
                });
                assert!(labelled(&rt, "list19-pass1, folder").is_some());
                assert!(top_of(&rt, "Up").is_none());
            }
            FolderScene::Inside => {
                wait(&mut rt, "the automatically opened README", |rt| {
                    top_of(rt, READ_ME_TITLE).is_some()
                });
                assert!(top_of(&rt, "Up").is_some());
                assert!(labelled(&rt, "README.md, 149 KB").is_some());
            }
            FolderScene::Narrow => {
                wait(&mut rt, "the narrow list", |rt| {
                    labelled(rt, "README.md, 149 KB").is_some()
                });
                assert!(rect_of(&rt, "folder-preview").is_none());
                assert!(top_of(&rt, "Up").is_some());
            }
            FolderScene::Many => {
                wait(&mut rt, "the listing limit", |rt| {
                    top_of(rt, "Showing the first 500 of 2,341 entries.").is_some()
                });
                assert!(labelled(&rt, "order-closed.png, 212 KB").is_some());
            }
            FolderScene::Refused => {
                wait(&mut rt, "the folder refusal", |rt| {
                    top_of(rt, "This computer doesn’t let the app open this folder.").is_some()
                });
                assert!(rect_of(&rt, "folder-list").is_none());
                assert!(top_of(&rt, "Move").is_none());
            }
            FolderScene::Long => unreachable!(),
        }
    }
}

#[test]
fn folder_view_keyboard_reads_only_the_shown_folder_and_refreshes_on_return() {
    let mut rt = window_of((1244., 776.));
    let root = path(ROOT);
    rt.update(|s, tx| {
        samples(s);
        super::super::open_link(s, &path(ROOT), Default::default(), None, tx);
    });
    wait(&mut rt, "the linked root", |rt| {
        labelled(rt, "list19-pass1, folder").is_some()
    });
    assert_eq!(
        rt.state.documents.folder_reads.as_slice(),
        std::slice::from_ref(&root),
        "only the shown linked root was read"
    );
    press(&mut rt, Key::Left);
    assert_eq!(opened(&rt).model.path(), root);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    wait(&mut rt, "the child README", |rt| {
        top_of(rt, READ_ME_TITLE).is_some()
    });
    let child = alfonso_core::links::folder_child(&root, INSIDE).unwrap();
    assert_eq!(
        rt.state.documents.folder_reads,
        [root.clone(), child.clone()]
    );
    press(&mut rt, Key::Left);
    wait(&mut rt, "a refreshed linked root", |rt| {
        labelled(rt, "list19-pass1, folder").is_some()
    });
    assert_eq!(rt.state.documents.folder_reads, [root.clone(), child, root]);
    assert_eq!(opened(&rt).model.cursor(), Some(0));
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
}

/// A folder's listing is read by the poll once the folder shows, and it
/// first shows in a draw, after that frame's poll has run. So that draw
/// asks at once for the next frame, whose poll reads the listing, though
/// nothing else wakes the window.
#[test]
fn a_shown_folder_is_read_by_the_poll_of_the_frame_right_after_it_shows() {
    let mut rt = window_of((1244., 776.));
    rt.update(|s, tx| {
        samples(s);
        super::super::open_link(s, &path(ROOT), Default::default(), None, tx);
    });
    for _ in 0..10 {
        rt.frame(0.);
        if rect_of(&rt, "folder-name").is_some() {
            break;
        }
    }
    assert!(rect_of(&rt, "folder-name").is_some(), "the folder shows");
    assert!(
        rt.state.documents.folder_reads.is_empty(),
        "the poll of the frame that first showed the folder ran before it showed"
    );
    assert!(
        crate::screen_tests::next_frame_due(&rt),
        "the frame that showed the folder asked for no next frame, so its listing waits for something else to wake the window"
    );
    rt.frame(0.);
    assert_eq!(
        rt.state.documents.folder_reads,
        [path(ROOT)],
        "the next frame's poll reads the listing"
    );
}

#[test]
fn folder_view_narrow_keys_replace_the_list_and_go_back_to_it() {
    let mut rt = window_of((1244., 636.));
    rt.update(|s, tx| {
        folder_scene(s, FolderScene::Narrow);
        tx.focus(SURFACE, false);
    });
    wait(&mut rt, "the narrow list", |rt| {
        labelled(rt, "README.md, 149 KB").is_some()
    });
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    wait(&mut rt, "the transcript", |rt| {
        top_of(rt, "First transcript").is_some()
    });
    assert!(rect_of(&rt, "folder-list").is_none());
    assert!(labelled(&rt, "Back to list").is_some());
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    wait(&mut rt, "the file reader's find field", |rt| {
        rect_of(rt, "document-find-field").is_some()
    });
    press(&mut rt, Key::Left);
    assert!(
        rect_of(&rt, "folder-list").is_none(),
        "Left still moves the caret in the file reader's find field"
    );
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Left);
    wait(&mut rt, "the list again", |rt| {
        rect_of(rt, "folder-list").is_some()
    });
    assert!(rect_of(&rt, "folder-preview").is_none());
    assert_eq!(opened(&rt).model.cursor(), Some(1));
}

#[test]
fn folder_view_read_waits_for_the_folder_to_draw() {
    let mut rt = window_of((1244., 776.));
    rt.update(|s, tx| {
        samples(s);
        super::super::open_link(s, &format!("{}/", path(ROOT)), Default::default(), None, tx);
        let view = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog).unwrap();
        poll(view, &mut s.documents, s.live.as_ref(), &mut s.data, tx);
        assert!(
            s.documents.folder_reads.is_empty(),
            "opening state alone must not start a listing read"
        );
    });
    wait(&mut rt, "the folder after its first draw", |rt| {
        labelled(rt, "list19-pass1, folder").is_some()
    });
    assert_eq!(rt.state.documents.folder_reads, [path(ROOT)]);
}

#[test]
fn folder_view_dir_refusal_not_a_folder_falls_back_to_the_file_once() {
    let mut rt = window_of((1244., 776.));
    rt.update(|s, tx| {
        let file = "/work/changed.md";
        s.documents
            .folder_samples
            .insert(file.into(), Err(Failure::NotAFolder));
        s.documents.samples.insert(
            file.into(),
            super::super::Reply::File(b"# Now a file".to_vec().into()),
        );
        super::super::open_link(s, "/work/changed.md/", Default::default(), None, tx);
    });
    wait(&mut rt, "the fallback file", |rt| {
        top_of(rt, "Now a file").is_some()
    });
    assert_eq!(rt.state.documents.folder_reads, ["/work/changed.md"]);
    assert!(
        matches!(&rt.state.documents.reads[..], [Document::File { path, .. }] if path == "/work/changed.md")
    );
    assert!(rect_of(&rt, "folder-name").is_none());
}

#[test]
fn folder_view_many_mounts_nearby_rows_and_cursor_reveals_the_last_one() {
    let mut rt = window_of((1244., 576.));
    rt.update(|s, tx| {
        folder_scene(s, FolderScene::Many);
        tx.focus(SURFACE, false);
    });
    wait(&mut rt, "the first rows", |rt| {
        labelled(rt, "order-closed.png, 212 KB").is_some()
    });
    let mounted = rt
        .elements()
        .iter()
        .filter(|element| {
            element
                .key
                .as_ref()
                .is_some_and(|key| key.starts_with("folder-slot-"))
        })
        .count();
    assert!(
        (1..80).contains(&mounted),
        "500 entries, but just {mounted} rows mounted"
    );
    press(&mut rt, Key::Up);
    wait(&mut rt, "the last row brought into sight", |rt| {
        rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("window-493.png, 212 KB") && e.visible[3] > 0.)
    });
    assert_eq!(opened(&rt).model.cursor(), Some(499));
}

#[test]
fn folder_view_look_only_reads_but_never_opens_the_system_file_manager() {
    let mut rt = window_of((1244., 776.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.documents.outside = Some(Vec::new());
        folder_scene(s, FolderScene::Rest);
    });
    wait(&mut rt, "a listing in a look-only window", |rt| {
        labelled(rt, "list19-pass1, folder").is_some()
    });
    let menu = rect_of(&rt, "folder-open-in").unwrap();
    click(&mut rt, menu);
    wait(&mut rt, "the folder's Open in menu", |rt| {
        top_of(rt, rules::OPEN_MANAGER).is_some()
    });
    let open = rect_of(&rt, "menu-item-0").expect("the file manager command");
    click(&mut rt, open);
    assert!(
        rt.state.documents.outside.as_ref().unwrap().is_empty(),
        "the folder never leaves the look-only window"
    );
    let copy = rect_of(&rt, "folder-copy-path").unwrap();
    click(&mut rt, copy);
    assert!(
        !opened(&rt).copied,
        "a look-only copy cannot claim to have changed the clipboard"
    );
}
