use super::*;

/// The words that finish the connection in the recorded address.
const STATE: &str = "one-use";

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/relay-connect-json-v1/",
            $name
        ))
    };
}

fn events(output: &str) -> Vec<Event> {
    output
        .lines()
        .map(|text| match line(text.as_bytes()) {
            Line::Event(event) => event,
            other => panic!("not read: {other:?}"),
        })
        .collect()
}

fn names(events: &[Event]) -> Vec<&'static str> {
    events.iter().map(Event::name).collect()
}

#[test]
fn every_recorded_run_is_read_to_its_last_line() {
    let refused = |code: &str, sentence: &str| Err((code.to_owned(), sentence.to_owned()));
    for (output, before, last) in [
        (
            recorded!("new-connection.jsonl"),
            &["link", "waiting", "saving"][..],
            Ok(3),
        ),
        (recorded!("already-connected.jsonl"), &[][..], Ok(3)),
        (
            recorded!("restarted.jsonl"),
            &["link", "waiting", "saving"][..],
            Ok(3),
        ),
        (
            recorded!("resumed.jsonl"),
            &["resumed", "waiting", "saving"][..],
            Ok(3),
        ),
        (
            recorded!("added-repositories.jsonl"),
            &["link", "waiting"][..],
            Ok(5),
        ),
        (
            recorded!("cancelled-then-connected.jsonl"),
            &["link", "waiting", "waiting", "saving"][..],
            Ok(3),
        ),
        (
            recorded!("expired.jsonl"),
            &["link", "waiting"][..],
            refused("expired", "The GitHub authorization expired."),
        ),
        (
            recorded!("not-signed-in.jsonl"),
            &[][..],
            refused("account_login_required", "Run `ck account login` first."),
        ),
        (
            recorded!("vault-unavailable.jsonl"),
            &["link", "waiting", "saving"][..],
            refused(
                "vault_error",
                "ck-auth could not complete the vault operation.",
            ),
        ),
        (
            recorded!("installation-not-authorized.jsonl"),
            &["link", "waiting"][..],
            refused(
                "installation_not_authorized",
                "Your GitHub account can't manage this GitHub organization. \
                 Ask one of its owners to connect it.",
            ),
        ),
        (
            recorded!("github-not-linked.jsonl"),
            &[][..],
            refused(
                "github_not_linked",
                "Link GitHub to your CortexKit account first, then try again.",
            ),
        ),
    ] {
        let mut events = events(output);
        let end = match events.pop().unwrap() {
            Event::Done { repositories } => Ok(repositories),
            Event::Refused(refusal) => Err((refusal.code.clone(), refusal.sentence().to_owned())),
            other => panic!("{other:?} ends no run"),
        };
        assert_eq!((names(&events).as_slice(), end), (before, last));
    }
}

#[test]
fn the_page_is_opened_whole_and_never_printed() {
    let events = events(recorded!("new-connection.jsonl"));
    let Event::Link(url) = &events[0] else {
        panic!("a run begins with its page");
    };
    assert!(github_page(url).unwrap().ends_with(STATE));
    assert!(!format!("{events:?}").contains(STATE));
}

#[test]
fn only_a_page_of_github_is_opened() {
    let opens = |url: &str| github_page(&Secret::new(url)).is_some();
    assert!(opens("https://github.com/apps/example/installations/new"));
    for other in [
        "http://github.com/login",
        "https://github.com.example.org/login",
        "https://github.com:8443/login",
        "https://someone@github.com/login",
        "https://:words@github.com/login",
        "https://example.org/github.com",
        "file:///github.com/login",
        "github.com/login",
        "",
    ] {
        assert!(!opens(other), "{other}");
    }
}

#[test]
fn an_event_without_what_it_must_carry_is_no_event() {
    for text in [
        "",
        "error: unexpected argument '--json' found",
        "[]",
        r#"{"for":"github"}"#,
        r#"{"event":"link"}"#,
        r#"{"event":"link","url":7}"#,
        r#"{"event":"done","state":"connected"}"#,
        r#"{"event":"refused","code":"expired"}"#,
    ] {
        assert_eq!(line(text.as_bytes()), Line::Unreadable, "{text}");
    }
    assert_eq!(
        line(br#"{"event":"half way\n","url":"https://github.com/secret"}"#),
        Line::Unknown("halfway".into())
    );
}

#[test]
fn the_programs_are_asked_with_these_arguments() {
    let words = |args: Vec<String>| args.join(" ");
    assert_eq!(
        words(connect_args(false, false)),
        "account relay connect github --json"
    );
    assert_eq!(
        words(connect_args(true, false)),
        "account relay connect github --json --add-repositories"
    );
    assert_eq!(
        words(connect_args(true, true)),
        "account relay connect github --json --add-repositories --restart"
    );
    assert_eq!(words(status_args()), "account relay status github --json");
    assert_eq!(
        words(disconnect_args()),
        "account relay disconnect github --json"
    );
}

#[test]
fn recorded_answers_of_status_and_disconnect() {
    for (answered, standing) in [
        (
            recorded!("status-connected.json"),
            Standing::Connected {
                repositories: 5,
                by_other: false,
            },
        ),
        // This computer shares a connection that another one made. It counts
        // as its own; only who watches GitHub is told apart.
        (
            recorded!("status-shared.json"),
            Standing::Connected {
                repositories: 5,
                by_other: false,
            },
        ),
        (
            recorded!("status-standing-by.json"),
            Standing::Connected {
                repositories: 5,
                by_other: true,
            },
        ),
        (
            recorded!("status-not-connected.json"),
            Standing::NotConnected,
        ),
        // GitHub still names the accounts that have the app here. They
        // don't make it connected.
        (
            recorded!("status-after-disconnect.json"),
            Standing::NotConnected,
        ),
        (recorded!("disconnected.json"), Standing::NotConnected),
    ] {
        assert_eq!(answer(answered.as_bytes()), Answer::Standing(standing));
    }
    let Answer::Refused(refusal) = answer(recorded!("status-no-answer.json").as_bytes()) else {
        panic!("a refusal");
    };
    assert_eq!(
        (refusal.code.as_str(), refusal.sentence()),
        (
            "transport_error",
            "Could not reach the webhook relay. Please try again."
        )
    );
}

/// No recording has these.
#[test]
fn a_connection_that_needs_attention_and_answers_that_say_nothing() {
    let says = |state: &str| {
        let text = format!(
            r#"{{"ok":true,"outcome":{{"state":"{state}","message":"First.\nRun this."}}}}"#
        );
        answer(text.as_bytes())
    };
    assert_eq!(
        says("needs_attention"),
        Answer::Standing(Standing::NeedsAttention {
            sentence: "First.".into()
        })
    );
    assert_eq!(says("something_new"), Answer::Unreadable);
    for text in [
        "",
        "error: unexpected argument '--json' found",
        "{}",
        r#"{"ok":true}"#,
        r#"{"ok":true,"outcome":{"state":"connected"}}"#,
        r#"{"ok":false}"#,
        // How a `ck` before this contract answers.
        r#"{"ok":true,"outcome":{"source":"github","message":"Disconnected."}}"#,
        r#"{"ok":false,"error":{"error":"no_session"},"message":"Sign in."}"#,
    ] {
        assert_eq!(answer(text.as_bytes()), Answer::Unreadable, "{text}");
    }
}
