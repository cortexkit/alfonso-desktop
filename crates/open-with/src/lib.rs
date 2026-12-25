//! Native application associations. Call these functions on a background thread.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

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
    /// Opens a non-program file in `app`, or in the default app if absent.
    pub fn open(&self, path: &Path, app: Option<&App>) -> Result<(), Error> {
        check_can_open(path)?;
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

fn check_can_open(path: &Path) -> Result<(), Error> {
    if platform::is_program(path).map_err(Error::Other)? {
        return Err(Error::Other(PROGRAM_REFUSAL.into()));
    }
    Ok(())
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

/// Finds the apps the computer can use to open a non-program file.
pub fn apps(path: &Path) -> Result<Vec<App>, Error> {
    check_can_open(path)?;
    static CACHE: OnceLock<Mutex<HashMap<std::ffi::OsString, Vec<App>>>> = OnceLock::new();
    let key = path
        .extension()
        .unwrap_or_default()
        .to_os_string()
        .to_ascii_lowercase();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(apps) = cache
        .lock()
        .map_err(|e| Error::Other(e.to_string()))?
        .get(&key)
    {
        return Ok(apps.clone());
    }
    let apps = platform::apps(path)?;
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
        if gio::content_type_is_a(&kind, "application/x-desktop") {
            return Ok(true);
        }
        // GLib's gio/tests/contenttype.c explicitly counts text/plain as potentially executable.
        // Text documents only run directly when their mode permits it; launchers do not need that bit.
        let text = gio::content_type_is_a(&kind, "text/plain");
        Ok(gio::content_type_can_be_executable(&kind)
            && (!text || metadata.permissions().mode() & 0o111 != 0))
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

    pub(super) fn apps(path: &Path) -> Result<Vec<App>, Error> {
        let kind = content_type(path);
        let default = gio::AppInfo::default_for_type(&kind, false);
        Ok(gio::AppInfo::all_for_type(&kind)
            .into_iter()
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

    #[cfg(target_os = "windows")]
    #[test]
    fn reader_file_program_guard() {
        let folder = program_test_folder();
        for extension in ["bat", "js", "exe"] {
            let path = folder.join(format!("program.{extension}"));
            std::fs::write(&path, b"sample").unwrap();
            assert_program_refused(&path);
        }
        for extension in ["md", "png", "pdf"] {
            let path = folder.join(format!("document.{extension}"));
            std::fs::write(&path, b"sample").unwrap();
            assert_eq!(check_can_open(&path), Ok(()));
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
        assert_eq!(check_can_open(&script), Ok(()));
        let desktop = folder.join("launcher.desktop");
        std::fs::write(&desktop, b"[Desktop Entry]\nType=Application\nExec=false\n").unwrap();
        std::fs::set_permissions(&desktop, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_program_refused(&desktop);
        let markdown = folder.join("notes.md");
        std::fs::write(&markdown, b"# Notes\n").unwrap();
        std::fs::set_permissions(&markdown, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(check_can_open(&markdown), Ok(()));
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
        for extension in ["command", "tool", "terminal"] {
            let path = folder.join(format!("program.{extension}"));
            std::fs::write(&path, b"sample").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_program_refused(&path);
        }
        let markdown = folder.join("notes.md");
        std::fs::write(&markdown, b"# Notes\n").unwrap();
        std::fs::set_permissions(&markdown, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(check_can_open(&markdown), Ok(()));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn program_test_folder() -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("alfonso-program-guard-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn assert_program_refused(path: &Path) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        assert_eq!(
            check_can_open(path).unwrap_err(),
            Error::Other(PROGRAM_REFUSAL.into())
        );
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
        assert_eq!(
            opener.open(path, None).unwrap_err(),
            Error::Other(PROGRAM_REFUSAL.into())
        );
        assert_eq!(
            opener.open(path, Some(&app)).unwrap_err(),
            Error::Other(PROGRAM_REFUSAL.into())
        );
        assert_eq!(
            apps(path).unwrap_err(),
            Error::Other(PROGRAM_REFUSAL.into())
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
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
            UI::Shell::*,
        },
        core::{PCWSTR, PWSTR},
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
        Ok(unsafe { AssocIsDangerous(PCWSTR(extension.as_ptr())).as_bool() })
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
        let extension = wide(std::ffi::OsStr::new(&extension));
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
        unsafe {
            let mut len = 0;
            let _ = AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_FRIENDLYAPPNAME,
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
                ASSOCSTR_FRIENDLYAPPNAME,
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

    fn apps_in(path: &Path) -> Result<Vec<App>, Error> {
        let default = default_name(path);
        let mut apps = Vec::new();
        let mut recommended = None;
        for handler in handlers(path)? {
            unsafe {
                if recommended.is_none() && handler.IsRecommended().0 == 0 {
                    recommended = Some(apps.len());
                }
                apps.push(App {
                    id: take_string(handler.GetName().map_err(|e| Error::Other(e.to_string()))?),
                    name: take_string(
                        handler
                            .GetUIName()
                            .map_err(|e| Error::Other(e.to_string()))?,
                    ),
                    is_default: false,
                });
            }
        }
        let index = default
            .and_then(|name| apps.iter().position(|app| app.name == name))
            .or(recommended);
        if let Some(index) = index {
            apps[index].is_default = true;
        }
        Ok(apps)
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
                .find(|handler| {
                    handler
                        .GetName()
                        .ok()
                        .is_some_and(|name| take_string(name) == chosen.id)
                })
                .ok_or_else(|| {
                    Error::Other("The selected application is no longer available".into())
                })?;
            let path = wide(path.as_os_str());
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)
                .map_err(|e| Error::Other(e.to_string()))?;
            let data = item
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
        let path = wide(path.as_os_str());
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)
                .map_err(|e| Error::Other(e.to_string()))?;
            let id = SHGetIDListFromObject(&item).map_err(|e| Error::Other(e.to_string()))?;
            let result =
                SHOpenFolderAndSelectItems(id, None, 0).map_err(|e| Error::Other(e.to_string()));
            CoTaskMemFree(Some(id.cast()));
            result
        }
    }

    pub(super) fn open_folder(path: &Path) -> Result<(), Error> {
        // With no selection, Explorer opens the supplied folder itself.
        reveal(path)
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
        // Checked with UniformTypeIdentifiers' UTType(filenameExtension:): .command/.tool
        // are com.apple.terminal.shell-script; .terminal is com.apple.terminal.settings.
        // None conforms to public.executable or com.apple.application, but Terminal runs them.
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "command" | "tool" | "terminal"
                )
            })
        {
            return Ok(true);
        }
        #[link(name = "UniformTypeIdentifiers", kind = "framework")]
        unsafe extern "C" {
            static UTTypeExecutable: *const objc2::runtime::AnyObject;
            static UTTypeApplication: *const objc2::runtime::AnyObject;
        }
        objc2::rc::autoreleasepool(|_| unsafe {
            let mut kind = None;
            url(path)?
                .getResourceValue_forKey_error(&mut kind, objc2_foundation::NSURLContentTypeKey)
                .map_err(|e| e.localizedDescription().to_string())?;
            let kind = kind.ok_or("The file type could not be determined")?;
            // NSURLContentTypeKey returns a UTType, as are the framework's two constants.
            let executable: bool = objc2::msg_send![&*kind, conformsToType: &*UTTypeExecutable];
            let application: bool = objc2::msg_send![&*kind, conformsToType: &*UTTypeApplication];
            Ok(executable || application)
        })
    }

    fn url(path: &Path) -> Result<Retained<NSURL>, Error> {
        let path = path
            .to_str()
            .ok_or_else(|| Error::Other("The file path is not valid text".into()))?;
        Ok(NSURL::fileURLWithPath(&NSString::from_str(path)))
    }

    pub(super) fn apps(path: &Path) -> Result<Vec<App>, Error> {
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let file = url(path)?;
            let default = workspace
                .URLForApplicationToOpenURL(&file)
                .and_then(|app| app.path())
                .map(|path| path.to_string());
            let manager = NSFileManager::defaultManager();
            Ok(workspace
                .URLsForApplicationsToOpenURL(&file)
                .iter()
                .filter_map(|app| {
                    let path = app.path()?;
                    let id = path.to_string();
                    Some(App {
                        is_default: default.as_ref() == Some(&id),
                        name: manager.displayNameAtPath(&path).to_string(),
                        id,
                    })
                })
                .collect())
        })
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
