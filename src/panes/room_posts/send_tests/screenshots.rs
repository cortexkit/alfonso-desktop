use super::*;
use rune::{ClipboardContent, ClipboardImage};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) struct Cache(PathBuf);

impl Cache {
    pub(super) fn new(rt: &mut Runtime<App>) -> Self {
        let (_, id) = alfonso_core::wire::attempt();
        let path = std::env::temp_dir().join(format!("room paste {id}"));
        fs::create_dir(&path).unwrap();
        let cache = path.clone();
        rt.update(move |s, _| s.windows.first_mut().panes.room_posts.paste_cache = Some(cache));
        Self(path)
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn image() -> ClipboardImage {
    ClipboardImage::from_png(alfonso_core::attachments::sample_png(24, 16)).unwrap()
}

pub(super) fn wait_for(rt: &mut Runtime<App>, expected: impl Fn(&Runtime<App>) -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !expected(rt) {
        assert!(
            Instant::now() < until,
            "room paste: words={:?}, before={:?}, notice={}, saving={}",
            draft(rt, ROOM),
            rt.state
                .panes
                .room_posts
                .drafts
                .draft(ROOM)
                .and_then(|d| d.quotes.first())
                .map(|q| &q.before),
            rt.state.windows.first().page_toast.is_some(),
            rt.state.windows.first().panes.room_posts.paste.is_some()
        );
        rt.frame(0.);
        std::thread::yield_now();
    }
    settle(rt, 2);
}

#[test]
fn room_screenshot_is_saved_before_its_path_is_offered_and_can_be_undone() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let cache = Cache::new(&mut rt);
    write(&mut rt, pane, "See here now");
    rt.update(|s, _| send::edit(s, ROOM, |edit| edit.set_selection(4, 8)));
    settle(&mut rt, 2);
    let photo = image();
    rt.paste_content(ClipboardContent::new("").with_image(photo.clone()));
    wait_for(&mut rt, |rt| draft(rt, ROOM).contains(".png"));
    let words = draft(&rt, ROOM);
    let path = PathBuf::from(
        words
            .strip_prefix("See `")
            .unwrap()
            .strip_suffix("` now")
            .unwrap(),
    );
    assert!(path.is_absolute() && path.starts_with(&cache.0));
    assert_eq!(path.extension().unwrap(), "png");
    assert_eq!(fs::read(path).unwrap(), photo.png());
    assert!(sent(&rt).is_empty());
    key(
        &mut rt,
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(draft(&rt, ROOM), "See here now");
}

#[test]
fn a_room_screenshot_in_a_quote_does_not_replace_the_rest_of_the_draft() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let cache = Cache::new(&mut rt);
    q(&mut rt, pane);
    key(&mut rt, Key::Up, Mods::default());
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    wait_for(&mut rt, |rt| {
        rt.state
            .panes
            .room_posts
            .drafts
            .draft(ROOM)
            .is_some_and(|draft| draft.quotes[0].before.contains(".png"))
    });
    let draft = rt.state.panes.room_posts.drafts.draft(ROOM).unwrap();
    let words = &draft.quotes[0].before;
    let path = PathBuf::from(words.strip_prefix('`').unwrap().strip_suffix("` ").unwrap());
    assert!(path.starts_with(&cache.0));
    assert!(path.is_file());
    assert!(draft.text.is_empty());
    assert!(sent(&rt).is_empty());
}

#[test]
fn image_previews_and_look_only_pastes_never_write_a_room_screenshot() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let cache = Cache::new(&mut rt);
    write(&mut rt, pane, "See ");
    rt.paste_content(ClipboardContent::new("this").with_image(image()));
    settle(&mut rt, 2);
    assert_eq!(draft(&rt, ROOM), "See this");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().panes.room_posts.paste.is_none());
    assert_eq!(draft(&rt, ROOM), "See this");
    assert_eq!(fs::read_dir(cache.0.as_path()).unwrap().count(), 0);
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_late_room_screenshot_neither_posts_nor_overwrites_new_words() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let _cache = Cache::new(&mut rt);
    write(&mut rt, pane, "Look");
    // Keep the entire sequence in one update so no poll can take the
    // saved path until the edit and the early Return have both happened.
    rt.update(move |s, tx| {
        let content = ClipboardContent::new("").with_image(image());
        assert!(send::paste(s, pane, ROOM, None, &content, tx));
        assert!(s.windows.first().panes.room_posts.paste.is_some());
        send::post_composed(s, pane, "room-send", tx);
        send::edit(s, ROOM, |edit| edit.insert(" here"));
        *s.windows.first_mut().page_toast = None;
    });
    wait_for(&mut rt, |rt| rt.state.windows.first().page_toast.is_some());
    assert_eq!(draft(&rt, ROOM), "Look here");
    assert!(sent(&rt).is_empty());
    enter(&mut rt);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn a_failed_room_screenshot_leaves_the_selection_and_original_file_intact() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let cache = Cache::new(&mut rt);
    let file = cache.0.join("not a folder");
    fs::write(&file, "unchanged").unwrap();
    write(&mut rt, pane, "See here");
    let target = file.clone();
    rt.update(move |s, _| {
        s.windows.first_mut().panes.room_posts.paste_cache = Some(target);
        send::edit(s, ROOM, |edit| edit.set_selection(4, 8));
    });
    settle(&mut rt, 2);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    wait_for(&mut rt, |rt| rt.state.windows.first().page_toast.is_some());
    assert!(rt.state.windows.first().page_toast.is_some());
    assert_eq!(fs::read_to_string(file).unwrap(), "unchanged");
    assert_eq!(draft(&rt, ROOM), "See here");
    let edit = send::shown(&rt.state, ROOM).unwrap();
    assert_eq!((edit.anchor, edit.focus), (4, 8));
    assert!(sent(&rt).is_empty());
}
