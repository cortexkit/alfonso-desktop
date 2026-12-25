use super::*;
use crate::wire::recognition::{
    Button, Description, LaunchCheck, Page, Platform, Report, RunningProgram, Verdict,
};
use serde_json::Value;
use subc_control::{AppTrustReply, ConnectionDescribeReply, ConnectionDevBuild};
use subc_protocol::peer::OperatorApp;

/// The hash in the fixture samples.
const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
const COMMAND: &str = "ck app trust \"/Applications/Alfonso.app\"";

macro_rules! sample {
    ($name:literal) => {
        serde_json::from_str(include_str!(concat!(
            "../../../../../../fixtures/app-trust-v1/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

fn asked() -> Cdhash {
    Cdhash::read(HASH).unwrap()
}

fn untrusted(can_ask: bool) -> Recovery {
    Recovery::Untrusted {
        cdhash: asked(),
        can_ask,
    }
}

fn refused(code: &str, reason: Option<&str>) -> Answer {
    let mut error = ErrorBody::new(code, "words of the service");
    error.detail = reason.map(|reason| serde_json::json!({ "reason": reason }));
    Answer::Refused(error)
}

/// An approval whose one attempt ended with `outcome`.
fn after(outcome: Outcome) -> Approval {
    let mut approval = Approval::default();
    assert!(approval.begin() && approval.ended(outcome));
    approval
}

/// The client sends the hash its connection reported, so a request made from
/// another one must not go out over it.
#[test]
fn a_request_goes_only_over_a_connection_that_reported_the_same_build() {
    let untrusted = |cdhash: &str| ConnectionDevBuild::Untrusted {
        cdhash: cdhash.into(),
    };
    assert!(names(Some(&untrusted(HASH)), &asked()));
    assert!(!names(Some(&untrusted(&"f".repeat(40))), &asked()));
    assert!(!names(Some(&untrusted(&HASH[..39])), &asked()));
    assert!(!names(None, &asked()));
    let reply: ConnectionDescribeReply = sample!("connection-describe-ineligible");
    assert!(!names(reply.dev_build.as_ref(), &asked()));
}

/// The client hands a refusal on in parts, and each of them counts.
#[test]
fn a_refusal_keeps_its_code_its_words_and_its_reason() {
    let error: ErrorBody = sample!("app-trust-operator-declined");
    let answer = Answer::of(Err(AppTrustError::Refused {
        code: error.code.clone(),
        message: error.message.clone(),
        detail: error.detail.clone(),
    }));
    assert_eq!(answer.outcome(&asked()), Outcome::Declined);
    assert_eq!(
        answer.for_log(&asked()),
        Answer::Refused(error).for_log(&asked())
    );
    let unsupported = Answer::of(Err(AppTrustError::Unsupported));
    assert_eq!(unsupported.outcome(&asked()), Outcome::NotSent);
}

/// Subconscious is asked only where the answer can matter, and the button
/// needs all of it: the report, its whole hash, the service's word and the
/// program still in its place.
#[test]
fn each_missing_condition_removes_the_button() {
    let build = |cdhash: &str| ConnectionDevBuild::Untrusted {
        cdhash: cdhash.into(),
    };
    let whole = build(HASH);
    let short = build(&HASH[..39]);
    let app = OperatorApp::new("alfonso-desktop", 7);
    let button = |platform, operator_app, dev_build, can_ask, command: Option<&str>| {
        let description = Description::Described {
            operator_app,
            dev_build,
        };
        let verdict = Report {
            description,
            launch_check: LaunchCheck::NotAsked,
            can_ask,
            pid: 7,
            platform,
        }
        .verdict();
        let page = match verdict {
            Verdict::Open => None,
            Verdict::Recovery(state) => {
                Some(state.page(command.map(str::to_owned), &Approval::default(), false))
            }
        };
        (
            description.leads_to_trust_check(platform),
            page.and_then(|page| page.button()) == Some(Button::Trust),
        )
    };
    use Platform::{MacOs, WindowsOrLinux};
    let there = Some(COMMAND);
    assert_eq!(
        button(MacOs, None, Some(&whole), true, there),
        (true, true),
        "with everything there"
    );
    for (what, got, expected) in [
        (
            "the service can't be asked",
            button(MacOs, None, Some(&whole), false, there),
            (true, false),
        ),
        (
            "the program was replaced",
            button(MacOs, None, Some(&whole), true, None),
            (true, false),
        ),
        (
            "half a hash",
            button(MacOs, None, Some(&short), true, there),
            (false, false),
        ),
        (
            "recognised as well",
            button(MacOs, Some(&app), Some(&whole), true, there),
            (false, false),
        ),
        (
            "no development build",
            button(MacOs, None, None, true, there),
            (false, false),
        ),
        (
            "another system",
            button(WindowsOrLinux, None, Some(&whole), true, there),
            (false, false),
        ),
    ] {
        assert_eq!(got, expected, "{what}");
    }

    macro_rules! described {
        ($name:literal) => {{
            let reply: ConnectionDescribeReply = sample!($name);
            Description::Described {
                operator_app: reply.operator_app.as_ref(),
                dev_build: reply.dev_build.as_ref(),
            }
            .leads_to_trust_check(MacOs)
        }};
    }
    assert!(described!("connection-describe-untrusted"));
    assert!(!described!("connection-describe-ineligible"));
    assert!(!described!("connection-describe-unavailable"));
    assert!(!described!("connection-describe-unknown-status"));
    assert!(!described!("connection-describe-neither"));
    assert!(!described!("connection-describe-operator-app"));
    for description in [
        Description::NoSuchCheck,
        Description::Refused,
        Description::Unreadable,
        Description::Unfinished,
    ] {
        assert!(!description.leads_to_trust_check(MacOs));
    }
}

#[test]
fn a_request_names_the_bundle_and_the_whole_hash_of_the_program_that_runs() {
    let file = |file| {
        Some(FileIdentity {
            device: 1,
            file,
            size: 3,
            modified: (4, 5),
        })
    };
    let running = |path: &str| RunningProgram::remember_as(path.into(), |_| file(2)).unwrap();
    let program = running("/absolute/path/Alfonso.app/Contents/MacOS/alfonso-desktop");
    let request = program.trust_request_by(&asked(), |_| file(2)).unwrap();
    let expected: Value = sample!("app-trust-request-expected-cdhash");
    assert_eq!(request.path(), expected["path"]);
    assert_eq!(request.cdhash().0, expected["expected_cdhash"]);
    assert_eq!(
        Operation::trust_build(&request),
        Operation {
            kind: "app.trust",
            target: "/absolute/path/Alfonso.app".into(),
            choice: HASH.into(),
        }
    );
    // Replaced, gone, or not in a bundle: exactly where there is no command.
    assert_eq!(program.trust_request_by(&asked(), |_| file(9)), None);
    assert_eq!(program.trust_request_by(&asked(), |_| None), None);
    for path in [
        "/usr/local/bin/alfonso-desktop",
        "/$HOME/Alfonso.app/Contents/MacOS/alfonso-desktop",
    ] {
        let program = running(path);
        assert_eq!(program.trust_command_by(|_| file(2)), None);
        assert_eq!(program.trust_request_by(&asked(), |_| file(2)), None);
    }
}

#[test]
fn every_sample_answer_and_every_other_one_comes_to_its_own_end() {
    macro_rules! entry {
        ($name:literal) => {{
            let reply: AppTrustReply<AppBuildEntry> = sample!($name);
            Answer::Entry(reply.entry)
        }};
    }
    macro_rules! refusal {
        ($name:literal) => {
            Answer::Refused(sample!($name))
        };
    }
    use Outcome::*;
    for (answer, expected) in [
        (entry!("app-trust-added"), Trusted),
        (entry!("app-trust-already-trusted"), Trusted),
        // The entry of a Windows or Linux build has no such hash.
        (entry!("app-trust-checksum-added"), Unanswered),
        (refusal!("app-trust-build-changed"), Replaced),
        (refusal!("app-trust-operator-declined"), Declined),
        (refusal!("app-trust-timeout"), TookTooLong),
        (refusal!("app-trust-no-presence"), CannotConfirm),
        (refusal!("app-trust-busy"), Busy),
        (refusal!("app-trust-build-ineligible"), CannotApprove),
        (refusal!("app-trust-caller-not-authorized"), CannotApprove),
        (refusal!("app-trust-store-unavailable"), CannotApprove),
        (
            refused("operator_presence_unavailable", Some("queue_wait")),
            Busy,
        ),
        (
            refused("operator_presence_unavailable", Some("a later reason")),
            CannotConfirm,
        ),
        (
            refused("operator_presence_unavailable", None),
            CannotConfirm,
        ),
        (
            refused("operator_declined", Some("caller_cancelled")),
            CannotConfirm,
        ),
        (refused("operator_declined", None), CannotConfirm),
        (refused("a later code", Some("person")), CannotApprove),
        (Answer::Lost("cut off".into()), Unanswered),
        (Answer::NotSent("gone".into()), NotSent),
    ] {
        assert_eq!(answer.outcome(&asked()), expected, "{answer:?}");
    }

    let another = Cdhash::read(&HASH.replace('0', "f")).unwrap();
    assert_eq!(
        entry!("app-trust-added").outcome(&another),
        Unanswered,
        "an entry for another build"
    );
    let shouted = Cdhash::read(&HASH.to_uppercase()).unwrap();
    assert_eq!(entry!("app-trust-added").outcome(&shouted), Trusted);
}

#[test]
fn the_log_has_the_code_the_reason_and_the_message_on_one_line() {
    let mut error = ErrorBody::new("app_build_ineligible", "one\ntwo");
    error.detail = Some(serde_json::json!({"reason": "odd"}));
    assert_eq!(
        Answer::Refused(error).for_log(&asked()),
        "Subconscious refused to trust this build: \"app_build_ineligible\", reason \"odd\": \
         \"one\\ntwo\""
    );
}

/// What the page is after each end, for a build that can still be asked for.
#[test]
fn each_end_has_its_words_its_button_and_its_command() {
    let command = COMMAND;
    const UNTRUSTED: &str = "This build of Alfonso isn’t trusted yet";
    const OFFER: &str = "Approve this development build on this computer to open Alfonso. Each \
                         new build needs approval once.";
    use Outcome::*;
    let waiting = {
        let mut approval = Approval::default();
        assert!(approval.begin());
        approval
    };
    for (approval, heading, line, button, has_command) in [
        (
            Approval::default(),
            UNTRUSTED,
            OFFER,
            Some("Trust this build"),
            false,
        ),
        (
            waiting,
            UNTRUSTED,
            "Complete the approval in the system window. It may be behind this window.",
            Some("Waiting for approval…"),
            false,
        ),
        (
            after(Trusted),
            "This build is trusted",
            "Connecting again…",
            None,
            false,
        ),
        (
            after(Replaced),
            "Alfonso was replaced",
            "Another build took this one’s place while it was open. Quit Alfonso and open it again.",
            Some("Check again"),
            false,
        ),
        (
            after(Declined),
            UNTRUSTED,
            OFFER,
            Some("Trust this build"),
            false,
        ),
        (
            after(NotSent),
            UNTRUSTED,
            OFFER,
            Some("Trust this build"),
            false,
        ),
        (
            after(TookTooLong),
            UNTRUSTED,
            "The approval took too long. Try again.",
            Some("Trust this build"),
            false,
        ),
        (
            after(CannotConfirm),
            UNTRUSTED,
            "This computer can’t confirm it’s you right now. Try again, or run the command below.",
            Some("Trust this build"),
            true,
        ),
        (
            after(Busy),
            UNTRUSTED,
            "Another approval is open on this computer. Finish it, then try again.",
            Some("Trust this build"),
            false,
        ),
        (
            after(CannotApprove),
            UNTRUSTED,
            "This build can’t be approved from here.",
            Some("Check again"),
            true,
        ),
        (
            after(Unanswered),
            "Alfonso couldn’t check this build",
            "The answer didn’t arrive. Check again to see if this build is trusted.",
            Some("Check again"),
            false,
        ),
    ] {
        let page = untrusted(true).page(Some(command.into()), &approval, false);
        assert_eq!(page.heading(), heading, "{approval:?}");
        assert_eq!(page.line(), line);
        assert_eq!(page.button().map(Button::label), button, "{line}");
        assert_eq!(page.command(), has_command.then_some(command), "{line}");
        let build = button.map(|_| "Build 0123456789abcdef");
        assert_eq!(page.build(), build, "{line}");

        // A replaced program, or a service that can no longer be asked, takes
        // the button away in every one of these.
        for page in [
            untrusted(true).page(None, &approval, false),
            untrusted(false).page(Some(command.into()), &approval, false),
        ] {
            assert_ne!(page.button(), Some(Button::Trust), "{line}");
            assert!(page.command().is_some() || !page.line().contains("command"));
        }
    }
    // Without an attempt the page is the one it always was.
    assert_eq!(
        untrusted(false).page(Some(command.into()), &Approval::default(), false),
        Page::Untrusted {
            command: command.into(),
            build: "Build 0123456789abcdef".into(),
        }
    );
}

#[test]
fn one_attempt_runs_at_a_time_and_only_one_that_runs_can_end() {
    let mut approval = Approval::default();
    assert!(!approval.ended(Outcome::Trusted), "nothing was asked");
    assert_eq!(approval, Approval::default());
    assert!(approval.begin());
    assert!(!approval.begin(), "a second attempt beside the first");
    assert!(approval.ended(Outcome::Declined));
    assert!(!approval.ended(Outcome::Trusted), "a second answer");
    assert!(approval.begin(), "the person may ask again");
    assert!(approval.ended(Outcome::Replaced));
    assert!(!approval.begin(), "a build that was replaced");
}

#[test]
fn a_later_check_ends_a_note_only_when_it_answers_it() {
    let page = Link::Recovery(untrusted(true));
    let connected = Link::Connected {
        modules: 1,
        ready: 1,
    };
    let gone = Link::Unavailable("CortexKit isn’t running.".into());
    let unchecked = Link::Recovery(Recovery::Unchecked { cdhash: None });
    // What ends each, of these answers to a check nobody pressed for.
    use Outcome::*;
    for (outcome, ends) in [
        (Trusted, [true, true, true, true]),
        (Replaced, [false, false, false, false]),
        (TookTooLong, [false, true, true, true]),
        (CannotConfirm, [false, true, true, true]),
        (Busy, [false, true, true, true]),
        (CannotApprove, [false, true, true, true]),
        (Unanswered, [false, true, false, false]),
    ] {
        for (link, ends) in [&page, &connected, &gone, &unchecked].into_iter().zip(ends) {
            let mut approval = after(outcome);
            let changes = approval.changes();
            assert_eq!(approval.checked(link), ends, "{outcome:?}, {link:?}");
            assert_eq!(approval.changes() != changes, ends);
        }
        // The person's own Check again.
        let mut approval = after(outcome);
        approval.check_again();
        assert_eq!(approval.checked(&page), outcome != Replaced, "{outcome:?}");
    }
    // It counts for the attempt it was pressed after, not for a later one.
    let mut approval = after(Busy);
    approval.check_again();
    assert!(approval.begin() && approval.ended(Unanswered));
    assert!(!approval.checked(&page));
    // No check says anything about an attempt under way.
    let mut approval = Approval::default();
    assert!(approval.begin() && !approval.checked(&connected));
}
