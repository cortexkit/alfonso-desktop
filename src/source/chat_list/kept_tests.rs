use super::*;
use alfonso_chat::list::shared::{Answer, Entry, Kind, Stretch};
use alfonso_core::log;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A folder of the test's own, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let name = format!("alfonso-chat-copies-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn folder(&self) -> Folder {
        Folder::new(self.0.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn chat(session: &str) -> Key {
    ("broca".into(), session.into())
}

fn of(fonso: &str) -> Owner {
    Owner {
        fonso: Some(fonso.into()),
        paired: false,
    }
}

/// A day long after the files' own dates.
fn day(days: u32) -> SystemTime {
    SystemTime::UNIX_EPOCH + DAY * (40_000 + days)
}

/// What the list keeps of a chat with one message of these words.
fn copy(words: &str) -> Vec<u8> {
    let mut entry = Entry::new("m1", Kind::Person);
    entry.rev = 1;
    entry.place = "a".into();
    entry.content.insert("text".into(), words.into());
    let mut answer = Answer::default();
    answer.log = "log".into();
    answer.as_of = 1;
    answer.entries.push(entry);
    answer.stretches.push(Stretch::new(None, None));
    let mut held = Held::new();
    held.opened(&answer);
    held.keep(ENTRIES, BYTES)
}

/// The words of the message that the copy of this chat brings back.
fn read(folder: &Folder, chat: &Key, now: SystemTime) -> Option<String> {
    let held = folder.read(chat, now)?;
    let message = held.entry("m1").expect("the message of the copy");
    Some(message.text().unwrap_or_default().to_owned())
}

#[test]
fn a_copy_takes_the_old_ones_place_and_is_only_this_users() {
    let scratch = Scratch::new("replace");
    let folder = scratch.folder();
    let key = chat("../a session, with a name no file may have");
    assert_eq!(read(&folder, &key, day(0)), None);
    for words in ["first", "second"] {
        folder.write(&key, of("sam"), &copy(words), day(0));
        assert_eq!(read(&folder, &key, day(0)).as_deref(), Some(words));
    }
    assert_eq!(read(&folder, &chat("another"), day(0)), None);
    let files: Vec<_> = fs::read_dir(&scratch.0).unwrap().flatten().collect();
    assert_eq!(
        files.len(),
        1,
        "one file for the chat and nothing beside it"
    );
    let name = files[0].file_name().into_string().unwrap();
    assert!(
        name.len() == 64 + ENDING.len() && !name.contains("session"),
        "{name}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&files[0].path()), 0o600);
        assert_eq!(mode(&scratch.0), 0o700);
    }
}

#[test]
fn a_write_that_fails_leaves_the_copy_there_was() {
    let scratch = Scratch::new("fails");
    let folder = scratch.folder();
    let key = chat("a");
    folder.write(&key, of("sam"), &copy("whole"), day(0));
    // A folder with something in it stands where the new file is written.
    let part = folder.file(&key).with_extension("part");
    fs::create_dir_all(part.join("in the way")).unwrap();
    let lines = log::capture(|| folder.write(&key, of("sam"), &copy("half"), day(0)));
    assert!(
        lines.iter().any(|line| line.contains("couldn't write")),
        "{lines:?}"
    );
    assert_eq!(read(&folder, &key, day(0)).as_deref(), Some("whole"));
}

#[test]
fn a_file_that_is_no_copy_of_the_chat_is_removed_with_a_line_in_the_log() {
    let scratch = Scratch::new("broken");
    let folder = scratch.folder();
    let key = chat("a");
    let path = folder.file(&key);
    folder.write(&key, of("sam"), &copy("words"), day(0));
    let good = fs::read(&path).unwrap();
    let another = {
        folder.write(&chat("b"), of("sam"), &copy("words"), day(0));
        fs::read(folder.file(&chat("b"))).unwrap()
    };
    let later_form =
        String::from_utf8(good.clone())
            .unwrap()
            .replacen(r#""form":1"#, r#""form":2"#, 1);
    let head = good.iter().position(|byte| *byte == b'\n').unwrap() + 1;
    for (what, bytes) in [
        ("empty", Vec::new()),
        ("something else", b"\x7fELF".to_vec()),
        ("cut in the middle", good[..good.len() - 3].to_vec()),
        ("only its first line", good[..head].to_vec()),
        ("another chat's", another),
        ("another form", later_form.into_bytes()),
        ("too long", vec![b' '; LONGEST as usize + 1]),
    ] {
        fs::write(&path, bytes).unwrap();
        let mut words = None;
        let lines = log::capture(|| words = read(&folder, &key, day(0)));
        assert_eq!(words, None, "{what}");
        assert!(
            lines.len() == 1 && lines[0].contains("chat copy: removed "),
            "{what}: {lines:?}"
        );
        assert!(!path.exists(), "{what}");
    }
}

#[test]
fn a_start_removes_the_copies_of_gone_fonsos_and_the_long_unused() {
    let scratch = Scratch::new("sweep");
    let folder = scratch.folder();
    let away = Owner {
        fonso: Some("on the laptop".into()),
        paired: true,
    };
    for (session, owner, written) in [
        ("sam's", of("sam"), 20),
        ("a gone Fonso's", of("gone"), 20),
        ("the laptop's", away, 20),
        ("a quick one's", Owner::default(), 20),
        ("a quick one's long ago", Owner::default(), 5),
        ("read again since", of("sam"), 5),
    ] {
        folder.write(&chat(session), owner, &copy(session), day(written));
    }
    assert!(folder.read(&chat("read again since"), day(30)).is_some());
    let other = scratch.0.join("a file of the person's.chat");
    fs::write(&other, "not ours").unwrap();
    let part = folder.file(&chat("x")).with_extension("part");
    fs::write(&part, "left by a run that was ended").unwrap();

    folder.sweep(&HashSet::from(["sam".to_owned()]), day(40));

    let kept = |session: &str| folder.file(&chat(session)).exists();
    assert!(kept("sam's"));
    assert!(!kept("a gone Fonso's"));
    assert!(kept("the laptop's"), "its computer may only be asleep");
    assert!(kept("a quick one's"));
    assert!(!kept("a quick one's long ago"));
    assert!(kept("read again since"));
    assert!(other.exists() && !part.exists());
}

/// An earlier version kept chats here, too: in files that others could read, and in
/// a form that is of no use now.
#[test]
fn a_start_removes_what_an_earlier_version_left_and_shuts_the_folder() {
    let scratch = Scratch::new("earlier");
    let folder = scratch.folder();
    let quick = scratch.0.join("quick");
    fs::create_dir_all(&quick).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&scratch.0, fs::Permissions::from_mode(0o755)).unwrap();
    }
    folder.write(&chat("a"), of("sam"), &copy("words"), day(0));
    let earlier = "2f36cbe2fbda45f047763cd9df169bf7.json";
    let persons = scratch.0.join("notes.json");
    for path in [
        scratch.0.join(earlier),
        quick.join(earlier),
        persons.clone(),
    ] {
        fs::write(path, "{}").unwrap();
    }

    Shelf::open(scratch.0.clone()).wait();

    assert!(!scratch.0.join(earlier).exists() && !quick.exists());
    assert!(persons.exists(), "it isn't the app's");
    assert_eq!(
        read(&folder, &chat("a"), day(0)).as_deref(),
        Some("words"),
        "a copy of this version stays"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&scratch.0).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}

#[test]
fn the_copy_unused_for_longest_makes_room() {
    let scratch = Scratch::new("room");
    let mut folder = scratch.folder();
    for (session, written) in [("old", 1), ("older", 0), ("new", 2)] {
        folder.write(&chat(session), of("sam"), &copy("words"), day(written));
    }
    assert!(folder.read(&chat("older"), day(3)).is_some());
    folder.room = 3 * fs::metadata(folder.file(&chat("older"))).unwrap().len();
    folder.write(&chat("newest"), of("sam"), &copy("words"), day(4));
    let kept: Vec<_> = ["old", "older", "new", "newest"]
        .into_iter()
        .filter(|session| folder.file(&chat(session)).exists())
        .collect();
    assert_eq!(kept, ["older", "new", "newest"]);
}
