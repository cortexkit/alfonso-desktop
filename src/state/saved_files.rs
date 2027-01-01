//! The app's own saved files, by the reader each has, and what a start does
//! with them before they are read: a newer version copies them, and one
//! that can't read a file gets its own copy back
//! (`alfonso_core::saved_copies`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use alfonso_core::panes::computers::companion::SIGNED_OUT_FILE;
use alfonso_core::saved_copies::{self, Record, SavedFile, WindowsLeft};
use alfonso_core::{analytics, appearance, chat_levels, drafts, input, panes, placement, wire};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::instance::Run;

const SETTINGS_LIST: &str = "settings-list.json";

/// A picture of the list, with no settings, proofs or account references.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct SettingsList {
    version: u8,
    pub(crate) modules: Vec<SettingsListModule>,
    pub(crate) computer_permissions: bool,
    pub(crate) approval: bool,
    pub(crate) updates: bool,
    pub(crate) import: bool,
    pub(crate) remote_builds: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct SettingsListModule {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) icon: Option<String>,
}

impl SettingsList {
    pub(crate) fn new(
        modules: Vec<SettingsListModule>,
        own: panes::settings::Listed,
        import: bool,
        remote_builds: Option<String>,
    ) -> Self {
        Self {
            version: 1,
            modules,
            computer_permissions: own.computer_permissions,
            approval: own.approval,
            updates: own.updates,
            import,
            remote_builds,
        }
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let list: Self = serde_json::from_slice(bytes).ok()?;
        let mut ids = std::collections::BTreeSet::new();
        (list.version == 1
            && list.modules.iter().all(|row| {
                !row.id.is_empty() && !row.title.trim().is_empty() && ids.insert(&row.id)
            })
            && list.remote_builds.as_ref().is_none_or(|mark| {
                mark.len() == 64 && mark.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            }))
        .then_some(list)
    }
}

pub(crate) struct SettingsListFile {
    file: PathBuf,
    saves: crate::snapshot_writer::Saves,
    last: Option<SettingsList>,
}

impl SettingsListFile {
    pub(crate) fn open(
        run: Run,
        folder: Option<&Path>,
        saves: &crate::snapshot_writer::Saves,
        data: &mut crate::source::Data,
    ) -> Option<Self> {
        if run.draws_pictures() || run.desktop(|| ()).is_none() {
            return None;
        }
        let file = folder.map(|dir| dir.join(SETTINGS_LIST));
        let last = file.as_ref().and_then(|path| {
            std::fs::read(path)
                .ok()
                .and_then(|bytes| SettingsList::read(&bytes))
        });
        crate::source::settings_reads::Driver::start_listing(data, last.as_ref());
        Some(Self {
            file: file?,
            saves: saves.clone(),
            last,
        })
    }

    pub(crate) fn keep(&mut self, next: SettingsList) {
        if self.last.as_ref() != Some(&next)
            && let Ok(bytes) = serde_json::to_vec(&next)
        {
            self.saves.save(&self.file, bytes);
            self.last = Some(next);
        }
    }
}

/// Whether `bytes` read as `T`, as the file's own reader reads them.
fn json<T: DeserializeOwned>(bytes: &[u8]) -> bool {
    serde_json::from_slice::<T>(bytes).is_ok()
}

fn text(bytes: &[u8], reads: impl FnOnce(&str) -> bool) -> bool {
    std::str::from_utf8(bytes).is_ok_and(reads)
}

/// Every file the app saves in its folder, `version.json` aside. The
/// pairing store and the approval key are not among them, for the reason
/// `saved_copies` gives.
const FILES: &[SavedFile] = &[
    // Without this file Alfonso may join the account by itself, so one that
    // can't be read has to stay: it counts as a sign-out.
    SavedFile {
        name: SIGNED_OUT_FILE,
        reads: |_| true,
    },
    SavedFile {
        name: "views.json",
        reads: |bytes| {
            text(bytes, |text| {
                alfonso_core::views::Pages::read_text(text).is_ok()
                    && alfonso_core::views::SavedViews::from_text(text).is_ok()
            })
        },
    },
    SavedFile {
        name: placement::FILE_NAME,
        reads: json::<placement::WindowRecords>,
    },
    SavedFile {
        name: drafts::FILE,
        reads: |bytes| text(bytes, |text| drafts::Drafts::decode(text).is_ok()),
    },
    SavedFile {
        name: "chat-levels.json",
        reads: json::<chat_levels::Levels>,
    },
    SavedFile {
        name: crate::chat::settings::TAKEN_OVER_FILE,
        reads: json::<crate::chat::settings::TakenOver>,
    },
    SavedFile {
        name: appearance::FILE,
        reads: json::<appearance::Appearance>,
    },
    SavedFile {
        name: super::appearance::SETTINGS_VIEW,
        reads: super::appearance::reads_settings_view,
    },
    SavedFile {
        name: SETTINGS_LIST,
        reads: |bytes| SettingsList::read(bytes).is_some(),
    },
    SavedFile {
        name: super::appearance::SETTINGS_OFFER,
        reads: super::appearance::reads_settings_offer,
    },
    SavedFile {
        name: input::FILE,
        reads: json::<input::Input>,
    },
    SavedFile {
        name: analytics::CHOICES_FILE,
        reads: json::<analytics::Choices>,
    },
    SavedFile {
        name: panes::needs::SETTINGS_FILE,
        reads: json::<panes::needs::NeedsSettings>,
    },
    SavedFile {
        name: panes::rooms::SEEN_FILE,
        reads: json::<panes::rooms::SeenRooms>,
    },
    SavedFile {
        name: "ask-replies-seen.json",
        reads: json::<HashMap<String, i64>>,
    },
    SavedFile {
        name: alfonso_core::panes::computers::add_computer::news::FILE,
        reads: |bytes| {
            alfonso_core::panes::computers::add_computer::news::Saved::from_bytes(bytes).is_some()
        },
    },
    SavedFile {
        name: super::last_turn_seen::FILE,
        reads: json::<HashMap<String, i64>>,
    },
    SavedFile {
        name: super::last_turn_seen::SESSIONS_FILE,
        reads: json::<super::last_turn_seen::SessionTimes>,
    },
    SavedFile {
        name: "reviews-seen.json",
        reads: json::<HashMap<String, i64>>,
    },
    SavedFile {
        name: "attachments-opened.json",
        reads: json::<HashMap<String, HashMap<usize, String>>>,
    },
    SavedFile {
        name: panes::ask_dialog::LAYOUT_FILE,
        reads: json::<panes::ask_dialog::AskLayout>,
    },
    SavedFile {
        name: panes::document::LAYOUT_FILE,
        reads: json::<panes::document::ReaderLayout>,
    },
    SavedFile {
        name: panes::work_side::LAYOUT_FILE,
        reads: json::<panes::work_side::WorkLayout>,
    },
    SavedFile {
        name: "saved-resets.json",
        reads: wire::saved_reset::reads_journal,
    },
    SavedFile {
        name: super::chat_moves::FILE,
        reads: json::<wire::outbox::MovingSends>,
    },
    SavedFile {
        name: alfonso_core::presence_approval::CLOSED_CONFIRMATIONS_FILE,
        reads: json::<alfonso_core::presence_approval::Dismissed>,
    },
    SavedFile {
        name: alfonso_core::approvals_under_way::FILE,
        reads: alfonso_core::approvals_under_way::reads,
    },
    SavedFile {
        name: wire::access_request::FILE,
        reads: json::<wire::access_request::Keys>,
    },
    SavedFile {
        name: panes::approval_key::turned_off::FILE,
        reads: json::<panes::approval_key::turned_off::Choice>,
    },
    SavedFile {
        name: panes::computers::main_computer::NOTE_FILE,
        reads: json::<Option<panes::computers::main_computer::Note>>,
    },
    SavedFile {
        name: super::device_removals::FILE,
        reads: json::<Vec<panes::computers::removal::flow::Saved>>,
    },
    SavedFile {
        name: panes::computers::removal::flow::checklist::FILE,
        reads: json::<Vec<panes::computers::removal::flow::checklist::Checklist>>,
    },
];

/// The app's folder and what its `version.json` held once the start was
/// done with it. Only the person's own live window has one.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    folder: PathBuf,
    record: Record,
    /// What the copy before noted of its windows as it closed by itself, for
    /// this one start.
    left: Option<WindowsLeft>,
}

static KEPT: OnceLock<Kept> = OnceLock::new();

/// Looks after the saved files in `config` before anything reads them. Only
/// the person's own window in the regular app does: a run that only looks,
/// one that draws pictures and the setup program change nothing there.
pub(crate) fn start(run: Run, config: Option<&Path>) {
    if let Some(folder) = config
        && !run.draws_pictures()
        && let Some(kept) = run.desktop(|| {
            let now = super::now_ms();
            Kept::start(folder, crate::BUILD_VERSION, now)
        })
    {
        let _ = KEPT.set(kept);
    }
}

/// What [`start`] left, for the app's own state to take.
pub(crate) fn kept() -> Option<Kept> {
    KEPT.get().cloned()
}

impl Kept {
    pub(crate) fn start(folder: &Path, version: &str, now: i64) -> Self {
        let record = saved_copies::start(folder, version, now, FILES);
        let mut kept = Self {
            folder: folder.to_owned(),
            left: record.windows_left(now).cloned(),
            record,
        };
        kept.change(Record::forget_windows_left);
        kept
    }

    pub(crate) fn windows_left(&self) -> Option<WindowsLeft> {
        self.left.clone()
    }

    pub(crate) fn record(&self) -> &Record {
        &self.record
    }

    /// Changes the record and, when `change` says it did, saves it. Returns
    /// whether what it holds now is saved.
    pub(crate) fn change(&mut self, change: impl FnOnce(&mut Record) -> bool) -> bool {
        if !change(&mut self.record) {
            return true;
        }
        let saved = self.record.write(&self.folder);
        if let Err(error) = &saved {
            alfonso_core::log_line!(
                "could not save {} in {}: {error}",
                saved_copies::VERSION_FILE,
                self.folder.display()
            );
        }
        saved.is_ok()
    }
}

/// Discardable rest pictures, outside the settings and their version copies.
pub(super) fn creature_cache_dir() -> Option<std::path::PathBuf> {
    dirs::cache_dir().map(|cache| cache.join("Alfonso").join("creatures"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{App, Options};

    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("alfonso-saved-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn text(&self, name: &str) -> Option<String> {
            std::fs::read_to_string(self.0.join(name)).ok()
        }

        fn put(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The list in docs/where.md names what the app saves. A file added there
    /// has to be copied and checked here too.
    #[test]
    fn every_saved_file_the_map_names_is_copied() {
        let map = include_str!("../../docs/where.md");
        let line = map
            .lines()
            .find(|line| line.contains("Saved settings and drafts live in"))
            .expect("the list of saved files");
        let listed = line.split(" An unreadable ").next().unwrap();
        let mut named: Vec<_> = listed
            .split('`')
            .filter(|word| word.ends_with(".json") || *word == SIGNED_OUT_FILE)
            .collect();
        named.sort_unstable();
        let mut copied: Vec<_> = FILES
            .iter()
            .map(|file| file.name)
            .chain([saved_copies::VERSION_FILE])
            .collect();
        copied.sort_unstable();
        assert_eq!(named, copied);
    }

    /// Each reader takes what this version writes and refuses a file cut
    /// off half way, so an ordinary file is never set aside.
    #[test]
    fn every_reader_takes_its_own_file_and_no_half_one() {
        use alfonso_core::panes::computers::add_computer::news;

        let folder = Folder::new("readers");
        let app = App::with_config(Options::default(), Some(&folder.0), false);
        app.views_file.save(&app.pages, false);
        placement::WindowRecords::default()
            .write(&folder.0)
            .unwrap();
        let mut computer_news = news::Saved::default();
        computer_news.announce("computer-1");
        folder.put(news::FILE, &serde_json::to_string(&computer_news).unwrap());
        for (name, text) in [
            (drafts::FILE, r#"{"agent_a": "Still writing"}"#),
            ("chat-levels.json", "{}"),
            (appearance::FILE, r#"{"accent": "violet"}"#),
            (
                super::super::appearance::SETTINGS_VIEW,
                r#"{"show": "expert"}"#,
            ),
            (
                super::super::appearance::SETTINGS_OFFER,
                r#"{"not_now": true}"#,
            ),
            ("ask-replies-seen.json", r#"{"ask_1": 5}"#),
            (super::super::last_turn_seen::FILE, r#"{"agent_1": 5}"#),
            (
                super::super::last_turn_seen::SESSIONS_FILE,
                r#"{"computer": {"session_1": 5}}"#,
            ),
            ("reviews-seen.json", r#"{"review_1": 5}"#),
            ("attachments-opened.json", r#"{"ask_1": {"0": "ab"}}"#),
            ("saved-resets.json", r#"{"account": "id"}"#),
            (super::super::chat_moves::FILE, "[]"),
            (alfonso_core::approvals_under_way::FILE, "[]"),
            (wire::access_request::FILE, "[]"),
            (super::super::device_removals::FILE, "[]"),
            (panes::computers::removal::flow::checklist::FILE, "[]"),
            (
                panes::computers::main_computer::NOTE_FILE,
                r#"{"computer": "51c3", "name": "server"}"#,
            ),
        ] {
            folder.put(name, text);
        }
        for (name, value) in [
            (
                SETTINGS_LIST,
                serde_json::to_string(&SettingsList::new(
                    Vec::new(),
                    Default::default(),
                    false,
                    None,
                ))
                .unwrap(),
            ),
            (
                input::FILE,
                serde_json::to_string(&input::Input::default()).unwrap(),
            ),
            (
                analytics::CHOICES_FILE,
                serde_json::to_string(&analytics::Choices::default()).unwrap(),
            ),
            (
                panes::needs::SETTINGS_FILE,
                serde_json::to_string(&panes::needs::NeedsSettings::default()).unwrap(),
            ),
            (
                panes::rooms::SEEN_FILE,
                serde_json::to_string(&panes::rooms::SeenRooms::default()).unwrap(),
            ),
            (
                panes::ask_dialog::LAYOUT_FILE,
                serde_json::to_string(&panes::ask_dialog::AskLayout::default()).unwrap(),
            ),
            (
                panes::document::LAYOUT_FILE,
                serde_json::to_string(&panes::document::ReaderLayout::default()).unwrap(),
            ),
            (
                panes::work_side::LAYOUT_FILE,
                serde_json::to_string(&panes::work_side::WorkLayout::default()).unwrap(),
            ),
            (
                alfonso_core::presence_approval::CLOSED_CONFIRMATIONS_FILE,
                "{}".to_owned(),
            ),
            (
                panes::approval_key::turned_off::FILE,
                serde_json::to_string(&panes::approval_key::turned_off::Choice::default()).unwrap(),
            ),
        ] {
            folder.put(name, &value);
        }
        folder.put(SIGNED_OUT_FILE, "{\"half");
        for file in FILES.iter().filter(|file| file.name != SIGNED_OUT_FILE) {
            let whole = folder
                .text(file.name)
                .unwrap_or_else(|| panic!("no {}", file.name));
            assert!((file.reads)(whole.as_bytes()), "{}: {whole}", file.name);
            assert!(!(file.reads)(b"{\"half"), "{}", file.name);
        }
        // So a start leaves every one of them in place.
        Kept::start(&folder.0, "0.1.0", 0);
        for file in FILES {
            assert!(folder.text(file.name).is_some(), "{}", file.name);
        }
        use alfonso_core::panes::computers::companion::{Mark, saved_mark};
        assert_eq!(saved_mark(&folder.0), Some(Mark::SignedOut));
    }

    /// No save empties the file it replaces, or a crash or a full disk in
    /// the middle of one would leave half a file, which the next start sets
    /// aside with all that was in it. A second name for the file before still
    /// reads as it did.
    #[test]
    fn every_save_replaces_its_file_whole() {
        use alfonso_core::panes::ask_dialog::WidthChange;
        use alfonso_core::panes::settings::depth::Depth;

        let folder = Folder::new("whole");
        let mut app = App::with_config(Options::default(), Some(&folder.0), false);
        let mut save = |round: usize| {
            app.drafts
                .set_text("agent_a", ["First", "Second"][round].into());
            app.drafts.flush_pending(false);
            app.views_file.save(&app.pages, false);
            app.chat_levels_file.save(&app.chat_levels, false);
            let accents = [appearance::Accent::Violet, appearance::Accent::Blue];
            app.pick_accent(accents[round]);
            app.save_settings_view([Depth::Simple, Depth::Expert][round]);
            app.save_settings_offer();
            app.pick_microphone(Some(["One", "Two"][round].into()));
            crate::panes::analytics::keep_choices(&app, app.windows.first_id());
            crate::panes::needs::keep_settings(&app, app.windows.first_id());
            crate::dialog::resize::save(
                &app.saves,
                &panes::ask_dialog::AskLayout::default(),
                Some(&folder.0.join(panes::ask_dialog::LAYOUT_FILE)),
                WidthChange::Commit,
                false,
            );
        };
        let names = [
            drafts::FILE,
            "views.json",
            "chat-levels.json",
            appearance::FILE,
            super::super::appearance::SETTINGS_VIEW,
            super::super::appearance::SETTINGS_OFFER,
            input::FILE,
            analytics::CHOICES_FILE,
            panes::needs::SETTINGS_FILE,
            panes::ask_dialog::LAYOUT_FILE,
        ];
        save(0);
        for name in names {
            let before = folder.0.join(format!("{name}.before"));
            std::fs::hard_link(folder.0.join(name), &before).unwrap();
            // Through the second name, so both read this until the next save.
            std::fs::write(before, "as it was").unwrap();
        }
        save(1);
        for file in FILES.iter().filter(|file| names.contains(&file.name)) {
            let saved = folder.text(file.name).unwrap();
            assert!((file.reads)(saved.as_bytes()), "{}: {saved}", file.name);
            assert_eq!(
                folder.text(&format!("{}.before", file.name)).unwrap(),
                "as it was",
                "{} was emptied in place",
                file.name
            );
        }
    }

    /// Back on the older version, the app opens with the pages it last
    /// could read, and with the draft written since.
    #[test]
    fn an_older_version_opens_with_its_own_pages_and_the_newest_draft() {
        let folder = Folder::new("back");
        folder.put("views.json", r#"{"views":[],"rail_open":false}"#);
        Kept::start(&folder.0, "0.1.0", 0);
        Kept::start(&folder.0, "0.1.1", 1);
        folder.put("views.json", r#"{"pages": "in a later form"}"#);
        folder.put(drafts::FILE, r#"{"agent_a": "Written since"}"#);
        Kept::start(&folder.0, "0.1.0", 2);
        let app = App::with_config(Options::default(), Some(&folder.0), false);
        assert!(!*app.windows.first().rail_open);
        assert_eq!(app.drafts.get("agent_a").unwrap().text, "Written since");
        assert_eq!(
            folder.text("views.unreadable.json").unwrap(),
            r#"{"pages": "in a later form"}"#
        );
    }

    #[test]
    fn only_the_persons_own_window_touches_the_saved_files() {
        let live = Run::classify(false, false, false, false, false);
        for run in [
            Run::classify(true, false, false, false, false),
            Run::classify(false, true, false, false, false),
            Run::classify(false, false, true, false, false),
            Run::classify(false, false, false, true, false),
            Run::classify(false, false, false, false, true),
            live.with_pictures(true),
            live.with_setup(true),
        ] {
            let folder = Folder::new("looks");
            folder.put("views.json", "{half");
            start(run, Some(&folder.0));
            assert_eq!(folder.text("views.json").unwrap(), "{half");
            assert!(folder.text(saved_copies::VERSION_FILE).is_none());
        }
        start(live, None);
        assert!(kept().is_none());
    }

    #[test]
    fn settings_list_ignores_a_damaged_or_newer_file_and_a_looking_window_never_opens_it() {
        let folder = Folder::new("settings-list");
        let saves = crate::snapshot_writer::Saves::default();
        let native = Run::classify(false, false, false, false, false);
        let script = Run::classify(false, true, false, false, false);
        let list = SettingsList::new(
            Vec::new(),
            panes::settings::Listed {
                updates: true,
                ..Default::default()
            },
            false,
            None,
        );
        let text = serde_json::to_string(&list).unwrap();
        let mut data = crate::source::Data::new(wire::Link::Connecting);
        folder.put(SETTINGS_LIST, &text);
        assert!(SettingsListFile::open(script, Some(&folder.0), &saves, &mut data).is_none());
        assert!(!crate::source::settings_reads::Driver::manages_listing(
            &data
        ));
        assert_eq!(folder.text(SETTINGS_LIST), Some(text.clone()));
        let mut file = SettingsListFile::open(native, Some(&folder.0), &saves, &mut data).unwrap();
        assert_eq!(
            crate::source::settings_reads::Driver::listing_in_file(&data),
            Some(&list)
        );
        file.keep(list);
        assert!(saves.queued(&folder.0.join(SETTINGS_LIST)).is_none());
        let changed = SettingsList::new(Vec::new(), Default::default(), true, None);
        file.keep(changed.clone());
        saves.wait(std::time::Duration::from_secs(2));
        assert_eq!(
            SettingsList::read(folder.text(SETTINGS_LIST).unwrap().as_bytes()),
            Some(changed)
        );

        for broken in [
            "{half".to_owned(),
            text.replace("\"version\":1", "\"version\":2"),
        ] {
            folder.put(SETTINGS_LIST, &broken);
            assert!(SettingsListFile::open(native, Some(&folder.0), &saves, &mut data).is_some());
            assert!(crate::source::settings_reads::Driver::listing_in_file(&data).is_none());
            assert_eq!(folder.text(SETTINGS_LIST), Some(broken));
        }
    }
}
