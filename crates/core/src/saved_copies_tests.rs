use super::*;

const LINK: &str = "https://github.com/cortexkit/aft/releases/tag/v0.1.1";
const DAY: i64 = 24 * 60 * 60 * 1000;

/// A file is readable when it starts with the word its reader knows.
fn reads_old(bytes: &[u8]) -> bool {
    bytes.starts_with(b"old")
}

fn reads_both(bytes: &[u8]) -> bool {
    bytes.starts_with(b"old") || bytes.starts_with(b"new")
}

/// The app's files as version 0.1.0 reads them, and as 0.1.1 does.
const OLD: &[SavedFile] = &[
    SavedFile {
        name: "views.json",
        reads: reads_old,
    },
    SavedFile {
        name: "drafts.json",
        reads: reads_old,
    },
];
const NEW: &[SavedFile] = &[
    SavedFile {
        name: "views.json",
        reads: reads_both,
    },
    SavedFile {
        name: "drafts.json",
        reads: reads_both,
    },
];

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("alfonso-copies-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.0.join(name)).ok()
    }

    /// Everything under the folder, by its path there, in order.
    fn listing(&self) -> Vec<String> {
        fn walk(root: &Path, at: &Path, into: &mut Vec<String>) {
            for entry in fs::read_dir(at).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                into.push(name.replace('\\', "/"));
                if is_folder(&path) {
                    walk(root, &path, into);
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.0, &self.0, &mut found);
        found.sort();
        found
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_a_newer_released_version_is_newer() {
    assert!(newer("0.1.1", "0.1.0"));
    assert!(newer("0.10.0", "0.9.9"));
    assert!(newer("1.0.0", "0.99.99"));
    for (version, than) in [
        ("0.1.0", "0.1.0"),
        ("0.1.0", "0.1.1"),
        ("0.1.1-dev", "0.1.0"),
        ("0.1.1", "../0.1.0"),
        ("0.1.1", "0.1"),
        ("0.1.1", "0.1.0.a"),
        ("0.1.1", "0.+1.0"),
        ("", ""),
    ] {
        assert!(!newer(version, than), "{version:?} {than:?}");
    }
}

#[test]
fn the_very_first_start_and_the_same_version_say_nothing_and_copy_nothing() {
    let folder = Folder::new("first");
    folder.put("views.json", "old pages");
    let first = start(&folder.0, "0.1.0", 1_000, OLD);
    assert_eq!(first.news(1_000), None);
    assert_eq!(folder.listing(), ["version.json", "views.json"]);

    let written = folder.text(VERSION_FILE).unwrap();
    let again = start(&folder.0, "0.1.0", 1_000 + DAY, OLD);
    assert_eq!(again, first, "the first start's time stays");
    assert_eq!(again.news(1_000 + DAY), None);
    assert_eq!(folder.text(VERSION_FILE).unwrap(), written);
    assert_eq!(folder.listing(), ["version.json", "views.json"]);
}

#[test]
fn a_newer_version_keeps_one_copy_of_the_files_as_the_old_one_left_them() {
    let folder = Folder::new("update");
    start(&folder.0, "0.1.0", 0, OLD);
    folder.put("views.json", "old pages");
    folder.put("drafts.json", "old drafts");
    folder.put("fed.db", "pairings");
    let record = start(&folder.0, "0.1.1", 5_000, NEW);
    assert_eq!(
        folder.listing(),
        [
            "before",
            "before/0.1.0",
            "before/0.1.0/drafts.json",
            "before/0.1.0/views.json",
            "drafts.json",
            "fed.db",
            "version.json",
            "views.json",
        ],
        "the pairing store is never copied"
    );
    assert_eq!(folder.text("before/0.1.0/views.json").unwrap(), "old pages");
    assert_eq!(folder.text("views.json").unwrap(), "old pages");
    assert_eq!(record.first_ran_at_ms, 5_000);

    folder.put("views.json", "new pages");
    start(&folder.0, "0.1.1", 6_000, NEW);
    assert_eq!(
        folder.text("before/0.1.0/views.json").unwrap(),
        "old pages",
        "a later start of the same version leaves the copy alone"
    );
    start(&folder.0, "0.2.0", 7_000, NEW);
    assert_eq!(folder.text("before/0.1.1/views.json").unwrap(), "new pages");
    assert!(folder.text("before/0.1.0/views.json").is_none(), "one copy");
}

#[cfg(unix)]
#[test]
fn copies_are_the_persons_alone_and_no_link_is_followed_out() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let folder = Folder::new("links");
    let outside = Folder::new("outside");
    outside.put("drafts.json", "old secret");
    start(&folder.0, "0.1.0", 0, OLD);
    folder.put("views.json", "old pages");
    symlink(outside.0.join("drafts.json"), folder.0.join("drafts.json")).unwrap();
    start(&folder.0, "0.1.1", 1, NEW);
    let mode = |name: &str| {
        fs::symlink_metadata(folder.0.join(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!(mode("before"), 0o700);
    assert_eq!(mode("before/0.1.0"), 0o700);
    assert_eq!(mode("before/0.1.0/views.json"), 0o600);
    assert_eq!(mode("version.json"), 0o600);
    assert!(folder.text("before/0.1.0/drafts.json").is_none());

    // A copies folder that leads elsewhere is neither written nor read.
    fs::remove_dir_all(folder.0.join(COPIES)).unwrap();
    symlink(&outside.0, folder.0.join(COPIES)).unwrap();
    start(&folder.0, "0.1.2", 2, NEW);
    assert_eq!(outside.listing(), ["drafts.json"]);
    fs::create_dir(outside.0.join("0.1.2")).unwrap();
    outside.put("0.1.2/views.json", "old from elsewhere");
    folder.put("views.json", "later pages");
    start(&folder.0, "0.1.2", 3, NEW);
    assert_eq!(folder.text("views.json"), None);
    assert_eq!(folder.text("views.unreadable.json").unwrap(), "later pages");
}

#[test]
fn going_back_replaces_only_what_the_older_version_cannot_read() {
    let folder = Folder::new("back");
    start(&folder.0, "0.1.0", 0, OLD);
    folder.put("views.json", "old pages");
    folder.put("drafts.json", "old drafts");
    start(&folder.0, "0.1.1", 1, NEW);
    folder.put("views.json", "new pages");
    folder.put("drafts.json", "old drafts and one more");

    let back = start(&folder.0, "0.1.0", 2, OLD);
    assert_eq!(folder.text("views.json").unwrap(), "old pages");
    assert_eq!(
        folder.text("views.unreadable.json").unwrap(),
        "new pages",
        "kept beside it"
    );
    assert_eq!(
        folder.text("drafts.json").unwrap(),
        "old drafts and one more",
        "what was written since the update stays"
    );
    assert_eq!(back.news(2), None, "going back is no news");
    assert!(folder.text("before/0.1.1/views.json").is_none());
    assert_eq!(folder.text("before/0.1.0/views.json").unwrap(), "old pages");

    // The newer version once more: the copy is of the files as they are now.
    folder.put("views.json", "old pages, changed");
    start(&folder.0, "0.1.1", 3, NEW);
    assert_eq!(
        folder.text("before/0.1.0/views.json").unwrap(),
        "old pages, changed"
    );
}

#[test]
fn an_unreadable_file_without_an_own_copy_is_only_set_aside() {
    let folder = Folder::new("aside");
    start(&folder.0, "0.1.0", 0, OLD);
    folder.put("views.json", "{half");
    start(&folder.0, "0.1.0", 1, OLD);
    assert_eq!(folder.text("views.json"), None);
    assert_eq!(folder.text("views.unreadable.json").unwrap(), "{half");
    // A copy that is itself unreadable is no help either.
    fs::create_dir_all(folder.0.join("before/0.1.0")).unwrap();
    folder.put("before/0.1.0/drafts.json", "also half");
    folder.put("drafts.json", "{half");
    start(&folder.0, "0.1.0", 2, OLD);
    assert_eq!(folder.text("drafts.json"), None);
}

#[test]
fn a_copy_cut_off_at_any_step_leaves_the_old_copy_or_the_new_one() {
    // Stopped while the new copy was being made.
    let folder = Folder::new("cut-making");
    start(&folder.0, "0.1.0", 0, OLD);
    folder.put("views.json", "old pages");
    fs::create_dir_all(folder.0.join("before/.new")).unwrap();
    folder.put("before/.new/views.json", "old pa");
    fs::create_dir_all(folder.0.join("before/0.0.9")).unwrap();
    folder.put("before/0.0.9/views.json", "older pages");
    start(&folder.0, "0.1.0", 1, OLD);
    assert_eq!(
        folder.text("before/0.0.9/views.json").unwrap(),
        "older pages"
    );
    assert!(!folder.0.join("before/.new").exists());

    // Stopped between setting the replaced copy aside and naming the new
    // one, and then after naming it.
    for named in [false, true] {
        let folder = Folder::new(&format!("cut-named-{named}"));
        start(&folder.0, "0.1.0", 0, OLD);
        fs::create_dir_all(folder.0.join("before/.old-0.1.0")).unwrap();
        folder.put("before/.old-0.1.0/views.json", "old pages");
        if named {
            fs::create_dir_all(folder.0.join("before/0.1.0")).unwrap();
            folder.put("before/0.1.0/views.json", "old pages, changed");
        }
        start(&folder.0, "0.1.0", 1, OLD);
        assert_eq!(
            folder.text("before/0.1.0/views.json").unwrap(),
            if named {
                "old pages, changed"
            } else {
                "old pages"
            }
        );
        assert!(!folder.0.join("before/.old-0.1.0").exists());
    }

    // Stopped before `version.json` was written: the next start copies again.
    let folder = Folder::new("cut-record");
    start(&folder.0, "0.1.0", 0, OLD);
    folder.put("views.json", "old pages");
    copy(&folder.0, "0.1.0", NEW).unwrap();
    let record = start(&folder.0, "0.1.1", 9, NEW);
    assert_eq!(folder.text("before/0.1.0/views.json").unwrap(), "old pages");
    assert!(record.news(9).is_some());
}

#[test]
fn the_news_lasts_a_day_and_ends_when_it_is_closed() {
    let folder = Folder::new("news");
    let link = Notes::from_url(LINK).unwrap();
    let mut old = start(&folder.0, "0.1.0", 0, OLD);
    assert!(old.keep_notes(Some(("0.1.1", &link)), None));
    assert!(!old.keep_notes(Some(("0.1.1", &link)), None), "no change");
    assert!(
        !old.keep_notes(None, Some("0.1.1")),
        "a waiting version keeps its link once no report lists it"
    );
    old.write(&folder.0).unwrap();

    let mut new = start(&folder.0, "0.1.1", 1_000, NEW);
    let news = News {
        version: "0.1.1".into(),
        notes: Some(link),
    };
    assert_eq!(new.news(1_000), Some(news.clone()));
    assert_eq!(new.news(1_000 + DAY - 1), Some(news.clone()));
    assert_eq!(new.news(1_000 + DAY), None);
    assert_eq!(
        start(&folder.0, "0.1.1", 2_000, NEW).news(2_000),
        Some(news),
        "quitting doesn't close it"
    );
    assert!(
        !new.keep_notes(None, None),
        "the running version's link stays"
    );
    new.close_news();
    new.write(&folder.0).unwrap();
    assert_eq!(start(&folder.0, "0.1.1", 3_000, NEW).news(3_000), None);
}

#[test]
fn an_update_nobody_took_loses_its_link_and_a_bad_link_is_never_offered() {
    let link = Notes::from_url(LINK).unwrap();
    let mut record = Record::new("0.1.0", 0, true);
    record.keep_notes(Some(("0.1.1", &link)), None);
    assert!(record.keep_notes(None, None));
    assert!(record.notes.is_empty());

    let edited: Record = serde_json::from_str(
        r#"{"version": "0.1.1", "first_ran_at_ms": 5, "seen": false, "a_later_member": 1,
            "notes": [{"version": "0.1.1", "url": "https://example.org/"}]}"#,
    )
    .unwrap();
    assert_eq!(
        edited.news(5),
        Some(News {
            version: "0.1.1".into(),
            notes: None
        })
    );
    let bare: Record =
        serde_json::from_str(r#"{"version": "0.1.1", "first_ran_at_ms": 5}"#).unwrap();
    assert_eq!(bare.news(5), None);
}

/// A file the person picked is replaced whole or not at all. A second name for
/// the earlier one still reads as it did, which it wouldn't had the write
/// emptied it first.
#[test]
fn a_picked_file_is_replaced_whole_and_leaves_no_half() {
    let dir = std::env::temp_dir().join(format!("alfonso-picked-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let names = || {
        let mut names: Vec<_> = (fs::read_dir(&dir).unwrap())
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let (file, before) = (dir.join("key.ckrec"), dir.join("before.ckrec"));
    write_picked(&file, b"first").unwrap();
    fs::hard_link(&file, &before).unwrap();
    write_picked(&file, b"second").unwrap();
    assert_eq!(fs::read(&before).unwrap(), b"first", "it was emptied");
    assert_eq!(fs::read(&file).unwrap(), b"second");
    assert_eq!(names(), ["before.ckrec", "key.ckrec"]);

    // A folder of that name can't be replaced by a file.
    let taken = dir.join("taken");
    fs::create_dir(&taken).unwrap();
    assert!(write_picked(&taken, b"third").is_err());
    assert_eq!(names(), ["before.ckrec", "key.ckrec", "taken"]);
    let gone = dir.join("gone");
    assert!(write_picked(&gone.join("key.ckrec"), b"third").is_err());
    assert!(!gone.exists(), "it made a folder nobody picked");
    fs::remove_dir_all(&dir).unwrap();
}

/// The next copy reads the note, also where it is another version, and no copy
/// after it does. One opened much later was opened by the person.
#[test]
fn what_a_copy_noted_of_its_windows_counts_for_the_next_start_and_for_a_short_time() {
    const CLOSED: i64 = 50_000;
    for version in ["0.1.0", "0.1.1", "0.0.9"] {
        let folder = Folder::new(&format!("windows-left-{version}"));
        let mut record = start(&folder.0, "0.1.0", 0, OLD);
        assert_eq!(record.windows_left(CLOSED), None);
        record.leaves(CLOSED, false, vec![1]);
        record.write(&folder.0).unwrap();

        let mut next = start(&folder.0, version, CLOSED + 4_000, OLD);
        let left = next.windows_left(CLOSED + 4_000).expect("the note");
        assert_eq!((left.active, &*left.minimized), (false, &[1][..]));
        assert!(next.windows_left(CLOSED + 90_000).is_some());
        for later in [CLOSED + 90_001, CLOSED + DAY, CLOSED - 1] {
            assert_eq!(next.windows_left(later), None, "{later}");
        }
        assert!(next.forget_windows_left() && !next.forget_windows_left());
        next.write(&folder.0).unwrap();
        let after = start(&folder.0, version, CLOSED + 5_000, OLD);
        assert_eq!(after.windows_left(CLOSED + 5_000), None, "{version}");
        assert!(!folder.text(VERSION_FILE).unwrap().contains("windows_left"));
    }
}
