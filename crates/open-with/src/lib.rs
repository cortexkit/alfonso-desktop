//! Native application associations. Call these functions on a background thread.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

mod programs;

use programs::System;

/// Why a file that can run as a program is not opened in another app.
pub const PROGRAM_REFUSAL: &str =
    "This file runs as a program, so Alfonso doesn't open it. Show it in its folder instead.";

type NativeOpen = dyn Fn(&Path, Option<&App>) -> Result<(), Error> + Send + Sync;

/// Why the computer could not open a file, open a folder or show a file.
/// Callers tell "nothing opens this" apart from another failure without
/// reading the system's words, which differ by system and language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No application on this computer is registered to handle it.
    NoApplication,
    /// Another failure, in the system's own words (kept for the log).
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoApplication => f.write_str("No application is available for this file"),
            Self::Other(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for Error {}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.to_string()
    }
}

/// The computer's file opener, with a check that refuses programs.
#[derive(Clone)]
pub struct Opener(Arc<NativeOpen>);

impl Default for Opener {
    fn default() -> Self {
        Self(Arc::new(platform::open))
    }
}

impl Opener {
    /// Opens a non-program file in `app`, or in the default app if absent. A
    /// script opens in a text editor, and only in the one named by `app`.
    pub fn open(&self, path: &Path, app: Option<&App>) -> Result<(), Error> {
        let shown = match what(path)? {
            What::Document => true,
            What::Script => match app {
                Some(app) => platform::editors()?.iter().any(|own| own.id == app.id),
                None => false,
            },
            What::Program => false,
        };
        if !shown {
            return Err(Error::Other(PROGRAM_REFUSAL.into()));
        }
        (self.0)(path, app)
    }

    /// Replaces the system launch in a test without bypassing the program check.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_native(
        open: impl Fn(&Path, Option<&App>) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(open))
    }
}

/// What a double click on a file would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum What {
    /// It opens in an app.
    Document,
    /// It runs, and it is text, which an editor can show instead.
    Script,
    /// It runs, or something on the computer runs or installs it.
    Program,
}

fn what(path: &Path) -> Result<What, Error> {
    if !programs::runs_by_ending(System::HERE, path)
        && !platform::is_program(path).map_err(Error::Other)?
    {
        return Ok(What::Document);
    }
    let mut sample = [0; 4096];
    let read = std::fs::File::open(path)
        .and_then(|mut file| std::io::Read::read(&mut file, &mut sample))
        .is_ok_and(|count| programs::reads_as_text(&sample[..count]));
    Ok(if read { What::Script } else { What::Program })
}

/// An app the computer can use to open a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// The app's identity, returned by the computer.
    pub id: String,
    /// The app's name for its menu entry.
    pub name: String,
    /// Whether the computer opens the file in this app by default.
    pub is_default: bool,
}

/// A line in the reader's Open in menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Opens the file in the named app.
    App(App),
    /// No app opens this kind of file.
    Empty,
    /// Separates the apps from other file controls.
    Separator,
    /// Shows the file in its folder.
    Reveal,
    /// Copies the file's path.
    CopyPath,
}

/// Lists the default app first, then the other apps and the file actions.
pub fn menu(apps: &[App]) -> Vec<Entry> {
    let mut apps = apps.to_vec();
    apps.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut entries: Vec<_> = apps.into_iter().map(Entry::App).collect();
    if entries.is_empty() {
        entries.push(Entry::Empty);
    }
    entries.extend([Entry::Separator, Entry::Reveal, Entry::CopyPath]);
    entries
}

/// The apps found so far, by what a file is and its ending.
type Found = HashMap<(What, std::ffi::OsString), Vec<App>>;

/// Finds the apps the computer can use to open a non-program file. For a
/// script those are the text editors alone, none of them its default.
pub fn apps(path: &Path) -> Result<Vec<App>, Error> {
    let what = what(path)?;
    if what == What::Program {
        return Err(Error::Other(PROGRAM_REFUSAL.into()));
    }
    static CACHE: OnceLock<Mutex<Found>> = OnceLock::new();
    let ending = path
        .extension()
        .unwrap_or_default()
        .to_os_string()
        .to_ascii_lowercase();
    let key = (what, ending);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(apps) = cache
        .lock()
        .map_err(|e| Error::Other(e.to_string()))?
        .get(&key)
    {
        return Ok(apps.clone());
    }
    let apps = if what == What::Script {
        let editors = platform::editors()?;
        if editors.is_empty() {
            return Err(Error::Other(PROGRAM_REFUSAL.into()));
        }
        editors
    } else {
        platform::apps(path)?
    };
    cache
        .lock()
        .map_err(|e| Error::Other(e.to_string()))?
        .insert(key, apps.clone());
    Ok(apps)
}

/// Shows the file in its folder.
pub fn reveal(path: &Path) -> Result<(), Error> {
    std::fs::metadata(path).map_err(|e| Error::Other(e.to_string()))?;
    platform::reveal(path)
}

/// Shows a folder's contents in the system file manager, never launching the path as a program.
pub fn open_folder(path: &Path) -> Result<(), Error> {
    if !std::fs::metadata(path)
        .map_err(|error| Error::Other(error.to_string()))?
        .is_dir()
    {
        return Err(Error::Other("The path is no longer a folder".into()));
    }
    // macOS keeps its apps, installers and workflows in folders that the
    // Finder starts instead of showing.
    if System::HERE == System::MacOs && programs::runs_by_ending(System::MacOs, path) {
        return Err(Error::Other(PROGRAM_REFUSAL.into()));
    }
    platform::open_folder(path)
}

/// Asks macOS to open the app bundle at `bundle`, as a double click in the
/// Finder does: an app that is open already comes to the front. The request
/// goes out before this returns, and the answer comes when macOS has it.
/// Only for an app this program itself knows the place of, never for a path
/// a document or a reply names: those go through [`Opener`], which refuses
/// programs.
#[cfg(target_os = "macos")]
pub fn open_app(bundle: &Path) -> std::sync::mpsc::Receiver<Result<(), String>> {
    platform::open_app(bundle)
}

/// A path as Windows' shell reads one, in its own units and with the zero that
/// ends them. A Fonso's paths and links come with `/`, and the shell refuses a
/// path that has one, though every other part of Windows takes it. It refuses
/// the `\\?\` in front of a full path as well, which `canonicalize` writes.
#[cfg(any(windows, test))]
fn shell_path(units: impl Iterator<Item = u16>) -> Vec<u16> {
    const SEPARATOR: u16 = b'\\' as u16;
    let mut path: Vec<_> = units
        .map(|unit| if unit == b'/' as u16 { SEPARATOR } else { unit })
        .collect();
    let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let share = units(r"\\?\UNC\");
    if path.len() > share.len()
        && String::from_utf16_lossy(&path[..share.len()]).eq_ignore_ascii_case(r"\\?\UNC\")
    {
        path.splice(..share.len(), units(r"\\"));
    } else if path.starts_with(&units(r"\\?\")) && path.get(5) == Some(&(b':' as u16)) {
        path.drain(..4);
    }
    path.push(0);
    path
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use gio::prelude::*;

    pub(super) fn open_folder(path: &Path) -> Result<(), Error> {
        let manager =
            gio::AppInfo::default_for_type("inode/directory", false).ok_or(Error::NoApplication)?;
        manager
            .launch(&[gio::File::for_path(path)], None::<&gio::AppLaunchContext>)
            .map_err(|error| Error::Other(error.to_string()))
    }

    pub(super) fn is_program(path: &Path) -> Result<bool, String> {
        use std::{io::Read as _, os::unix::fs::PermissionsExt as _};
        let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let mut sample = [0; 4096];
        let count = std::fs::File::open(path)
            .and_then(|mut file| file.read(&mut sample))
            .map_err(|e| e.to_string())?;
        let kind = gio::content_type_guess(Some(path), &sample[..count]).0;
        // The app opens the file by its name's type; its bytes can say more.
        let named = content_type(path);
        if RUN
            .iter()
            .any(|run| gio::content_type_is_a(&kind, run) || gio::content_type_is_a(&named, run))
        {
            return Ok(true);
        }
        // The same goes for whatever a runtime is set up to run here, such as
        // a web archive where Java opens it.
        let default = gio::AppInfo::default_for_type(&named, false);
        if default.is_some_and(|app| runs_its_file(&app)) {
            return Ok(true);
        }
        // GLib's gio/tests/contenttype.c explicitly counts text/plain as potentially executable.
        // Text documents only run directly when their mode permits it; launchers do not need that bit.
        let text = gio::content_type_is_a(&kind, "text/plain");
        Ok(gio::content_type_can_be_executable(&kind)
            && (!text || metadata.permissions().mode() & 0o111 != 0))
    }

    /// Files that run, install or start something, whatever their mode says:
    /// launchers, Java's archives, packages and Windows' programs.
    const RUN: &[&str] = &[
        "application/x-desktop",
        "application/java-archive",
        "application/x-java-archive",
        "application/x-java-jnlp-file",
        "application/vnd.appimage",
        "application/x-iso9660-appimage",
        "application/vnd.debian.binary-package",
        "application/x-deb",
        "application/x-rpm",
        "application/x-redhat-package-manager",
        "application/vnd.snap",
        "application/vnd.flatpak",
        "application/vnd.flatpak.ref",
        "application/vnd.flatpak.repo",
        "application/x-ms-dos-executable",
        "application/vnd.microsoft.portable-executable",
        "application/x-msi",
        "application/x-ms-shortcut",
    ];

    fn runs_its_file(app: &gio::AppInfo) -> bool {
        app.commandline()
            .is_some_and(|command| programs::runs_its_file(&command.to_string_lossy()))
    }

    fn content_type(path: &Path) -> String {
        gio::content_type_guess(Some(path), &[]).0.to_string()
    }

    fn app_id(app: &gio::AppInfo) -> String {
        app.id().map(|id| id.to_string()).unwrap_or_else(|| {
            app.commandline()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
    }

    /// The apps that show plain text.
    pub(super) fn editors() -> Result<Vec<App>, Error> {
        Ok(gio::AppInfo::all_for_type(PLAIN_TEXT)
            .into_iter()
            .filter(|app| !runs_its_file(app))
            .map(|app| App {
                id: app_id(&app),
                name: app.display_name().to_string(),
                is_default: false,
            })
            .collect())
    }

    const PLAIN_TEXT: &str = "text/plain";

    pub(super) fn apps(path: &Path) -> Result<Vec<App>, Error> {
        let kind = content_type(path);
        let default = gio::AppInfo::default_for_type(&kind, false);
        Ok(gio::AppInfo::all_for_type(&kind)
            .into_iter()
            .filter(|app| !runs_its_file(app))
            .map(|app| App {
                id: app_id(&app),
                name: app.display_name().to_string(),
                is_default: default.as_ref().is_some_and(|default| app.equal(default)),
            })
            .collect())
    }

    pub(super) fn open(path: &Path, choice: Option<&App>) -> Result<(), Error> {
        let kind = content_type(path);
        let app = match choice {
            Some(choice) => gio::AppInfo::all_for_type(&kind)
                .into_iter()
                .chain(gio::AppInfo::all_for_type(PLAIN_TEXT))
                .find(|app| app_id(app) == choice.id),
            None => gio::AppInfo::default_for_type(&kind, false),
        };
        launch(app, path)
    }

    /// An app found by association launches, or its launch reports its own
    /// reason; no app found is `Error::NoApplication`.
    pub(super) fn launch(app: Option<gio::AppInfo>, path: &Path) -> Result<(), Error> {
        let app = app.ok_or(Error::NoApplication)?;
        app.launch(&[gio::File::for_path(path)], None::<&gio::AppLaunchContext>)
            .map_err(|e| Error::Other(e.to_string()))
    }

    pub(super) fn reveal(path: &Path) -> Result<(), Error> {
        use gio::glib::variant::ToVariant;
        let file = gio::File::for_path(path);
        let result =
            gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|bus| {
                bus.call_sync(
                    Some("org.freedesktop.FileManager1"),
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1",
                    "ShowItems",
                    Some(&(vec![file.uri().to_string()], "").to_variant()),
                    None,
                    gio::DBusCallFlags::NONE,
                    5000,
                    gio::Cancellable::NONE,
                )
            });
        if result.is_ok() {
            return Ok(());
        }
        // Showing an item's folder needs a file manager on this computer.
        if gio::AppInfo::default_for_type("inode/directory", false).is_none() {
            return Err(Error::NoApplication);
        }
        let parent = path
            .parent()
            .ok_or_else(|| Error::Other("The file has no parent folder".into()))?;
        gio::AppInfo::launch_default_for_uri(
            &gio::File::for_path(parent).uri(),
            None::<&gio::AppLaunchContext>,
        )
        .map_err(|e| Error::Other(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_for_the_windows_shell_has_backslashes_and_no_verbatim_prefix() {
        for (given, shell) in [
            (r"C:\Work\shop\src/main.rs", r"C:\Work\shop\src\main.rs"),
            ("C:/Work/shop/report.md", r"C:\Work\shop\report.md"),
            (r"C:\Work\shop", r"C:\Work\shop"),
            (r"\\?\C:\Work\shop\a.md", r"C:\Work\shop\a.md"),
            (r"\\?\UNC\office\plans\a/b.md", r"\\office\plans\a\b.md"),
            ("//office/plans/b.md", r"\\office\plans\b.md"),
            // A disk without a letter has no other name.
            (r"\\?\Volume{1}\a.md", r"\\?\Volume{1}\a.md"),
        ] {
            let units = shell_path(given.encode_utf16());
            let (end, units) = units.split_last().unwrap();
            assert_eq!(*end, 0, "{given}");
            assert_eq!(String::from_utf16(units).unwrap(), shell, "{given}");
        }
    }

    /// The shell itself has to take these paths, the way a Fonso writes them.
    #[cfg(target_os = "windows")]
    #[test]
    fn the_shell_finds_a_file_whose_path_has_slashes() {
        let folder = std::env::temp_dir().join(format!("alfonso-slashes-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("a")).unwrap();
        let file = folder.join("a").join("b.txt");
        std::fs::write(&file, b"sample").unwrap();
        let verbatim = std::fs::canonicalize(&file).unwrap();
        assert!(verbatim.to_str().unwrap().starts_with(r"\\?\"));
        for path in [
            file.clone(),
            folder.join("a/b.txt"),
            file.to_str().unwrap().replace('\\', "/").into(),
            verbatim,
        ] {
            assert_eq!(
                platform::found_by_the_shell(&path),
                Ok("b.txt".to_owned()),
                "{}",
                path.display()
            );
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Explorer opens the folder that was asked for, not the one above it.
    #[cfg(target_os = "windows")]
    #[test]
    fn opening_a_folder_explores_the_folder_itself() {
        let (verb, folder) = platform::explored(Path::new(r"C:\Work/shop"));
        assert_eq!(
            (verb.as_str(), folder.as_str()),
            ("explore", r"C:\Work\shop")
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn reader_file_program_guard() {
        let folder = program_test_folder();
        for extension in ["bat", "js", "reg", "url"] {
            let path = folder.join(format!("program.{extension}"));
            std::fs::write(&path, b"sample").unwrap();
            assert_program_refused(&path);
        }
        for extension in ["exe", "jar", "MSI"] {
            let path = folder.join(format!("program.{extension}"));
            std::fs::write(&path, ARCHIVE).unwrap();
            assert_never_opened(&path);
        }
        for extension in ["md", "png", "pdf"] {
            let path = folder.join(format!("document.{extension}"));
            std::fs::write(&path, b"sample").unwrap();
            assert_eq!(what(&path), Ok(What::Document));
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reader_file_program_guard() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = program_test_folder();
        let script = folder.join("script.sh");
        std::fs::write(&script, b"#!/bin/sh\necho sample\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_program_refused(&script);
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(what(&script), Ok(What::Document));
        let desktop = folder.join("launcher.desktop");
        std::fs::write(&desktop, b"[Desktop Entry]\nType=Application\nExec=false\n").unwrap();
        std::fs::set_permissions(&desktop, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_program_refused(&desktop);
        // Java runs an archive like this one, which has no execute bit.
        for name in ["invoice.jar", "invoice.JAR", "tool.deb", "tool.AppImage"] {
            let program = folder.join(name);
            std::fs::write(&program, ARCHIVE).unwrap();
            assert_never_opened(&program);
        }
        for name in ["app.js", "main.py"] {
            let source = folder.join(name);
            std::fs::write(&source, b"print('sample')\n").unwrap();
            assert_eq!(what(&source), Ok(What::Document), "{name}");
        }
        let markdown = folder.join("notes.md");
        std::fs::write(&markdown, b"# Notes\n").unwrap();
        std::fs::set_permissions(&markdown, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(what(&markdown), Ok(What::Document));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reader_file_program_guard() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = program_test_folder();
        let script = folder.join("script");
        std::fs::write(&script, b"#!/bin/sh\necho sample\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_program_refused(&script);
        for extension in ["command", "tool", "terminal", "webloc", "applescript"] {
            let path = folder.join(format!("program.{extension}"));
            std::fs::write(&path, b"sample").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_program_refused(&path);
        }
        for extension in ["jar", "PKG", "scpt"] {
            let path = folder.join(format!("program.{extension}"));
            std::fs::write(&path, ARCHIVE).unwrap();
            assert_never_opened(&path);
        }
        // The Finder starts a folder like this one.
        let bundle = folder.join("Sample.app");
        std::fs::create_dir_all(&bundle).unwrap();
        assert_never_opened(&bundle);
        assert_eq!(open_folder(&bundle), Err(refused()));
        // No execute bit, so an editor opens them.
        for name in ["app.js", "main.rs"] {
            let source = folder.join(name);
            std::fs::write(&source, b"print('sample')\n").unwrap();
            assert_eq!(what(&source), Ok(What::Document), "{name}");
        }
        // Python's own installer has its launcher open these, which runs them.
        // An editor can show the file on such a Mac all the same.
        let python = folder.join("main.py");
        std::fs::write(&python, b"print('sample')\n").unwrap();
        assert_ne!(what(&python), Ok(What::Program));
        let markdown = folder.join("notes.md");
        std::fs::write(&markdown, b"# Notes\n").unwrap();
        std::fs::set_permissions(&markdown, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(what(&markdown), Ok(What::Document));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn program_test_folder() -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("alfonso-program-guard-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// How an archive starts: no text, and no program by its bytes.
    const ARCHIVE: &[u8] = b"PK\x03\x04\x14\0\x08\0\x08\0";

    fn refused() -> Error {
        Error::Other(PROGRAM_REFUSAL.into())
    }

    /// A program that is no text: nothing opens it, and no app is offered.
    fn assert_never_opened(path: &Path) {
        assert_eq!(what(path), Ok(What::Program), "{path:?}");
        assert_eq!(apps(path), Err(refused()), "{path:?}");
        assert_program_refused(path);
    }

    /// Whether by its default or in an app that is no text editor, a program
    /// doesn't open. A script opens in an editor the person picks.
    fn assert_program_refused(path: &Path) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        assert_ne!(what(path), Ok(What::Document), "{path:?}");
        let calls = Arc::new(AtomicUsize::new(0));
        let invoked = calls.clone();
        let opener = Opener::with_native(move |_, _| {
            invoked.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        let app = App {
            id: "unused".into(),
            name: "Unused".into(),
            is_default: false,
        };
        assert_eq!(opener.open(path, None).unwrap_err(), refused());
        assert_eq!(opener.open(path, Some(&app)).unwrap_err(), refused());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        if what(path) != Ok(What::Script) {
            return;
        }
        // The menu offers the editors alone, and none as its default.
        let editors = platform::editors().unwrap();
        match apps(path) {
            Ok(offered) => {
                assert_eq!(offered, editors, "{path:?}");
                assert!(offered.iter().all(|app| !app.is_default));
            }
            Err(error) => assert_eq!((error, editors.len()), (refused(), 0)),
        }
        for editor in &editors {
            assert_eq!(opener.open(path, Some(editor)), Ok(()), "{editor:?}");
        }
        assert_eq!(calls.load(Ordering::SeqCst), editors.len());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_error_tells_no_application_from_other_reasons() {
        use std::os::unix::fs::PermissionsExt as _;

        assert_eq!(
            Error::NoApplication.to_string(),
            "No application is available for this file"
        );
        assert_eq!(
            Error::Other("Permission denied".into()).to_string(),
            "Permission denied"
        );
        assert!(matches!(Error::NoApplication, Error::NoApplication));
        assert!(!matches!(
            Error::Other("No application is available for this file".into()),
            Error::NoApplication
        ));

        // Linux's launch step with no app found for the type is `NoApplication`.
        assert_eq!(
            platform::launch(None, Path::new("/tmp/anything.bin")),
            Err(Error::NoApplication)
        );

        // `Opener::open` passes `NoApplication` and `Other` through unchanged.
        let folder = std::env::temp_dir().join(format!("alfonso-open-err-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let doc = folder.join("notes.txt");
        std::fs::write(&doc, b"plain notes\n").unwrap();
        std::fs::set_permissions(&doc, std::fs::Permissions::from_mode(0o644)).unwrap();
        let none = Opener::with_native(|_, _| Err(Error::NoApplication));
        assert_eq!(none.open(&doc, None).unwrap_err(), Error::NoApplication);
        let other = Opener::with_native(|_, _| Err(Error::Other("Permission denied".into())));
        assert_eq!(
            other.open(&doc, None).unwrap_err(),
            Error::Other("Permission denied".into())
        );

        // A path that isn't a folder or a file that isn't there fails for another
        // reason, never as "nothing opens this".
        assert!(matches!(open_folder(&doc), Err(Error::Other(_))));
        assert!(matches!(
            reveal(&folder.join("missing-file")),
            Err(Error::Other(_))
        ));

        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn reader_file_menu_orders_default_then_names_and_actions() {
        let app = |name: &str, is_default| App {
            id: name.into(),
            name: name.into(),
            is_default,
        };
        let default = app("Zed", true);
        assert_eq!(
            menu(&[app("beta", false), default.clone(), app("Alpha", false)]),
            vec![
                Entry::App(default),
                Entry::App(app("Alpha", false)),
                Entry::App(app("beta", false)),
                Entry::Separator,
                Entry::Reveal,
                Entry::CopyPath
            ]
        );
        assert_eq!(
            menu(&[]),
            vec![
                Entry::Empty,
                Entry::Separator,
                Entry::Reveal,
                Entry::CopyPath
            ]
        );
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{
            System::Com::{
                COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::{PCWSTR, PWSTR, w},
    };

    struct Apartment;
    impl Apartment {
        fn new() -> Result<Self, Error> {
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                    .ok()
                    .map_err(|e| Error::Other(e.to_string()))?;
            }
            Ok(Self)
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    fn sta<T: Send + 'static>(
        run: impl FnOnce() -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        std::thread::spawn(move || {
            let _apartment = Apartment::new()?;
            run()
        })
        .join()
        .map_err(|_| Error::Other("The application chooser stopped unexpectedly".into()))?
    }

    fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
        value.encode_wide().chain(Some(0)).collect()
    }

    pub(super) fn is_program(path: &Path) -> Result<bool, String> {
        let Some(extension) = path.extension() else {
            return Ok(false);
        };
        let extension: Vec<_> = std::iter::once(b'.' as u16)
            .chain(extension.encode_wide())
            .chain(Some(0))
            .collect();
        if unsafe { AssocIsDangerous(PCWSTR(extension.as_ptr())).as_bool() } {
            return Ok(true);
        }
        // So does whatever a runtime is set up to run here, such as a Python
        // file, or a web archive where Java opens it.
        Ok(associated(&extension, ASSOCSTR_COMMAND)
            .is_some_and(|command| programs::runs_its_file(&command)))
    }

    unsafe fn take_string(value: PWSTR) -> String {
        let text = unsafe { value.to_string() }.unwrap_or_default();
        unsafe {
            CoTaskMemFree(Some(value.0.cast()));
        }
        text
    }

    fn handlers(path: &Path) -> Result<Vec<IAssocHandler>, Error> {
        let extension = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        handlers_of(&extension)
    }

    /// The apps for files that end with `extension`, dot included.
    fn handlers_of(extension: &str) -> Result<Vec<IAssocHandler>, Error> {
        let extension = wide(std::ffi::OsStr::new(extension));
        unsafe {
            let enumeration =
                SHAssocEnumHandlers(PCWSTR(extension.as_ptr()), ASSOC_FILTER_RECOMMENDED)
                    .map_err(|e| Error::Other(e.to_string()))?;
            let mut handlers = Vec::new();
            loop {
                let mut next = [None];
                let mut fetched = 0;
                enumeration
                    .Next(&mut next, Some(&mut fetched))
                    .map_err(|e| Error::Other(e.to_string()))?;
                if fetched == 0 {
                    break;
                }
                if let Some(handler) = next[0].take() {
                    handlers.push(handler);
                }
            }
            Ok(handlers)
        }
    }

    fn default_name(path: &Path) -> Option<String> {
        let extension = wide(std::ffi::OsStr::new(&format!(
            ".{}",
            path.extension()?.to_string_lossy()
        )));
        associated(&extension, ASSOCSTR_FRIENDLYAPPNAME)
    }

    /// What Windows knows of the files that end with `extension`, which has
    /// its dot and ends in a zero.
    fn associated(extension: &[u16], asked: ASSOCSTR) -> Option<String> {
        // SAFETY: `extension` ends in a zero, and `text` has the room asked.
        unsafe {
            let mut len = 0;
            let _ = AssocQueryStringW(
                ASSOCF_NONE,
                asked,
                PCWSTR(extension.as_ptr()),
                PCWSTR::null(),
                None,
                &mut len,
            );
            if len == 0 {
                return None;
            }
            let mut text = vec![0; len as usize];
            AssocQueryStringW(
                ASSOCF_NONE,
                asked,
                PCWSTR(extension.as_ptr()),
                PCWSTR::null(),
                Some(PWSTR(text.as_mut_ptr())),
                &mut len,
            )
            .ok()
            .ok()?;
            Some(String::from_utf16_lossy(
                &text[..text.len().saturating_sub(1)],
            ))
        }
    }

    pub(super) fn apps(path: &Path) -> Result<Vec<App>, Error> {
        let path = path.to_owned();
        sta(move || apps_in(&path))
    }

    /// The apps that show plain text, leaving out a runtime that would run
    /// what it is given.
    pub(super) fn editors() -> Result<Vec<App>, Error> {
        sta(|| {
            let mut apps = Vec::new();
            for handler in handlers_of(TEXT)? {
                let app = app_of(&handler)?;
                if !runs(&app) {
                    apps.push(app);
                }
            }
            Ok(apps)
        })
    }

    /// Whether `app` is a runtime, which runs what it is given.
    fn runs(app: &App) -> bool {
        programs::runs_its_file(&format!("\"{}\" \"%1\"", app.id))
    }

    /// The ending of plain text.
    const TEXT: &str = ".txt";

    fn app_of(handler: &IAssocHandler) -> Result<App, Error> {
        // SAFETY: the handler is alive, and `take_string` frees its names.
        unsafe {
            Ok(App {
                id: take_string(handler.GetName().map_err(|e| Error::Other(e.to_string()))?),
                name: take_string(
                    handler
                        .GetUIName()
                        .map_err(|e| Error::Other(e.to_string()))?,
                ),
                is_default: false,
            })
        }
    }

    fn apps_in(path: &Path) -> Result<Vec<App>, Error> {
        let default = default_name(path);
        let mut apps = Vec::new();
        let mut recommended = None;
        for handler in handlers(path)? {
            // SAFETY: the handler is alive.
            if recommended.is_none() && unsafe { handler.IsRecommended() }.0 == 0 {
                recommended = Some(apps.len());
            }
            apps.push(app_of(&handler)?);
        }
        let index = default
            .and_then(|name| apps.iter().position(|app| app.name == name))
            .or(recommended);
        if let Some(index) = index {
            apps[index].is_default = true;
        }
        apps.retain(|app| !runs(app));
        Ok(apps)
    }

    /// What the shell has at `path`.
    fn item_at(path: &Path) -> Result<IShellItem, Error> {
        let path = shell_path(path.as_os_str().encode_wide());
        // SAFETY: the path ends in a zero and lives until the call returns.
        unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }
            .map_err(|e| Error::Other(e.to_string()))
    }

    /// The name of the file the shell finds at `path`.
    #[cfg(test)]
    pub(super) fn found_by_the_shell(path: &Path) -> Result<String, Error> {
        let path = path.to_owned();
        sta(move || {
            let item = item_at(&path)?;
            // SAFETY: the item is alive, and `take_string` frees its name.
            unsafe {
                item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                    .map(|name| take_string(name))
                    .map_err(|e| Error::Other(e.to_string()))
            }
        })
    }

    pub(super) fn open(path: &Path, choice: Option<&App>) -> Result<(), Error> {
        let path = path.to_owned();
        let choice = choice.cloned();
        sta(move || open_in(&path, choice.as_ref()))
    }

    fn open_in(path: &Path, choice: Option<&App>) -> Result<(), Error> {
        let chosen = match choice {
            Some(app) => app.clone(),
            None => apps_in(path)?
                .into_iter()
                .find(|app| app.is_default)
                .ok_or(Error::NoApplication)?,
        };
        unsafe {
            let handler = handlers(path)?
                .into_iter()
                .chain(handlers_of(TEXT)?)
                .find(|handler| {
                    handler
                        .GetName()
                        .ok()
                        .is_some_and(|name| take_string(name) == chosen.id)
                })
                .ok_or_else(|| {
                    Error::Other("The selected application is no longer available".into())
                })?;
            let data = item_at(path)?
                .BindToHandler::<_, windows::Win32::System::Com::IDataObject>(
                    None,
                    &BHID_DataObject,
                )
                .map_err(|e| Error::Other(e.to_string()))?;
            handler
                .Invoke(&data)
                .map_err(|e| Error::Other(e.to_string()))
        }
    }

    pub(super) fn reveal(path: &Path) -> Result<(), Error> {
        let path = path.to_owned();
        sta(move || reveal_in(&path))
    }

    fn reveal_in(path: &Path) -> Result<(), Error> {
        unsafe {
            let item = item_at(path)?;
            let id = SHGetIDListFromObject(&item).map_err(|e| Error::Other(e.to_string()))?;
            let result =
                SHOpenFolderAndSelectItems(id, None, 0).map_err(|e| Error::Other(e.to_string()));
            CoTaskMemFree(Some(id.cast()));
            result
        }
    }

    /// What Explorer is asked for to show the inside of the folder whose shell
    /// path is `folder`. `reveal` can't: it opens the folder above, with this
    /// one marked. Only folders have the verb `explore`, so a program that has
    /// taken the folder's place is never run.
    fn exploring(folder: &[u16]) -> SHELLEXECUTEINFOW {
        SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // The thread ends right after the call, and the app itself tells
            // the person when nothing opened.
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("explore"),
            lpFile: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        }
    }

    /// The verb and the folder [`open_folder`] gives Windows for `path`.
    #[cfg(test)]
    pub(super) fn explored(path: &Path) -> (String, String) {
        let folder = shell_path(path.as_os_str().encode_wide());
        let asked = exploring(&folder);
        // SAFETY: both texts end in a zero and are alive.
        unsafe {
            (
                asked.lpVerb.to_string().unwrap(),
                asked.lpFile.to_string().unwrap(),
            )
        }
    }

    pub(super) fn open_folder(path: &Path) -> Result<(), Error> {
        let folder = shell_path(path.as_os_str().encode_wide());
        sta(move || {
            let mut asked = exploring(&folder);
            // SAFETY: the texts it points to live until the call returns.
            unsafe { ShellExecuteExW(&mut asked) }.map_err(|e| Error::Other(e.to_string()))
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::{NSArray, NSError, NSFileManager, NSString, NSURL};

    pub(super) fn open_folder(path: &Path) -> Result<(), Error> {
        let finder = App {
            id: "/System/Library/CoreServices/Finder.app".into(),
            name: "Finder".into(),
            is_default: true,
        };
        open(path, Some(&finder))
    }

    pub(super) fn is_program(path: &Path) -> Result<bool, String> {
        use std::os::unix::fs::PermissionsExt as _;
        let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 {
            return Ok(true);
        }
        // .command, .tool and .terminal conform to neither of the types below,
        // though Terminal runs them, as it does with other endings the list in
        // `programs` has.
        #[link(name = "UniformTypeIdentifiers", kind = "framework")]
        unsafe extern "C" {
            static UTTypeExecutable: *const objc2::runtime::AnyObject;
            static UTTypeApplication: *const objc2::runtime::AnyObject;
            static UTTypeSourceCode: *const objc2::runtime::AnyObject;
            static UTTypeScript: *const objc2::runtime::AnyObject;
        }
        objc2::rc::autoreleasepool(|_| unsafe {
            let mut kind = None;
            let file = url(path)?;
            file.getResourceValue_forKey_error(&mut kind, objc2_foundation::NSURLContentTypeKey)
                .map_err(|e| e.localizedDescription().to_string())?;
            let kind = kind.ok_or("The file type could not be determined")?;
            // NSURLContentTypeKey returns a UTType, as are the framework's constants.
            let executable: bool = objc2::msg_send![&*kind, conformsToType: &*UTTypeExecutable];
            let application: bool = objc2::msg_send![&*kind, conformsToType: &*UTTypeApplication];
            let source: bool = objc2::msg_send![&*kind, conformsToType: &*UTTypeSourceCode];
            let script: bool = objc2::msg_send![&*kind, conformsToType: &*UTTypeScript];
            // macOS calls every script executable, JavaScript and Python too.
            // Without the execute bit such a file only runs where the app that
            // opens it runs it, and is a text for an editor everywhere else.
            if application || executable && !(source || script) {
                return Ok(true);
            }
            Ok(default_app(&file).is_some_and(|app| programs::runs_as_app(Path::new(&app))))
        })
    }

    fn url(path: &Path) -> Result<Retained<NSURL>, Error> {
        let path = path
            .to_str()
            .ok_or_else(|| Error::Other("The file path is not valid text".into()))?;
        Ok(NSURL::fileURLWithPath(&NSString::from_str(path)))
    }

    /// The path of the app a double click on `file` opens it in.
    fn default_app(file: &NSURL) -> Option<String> {
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(file)?;
        Some(app.path()?.to_string())
    }

    /// The apps that show plain text.
    pub(super) fn editors() -> Result<Vec<App>, Error> {
        #[link(name = "UniformTypeIdentifiers", kind = "framework")]
        unsafe extern "C" {
            static UTTypePlainText: *const objc2::runtime::AnyObject;
        }
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            // SAFETY: macOS 12 and later have the method, which takes a UTType,
            // as the framework's constant is one, and gives an array of URLs.
            let found: Retained<NSArray<NSURL>> = unsafe {
                objc2::msg_send![
                    &*workspace,
                    URLsForApplicationsToOpenContentType: &*UTTypePlainText
                ]
            };
            Ok(listed(&found, None))
        })
    }

    pub(super) fn apps(path: &Path) -> Result<Vec<App>, Error> {
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let file = url(path)?;
            Ok(listed(
                &workspace.URLsForApplicationsToOpenURL(&file),
                default_app(&file).as_deref(),
            ))
        })
    }

    /// The apps at `bundles`, one of them, at the path `default`, the default,
    /// leaving out those that would run the file.
    fn listed(bundles: &NSArray<NSURL>, default: Option<&str>) -> Vec<App> {
        let manager = NSFileManager::defaultManager();
        bundles
            .iter()
            .filter_map(|app| {
                let path = app.path()?;
                let id = path.to_string();
                if programs::runs_as_app(Path::new(&id)) {
                    return None;
                }
                Some(App {
                    is_default: default == Some(id.as_str()),
                    name: manager.displayNameAtPath(&path).to_string(),
                    id,
                })
            })
            .collect()
    }

    type Completion = block2::RcBlock<dyn Fn(*mut NSRunningApplication, *mut NSError)>;

    /// The block macOS runs once it has opened something or knows it can't,
    /// and where its answer arrives.
    fn completion() -> (Completion, std::sync::mpsc::Receiver<Result<(), String>>) {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let block =
            block2::RcBlock::new(move |_: *mut NSRunningApplication, error: *mut NSError| {
                // SAFETY: macOS hands the block an error that lives as long
                // as the call, or null.
                let result = match unsafe { error.as_ref() } {
                    None => Ok(()),
                    Some(error) => Err(error.localizedDescription().to_string()),
                };
                let _ = send.send(result);
            });
        (block, receive)
    }

    pub(super) fn open_app(bundle: &Path) -> std::sync::mpsc::Receiver<Result<(), String>> {
        objc2::rc::autoreleasepool(|_| {
            let (completion, receive) = completion();
            // Without a request the block goes, and the receiver says so.
            if let Ok(bundle) = url(bundle) {
                NSWorkspace::sharedWorkspace()
                    .openApplicationAtURL_configuration_completionHandler(
                        &bundle,
                        &NSWorkspaceOpenConfiguration::configuration(),
                        Some(&completion),
                    );
            }
            receive
        })
    }

    pub(super) fn open(path: &Path, app: Option<&App>) -> Result<(), Error> {
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let file = url(path)?;
            let application = match app {
                Some(app) => url(Path::new(&app.id))?,
                None => workspace
                    .URLForApplicationToOpenURL(&file)
                    .ok_or(Error::NoApplication)?,
            };
            let (completion, receive) = completion();
            workspace.openURLs_withApplicationAtURL_configuration_completionHandler(
                &NSArray::from_retained_slice(&[file]),
                &application,
                &NSWorkspaceOpenConfiguration::configuration(),
                Some(&completion),
            );
            receive
                .recv_timeout(std::time::Duration::from_secs(60))
                .map_err(|e| Error::Other(e.to_string()))?
                .map_err(Error::Other)
        })
    }

    pub(super) fn reveal(path: &Path) -> Result<(), Error> {
        objc2::rc::autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url(path)?]));
            Ok(())
        })
    }
}
