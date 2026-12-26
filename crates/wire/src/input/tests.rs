use super::*;

#[test]
fn a_missing_file_or_member_takes_each_choice_s_own_default() {
    let defaults = Input {
        plain: KeyChoice::Steer,
        command_return: KeyChoice::Queue,
        option_return: KeyChoice::Interrupt,
        microphone: None,
    };
    assert_eq!(Input::default(), defaults);
    assert_eq!(serde_json::from_str::<Input>("{}").unwrap(), defaults);
    assert_eq!(
        Input::read(Path::new("/nonexistent/alfonso/input.json")),
        defaults
    );
    assert_eq!(
        serde_json::from_str::<Input>(r#"{"return":"new_line"}"#).unwrap(),
        Input {
            plain: KeyChoice::NewLine,
            ..defaults.clone()
        }
    );
}

#[test]
fn an_unknown_word_or_a_choice_the_key_lacks_resets_only_that_key() {
    let read = serde_json::from_str::<Input>(
        r#"{"return":"shout","command_return":"new_line","option_return":"steer","microphone":"USB Mic","volume":3}"#,
    )
    .unwrap();
    assert_eq!(
        read,
        Input {
            plain: KeyChoice::Steer,
            command_return: KeyChoice::Queue,
            option_return: KeyChoice::Steer,
            microphone: Some("USB Mic".into()),
        }
    );
}

#[test]
fn the_file_uses_the_words_it_reads() {
    let input = Input {
        plain: KeyChoice::NewLine,
        command_return: KeyChoice::Interrupt,
        option_return: KeyChoice::Queue,
        microphone: Some("Studio Display Microphone".into()),
    };
    let bytes = serde_json::to_string(&input).unwrap();
    assert_eq!(
        bytes,
        r#"{"return":"new_line","command_return":"interrupt","option_return":"queue","microphone":"Studio Display Microphone"}"#
    );
    assert_eq!(serde_json::from_str::<Input>(&bytes).unwrap(), input);
    // The system default is the absence of a device.
    assert_eq!(
        serde_json::to_string(&Input::default()).unwrap(),
        r#"{"return":"steer","command_return":"queue","option_return":"interrupt"}"#
    );
}

#[test]
fn only_return_can_start_a_new_line() {
    assert_eq!(SendKey::Return.choices().len(), 4);
    for key in [SendKey::Command, SendKey::Option] {
        assert!(!key.choices().contains(&KeyChoice::NewLine));
        assert_eq!(
            Input::default().with(key, KeyChoice::NewLine),
            Input::default()
        );
    }
    assert_eq!(
        Input::default()
            .with(SendKey::Return, KeyChoice::NewLine)
            .keys()
            .plain,
        KeyChoice::NewLine
    );
}

#[test]
fn keys_are_written_with_symbols_on_macos_and_words_elsewhere() {
    assert_eq!(
        SendKey::ALL.map(|key| key.label(true)),
        ["Return", "\u{2318}Return", "\u{2325}Return"]
    );
    assert_eq!(
        SendKey::ALL.map(|key| key.label(false)),
        ["Enter", "Ctrl+Enter", "Alt+Enter"]
    );
    assert_eq!(shift_return(true), "\u{21e7}Return");
    assert_eq!(shift_return(false), "Shift+Enter");
    assert_eq!(
        SendKey::Option.interrupt_hint(true),
        "Hold \u{2325}Return to interrupt"
    );
    assert_eq!(
        SendKey::Option.interrupt_hint(false),
        "Hold Alt+Enter to interrupt"
    );
    assert_eq!(
        SendKey::Return.about(false),
        "What Enter does while a reply is running. When nothing runs, it sends."
    );
    assert_eq!(
        KeyChoice::NewLine.about(true),
        "Starts a new line. Shift+Return sends instead; the other two keys still send."
    );
}

#[test]
fn interrupt_holds_only_where_a_running_reply_can_be_stopped() {
    assert_eq!(does(KeyChoice::Steer, true), Does::Send { steer: true });
    assert_eq!(does(KeyChoice::Queue, true), Does::Send { steer: false });
    assert_eq!(does(KeyChoice::Interrupt, true), Does::HoldToInterrupt);
    assert_eq!(
        does(KeyChoice::Interrupt, false),
        Does::Send { steer: false }
    );
    assert_eq!(does(KeyChoice::NewLine, true), Does::NewLine);
    assert_eq!(
        shift_return_does(KeyChoice::NewLine),
        Does::Send { steer: true }
    );
    for plain in [KeyChoice::Steer, KeyChoice::Queue, KeyChoice::Interrupt] {
        assert_eq!(shift_return_does(plain), Does::NewLine);
    }
}

#[test]
fn the_status_bar_names_each_key_by_its_setting_while_a_reply_runs() {
    let keys = Keys::default();
    assert_eq!(
        send_hints(true, keys, true, true),
        [
            ("Return", "Steer"),
            ("\u{2318}Return", "Queue"),
            ("\u{2325}Return", "Interrupt"),
        ]
    );
    assert_eq!(
        send_hints(false, keys, true, false),
        [
            ("Enter", "Steer"),
            ("Ctrl+Enter", "Queue"),
            ("Alt+Enter", "Queues: this chat can\u{2019}t be interrupted"),
        ]
    );
    let new_line = Keys {
        plain: KeyChoice::NewLine,
        command: KeyChoice::Interrupt,
        option: KeyChoice::Steer,
    };
    assert_eq!(
        send_hints(true, new_line, true, true),
        [
            ("Return", "New line"),
            ("\u{21e7}Return", "Steer"),
            ("\u{2318}Return", "Interrupt"),
            ("\u{2325}Return", "Steer"),
        ]
    );
}

#[test]
fn while_nothing_runs_only_the_key_that_sends_unmodified_is_named() {
    for interruptible in [false, true] {
        assert_eq!(
            send_hints(true, Keys::default(), false, interruptible),
            [("Return", "Send")]
        );
    }
    let new_line = Keys {
        plain: KeyChoice::NewLine,
        ..Keys::default()
    };
    assert_eq!(
        send_hints(false, new_line, false, true),
        [("Shift+Enter", "Send"), ("Enter", "New line")]
    );
}

#[test]
fn the_key_that_sends_is_called_what_each_systems_keyboards_call_it() {
    for (listed, mac, other) in [
        ("Return", "Return", "Enter"),
        ("Enter", "Return", "Enter"),
        ("Shift+Return", "Shift+Return", "Shift+Enter"),
        ("Space Enter", "Space Return", "Space Enter"),
        ("Hold Enter", "Hold Return", "Hold Enter"),
        ("Tab", "Tab", "Tab"),
    ] {
        assert_eq!(key_name_on(listed, true), mac);
        assert_eq!(key_name_on(listed, false), other);
    }
}
