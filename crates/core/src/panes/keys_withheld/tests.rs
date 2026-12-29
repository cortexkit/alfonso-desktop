use serde_json::json;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

const NOW: i64 = 1_798_000_000_000;

fn groups(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

fn permission(group: &str) -> Permission {
    Permission::offered("striatum", group).unwrap()
}

fn refused(code: &str, class: &str) -> Answer {
    let body = json!({"result": {"error": {"code": code, "class": class}}});
    Answer::of(Ok(serde_json::to_vec(&body).unwrap()))
}

fn card(group: &str) -> BTreeMap<Permission, String> {
    BTreeMap::from([(permission(group), format!("card-{group}"))])
}

fn ask(requests: &mut Requests, group: &str, key: &str) -> Option<String> {
    requests.asked(permission(group), NOW, || key.into())
}

fn allows(group: &str, live: bool) -> Face {
    Face {
        act: Some(Act::Allow(permission(group))),
        live,
        line: None,
    }
}

#[test]
fn the_sentence_names_every_group_and_the_computer() {
    for (withheld, words) in [
        (&["llm-provider"][..], "your AI sign-ins and keys"),
        (&["llm-gateway"], "your company gateway keys"),
        (&["media-provider"], "your keys for voice and pictures"),
        (
            &["llm-gateway", "media-provider"],
            "your company gateway keys and your keys for voice and pictures",
        ),
        (
            &["media-provider", "llm-gateway", "llm-provider"],
            "your AI sign-ins and keys, your company gateway keys and your keys for voice and pictures",
        ),
        (&["a-future-group"], "some of your keys"),
        (&["a-future-group", "another"], "some of your keys"),
        (
            &["a-future-group", "llm-gateway"],
            "your company gateway keys and some of your keys",
        ),
        (&[], "some of your keys"),
    ] {
        let withheld = groups(withheld);
        assert_eq!(
            here(&withheld),
            format!(
                "AI Model Routing isn’t allowed to see {words}, so it can’t offer their models."
            )
        );
        assert_eq!(
            there(&withheld, "Birch"),
            format!("AI Model Routing on Birch isn’t allowed to see {words}. Allow it there.")
        );
    }
}

#[test]
fn a_button_stands_only_where_the_vault_and_the_list_in_the_code_allow_it() {
    let requests = Requests::default();
    let gateway = groups(&["llm-gateway"]);
    assert_eq!(requests.face(&gateway, true), allows("llm-gateway", true));
    assert_eq!(requests.face(&gateway, false), Face::default());
    for unknown in [&["web-search"][..], &["a-future-group"], &[]] {
        assert_eq!(requests.face(&groups(unknown), true), Face::default());
    }
    // One press asks for one permission: the first that may be asked for.
    let several = groups(&["a-future-group", "media-provider", "llm-gateway"]);
    assert_eq!(
        requests.face(&several, true),
        allows("media-provider", true)
    );
    assert_eq!(ALLOW, "Allow…");
}

#[test]
fn a_request_waits_for_its_card_and_then_opens_it() {
    let now = Instant::now();
    let gateway = groups(&["llm-gateway"]);
    let mut requests = Requests::default();
    let key = ask(&mut requests, "llm-gateway", "desktop-first-0001");
    assert_eq!(key.as_deref(), Some("desktop-first-0001"));
    assert!(requests.awaits(permission("llm-gateway")));
    assert_eq!(requests.face(&gateway, true), allows("llm-gateway", false));
    assert_eq!(
        ask(&mut requests, "llm-gateway", "desktop-second-001"),
        None,
        "one request at a time"
    );

    requests.answered(permission("llm-gateway"), Answer::Filed, now);
    assert_eq!(*requests.keys(), Keys::default(), "its answer came");
    assert!(requests.awaits(permission("llm-gateway")));
    assert_eq!(requests.face(&gateway, true), allows("llm-gateway", false));

    assert!(requests.cards_are(card("llm-gateway"), now));
    assert!(!requests.cards_are(card("llm-gateway"), now));
    assert!(!requests.awaits(permission("llm-gateway")));
    let open = Act::Open(permission("llm-gateway"), "card-llm-gateway".into());
    let face = requests.face(&gateway, true);
    assert_eq!((face.act, face.live), (Some(open.clone()), true));
    assert_eq!(open.label(), "Open the request");
    assert_eq!(
        ask(&mut requests, "llm-gateway", "desktop-second-001"),
        None
    );
    // The card can be answered whatever the vault takes by now.
    assert_eq!(requests.face(&gateway, false).act, Some(open));
}

/// Its card can be on the list before the vault's own answer comes.
#[test]
fn a_card_that_comes_first_isnt_waited_for() {
    let now = Instant::now();
    let mut requests = Requests::default();
    ask(&mut requests, "llm-gateway", "desktop-first-0001");
    requests.cards_are(card("llm-gateway"), now);
    requests.answered(permission("llm-gateway"), Answer::Filed, now);
    assert!(!requests.awaits(permission("llm-gateway")));
    assert!(requests.card(permission("llm-gateway")).is_some());
    assert_eq!(requests.tick(now + ARRIVES_WITHIN), (false, None));
}

#[test]
fn an_answered_card_has_the_lists_read_at_once_and_two_seconds_later() {
    let now = Instant::now();
    let after = |seconds| now + Duration::from_secs(seconds);
    let both = groups(&["llm-gateway", "media-provider"]);
    let mut requests = Requests::default();
    requests.cards_are(card("llm-gateway"), now);
    assert_eq!(requests.looks(), 0);

    assert!(requests.cards_are(BTreeMap::new(), now));
    assert_eq!(requests.looks(), 1);
    assert_eq!(requests.face(&both, true), allows("llm-gateway", false));
    assert_eq!(
        requests.tick(after(1)),
        (false, Some(Duration::from_secs(1)))
    );
    assert_eq!(requests.looks(), 1);
    assert!(requests.tick(after(2)).0);
    assert_eq!(requests.looks(), 2);
    // Routing doesn't withhold the first group any more, and the button goes
    // on to the next.
    assert_eq!(
        requests.face(&groups(&["media-provider"]), true),
        allows("media-provider", true)
    );
    assert_eq!(requests.tick(after(3)), (true, None));
    // It was declined: the same can be asked for again, as a new request.
    assert_eq!(requests.face(&both, true), allows("llm-gateway", true));
    assert_eq!(requests.tick(after(60)), (false, None));
    assert_eq!(requests.looks(), 2, "nothing is read on and on");
}

#[test]
fn a_permission_that_stands_already_only_has_the_lists_read() {
    let now = Instant::now();
    let mut requests = Requests::default();
    ask(&mut requests, "llm-gateway", "desktop-first-0001");
    requests.answered(permission("llm-gateway"), Answer::Given, now);
    assert_eq!(requests.looks(), 1);
    let face = requests.face(&groups(&["llm-gateway"]), true);
    assert_eq!(face, allows("llm-gateway", false), "and nothing is said");
}

#[test]
fn a_card_that_doesnt_come_is_said_and_can_still_come() {
    let now = Instant::now();
    let gateway = groups(&["llm-gateway"]);
    let mut requests = Requests::default();
    ask(&mut requests, "llm-gateway", "desktop-first-0001");
    requests.answered(permission("llm-gateway"), Answer::Waits, now);
    assert_eq!(requests.tick(now), (false, Some(ARRIVES_WITHIN)));
    assert_eq!(requests.tick(now + ARRIVES_WITHIN), (true, None));
    let face = requests.face(&gateway, true);
    assert_eq!(face.line, Some(Line::plain(NOT_LISTED)));
    assert!(face.live);
    requests.cards_are(card("llm-gateway"), now);
    let face = requests.face(&gateway, true);
    assert!(matches!(face.act, Some(Act::Open(..))) && face.line.is_none());
}

#[test]
fn a_lost_answer_keeps_the_key_for_the_next_press() {
    let now = Instant::now();
    let mut requests = Requests::default();
    let first = ask(&mut requests, "llm-gateway", "desktop-first-0001");
    let lost = Answer::Lost("The Credential Vault didn’t answer in time.".into());
    requests.answered(permission("llm-gateway"), lost, now);
    let face = requests.face(&groups(&["llm-gateway"]), true);
    assert_eq!(face.act, Some(Act::Allow(permission("llm-gateway"))));
    assert!(face.live, "the person can ask again");
    assert_eq!(
        face.line.unwrap().words,
        "The Credential Vault didn’t answer in time."
    );
    assert_eq!(
        ask(&mut requests, "llm-gateway", "desktop-second-001"),
        first
    );
    // The request arrived after all. What is asked for after its card is
    // answered is a new one.
    requests.answered(permission("llm-gateway"), Answer::Lost(String::new()), now);
    requests.cards_are(card("llm-gateway"), now);
    requests.cards_are(BTreeMap::new(), now);
    requests.tick(now + SETTLES);
    assert_eq!(
        ask(&mut requests, "llm-gateway", "desktop-second-001").as_deref(),
        Some("desktop-second-001")
    );
}

#[test]
fn a_refusal_says_why_in_words_a_person_reads() {
    let now = Instant::now();
    let gateway = groups(&["llm-gateway"]);
    for (code, class, words, cannot_ask) in [
        (
            "no_approver",
            "transient",
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
            true,
        ),
        ("too_many_pending", "transient", TOO_MANY, false),
        (
            "card_unavailable",
            "transient",
            "The vault couldn’t do this. Try again.",
            false,
        ),
        (
            "store_error",
            "transient",
            "The vault couldn’t do this. Try again.",
            false,
        ),
        (
            "secret_home_elsewhere",
            "permanent",
            "This is managed on the computer that keeps it.",
            false,
        ),
        (
            "remote_setup_incomplete",
            "permanent",
            "This is managed on the computer that keeps it.",
            false,
        ),
        (
            "invalid_category_name",
            "permanent",
            "The vault refused this.",
            false,
        ),
        (
            "a_future_code",
            "permanent",
            "The vault refused this.",
            false,
        ),
    ] {
        let mut requests = Requests::default();
        ask(&mut requests, "llm-gateway", "desktop-first-0001");
        requests.answered(permission("llm-gateway"), refused(code, class), now);
        let face = requests.face(&gateway, true);
        let line = face.line.unwrap();
        assert_eq!((line.words.as_str(), line.cannot_ask), (words, cannot_ask));
        assert!(!line.words.contains('_'));
        assert!(face.act.is_some() && face.live, "{code}");
        // What another connection's vault says is another matter.
        assert!(requests.connection_changed());
        assert_eq!(requests.face(&gateway, true), allows("llm-gateway", true));
    }
}

#[test]
fn a_vault_that_doesnt_know_the_request_is_too_old_until_the_next_connection() {
    let now = Instant::now();
    let gateway = groups(&["llm-gateway"]);
    let mut requests = Requests::default();
    ask(&mut requests, "llm-gateway", "desktop-first-0001");
    let unknown = CallError::Module(ErrorBody::new("unknown_method", "no such method"));
    requests.answered(permission("llm-gateway"), Answer::of(Err(unknown)), now);
    let face = requests.face(&gateway, true);
    assert_eq!(face.act, None);
    assert_eq!(
        face.line.unwrap().words,
        "The Credential Vault is too old for this."
    );
    assert!(requests.connection_changed());
    assert!(!requests.connection_changed());
    assert_eq!(requests.face(&gateway, true), allows("llm-gateway", true));
}
