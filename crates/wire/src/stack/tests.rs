use super::*;

/// One of Subconscious's recorded `ck stack` runs, pinned in
/// `fixtures/ck-stack-v1/`: its stdout and its exit code. Subconscious is
/// the project that makes `ck`.
macro_rules! recorded {
    ($name:literal) => {
        (
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/ck-stack-v1/",
                $name,
                ".json"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/ck-stack-v1/",
                $name,
                ".exit"
            )),
        )
    };
}

const STATUS: [(&str, (&str, &str)); 3] = [
    ("status-running", recorded!("status-running")),
    ("status-offline", recorded!("status-offline")),
    ("status-not-set-up", recorded!("status-not-set-up")),
];

const START: [(&str, (&str, &str)); 4] = [
    ("start-success", recorded!("start-success")),
    ("start-refusal", recorded!("start-refusal")),
    ("start-failure", recorded!("start-failure")),
    ("start-timeout", recorded!("start-timeout")),
];

/// A recorded run's stdout and its exit code, which the `.exit` file holds
/// as decimal digits and a line feed.
fn run(name: &str) -> (&'static str, i32) {
    let (stdout, exit) = STATUS
        .iter()
        .chain(&START)
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("no recorded run {name}"))
        .1;
    (stdout, exit.trim_end().parse().unwrap())
}

fn status(name: &str) -> Status {
    decode_status(run(name).0.as_bytes()).unwrap_or_else(|| panic!("{name} didn't read"))
}

/// How the start recorded as `name` ended, read the way the app reads a
/// finished `ck stack start`: from its report, or its exit code.
fn started(name: &str) -> Started {
    let (stdout, exit) = run(name);
    let report = decode_report(stdout.as_bytes()).unwrap_or_else(|| panic!("{name} didn't read"));
    Started::of(Some(&report), Some(exit))
}

#[test]
fn stack_reads_every_recorded_report_under_its_own_schema() {
    for (name, (stdout, _)) in STATUS {
        assert!(decode_status(stdout.as_bytes()).is_some(), "{name}");
        assert_eq!(decode_report(stdout.as_bytes()), None, "{name}");
    }
    for (name, (stdout, _)) in START {
        let report = decode_report(stdout.as_bytes()).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(
            report.exit,
            run(name).1,
            "{name}: the report repeats its exit"
        );
        assert_eq!(decode_status(stdout.as_bytes()), None, "{name}");
    }
    // A status read exits 0 whenever it rendered a report, however the
    // service stands.
    for (name, _) in STATUS {
        assert_eq!(run(name).1, 0, "{name}");
    }
}

#[test]
fn stack_status_tells_not_running_from_running_and_from_unknown() {
    let running = status("status-running");
    assert_eq!(running.source, Source::Daemon);
    assert_eq!(running.daemon_pid, Some(4242));
    assert_eq!(Here::of_status(&running), Here::Running);
    // Registered with the service manager but stopped.
    let offline = status("status-offline");
    assert_eq!(offline.source, Source::ManagerAndRoster);
    assert_eq!(offline.manager, Manager::Loaded);
    assert_eq!(offline.daemon_pid, None);
    assert_eq!(offline.modules, 2);
    assert_eq!(Here::of_status(&offline), Here::StoppedByPerson);
    assert_eq!(offline.stopped_by_person, Some(true));
    for stopped in [None, Some(false)] {
        let report = Status {
            stopped_by_person: stopped,
            ..offline.clone()
        };
        assert_eq!(Here::of_status(&report), Here::NotRunning);
    }

    // No recorded run has these, so they are the offline run changed in
    // memory only. A manager running a daemon that doesn't answer yet is
    // the usual notice's case, not "isn't running"; a manager that can't
    // tell says nothing either way. A service the manager doesn't have
    // registered on a computer whose roster lists modules is set up but
    // not running.
    let (offline, _) = run("status-offline");
    let manager = |word: &str| offline.replace(r#""manager": "loaded""#, word);
    let slow = manager(r#""manager": "running""#);
    assert_eq!(
        Here::of_status(&decode_status(slow.as_bytes()).unwrap()),
        Here::Running
    );
    let unknown = manager(r#""manager": "unknown""#);
    assert_eq!(
        Here::of_status(&decode_status(unknown.as_bytes()).unwrap()),
        Here::Unknown
    );
    let unregistered = manager(r#""manager": "not_loaded""#);
    assert_eq!(
        Here::of_status(&decode_status(unregistered.as_bytes()).unwrap()),
        Here::StoppedByPerson
    );
    let unregistered = unregistered.replace(
        r#""stopped_by_person": true"#,
        r#""stopped_by_person": false"#,
    );
    assert_eq!(
        Here::of_status(&decode_status(unregistered.as_bytes()).unwrap()),
        Here::NotRunning
    );
    // Another schema, or no JSON at all, says nothing.
    assert_eq!(
        decode_status(offline.replace("status/v1", "status/v2").as_bytes()),
        None
    );
    assert_eq!(decode_status(b"ck: no such command"), None);
}

#[test]
fn stack_start_reads_its_report_or_its_exit_code() {
    assert_eq!(started("start-success"), Started::Yes);
    // Modules still unchecked at the deadline don't fail a start.
    assert_eq!(started("start-timeout"), Started::Yes);
    assert_eq!(started("start-failure"), Started::Failed);
    assert_eq!(started("start-refusal"), Started::Refused);
    let (refusal, _) = run("start-refusal");
    let refused = decode_report(refusal.as_bytes()).unwrap();
    assert!(
        refused
            .message
            .as_deref()
            .is_some_and(|message| message.ends_with("run ck setup to repair it")),
        "{:?}",
        refused.message
    );
    assert_eq!(
        decode_report(run("start-success").0.as_bytes())
            .unwrap()
            .message,
        None
    );
    // A start that wrote no report is read by its exit code alone.
    assert_eq!(Started::of(None, Some(0)), Started::Yes);
    assert_eq!(Started::of(None, Some(2)), Started::Refused);
    assert_eq!(Started::of(None, None), Started::Failed);
    assert_eq!(start_args(), ["stack", "start", "--json"]);
    assert_eq!(status_args(), ["stack", "status", "--json"]);
}

#[test]
fn stack_not_set_up_is_never_offered_a_start() {
    // No daemon, no service registered, and a roster read without error
    // that lists no module: the recorded computer with nothing set up.
    let status = status("status-not-set-up");
    assert!(status.not_set_up());
    let here = Here::of_status(&status);
    assert_eq!(here, Here::NotSetUp);
    // It takes the same path as a computer with no `ck` at all, whatever
    // a start says: Start CortexKit and its Try again never show there.
    for start in [Start::None, Start::Waiting, Start::Failed, Start::Refused] {
        assert_eq!(case(here, start), Case::NotSetUp, "{start:?}");
        assert_eq!(case(Here::NotInstalled, start), Case::NotSetUp, "{start:?}");
    }
    // The same report with a module listed, or with a roster that couldn't
    // be read, is no proof nothing is set up (changed in memory only).
    let (stdout, _) = run("status-not-set-up");
    let listed = stdout.replace(
        r#""modules": [],"#,
        r#""modules": [{"detail": null, "health": "unknown", "name": "aft", "state": "stopped"}],"#,
    );
    let unreadable = stdout.replace(
        r#""roster_error": null"#,
        r#""roster_error": {"kind": "unreadable", "message": "no roster", "version": null}"#,
    );
    for changed in [listed, unreadable] {
        assert_ne!(changed, stdout, "the sample changed");
        let status = decode_status(changed.as_bytes()).unwrap();
        assert_eq!(Here::of_status(&status), Here::NotRunning, "{changed}");
    }
}

#[test]
fn stack_refused_start_says_it_didnt_start_and_logs_cks_words() {
    let (stdout, exit) = run("start-refusal");
    let mut started = None;
    let lines = crate::log::capture(|| started = Some(start_ended(stdout.as_bytes(), Some(exit))));
    let started = started.unwrap();
    assert_eq!(started, Started::Refused);
    assert_eq!(case(Here::NotRunning, Start::after(started)), Case::Refused);
    // `ck`'s sentence goes to the app log, where the notice never shows it.
    assert!(
        lines
            .iter()
            .any(|line| line.contains("run ck setup to repair it")),
        "{lines:?}"
    );
    // A refused start never started, so its reason is only the doctor's
    // part of a failed start's; a failure keeps its words.
    assert_eq!(REFUSED_REASON, "The doctor can find out why and fix it.");
    assert_eq!(
        DIDNT_START_REASON,
        "Its background service stopped again right after it started. The doctor can find out why and fix it."
    );
    let (stdout, exit) = run("start-failure");
    let failed = start_ended(stdout.as_bytes(), Some(exit));
    assert_eq!(
        case(Here::NotRunning, Start::after(failed)),
        Case::DidntStart
    );
    // A start that brought the service up leaves nothing to show.
    for name in ["start-success", "start-timeout"] {
        let (stdout, exit) = run(name);
        assert_eq!(
            Start::after(start_ended(stdout.as_bytes(), Some(exit))),
            Start::None,
            "{name}"
        );
    }
}

#[test]
fn stack_notice_case() {
    assert_eq!(
        case(Here::StoppedByPerson, Start::None),
        Case::StoppedByPerson
    );
    assert_eq!(case(Here::StoppedByPerson, Start::Waiting), Case::Starting);
    assert_eq!(case(Here::StoppedByPerson, Start::Failed), Case::DidntStart);
    assert_eq!(case(Here::StoppedByPerson, Start::Refused), Case::Refused);
    assert_eq!(case(Here::NotRunning, Start::None), Case::NotRunning);
    assert_eq!(case(Here::NotInstalled, Start::None), Case::NotSetUp);
    assert_eq!(case(Here::Unknown, Start::None), Case::Usual);
    assert_eq!(case(Here::Running, Start::None), Case::Usual);
    assert_eq!(case(Here::NotRunning, Start::Waiting), Case::Starting);
    assert_eq!(case(Here::NotRunning, Start::Failed), Case::DidntStart);
    assert_eq!(case(Here::NotRunning, Start::Refused), Case::Refused);
}

#[test]
fn stack_hint_from_the_two_file_checks() {
    assert_eq!(hint(false, Some(true)), Here::NotInstalled);
    assert_eq!(hint(false, Some(false)), Here::NotInstalled);
    assert_eq!(hint(false, None), Here::NotInstalled);
    assert_eq!(hint(true, Some(false)), Here::NotSetUp);
    assert_eq!(hint(true, Some(true)), Here::Unknown);
    // No place for the service definition could be named: that says
    // nothing, so the usual frame stays.
    assert_eq!(hint(true, None), Here::Unknown);
}

#[test]
fn stack_service_file_on_macos_is_the_launch_agent() {
    let mac = |home, config| service_files(System::MacOs, home, config);
    assert_eq!(
        mac(Some("/Users/ann"), None),
        ["/Users/ann/Library/LaunchAgents/cortexkit.subc.plist"]
    );
    assert_eq!(
        mac(Some("/Users/ann/"), Some("/xdg")),
        ["/Users/ann/Library/LaunchAgents/cortexkit.subc.plist"],
        "XDG_CONFIG_HOME moves nothing on macOS"
    );
    assert!(mac(None, Some("/xdg")).is_empty());
    assert!(mac(Some(""), None).is_empty());
}

#[test]
fn stack_service_file_on_linux_follows_an_absolute_xdg_config_home() {
    let linux = |home, config| service_files(System::Linux, home, config);
    assert_eq!(
        linux(Some("/home/ann"), Some("/srv/conf/")),
        ["/srv/conf/systemd/user/cortexkit-subc.service"]
    );
    assert_eq!(
        linux(None, Some("/srv/conf")),
        ["/srv/conf/systemd/user/cortexkit-subc.service"]
    );
    // Unset, empty or relative: the home folder's .config.
    for config in [None, Some(""), Some("conf"), Some("~/conf")] {
        assert_eq!(
            linux(Some("/home/ann/"), config),
            ["/home/ann/.config/systemd/user/cortexkit-subc.service"],
            "{config:?}"
        );
    }
    assert!(linux(None, Some("conf")).is_empty());
    assert!(linux(Some(""), None).is_empty());
}

#[test]
fn stack_service_file_on_windows_is_in_local_app_data_or_an_old_one_in_the_profile() {
    let windows = |home, local| service_files(System::Windows, home, local);
    let new = r"C:\Users\Ann\AppData\Local\cortexkit\cortexkit-subc-daemon.xml";
    let old = r"C:\Users\Ann\cortexkit-subc-daemon.xml";
    // Without LOCALAPPDATA, its usual place in the profile folder.
    for local in [None, Some(""), Some(r"C:\Users\Ann\AppData\Local")] {
        assert_eq!(windows(Some(r"C:\Users\Ann"), local), [new, old]);
    }
    assert_eq!(
        windows(Some(r"C:\Users\Ann\"), Some(r"D:\Local\")),
        [r"D:\Local\cortexkit\cortexkit-subc-daemon.xml", old]
    );
    assert_eq!(
        windows(None, Some(r"D:\Local")),
        [r"D:\Local\cortexkit\cortexkit-subc-daemon.xml"]
    );
    assert!(windows(None, None).is_empty());
    assert!(windows(Some(""), None).is_empty());
}

/// What a setup left undone comes only from CortexKit service 0.25.37 on, and
/// only from a `ck` that could look.
#[test]
fn stack_status_lists_what_a_setup_left_undone() {
    let read = |stdout: &str| decode_status(stdout.as_bytes()).unwrap().unfinished;
    for (name, (stdout, _)) in STATUS {
        assert_eq!(read(stdout), None, "{name}: `ck` can't say");
    }
    let unfinished = fixture!("ck-stack-v1/status-unfinished.json");
    let rows = read(unfinished).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| (row.component.as_str(), row.name.as_str(), row.in_setup))
            .collect::<Vec<_>>(),
        [
            ("operator_prompt", "Verify it's you", true),
            ("operator_prompt", "Saved keys", true),
        ]
    );
    assert_eq!(
        rows[1].text,
        "Your Fonsos' commands can't use your saved keys."
    );

    // An empty list says that nothing is missing. An older service's report
    // doesn't have the member. A row the app can't read, or one that says
    // nothing, costs only itself.
    let running = fixture!("ck-stack-v1/status-running.json");
    let mut older: serde_json::Value = serde_json::from_str(running).unwrap();
    older.as_object_mut().unwrap().remove("unfinished").unwrap();
    assert_eq!(read(&older.to_string()), None);
    let with = |member: serde_json::Value| {
        let mut report = older.clone();
        report["unfinished"] = member;
        read(&report.to_string())
    };
    assert_eq!(with(serde_json::json!([])), Some(Vec::new()));
    let row = serde_json::json!({"component": "synapse", "name": "Search", "text": "No models."});
    let mut silent = row.clone();
    silent["text"] = " ".into();
    let read = with(serde_json::json!([1, silent, row])).unwrap();
    assert_eq!(read.len(), 1);
    assert!(!read[0].in_setup, "only a row that says so is setup's");
}

/// The flag that spares `ck`'s look for unfinished things stands beside the
/// old arguments.
#[test]
fn a_quick_status_spares_the_look_for_what_is_unfinished() {
    assert_eq!(
        quick_status_args(),
        ["stack", "status", "--json", "--quick"]
    );
    assert_eq!(status_args(), ["stack", "status", "--json"]);
}
