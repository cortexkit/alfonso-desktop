//! The requests each press sends, and what the vault's answers show.

use super::*;

#[test]
fn a_single_key_is_one_start_and_one_complete_and_the_watch_decides() {
    let mut window = Window::showing("openai", "automatic");
    assert_eq!(window.open(FIRST), Some(start("apikey:openai")));
    let form = window.form();
    assert_eq!((form.opening(), form.step()), (FIRST, FlowStep::Starting));
    assert_eq!(form.service(), "OpenAI (API Key)");
    assert_eq!(form.leave_label(), "Cancel");
    // Nothing more goes while the start is on its way.
    assert_eq!(window.open(FIRST + 1), None);
    assert_eq!(window.save(Some(KEY)), None);
    window.opened();
    assert!(window.form().key_field().is_some() && !window.form().holds_typed());

    // Neither a press the gate refuses nor an empty field sends anything.
    let refused = window.press_as(Press::Refused, |state, input| {
        state.save_flow_key(FIRST, || panic!("the key stays in its field"), input)
    });
    assert_eq!(refused, None);
    for empty in [None, Some(""), Some("  ")] {
        assert_eq!(window.save(empty), None);
        assert_eq!(window.form().step(), FlowStep::Key);
    }
    assert_eq!(window.save(Some(KEY)), Some(complete(KEY)));
    assert_eq!(window.save(Some(KEY)), None, "one press, one save");
    window.acknowledged();
    window.event(br#"{"event":"waiting"}"#);
    assert!(window.form().sending());
    window.event(&ending("done_without_notes"));
    assert!(window.state.flow_key().is_none());
    assert!(window.definition().is_some(), "the button stays");
    assert_eq!(window.sent(), 2);
    assert!(window.reads.is_empty(), "no list is read after a save");
}

/// The recorded start of an install card's key, whose request has the shape
/// this form sends.
#[test]
fn the_media_question_comes_before_the_start_and_its_answer_goes_with_it() {
    let recorded: Value =
        serde_json::from_str(fixture!("connect-media-v1/connect-media.json")).unwrap();
    for (case, media) in [("media_true", true), ("media_false", false)] {
        let mut window = Window::showing("openai", "ask");
        assert_eq!(window.open(FIRST), None, "the press only opens the form");
        assert_eq!(window.form().step(), FlowStep::Media);
        assert_eq!(window.save(Some(KEY)), None);
        let sent = window
            .press(|state, input| state.continue_flow_key(FIRST, media, input))
            .unwrap();
        let mut params = recorded["key_session"][case]["login.start"]["params"].clone();
        params["connect_ref"] = json!(REF);
        assert_eq!(sent, json!({"method": "login.start", "params": params}));
        assert_eq!(
            window.press(|state, input| state.continue_flow_key(FIRST, media, input)),
            None
        );

        // Another name keeps the answer.
        window.reply(Ok(&labelled_sample(&["exists", "reply"])));
        let named = window.name("key-2").unwrap();
        params["id"] = json!("apikey:openai:key-2");
        assert_eq!(named, json!({"method": "login.start", "params": params}));
    }
}

#[test]
fn several_values_open_no_session_and_go_out_as_one_create() {
    let mut window = Window::showing("appstoreconnect", "automatic");
    assert_eq!(window.open(FIRST), None);
    let form = window.form();
    assert_eq!(form.step(), FlowStep::Fields);
    assert_eq!(form.fields().len(), 3);
    assert!(form.retry_label().is_none() && !form.asks_name());
    assert_eq!(window.create("two words", false, true), None);
    assert_eq!(
        window.form().name_problem("two words").as_deref(),
        Some("Use a hyphen instead of a space in the name.")
    );
    assert_eq!(window.create("", true, false), None, "nothing typed");
    // The switch isn't sent where the vault doesn't ask.
    assert_eq!(window.create("", true, true), Some(create()));
    assert!(window.form().sending());
    assert_eq!(window.create("", true, true), None);
    window.reply(Ok(&token_sample("create")));
    assert!(window.state.flow_key().is_none());
    assert_eq!(window.sent(), 1);
    assert!(window.watches.is_empty() && window.reads.is_empty());

    // A name typed in the form's own field goes as the label.
    window.open(FIRST + 1);
    let mut named = create();
    named["params"]["label"] = json!("work");
    assert_eq!(window.create(" work ", false, true), Some(named));
}

/// Each refusal of a second key under the reference, wherever it comes.
#[test]
fn a_connection_that_has_its_key_ends_the_form_with_close_only() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.reply(Ok(&bound_reply("login.start")));
    window.assert_final(HAS_KEY);

    window.open(FIRST + 1);
    window.opened();
    window.save(Some(KEY));
    // The vault says so on the session's watch. Were the same refusal to
    // answer the save itself, the form would end the same way, and the
    // session's own event would come too late to matter.
    window.reply(Ok(&bound_reply("login.start")));
    window.event(&bound_event());
    window.assert_final(HAS_KEY);

    window.open(FIRST + 2);
    window.opened();
    window.save(Some(KEY));
    window.acknowledged();
    window.event(&bound_event());
    // The page stays after the automation stopped waiting.
    window.state.withdraw_flow_key(FIRST + 2);
    window.show(&[]);
    window.assert_final(HAS_KEY);

    let mut window = Window::showing("appstoreconnect", "automatic");
    window.open(FIRST);
    window.create("", false, true);
    window.reply(Ok(&bound_reply("key.create")));
    window.assert_final(HAS_KEY);
    assert!(window.reads.is_empty());
}

#[test]
fn a_name_taken_at_the_start_asks_for_one_and_opens_another_key_step() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.reply(Ok(&labelled_sample(&["exists", "reply"])));
    let form = window.form();
    assert_eq!(form.step(), FlowStep::Name);
    assert_eq!(form.name_suggestion(), Some(NameSuggestion::Reading));
    let caption = "Another OpenAI (API Key) key is already saved. Give this one a name.";
    assert_eq!(form.name_caption().as_deref(), Some(caption));
    assert_eq!(form.name_problem("").as_deref(), Some(caption));
    let list = window.reads.last().unwrap().clone();
    assert_eq!(
        serde_json::from_slice::<Value>(&list.request().2).unwrap(),
        json!({"method": "connectors.list", "params": {}})
    );
    window.answer(
        |kind| *kind == ReadKind::KeyIds,
        Ok(&labelled_sample(&["connectors.list"])),
    );
    assert_eq!(
        window.form().name_suggestion(),
        Some(NameSuggestion::Ready(Some("key-2".into())))
    );
    assert!(
        window.state.rows().is_none(),
        "the read never becomes the place's list"
    );

    // Names that can't help send nothing.
    for unusable in ["", "  ", "two words", "a:b"] {
        assert_eq!(window.name(unusable), None);
    }
    assert_eq!(window.name("work"), Some(start("apikey:openai:work")));
    window.reply(Ok(&labelled_sample(&["exists", "reply"])));
    let form = window.form();
    let taken = "A key named work already exists. Choose another name.";
    assert_eq!(form.name_problem(" work ").as_deref(), Some(taken));
    assert_eq!(form.name_problem("key-2"), None);
    assert_eq!(window.name("work"), None);
    // The vault doesn't keep keys under every name the app lets through.
    assert_eq!(window.name("key-2"), Some(start("apikey:openai:key-2")));
    window.reply(Ok(&labelled_sample(&["invalid_params", "reply"])));
    assert_eq!(window.form().step(), FlowStep::Name);
    assert_eq!(
        window.form().name_problem("key-2").as_deref(),
        Some(key_name::NOT_ALLOWED)
    );

    assert_eq!(window.name("key-3"), Some(start("apikey:openai:key-3")));
    let sent = window.sent();
    window.opened();
    assert!(!window.form().holds_typed(), "no key was typed yet");
    assert_eq!(window.sent(), sent, "the key waits for its own press");
    assert_eq!(window.save(None), None);
    assert_eq!(window.save(Some(KEY)), Some(complete(KEY)));
    window.event(&ending("done_without_notes"));
    assert!(window.state.flow_key().is_none());
    assert_eq!(
        window.read_methods(),
        ["connectors.list"],
        "the list is read once in the form's life"
    );
}

#[test]
fn a_name_taken_after_the_save_keeps_the_key_for_the_named_step() {
    // The refusal may end the session or answer the save itself.
    for by_reply in [false, true] {
        let mut window = Window::showing("openai", "automatic");
        window.open(FIRST);
        window.opened();
        window.save(Some(KEY));
        if by_reply {
            window.reply(Ok(&action_sample(&["login_refusals", "exists"])));
        } else {
            window.acknowledged();
        }
        window.event(&ending("exists"));
        assert_eq!(window.form().step(), FlowStep::Name);
        assert!(window.form().holds_typed());
        // A list that can't be read leaves the field empty.
        window.answer(|kind| *kind == ReadKind::KeyIds, Err(&lost()));
        assert_eq!(
            window.form().name_suggestion(),
            Some(NameSuggestion::Ready(None))
        );
        assert_eq!(window.name("key-2"), Some(start("apikey:openai:key-2")));
        let sent = window.sent();
        window.opened();
        assert_eq!(window.sent(), sent, "the app never saves by itself");
        assert!(window.form().holds_typed());
        assert_eq!(window.save(None), Some(complete(KEY)));
        // Taken again: the same key, under yet another name.
        window.event(&ending("exists"));
        window.name("key-3").unwrap();
        window.opened();
        let kept = window.state.take_flow_key(FIRST).unwrap().into_field();
        assert_eq!(kept, KEY);
        assert!(!window.form().holds_typed(), "the field has it now");
        assert_eq!(window.save(Some("sk-other")), Some(complete("sk-other")));
        window.event(&ending("done_without_notes"));
        assert!(window.state.flow_key().is_none());
        assert_eq!(window.read_methods(), ["connectors.list"]);
    }
}

#[test]
fn a_taken_name_for_several_values_sends_them_again_under_the_label() {
    let mut catalog: Value = serde_json::from_slice(&catalog("ask")).unwrap();
    for entry in catalog["result"]["providers"].as_array_mut().unwrap() {
        if entry["id"] == "tokenkey:appstoreconnect" {
            entry["media_choice"] = json!(true);
        }
    }
    let mut window = Window::new();
    window.show(&["appstoreconnect"]);
    window.answer(
        |kind| *kind == ReadKind::Providers,
        Ok(&serde_json::to_vec(&catalog).unwrap()),
    );
    window.answer_services(described(|_| {}));
    window.reads.clear();

    window.open(FIRST);
    let mut expected = create();
    expected["params"]["media"] = json!(true);
    assert_eq!(window.create("", true, true), Some(expected.clone()));
    window.reply(Ok(&token_sample("exists")));
    let form = window.form();
    assert_eq!(form.step(), FlowStep::Fields);
    assert!(form.asks_name() && form.holds_typed());
    assert_eq!(
        form.name_problem("").as_deref(),
        Some("Another App Store Connect key is already saved. Give this one a name.")
    );
    let row: Value = serde_json::from_str(fixture!("token-key-v1.1/desktop-key.json")).unwrap();
    let list = json!({"result": {"rows": [
        row["connectors.list_row"].clone(), row["connectors.list_labelled_row"].clone()
    ]}});
    window.answer(
        |kind| *kind == ReadKind::KeyIds,
        Ok(&serde_json::to_vec(&list).unwrap()),
    );
    assert_eq!(
        window.form().name_suggestion(),
        Some(NameSuggestion::Ready(Some("key-2".into())))
    );
    assert_eq!(window.create("", true, false), None);
    // The first answer about voice and media stays, whatever the switch
    // says now.
    expected["params"]["label"] = json!("work");
    assert_eq!(window.create("work", false, false), Some(expected.clone()));
    window.reply(Ok(&token_sample("exists")));
    assert_eq!(window.create("work", false, false), None);
    let handed: Vec<(String, String)> = window
        .state
        .take_flow_values(FIRST)
        .unwrap()
        .into_iter()
        .map(|(name, value)| (name, value.into_field()))
        .collect();
    assert_eq!(handed[2], ("private_key".to_owned(), KEY.to_owned()));
    expected["params"]["label"] = json!("key-2");
    assert_eq!(window.create("key-2", false, true), Some(expected));
    window.reply(Ok(&token_sample("create_labelled")));
    assert!(window.state.flow_key().is_none());
    assert_eq!(window.read_methods(), ["connectors.list"]);
    assert_eq!(window.sent(), 3);
}

#[test]
fn too_many_open_sign_ins_offer_one_start_per_press() {
    let limit = action_sample(&["login_refusals", "login_session_limit"]);
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.reply(Ok(&limit));
    let form = window.form();
    let refused = FlowStep::TryAgain {
        key_rejected: false,
    };
    assert_eq!((form.step(), form.problem()), (refused, Some(TOO_MANY)));
    assert_eq!(
        (form.retry_label(), form.leave_label()),
        (Some("Try again"), "Close")
    );
    assert_eq!(window.retry(), Some(start("apikey:openai")));
    assert_eq!(window.retry(), None);

    // Under another name, the name and the key stay.
    window.opened();
    window.save(Some(KEY));
    window.event(&ending("exists"));
    window.name("key-2").unwrap();
    window.reply(Ok(&limit));
    assert_eq!(window.form().step(), refused);
    assert_eq!(window.retry(), Some(start("apikey:openai:key-2")));
    window.opened();
    assert_eq!(window.save(None), Some(complete(KEY)));
}

/// Any other refusal keeps the words the sign-in panel and the card's form
/// show for it.
#[test]
fn other_refusals_keep_their_words() {
    let mut window = Window::showing("openai", "automatic");
    window.open(FIRST);
    window.reply(Ok(&action_sample(&["login_refusals", "provider_error"])));
    assert_eq!(
        window.form().problem(),
        Some("OpenAI (API Key) didn’t start the sign-in. Try again.")
    );
    window.retry().unwrap();
    window.opened();
    window.save(Some(KEY));
    window.event(&ending("key_rejected"));
    let form = window.form();
    assert_eq!(form.step(), FlowStep::TryAgain { key_rejected: true });
    assert_eq!(
        form.problem(),
        Some(
            "OpenAI (API Key) refused this key, so nothing was saved. Check the key and try again."
        )
    );
    assert!(!form.holds_typed());
    window.retry().unwrap();
    window.opened();
    assert_eq!(window.save(None), None);

    let mut window = Window::showing("appstoreconnect", "automatic");
    window.open(FIRST);
    window.create("", false, true);
    window.reply(Ok(&token_sample("invalid_key_id")));
    let form = window.form();
    assert_eq!(form.step(), FlowStep::Fields);
    assert_eq!(form.refused_field(), Some("key_id"));
    assert_eq!(
        form.problem(),
        Some("The vault didn’t accept the Key ID. Check it and try again.")
    );
    assert!(form.retry_label().is_none() && !form.holds_typed());
    assert_eq!(window.create("", false, true), Some(create()));
}

/// The sentences are for this form alone: the same refusal in the sign-in
/// panel and in a card's form keeps the words it had.
#[test]
fn other_forms_keep_their_words_for_the_same_refusals() {
    assert_eq!(
        words::refusal(RefusalCode::ConnectRefBound, "OpenAI", None),
        words::refusal(RefusalCode::Unknown, "OpenAI", None)
    );
    for reason in [Failure::ConnectRefBound, Failure::LoginSessionLimit] {
        assert_eq!(
            words::failure(reason, Mode::Key, "OpenAI"),
            words::UNKNOWN_ENDING
        );
    }
    assert_eq!(
        fields_refusal_words(&Refusal::ConnectRefBound, |_| None),
        fields_refusal_words(&Refusal::Unknown, |_| None)
    );
    for sentence in [HAS_KEY, MAYBE_SAVED, TOO_MANY] {
        assert!(!sentence.contains('\''));
    }
    assert_eq!(words::CONNECTION_HAS_KEY, HAS_KEY);
    assert_eq!(words::CONNECTION_HAS_A_KEY, MAYBE_SAVED);
    assert_eq!(words::TOO_MANY_SIGN_INS, TOO_MANY);
}
