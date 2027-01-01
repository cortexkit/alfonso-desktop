use super::*;

const AGENT: &str = "example-fonso";
const SLUG: &str = "mira-alfonso";

#[test]
fn own_bot_continue_is_only_the_saved_slug_never_an_owner() {
    assert_eq!(
        Mode::Continue(SLUG.into()).args(AGENT),
        [
            "auth",
            "github-app",
            "create",
            "--agent",
            AGENT,
            "--continue",
            SLUG,
            "--json",
        ]
    );
    assert_eq!(
        Mode::Create(Owner::Organization("acme".into())).args(AGENT),
        [
            "auth",
            "github-app",
            "create",
            "--agent",
            AGENT,
            "--org",
            "acme",
            "--json",
        ]
    );
}

#[cfg(unix)]
mod stand_in {
    use super::*;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "alfonso-own-bot-{}",
                alfonso_core::wire::outbox::new_id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn play(mode: &Mode, expected: &[&str], body: &str) -> (Vec<Event>, Finished) {
        let folder = Scratch::new();
        let path = folder.0.join("ck-stand-in");
        let check = expected
            .iter()
            .map(|one| format!("[ \"$1\" = '{one}' ] || exit 99\nshift\n"))
            .collect::<String>();
        write_program(
            &path,
            &format!("#!/bin/sh\n{check}[ \"$#\" = 0 ] || exit 98\n{body}\n"),
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let child = ck::Running::default();
        let held = child.process();
        let (_stop, stopped) = oneshot::channel();
        let mut events = Vec::new();
        let result = runtime.block_on(async {
            tokio::time::timeout(
                Duration::from_secs(5),
                program::follow(
                    &held,
                    path.to_str().unwrap(),
                    mode,
                    AGENT,
                    stopped,
                    |event| events.push(event),
                ),
            )
            .await
            .unwrap()
        });
        (events, result)
    }

    /// Writes the program from a process of its own. Were it written here, a
    /// program that another test starts at the same moment could inherit the file
    /// still open for writing, and Linux starts no program that somebody writes to.
    fn write_program(path: &std::path::Path, script: &str) {
        use std::io::Write as _;
        use std::process::{Command, Stdio};

        let mut writer = Command::new("/bin/sh")
            .args(["-c", "cat > \"$0\" && chmod 700 \"$0\""])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = writer.stdin.take().unwrap();
        input.write_all(script.as_bytes()).unwrap();
        drop(input);
        assert!(writer.wait().unwrap().success());
    }

    fn emit(lines: &[serde_json::Value], code: i32) -> String {
        let lines = lines
            .iter()
            .map(serde_json::Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        format!("cat <<'BOT_OUTPUT'\n{lines}\nBOT_OUTPUT\nexit {code}")
    }

    fn recorded(set: &str, name: &str) -> Vec<serde_json::Value> {
        let fixtures = match set {
            "v1" => include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/fixtures/github-bot-create-json-v1/samples.json"
            )),
            _ => include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/fixtures/github-bot-create-json-v1.1/samples.json"
            )),
        };
        let cases: Vec<serde_json::Value> = serde_json::from_str(fixtures).unwrap();
        cases.iter().find(|row| row["case"] == name).unwrap()["lines"]
            .as_array()
            .unwrap()
            .clone()
    }

    const CREATE: &[&str] = &["auth", "github-app", "create", "--agent", AGENT, "--json"];
    const CONTINUE: &[&str] = &[
        "auth",
        "github-app",
        "create",
        "--agent",
        AGENT,
        "--continue",
        SLUG,
        "--json",
    ];

    #[test]
    fn own_bot_whole_creation_streams_the_two_pages_without_logging_the_secret() {
        let lines = recorded("v1", "personal-account");
        let secret = lines[0]["url"].as_str().unwrap();
        let mut held = None;
        let log = alfonso_core::log::capture(|| {
            held = Some(play(&Mode::Create(Owner::Own), CREATE, &emit(&lines, 0)));
        });
        let (events, result) = held.unwrap();
        assert_eq!(
            events.iter().map(Event::name).collect::<Vec<_>>(),
            ["open", "created", "open", "installed"]
        );
        assert!(matches!(result, Finished::Outcome(Outcome::Done(_))));
        assert!(!log.iter().any(|line| line.contains(secret)));
        assert!(!format!("{events:?}").contains(secret));
    }

    #[test]
    fn own_bot_interrupted_install_continues_the_slug_returned_by_the_first_run() {
        let lines = recorded("v1", "install-not-finished");
        let (_, Finished::Outcome(Outcome::Refused(failure))) =
            play(&Mode::Create(Owner::Own), CREATE, &emit(&lines, 1))
        else {
            panic!("expected a refusal")
        };
        let slug = failure.refusal.slug.unwrap();
        let (events, result) = play(
            &Mode::Continue(slug),
            CONTINUE,
            &emit(&recorded("v1.1", "continue-pending"), 0),
        );
        assert!(matches!(
            events.as_slice(),
            [
                Event::Open(OpenPage::Install { .. }),
                Event::Installed { .. }
            ]
        ));
        assert!(matches!(result, Finished::Outcome(Outcome::Done(done)) if done.done.slug == SLUG));
    }

    #[test]
    fn own_bot_missing_and_old_helpers_do_not_open_a_page_or_try_again() {
        for (body, old) in [
            (emit(&recorded("v1.1", "continue-missing"), 1), false),
            ("exit 1".into(), true),
            ("echo unknown option >&2; exit 2".into(), true),
        ] {
            let (events, result) = play(&Mode::Continue(SLUG.into()), CONTINUE, &body);
            assert!(events.is_empty());
            if old {
                assert!(matches!(result, Finished::NeedsUpdate));
            } else {
                assert!(
                    matches!(result, Finished::Outcome(Outcome::Refused(row)) if row.refusal.code == "not_found")
                );
            }
        }
    }

    #[test]
    fn own_bot_lost_run_and_continuation_that_offers_to_create_do_not_succeed() {
        let lines = recorded("v1", "personal-account");
        let (events, result) = play(&Mode::Create(Owner::Own), CREATE, &emit(&lines[..1], 1));
        assert_eq!(events.len(), 1);
        assert!(matches!(result, Finished::Outcome(Outcome::Unknown(_))));
        let (events, result) = play(&Mode::Continue(SLUG.into()), CONTINUE, &emit(&lines, 0));
        assert!(events.is_empty());
        assert!(matches!(result, Finished::Outcome(Outcome::Unknown(_))));
    }

    #[test]
    fn own_bot_notice_retry_only_runs_the_slug_bound_registration_command() {
        let args = [
            "auth",
            "github-app",
            "relay-retry",
            "--slug",
            SLUG,
            "--json",
        ];
        let mode = Mode::RetryNotices(SLUG.into());
        for (body, expected) in [
            (
                emit(&[serde_json::json!({"event": "done", "slug":SLUG})], 0),
                relay_retry::Outcome::Done,
            ),
            ("exit 1".into(), relay_retry::Outcome::NeedsUpdate),
        ] {
            let (events, finish) = play(&mode, &args, &body);
            assert!(events.is_empty());
            assert!(matches!(finish, Finished::Notices(outcome) if outcome == expected));
        }
    }
}
