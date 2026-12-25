use super::{
    Action, Action::*, Arrival, COPY, Chord, Key as K, Kind, Kind as T, Scroll as S, Status, Step,
    Stop, Typing, command, hints, replacement, step, typing_hints,
};

const ENTER: K = K::Enter {
    repeat: false,
    stop_offered: true,
};

fn stop(id: u8, kind: Kind<u8>) -> Stop<u8> {
    Stop { id, kind }
}

fn check(stops: &[Stop<u8>], ring: Option<u8>, key: K, next: Option<u8>, action: Action) {
    assert_eq!(
        step(stops, ring.as_ref(), |_| true, key),
        Step { ring: next, action },
        "{key:?} on {ring:?}"
    );
}

#[test]
fn arrows_walk_reading_order_and_leave_at_the_newest_stop() {
    let stops = [stop(7, T::Message), stop(2, T::Ask), stop(1, T::Working)];
    check(&[], Option::None, K::Up, Option::None, None);
    check(&stops, Option::None, K::Down, Option::None, None);
    check(&stops, Option::None, K::Up, Some(1), Reveal);
    check(&stops, Some(1), K::Up, Some(2), Reveal);
    check(&stops, Some(2), K::Up, Some(7), Reveal);
    check(&stops, Some(7), K::Up, Some(7), None);
    check(&stops, Some(7), K::Down, Some(2), Reveal);
    check(&stops, Some(2), K::Down, Some(1), Reveal);
    check(&stops, Some(1), K::Down, Option::None, None);
}

#[test]
fn left_and_right_only_act_on_stretch_lines_or_go_to_the_parent() {
    let stops = [
        stop(1, T::Stretch { open: false }),
        stop(2, T::Stretch { open: true }),
        stop(3, T::Call { parent: Some(2) }),
        stop(
            4,
            T::Thinking {
                parent: Some(2),
                whole: true,
            },
        ),
        stop(
            5,
            T::Call {
                parent: Option::None,
            },
        ),
    ];
    for key in [K::Left, K::Right] {
        check(&stops, Option::None, key, Option::None, None);
        check(&stops, Some(5), key, Some(5), None);
    }
    check(&stops, Some(1), K::Right, Some(1), Press);
    check(&stops, Some(1), K::Left, Some(1), None);
    check(&stops, Some(2), K::Left, Some(2), Press);
    check(&stops, Some(2), K::Right, Some(2), None);
    check(&stops, Some(3), K::Left, Some(2), Reveal);
    check(&stops, Some(4), K::Left, Some(2), Reveal);
    check(&stops, Some(3), K::Right, Some(3), None);
}

#[test]
fn enter_writes_on_a_message_or_at_rest_and_presses_other_stops() {
    let message = [stop(1, T::Message)];
    check(&message, Option::None, ENTER, Option::None, Write);
    check(&message, Some(1), ENTER, Some(1), Write);
    for (kind, hint) in pressable() {
        assert_eq!(hints(Some(&kind), true, true)[0], ("Enter", hint));
        check(&[stop(1, kind)], Some(1), ENTER, Some(1), Press);
    }
}

#[test]
fn only_a_fresh_enter_starts_a_stop_hold() {
    let stops = [stop(1, T::Working)];
    check(&stops, Some(1), ENTER, Some(1), StartStopHold);
    check(
        &stops,
        Some(1),
        K::Enter {
            repeat: true,
            stop_offered: true,
        },
        Some(1),
        None,
    );
    for repeat in [false, true] {
        check(
            &stops,
            Some(1),
            K::Enter {
                repeat,
                stop_offered: false,
            },
            Some(1),
            None,
        );
    }
    assert_eq!(
        hints(Some(&stops[0].kind), false, true)[0],
        ("Hold Enter", "Stop")
    );
    assert_eq!(hints(Some(&stops[0].kind), false, false)[0], ("↑↓", "Move"));
}

#[test]
fn quote_uses_the_ringed_message_but_a_copy_of_selection_takes_precedence() {
    let stops = [stop(1, T::Message), stop(2, T::Ask)];
    check(&stops, Option::None, K::Quote, Option::None, QuoteSelection);
    check(&stops, Some(2), K::Quote, Some(2), QuoteSelection);
    check(&stops, Some(1), K::Quote, Some(1), QuoteMessage);
    for ring in [Option::None, Some(2)] {
        check(
            &stops,
            ring,
            K::Copy { selected: false },
            ring,
            CopySelection,
        );
    }
    check(
        &stops,
        Some(1),
        K::Copy { selected: true },
        Some(1),
        CopySelection,
    );
    check(
        &stops,
        Some(1),
        K::Copy { selected: false },
        Some(1),
        CopyMessage,
    );
}

#[test]
fn escape_and_end_clear_the_ring_and_other_global_keys_keep_it() {
    let stops = [stop(1, T::Working)];
    for ring in [Option::None, Some(1)] {
        check(&stops, ring, K::Escape, Option::None, None);
        check(
            &stops,
            ring,
            K::Scroll(S::End),
            Option::None,
            Scroll(S::End),
        );
        for level in crate::chat_levels::Level::ALL {
            check(&stops, ring, K::Level(level), ring, Level(level));
        }
        for scroll in [S::PageUp, S::PageDown, S::Home] {
            check(&stops, ring, K::Scroll(scroll), ring, Scroll(scroll));
        }
        for (key, action) in [
            (K::Settings, Settings),
            (K::SendNow, SendNow),
            (K::Model, Model),
        ] {
            check(&stops, ring, key, ring, action);
        }
    }
}

#[test]
fn offscreen_arrows_reanchor_in_reading_direction_not_relative_to_the_old_stop() {
    let stops = [stop(1, T::Message), stop(2, T::Ask), stop(3, T::Working)];
    for ring in [1, 3] {
        for (key, next) in [
            (K::Down, if ring == 1 { 2 } else { 1 }),
            (K::Up, if ring == 1 { 3 } else { 2 }),
        ] {
            assert_eq!(
                step(&stops, Some(&ring), |id| *id != ring, key),
                Step {
                    ring: Some(next),
                    action: Reveal
                }
            );
            assert_eq!(
                step(&stops, Some(&ring), |_| false, key),
                Step {
                    ring: Some(ring),
                    action: None
                }
            );
        }
    }
}

#[test]
fn offscreen_activation_reveals_but_does_not_act_until_the_next_press() {
    for (key, kind, action) in [
        (K::Left, T::Stretch { open: true }, Press),
        (K::Right, T::Stretch { open: false }, Press),
        (
            ENTER,
            T::Call {
                parent: Option::None,
            },
            Press,
        ),
        (ENTER, T::Working, StartStopHold),
        (K::Quote, T::Message, QuoteMessage),
        (K::Copy { selected: false }, T::Message, CopyMessage),
    ] {
        let stops = [stop(1, kind)];
        assert_eq!(
            step(&stops, Some(&1), |_| false, key),
            Step {
                ring: Some(1),
                action: Reveal
            },
            "{key:?} must not act on {:?} offscreen",
            stops[0].kind
        );
        check(&stops, Some(1), key, Some(1), action);
    }
}

#[test]
fn a_shut_stretch_takes_the_ring_and_a_vanished_stop_uses_the_old_order() {
    let a = stop(1, T::Message);
    let b = stop(8, T::Stretch { open: true });
    let c = stop(4, T::Call { parent: Some(8) });
    let d = stop(
        2,
        T::Thinking {
            parent: Some(8),
            whole: false,
        },
    );
    let e = stop(7, T::Ask);
    let before = [a.clone(), b.clone(), c.clone(), d, e.clone()];
    let shut = [a.clone(), stop(8, T::Stretch { open: false }), e.clone()];
    assert_eq!(replacement(&before, &shut, &4), Some(&8));
    assert_eq!(replacement(&before, &shut, &2), Some(&8));
    assert_eq!(
        replacement(&before, &[a.clone(), b, c.clone(), e.clone()], &2),
        Some(&4)
    );
    let other_level = [a.clone(), c, e.clone()];
    assert_eq!(replacement(&before, &other_level, &4), Some(&4));
    assert_eq!(replacement(&before, &[a, e.clone()], &2), Some(&1));
    assert_eq!(replacement(&before, &[e], &1), Option::None);
}

#[test]
fn an_arrival_keeps_the_ring_by_identity_not_distance_from_the_end() {
    let before = [stop(1, T::Message), stop(2, T::Working)];
    let after = [
        before[0].clone(),
        stop(3, T::Arrival(Arrival::Notice)),
        before[1].clone(),
    ];
    assert_eq!(replacement(&before, &after, &2), Some(&2));
    let before = [stop(1, T::Message)];
    let after = [before[0].clone(), stop(2, T::Arrival(Arrival::Worker))];
    assert_eq!(replacement(&before, &after, &1), Some(&1));
}

#[test]
fn pane_keys_show_the_action_first_and_leave_out_an_unavailable_model() {
    assert_eq!(
        hints::<u8>(Option::None, true, true),
        [
            ("Enter", "Write"),
            ("↑↓", "Move"),
            ("1–4", "Detail"),
            ("m", "Model"),
            ("d", "Chat settings"),
            ("q", "Quote"),
            ("s", "Send now"),
        ]
    );
    let back = hints(Some(&T::Call { parent: Some(2) }), true, true);
    assert_eq!(
        &back[..4],
        &[
            ("Enter", "Open the call"),
            ("←", "Back to the stretch"),
            ("↑↓", "Move"),
            ("Esc", "Let go")
        ]
    );
    assert_eq!(
        hints::<u8>(Some(&T::Stretch { open: true }), true, true)[1],
        ("←", "Shut the stretch")
    );
    let message = hints::<u8>(Some(&T::Message), false, true);
    assert_eq!(
        &message[..4],
        &[
            ("Enter", "Write"),
            ("q", "Quote it"),
            (COPY, "Copy it"),
            ("↑↓", "Move")
        ]
    );
    assert!(!message.iter().any(|(key, _)| *key == "m"));
}

#[test]
fn pane_keys_name_each_key_once_and_the_ring_gets_first_say() {
    let kinds = [Option::None, Some(T::Message), Some(T::Working)]
        .into_iter()
        .chain(pressable().map(|(kind, _)| Some(kind)));
    for kind in kinds {
        for (model, stop) in [(false, false), (true, false), (false, true), (true, true)] {
            let hints = hints(kind.as_ref(), model, stop);
            for (i, (key, _)) in hints.iter().enumerate() {
                assert!(
                    hints[..i].iter().all(|(shown, _)| shown != key),
                    "{kind:?} lists {key} twice"
                );
            }
            let q = hints.iter().find(|(key, _)| *key == "q").unwrap().1;
            assert_eq!(
                q,
                if kind == Some(T::Message) {
                    "Quote it"
                } else {
                    "Quote"
                }
            );
        }
    }
}

fn pressable() -> [(Kind<u8>, &'static str); 25] {
    [
        (T::Stretch { open: false }, "Open the stretch"),
        (T::Stretch { open: true }, "Shut the stretch"),
        (
            T::Call {
                parent: Option::None,
            },
            "Open the call",
        ),
        (
            T::Thinking {
                parent: Option::None,
                whole: false,
            },
            "Show it whole",
        ),
        (
            T::Thinking {
                parent: Option::None,
                whole: true,
            },
            "Fold the thinking",
        ),
        (T::Arrival(Arrival::Conversation), "Open the conversation"),
        (T::Arrival(Arrival::RoomPost), "Read the room post"),
        (T::Arrival(Arrival::Worker), "Open the worker’s window"),
        (T::Arrival(Arrival::Command), "Read the command report"),
        (T::Arrival(Arrival::Ask), "Open the ask"),
        (T::Arrival(Arrival::Approval), "Open the approval"),
        (T::Arrival(Arrival::Notice), "Read the notice"),
        (T::Ask, "Open the ask"),
        (T::AskReply, "Open the reply"),
        (T::Changes, "Open the changes"),
        (T::File, "Open the file"),
        (T::Picture, "Open the picture"),
        (T::Link, "Open the link"),
        (T::Report { whole: false }, "Show what it said"),
        (T::Report { whole: true }, "Hide what it said"),
        (T::Status(Status::TryAgain), "Send again"),
        (T::Status(Status::SendNow), "Send now"),
        (T::Status(Status::Edit), "Edit"),
        (T::Status(Status::Delete), "Delete"),
        (T::Status(Status::Discard), "Discard"),
    ]
}

#[test]
fn shortcut_chords_name_the_chats_commands_and_leave_the_systems_keys_alone() {
    let plain = |chord| command(chord, false, Option::None);
    let shifted = |chord| command(chord, true, Option::None);
    assert_eq!(shifted(Chord::Return), Some(K::SendNow));
    assert_eq!(shifted(Chord::Char('m')), Some(K::Model));
    assert_eq!(plain(Chord::Char('d')), Some(K::Settings));
    assert_eq!(plain(Chord::Char('\'')), Some(K::Quote));
    // ⌘Return sends after the turn, ⌘M minimizes, ⌘Q quits and ⌘S is
    // pressed out of habit to save: none of them is a chat command.
    for chord in [
        Chord::Return,
        Chord::Char('m'),
        Chord::Char('q'),
        Chord::Char('s'),
    ] {
        assert_eq!(plain(chord), Option::None, "{chord:?}");
    }
    // ⇧⌘D and ⇧⌘Q (log out on macOS) are not commands either.
    for chord in [Chord::Char('d'), Chord::Char('q')] {
        assert_eq!(shifted(chord), Option::None, "{chord:?}");
    }
    // The chat's letter keys and digits stay the chat's own.
    for letter in ['1', '4', 'e', 'o'] {
        assert_eq!(plain(Chord::Char(letter)), Option::None);
    }
}

#[test]
fn quote_follows_the_key_that_carries_the_apostrophe_on_the_layout() {
    // Where ' takes Shift, as on a German layout's # key, the chord
    // carries Shift and the ' it typed.
    assert_eq!(command(Chord::Char('\''), true, Some('#')), Some(K::Quote));
    // Where the system names another character under the shortcut key,
    // the layout's own ' key still quotes.
    assert_eq!(command(Chord::Char('ä'), false, Some('\'')), Some(K::Quote));
    // Shift with the ' key types " on a US layout: that is not Quote.
    assert_eq!(command(Chord::Char('"'), true, Some('\'')), Option::None);
    assert_eq!(command(Chord::Char('ä'), false, Some('ä')), Option::None);
}

fn typing_words(typing: Typing, mac: bool) -> Vec<&'static str> {
    typing_hints(mac, typing)
        .into_iter()
        .map(|(_, words)| words)
        .collect()
}

/// The sending keys come first, each named by its Input setting while a
/// reply runs, as `input::send_hints` decides; the chat's own commands
/// follow in their order.
#[test]
fn typing_keys_follow_the_order_and_name_send_now_quote_and_model_only_when_they_act() {
    let all = Typing {
        draft_only: false,
        send_now: true,
        quote: true,
        model: true,
        running: true,
        interruptible: true,
        keys: crate::input::Keys::default(),
    };
    assert_eq!(
        typing_hints(true, all),
        [
            ("Return", "Steer"),
            ("⌘Return", "Queue"),
            ("⌥Return", "Interrupt"),
            ("⌘⇧Return", "Send now"),
            ("⌘'", "Quote"),
            ("⌘⇧M", "Model"),
            ("⌘D", "Chat settings"),
            ("/", "Commands"),
            ("@", "Name a Fonso"),
            ("Esc", "Leave the box"),
        ]
    );
    // Off macOS the sending keys are written as the Input settings write
    // them; the chat's other chords keep their own words.
    assert_eq!(
        typing_hints(false, all)
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>(),
        [
            "Enter",
            "Ctrl+Enter",
            "Alt+Enter",
            "Ctrl+Shift+Return",
            "Ctrl+'",
            "Ctrl+Shift+M",
            "Ctrl+D",
            "/",
            "@",
            "Esc",
        ]
    );
    // While nothing runs every key sends, and only Return is named.
    let always = [
        "Send",
        "Chat settings",
        "Commands",
        "Name a Fonso",
        "Leave the box",
    ];
    for mac in [true, false] {
        assert_eq!(typing_words(Typing::default(), mac), always);
        assert_eq!(
            typing_words(
                Typing {
                    draft_only: true,
                    ..all
                },
                mac
            ),
            [
                "Quote",
                "Model",
                "Chat settings",
                "Commands",
                "Name a Fonso",
                "Leave the box"
            ]
        );
        let only = |typing, words: &str| {
            let named = typing_words(typing, mac);
            assert!(named.contains(&words), "{words} missing from {named:?}");
            assert_eq!(named.len(), always.len() + 1, "{named:?}");
        };
        only(
            Typing {
                send_now: true,
                ..Typing::default()
            },
            "Send now",
        );
        only(
            Typing {
                quote: true,
                ..Typing::default()
            },
            "Quote",
        );
        only(
            Typing {
                model: true,
                ..Typing::default()
            },
            "Model",
        );
    }
}
