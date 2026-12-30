use super::*;

const SHOW_CODE: &str = "Show the code";
const WAITING: &str = "Waiting for approval";
const BUSY: &str = "This computer is being added right now.";
pub(super) const SAVED: (Option<i32>, &str) = (
    Some(0),
    r#"{"signed_in":false,"joining":{"account_id":"acct-example-0001","state":"waiting","by_itself_at_ms":1830000000000}}"#,
);
pub(super) const CANCELLED: (Option<i32>, &str) = (
    Some(0),
    r#"{"signed_in":false,"joining":{"account_id":"acct-example-0001","state":"cancelled"}}"#,
);
const SAVED_HELD: (Option<i32>, &str) = (
    Some(0),
    r#"{"signed_in":false,"joining":{"account_id":"acct-example-0001","state":"waiting"}}"#,
);
const APPROVED: (Option<i32>, &str) = (
    Some(0),
    r#"{"signed_in":false,"joining":{"account_id":"acct-example-0001","state":"approved"}}"#,
);

#[derive(serde::Deserialize)]
struct Recorded {
    name: String,
    lines: Vec<String>,
    exit_code: i32,
}

fn resume_run(name: &str) -> Recorded {
    let runs: Vec<Recorded> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/login-finish-v1/resume.json",
    )))
    .unwrap();
    runs.into_iter().find(|run| run.name == name).unwrap()
}

fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..10 {
        if ready(rt) {
            return;
        }
        rt.frame(0.);
    }
    panic!("missing {what} after ten frames");
}

#[test]
fn waiting_after_restart_is_read_again_only_in_sight() {
    let mut rt = page(None, &[SAVED; 4]);
    until(&mut rt, WAITING, |rt| shows(rt, WAITING));
    assert!(labelled(&rt, SHOW_CODE).is_some());
    assert!(script(&rt).started.is_empty());
    assert_eq!(script(&rt).status_reads, 1);

    rt.frame(29.);
    assert_eq!(script(&rt).status_reads, 1, "not due yet");
    rt.frame(1.1);
    until(&mut rt, "the second status read", |rt| {
        script(rt).status_reads == 2
    });

    rt.update(|s, _| crate::pane_alone(s, Component::Fleet));
    rt.frame(31.);
    assert_eq!(script(&rt).status_reads, 2, "out of sight");
    rt.update(|s, _| crate::pane_alone(s, Component::Computers));
    until(&mut rt, "the read on returning", |rt| {
        script(rt).status_reads == 3
    });
    assert!(script(&rt).started.is_empty());
}

#[test]
fn the_approved_card_drops_a_refusal_on_the_next_status_read() {
    let refused = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/status-joining-refused-v1/approved-refused.json"
    ));
    let approved = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/status-joining-refused-v1/approved.json"
    ));
    let mut rt = page(None, &[(Some(0), refused), (Some(0), approved)]);
    rt.update(|s, _| {
        s.panes.computers.account = Account::for_test(RuntimeState::NotJoined { reason: None });
    });
    let reason = "This computer couldn’t check that the answer really came from CortexKit. \
                  If you’re in a company network, try again from another one.";
    let ordinary = "This computer is being added. That can take some minutes.";
    until(&mut rt, "why the approved request is still waiting", |rt| {
        shows(rt, reason)
    });
    assert!(shows(&rt, "Approved"));
    assert!(!shows(&rt, ordinary));

    rt.frame(31.);
    until(&mut rt, "the ordinary approved card", |rt| {
        shows(rt, ordinary)
    });
    assert!(shows(&rt, "Approved"));
    assert!(!shows(&rt, reason));
    assert_eq!(script(&rt).status_reads, 2);
}

#[test]
fn waiting_show_code_is_one_gated_resume_even_without_a_known_way() {
    let mut rt = page(None, &[SAVED, IN]);
    until(&mut rt, SHOW_CODE, |rt| labelled(rt, SHOW_CODE).is_some());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    click_on(&mut rt, SHOW_CODE);
    assert!(script(&rt).started.is_empty(), "the gate refused the press");
    assert!(crate::gate::take_authorized().is_empty());

    let pane = pane_id(&rt);
    rt.update(move |s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    until(&mut rt, "the Computers pane has the keyboard", |rt| {
        keyboard_at(rt) == Some(pane_key(pane))
    });
    letter(&mut rt, "i");
    assert_eq!(script(&rt).started.len(), 1);
    assert_eq!(
        script(&rt).started[0].join(" "),
        "account login --pair --json --resume --account acct-example-0001"
    );
    assert_eq!(crate::gate::take_authorized(), [rules::show_code(ACCOUNT)]);
    assert!(labelled(&rt, "GitHub").is_none());

    let run = resume_run("approved_while_waiting");
    say(&mut rt, &run.lines[..3].concat());
    until(&mut rt, "6240 0849 9931", |rt| shows(rt, "6240 0849 9931"));
    assert!(shows(&rt, WAITING));
    assert!(rt.take_url_requests().is_empty());
    rt.frame(31.);
    letter(&mut rt, "i");
    assert_eq!(script(&rt).status_reads, 1, "no status read during a run");
    assert_eq!(script(&rt).started.len(), 1);
    assert!(crate::gate::take_authorized().is_empty());

    rt.update(|s, _| {
        s.panes.computers.add_here.say(&run.lines[3..].concat());
        s.panes.computers.add_here.exit(Some(run.exit_code));
    });
    until(&mut rt, "the status read after done", |rt| {
        script(rt).status_reads == 2
    });
    assert!(!shows(&rt, "6240 0849 9931"));
}

/// Somebody asked in a terminal, and Alfonso was opened afterwards: the run
/// that shows the code doesn't end because the app is in no account.
#[test]
fn waiting_shows_its_code_also_while_the_app_is_in_no_account() {
    let mut rt = page(None, &[SAVED; 4]);
    rt.update(|s, _| {
        s.panes.computers.account = Account::for_test(RuntimeState::NotJoined { reason: None });
    });
    until(&mut rt, SHOW_CODE, |rt| labelled(rt, SHOW_CODE).is_some());
    // The page stands still before a person presses.
    settle(&mut rt, 10);
    click_on(&mut rt, SHOW_CODE);
    settle(&mut rt, 10);
    assert_eq!(script(&rt).started.len(), 1);
    let run = resume_run("approved_while_waiting");
    say(&mut rt, &run.lines[..3].concat());
    until(&mut rt, "6240 0849 9931", |rt| shows(rt, "6240 0849 9931"));
    settle(&mut rt, 10);
    assert!(shows(&rt, "6240 0849 9931"), "the code went again");
    assert!(shows(&rt, WAITING));
    click_on(&mut rt, "Cancel");
    settle(&mut rt, 3);
    assert!(!shows(&rt, "6240 0849 9931"));
    assert!(
        labelled(&rt, SHOW_CODE).is_some(),
        "the request still waits"
    );
}

#[test]
fn waiting_turning_into_a_membership_refreshes_the_computers() {
    let mut rt = page(None, &[SAVED, IN]);
    until(&mut rt, WAITING, |rt| shows(rt, WAITING));
    rt.update(|s, _| {
        s.data.computers.begin_read();
        s.data.computers.apply_read(Err("last read".into()));
    });
    assert!(!rt.state.data.computers.due());
    rt.frame(31.);
    until(&mut rt, "the computer joined", |rt| !shows(rt, WAITING));
    assert!(
        rt.state.data.computers.due(),
        "asked for the computers again"
    );
    assert!(script(&rt).started.is_empty());
}

#[test]
fn waiting_cancelled_or_gone_is_read_again_without_showing_an_error() {
    for (name, status, called_off) in [
        ("cancelled", CANCELLED, true),
        ("cancelled_before_it_waited", CANCELLED, true),
        ("nothing", NOT_IN, false),
    ] {
        let run = resume_run(name);
        let mut rt = page(None, &[SAVED, status]);
        click_on(&mut rt, SHOW_CODE);
        rt.update(|s, _| {
            s.panes.computers.add_here.say(&run.lines.concat());
            s.panes.computers.add_here.exit(Some(run.exit_code));
        });
        until(&mut rt, ADD, |rt| labelled(rt, ADD).is_some());
        assert_eq!(
            script(&rt).status_reads,
            2,
            "read again immediately for {name}"
        );
        assert_eq!(shows(&rt, "The last request was called off."), called_off);
        assert!(rt.state.panes.computers.add_here.run().is_none());
    }
}

fn show_busy(statuses: &[(Option<i32>, &'static str)]) -> Runtime<App> {
    let run = resume_run("busy");
    let mut rt = page(None, statuses);
    click_on(&mut rt, SHOW_CODE);
    rt.update(|s, _| {
        s.panes.computers.add_here.say(&run.lines.concat());
        s.panes.computers.add_here.exit(Some(run.exit_code));
    });
    until(&mut rt, BUSY, |rt| shows(rt, BUSY));
    assert!(shows(&rt, WAITING));
    assert_eq!(script(&rt).status_reads, 2);
    crate::gate::take_authorized();
    rt
}

#[test]
fn waiting_busy_keeps_the_card_and_disables_show_code_until_it_ends() {
    let mut rt = show_busy(&[SAVED; 6]);
    for _ in 0..2 {
        rt.frame(31.);
        let button = rt
            .elements()
            .into_iter()
            .find(|element| {
                element.role == "button"
                    && element.label.as_deref() == Some(SHOW_CODE)
                    && !element.exiting
            })
            .expect("Show the code stays drawn and labelled while busy");
        assert!(!button.focusable);
        click(&mut rt, button.rect);
        letter(&mut rt, "i");
        assert!(
            shows(&rt, BUSY),
            "an unchanged waiting reply keeps the busy line"
        );
        assert_eq!(script(&rt).started.len(), 1);
        assert!(crate::gate::take_authorized().is_empty());
    }
    rt.frame(29.);
    until(&mut rt, "the busy line gone", |rt| !shows(rt, BUSY));
    assert!(shows(&rt, WAITING));
    click_on(&mut rt, SHOW_CODE);
    assert_eq!(script(&rt).started.len(), 2);
    assert_eq!(crate::gate::take_authorized(), [rules::show_code(ACCOUNT)]);
}

#[test]
fn waiting_busy_ends_early_when_status_changes() {
    let mut rt = show_busy(&[SAVED, SAVED_HELD, APPROVED]);
    until(&mut rt, "the status with no deadline", |rt| {
        matches!(rt.state.panes.computers.add_here.here(), Some(Standing::Joining(request))
            if request.state == JoinState::Waiting && request.by_itself_at_ms.is_none())
    });
    assert!(shows(&rt, BUSY));
    rt.frame(31.);
    until(&mut rt, "Approved", |rt| shows(rt, "Approved"));
    assert!(!rt.state.panes.computers.add_here.busy());
    assert!(!shows(&rt, BUSY));
    assert!(labelled(&rt, SHOW_CODE).is_none());
}

#[test]
fn waiting_resume_never_opens_a_link_even_if_one_is_named() {
    let mut rt = page(None, &[SAVED, SAVED]);
    click_on(&mut rt, SHOW_CODE);
    // No recorded resume gives a link. Use a valid account link from an
    // ordinary login to make sure a bad resume cannot open even that one.
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 1));
    until(&mut rt, SHOW_CODE, |rt| labelled(rt, SHOW_CODE).is_some());
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(script(&rt).ended, 1);
    assert_eq!(script(&rt).status_reads, 2);
    assert!(rt.state.panes.computers.add_here.run().is_none());
}
