//! One copy of Alfonso runs at a time for each user. A second copy never opens
//! its own windows over the same saved views: one started by hand while the
//! app runs, or by the Windows and Linux launcher while the daemon is starting
//! one too. It waits a few seconds, since a copy that is closing for an update
//! holds the lock a moment longer ([`claim_with_patience`]), and then exits. It
//! tells the running copy nothing, since nothing may pass from one process
//! into the app.
//!
//! The running copy holds an exclusive lock on a file for as long as it
//! lives. The system drops the lock when the process ends, however it ends,
//! so a crash leaves nothing behind to clear.
//!
//! The lock's folder comes from the system's own records, never from the
//! environment: a copy the daemon starts inherits the daemon's environment,
//! one started by hand inherits the shell's, and if `HOME` or
//! `XDG_CONFIG_HOME` differed between them they would take different locks
//! and both run. On macOS and Linux the home folder is read from the user
//! database. On Windows it is the profile folder the registry records for
//! the process's user: the known-folder call can't be used, since it follows
//! `USERPROFILE`. On macOS the file is named after the app's bundle id, so a
//! development build and a release can run side by side.
//!
//! The same build is also packed as "Alfonso Setup", the small program a
//! person downloads first to set CortexKit up ([`is_setup_program`]). It
//! keeps its lock and its log in folders of its own, so it runs beside the
//! regular app and leaves that app's folders alone, not even making them.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

use crate::doctor::inputs::System;

pub use platform::bundle_id;

/// The lock file's name where no bundle id names it.
const LOCK: &str = "running.lock";

// The review bundle can show the person's live pages without changing them.
const REVIEW_BUNDLE_ID: &str = "dev.cortexkit.alfonso.review";

/// Whether this program is running in the macOS review bundle. On Windows and
/// Linux there is no bundle identifier, so this is always false.
pub fn is_review_copy() -> bool {
    is_review_bundle(platform::bundle_id().as_deref())
}

fn is_review_bundle(id: Option<&str>) -> bool {
    id == Some(REVIEW_BUNDLE_ID)
}

/// What `script/bundle.sh --setup` and the release archives name the setup
/// program. Changing one here without the packing scripts makes the packed
/// setup program run as the regular app.
const SETUP_BUNDLE_ID: &str = "io.cortexkit.alfonso.setup";
/// How the setup program's name begins on Windows, with what may stand between
/// the two words: `Alfonso Setup.exe` in a ZIP, and a download that is the
/// program itself, such as `alfonso-setup-windows-x64 (1).exe`.
const SETUP_WORDS_WINDOWS: [&str; 2] = ["alfonso", "setup"];
const SETUP_PROGRAM_LINUX: &str = "alfonso-setup";

/// The regular app's name, and the setup program's. Each names that
/// program's windows and the folders of its lock and its log.
pub const APP_NAME: &str = "Alfonso";
pub const SETUP_NAME: &str = "Alfonso Setup";

/// Whether this process is the setup program: the same build as the regular
/// app under another name. Only how it is packed says so, never an argument, the environment or a setting:
/// the bundle's identifier on macOS, and on Windows and Linux the program's
/// own file name once links to it are followed.
pub fn is_setup_program() -> bool {
    static SETUP: OnceLock<bool> = OnceLock::new();
    *SETUP.get_or_init(|| {
        let program = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .ok()
            .and_then(|path| Some(path.file_name()?.to_str()?.to_owned()));
        let system = if cfg!(target_os = "macos") {
            System::MacOs
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        };
        names_setup_program(system, platform::bundle_id().as_deref(), program.as_deref())
    })
}

/// [`is_setup_program`] for a program packed on `system` with this bundle
/// identifier and file name. On macOS and Linux exactly the packed name
/// counts: one that only starts like it is some other program. On Windows the
/// download can be the program itself, whose name says the system too and gets
/// a number from the browser the second time. The regular app is never called
/// that, and the setup program can do less than it.
fn names_setup_program(system: System, bundle: Option<&str>, program: Option<&str>) -> bool {
    match system {
        System::MacOs => bundle == Some(SETUP_BUNDLE_ID),
        System::Windows => program.is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            let mut words = name.split(|c: char| !c.is_ascii_alphanumeric());
            name.ends_with(".exe")
                && SETUP_WORDS_WINDOWS
                    .iter()
                    .all(|word| words.next() == Some(word))
        }),
        System::Linux => program == Some(SETUP_PROGRAM_LINUX),
    }
}

/// The folder a program keeps its lock in, and its log.
fn folder_name(setup: bool) -> &'static str {
    if setup { SETUP_NAME } else { APP_NAME }
}

/// Where this copy writes its log file: the system's own folder for app
/// logs, named like the lock, so a test copy with another bundle id keeps its
/// own log and never sets aside the person's. `None` where no folder is known.
pub fn log_file() -> Option<PathBuf> {
    let setup = is_setup_program();
    let name = platform::bundle_id()
        .unwrap_or_else(|| if setup { "alfonso-setup" } else { "alfonso" }.to_string());
    let folder = folder_name(setup);
    let dir = if cfg!(target_os = "macos") {
        dirs::home_dir()?.join("Library").join("Logs").join(folder)
    } else if cfg!(windows) {
        dirs::data_local_dir()?.join(folder).join("Logs")
    } else {
        dirs::state_dir()
            .or_else(dirs::data_local_dir)?
            .join(folder)
            .join("logs")
    };
    Some(dir.join(format!("{name}.log")))
}

/// The lock in the per-user configuration directory, named for the bundle
/// if there is one, or `running.lock` otherwise.
pub fn lock_place() -> Option<(PathBuf, String)> {
    let name = platform::bundle_id().map_or_else(|| LOCK.to_string(), |id| format!("{id}.lock"));
    Some((lock_dir()?, name))
}

/// The per-user lock directory, independent of the environment. The setup
/// program's is its own: claiming a lock makes its folder, and the setup
/// program must not make the one the regular app saves its files in.
fn lock_dir() -> Option<PathBuf> {
    Some(platform::config_dir()?.join(folder_name(is_setup_program())))
}

/// The app's settings and account store, resolved by the OS config-folder
/// rules. Only the regular app may use it.
pub fn desktop_config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("Alfonso"))
}

#[cfg(test)]
#[test]
fn desktop_settings_use_the_alfonso_folder() {
    let system = dirs::config_dir().expect("a configuration directory for the test user");
    assert_eq!(desktop_config_dir().unwrap(), system.join("Alfonso"));
}

/// What claiming the lock found.
#[derive(Debug)]
pub enum Claim {
    /// This copy holds the lock until the file is dropped.
    Held(File),
    /// Another copy holds it.
    Taken,
    /// The lock couldn't be tried, for this reason. The app runs anyway: a
    /// folder it can't write is no reason to keep the person out.
    Untried(std::io::Error),
}

/// Tries to claim the running copy's lock, file `name` in `dir`, creating
/// the folder if it isn't there yet.
pub fn claim(dir: &Path, name: &str) -> Claim {
    let file = std::fs::create_dir_all(dir).and_then(|()| {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(name))
    });
    let file = match file {
        Ok(file) => file,
        Err(error) => return Claim::Untried(error),
    };
    match file.try_lock() {
        Ok(()) => Claim::Held(file),
        Err(std::fs::TryLockError::WouldBlock) => Claim::Taken,
        Err(std::fs::TryLockError::Error(error)) => Claim::Untried(error),
    }
}

/// How long a start tries for a lock another copy holds, and the pause between
/// two tries. The copy an update closes lets go well within it.
const PATIENCE: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(100);

/// Tries `claim` again after each `pause` while another copy holds the lock,
/// for five seconds at most. Any other answer ends the wait at once.
pub fn claim_with_patience(
    mut claim: impl FnMut() -> Claim,
    mut pause: impl FnMut(Duration),
) -> Claim {
    let mut waited = Duration::ZERO;
    loop {
        match claim() {
            Claim::Taken if waited < PATIENCE => {
                pause(PAUSE);
                waited += PAUSE;
            }
            settled => return settled,
        }
    }
}

#[cfg(unix)]
mod platform {
    use std::{ffi::CStr, os::unix::ffi::OsStrExt as _, path::PathBuf};

    /// The user's home folder as the user database records it.
    fn home() -> Option<PathBuf> {
        let mut record: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let mut buffer = vec![0 as libc::c_char; 16 * 1024];
        let status = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &mut record,
                buffer.as_mut_ptr(),
                buffer.len(),
                &mut found,
            )
        };
        if status != 0 || found.is_null() || record.pw_dir.is_null() {
            return None;
        }
        let dir = unsafe { CStr::from_ptr(record.pw_dir) };
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(dir.to_bytes())))
    }

    /// The platform's configuration folder under the recorded home.
    pub fn config_dir() -> Option<PathBuf> {
        let home = home()?;
        Some(if cfg!(target_os = "macos") {
            home.join("Library").join("Application Support")
        } else {
            home.join(".config")
        })
    }

    /// The running bundle's id, on macOS, when the app runs from a bundle.
    #[cfg(target_os = "macos")]
    pub fn bundle_id() -> Option<String> {
        use std::ffi::c_void;
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFBundleGetMainBundle() -> *const c_void;
            fn CFBundleGetIdentifier(bundle: *const c_void) -> *const c_void;
            fn CFStringGetCString(
                string: *const c_void,
                buffer: *mut libc::c_char,
                size: isize,
                encoding: u32,
            ) -> u8;
        }
        let bundle = unsafe { CFBundleGetMainBundle() };
        if bundle.is_null() {
            return None;
        }
        let id = unsafe { CFBundleGetIdentifier(bundle) };
        if id.is_null() {
            return None;
        }
        let mut buffer = [0 as libc::c_char; 256];
        // kCFStringEncodingUTF8.
        let read = unsafe {
            CFStringGetCString(id, buffer.as_mut_ptr(), buffer.len() as isize, 0x0800_0100)
        };
        (read != 0).then(|| {
            unsafe { CStr::from_ptr(buffer.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn bundle_id() -> Option<String> {
        None
    }
}

#[cfg(windows)]
mod platform {
    use std::path::PathBuf;

    /// The roaming application data folder under the profile folder the
    /// registry records for this user, which no environment variable
    /// changes. Where the registry can't be read, there is no lock, and the
    /// app runs as if no other copy did.
    pub fn config_dir() -> Option<PathBuf> {
        match subc_os::profile_dir() {
            Ok(profile) => Some(profile.join("AppData").join("Roaming")),
            Err(error) => {
                log_line!("instance: the profile folder couldn't be read: {error}");
                None
            }
        }
    }

    pub fn bundle_id() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Claim, claim, claim_with_patience, folder_name, is_review_bundle, names_setup_program,
    };
    use crate::doctor::inputs::System;
    use std::{cell::Cell, time::Duration};

    /// Waits for a lock the other copy lets go of after `free_at`, on a clock
    /// that only the pauses move. Returns the answer, when it came and how
    /// often the lock was tried.
    fn waited_for(free_at: Duration) -> (Claim, Duration, usize) {
        let (now, tries) = (Cell::new(Duration::ZERO), Cell::new(0));
        let answer = claim_with_patience(
            || {
                tries.set(tries.get() + 1);
                if now.get() < free_at {
                    Claim::Taken
                } else {
                    Claim::Held(std::fs::File::open(std::env::current_exe().unwrap()).unwrap())
                }
            },
            |pause| now.set(now.get() + pause),
        );
        (answer, now.get(), tries.get())
    }

    #[test]
    fn a_lock_let_go_within_five_seconds_is_taken_over() {
        for millis in [0, 300, 4_900, 5_000] {
            let free_at = Duration::from_millis(millis);
            let (answer, at, _) = waited_for(free_at);
            assert!(matches!(answer, Claim::Held(_)), "{free_at:?}: {answer:?}");
            assert_eq!(at, free_at, "it was taken as soon as it was free");
        }
    }

    #[test]
    fn a_lock_never_let_go_is_given_up_after_five_seconds() {
        let (answer, at, tries) = waited_for(Duration::MAX);
        assert!(matches!(answer, Claim::Taken), "{answer:?}");
        assert_eq!((at, tries), (Duration::from_secs(5), 51));
    }

    #[test]
    fn a_lock_that_cannot_be_tried_is_not_waited_for() {
        let answer = claim_with_patience(
            || Claim::Untried(std::io::Error::other("no folder")),
            |_| panic!("waited for a lock that can't be tried"),
        );
        assert!(matches!(answer, Claim::Untried(_)), "{answer:?}");
    }

    #[test]
    fn only_the_packed_names_mark_the_setup_program_on_each_system() {
        let bundle = "io.cortexkit.alfonso.setup";
        assert!(names_setup_program(System::MacOs, Some(bundle), None));
        for name in [
            "Alfonso Setup.exe",
            "ALFONSO SETUP.EXE",
            "Alfonso Setup (1).exe",
            "alfonso-setup-windows-x64.exe",
            "alfonso-setup-windows-arm64 (2).exe",
            "Alfonso.Setup.exe",
        ] {
            assert!(
                names_setup_program(System::Windows, None, Some(name)),
                "{name:?}"
            );
        }
        assert!(names_setup_program(
            System::Linux,
            None,
            Some("alfonso-setup")
        ));

        for id in [
            None,
            Some(""),
            Some("io.cortexkit.alfonso.desktop"),
            Some("io.cortexkit.alfonso.setup.x"),
            Some("io.cortexkit.alfonso.setu"),
            Some("IO.CORTEXKIT.ALFONSO.SETUP"),
            Some("x.io.cortexkit.alfonso.setup"),
            Some("dev.cortexkit.alfonso"),
        ] {
            // The file's name means nothing on macOS.
            assert!(
                !names_setup_program(System::MacOs, id, Some("alfonso-setup")),
                "{id:?}"
            );
        }
        for name in [
            None,
            Some(""),
            Some("Alfonso.exe"),
            Some("Alfonso Setup"),
            Some("Alfonso Setup.exe.old"),
            Some("alfonso-setup"),
            Some("alfonsosetup.exe"),
            Some("Alfonso Setups.exe"),
            Some("My Alfonso Setup.exe"),
            Some("alfonso-desktop.exe"),
        ] {
            assert!(
                !names_setup_program(System::Windows, Some(bundle), name),
                "{name:?}"
            );
        }
        for name in [
            None,
            Some(""),
            Some("alfonso"),
            Some("alfonso-desktop"),
            Some("alfonso-setup-old"),
            Some("Alfonso-Setup"),
            Some("my-alfonso-setup"),
            Some("Alfonso Setup.exe"),
        ] {
            assert!(
                !names_setup_program(System::Linux, Some(bundle), name),
                "{name:?}"
            );
        }
        // These tests' own program is neither packed name.
        assert!(!super::is_setup_program());
    }

    #[test]
    fn the_setup_program_keeps_its_lock_and_log_out_of_the_regular_apps_folders() {
        assert_eq!(folder_name(false), "Alfonso");
        assert_eq!(folder_name(true), "Alfonso Setup");
        let (dir, _) = super::lock_place().expect("a lock directory for the test user");
        assert!(dir.ends_with("Alfonso"), "{dir:?}");
        // Claiming a lock makes the folder it is in, and only that one.
        let root = std::env::temp_dir().join(format!("alfonso-setup-lock-{}", std::process::id()));
        let held = claim(&root.join(folder_name(true)), "running.lock");
        assert!(matches!(held, Claim::Held(_)), "{held:?}");
        assert!(!root.join(folder_name(false)).exists());
        // The regular app's own lock is still free.
        let regular = claim(&root.join(folder_name(false)), "running.lock");
        assert!(matches!(regular, Claim::Held(_)), "{regular:?}");
        drop((held, regular));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_review_bundle_identifier_marks_a_review_copy() {
        assert!(is_review_bundle(Some("dev.cortexkit.alfonso.review")));
        assert!(!is_review_bundle(Some("dev.cortexkit.alfonso")));
        assert!(!is_review_bundle(Some(
            "dev.cortexkit.alfonso.review.other"
        )));
        assert!(!is_review_bundle(None));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_platform_without_bundles_is_never_a_review_copy() {
        assert!(!super::is_review_copy());
    }

    #[test]
    fn a_second_copy_finds_the_lock_taken_until_the_first_lets_go() {
        let dir = std::env::temp_dir().join(format!("alfonso-instance-{}", std::process::id()));
        let first = claim(&dir, "running.lock");
        assert!(matches!(first, Claim::Held(_)), "{first:?}");
        assert!(matches!(claim(&dir, "running.lock"), Claim::Taken));
        drop(first);
        // Another test starting a process forks this one, and the child holds
        // a copy of the lock file's descriptor until it runs its program, so
        // the lock can outlive `first` by that moment. Within two seconds it
        // must be free.
        let freed = (0..100).any(|_| {
            let held = matches!(claim(&dir, "running.lock"), Claim::Held(_));
            if !held {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            held
        });
        assert!(freed, "the lock outlived its copy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Prints the lock's place, for a copy of the tests started by
    /// `the_lock_stays_put_whatever_the_environment_says`.
    #[test]
    #[ignore = "run only by another test, as a child process"]
    fn print_lock_place() {
        println!("lock place: {:?}", super::lock_place());
    }

    /// Two copies started with different environments must take the same
    /// lock, or both would run. This starts the tests again as a child whose
    /// home and profile variables all point somewhere else, and compares the
    /// lock's place there with its place here.
    #[test]
    fn the_lock_stays_put_whatever_the_environment_says() {
        let place = |hostile: bool| {
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command.args([
                "--exact",
                "instance::tests::print_lock_place",
                "--ignored",
                "--nocapture",
            ]);
            if hostile {
                let elsewhere = std::env::temp_dir().join("alfonso-elsewhere");
                for name in [
                    "HOME",
                    "XDG_CONFIG_HOME",
                    "USERPROFILE",
                    "APPDATA",
                    "LOCALAPPDATA",
                    "HOMEDRIVE",
                    "HOMEPATH",
                ] {
                    command.env(name, &elsewhere);
                }
            }
            let output = command.output().unwrap();
            let printed = String::from_utf8_lossy(&output.stdout).into_owned();
            printed
                .lines()
                .find_map(|line| line.strip_prefix("lock place: "))
                .map(str::to_string)
                .unwrap_or_else(|| panic!("the child printed no lock place: {printed}"))
        };
        let here = place(false);
        assert!(here.starts_with("Some("), "no lock place here: {here}");
        assert_eq!(place(true), here, "the environment moved the lock");
    }
}
