#[cfg(target_os = "linux")]
use alfonso_core::start_check::{
    CannotStart, DriverTrouble, Missing, PACKAGE_MISSING_EXIT, WindowSystem, can_start_line,
};

#[cfg(target_os = "linux")]
pub fn disable_dumps() {
    // Keep this first in `run` so a same-user process cannot attach while the
    // app is starting threads or initializing libraries.
    let zero: libc::c_ulong = 0;
    // SAFETY: PR_SET_DUMPABLE takes an integer flag, not a pointer. Pass all
    // four variadic arguments as unsigned long, the width prctl expects.
    let result = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, zero, zero, zero, zero) };
    if result != 0 {
        eprintln!(
            "Could not disable process dumps (PR_SET_DUMPABLE): {}",
            std::io::Error::last_os_error()
        );
        std::process::exit(1);
    }
}

/// Subconscious starts the app from a copy in memory. Linux then names the
/// process after a file descriptor, "3" for instance, and neither a list of
/// processes nor `pkill` finds Alfonso by its name.
#[cfg(target_os = "linux")]
pub fn name_process() {
    // The most Linux keeps: 15 bytes.
    let name = c"alfonso-desktop";
    // SAFETY: PR_SET_NAME reads a C string that outlives the call. A refusal
    // leaves the old name, which harms nothing.
    unsafe { libc::prctl(libc::PR_SET_NAME, name.as_ptr()) };
}

/// Rust closes in a child what the app opened itself, but not what the app was
/// started with: a terminal, a desktop or a test runner can leave files open
/// for every program that comes after it. No program that the app starts gets
/// them, and least of all the PDF renderer, which reads documents from
/// strangers. It closes nothing here: what is open is only marked to be closed
/// in a program that is started.
#[cfg(target_os = "linux")]
pub fn pass_no_open_files_on() {
    // SAFETY: The call takes numbers alone and leaves every file open. A system
    // older than Linux 5.11 doesn't know it, and the app runs there as before.
    unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3 as libc::c_uint,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        );
    }
}

#[cfg(target_os = "linux")]
pub fn exit_for_vulkan_error(error: rune::LinuxVulkanDirectError) -> ! {
    vulkan_failure(program(), error).exit()
}

/// Ends the program with a notice when the system lacks something a window
/// needs. Called before the window library or Rune's window code runs: they
/// report less, and some of the libraries only once a window is open. Rune
/// must already be set to use the system's Vulkan drivers directly.
#[cfg(target_os = "linux")]
pub fn check() {
    if let Err(stop) = look() {
        // First, because the notice can take two seconds.
        print_line(&stop.said.line());
        stop.failure(program()).exit();
    }
}

/// The same check alone, for a program that asks before it opens Alfonso:
/// one line on standard error and the exit code. No window, notice or log.
#[cfg(target_os = "linux")]
pub fn check_only() -> ! {
    if let Err(error) = rune::use_linux_vulkan_without_loader() {
        exit_for_vulkan_error(error);
    }
    let (line, code) = match look() {
        Ok(display) => (can_start_line(display), 0),
        Err(stop) => (stop.said.line(), stop.code),
    };
    print_line(&line);
    std::process::exit(code)
}

/// `eprintln!` would panic when nobody reads the other end any more.
#[cfg(target_os = "linux")]
fn print_line(line: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Why this system can't show Alfonso's window.
#[cfg(target_os = "linux")]
struct Stop {
    said: CannotStart,
    code: i32,
    /// The errors of the system's loader and of Rune, for the log only.
    details: Vec<String>,
}

#[cfg(target_os = "linux")]
impl Stop {
    fn failure(&self, program: &'static str) -> StartFailure {
        StartFailure {
            program,
            message: self.said.notice(),
            log: Some(format!("{} ({})", self.said.log(), self.details.join("; "))),
            code: self.code,
        }
    }
}

/// Looks for what a window needs: the libraries of the session's window
/// system, and a Vulkan driver by Rune's own search. Rune's search is not
/// public alone, so this takes the first step of drawing, a Vulkan instance,
/// which starts no graphics device. The answer says whether the session has a
/// window system at all.
#[cfg(target_os = "linux")]
fn look() -> Result<bool, Stop> {
    let system = WindowSystem::of_session(|name| std::env::var(name).ok());
    let mut missing = Vec::new();
    let mut details = Vec::new();
    for library in system.map_or(&[][..], WindowSystem::libraries) {
        if let Err(error) = load(library.names) {
            missing.push(Missing::Library(library));
            details.push(error);
        }
    }
    if let Err(error) = rune::Gpu::try_instance() {
        let trouble = DriverTrouble::of_error(&error);
        details.push(error);
        match trouble {
            DriverTrouble::NotInstalled => missing.push(Missing::VulkanDriver),
            // With all the libraries there, the driver itself is at fault.
            DriverTrouble::Unusable if missing.is_empty() => {
                return Err(Stop {
                    said: CannotStart::driver_unusable(program()),
                    code: 1,
                    details,
                });
            }
            // The driver uses some of the missing libraries too.
            DriverTrouble::Unusable => {}
        }
    }
    if missing.is_empty() {
        return Ok(system.is_some());
    }
    let os_release = std::fs::read_to_string("/etc/os-release").ok();
    Err(Stop {
        said: CannotStart::missing(program(), &missing, os_release.as_deref()),
        code: PACKAGE_MISSING_EXIT,
        details,
    })
}

/// Loads a library by the first of `names` that works, as the window library
/// will: by name alone, so that the system looks in its own folders. It stays
/// loaded, since the window library is about to take it. The error is the one
/// for the first name.
#[cfg(target_os = "linux")]
fn load(names: &[&str]) -> Result<(), String> {
    let mut first_error = None;
    for name in names {
        let c_name = std::ffi::CString::new(*name).expect("no library's name holds a NUL");
        // SAFETY: the name is a C string that outlives the call. Loading runs
        // the library's own start code, as the window library's load of the
        // same file would.
        let handle = unsafe { libc::dlopen(c_name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if !handle.is_null() {
            return Ok(());
        }
        // SAFETY: right after a failed load on this thread, dlerror gives
        // null or a C string that stays valid until the next such call.
        let error = unsafe {
            let error = libc::dlerror();
            if error.is_null() {
                format!("{name}: could not be loaded")
            } else {
                std::ffi::CStr::from_ptr(error)
                    .to_string_lossy()
                    .into_owned()
            }
        };
        first_error.get_or_insert(error);
    }
    Err(first_error.unwrap_or_default())
}

/// The desktop's portal shows the file pickers and tells the light or dark
/// look and the text size. With dumps off it refuses this process, so a small
/// program beside it makes the connections ([`alfonso_bus_helper`]).
#[cfg(target_os = "linux")]
pub fn reach_the_portal() {
    rune::set_portal_bus(|| {
        alfonso_bus_helper::connect().inspect_err(|error| {
            alfonso_core::log_line!("no connection for the desktop's portal: {error}");
        })
    });
}

/// Rune couldn't open any window. Nobody reads the error output of a program
/// the desktop or Subconscious started, so the person gets a notice.
#[cfg(target_os = "linux")]
pub fn exit_for_window_error(error: &str) -> ! {
    alfonso_core::log_line!("couldn't open a window: {error}");
    // Writes the log out and gives up the lock.
    crate::placement::last_step::run();
    let failure = window_failure(program(), error);
    failure.notify(crate::notifications::post_startup_failure);
    std::process::exit(failure.code)
}

#[cfg(target_os = "linux")]
fn window_failure(program: &'static str, error: &str) -> StartFailure {
    // winit's error names the library that isn't there. Distributions pack
    // this one apart from the others, so a lean system can lack it.
    let message = if error.contains("libxkbcommon-x11") {
        format!(
            "This computer lacks the library libxkbcommon-x11. Install it from your \
             distribution’s packages (libxkbcommon-x11-0 on Ubuntu and Debian), then open \
             {program} again."
        )
    } else {
        format!("{program} couldn’t open a window: {error}")
    };
    StartFailure {
        program,
        message,
        log: None,
        code: 1,
    }
}

#[cfg(target_os = "linux")]
struct StartFailure {
    /// The program that can't start: Alfonso, or Alfonso Setup.
    program: &'static str,
    message: String,
    /// What the log says, where it isn't the message.
    log: Option<String>,
    code: i32,
}

/// Startup fails before the run is classified, so this asks how the program
/// is packed itself.
#[cfg(target_os = "linux")]
fn program() -> &'static str {
    use alfonso_core::instance::{APP_NAME, SETUP_NAME, is_setup_program};
    if is_setup_program() {
        SETUP_NAME
    } else {
        APP_NAME
    }
}

#[cfg(target_os = "linux")]
impl StartFailure {
    fn notify(&self, send: impl FnOnce(&'static str, &str, &str)) {
        send(
            self.program,
            &format!("{} can’t start", self.program),
            &self.message,
        );
    }

    fn exit(self) -> ! {
        // Don't rotate another copy's log. At this point normal startup has
        // not yet claimed the per-user lock or opened the log file.
        let lock = crate::instance::claim().ok().flatten();
        if lock.is_some()
            && let Some(path) = alfonso_core::instance::log_file()
        {
            crate::fed_log::install(&path);
        }
        alfonso_core::log_line!("{}", self.log.as_deref().unwrap_or(&self.message));
        self.notify(crate::notifications::post_startup_failure);
        std::process::exit(self.code);
    }
}

/// A failure to opt in means startup ran in the wrong order, not that a
/// driver is missing. Keep its reason distinct from a failed driver probe.
#[cfg(target_os = "linux")]
fn vulkan_failure(program: &'static str, error: rune::LinuxVulkanDirectError) -> StartFailure {
    StartFailure {
        program,
        message: format!(
            "{program} can’t start: it couldn’t draw only through the system’s own Vulkan drivers ({error})"
        ),
        log: None,
        code: 1,
    }
}

#[cfg(test)]
#[test]
fn linux_disables_dumps_at_the_start() {
    let (_, body) = include_str!("lib.rs")
        .split_once("\npub fn run(areas: &'static area::Areas) {")
        .expect("run must have a body");
    assert!(
        body.trim_start()
            .starts_with("#[cfg(target_os = \"linux\")]\n    linux_startup::disable_dumps();"),
        "run must disable process dumps on Linux before any other statement"
    );
}

/// Nothing may come before those first steps, so the program does nothing else.
/// Its table of areas is a static, which no code runs to make.
#[cfg(test)]
#[test]
fn the_program_only_starts_the_library() {
    let program = include_str!("../crates/program/src/main.rs");
    // On a Mac it first tells Setup's copy of the program from the app's.
    let (program, mac) = program
        .split_once("    #[cfg(target_os = \"macos\")]\n    {\n")
        .expect("the Mac's check");
    let (_, rest) = mac.split_once("\n    }\n").expect("its end");
    let program = format!("{program}{rest}");
    assert!(program.ends_with("\nfn main() {\n    alfonso_desktop::run(&AREAS);\n}\n"));
    assert_eq!(program.matches("fn ").count(), 1);
    assert!(program.contains("\nmod areas;\nuse areas::AREAS;\n"));
    let areas = include_str!("../crates/program/src/areas.rs");
    assert!(areas.contains("\npub(super) static AREAS: Areas = Areas {\n"));
    assert!(!areas.contains("fn "));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_file_the_app_was_started_with_reaches_no_program_it_starts() {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    let file = std::fs::File::open("/dev/null").unwrap();
    // SAFETY: `file` is open, and the copy belongs to nobody else.
    let left_open = unsafe { OwnedFd::from_raw_fd(libc::dup(file.as_raw_fd())) };
    let seen_by_a_child = || {
        std::process::Command::new("test")
            .args(["-e", &format!("/proc/self/fd/{}", left_open.as_raw_fd())])
            .status()
            .unwrap()
            .success()
    };
    assert!(seen_by_a_child(), "a copy is passed on");
    pass_no_open_files_on();
    assert!(!seen_by_a_child());
}

#[cfg(test)]
#[test]
fn linux_vulkan_opt_in_precedes_app_startup() {
    let (_, body) = include_str!("lib.rs")
        .split_once("\npub fn run(areas: &'static area::Areas) {")
        .expect("run must have a body");
    let statements = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"));
    let startup = [
        "#[cfg(target_os = \"linux\")]",
        "linux_startup::disable_dumps();",
        "#[cfg(target_os = \"linux\")]",
        "linux_startup::name_process();",
        "#[cfg(target_os = \"linux\")]",
        "linux_startup::pass_no_open_files_on();",
        "module_health::recovery::remember_program();",
        "#[cfg(target_os = \"linux\")]",
        "if instance::only_checks_start() {",
        "linux_startup::check_only();",
        "}",
        // Prints one line and ends; it opens nothing.
        "if prints_version() {",
        "return;",
        "}",
        // Only keeps the table; it starts and opens nothing.
        "area::set(areas);",
        // Only a build with the `chat-probe` feature has these lines. They
        // open no window, and end the program.
        "#[cfg(feature = \"chat-probe\")]",
        "if std::env::args().nth(1).as_deref() == Some(\"--chat-probe\") {",
        "let found = chat_list_probe::run(std::env::args().skip(2));",
        "std::process::exit(i32::from(found));",
        "}",
        "fonts::register_question_serif();",
        "#[cfg(target_os = \"windows\")]",
        "rune::set_app_icon_resource(1);",
        "#[cfg(target_os = \"linux\")]",
        "rune::set_app_id(\"io.cortexkit.alfonso-desktop\");",
        "#[cfg(feature = \"tooling\")]",
        "scene_appearance::print_usage_with_runes_help();",
        "#[cfg(target_os = \"linux\")]",
        "if std::env::var_os(\"RUNE_LINUX_FRAME\").is_none() {",
        "unsafe { std::env::set_var(\"RUNE_LINUX_FRAME\", \"0\") };",
        "}",
        "#[cfg(target_os = \"linux\")]",
        "if !rune::tooling::is_headless() && !instance::has_script_args() {",
        "if let Err(error) = rune::use_linux_vulkan_without_loader() {",
        "linux_startup::exit_for_vulkan_error(error);",
        "}",
        "linux_startup::check();",
        "linux_startup::reach_the_portal();",
        "}",
    ];
    assert!(
        statements.take(startup.len()).eq(startup),
        "run must note its own file, answer --check-start before anything else, register fonts and platform window defaults, set the Linux frame environment, opt in to loader-free Vulkan, check what a window needs, then give Rune the portal's connections before app startup"
    );
}

/// Linux keeps the name of the thread that sets it, so this one sets its own.
#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_the_process_goes_by_the_apps_name() {
    let name = std::thread::spawn(|| {
        name_process();
        std::fs::read_to_string("/proc/thread-self/comm").unwrap()
    });
    assert_eq!(name.join().unwrap(), "alfonso-desktop\n");
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_vulkan_opt_in_error_reports_reason_and_exits_nonzero() {
    let failure = vulkan_failure("Alfonso", rune::LinuxVulkanDirectError::AlreadyStarted);
    assert_eq!(
        failure.message,
        "Alfonso can’t start: it couldn’t draw only through the system’s own Vulkan drivers (enable loader-free Vulkan before creating a Rune App or GPU)"
    );
    assert_eq!(
        failure.code, 1,
        "a Vulkan startup error must fail the process"
    );
}

#[cfg(all(test, target_os = "linux"))]
fn stopped(program: &'static str, said: CannotStart, code: i32) -> StartFailure {
    Stop {
        said,
        code,
        details: vec!["one error".into(), "another".into()],
    }
    .failure(program)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_missing_package_is_told_in_the_notice_and_the_log_and_exits_78() {
    let missing = [Missing::VulkanDriver];
    let said = CannotStart::missing("Alfonso", &missing, Some("ID=debian"));
    let failure = stopped("Alfonso", said, PACKAGE_MISSING_EXIT);
    assert_eq!(failure.code, 78);
    assert_eq!(
        failure.log.as_deref(),
        Some(
            "Alfonso needs one more package on this computer. Command: sudo apt install \
             mesa-vulkan-drivers (one error; another)"
        )
    );
    let mut sent = false;
    failure.notify(|name, title, body| {
        assert_eq!(name, "Alfonso");
        assert_eq!(title, "Alfonso can’t start");
        assert_eq!(
            body,
            "Alfonso needs one more package on this computer. To install it, run this in a \
             terminal:\nsudo apt install mesa-vulkan-drivers"
        );
        sent = true;
    });
    assert!(sent, "a missing package must attempt a notification");
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_library_loads_by_any_of_its_names_or_says_why_not() {
    // Every Linux system the app runs on has the C library under this name.
    assert_eq!(load(&["libalfonso-test-absent.so.9", "libc.so.6"]), Ok(()));
    let error = load(&["libalfonso-test-absent.so.9", "libalfonso-test-absent.so"]).unwrap_err();
    assert!(
        error.starts_with("libalfonso-test-absent.so.9: "),
        "{error}"
    );
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_missing_keyboard_library_is_named_with_its_package() {
    // As Rune passes winit's error on.
    let error = "os error at mod.rs:794: libxkbcommon-x11.so.0 could not be loaded; X11 needs it (Debian and Ubuntu: the libxkbcommon-x11-0 package)";
    assert_eq!(
        window_failure("Alfonso", error).message,
        "This computer lacks the library libxkbcommon-x11. Install it from your distribution’s packages (libxkbcommon-x11-0 on Ubuntu and Debian), then open Alfonso again."
    );
    let other = window_failure("Alfonso Setup", "no display");
    assert_eq!(
        other.message,
        "Alfonso Setup couldn’t open a window: no display"
    );
    assert_eq!(other.code, 1);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn the_setup_programs_startup_notification_goes_out_under_its_own_name() {
    let mut sent = false;
    let said = CannotStart::driver_unusable("Alfonso Setup");
    stopped("Alfonso Setup", said, 1).notify(|name, title, body| {
        assert_eq!(name, "Alfonso Setup");
        assert_eq!(title, "Alfonso Setup can’t start");
        assert_eq!(
            body,
            "The Vulkan graphics driver on this computer doesn’t work. Update or reinstall it from your distribution’s packages, then open Alfonso Setup again."
        );
        sent = true;
    });
    assert!(
        sent,
        "a driver that doesn't work must attempt a notification"
    );
}
