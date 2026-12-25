//! What Flows reads, and when its button and presses have what they need.

use super::*;

#[test]
fn flows_alone_reads_the_catalog_and_the_shown_providers_once() {
    let mut window = Window::new();
    assert!(window.reads.is_empty() && window.inventory.is_empty());
    window.show(&["openai", "appstoreconnect"]);
    let bodies: Vec<Value> = window
        .reads
        .iter()
        .map(|read| serde_json::from_slice(&read.request().2).unwrap())
        .collect();
    assert_eq!(
        bodies,
        [
            json!({"method": "login.providers", "params": {}}),
            json!({"method": "connect.describe", "params": {
                "providers": ["appstoreconnect", "openai"]
            }}),
        ]
    );
    window.answer_catalog("automatic");
    window.answer_services(described(|_| {}));
    window.reads.clear();
    window.poll();
    assert!(window.reads.is_empty(), "each read is asked for once");

    // Shown again after it went, both are read again; the last good answers
    // stand meanwhile.
    window.show(&[]);
    assert!(window.reads.is_empty());
    window.show(&["openai"]);
    assert!(window.definition().is_some());
    assert_eq!(
        window.read_methods(),
        ["login.providers", "connect.describe"]
    );
    assert!(window.inventory.is_empty());
}

#[test]
fn without_the_vaults_promise_nothing_is_read_or_offered() {
    let mut window = Window::new();
    window.providers = vec!["openai".into()];
    window.state.observe_ref_binding(false);
    assert!(window.state.flow_key_reads(&window.providers).is_empty());
    window.poll();
    assert_eq!(window.reads.len(), 2, "both reads go out once it is there");
    window.answer_catalog("automatic");
    window.answer_services(described(|_| {}));
    assert!(window.definition().is_some());
    window.state.observe_ref_binding(false);
    assert_eq!(window.definition(), None);
}

#[test]
fn a_pending_or_failed_read_gives_no_button_and_a_later_failure_takes_none_away() {
    let failed = CallError::NotSent(std::io::Error::other("closed").into());
    let mut window = Window::new();
    window.show(&["openai"]);
    assert_eq!(window.definition(), None, "both pending");
    window.answer(|kind| *kind == ReadKind::Providers, Err(&failed));
    window.answer_services(described(|_| {}));
    assert_eq!(window.definition(), None, "no catalog");
    window.show(&[]);
    window.show(&["openai"]);
    window.answer_catalog("automatic");
    assert!(window.definition().is_some());

    let mut window = Window::new();
    window.show(&["openai"]);
    window.answer_catalog("automatic");
    assert_eq!(window.definition(), None, "no description");
    window.answer(
        |kind| matches!(kind, ReadKind::FlowServices(_)),
        Err(&failed),
    );
    assert_eq!(window.definition(), None);
    window.show(&[]);
    window.show(&["openai"]);
    window.answer_services(described(|_| {}));
    window.answer(|kind| *kind == ReadKind::Providers, Err(&failed));
    assert!(window.definition().is_some(), "the last good answers stand");

    // Another connection starts from nothing.
    let effects = window.state.reconnect();
    window.keep(effects);
    window.poll();
    assert_eq!(window.definition(), None);
    window.answer_catalog("automatic");
    window.answer_services(described(|_| {}));
    assert!(window.definition().is_some());
}

#[test]
fn a_changed_definition_closes_an_unsent_form_and_an_equal_renewal_leaves_it() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST).unwrap();
    window.opened();
    // The Sign-ins & keys place reads the same catalog again.
    let effects = window.state.open();
    window.keep(effects);
    window.answer_catalog("automatic");
    window.press(|state, input| state.close(Close::Place, input));
    assert_eq!(window.form().step(), FlowStep::Key);
    let sent = window.sent();
    // The vault now asks about voice and media: another form.
    window.show(&[]);
    window.show(&["openai"]);
    assert!(
        window.state.flow_key().is_none(),
        "nothing shows the missing key any more"
    );
    window.open(FIRST + 1).unwrap();
    window.opened();
    window.answer_catalog("ask");
    assert!(window.state.flow_key().is_none());
    assert_eq!(
        window.sent(),
        sent + 1,
        "only the new form's start went out"
    );

    let definition = window.definition().unwrap();
    window.state.observe_ref_binding(false);
    let pressed = window.press(|state, input| {
        state.open_flow_key(
            FlowKeyPress {
                opening: FIRST + 2,
                provider: "openai",
                connect_ref: REF,
                definition: &definition,
            },
            input,
        )
    });
    assert_eq!(pressed, None);
    assert!(window.state.flow_key().is_none());
}

/// The Sign-ins & keys place, opened and closed in another window, reads its
/// own list and watch and touches neither the form nor what Flows reads.
#[test]
fn the_place_opened_beside_flows_keeps_its_own_reads_and_leaves_the_form() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST).unwrap();
    window.opened();
    let effects = window.state.open();
    window.keep(effects);
    assert_eq!(window.inventory.len(), 1);
    window.poll();
    assert_eq!(
        window.read_methods(),
        ["connectors.list", "login.providers"],
        "the place's reads, and none of Flows' own"
    );
    let sent = window.sent();
    window.press(|state, input| state.close(Close::Place, input));
    window.poll();
    assert_eq!(
        window.sent(),
        sent,
        "the place cancels no session but its own"
    );
    assert_eq!(window.form().step(), FlowStep::Key);
    assert_eq!(window.save(Some(KEY)), Some(complete(KEY)));
    window.event(&ending("done_without_notes"));
    assert!(window.state.flow_key().is_none());
    assert!(window.reads.is_empty() && window.inventory.len() == 1);
}

/// A vault that answers as if it didn't know a read blocks presses. While
/// only Flows needs it, a good catalog is enough to go on; while the place
/// is open too, its list must be good as well.
#[test]
fn a_good_catalog_recovers_flows_alone_and_not_the_place() {
    let unknown = br#"{"result":{"error":{"code":"not_found","class":"permanent"}}}"#;
    let mut window = Window::new();
    window.show(&["openai"]);
    window.answer(|kind| *kind == ReadKind::Providers, Ok(unknown));
    window.answer_services(described(|_| {}));
    assert!(window.state.unrecognised());
    window.show(&[]);
    window.show(&["openai"]);
    window.answer_catalog("automatic");
    assert!(!window.state.unrecognised());
    assert!(window.definition().is_some());

    let effects = window.state.open();
    window.keep(effects);
    window.answer(|kind| *kind == ReadKind::List, Ok(unknown));
    window.answer_catalog("automatic");
    assert!(window.state.unrecognised(), "the place needs its list too");
    assert_eq!(window.definition(), None);
    window.press(|state, input| state.close(Close::Place, input));
    assert!(!window.state.unrecognised());
    assert!(window.definition().is_some());
}

fn sign_in(state: &mut State, input: Input<'_>) -> Option<Effect> {
    let need = Need {
        provider: "openai".into(),
        connect_ref: "install-card:01".into(),
        resource: None,
    };
    state.start_connect(&need, "OpenAI", ConnectMethod::SignIn, input)
}

fn card_key(state: &mut State, input: Input<'_>) -> Option<Effect> {
    state.create_fields(
        "appstoreconnect",
        "install-card:01",
        "",
        Vec::new(),
        false,
        values,
        input,
    )
}

/// One sign-in session and one key creation, whoever opened it. A form that
/// has nothing open yet holds nobody back.
#[test]
fn an_approval_card_and_a_flows_form_never_open_two_at_once() {
    let mut window = Window::showing("openai", "automatic");
    let effects = window.state.open();
    window.keep(effects);

    // The card's sign-in holds Flows back, and its answer isn't the form's.
    let card = window.press(sign_in).unwrap();
    assert_eq!(
        card,
        json!({"method": "login.start", "params": {"provider": "openai"}})
    );
    assert!(!window.state.flow_key_may_open());
    assert_eq!(window.open(FIRST), None);
    assert!(window.state.flow_key().is_none());
    window.press(|state, input| state.close(Close::Panel, input));
    assert!(window.state.flow_key_may_open());

    // Flows' session holds the card back, and closing the card's step
    // doesn't touch it.
    assert_eq!(window.open(FIRST), Some(start("apikey:openai")));
    assert!(window.state.flow_key_busy() && !window.state.flow_key_may_open());
    let others: [fn(&mut State, Input<'_>) -> Option<Effect>; 2] = [sign_in, card_key];
    for other in others {
        assert_eq!(window.press(other), None);
    }
    window.press(|state, input| state.close(Close::Panel, input));
    window.opened();
    assert_eq!(window.close(), Some(cancel()));

    // A form of several values has nothing open until it is sent.
    window.show(&["appstoreconnect"]);
    window.answer_services(described(|_| {}));
    assert_eq!(window.open(FIRST + 1), None);
    assert!(!window.state.flow_key_busy());
    let sent = window.press(card_key).unwrap();
    assert_eq!(sent["params"]["connect_ref"], "install-card:01");
    assert!(!window.state.flow_key_may_send(FIRST + 1));
    assert_eq!(window.create("", false, true), None);
    window.reply(Err(&lost()));
    assert!(!window.state.flow_key_may_send(FIRST + 1), "a lost answer");
    window.state.drop_creation_of(Owner::Card {
        provider: "appstoreconnect",
        connect_ref: "install-card:01",
    });
    assert_eq!(window.create("", false, true), Some(create()));
    for other in others {
        assert_eq!(window.press(other), None);
    }
    assert!(!window.state.may_create());
    window.reply(Ok(&token_sample("create")));
    assert!(window.state.flow_key().is_none() && window.state.may_create());
    assert!(
        !window.state.key_kept("appstoreconnect", REF),
        "the card's own forms never take this key as theirs"
    );
    assert_eq!(window.state.take_turn(), None);
}
