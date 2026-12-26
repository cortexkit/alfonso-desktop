use std::time::{Duration, Instant};

use serde_json::Value;
use subc_client_rs::CallError;

use super::*;
use crate::gate::{Gate, Press, Refusal as GateRefusal};

/// A recorded reply of the service.
macro_rules! recorded {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/thalamus-harness-install-v1/",
            $name,
            ".reply.json"
        ))
        .as_slice()
    };
}

/// A sample written by hand, for what no recording holds yet.
macro_rules! made_up {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/harness-install-made-up/",
            $name,
            ".reply.json"
        ))
        .as_slice()
    };
}

fn rows(body: &[u8]) -> Vec<Program> {
    status(body).unwrap()
}

fn claude(body: &[u8]) -> Program {
    let rows = rows(body);
    let names: Vec<_> = rows.iter().map(|row| row.harness.as_str()).collect();
    assert_eq!(names, [CLAUDE_CODE, ANTIGRAVITY, OPENCODE, PI]);
    rows.into_iter().next().unwrap()
}

/// The error frame a recorded refusal came in.
fn refused(body: &[u8]) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(serde_json::from_slice(body).unwrap()))
}

fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "no answer",
    ))))
}

#[test]
fn every_recorded_status_reads_as_its_state() {
    for (body, state, version, label, source) in [
        (
            recorded!("status-not-installed"),
            State::NotInstalled,
            None,
            None,
            None,
        ),
        (
            recorded!("status-ready"),
            State::Ready,
            Some("2.1.8"),
            Some(Label::NotVerifiedYet),
            Some(Source::Thalamus),
        ),
        (
            recorded!("download-before-headers"),
            State::Installing,
            Some("2.1.9"),
            Some(Label::KnownBroken),
            Some(Source::Person),
        ),
        (
            recorded!("explicit-known-broken"),
            State::NeedsUpdate,
            Some("2.1.9"),
            Some(Label::KnownBroken),
            Some(Source::Config),
        ),
        (
            recorded!("explicit-missing"),
            State::Failed,
            None,
            None,
            Some(Source::Config),
        ),
        (
            recorded!("explicit-not-a-file"),
            State::Failed,
            None,
            None,
            Some(Source::Config),
        ),
        (
            recorded!("explicit-probe-failed"),
            State::Failed,
            None,
            None,
            Some(Source::Config),
        ),
    ] {
        let row = claude(body);
        assert_eq!(
            (row.state, row.version.as_deref(), row.label, row.source),
            (state, version, label, source)
        );
        assert_eq!(row.sign_ins, None, "the recording has no such member");
        assert_eq!(row.settings_copy_fails(), source == Some(Source::Config));
    }
    let ready = rows(recorded!("status-ready"));
    assert_eq!(ready[1].label, Some(Label::Verified));
    assert_eq!(ready[1].source, Some(Source::Person));
    assert_eq!(
        (ready[3].state, ready[3].version.as_ref()),
        (State::Ready, None)
    );
}

#[test]
fn a_download_reads_how_far_it_is_and_why_it_failed() {
    let before = claude(recorded!("download-before-headers"));
    assert_eq!((before.received_bytes, before.total_bytes), (Some(0), None));
    let halfway = claude(recorded!("download-in-progress"));
    assert_eq!(
        (halfway.received_bytes, halfway.total_bytes),
        (Some(2), Some(4))
    );
    for body in [
        recorded!("download-failed"),
        recorded!("download-failed-poll"),
    ] {
        let failed = claude(body);
        assert_eq!(failed.state, State::Failed);
        assert_eq!(
            failed.reason.as_deref(),
            Some("downloaded artifact SHA-256 does not match the list")
        );
        assert!(
            failed.can_install(),
            "the person's broken copy stays beside it"
        );
    }
    let again = claude(recorded!("download-failed-before-transfer"));
    assert_eq!((again.state, again.total_bytes), (State::Failed, None));
}

#[test]
fn every_recorded_answer_to_a_write_reads_as_the_row() {
    for body in [
        recorded!("download-start"),
        recorded!("download-joined"),
        recorded!("download-retry"),
    ] {
        let Answer::Row(row) = answer(Write::Install, CLAUDE_CODE, Ok(body.to_vec())) else {
            panic!("an installation that runs is a row");
        };
        assert_eq!(
            (row.state, row.received_bytes),
            (State::Installing, Some(0))
        );
    }
    for body in [
        recorded!("remove-recorded"),
        recorded!("remove-nothing-recorded"),
    ] {
        let Answer::Row(row) = answer(Write::Remove, CLAUDE_CODE, Ok(body.to_vec())) else {
            panic!("a removal answers with the row");
        };
        assert_eq!(row.state, State::NotInstalled);
    }
    assert_eq!(
        answer(
            Write::Install,
            ANTIGRAVITY,
            Ok(recorded!("download-start").to_vec())
        ),
        Answer::Lost,
        "a row of another program settles nothing"
    );
    assert_eq!(
        answer(Write::Install, CLAUDE_CODE, Ok(b"{}".to_vec())),
        Answer::Lost
    );
}

#[test]
fn every_recorded_refusal_says_why() {
    for (body, why) in [
        (recorded!("refusal-no-list"), Why::NoList),
        (recorded!("refusal-not-listed"), Why::NoList),
        (recorded!("refusal-busy"), Why::Busy),
        (recorded!("refusal-update-required"), Why::UpdateRequired),
        (
            recorded!("refusal-unsupported-platform"),
            Why::UnsupportedPlatform,
        ),
        (recorded!("refusal-harness-broken"), Why::HarnessBroken),
        (recorded!("refusal-list-damaged"), Why::RecordDamaged),
        (
            recorded!("refusal-install-state-damaged"),
            Why::RecordDamaged,
        ),
        (recorded!("refusal-unsafe-path"), Why::RecordDamaged),
        (recorded!("refusal-unsupported-harness"), Why::Other),
        (recorded!("refusal-invalid-params"), Why::Other),
    ] {
        let sent: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(
            answer(Write::Install, CLAUDE_CODE, refused(body)),
            Answer::Refused(Refusal {
                why,
                message: sent["message"].as_str().unwrap().into(),
            }),
        );
    }
}

#[test]
fn the_requests_are_the_recorded_ones() {
    for (write, params, method) in [
        (
            Write::Install,
            fixture!("thalamus-harness-install-v1/download-start.params.json"),
            "harness.install",
        ),
        (
            Write::Remove,
            fixture!("thalamus-harness-install-v1/remove-recorded.params.json"),
            "harness.remove",
        ),
    ] {
        let params: Value = serde_json::from_str(params).unwrap();
        assert_eq!(params, json!({ "harness": CLAUDE_CODE }));
        let (target, _, body) = crate::wire::request(write.op(), &params);
        assert_eq!(
            target,
            subc_protocol::RouteTarget::ManagementSurface {
                module_id: MODULE_ID.into()
            }
        );
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body, json!({"method": method, "params": params}));
    }
}

#[test]
fn a_sign_in_needs_a_program_by_its_id_or_the_beginning_of_it() {
    let programs = Programs::shown(rows(made_up!("status-not-installed")));
    let needs = |id| programs.needed_by(id).map(|row| row.harness.as_str());
    assert_eq!(needs("oauth:anthropic"), Some(CLAUDE_CODE));
    assert_eq!(needs("oauth:anthropic:work"), Some(CLAUDE_CODE));
    assert_eq!(needs("oauth:anthropic-labs"), None);
    assert_eq!(needs("antigravity:google:account-2"), Some(ANTIGRAVITY));
    assert_eq!(needs("apikey:opencode-zen"), Some(OPENCODE));
    assert_eq!(needs("apikey:openai"), None);
    assert!(programs.names_sign_ins());

    // Without the member nothing follows about any sign-in.
    let silent = Programs::shown(rows(recorded!("status-not-installed")));
    assert_eq!(silent.needed_by("oauth:anthropic"), None);
    assert!(!silent.names_sign_ins());
}

#[test]
fn the_members_agreed_later_are_read_and_an_unknown_code_is_internal() {
    let row = claude(made_up!("status-not-installed"));
    assert_eq!(row.download_bytes, Some(231_000_000));
    for (body, code) in [
        (
            made_up!("failed-download-failed"),
            ReasonCode::DownloadFailed,
        ),
        (
            made_up!("failed-checksum-mismatch"),
            ReasonCode::ChecksumMismatch,
        ),
        (made_up!("failed-disk-full"), ReasonCode::DiskFull),
        (made_up!("failed-doesnt-start"), ReasonCode::DoesntStart),
        (made_up!("failed-unsafe-path"), ReasonCode::UnsafePath),
        (made_up!("failed-internal"), ReasonCode::Internal),
        (made_up!("failed-a-newer-code"), ReasonCode::Internal),
    ] {
        assert_eq!(claude(body).reason_code, Some(code));
    }
}

#[test]
fn an_unreadable_row_costs_only_itself_and_an_unknown_state_offers_nothing() {
    let read = rows(
        br#"{"result":{"harnesses":[{"harness":"claude-code"},{"harness":"antigravity","state":"paused"}]}}"#,
    );
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].state, State::Unknown);
    assert!(!read[0].can_install());
    assert!(status(b"{}").is_err());
}

#[test]
fn only_what_cortexkit_can_install_offers_it() {
    for (row, offered) in rows(made_up!("status-not-installed"))
        .iter()
        .zip([true, true, false, false])
    {
        assert_eq!(row.can_install(), offered, "{}", row.harness);
    }
    assert!(!claude(recorded!("explicit-known-broken")).can_install());
    assert!(!claude(recorded!("download-in-progress")).can_install());
    assert!(claude(made_up!("status-needs-update")).can_install());
    assert_eq!(of_chat("opencode2"), Some(OPENCODE));
    assert_eq!(of_chat("claude-code"), Some(CLAUDE_CODE));
    assert_eq!(of_chat("broca"), None);
}

/// A row that says whether it can be installed is believed over the app's
/// own list, and a write's answer that leaves it out keeps what was known.
#[test]
fn a_rows_can_install_decides_where_it_is_there() {
    let missing = rows(made_up!("status-opencode-missing"));
    assert!(missing[2].can_install());
    assert!(!missing[3].can_install());
    let mut claude = missing[0].clone();
    claude.installs = Some(false);
    assert!(!claude.can_install());
    assert!(!rows(made_up!("status-opencode-not-offered"))[2].can_install());

    let mut programs = Programs::shown(missing);
    assert!(programs.installable(OPENCODE) && !programs.installable(PI));
    assert!(programs.begin(Write::Install, OPENCODE));
    let answer: Program =
        serde_json::from_value(json!({"harness": OPENCODE, "state": "failed"})).unwrap();
    programs.answered(OPENCODE, Answer::Row(answer));
    assert!(programs.row(OPENCODE).unwrap().can_install());
    assert!(!Programs::default().installable(OPENCODE));
}

/// A press authorises one program's one operation, once.
/// Every body of the newest recorded set, each read the way its request is
/// answered, so none is left to a test that names it.
#[test]
fn every_body_of_the_newest_set_is_read() {
    let set = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/thalamus-harness-install-v1.5-pretag");
    let (mut statuses, mut answers, mut refusals) = (0, 0, 0);
    for entry in std::fs::read_dir(&set).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_str().unwrap().to_owned();
        let Some(name) = file.strip_suffix(".reply.json") else {
            continue;
        };
        let body = std::fs::read(&path).unwrap();
        let params = std::fs::read(set.join(format!("{name}.params.json"))).unwrap();
        let params: Value = serde_json::from_slice(&params).unwrap();
        let reply: Value = serde_json::from_slice(&body).unwrap();
        if params.get("import_id").is_some() {
            // An import that asks for a program this computer doesn't have; the
            // import's own reader takes that answer.
            assert_eq!(reply["code"], "harness_not_installed", "{name}");
            continue;
        }
        let Some(harness) = params["harness"].as_str() else {
            let rows = rows(&body);
            assert_eq!(rows.len(), 4, "{name}");
            assert!(rows.iter().all(|row| row.installs.is_some()), "{name}");
            statuses += 1;
            continue;
        };
        let write = if name.contains("remove") {
            Write::Remove
        } else {
            Write::Install
        };
        if reply.get("result").is_none() {
            assert!(
                matches!(answer(write, harness, refused(&body)), Answer::Refused(_)),
                "{name}"
            );
            refusals += 1;
        } else {
            assert!(
                matches!(answer(write, harness, Ok(body)), Answer::Row(_)),
                "{name}"
            );
            answers += 1;
        }
    }
    assert!(
        statuses > 10 && answers > 5 && refusals > 8,
        "{statuses} {answers} {refusals}"
    );
}

#[test]
fn a_press_authorises_one_installation_of_one_program() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let claude = Write::Install.operation(CLAUDE_CODE);
    for other in [
        Write::Install.operation(ANTIGRAVITY),
        Write::Remove.operation(CLAUDE_CODE),
    ] {
        gate.authorize(claude.clone(), Press::Direct, now).unwrap();
        assert_eq!(gate.consume(&other, now), Err(GateRefusal::NotAuthorized));
    }
    gate.authorize(claude.clone(), Press::Direct, now).unwrap();
    assert_eq!(gate.consume(&claude, now), Ok(()));
    assert_eq!(gate.consume(&claude, now), Err(GateRefusal::NotAuthorized));
}

struct Kept {
    programs: Programs,
    now: Instant,
}

impl Kept {
    fn new(body: &[u8]) -> Self {
        Self {
            programs: Programs::shown(rows(body)),
            now: Instant::now(),
        }
    }

    fn pass(&mut self, wait: Duration) {
        self.now += wait;
    }

    fn next(&mut self) -> Option<Ticket> {
        self.programs.next_read(true, self.now)
    }

    fn read(&mut self, answer: Result<&[u8], Unread>) -> bool {
        let ticket = self.next().expect("a read was due");
        self.programs
            .read_answered(ticket, answer.map(rows), self.now)
    }

    fn state(&self) -> State {
        self.programs.row(CLAUDE_CODE).unwrap().state
    }
}

/// Only a program seen to become ready counts, for as long as routing may not
/// have looked at it. One that was ready all along, or went away, doesn't.
#[test]
fn a_program_is_new_until_routing_has_looked_at_it() {
    let mut kept = Kept::new(made_up!("status-installing"));
    let new = |kept: &Kept| kept.programs.just_ready(CLAUDE_CODE, kept.now);
    let read = |kept: &mut Kept, body| {
        kept.programs.look();
        kept.read(Ok(body));
    };
    assert!(!new(&kept));
    read(&mut kept, made_up!("status-ready"));
    assert!(new(&kept));
    kept.pass(NOT_LOOKED_AT - Duration::from_secs(1));
    read(&mut kept, made_up!("status-ready"));
    assert!(new(&kept), "another read changes nothing");
    kept.pass(Duration::from_secs(1));
    assert!(!new(&kept));

    read(&mut kept, made_up!("status-not-installed"));
    read(&mut kept, made_up!("status-ready"));
    assert!(new(&kept));
    read(&mut kept, made_up!("status-not-installed"));
    assert!(!new(&kept));

    let mut first = Kept {
        programs: Programs::default(),
        now: Instant::now(),
    };
    read(&mut first, made_up!("status-ready"));
    assert!(!new(&first), "nobody knows since when");
}

#[test]
fn the_status_is_read_when_a_place_comes_into_sight_and_then_only_while_it_installs() {
    let mut kept = Kept::new(made_up!("status-not-installed"));
    assert_eq!(kept.next(), None, "nothing asks for a read");
    kept.programs.look();
    assert_eq!(kept.programs.next_read(false, kept.now), None);
    assert!(kept.read(Ok(made_up!("status-installing"))));
    assert_eq!(kept.next(), None, "a second hasn't passed");
    kept.pass(FOLLOW);
    assert_eq!(
        kept.programs.next_read(false, kept.now),
        None,
        "nobody looks at it"
    );
    assert!(!kept.read(Ok(made_up!("status-installing"))));
    kept.pass(FOLLOW);
    assert!(kept.read(Ok(made_up!("status-ready"))));
    kept.pass(FOLLOW * 60);
    assert_eq!(kept.next(), None, "it is done");
}

#[test]
fn a_second_press_sends_nothing_while_the_first_is_on_its_way() {
    let mut kept = Kept::new(made_up!("status-not-installed"));
    assert!(kept.programs.begin(Write::Install, CLAUDE_CODE));
    assert!(!kept.programs.begin(Write::Install, CLAUDE_CODE));
    assert!(!kept.programs.begin(Write::Remove, CLAUDE_CODE));
    assert!(kept.programs.begin(Write::Install, ANTIGRAVITY));
    assert_eq!(kept.programs.sending(CLAUDE_CODE), Some(Write::Install));
}

/// A read that left before the press says "not installed" of the moment
/// before it, and must not take the running installation off the screen.
#[test]
fn a_read_that_left_before_the_press_says_nothing_about_it() {
    let mut kept = Kept::new(made_up!("status-not-installed"));
    kept.programs.look();
    let early = kept.next().unwrap();
    assert!(kept.programs.begin(Write::Install, CLAUDE_CODE));
    let Answer::Row(row) = answer(
        Write::Install,
        CLAUDE_CODE,
        Ok(recorded!("download-start").to_vec()),
    ) else {
        panic!("a row");
    };
    kept.programs.answered(CLAUDE_CODE, Answer::Row(row));
    assert_eq!(kept.state(), State::Installing);
    assert!(
        kept.programs
            .row(CLAUDE_CODE)
            .unwrap()
            .serves("oauth:anthropic"),
        "an answer without the member doesn't take it away"
    );
    kept.programs
        .read_answered(early, Ok(rows(made_up!("status-not-installed"))), kept.now);
    assert_eq!(kept.state(), State::Installing);
    assert!(kept.next().is_some(), "a fresh read follows");
}

#[test]
fn a_lost_answer_is_followed_by_one_read_that_says_what_became_of_it() {
    for (read, state, trouble) in [
        (Ok(made_up!("status-installing")), State::Installing, None),
        (Ok(made_up!("status-ready")), State::Ready, None),
        (
            Ok(made_up!("status-not-installed")),
            State::NotInstalled,
            Some(Trouble::NothingCame),
        ),
        (Err(Unread), State::NotInstalled, Some(Trouble::NobodyKnows)),
    ] {
        let mut kept = Kept::new(made_up!("status-not-installed"));
        assert!(kept.programs.begin(Write::Install, CLAUDE_CODE));
        kept.programs
            .answered(CLAUDE_CODE, answer(Write::Install, CLAUDE_CODE, lost()));
        assert_eq!(
            kept.programs.sending(CLAUDE_CODE),
            Some(Write::Install),
            "nothing is said before the read answers"
        );
        // Also when nobody looks at it any more.
        let ticket = kept.programs.next_read(false, kept.now).unwrap();
        assert_eq!(kept.programs.next_read(true, kept.now), None, "one read");
        kept.programs
            .read_answered(ticket, read.map(rows), kept.now);
        assert_eq!(kept.programs.sending(CLAUDE_CODE), None);
        assert_eq!(kept.state(), state);
        assert_eq!(
            kept.programs.trouble(CLAUDE_CODE),
            trouble.as_ref().map(|trouble| (Write::Install, trouble))
        );
        assert_eq!(kept.next(), None);
    }
}

#[test]
fn a_refused_press_says_why_until_the_next_press_or_a_fresh_opening() {
    let mut kept = Kept::new(made_up!("status-not-installed"));
    let refuse = |kept: &mut Kept| {
        assert!(kept.programs.begin(Write::Install, CLAUDE_CODE));
        assert_eq!(kept.programs.trouble(CLAUDE_CODE), None);
        kept.programs.answered(
            CLAUDE_CODE,
            answer(
                Write::Install,
                CLAUDE_CODE,
                refused(recorded!("refusal-no-list")),
            ),
        );
        assert!(matches!(
            kept.programs.trouble(CLAUDE_CODE),
            Some((Write::Install, Trouble::Refused(refusal))) if refusal.why == Why::NoList
        ));
    };
    refuse(&mut kept);
    refuse(&mut kept);
    assert!(kept.programs.put_away(CLAUDE_CODE));
    assert_eq!(kept.programs.trouble(CLAUDE_CODE), None);
    // One that another program started overtakes the refusal.
    refuse(&mut kept);
    assert!(kept.read(Ok(made_up!("status-installing"))));
    assert_eq!(kept.programs.trouble(CLAUDE_CODE), None);
}

#[test]
fn a_press_that_never_left_says_so_and_reads_nothing_twice() {
    let mut kept = Kept::new(made_up!("status-not-installed"));
    assert!(kept.programs.begin(Write::Install, CLAUDE_CODE));
    let answer = answer(Write::Install, CLAUDE_CODE, Err(crate::wire::no_link()));
    assert!(matches!(answer, Answer::NotSent(_)));
    kept.programs.answered(CLAUDE_CODE, answer);
    assert!(matches!(
        kept.programs.trouble(CLAUDE_CODE),
        Some((_, Trouble::NotSent(words))) if !words.is_empty()
    ));
    assert_eq!(kept.programs.next_read(false, kept.now), None);
}

/// Third-Party Harnesses takes these for the person only over a route that names
/// no session: one with a session is refused with `caller_forbidden`.
#[test]
fn every_request_names_no_session() {
    for op in [Op::HarnessStatus, Op::HarnessInstall, Op::HarnessRemove] {
        let (_, identity, _) = crate::wire::request(op, &serde_json::json!({}));
        assert_eq!(identity.session, "", "{op:?}");
        assert!(!identity.harness.is_empty());
    }
    let (_, other, _) = crate::wire::request(Op::CoreImportList, &serde_json::json!({}));
    assert!(!other.session.is_empty());
}
