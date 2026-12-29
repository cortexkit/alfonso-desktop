use std::{
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant, UNIX_EPOCH},
};

use alfonso_core::panes::document::FileCommand;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{App, Document, active, draw::file_menu_key, open, outside::CopyTest};
use crate::{
    screen_tests::{click, menus, rect_of, top_of, window_of},
    source::Live,
};

const NAME: &str = "Plan.md";
const MIME: &str = "text/markdown";
const DIGEST: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
const PRISTINE: &str = "“Open in…” opens a copy. Your Fonso doesn’t see changes you make in it.";

fn wait(rt: &mut Runtime<App>, mut done: impl FnMut(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !done(rt) {
        assert!(
            Instant::now() < end,
            "the reader did not finish the file action"
        );
        rt.frame(0.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn open_menu(rt: &mut Runtime<App>) {
    let anchor = file_menu_key(active(&rt.state, crate::state::FIRST).unwrap());
    let rect = rect_of(rt, &anchor).unwrap();
    click(rt, rect);
    wait(rt, |rt| {
        menus::labels(rt)
            .iter()
            .any(|label| label.starts_with("TextEdit.app"))
    });
}

fn only_in_menu(rt: &mut Runtime<App>, words: &str) {
    assert!(top_of(rt, words).is_none());
    let before = top_of(rt, "hello").unwrap();
    open_menu(rt);
    let notices: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .collect();
    assert_eq!(notices.len(), 1, "one notice, in Open in…");
    assert!(!notices[0].text_cut);
    assert_eq!(top_of(rt, "hello"), Some(before));
}

#[test]
fn reader_working_copy_survives_reopen_and_original_is_reached_with_the_keyboard() {
    let cache = std::env::temp_dir().join(format!("alfonso-window-copy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&cache);
    let path = cache.join(DIGEST).join(NAME);
    let opened = Arc::new(Mutex::new(Vec::new()));

    let mut rt = window_of((1100., 760.));
    rt.update(|s, tx| {
        *s.live = Some(Live::for_avatar_benchmark(Arc::new(|| {})));
        s.documents.copy_test = Some(CopyTest {
            cache: cache.clone(),
            opened: opened.clone(),
        });
        open(
            s,
            Document::Held {
                known: None,
                name: NAME.into(),
                mime: MIME.into(),
                bytes: Arc::from(b"hello".as_slice()),
            },
            Some(tx),
        );
    });
    wait(&mut rt, |rt| top_of(rt, "hello").is_some());
    assert!(top_of(&rt, PRISTINE).is_none());
    let shortcut = Mods {
        cmd: true,
        ..Mods::default()
    };
    key(&mut rt, Key::Command('o'), shortcut);
    wait(&mut rt, |_| opened.lock().unwrap().len() == 1);
    assert_eq!(fs::read(&path).unwrap(), b"hello");
    only_in_menu(&mut rt, PRISTINE);
    assert!(
        !menus::labels(&rt)
            .iter()
            .any(|label| label == FileCommand::OpenOriginal.label())
    );
    menus::dismiss(&mut rt, true);

    fs::write(&path, b"notes").unwrap();
    let displayed = rt.state.model.now;
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_millis(displayed as u64))
        .unwrap();
    let when = alfonso_core::times::taken_at(displayed, displayed, rt.state.zone());
    let changed = format!(
        "“Open in…” opens your copy, changed {when}. Your Fonso doesn’t see those changes."
    );
    key(&mut rt, Key::Command('o'), shortcut);
    wait(&mut rt, |rt| {
        opened.lock().unwrap().len() == 2
            && active(&rt.state, crate::state::FIRST).is_some_and(|view| view.copy.state.changed())
    });
    assert_eq!(
        opened.lock().unwrap()[..],
        [
            (FileCommand::OpenInDefaultApp, path.clone()),
            (FileCommand::OpenInDefaultApp, path.clone())
        ]
    );
    assert_eq!(fs::read(&path).unwrap(), b"notes");

    only_in_menu(&mut rt, &changed);
    let labels = menus::labels(&rt);
    assert_eq!(labels.last().unwrap(), FileCommand::OpenOriginal.label());
    assert_eq!(fs::read(&path).unwrap(), b"notes");
    let on_original = |rt: &Runtime<App>| {
        rt.elements().into_iter().any(|e| {
            e.focused
                && !e.exiting
                && e.role == "menuitem"
                && e.label.as_deref() == Some(FileCommand::OpenOriginal.label())
        })
    };
    for _ in 0..labels.len() {
        if on_original(&rt) {
            break;
        }
        key(&mut rt, Key::Down, Mods::default());
    }
    assert!(on_original(&rt));
    key(&mut rt, Key::Enter, Mods::default());
    wait(&mut rt, |_| opened.lock().unwrap().len() == 3);
    let original = path.with_file_name("Plan (original).md");
    assert_eq!(
        opened.lock().unwrap()[2],
        (FileCommand::OpenOriginal, original.clone())
    );
    assert_eq!(fs::read(original).unwrap(), b"hello");
    assert_eq!(fs::read(path).unwrap(), b"notes");
    fs::remove_dir_all(cache).unwrap();
}
