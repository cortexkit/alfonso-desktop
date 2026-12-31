//! The programs CortexKit installs on a Mac need permissions that only the
//! person can give in System Settings. Subconscious says which program needs
//! which permission and where its installed file is; Browser and Computer Use
//! says what macOS allows it now. Subconscious serves this on macOS alone, so
//! elsewhere there is nothing to ask.
//!
//! The client library decodes every reply with closed types. This module keeps
//! what the app holds of them; `check` reads the rows and their states and
//! resolves a press, and `watch` follows which programs wait for a permission.

use std::path::{Path, PathBuf};

mod check;
pub mod mail;
mod request;
mod watch;
pub use check::{
    Calls, Gone, Names, NoFile, Reading, VerifiedRow, check, list, resolve, resolve_pressed,
};
pub use request::{Pair, RequestAnswer, ask_permission};
pub use watch::Feed;

use subc_client_rs::{
    PermissionSetupFeature, PermissionSetupPermission, PermissionSetupProgram,
    PermissionSetupResolveReply,
};

/// The installed file of a program, as Subconscious verified it for one press
/// of the person's. It is offered only while the file at the path is still
/// that very file. A program that is installed as a macOS app is offered as
/// the whole app, because macOS lists the app and not the file inside it.
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedFile {
    path: PathBuf,
    /// The folder of the app the program lies in.
    app: Option<PathBuf>,
    device: u64,
    inode: u64,
    modified: (i64, u32),
    changed: (i64, u32),
}

impl VerifiedFile {
    pub fn of(reply: &PermissionSetupResolveReply) -> Self {
        Self {
            path: reply.path.clone(),
            app: app_around(&reply.path).map(Path::to_owned),
            device: reply.device,
            inode: reply.inode,
            modified: (reply.mtime_sec, reply.mtime_nsec),
            changed: (reply.ctime_sec, reply.ctime_nsec),
        }
    }

    /// The path to give to macOS, the program's file or its app, if that file
    /// is still the verified one. It looks at the records on disk and follows
    /// no link, so it is quick enough to run in the moment a drag starts. Ask
    /// again right before each use.
    pub fn path_now(&self) -> Option<&Path> {
        self.stands()
            .then_some(self.app.as_deref().unwrap_or(&self.path))
    }

    /// The name macOS lists the program by when it is installed as an app: the
    /// app's own, "CortexKit" for `CortexKit.app`.
    fn app_name(&self) -> Option<&str> {
        self.app.as_deref()?.file_stem()?.to_str()
    }

    /// What macOS's lists call `program`, whose file this is: its app's name,
    /// or its file's.
    pub fn listed_as(&self, program: PermissionSetupProgram) -> &str {
        self.app_name().unwrap_or_else(|| program.as_str())
    }

    #[cfg(unix)]
    fn stands(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let Ok(found) = std::fs::symlink_metadata(&self.path) else {
            return false;
        };
        let time = |sec: i64, nsec: i64| u32::try_from(nsec).ok().map(|nsec| (sec, nsec));
        let app_is_a_folder = self
            .app
            .as_ref()
            .is_none_or(|app| std::fs::symlink_metadata(app).is_ok_and(|found| found.is_dir()));
        app_is_a_folder
            && found.file_type().is_file()
            && (found.dev(), found.ino()) == (self.device, self.inode)
            && time(found.mtime(), found.mtime_nsec()) == Some(self.modified)
            && time(found.ctime(), found.ctime_nsec()) == Some(self.changed)
    }

    /// No other system keeps such a permission list, so no file is offered.
    #[cfg(not(unix))]
    fn stands(&self) -> bool {
        false
    }
}

/// The folder of the macOS app whose program is the file at `path`, which has
/// its links resolved: `/…/CortexKit.app` for
/// `/…/CortexKit.app/Contents/MacOS/ck-basal`.
fn app_around(path: &Path) -> Option<&Path> {
    let programs = path.parent()?;
    let contents = programs.parent()?;
    let app = contents.parent()?;
    (programs.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app")
        .then_some(app)
}

impl std::fmt::Debug for VerifiedFile {
    /// Without the path, which names the person's home folder.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedFile").finish_non_exhaustive()
    }
}

/// What a press of Open System Settings hands to the card that stands beside
/// that list: which permission it is for, and the program's installed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub feature: PermissionSetupFeature,
    pub permission: PermissionSetupPermission,
    pub program: PermissionSetupProgram,
    pub file: VerifiedFile,
}

impl Handoff {
    /// What the program is called in macOS's list: its app's name, or its
    /// file's.
    pub fn name(&self) -> &str {
        self.file.listed_as(self.program)
    }

    /// Whether macOS gets a whole app and not a single file.
    pub fn is_app(&self) -> bool {
        self.file.app.is_some()
    }
}

/// Whether macOS takes a program's file dropped into the list of
/// `permission`. A program gets into the lists of personal data only by asking
/// macOS itself, so those take none.
pub fn takes_file(permission: PermissionSetupPermission) -> bool {
    use PermissionSetupPermission as P;
    match permission {
        P::Accessibility | P::ScreenRecording | P::InputMonitoring | P::FullDiskAccess => true,
        P::Calendars | P::Reminders | P::Contacts => false,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use subc_client_rs::{PermissionSetupFileIdentity, PermissionSetupInstallId};

    use super::*;

    /// A program's file in a new folder of its own.
    fn program(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("alfonso-program-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let path = dir.join("ck-cerebellum");
        fs::write(&path, "program").unwrap();
        path
    }

    fn verified(path: &Path) -> VerifiedFile {
        let found = fs::symlink_metadata(path).unwrap();
        VerifiedFile::of(
            &PermissionSetupResolveReply::new(
                PermissionSetupInstallId::new("i1").unwrap(),
                PermissionSetupProgram::Cerebellum,
                path.to_owned(),
                "a".repeat(64),
                PermissionSetupFileIdentity {
                    device: found.dev(),
                    inode: found.ino(),
                    mtime_sec: found.mtime(),
                    mtime_nsec: found.mtime_nsec() as u32,
                    ctime_sec: found.ctime(),
                    ctime_nsec: found.ctime_nsec() as u32,
                },
            )
            .unwrap(),
        )
    }

    #[test]
    fn a_file_is_offered_only_while_it_is_the_verified_one() {
        let path = program("replaced");
        let file = verified(&path);
        assert_eq!(file.path_now(), Some(path.as_path()));
        assert!(!format!("{file:?}").contains("cerebellum"));

        // Another file with the same bytes, in the same place.
        let other = path.with_file_name("other");
        fs::write(&other, "program").unwrap();
        fs::rename(&other, &path).unwrap();
        assert_eq!(file.path_now(), None);

        // A link to the verified file isn't that file.
        let file = verified(&path);
        fs::rename(&path, &other).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert_eq!(file.path_now(), None);

        fs::remove_file(&path).unwrap();
        assert_eq!(file.path_now(), None);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_program_inside_an_app_is_offered_as_the_app() {
        let plain = program("in-app");
        let dir = plain.parent().unwrap();
        let app = dir.join("CortexKit.app");
        let programs = app.join("Contents/MacOS");
        fs::create_dir_all(&programs).unwrap();
        let path = programs.join("ck-cerebellum");
        fs::rename(&plain, &path).unwrap();
        let file = verified(&path);
        assert_eq!(file.path_now(), Some(app.as_path()));

        // A link in the app's place could lead to another app around the
        // same file.
        let moved = dir.join("Moved.app");
        fs::rename(&app, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &app).unwrap();
        assert_eq!(file.path_now(), None);
        fs::remove_file(&app).unwrap();
        fs::rename(&moved, &app).unwrap();
        assert_eq!(file.path_now(), Some(app.as_path()));

        // Another program in the app is no longer what was verified.
        fs::write(dir.join("other"), "program").unwrap();
        fs::rename(dir.join("other"), &path).unwrap();
        assert_eq!(file.path_now(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_program_in_its_place_in_an_app_has_an_app() {
        for (path, app) in [
            (
                "/bin/Agent Foundational Toolkit.app/Contents/MacOS/ck-aft",
                Some("/bin/Agent Foundational Toolkit.app"),
            ),
            ("/bin/ck-aft", None),
            (
                "/bin/Agent Foundational Toolkit.app/Contents/Helpers/ck-aft",
                None,
            ),
            (
                "/bin/Agent Foundational Toolkit.app/Contents/MacOS/more/ck-aft",
                None,
            ),
            (
                "/bin/Agent Foundational Toolkit/Contents/MacOS/ck-aft",
                None,
            ),
            ("/Contents/MacOS/ck-aft", None),
            ("ck-aft", None),
        ] {
            assert_eq!(app_around(Path::new(path)), app.map(Path::new), "{path}");
        }
    }

    #[test]
    fn a_file_written_again_in_place_is_not_offered() {
        let path = program("rewritten");
        let file = verified(&path);
        // The times alone tell it apart: same place, same file number.
        let written = fs::File::options().write(true).open(&path).unwrap();
        written
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        assert_eq!(file.path_now(), None);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
