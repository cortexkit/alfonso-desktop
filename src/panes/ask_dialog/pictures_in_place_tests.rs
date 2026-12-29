//! An ask opens with its pictures in place: from the store when they were
//! seen, saved or read ahead, and in a frame that keeps its size when they
//! come late.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::pin;
use std::task::{Context, Poll};
use std::time::Duration;

use alfonso_core::model::{Attached, Attachment};
use alfonso_core::wire::Op;
use alfonso_core::wire::artifacts::{Address, ReadContent, read_content_with};
use alfonso_core::wire::asks::Pending;
use rune::Runtime;

use super::super::{AskLayout, scenes};
use super::tests::{PHOTO, Reads, bytes, entry, failed, opened, paint, photo_rect, pointer};
use super::*;
use crate::dialog::one_holder::By;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::stored_pictures::StoredPictures;

fn stored(s: &mut App) -> &mut StoredPictures {
    &mut Shown::quiet(&mut s.chat_files).by_artifact
}

/// An ask that waits on the person, not opened.
fn waiting(s: &mut App, id: &str, at: i64, photos: Vec<Photo>) -> Ask {
    let mut ask = scenes::long_ask(s, 0);
    ask.id = id.into();
    ask.context = None;
    ask.why = None;
    ask.scope = None;
    ask.at = at;
    ask.thread = vec![
        entry("user", "The picture I took.", photos, at),
        entry("agent", "This stands below the picture.", vec![], at),
    ];
    ask
}

/// A window whose reads `reads` answers, set up by `before` ahead of the
/// frames that follow.
fn window(before: impl FnOnce(&mut App) + 'static) -> (Runtime<App>, Reads) {
    let reads = Reads::default();
    let mut rt = window_of((1400., 1000.));
    let wire = reads.clone();
    rt.update(move |s, _| {
        s.panes.ask_dialog.layout = AskLayout::default().with_width(980.);
        wire.install(s);
        before(s);
    });
    (rt, reads)
}

fn file_ask(s: &mut App, id: &str, photos: Vec<Photo>) {
    let now = s.model.now;
    let ask = waiting(s, id, now, photos);
    s.model.asks.push(ask);
}

fn open(rt: &mut Runtime<App>, id: &'static str) {
    rt.update(move |s, _| {
        let here = s.windows.first_id();
        assert!(super::super::open(s, By::Itself(here), id));
    });
}

fn close(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(rt, 4);
}

/// Where everything in the dialog stands, apart from the pictures
/// themselves, which only appear inside their frames. The page behind it is
/// left out: the ask's card there loses its mark for a new reply as the ask
/// opens.
fn places(rt: &Runtime<App>) -> BTreeMap<String, [i32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|element| {
            let path = &element.path;
            !element.exiting && !path.contains("/view/") && !path.contains("-picture")
        })
        .map(|element| {
            let place = element.rect.map(|side| (side * 100.).round() as i32);
            (element.path, place)
        })
        .collect()
}

/// What changed place, came or went between two frames.
fn moved(before: &BTreeMap<String, [i32; 4]>, after: &BTreeMap<String, [i32; 4]>) -> Vec<String> {
    let paths = before.keys().chain(after.keys());
    let mut moved: Vec<_> = paths
        .filter(|path| before.get(*path) != after.get(*path))
        .map(|path| format!("{path}: {:?} -> {:?}", before.get(path), after.get(path)))
        .collect();
    moved.sort();
    moved.dedup();
    moved
}

fn shows_picture(rt: &Runtime<App>) -> bool {
    rect_of(rt, &format!("{PHOTO}-picture")).is_some()
}

/// Opens ask `id` and checks that its first frame has the picture in a
/// frame of its final size, and that nothing moves after it.
fn opens_in_place(rt: &mut Runtime<App>, id: &'static str, size: (f32, f32)) {
    open(rt, id);
    rt.frame(0.);
    assert!(shows_picture(rt), "the first frame has no picture");
    assert_eq!(photo_rect(rt, PHOTO)[2..], [size.0, size.1]);
    let first = places(rt);
    assert!(
        first.keys().any(|path| path.contains(PHOTO)),
        "the dialog is among what is compared"
    );
    settle(rt, 30);
    let moved = moved(&first, &places(rt));
    assert!(moved.is_empty(), "moved after the first frame: {moved:#?}");
}

/// Draws frames until `done`, for at most ten seconds.
fn until(rt: &mut Runtime<App>, what: &str, mut done: impl FnMut(&Runtime<App>) -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done(rt) {
        assert!(Instant::now() < until, "waited in vain for {what}");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Whether the store has the picture `id` ready to draw.
fn ready(rt: &Runtime<App>, id: &str) -> bool {
    let store = store::store(&rt.state);
    store.at_rest()
        && matches!(store.get(id), Some(InStore::Picture { image, .. }) if image.is_ready())
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("alfonso-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Self(root)
    }

    fn pictures(&self) -> PathBuf {
        self.0.join("Alfonso").join("pictures")
    }

    fn saved(&self) -> usize {
        std::fs::read_dir(self.pictures()).map_or(0, |files| {
            files
                .flatten()
                .filter(|file| file.path().extension().is_some_and(|end| end == "picture"))
                .count()
        })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The portrait sample, whose frame differs from the one of an unknown size.
fn portrait() -> (Staged, (f32, f32)) {
    let file = scenes::preview_image(1);
    let size = rules::frame_size(file.pixels());
    assert_ne!(size, rules::LARGEST_FRAME);
    (file, size)
}

#[test]
fn an_ask_opened_again_has_its_picture_in_the_first_frame() {
    let (file, size) = portrait();
    let (mut rt, reads) = window(|s| file_ask(s, "again", vec![pointer("seen", None)]));
    open(&mut rt, "again");
    settle(&mut rt, 5);
    reads.reply("seen", bytes(&file));
    paint(&mut rt, PHOTO);
    close(&mut rt);
    opens_in_place(&mut rt, "again", size);
    assert_eq!(reads.addresses().len(), 1, "the picture was read again");
}

#[test]
fn after_a_restart_an_ask_opens_with_the_saved_picture() {
    let folder = Folder::new("restart");
    let (file, size) = portrait();
    let saved = folder.pictures();
    let (mut rt, reads) = window(move |s| {
        stored(s).stand_in.folder = Some(saved);
        file_ask(s, "again", vec![pointer("seen", None)]);
    });
    open(&mut rt, "again");
    until(&mut rt, "the read", |_| !reads.addresses().is_empty());
    reads.reply("seen", bytes(&file));
    paint(&mut rt, PHOTO);
    until(&mut rt, "the saved copy", |_| folder.saved() == 1);
    drop(rt);

    let saved = folder.pictures();
    let (mut rt, reads) = window(move |s| {
        stored(s).stand_in.folder = Some(saved);
        stored(s).stand_in.reads_ahead = true;
        file_ask(s, "again", vec![pointer("seen", None)]);
    });
    until(&mut rt, "the picture from the folder", |rt| {
        ready(rt, "seen")
    });
    opens_in_place(&mut rt, "again", size);
    assert!(reads.addresses().is_empty(), "a saved picture was read");

    // Without the time to read ahead the picture follows, in a frame that
    // already has its size.
    let saved = folder.pictures();
    let (mut rt, reads) = window(move |s| {
        stored(s).stand_in.folder = Some(saved);
        file_ask(s, "again", vec![pointer("seen", None)]);
    });
    until(&mut rt, "the saved sizes", |rt| {
        store::store(&rt.state).size("seen").is_some()
    });
    open(&mut rt, "again");
    settle(&mut rt, 1);
    assert_eq!(photo_rect(&rt, PHOTO)[2..], [size.0, size.1]);
    let first = places(&rt);
    paint(&mut rt, PHOTO);
    assert_eq!(moved(&first, &places(&rt)), Vec::<String>::new());
    assert!(reads.addresses().is_empty(), "a saved picture was read");
}

#[test]
fn a_damaged_saved_picture_is_read_again() {
    let folder = Folder::new("damaged");
    let (file, _) = portrait();
    let small = alfonso_core::wire::picture_cache::Small {
        png: scenes::preview_image(0).bytes,
        size: (92, 144),
    };
    alfonso_core::wire::picture_cache::Folder::new(folder.pictures())
        .write("seen", &small)
        .unwrap();
    let saved = std::fs::read_dir(folder.pictures()).unwrap().next();
    let path = saved.unwrap().unwrap().path();
    let whole = std::fs::read(&path).unwrap();
    std::fs::write(&path, &whole[..whole.len() - 9]).unwrap();

    let pictures = folder.pictures();
    let (mut rt, reads) = window(move |s| {
        stored(s).stand_in.folder = Some(pictures);
        file_ask(s, "again", vec![pointer("seen", None)]);
    });
    open(&mut rt, "again");
    until(&mut rt, "the read", |_| !reads.addresses().is_empty());
    let first = places(&rt);
    reads.reply("seen", bytes(&file));
    paint(&mut rt, PHOTO);
    assert_eq!(moved(&first, &places(&rt)), Vec::<String>::new());
    until(&mut rt, "a whole copy in its place", |_| {
        std::fs::metadata(&path).is_ok_and(|saved| saved.len() > whole.len() as u64 / 4)
            && folder.saved() == 1
    });
}

#[test]
fn an_ask_read_ahead_opens_with_its_picture() {
    let (file, size) = portrait();
    let (mut rt, reads) = window(|s| {
        stored(s).stand_in.reads_ahead = true;
        file_ask(s, "new", vec![pointer("ahead", None)]);
    });
    settle(&mut rt, 2);
    assert_eq!(reads.addresses(), [Address::Artifact("ahead".into())]);
    reads.reply("ahead", bytes(&file));
    until(&mut rt, "the picture read ahead", |rt| ready(rt, "ahead"));
    opens_in_place(&mut rt, "new", size);
    assert_eq!(reads.addresses().len(), 1);
}

#[test]
fn a_picture_that_comes_late_moves_nothing() {
    for photo in [
        pointer("late", None),
        // The service may name the size one day; it is then the frame's.
        Photo {
            width: Some(92),
            height: Some(144),
            ..pointer("late", Some("image/jpeg"))
        },
    ] {
        let (file, size) = portrait();
        let frame = match photo.pixels() {
            Some(_) => size,
            None => rules::LARGEST_FRAME,
        };
        for comes in [true, false] {
            let photo = photo.clone();
            let (mut rt, reads) = window(move |s| file_ask(s, "late", vec![photo]));
            open(&mut rt, "late");
            settle(&mut rt, 8);
            assert_eq!(photo_rect(&rt, PHOTO)[2..], [frame.0, frame.1]);
            let before = places(&rt);
            if comes {
                reads.reply("late", bytes(&file));
                paint(&mut rt, PHOTO);
            } else {
                reads.reply("late", failed());
            }
            settle(&mut rt, 5);
            let mut after = places(&rt);
            if !comes {
                // The chip that says which file failed stands in its frame.
                let chip = format!("{PHOTO}/");
                after.retain(|path, _| before.contains_key(path) || !path.contains(&chip));
            }
            assert_eq!(
                moved(&before, &after),
                Vec::<String>::new(),
                "came: {comes}"
            );
        }
    }
}

#[test]
fn a_run_that_may_only_look_reads_nothing_ahead_and_leaves_the_folder_alone() {
    let folder = Folder::new("looks");
    let pictures = folder.pictures();
    let (mut rt, reads) = window(move |s| {
        s.windows.first_mut().gate.look_only();
        stored(s).stand_in.folder = Some(pictures);
        stored(s).stand_in.reads_ahead = true;
        file_ask(s, "looks", vec![pointer("unread", None)]);
    });
    settle(&mut rt, 10);
    assert!(reads.addresses().is_empty());
    // What it shows it still reads, and saves nothing of it.
    open(&mut rt, "looks");
    settle(&mut rt, 5);
    reads.reply("unread", bytes(&scenes::preview_image(0)));
    paint(&mut rt, PHOTO);
    settle(&mut rt, 10);
    assert!(!folder.0.exists());
}

fn ids(reads: &Reads) -> Vec<String> {
    let addresses = reads.addresses();
    addresses.iter().map(|at| at.artifact_id().into()).collect()
}

#[test]
fn asks_are_read_ahead_newest_first_and_no_longer_once_answered() {
    let file = scenes::preview_image(0);
    let (mut rt, reads) = window(|s| {
        stored(s).stand_in.reads_ahead = true;
        let now = s.model.now;
        for (id, at, photo) in [
            ("old", now - 4000, "old-1"),
            ("older", now - 5000, "older-1"),
            ("new", now - 1000, "new-1"),
            ("newer", now - 500, "newer-1"),
        ] {
            let ask = waiting(s, id, at, vec![pointer(photo, None)]);
            s.model.asks.push(ask);
        }
    });
    settle(&mut rt, 5);
    assert_eq!(ids(&reads), ["newer-1", "new-1"], "two at a time");
    reads.reply("newer-1", bytes(&file));
    until(&mut rt, "the next read", |_| reads.addresses().len() == 3);
    assert_eq!(ids(&reads)[2], "old-1");
    // The oldest is answered before its turn comes.
    rt.update(|s, _| s.model.asks.retain(|ask| ask.id != "older"));
    reads.reply("new-1", bytes(&file));
    reads.reply("old-1", bytes(&file));
    until(&mut rt, "the pictures read ahead", |rt| {
        ["newer-1", "new-1", "old-1"].iter().all(|id| ready(rt, id))
    });
    settle(&mut rt, 10);
    assert_eq!(reads.addresses().len(), 3, "an answered ask was read ahead");
}

#[test]
fn nothing_is_read_ahead_while_a_picture_in_sight_waits() {
    let file = scenes::preview_image(0);
    let (mut rt, reads) = window(|s| {
        file_ask(s, "open", vec![pointer("in-sight", None)]);
        file_ask(s, "other", vec![pointer("ahead", None)]);
    });
    open(&mut rt, "open");
    settle(&mut rt, 5);
    assert_eq!(ids(&reads), ["in-sight"]);
    rt.update(|s, _| stored(s).stand_in.reads_ahead = true);
    settle(&mut rt, 10);
    assert_eq!(
        ids(&reads),
        ["in-sight"],
        "read ahead of a picture in sight"
    );
    reads.reply("in-sight", bytes(&file));
    until(&mut rt, "the read ahead", |_| reads.addresses().len() == 2);
    assert_eq!(ids(&reads), ["in-sight", "ahead"]);
}

/// Lists the model's asks as a paired computer's, reached over `carrier`.
fn list_there(s: &mut App, carrier: &str) {
    let rows = s.model.asks.iter().map(|ask| Pending {
        ask: ask.clone(),
        hire_decision: None,
        asker_session: None,
        asker_agent: Some(ask.agent.clone()),
        head_agent: None,
        settled: false,
        deliver: None,
        revision: 1,
        reply_deliver: Vec::new(),
        revision_deliver: None,
        review_notice: None,
    });
    let rows = rows.collect();
    s.data.asks.apply_there(
        "studio",
        alfonso_core::wire::snapshot::Update::All { rows, at: None },
    );
    let inventory = serde_json::json!({
        "self": {"account_name": "Desk"},
        "devices": [{
            "fingerprint": "studio", "name": "Studio", "device_class": "computer",
            "tunnel": "established", "carrier": carrier
        }]
    });
    let bytes = serde_json::to_vec(&inventory).unwrap();
    let (inventory, _) = alfonso_core::wire::computers::inventory(&bytes).unwrap();
    s.data.computers.inventory = Some(inventory);
}

#[test]
fn nothing_is_read_ahead_from_a_computer_on_a_slow_connection() {
    let (mut rt, reads) = window(|s| {
        s.model.asks.clear();
        file_ask(s, "there", vec![pointer("far", None)]);
        list_there(s, "relay");
        stored(s).stand_in.reads_ahead = true;
    });
    settle(&mut rt, 10);
    assert!(reads.addresses().is_empty());
    rt.update(|s, _| list_there(s, "direct"));
    settle(&mut rt, 5);
    assert_eq!(ids(&reads), ["far"]);
}

/// `file` as a read of the sealed artifact at `address` gives it, its bytes
/// checked against the artifact's digest.
fn checked(address: &Address, file: &Staged) -> ReadContent {
    use sha2::Digest as _;
    let read = read_content_with(address, |op, _| {
        let reply = match op {
            Op::CoreArtifactStat => serde_json::to_vec(&serde_json::json!({"result": {
                "artifactId": address.artifact_id(),
                "mime": file.mime,
                "size": file.bytes.len(),
                "sealed": true,
                "sha256": format!("{:x}", sha2::Sha256::digest(&file.bytes)),
            }}))
            .unwrap(),
            _ => file.bytes.to_vec(),
        };
        std::future::ready(Ok(reply))
    });
    match pin!(read).poll(&mut Context::from_waker(std::task::Waker::noop())) {
        Poll::Ready(read) => read.unwrap(),
        Poll::Pending => unreachable!("every reply is ready"),
    }
}

#[test]
fn an_attachment_read_ahead_opens_without_a_read() {
    let file = scenes::preview_image(0);
    let (mut rt, reads) = window(|s| {
        stored(s).stand_in.reads_ahead = true;
        let now = s.model.now;
        let mut ask = waiting(s, "attached", now, vec![]);
        ask.attachments = vec![Attachment {
            index: 2,
            title: "Plan.png".into(),
            what: Attached::File {
                artifact: "plan".into(),
                mime: Some("image/png".into()),
                bytes: None,
                source_path: None,
                attached_at_ms: None,
                earlier: Vec::new(),
            },
        }];
        s.model.asks.push(ask);
    });
    settle(&mut rt, 3);
    let address = Address::Attachment {
        ask: "attached".into(),
        index: 2,
        artifact: "plan".into(),
    };
    assert_eq!(reads.addresses(), std::slice::from_ref(&address));
    reads.answer(&address, checked(&address, &file));
    until(&mut rt, "the whole file", |rt| {
        rt.state.data.artifacts.content.get("plan").is_some()
    });
    rt.update(|s, tx| {
        let document = Document::Attachment {
            ask: "attached".into(),
            index: 2,
            artifact: "plan".into(),
            title: "Plan.png".into(),
            mime: Some("image/png".into()),
            source_path: None,
        };
        super::super::super::document::open(s, document, Some(tx));
    });
    until(&mut rt, "the picture in the reader", |rt| {
        rect_of(rt, "reader-picture").is_some_and(|at| at[2] > 0.)
    });
    assert!(rt.state.documents.reads.is_empty(), "the reader read it");
}

#[test]
fn a_picture_on_screen_is_never_let_go() {
    let file = scenes::preview_image(0);
    let (mut rt, reads) = window(|s| {
        file_ask(s, "shown", vec![pointer("on-screen", None)]);
        file_ask(s, "other", vec![pointer("elsewhere", None)]);
    });
    for (ask, photo) in [("other", "elsewhere"), ("shown", "on-screen")] {
        open(&mut rt, ask);
        settle(&mut rt, 5);
        reads.reply(photo, bytes(&file));
        paint(&mut rt, PHOTO);
        if ask == "other" {
            close(&mut rt);
        }
    }
    let held = |rt: &Runtime<App>| {
        let mut held: Vec<_> = store::store(&rt.state).pictures().into_iter().collect();
        held.sort();
        held
    };
    assert_eq!(held(&rt), ["elsewhere", "on-screen"]);
    rt.update(|s, _| stored(s).stand_in.budget = Some(1));
    settle(&mut rt, 5);
    assert_eq!(held(&rt), ["on-screen"]);
    assert!(shows_picture(&rt));
    assert_eq!(reads.addresses().len(), 2);
    // Off the screen it goes too, and only its size stays.
    close(&mut rt);
    settle(&mut rt, 5);
    assert!(held(&rt).is_empty());
    assert_eq!(store::store(&rt.state).size("on-screen"), file.pixels());
}

/// How long after opening an ask its picture is drawn, with a service that
/// answers each read after 300 ms.
#[test]
fn the_time_from_opening_an_ask_to_its_picture() {
    const ANSWERS_AFTER: Duration = Duration::from_millis(300);
    let time = |rt: &mut Runtime<App>, id: &'static str| {
        let opened = Instant::now();
        open(rt, id);
        until(rt, "the picture", shows_picture);
        opened.elapsed()
    };
    let service = |s: &mut App| {
        let answer = bytes(&scenes::preview_image(1));
        stored(s).stand_in.reads = Some(Box::new(move |_| {
            let (send, receive) = mpsc::channel();
            let answer = answer.clone();
            std::thread::spawn(move || {
                std::thread::sleep(ANSWERS_AFTER);
                let _ = send.send(crate::source::reader_reads::ReadReply {
                    value: Ok(answer.into()),
                    span: None,
                });
            });
            receive
        }));
    };
    let folder = Folder::new("time");
    let pictures = folder.pictures();
    let (mut rt, _) = window(move |s| {
        service(s);
        stored(s).stand_in.folder = Some(pictures);
        file_ask(s, "timed", vec![pointer("timed", None)]);
    });
    let never_seen = time(&mut rt, "timed");
    close(&mut rt);
    let seen = time(&mut rt, "timed");
    until(&mut rt, "the saved copy", |_| folder.saved() == 1);
    drop(rt);
    let ahead = |pictures: Option<PathBuf>| {
        let (mut rt, _) = window(move |s| {
            service(s);
            stored(s).stand_in.folder = pictures;
            stored(s).stand_in.reads_ahead = true;
            file_ask(s, "timed", vec![pointer("timed", None)]);
        });
        until(&mut rt, "the picture read ahead", |rt| ready(rt, "timed"));
        time(&mut rt, "timed")
    };
    let restarted = ahead(Some(folder.pictures()));
    let read_ahead = ahead(None);
    eprintln!(
        "from opening to the picture: never seen {never_seen:?}, seen before {seen:?}, \
         after a restart {restarted:?}, read ahead {read_ahead:?}"
    );
    assert!(never_seen >= ANSWERS_AFTER);
    for at_once in [seen, restarted, read_ahead] {
        assert!(at_once < ANSWERS_AFTER, "{at_once:?} with the picture held");
    }
}

#[test]
fn the_thread_photos_harness_opens_the_ask_it_names() {
    let (mut rt, _) = window(|s| file_ask(s, "named", vec![]));
    open(&mut rt, "named");
    settle(&mut rt, 2);
    assert_eq!(opened(&rt).id, "named");
}
