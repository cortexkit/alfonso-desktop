//! Fixture and behaviour tests for the GitHub bot setup reader.
//!
//! Create addresses never appear in assertion messages or failure output:
//! sample lines are not formatted with `Debug`, URLs are compared with `==`
//! inside `assert!`, and synthetic negative addresses are built from parts
//! and reported by index only. Tests only read the pinned fixtures; they
//! write no files anywhere.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::*;

const SAMPLES_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/github-bot-create-json-v1/samples.json"
));
const SUMS_SHA256: &str = "13024e60b1a947e616d3a22ad625fda927a36790e4590aa4b399f692e96ca2e0";
const README_SHA256: &str = "e5247e7962c54afb209763e53f9bb1c24c2e26ef5df6977c5575859100acc972";
const SAMPLES_SHA256: &str = "a6e712af528a2c5f11210ee15f29ed153e499fc324144e9461b1332098520067";

#[derive(Deserialize)]
struct Recording {
    case: String,
    args: Vec<String>,
    exit: i32,
    lines: Vec<Value>,
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/github-bot-create-json-v1")
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn recordings() -> Vec<Recording> {
    serde_json::from_str(SAMPLES_JSON).expect("samples.json parses")
}

fn case_values(case: &str) -> Vec<Value> {
    recordings()
        .into_iter()
        .find(|rec| rec.case == case)
        .unwrap_or_else(|| panic!("no recording named {case}"))
        .lines
}

fn compact(values: &[Value]) -> Vec<Vec<u8>> {
    values
        .iter()
        .map(|value| serde_json::to_vec(value).expect("JSON value serializes"))
        .collect()
}

/// The sample's loopback create address (its port is the producer's stand-in
/// `49152`), read from the fixture rather than written as a literal here.
fn sample_create_url() -> String {
    let lines = case_values("personal-account");
    lines[0]
        .get("url")
        .and_then(Value::as_str)
        .expect("create open line has a url string")
        .to_owned()
}

fn loopback_url(port: u32, path: &str) -> String {
    format!("http://{}:{port}{path}", "127.0.0.1")
}

fn with_create_url(sensitive: Option<Value>, url: &str) -> Value {
    let mut value = json!({
        "event": "open",
        "step": "create",
        "url": url,
    });
    if let Some(flag) = sensitive {
        value["sensitive"] = flag;
    }
    value
}

#[test]
fn the_pinned_samples_are_the_producers_bytes() {
    let sums_bytes = std::fs::read(folder().join("SHA256SUMS")).unwrap();
    assert_eq!(sha256_hex(&sums_bytes), SUMS_SHA256);
    let sums = String::from_utf8(sums_bytes).unwrap();

    let listed: BTreeSet<String> = sums
        .lines()
        .map(|line| {
            let (digest, name) = line.split_once("  ").expect("'<sum>  <name>'");
            let bytes = std::fs::read(folder().join(name)).unwrap();
            assert_eq!(sha256_hex(&bytes), digest, "{name}");
            name.to_owned()
        })
        .collect();
    assert_eq!(listed.len(), 1);
    assert!(listed.contains("samples.json"));
    assert_eq!(
        sha256_hex(&std::fs::read(folder().join("samples.json")).unwrap()),
        SAMPLES_SHA256
    );

    let readme = std::fs::read(folder().join("README.md")).unwrap();
    assert_eq!(sha256_hex(&readme), README_SHA256);

    let held: BTreeSet<String> = std::fs::read_dir(folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "README.md" | "PROVENANCE.md"))
        .collect();
    assert_eq!(held, listed);
}

#[test]
fn all_twenty_seven_recordings_match_readme_end_to_end() {
    let prog_none = Progress::default();
    let prog_create_only = Progress {
        opened_create: true,
        ..Progress::default()
    };
    let prog_install_open_only = Progress {
        opened_install: true,
        ..Progress::default()
    };
    let prog_create_install_open = Progress {
        opened_create: true,
        created: true,
        opened_install: true,
        installed: false,
    };
    let prog_fresh_installed = Progress {
        opened_create: true,
        created: true,
        opened_install: true,
        installed: true,
    };
    let prog_saved_install = Progress {
        opened_create: false,
        created: false,
        opened_install: true,
        installed: true,
    };
    let prog_saved_already_installed = Progress {
        opened_create: false,
        created: false,
        opened_install: false,
        installed: true,
    };

    enum Want {
        Done {
            notices: Option<bool>,
            issue: Option<&'static str>,
        },
        Refused {
            code: &'static str,
            bot: BotState,
        },
    }
    use Want::{Done, Refused};

    let saved_mira = || BotState::Saved {
        slug: "mira-alfonso".to_owned(),
    };
    let expected = [
        (
            "personal-account",
            Done {
                notices: Some(true),
                issue: None,
            },
            prog_fresh_installed,
            None,
        ),
        (
            "organization",
            Done {
                notices: Some(true),
                issue: None,
            },
            prog_fresh_installed,
            None,
        ),
        (
            "replaces-named-bot",
            Done {
                notices: Some(true),
                issue: None,
            },
            prog_fresh_installed,
            Some(Replacement::Slug("fern-bot".to_owned())),
        ),
        (
            "replaces-unnamed-bot",
            Done {
                notices: Some(true),
                issue: None,
            },
            prog_fresh_installed,
            Some(Replacement::Unnamed),
        ),
        (
            "notices-not-connected",
            Done {
                notices: Some(false),
                issue: None,
            },
            prog_fresh_installed,
            None,
        ),
        (
            "notices-unknown",
            Done {
                notices: None,
                issue: None,
            },
            prog_fresh_installed,
            None,
        ),
        (
            "no-destination",
            Done {
                notices: None,
                issue: Some("no_relay"),
            },
            prog_fresh_installed,
            None,
        ),
        (
            "saved-not-installed",
            Done {
                notices: None,
                issue: None,
            },
            prog_saved_install,
            None,
        ),
        (
            "saved-and-installed",
            Done {
                notices: None,
                issue: None,
            },
            prog_saved_already_installed,
            None,
        ),
        (
            "refused-other-computer",
            Refused {
                code: "agent_held_elsewhere",
                bot: BotState::NotOpenedToCreate,
            },
            prog_none,
            None,
        ),
        (
            "refused-check-declined",
            Refused {
                code: "approval_declined",
                bot: BotState::NotOpenedToCreate,
            },
            prog_none,
            None,
        ),
        (
            "refused-notices-full",
            Refused {
                code: "relay_slot_limit",
                bot: BotState::NotOpenedToCreate,
            },
            prog_none,
            None,
        ),
        (
            "refused-vault-not-running",
            Refused {
                code: "vault_unavailable",
                bot: BotState::NotOpenedToCreate,
            },
            prog_none,
            None,
        ),
        (
            "refused-unlisted-reason",
            Refused {
                code: "github_app_failed",
                bot: BotState::NotOpenedToCreate,
            },
            prog_none,
            None,
        ),
        (
            "create-not-finished",
            Refused {
                code: "create_not_finished",
                bot: BotState::MayExistAtGithub,
            },
            prog_create_only,
            None,
        ),
        (
            "code-refused",
            Refused {
                code: "github_app_code_invalid",
                bot: BotState::MayExistAtGithub,
            },
            prog_create_only,
            None,
        ),
        (
            "check-declined-after-github",
            Refused {
                code: "approval_declined",
                bot: BotState::MayExistAtGithub,
            },
            prog_create_only,
            None,
        ),
        (
            "creation-unknown",
            Refused {
                code: "github_app_conversion_unknown",
                bot: BotState::MayExistAtGithub,
            },
            prog_create_only,
            None,
        ),
        (
            "reply-lost-bot-saved",
            Refused {
                code: "github_app_conversion_unknown",
                bot: saved_mira(),
            },
            prog_create_only,
            None,
        ),
        (
            "reply-lost-bot-not-found",
            Refused {
                code: "github_app_conversion_unknown",
                bot: BotState::MayExistAtGithub,
            },
            prog_create_only,
            None,
        ),
        (
            "bot-not-saved",
            Refused {
                code: "github_app_unsaved",
                bot: BotState::UnsavedAtGithub {
                    slug: Some("mira-alfonso".to_owned()),
                },
            },
            prog_create_only,
            None,
        ),
        (
            "install-not-finished",
            Refused {
                code: "install_not_finished",
                bot: saved_mira(),
            },
            prog_create_install_open,
            None,
        ),
        (
            "vault-restarting-during-install",
            Refused {
                code: "vault_unavailable",
                bot: saved_mira(),
            },
            prog_install_open_only,
            None,
        ),
        (
            "bot-removed-during-install",
            Refused {
                code: "not_found",
                bot: BotState::RemovedFromVault,
            },
            prog_install_open_only,
            None,
        ),
        (
            "identity-not-recorded",
            Refused {
                code: "github_identity_conflict",
                bot: saved_mira(),
            },
            prog_fresh_installed,
            None,
        ),
        (
            "notices-not-registered",
            Refused {
                code: "relay_registration_failed",
                bot: saved_mira(),
            },
            prog_fresh_installed,
            None,
        ),
        (
            "refused-invalid-request",
            Refused {
                code: "invalid_params",
                bot: BotState::NotOpenedToCreate,
            },
            prog_none,
            None,
        ),
    ];

    let all = recordings();
    assert_eq!(all.len(), 27, "producer handed over 27 recordings");
    assert_eq!(expected.len(), 27);
    let sample_names: BTreeSet<_> = all.iter().map(|rec| rec.case.as_str()).collect();
    let expected_names: BTreeSet<_> = expected.iter().map(|row| row.0).collect();
    assert_eq!(sample_names.len(), 27, "case names are unique");
    assert_eq!(sample_names, expected_names);

    for rec in &all {
        let case = rec.case.as_str();
        // A recording can inherit the agent ID of the process that made
        // it. Check every case without printing that ID on failure.
        let synthetic = format!("agent_{}", "0123456789abcdef");
        let mut agents = rec.args.windows(2).filter(|pair| pair[0] == "--agent");
        assert!(
            agents.next().is_some_and(|pair| pair[1] == synthetic) && agents.next().is_none(),
            "{case}: expected the example Fonso"
        );
        let (_, want, progress, replaces) = expected.iter().find(|row| row.0 == case).unwrap();
        assert!(rec.args.iter().any(|arg| arg == "--json"), "{case} args");

        let last = rec.lines.last().expect("a recording has lines");
        let last_event = last.get("event").and_then(Value::as_str);
        assert_eq!(
            last_event,
            if rec.exit == 0 {
                Some("done")
            } else {
                Some("refused")
            },
            "{case} terminal event kind vs exit code"
        );

        let lines = compact(&rec.lines);
        let mut reader = RunReader::new();
        for (i, bytes) in lines.iter().enumerate() {
            let pushed = reader.push(bytes);
            if !matches!(pushed, Line::Event(_)) {
                panic!("{case} line {i} was not read as an event");
            }
            assert!(line(bytes) == pushed, "{case} line {i} one-shot vs reader");
            if let Line::Event(event) = &pushed {
                assert_eq!(
                    event.name(),
                    rec.lines[i]
                        .get("event")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    "{case} line {i} event name"
                );
            }
        }
        assert_eq!(reader.progress(), *progress, "{case} live progress");

        let outcome = reader.finish(Some(rec.exit));
        let bulk = run(lines.iter(), Some(rec.exit));
        assert_eq!(outcome, bulk, "{case} streaming vs bulk outcome");

        if let Line::Event(Event::Open(page)) = line(&lines[0]) {
            assert_eq!(page.replaces(), replaces.as_ref(), "{case} replaces");
            match &page {
                OpenPage::Create { url, .. } => {
                    assert!(url.expose() == sample_create_url(), "{case} create expose");
                    assert!(page.url() == sample_create_url(), "{case} create page url");
                    assert!(page.slug().is_none(), "{case} create page has no slug yet");
                }
                OpenPage::Install { url } => {
                    assert_eq!(
                        url,
                        "https://github.com/apps/mira-alfonso/installations/new"
                    );
                    assert_eq!(page.slug(), Some("mira-alfonso"));
                    assert!(page.replaces().is_none());
                }
            }
        }

        match (outcome, want) {
            (Outcome::Done(d), Want::Done { notices, issue }) => {
                assert_eq!(d.done.slug, "mira-alfonso", "{case} done slug");
                assert_eq!(d.done.notices, *notices, "{case} notices");
                assert_eq!(
                    d.done.notice_issue.as_deref(),
                    *issue,
                    "{case} notice_issue"
                );
                assert_eq!(d.progress, *progress, "{case} done progress");
                assert_eq!(
                    d.went_on_with_saved_app(),
                    matches!(case, "saved-not-installed" | "saved-and-installed"),
                    "{case} saved continuation flag"
                );
            }
            (Outcome::Refused(r), Want::Refused { code, bot }) => {
                assert_eq!(r.refusal.code, *code, "{case} refusal code");
                assert_eq!(r.bot, *bot, "{case} bot state");
                assert_eq!(r.progress, *progress, "{case} refused progress");
                assert_eq!(
                    r.refusal.slug.as_deref(),
                    last.get("slug").and_then(Value::as_str),
                    "{case} refused slug field"
                );
                assert_eq!(
                    Some(r.refusal.message.as_str()),
                    last.get("message").and_then(Value::as_str),
                    "{case} message field"
                );
            }
            (other, _) => {
                panic!(
                    "{case}: outcome variant disagrees with exit {}; variant {other:?}",
                    rec.exit
                )
            }
        }
    }
}

#[test]
fn all_five_continue_recordings_match_their_outcomes() {
    let all: Vec<Recording> =
        serde_json::from_str(fixture!("github-bot-create-json-v1.1/samples.json")).unwrap();
    let expected = [
        ("continue-pending", true, None),
        ("continue-installed", false, None),
        ("continue-missing", false, Some("not_found")),
        ("continue-other-slug", false, Some("not_found")),
        ("continue-with-org", false, Some("invalid_params")),
    ];
    assert_eq!(all.len(), expected.len());
    for (recording, (case, opens_install, refusal)) in all.into_iter().zip(expected) {
        assert_eq!(recording.case, case);
        let slug = recording
            .args
            .windows(2)
            .find(|pair| pair[0] == "--continue")
            .map(|pair| pair[1].as_str())
            .unwrap();
        assert_eq!(
            slug,
            if case == "continue-other-slug" {
                "fern-bot"
            } else {
                "mira-alfonso"
            }
        );
        assert_eq!(
            recording.args.iter().any(|arg| arg == "--org"),
            case == "continue-with-org"
        );
        let mut reader = RunReader::new();
        for bytes in compact(&recording.lines) {
            match reader.push(&bytes) {
                Line::Event(Event::Open(page)) => {
                    assert_eq!(page.slug(), Some(slug), "{case}");
                }
                Line::Event(_) => {}
                _ => panic!("a line of {case} did not decode"),
            }
        }
        match (reader.finish(Some(recording.exit)), refusal) {
            (Outcome::Done(outcome), None) => {
                assert!(outcome.went_on_with_saved_app(), "{case}");
                assert_eq!(outcome.done.slug, slug, "{case}");
                assert_eq!(outcome.done.notices, None, "{case}");
                assert_eq!(outcome.progress.opened_install, opens_install, "{case}");
            }
            (Outcome::Refused(outcome), Some(code)) => {
                assert_eq!(outcome.refusal.code, code, "{case}");
                assert_eq!(outcome.progress, Progress::default(), "{case}");
            }
            _ => panic!("unexpected outcome for {case}"),
        }
    }
}

#[test]
fn the_first_matching_refusal_rule_decides_whether_a_slug_is_saved() {
    let slug = "example-app".to_owned();
    let opened = Progress {
        opened_create: true,
        ..Progress::default()
    };
    for (code, carries_slug, progress, want) in [
        (
            "github_app_unsaved",
            true,
            opened,
            BotState::UnsavedAtGithub {
                slug: Some(slug.clone()),
            },
        ),
        (
            "github_app_unsaved",
            false,
            opened,
            BotState::UnsavedAtGithub { slug: None },
        ),
        ("not_found", true, opened, BotState::RemovedFromVault),
        (
            "not_found",
            false,
            Progress::default(),
            BotState::RemovedFromVault,
        ),
        (
            "github_app_conversion_unknown",
            true,
            opened,
            BotState::Saved { slug: slug.clone() },
        ),
        (
            "unrecognised_code",
            true,
            Progress::default(),
            BotState::Saved { slug: slug.clone() },
        ),
        (
            "github_app_conversion_unknown",
            false,
            opened,
            BotState::MayExistAtGithub,
        ),
        (
            "vault_unavailable",
            false,
            Progress::default(),
            BotState::NotOpenedToCreate,
        ),
    ] {
        let refusal = Refusal {
            code: code.into(),
            message: String::new(),
            slug: carries_slug.then(|| slug.clone()),
        };
        assert_eq!(bot_state(&refusal, progress), want, "{code}");
    }
}

#[test]
fn the_five_notice_retry_recordings_are_one_terminal_line_each() {
    use relay_retry::{Outcome, Reader};
    let rows: Vec<Recording> =
        serde_json::from_str(fixture!("github-bot-relay-retry-json-v1/samples.json")).unwrap();
    let expected = [
        ("success", Outcome::Done),
        (
            "relay-unavailable",
            Outcome::Refused("relay_unavailable".into()),
        ),
        (
            "relay-slot-expired",
            Outcome::Refused("relay_slot_expired".into()),
        ),
        ("not-found", Outcome::Refused("not_found".into())),
        ("invalid-params", Outcome::Refused("invalid_params".into())),
    ];
    assert_eq!(rows.len(), expected.len());
    for (row, (case, outcome)) in rows.into_iter().zip(expected) {
        assert_eq!(row.case, case);
        assert_eq!(row.lines.len(), 1);
        assert_eq!(
            row.args,
            if case == "invalid-params" {
                vec!["--json"]
            } else {
                vec!["--slug", "mira-alfonso", "--json"]
            }
        );
        let line = serde_json::to_vec(&row.lines[0]).unwrap();
        let mut reader = Reader::default();
        assert!(reader.push(&line));
        assert_eq!(reader.finish("mira-alfonso", Some(row.exit)), outcome);
        let mut reader = Reader::default();
        assert!(reader.push(&line));
        assert!(!reader.push(&line));
        assert_eq!(
            reader.finish("mira-alfonso", Some(row.exit)),
            Outcome::Unknown
        );
    }
    let mut reader = Reader::default();
    assert!(reader.push(br#"{"event":"done","slug":"different-bot"}"#));
    assert_eq!(reader.finish("mira-alfonso", Some(0)), Outcome::Unknown);
    assert_eq!(
        Reader::default().finish("mira-alfonso", Some(1)),
        Outcome::NeedsUpdate
    );
    assert_eq!(
        Reader::default().finish("mira-alfonso", None),
        Outcome::Unknown
    );
}

#[test]
fn done_and_installed_carry_no_repository_access() {
    // Exhaustive field patterns (no `..`) fail to compile if a field claiming
    // repository access is ever added to these types: README says `installed`
    // and `done` give no permission to write in a repository.
    let done_values = case_values("saved-and-installed");
    assert_eq!(done_values.len(), 2);
    let lines = compact(&done_values);

    match line(&lines[0]) {
        Line::Event(Event::Installed { slug }) => assert_eq!(slug, "mira-alfonso"),
        other => panic!("first line is installed, got {other:?}"),
    }

    let Outcome::Done(done_out) = run(&lines, Some(0)) else {
        panic!("saved-and-installed ends in Done");
    };
    let Done {
        slug,
        notices,
        notice_issue,
    } = &done_out.done;
    assert_eq!(slug, "mira-alfonso");
    assert_eq!(*notices, None);
    assert_eq!(notice_issue.as_deref(), None);
    assert!(done_out.went_on_with_saved_app());
    assert!(!done_out.progress.opened_install);
    assert!(!done_out.progress.created);

    // The other saved continuation: open install -> installed -> done.
    let saved_install = compact(&case_values("saved-not-installed"));
    let Outcome::Done(continued) = run(&saved_install, Some(0)) else {
        panic!("saved-not-installed ends in Done");
    };
    assert!(continued.went_on_with_saved_app());
    assert!(continued.progress.opened_install);
    assert!(continued.progress.installed);
    assert!(!continued.progress.created);
    assert_eq!(continued.done.notices, None);

    // A fresh creation's done does not call itself a saved continuation.
    let fresh = compact(&case_values("personal-account"));
    let Outcome::Done(fresh_done) = run(&fresh, Some(0)) else {
        panic!("personal-account ends in Done");
    };
    assert!(!fresh_done.went_on_with_saved_app());
    assert_eq!(fresh_done.done.notices, Some(true));
}

#[test]
fn create_page_requires_sensitive_true_and_exact_loopback_start_with_nonzero_port() {
    assert!(is_create_url(&sample_create_url()));

    // Other nonzero ports on the exact loopback host and path are accepted.
    for port in [1, 1024, 51234, 65535] {
        let url = loopback_url(port, "/start");
        assert!(
            is_create_url(&url),
            "ephemeral port {port} should be accepted"
        );
        let value = with_create_url(Some(json!(true)), &url);
        assert!(matches!(
            line(&serde_json::to_vec(&value).unwrap()),
            Line::Event(Event::Open(_))
        ));
    }

    let bad_urls = [
        loopback_url(0, "/start"),
        loopback_url(65536, "/start"),
        loopback_url(99999, "/start"),
        loopback_url(49152, ""),
        loopback_url(49152, "/"),
        loopback_url(49152, "/start/"),
        loopback_url(49152, "/Start"),
        loopback_url(49152, "/start/extra"),
        loopback_url(49152, "/start?x=1"),
        loopback_url(49152, "/start#frag"),
        loopback_url(49152, "//start"),
        "http://127.0.0.1/start".to_owned(),
        "http://localhost:49152/start".to_owned(),
        "http://[::1]:49152/start".to_owned(),
        "http://127.0.0.2:49152/start".to_owned(),
        "http://127.1:49152/start".to_owned(),
        "http://0x7f000001:49152/start".to_owned(),
        "https://127.0.0.1:49152/start".to_owned(),
        "http://user@127.0.0.1:49152/start".to_owned(),
        "http://user:pw@127.0.0.1:49152/start".to_owned(),
        "http://127.0.0.1:80/start".to_owned(),
        "http://127.0.0.1:049152/start".to_owned(),
        "http://127.0.0.1:+49152/start".to_owned(),
        format!("{} ", sample_create_url()),
        "https://github.com/apps/mira-alfonso/installations/new".to_owned(),
        String::new(),
        "not a url".to_owned(),
    ];

    let tail = compact(&case_values("personal-account")[1..]);

    for (index, bad) in bad_urls.iter().enumerate() {
        assert!(
            !is_create_url(bad),
            "bad create url at index {index} passed"
        );
        let value = with_create_url(Some(json!(true)), bad);
        let bytes = serde_json::to_vec(&value).unwrap();
        assert_eq!(line(&bytes), Line::Unreadable, "bad url index {index}");

        // Even with a later clean-looking done, a refused create open never yields Done.
        let mut run_lines = vec![bytes];
        run_lines.extend(tail.iter().cloned());
        assert!(
            matches!(run(&run_lines, Some(0)), Outcome::Unknown(_)),
            "bad url index {index}"
        );
    }

    // `sensitive` must be boolean true: false, null, string, number and absent all fail.
    let bad_sensitive = [
        None,
        Some(Value::Null),
        Some(json!(false)),
        Some(json!("true")),
        Some(json!(1)),
        Some(json!([])),
    ];
    for (index, flag) in bad_sensitive.into_iter().enumerate() {
        let value = with_create_url(flag, &sample_create_url());
        let bytes = serde_json::to_vec(&value).unwrap();
        assert_eq!(line(&bytes), Line::Unreadable, "sensitive case {index}");
    }
}

#[test]
fn install_page_accepts_only_the_exact_github_install_form() {
    for (address, expected_slug) in [
        (
            "https://github.com/apps/mira-alfonso/installations/new",
            "mira-alfonso",
        ),
        ("https://github.com/apps/a/installations/new", "a"),
        (
            "https://github.com/apps/Fern-Bot_2/installations/new",
            "Fern-Bot_2",
        ),
    ] {
        assert_eq!(install_slug(address), Some(expected_slug));
        let value = json!({"event": "open", "step": "install", "url": address});
        let bytes = serde_json::to_vec(&value).unwrap();
        match line(&bytes) {
            Line::Event(Event::Open(page @ OpenPage::Install { .. })) => {
                assert!(page.url() == address);
                assert_eq!(page.slug(), Some(expected_slug));
                assert_eq!(page.replaces(), None);
            }
            other => panic!("valid install page not accepted: {other:?}"),
        }
    }

    let bad = [
        "http://github.com/apps/mira-alfonso/installations/new",
        "https://github.com:443/apps/mira-alfonso/installations/new",
        "https://github.com:8443/apps/mira-alfonso/installations/new",
        "https://github.com.example.org/apps/mira-alfonso/installations/new",
        "https://user@github.com/apps/mira-alfonso/installations/new",
        "https://github.com/apps//installations/new",
        "https://github.com/apps/mira-alfonso/installations",
        "https://github.com/apps/mira-alfonso/installations/new/",
        "https://github.com/apps/mira-alfonso/installations/new?x=1",
        "https://github.com/apps/mira-alfonso/installations/new#top",
        "https://github.com/apps/mira-alfonso/extra/installations/new",
        "https://github.com/apps/mira-alfonso/other/installations/new",
        "https://github.com/apps/../installations/new",
        "https://github.com/apps/a%2Fb/installations/new",
        "https://github.com/apps/mira-alfonso/installations/new ",
        "github.com/apps/mira-alfonso/installations/new",
        "",
    ];
    for (index, address) in bad.iter().enumerate() {
        assert_eq!(install_slug(address), None, "install url index {index}");
        let value = json!({"event": "open", "step": "install", "url": address});
        let bytes = serde_json::to_vec(&value).unwrap();
        assert_eq!(line(&bytes), Line::Unreadable, "install url index {index}");
        assert!(
            matches!(run([&bytes[..]], Some(0)), Outcome::Unknown(_)),
            "install url index {index}"
        );
    }

    // A create address offered as an install page (or the reverse) is never accepted.
    let cross = json!({"event": "open", "step": "install", "url": sample_create_url()});
    assert_eq!(line(&serde_json::to_vec(&cross).unwrap()), Line::Unreadable);

    // An unknown step name is never an openable page.
    let unknown_step = json!({
        "event": "open",
        "step": "uninstall",
        "url": "https://github.com/apps/mira-alfonso/installations/new",
        "sensitive": true
    });
    let bytes = serde_json::to_vec(&unknown_step).unwrap();
    assert_eq!(line(&bytes), Line::Unreadable);
    assert!(matches!(run([&bytes[..]], Some(0)), Outcome::Unknown(_)));

    // Opening a page is pure data: the same input decodes identically twice.
    let install_line = compact(&case_values("saved-not-installed")[0..1]);
    assert_eq!(line(&install_line[0]), line(&install_line[0]));
}

#[test]
fn replacement_evidence_keeps_slug_or_bool_and_refuses_other_values() {
    for (case, want) in [
        ("personal-account", None),
        (
            "replaces-named-bot",
            Some(Replacement::Slug("fern-bot".to_owned())),
        ),
        ("replaces-unnamed-bot", Some(Replacement::Unnamed)),
    ] {
        let lines = compact(&case_values(case)[0..1]);
        let Line::Event(Event::Open(page)) = line(&lines[0]) else {
            panic!("{case} first line should be open");
        };
        assert_eq!(page.replaces(), want.as_ref(), "{case}");
    }

    // Explicit null behaves as absent (serde_json null).
    let null_replaces = with_replaces(Value::Null);
    let Line::Event(Event::Open(null_page)) = line(&serde_json::to_vec(&null_replaces).unwrap())
    else {
        panic!("null replaces reads as open");
    };
    assert_eq!(null_page.replaces(), None);

    // A future bot slug string in replaces is kept.
    let named = with_replaces(json!("other-bot-slug"));
    let Line::Event(Event::Open(named_page)) = line(&serde_json::to_vec(&named).unwrap()) else {
        panic!("string replaces reads as open");
    };
    assert_eq!(
        named_page.replaces(),
        Some(&Replacement::Slug("other-bot-slug".to_owned()))
    );

    // Anything else must never be silently dropped into "no replacement":
    // the line is unreadable and the whole run's outcome is unknown.
    let bad = [
        json!(false),
        json!(""),
        json!("with space"),
        json!(0),
        json!(1),
        json!(["fern-bot"]),
        json!({"slug": "fern-bot"}),
    ];
    let tail = compact(&case_values("personal-account")[1..]);
    for (index, value) in bad.into_iter().enumerate() {
        let line_value = with_replaces(value);
        let bytes = serde_json::to_vec(&line_value).unwrap();
        assert_eq!(line(&bytes), Line::Unreadable, "replaces index {index}");

        let mut all = vec![bytes];
        all.extend(tail.iter().cloned());
        assert_eq!(
            run(&all, Some(0)),
            Outcome::Unknown(UnknownReason::UnreadableLine),
            "replaces index {index} run outcome"
        );
    }
}

fn with_replaces(value: Value) -> Value {
    json!({
        "event": "open",
        "step": "create",
        "url": sample_create_url(),
        "sensitive": true,
        "replaces": value,
    })
}

#[test]
fn create_url_is_hidden_in_debug_and_absent_from_errors_and_unknown_outcomes() {
    for case in ["personal-account", "replaces-named-bot"] {
        let bytes = compact(&case_values(case)[0..1]);
        let parsed = line(&bytes[0]);
        let line_debug = format!("{parsed:?}");
        assert!(!line_debug.contains("49152"), "port in Line Debug");
        assert!(!line_debug.contains("127.0.0.1"), "host in Line Debug");
        assert!(!line_debug.contains("/start"), "path in Line Debug");

        let Line::Event(event) = &parsed else {
            panic!("create open decodes to event");
        };
        let event_debug = format!("{event:?}");
        assert!(!event_debug.contains("49152"), "port in Event Debug");
        assert!(!event_debug.contains("127.0.0.1"), "host in Event Debug");

        let Event::Open(page) = event else {
            panic!("open event");
        };
        let page_debug = format!("{page:?}");
        assert!(!page_debug.contains("49152"), "port in OpenPage Debug");
        assert!(!page_debug.contains("127.0.0.1"), "host in OpenPage Debug");

        let OpenPage::Create { url, .. } = page else {
            panic!("create page");
        };
        assert_eq!(format!("{url:?}"), "CreateUrl(<hidden>)");
        assert!(url.expose() == sample_create_url());
    }

    // A rejected create URL leaves nothing behind in Line or in run outcome.
    let marked = loopback_url(0, "/start");
    let bad = serde_json::to_vec(&with_create_url(Some(json!(true)), &marked)).unwrap();
    let rejected = line(&bad);
    assert_eq!(rejected, Line::Unreadable);
    assert_eq!(format!("{rejected:?}"), "Unreadable");
    let outcome = run([&bad[..]], Some(0));
    assert_eq!(outcome, Outcome::Unknown(UnknownReason::UnreadableLine));
    let outcome_debug = format!("{outcome:?}");
    assert!(
        !outcome_debug.contains("127.0.0.1"),
        "host in Unknown Debug"
    );
    assert!(!outcome_debug.contains("49152"), "port in Unknown Debug");

    // Even an `event` field that tries to smuggle a URL comes out of Unknown
    // stripped of everything that makes it an address.
    let hostile = serde_json::to_vec(&json!({"event": sample_create_url()})).unwrap();
    let Line::Unknown(name) = line(&hostile) else {
        panic!("unknown event kind");
    };
    assert!(!name.contains("://"), "scheme separator kept");
    assert!(!name.contains('/'), "slash kept");
    assert!(name.len() <= 48, "name length capped");
    assert!(matches!(
        run([&hostile[..]], Some(0)),
        Outcome::Unknown(UnknownReason::UnknownEvent)
    ));
}

#[test]
fn missing_terminal_gives_unknown_not_a_bot_state_or_done() {
    let lines = compact(&case_values("personal-account"));
    for prefix_len in 0..lines.len() {
        for exit in [Some(0), Some(1), Some(5), None] {
            let outcome = run(lines[..prefix_len].iter(), exit);
            assert_eq!(
                outcome,
                Outcome::Unknown(UnknownReason::MissingTerminal),
                "prefix length {prefix_len} exit {exit:?}"
            );
        }
    }

    // `open create` followed by silence and exit 1 is NOT a `refused` outcome,
    // even though a `refused` line arriving next would have put its bot state
    // at `MayExistAtGithub`.
    let create_only = compact(&case_values("create-not-finished")[0..1]);
    assert_eq!(
        run(&create_only, Some(1)),
        Outcome::Unknown(UnknownReason::MissingTerminal)
    );

    // Empty output is never treated as a refusal or as success, whatever the exit code.
    for exit in [Some(0), Some(1), Some(7), None] {
        assert_eq!(
            run(std::iter::empty::<&[u8]>(), exit),
            Outcome::Unknown(UnknownReason::MissingTerminal),
            "empty output exit {exit:?}"
        );
    }
}

#[test]
fn exit_code_must_agree_with_terminal_and_exist() {
    let done_lines = compact(&case_values("personal-account"));
    for exit in [Some(1), Some(5), Some(7), None] {
        assert_eq!(
            run(&done_lines, exit),
            Outcome::Unknown(UnknownReason::ExitCodeMismatch),
            "done with exit {exit:?}"
        );
    }

    let refused_lines = compact(&case_values("refused-other-computer"));
    for exit in [Some(0), None] {
        assert_eq!(
            run(&refused_lines, exit),
            Outcome::Unknown(UnknownReason::ExitCodeMismatch),
            "refused with exit {exit:?}"
        );
    }

    // Nonzero exit codes of any value are fine for `refused` (samples use 1, 3, 5, 7).
    for case in [
        "refused-check-declined",
        "reply-lost-bot-saved",
        "vault-restarting-during-install",
    ] {
        let rec = recordings().into_iter().find(|r| r.case == case).unwrap();
        let lines = compact(&rec.lines);
        assert!(
            matches!(run(&lines, Some(rec.exit)), Outcome::Refused(_)),
            "{case}"
        );
    }
}

#[test]
fn anything_after_terminal_gives_unknown_and_is_not_handed_to_caller_as_event() {
    let base = compact(&case_values("personal-account"));
    let extras = [
        base[4].clone(),
        base[0].clone(),
        base[2].clone(),
        serde_json::to_vec(&case_values("refused-other-computer")[0]).unwrap(),
        b"not even json".to_vec(),
    ];
    for (index, extra) in extras.into_iter().enumerate() {
        let mut reader = RunReader::new();
        for bytes in &base {
            assert!(
                matches!(reader.push(bytes), Line::Event(_)),
                "base line {index}"
            );
        }
        assert_eq!(
            reader.push(&extra),
            Line::Unreadable,
            "after done extra {index}"
        );
        assert_eq!(
            reader.push(&base[0]),
            Line::Unreadable,
            "second after done {index}"
        );
        assert_eq!(
            reader.finish(Some(0)),
            Outcome::Unknown(UnknownReason::AfterTerminal),
            "after done outcome {index}"
        );
    }

    // After a `refused` line the run is over too, even when the exit code matches it.
    let refused_base = compact(&case_values("refused-other-computer"));
    let mut reader = RunReader::new();
    for bytes in &refused_base {
        reader.push(bytes);
    }
    assert_eq!(reader.push(&base[0]), Line::Unreadable);
    assert_eq!(
        reader.finish(Some(1)),
        Outcome::Unknown(UnknownReason::AfterTerminal)
    );
}

#[test]
fn unreadable_or_unknown_lines_poison_the_run_even_before_a_clean_done() {
    let bad_lines = [
        Vec::new(),
        b"error: unexpected argument '--json' found".to_vec(),
        b"[]".to_vec(),
        b"null".to_vec(),
        b"123".to_vec(),
        b"{}".to_vec(),
        br#"{"event":"open"}"#.to_vec(),
        br#"{"event":"open","step":"create","url":7,"sensitive":true}"#.to_vec(),
        br#"{"event":"created","slug":"mira-alfonso"}"#.to_vec(),
        br#"{"event":"installed"}"#.to_vec(),
        br#"{"event":"done"}"#.to_vec(),
        br#"{"event":"done","slug":"mira-alfonso","notices":"yes"}"#.to_vec(),
        br#"{"event":"refused","code":"approval_declined","message":"Declined.","slug":7}"#
            .to_vec(),
        br#"{"event":"refused","code":"","message":"Empty code."}"#.to_vec(),
    ];

    let base_values = case_values("personal-account");
    let mut with_prefix = Vec::new();
    for (index, bad) in bad_lines.into_iter().enumerate() {
        assert_eq!(line(&bad), Line::Unreadable, "bad line {index}");
        with_prefix.clear();
        with_prefix.push(serde_json::to_vec(&base_values[0]).unwrap());
        with_prefix.push(bad);
        with_prefix.extend(compact(&base_values[1..]));
        assert_eq!(
            run(&with_prefix, Some(0)),
            Outcome::Unknown(UnknownReason::UnreadableLine),
            "run with bad line {index}"
        );
    }

    // Non-JSON line (not a JSON value at all) in the middle also poisons the run.
    let mut non_json_run = compact(&case_values("personal-account"));
    non_json_run.insert(1, b"plain text noise".to_vec());
    assert_eq!(
        run(&non_json_run, Some(0)),
        Outcome::Unknown(UnknownReason::UnreadableLine)
    );

    // An unknown `event` name is passed through `line` by name, but the run's
    // outcome is unknown rather than assumed fine.
    let unknown_event = serde_json::to_vec(&json!({"event": "progress", "percent": 40})).unwrap();
    assert_eq!(line(&unknown_event), Line::Unknown("progress".to_owned()));
    let mut mixed = compact(&case_values("personal-account"));
    mixed.insert(1, unknown_event);
    assert_eq!(
        run(&mixed, Some(0)),
        Outcome::Unknown(UnknownReason::UnknownEvent)
    );
}

#[test]
fn a_refusal_without_a_message_keeps_its_code_and_bot_state() {
    let bytes = br#"{"event":"refused","code":"not_found"}"#;
    let Outcome::Refused(outcome) = run([bytes], Some(1)) else {
        panic!("a missing message does not obscure the outcome");
    };
    assert_eq!(outcome.refusal.code, "not_found");
    assert!(outcome.refusal.message.is_empty());
    assert_eq!(outcome.bot, BotState::RemovedFromVault);
}

#[test]
fn out_of_order_or_repeated_events_give_unknown() {
    let v = case_values("personal-account");
    let b = compact(&v);
    let sequences: [Vec<&[u8]>; 10] = [
        vec![&b[1], &b[2], &b[3], &b[4]], // created without open create
        vec![&b[0], &b[0], &b[1], &b[2], &b[3], &b[4]], // two open create
        vec![&b[0], &b[1], &b[1], &b[2], &b[3], &b[4]], // two created
        vec![&b[0], &b[1], &b[2], &b[2], &b[3], &b[4]], // two open install
        vec![&b[0], &b[1], &b[2], &b[3], &b[3], &b[4]], // two installed
        vec![&b[0], &b[1], &b[2], &b[4]], // done without installed
        vec![&b[2], &b[4]],               // open install then done without installed
        vec![&b[2], &b[0], &b[1], &b[3], &b[4]], // open create after open install
        vec![&b[0], &b[2], &b[1], &b[3], &b[4]], // created after open install
        vec![&b[1], &b[0], &b[2], &b[3], &b[4]], // open create after created
    ];
    for (index, seq) in sequences.into_iter().enumerate() {
        assert_eq!(
            run(seq, Some(0)),
            Outcome::Unknown(UnknownReason::OutOfOrder),
            "out-of-order sequence {index}"
        );
    }
}

#[test]
fn disagreeing_slugs_give_unknown() {
    let mut values = case_values("personal-account");

    // install open URL names a different slug from created.
    values[2]["url"] = json!("https://github.com/apps/other-bot/installations/new");
    assert_eq!(
        run(compact(&values), Some(0)),
        Outcome::Unknown(UnknownReason::SlugMismatch)
    );

    // installed names a different slug.
    let mut values = case_values("personal-account");
    values[3]["slug"] = json!("other-bot");
    assert_eq!(
        run(compact(&values), Some(0)),
        Outcome::Unknown(UnknownReason::SlugMismatch)
    );

    // done names a different slug.
    let mut values = case_values("personal-account");
    values[4]["slug"] = json!("other-bot");
    assert_eq!(
        run(compact(&values), Some(0)),
        Outcome::Unknown(UnknownReason::SlugMismatch)
    );

    // refused names a different slug from the bot already being worked on.
    let mut refused_values = case_values("install-not-finished");
    let last = refused_values.len() - 1;
    refused_values[last]["slug"] = json!("other-bot");
    assert_eq!(
        run(compact(&refused_values), Some(1)),
        Outcome::Unknown(UnknownReason::SlugMismatch)
    );
}

#[test]
fn refused_bot_state_applies_the_readme_first_match_order() {
    let refusal = |code: &str, slug: Option<&str>| Refusal {
        code: code.to_owned(),
        message: "Producer sentence.".to_owned(),
        slug: slug.map(str::to_owned),
    };
    let create_progress = Progress {
        opened_create: true,
        ..Progress::default()
    };

    // `github_app_unsaved` takes precedence over a slug on the line and over
    // an earlier open for create.
    assert_eq!(
        bot_state(
            &refusal("github_app_unsaved", Some("mira-alfonso")),
            create_progress
        ),
        BotState::UnsavedAtGithub {
            slug: Some("mira-alfonso".to_owned())
        }
    );
    assert_eq!(
        bot_state(&refusal("github_app_unsaved", None), create_progress),
        BotState::UnsavedAtGithub { slug: None }
    );

    // `not_found` takes precedence over a slug on the line and over an
    // earlier open for create.
    assert_eq!(
        bot_state(&refusal("not_found", Some("mira-alfonso")), create_progress),
        BotState::RemovedFromVault
    );

    // A slug on the line takes precedence over an earlier open for create.
    assert_eq!(
        bot_state(
            &refusal("some_future_code", Some("mira-alfonso")),
            create_progress
        ),
        BotState::Saved {
            slug: "mira-alfonso".to_owned()
        }
    );

    // An earlier open for create means the bot may exist at GitHub; without
    // one, the run did not open GitHub to create a bot.
    assert_eq!(
        bot_state(&refusal("some_future_code", None), create_progress),
        BotState::MayExistAtGithub
    );
    assert_eq!(
        bot_state(&refusal("some_future_code", None), Progress::default()),
        BotState::NotOpenedToCreate
    );

    // End-to-end through the run reader, not just the helper.
    let create_lines = compact(&case_values("personal-account")[0..1]);
    let open_create = &create_lines[0];
    let unsaved_no_slug = serde_json::to_vec(&json!({
        "event": "refused",
        "code": "github_app_unsaved",
        "message": "Vault could not save it."
    }))
    .unwrap();
    let Outcome::Refused(r) = run(
        [open_create.as_slice(), unsaved_no_slug.as_slice()],
        Some(1),
    ) else {
        panic!("expected refused outcome");
    };
    assert_eq!(r.bot, BotState::UnsavedAtGithub { slug: None });
    assert_eq!(r.refusal.slug, None);
}

#[test]
fn later_version_refusal_codes_are_kept_and_never_become_unreadable() {
    let value = json!({
        "event": "refused",
        "code": "brand_new_code_2099",
        "message": "A sentence from a later version. And another sentence."
    });
    let bytes = serde_json::to_vec(&value).unwrap();
    let Line::Event(Event::Refused(r)) = line(&bytes) else {
        panic!("unknown code must still be a refusal");
    };
    assert_eq!(r.code, "brand_new_code_2099");
    assert_eq!(
        r.message,
        "A sentence from a later version. And another sentence."
    );

    let Outcome::Refused(out) = run([&bytes[..]], Some(42)) else {
        panic!("unknown code with nonzero exit is Refused");
    };
    assert_eq!(out.refusal.code, "brand_new_code_2099");
    assert_eq!(out.bot, BotState::NotOpenedToCreate);
}

#[test]
fn slug_identifies_the_bot_name_is_only_suggested_and_crlf_is_fine() {
    let created =
        json!({"event": "created", "slug": "real-slug", "name": "Suggested Name (editable)"});
    let created_bytes = serde_json::to_vec(&created).unwrap();
    assert_eq!(
        line(&created_bytes),
        Line::Event(Event::Created {
            slug: "real-slug".to_owned(),
            name: "Suggested Name (editable)".to_owned(),
        })
    );

    // Missing name or slug on created is unreadable.
    let no_name = serde_json::to_vec(&json!({"event": "created", "slug": "real-slug"})).unwrap();
    assert_eq!(line(&no_name), Line::Unreadable);
    let no_slug =
        serde_json::to_vec(&json!({"event": "created", "name": "Suggested Name"})).unwrap();
    assert_eq!(line(&no_slug), Line::Unreadable);

    // A different `name` from `slug` never disturbs slug-based matching through to done.
    let mut lines = compact(&case_values("personal-account")[0..1]);
    lines.push(created_bytes);
    lines.push(br#"{"event":"open","step":"install","url":"https://github.com/apps/real-slug/installations/new"}"#.to_vec());
    lines.push(br#"{"event":"installed","slug":"real-slug"}"#.to_vec());
    lines.push(br#"{"event":"done","slug":"real-slug","notices":true}"#.to_vec());
    let Outcome::Done(done) = run(&lines, Some(0)) else {
        panic!("run with distinct name and slug finishes in Done");
    };
    assert_eq!(done.done.slug, "real-slug");

    // Lines carrying their line ending still decode.
    let mut with_crlf = compact(&case_values("personal-account")[0..1])[0].clone();
    with_crlf.extend_from_slice(b"\r\n");
    assert!(matches!(line(&with_crlf), Line::Event(Event::Open(_))));
}

#[test]
fn push_returns_no_later_lines_after_an_unreadable_line_and_keeps_first_cause() {
    let values = case_values("personal-account");
    let bytes = compact(&values);
    let mut reader = RunReader::new();

    assert!(matches!(
        reader.push(&bytes[0]),
        Line::Event(Event::Open(OpenPage::Create { .. }))
    ));
    assert!(reader.progress().opened_create);

    assert_eq!(reader.push(b"not json at all"), Line::Unreadable);

    // Later lines include ones valid on their own (open create, open install,
    // done) and ones that would be out of order or after a terminal.
    for (index, later) in [
        &bytes[1],
        &bytes[0],
        &bytes[2],
        &bytes[3],
        &bytes[4],
        b"another bad line".as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            reader.push(later),
            Line::Unreadable,
            "later line {index} after unreadable must not be handed out"
        );
    }
    assert_eq!(
        reader.progress(),
        Progress {
            opened_create: true,
            ..Progress::default()
        },
        "progress stops advancing after first problem"
    );
    assert_eq!(
        reader.finish(Some(0)),
        Outcome::Unknown(UnknownReason::UnreadableLine),
        "first cause kept in finish"
    );
}

#[test]
fn push_returns_no_later_lines_after_an_unknown_event_and_keeps_first_cause() {
    let unknown_event = serde_json::to_vec(&json!({"event": "progress", "percent": 5})).unwrap();
    let bytes = compact(&case_values("personal-account"));
    let refused = compact(&case_values("refused-other-computer"));

    let mut reader = RunReader::new();
    assert_eq!(
        reader.push(&unknown_event),
        Line::Unknown("progress".to_owned())
    );
    for (index, later) in [
        &bytes[0],
        &bytes[1],
        &bytes[2],
        &bytes[3],
        &bytes[4],
        &refused[0],
        &unknown_event,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            reader.push(later),
            Line::Unreadable,
            "later line {index} after unknown event must not be handed out"
        );
    }
    assert_eq!(
        reader.finish(Some(0)),
        Outcome::Unknown(UnknownReason::UnknownEvent),
        "finish keeps UnknownEvent, not a later terminal or order cause"
    );
}

#[test]
fn push_returns_no_later_pages_after_an_inconsistent_line_and_keeps_first_cause() {
    let bytes = compact(&case_values("personal-account"));

    // Inconsistent order first (created before open create): a later open create
    // that would be valid on its own must never be returned as a page.
    let mut reader = RunReader::new();
    assert_eq!(reader.push(&bytes[1]), Line::Unreadable);
    for (index, later) in [&bytes[0], &bytes[2], &bytes[3], &bytes[4]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            reader.push(later),
            Line::Unreadable,
            "later line {index} after OutOfOrder"
        );
    }
    assert_eq!(
        reader.finish(Some(0)),
        Outcome::Unknown(UnknownReason::OutOfOrder)
    );

    // Slug mismatch first: no later done is recorded as a terminal, so finish
    // keeps SlugMismatch rather than ExitCodeMismatch or a Done outcome.
    let mut mismatch_lines = case_values("personal-account");
    mismatch_lines[3]["slug"] = json!("other-bot");
    let mismatch = compact(&mismatch_lines);
    let mut reader = RunReader::new();
    assert!(matches!(
        reader.push(&mismatch[0]),
        Line::Event(Event::Open(_))
    ));
    assert!(matches!(
        reader.push(&mismatch[1]),
        Line::Event(Event::Created { .. })
    ));
    assert_eq!(reader.push(&mismatch[3]), Line::Unreadable);
    assert_eq!(reader.push(&mismatch[2]), Line::Unreadable);
    assert_eq!(reader.push(&mismatch[4]), Line::Unreadable);
    assert_eq!(
        reader.finish(Some(0)),
        Outcome::Unknown(UnknownReason::SlugMismatch),
        "first SlugMismatch kept, done after it ignored"
    );
}

#[test]
fn push_rejects_install_or_installed_after_create_open_before_created() {
    let values = case_values("personal-account");
    let bytes = compact(&values);

    // Create open, then open install before created: push on that open install
    // must itself say Unreadable, and no later line may be an event.
    let mut reader = RunReader::new();
    assert!(matches!(
        reader.push(&bytes[0]),
        Line::Event(Event::Open(OpenPage::Create { .. }))
    ));
    assert_eq!(reader.push(&bytes[2]), Line::Unreadable);
    for (index, later) in [&bytes[1], &bytes[2], &bytes[3], &bytes[4]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            reader.push(later),
            Line::Unreadable,
            "line {index} after early open install"
        );
    }
    assert_eq!(
        reader.finish(Some(0)),
        Outcome::Unknown(UnknownReason::OutOfOrder)
    );

    // Create open, then installed before created (and before open install).
    let mut reader = RunReader::new();
    assert!(matches!(
        reader.push(&bytes[0]),
        Line::Event(Event::Open(OpenPage::Create { .. }))
    ));
    assert_eq!(reader.push(&bytes[3]), Line::Unreadable);
    for (index, later) in [&bytes[1], &bytes[2], &bytes[3], &bytes[4]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            reader.push(later),
            Line::Unreadable,
            "line {index} after early installed"
        );
    }
    assert_eq!(
        reader.finish(Some(0)),
        Outcome::Unknown(UnknownReason::OutOfOrder)
    );

    // A refusal right after create open without created is still valid and is
    // still delivered by push (not swallowed as out of order).
    let early_refused = compact(&case_values("create-not-finished"));
    let mut reader = RunReader::new();
    assert!(matches!(
        reader.push(&early_refused[0]),
        Line::Event(Event::Open(OpenPage::Create { .. }))
    ));
    assert!(matches!(
        reader.push(&early_refused[1]),
        Line::Event(Event::Refused(_))
    ));
    let Outcome::Refused(r) = reader.finish(Some(1)) else {
        panic!("refused right after create open stays Refused");
    };
    assert_eq!(r.bot, BotState::MayExistAtGithub);
}

#[test]
fn push_accepts_both_saved_continuations_and_install_started_refusals() {
    for (case, exit, want_open_install) in [
        ("saved-not-installed", 0, true),
        ("saved-and-installed", 0, false),
        ("vault-restarting-during-install", 3, true),
        ("bot-removed-during-install", 1, true),
    ] {
        let lines = compact(&case_values(case));
        let mut reader = RunReader::new();
        for (index, line_bytes) in lines.iter().enumerate() {
            let pushed = reader.push(line_bytes);
            if !matches!(pushed, Line::Event(_)) {
                panic!("{case} line {index} rejected by push");
            }
        }
        let outcome = reader.finish(Some(exit));
        if exit == 0 {
            let Outcome::Done(done) = outcome else {
                panic!("{case} should finish Done");
            };
            assert!(done.went_on_with_saved_app());
            assert_eq!(done.progress.opened_install, want_open_install);
            assert!(done.progress.installed);
            assert!(!done.progress.opened_create);
            assert!(!done.progress.created);
        } else {
            let Outcome::Refused(refused) = outcome else {
                panic!("{case} should finish Refused");
            };
            assert!(!refused.progress.created);
            assert!(!refused.progress.opened_create);
            assert!(refused.progress.opened_install);
        }
    }
}
