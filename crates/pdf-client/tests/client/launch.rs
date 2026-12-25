//! How the renderer is started, and what a renderer that can't start means.

use crate::support::{LONG, Scratch, Watch, document, renderer_name};
use alfonso_pdf_client::{Demand, Outcome, Service};
use std::{fs, path::PathBuf, process::Command};

const MEASURE: &str = "measure 612x792";

/// Whether `report` has `line` among its lines.
fn has(report: &str, line: &str) -> bool {
    report.lines().any(|l| l == line)
}

/// Whether the test's own process has `fd` open for the programs it starts,
/// beside the three standard streams. Rust opens nothing that way.
#[cfg(target_os = "linux")]
fn started_with(fd: &str) -> bool {
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).unwrap_or_default();
    let flags = (info.lines())
        .find_map(|l| l.strip_prefix("flags:"))
        .and_then(|flags| u32::from_str_radix(flags.trim(), 8).ok());
    const CLOSED_BY_EXEC: u32 = 0o2_000_000;
    let number: u32 = fd.parse().expect("a number");
    number > 2 && flags.is_some_and(|flags| flags & CLOSED_BY_EXEC == 0)
}

#[test]
fn the_renderer_gets_two_pipes_its_own_folder_and_nothing_else() {
    let scratch = Scratch::new(&format!("A m report {MEASURE}"));
    // A pipe the app has open for something else must not reach the
    // renderer.
    let (unrelated_reader, unrelated_writer) = std::io::pipe().expect("an unrelated pipe");
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle as _;
        let handles = [
            unrelated_reader.as_raw_handle() as usize,
            unrelated_writer.as_raw_handle() as usize,
        ];
        let named: Vec<String> = handles.iter().map(usize::to_string).collect();
        fs::write(scratch.path().join("unrelated"), named.join(" ")).expect("name the pipe");
    }
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), Demand::Measure)
        .expect("a valid demand");
    assert!(matches!(watch.next(), Outcome::Measured(_)));
    let report = scratch.report();

    assert!(has(&report, "args 0"), "{report}");
    let variables: Vec<&str> = report.lines().filter(|l| l.starts_with("env ")).collect();
    if cfg!(windows) {
        // Windows needs SystemRoot to start a program at all; nothing else
        // of the app's environment is passed on.
        assert!(
            variables.len() <= 1
                && variables
                    .iter()
                    .all(|v| v.to_ascii_lowercase().starts_with("env systemroot=")),
            "{report}"
        );
    } else {
        assert!(variables.is_empty(), "{report}");
    }
    let folder = report
        .lines()
        .find_map(|l| l.strip_prefix("cwd "))
        .expect("the renderer's folder");
    assert_eq!(
        fs::canonicalize(folder).expect("its real path"),
        fs::canonicalize(scratch.path()).expect("the scratch folder's real path")
    );
    assert!(has(&report, "stdin pipe"), "{report}");
    assert!(has(&report, "stdout pipe"), "{report}");
    assert!(has(&report, "stderr null"), "{report}");
    // Standard input, output and error, and the folder the renderer was
    // listing them with: nothing else is open.
    #[cfg(unix)]
    {
        let open = report
            .lines()
            .find_map(|l| l.strip_prefix("fds "))
            .expect("the renderer's open files");
        // Linux passes on what this test itself was started with, as a runner at
        // GitHub leaves files open. The app stops that for all its programs
        // at once, when it starts.
        let open: Vec<&str> = open.split(',').collect();
        #[cfg(target_os = "linux")]
        let open: Vec<&str> = open.into_iter().filter(|fd| !started_with(fd)).collect();
        assert!(
            open.starts_with(&["0", "1", "2"]) && open.len() == 4,
            "{report}"
        );
    }
    #[cfg(windows)]
    {
        assert!(has(&report, "console none"), "{report}");
        assert_eq!(
            report
                .lines()
                .filter(|l| l.starts_with("unrelated ") && l.ends_with(" closed"))
                .count(),
            2,
            "{report}"
        );
    }
    drop((unrelated_reader, unrelated_writer));
}

/// A pipe on Darwin starts out inheritable. Reproduce the instant before
/// Rust marks the writer close-on-exec in a process running only this test,
/// so no other test's child can acquire the writer.
#[cfg(target_os = "macos")]
#[test]
fn one_pdf_helper_cannot_keep_another_helpers_input_open() {
    let probe = Command::new(std::env::current_exe().unwrap())
        .args(["launch::pipe_probe", "--exact", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&probe.stdout);
    let err = String::from_utf8_lossy(&probe.stderr);
    assert!(probe.status.success(), "{out}\n{err}");
    assert!(out.contains("both helpers finished"), "{out}\n{err}");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "run in isolation by one_pdf_helper_cannot_keep_another_helpers_input_open"]
fn pipe_probe() {
    use std::{
        io::Write as _,
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        process::Stdio,
        time::{Duration, Instant},
    };

    unsafe extern "C" {
        fn dup(fd: i32) -> i32;
    }
    let first = Scratch::new("@start log began\nA m log complete measure 612x792");
    let second = Scratch::new("A m alive hang");
    let (reader, mut writer) = std::io::pipe().unwrap();
    let mut measuring = Command::new(&first.program)
        .current_dir(first.path())
        .stdin(reader)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // SAFETY: the writer remains open and dup returns a new owned descriptor.
    let fd = unsafe { dup(writer.as_raw_fd()) };
    assert!(fd >= 3);
    // SAFETY: only this handle owns the successful duplicate.
    let duplicate = unsafe { OwnedFd::from_raw_fd(fd) };
    let service = second.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), Demand::Measure)
        .unwrap();
    second.wait_for(Duration::from_secs(5), "the hanging renderer", |s| {
        s.alive() == 1
    });
    drop(duplicate);
    writer
        .write_all(&alfonso_pdf_wire::Request::measure(b"A").unwrap().encode())
        .unwrap();
    drop(writer);
    let deadline = Instant::now() + alfonso_pdf_client::DEADLINE;
    while measuring.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let complete = measuring.try_wait().unwrap();
    let before = first.log();
    let running = second.alive();
    drop(service);
    second.wait_for(
        Duration::from_secs(5),
        "the hanging renderer to stop",
        |s| s.alive() == 0,
    );
    // Reap the first helper even on a regression. The second stopped
    // above, but the test must not wait forever for a stuck child.
    let Some(status) = complete else {
        let _ = measuring.kill();
        measuring.wait().unwrap();
        panic!("first renderer did not finish independently: {before:?}");
    };
    assert!(status.success(), "{:?}", first.trace());
    assert_eq!(first.log(), ["began ? ?", "complete A m"]);
    assert_eq!(running, 1);
    println!("both helpers finished");
}

/// Set for [`stderr_probe`] when it runs as a process of its own: the
/// folder with the stand-in renderer.
const PROBE_FOLDER: &str = "ALFONSO_PDF_CLIENT_STDERR_PROBE";

/// What the stand-in writes to standard error in the probe.
const SENTINEL: &str = "renderer-error-output-sentinel";

#[test]
fn what_the_renderer_writes_to_standard_error_never_reaches_the_apps_output() {
    let scratch = Scratch::new(&format!("A m stderr {SENTINEL} log wrote {MEASURE}"));
    let probe = Command::new(std::env::current_exe().expect("this test program"))
        .args([
            "launch::stderr_probe",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env(PROBE_FOLDER, scratch.path())
        .output()
        .expect("run the probe");
    let stdout = String::from_utf8_lossy(&probe.stdout);
    let stderr = String::from_utf8_lossy(&probe.stderr);
    assert!(probe.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("the probe measured"), "{stdout}\n{stderr}");
    // The renderer did write it.
    assert_eq!(scratch.log(), ["wrote A m"]);
    assert!(
        !stdout.contains(SENTINEL) && !stderr.contains(SENTINEL),
        "{stdout}\n{stderr}"
    );
}

/// Measures a document with the stand-in in the folder [`PROBE_FOLDER`]
/// names, with this process's output captured by the test above.
#[test]
#[ignore = "run by what_the_renderer_writes_to_standard_error_never_reaches_the_apps_output"]
fn stderr_probe() {
    let Some(folder) = std::env::var_os(PROBE_FOLDER) else {
        return;
    };
    let service = Service::with_renderer(PathBuf::from(folder).join(renderer_name()), LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), Demand::Measure)
        .expect("a valid demand");
    assert!(matches!(watch.next(), Outcome::Measured(_)));
    println!("the probe measured");
}

/// Measures with a renderer at `scratch`'s program path, whatever is there.
fn measure_with(scratch: &Scratch) -> Outcome {
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), Demand::Measure)
        .expect("a valid demand");
    watch.next()
}

#[test]
fn a_missing_renderer_means_previews_are_unavailable_until_it_is_installed() {
    let scratch = Scratch::empty();
    scratch.script(&format!("A m {MEASURE}"));
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), Demand::Measure)
        .expect("a valid demand");
    assert_eq!(watch.next(), Outcome::Unavailable);
    // The same service works once the renderer is there.
    scratch.install();
    watch.viewer.clear();
    watch
        .viewer
        .demand(&document("A"), Demand::Measure)
        .expect("a valid demand");
    assert!(matches!(watch.next(), Outcome::Measured(_)));
}

#[test]
fn a_renderer_that_is_a_folder_means_previews_are_unavailable() {
    let scratch = Scratch::empty();
    fs::create_dir(&scratch.program).expect("a folder in the renderer's place");
    assert_eq!(measure_with(&scratch), Outcome::Unavailable);
}

/// A runnable file this system refuses to start as a program.
fn foreign_program() -> Vec<u8> {
    if cfg!(target_os = "macos") {
        // macOS runs a file that isn't a Mach-O program at all as a shell
        // script instead of refusing it, so the stand-in here is the header
        // of a Mach-O program for another processor (64-bit PowerPC),
        // which it refuses with "bad CPU type in executable".
        [0xfeed_facf_u32, 0x0100_0012, 0, 2, 0, 0, 0, 0]
            .iter()
            .flat_map(|field| field.to_le_bytes())
            .collect()
    } else {
        vec![0x7f, 0x00, 0xff, 0x13, 0x37, 0x00, 0x00, 0x01]
    }
}

#[test]
fn a_renderer_this_system_cant_run_means_previews_are_unavailable() {
    let scratch = Scratch::empty();
    fs::write(&scratch.program, foreign_program()).expect("a file that is no program here");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&scratch.program, fs::Permissions::from_mode(0o755))
            .expect("mark it runnable");
    }
    assert_eq!(measure_with(&scratch), Outcome::Unavailable);
}

#[cfg(unix)]
#[test]
fn a_renderer_the_app_may_not_run_means_previews_are_unavailable() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = Scratch::empty();
    // A program that would answer if it were allowed to run.
    fs::write(&scratch.program, b"#!/bin/sh\nexit 0\n").expect("a script");
    fs::set_permissions(&scratch.program, fs::Permissions::from_mode(0o644)).expect("not runnable");
    assert_eq!(measure_with(&scratch), Outcome::Unavailable);
}
