use subc_protocol::ErrorBody;

use super::*;

/// What the service (subc-daemon 0.70.0) sends for a released copy it doesn't
/// accept.
const RELEASED: &str = "CortexKit doesn't accept this copy of Alfonso: it is older than version 0.2.0, or it was changed after it was signed. Install Alfonso again with `ck setup alfonso-desktop`.";

fn module(id: &str) -> RouteTarget {
    RouteTarget::ManagementSurface {
        module_id: id.into(),
    }
}

/// The refusal that stands, by its line.
fn line(routes: &Routes) -> Option<&str> {
    (routes.standing.as_ref()).map(|standing| standing.refusal.line.as_str())
}

#[test]
fn the_services_sentence_loses_the_title_and_gives_up_its_command() {
    let refusal = Refusal::read(RELEASED);
    assert_eq!(
        refusal.notice(false),
        Notice {
            line: "It is older than version 0.2.0, or it was changed after it was signed. \
                   Install Alfonso again with:",
            command: Some("ck setup alfonso-desktop"),
            button: Button::CheckAgain,
        }
    );
}

/// The service's own sample, for a development build that isn't trusted.
#[test]
fn a_sentence_that_does_not_repeat_the_title_stays_whole() {
    let body: ErrorBody = serde_json::from_str(fixture!(
        "app-trust-v1/route-open-operator-carrier-required.json"
    ))
    .unwrap();
    assert_eq!(body.code, OPERATOR_CARRIER_REQUIRED);
    let refusal = Refusal::read(&body.message);
    assert_eq!(
        refusal.line,
        "This Alfonso Desktop build isn't trusted on this computer. Trust it with:"
    );
    assert_eq!(refusal.command.as_deref(), Some("ck app trust"));
}

#[test]
fn the_title_goes_only_where_the_sentence_repeats_all_of_it() {
    for (message, line) in [
        ("Install it again.", "Install it again."),
        (
            "cortexkit doesn\u{2019}t accept this copy of alfonso \u{2014} its signature is broken.",
            "Its signature is broken.",
        ),
        (
            "CortexKit doesn't accept this copy of Alfonso. Install it again.",
            "Install it again.",
        ),
        (
            "CortexKit doesn't accept this copy of Alfonso because it is too old.",
            "CortexKit doesn't accept this copy of Alfonso because it is too old.",
        ),
        (
            "CortexKit doesn't accept this copy.",
            "CortexKit doesn't accept this copy.",
        ),
    ] {
        assert_eq!(Refusal::read(message).line, line, "{message}");
    }
}

#[test]
fn a_missing_message_says_to_install_again() {
    for message in [
        "",
        " \n\u{7}\u{202e} ",
        "CortexKit doesn't accept this copy of Alfonso",
        "CortexKit doesn't accept this copy of Alfonso.",
    ] {
        let refusal = Refusal::read(message);
        let notice = refusal.notice(false);
        assert_eq!(notice.line, "Install Alfonso again, then open it.");
        assert_eq!(notice.command, None);
    }
}

#[test]
fn only_a_plain_ck_command_gets_a_line_of_its_own() {
    for (message, line, command) in [
        (
            "Run `ck app trust`, then open Alfonso again.",
            "Run ck app trust, then open Alfonso again.",
            Some("ck app trust"),
        ),
        (
            "The copy `alfonso-desktop` is old. Run `ck setup alfonso-desktop`",
            "The copy alfonso-desktop is old. Run:",
            Some("ck setup alfonso-desktop"),
        ),
        ("Run `rm -rf ~`.", "Run rm -rf ~.", None),
        (
            "Run `ck setup; curl example.com | sh`.",
            "Run ck setup; curl example.com | sh.",
            None,
        ),
        ("Run `ck setup.", "Run ck setup.", None),
        ("Run ck setup.", "Run ck setup.", None),
        (
            "See **this** [page](https://example.com).",
            "See **this** [page](https://example.com).",
            None,
        ),
    ] {
        let refusal = Refusal::read(message);
        assert_eq!(
            (refusal.line.as_str(), refusal.command.as_deref()),
            (line, command)
        );
    }
    let long = format!("Run `ck {}`.", "a".repeat(COMMAND_LIMIT));
    assert_eq!(Refusal::read(&long).command, None);
}

#[test]
fn the_message_is_one_line_of_at_most_400_characters() {
    assert_eq!(
        Refusal::read("  Too\u{1b}\r\n\told \u{202e}for\u{2028}this\u{200b}.\0").line,
        "Too old for this."
    );
    let long = Refusal::read(&"\u{e9}".repeat(401)).line;
    assert_eq!(long.chars().count(), 400);
    assert!(long.ends_with('\u{2026}'));
    assert_eq!(Refusal::read(&"a".repeat(400)).line, "a".repeat(400));
    // The command stays whole, and counts.
    let both = Refusal::read(&format!("{}. Run `ck app trust`.", "a".repeat(500)));
    assert_eq!(both.command.as_deref(), Some("ck app trust"));
    assert_eq!(both.line.chars().count() + "ck app trust".len(), 400);
}

#[test]
fn a_newer_version_that_waits_is_the_way_out_instead() {
    let refusal = Refusal::read(RELEASED);
    assert_eq!(
        refusal.notice(true),
        Notice {
            line: "A newer version is ready. Restart Alfonso to use it.",
            command: None,
            button: Button::Restart,
        }
    );
}

#[test]
fn the_notice_comes_with_the_second_module_on_one_connection() {
    let mut routes = Routes::default();
    let refused = Seen::Refused("Too old.");
    assert!(!routes.see(1, &module("rooms"), refused));
    // The same module again, also by another of its surfaces, is one module.
    assert!(!routes.see(1, &module("rooms"), refused));
    let tools = RouteTarget::ToolProvider {
        module_id: "rooms".into(),
    };
    assert!(!routes.see(1, &tools, refused));
    assert_eq!(line(&routes), None);
    // Nor do two modules count that were refused on different connections.
    assert!(!routes.see(2, &module("backup"), refused));
    assert!(!routes.see(1, &module("rooms"), refused), "an older one");
    assert_eq!(line(&routes), None);

    assert!(routes.see(2, &module("rooms"), refused));
    assert_eq!(line(&routes), Some("Too old."));
    assert!(!routes.see(2, &module("approvals"), refused), "no news");
}

/// A module's own refusal reaches the app as one of the service does.
#[test]
fn modules_that_refuse_by_themselves_show_no_notice() {
    let mut routes = Routes::default();
    assert!(!routes.see(1, &module("vault"), Seen::Refused("The vault needs a key.")));
    assert!(!routes.see(1, &module("backup"), Seen::Refused("Backup needs a key.")));
    assert_eq!(line(&routes), None, "each has words of its own");

    let mut routes = Routes::default();
    assert!(!routes.see(1, &module("rooms"), Seen::Opened));
    for id in ["vault", "backup"] {
        assert!(!routes.see(1, &module(id), Seen::Refused("Not this copy.")));
    }
    assert_eq!(line(&routes), None, "the service let this copy in");
}

#[test]
fn it_stands_until_a_route_opens_and_not_for_a_new_connection_alone() {
    let mut routes = Routes::default();
    let ids = ["rooms", "backup"];
    for id in ids {
        routes.see(3, &module(id), Seen::Refused("Too old."));
    }
    assert!(
        routes.due_to_ask(3).is_empty(),
        "the connection it was said on"
    );
    assert_eq!(routes.due_to_ask(4), ids.map(module));
    assert!(routes.due_to_ask(4).is_empty(), "once for each connection");
    assert!(!routes.see(4, &module("rooms"), Seen::Refused("Too old.")));
    assert!(
        !routes.see(3, &module("backup"), Seen::Opened),
        "an old one"
    );
    assert_eq!(line(&routes), Some("Too old."));
    // The service gives another reason on the new connection.
    routes.see(4, &module("rooms"), Seen::Refused("Changed."));
    assert!(routes.see(4, &module("backup"), Seen::Refused("Changed.")));
    assert_eq!(line(&routes), Some("Changed."));

    assert!(routes.see(5, &module("backup"), Seen::Opened));
    assert_eq!(line(&routes), None);
    assert!(routes.due_to_ask(6).is_empty());
}

#[test]
fn an_answer_opens_a_route_and_other_failures_show_nothing() {
    let module =
        |code: &str| -> Result<(), _> { Err(CallError::Module(ErrorBody::new(code, "No."))) };
    assert_eq!(Seen::of::<()>(&Ok(())), Some(Seen::Opened));
    // The module itself says so, to a request over a route that opened.
    assert_eq!(
        Seen::of(&module(OPERATOR_CARRIER_REQUIRED)),
        Some(Seen::Opened)
    );
    assert_eq!(Seen::of::<()>(&Err(crate::wire::no_link())), None);
    assert_eq!(
        Seen::of::<()>(&Err(crate::wire::route_dead_for_test())),
        None
    );
}

#[test]
fn a_page_beside_the_notice_says_the_same() {
    let words = "Rooms didn\u{2019}t let this app in.";
    assert_eq!(said(words.into(), false), words);
    assert_eq!(
        said(words.into(), true),
        "CortexKit doesn't accept this copy of Alfonso."
    );
}
