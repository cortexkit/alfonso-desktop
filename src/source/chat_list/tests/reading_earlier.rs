use super::*;

fn sparse_end(view: &str, session: &str) -> Value {
    let rows = (0..60).filter(|n| view == "full" || *n == 59).map(|n| {
        let place = format!("{:03}", n + 60);
        let mut row = entry(1, &place, session);
        row["simple"] = (n == 59).into();
        row
    });
    let mut opening = answer(1, Some("060"), &rows.collect::<Vec<_>>());
    opening["view"] = view.into();
    opening
}

fn read_reply(as_of: u64, from: Option<&str>, entries: &[Value]) -> Value {
    json!({"log": "here", "asOf": as_of, "view": "simple", "entries": entries,
           "stretches": [{"from": from, "before": "060"}]})
}

fn make_a_read() -> (Follow, Ask, AskId) {
    let mut follow = Follow::new(None, ROOM.chat);
    follow.handle(Event::Shows(PANE, sees(View::Simple)), 0);
    let watch = follow.handle(Event::Watch(true), 0).asks.remove(0).id;
    let ask = follow
        .handle(
            Event::Notice(watch, bytes(&sparse_end("simple", "newest"))),
            1,
        )
        .asks
        .remove(0);
    assert_eq!(
        ask.what,
        What::Read {
            view: View::Simple,
            of: Of::Before("060".into()),
            entries: 60
        }
    );
    let drawn = Sees {
        between: Some(("m119".into(), "m119".into())),
        ..sees(View::Simple)
    };
    assert!(follow.handle(Event::Shows(PANE, drawn), 2).asks.is_empty());
    (follow, ask, watch)
}

#[test]
fn a_short_simple_page_reads_on_immediately_if_the_beginning_moved() {
    for entries in [vec![], vec![entry(1, "040", "earlier")]] {
        let (mut follow, ask, _) = make_a_read();
        let out = follow.handle(
            Event::Answer(ask.id, Ok(bytes(&read_reply(1, Some("030"), &entries)))),
            10,
        );
        assert!(out.asks.iter().any(|ask| matches!(&ask.what,
            What::Read { view: View::Simple, of: Of::Before(before), .. } if before == "030")));
    }
}

#[test]
fn a_simple_page_with_no_progress_pauses_before_asking_again() {
    let (mut follow, ask, _) = make_a_read();
    let out = follow.handle(
        Event::Answer(ask.id, Ok(bytes(&read_reply(1, Some("060"), &[])))),
        10,
    );
    assert!(out.asks.is_empty());
    assert_eq!(out.wake_at, Some(1010));
    assert!(follow.handle(Event::Tick, 1009).asks.is_empty());
    let again = follow.handle(Event::Tick, 1010).asks;
    assert!(again.iter().any(|ask| matches!(&ask.what,
        What::Read { view: View::Simple, of: Of::Before(before), .. } if before == "060")));
}

/// Puts transport events in the same arrival queue the real tasks use, so two
/// responses can be delivered in one poll without depending on task scheduling.
fn transport(world: &mut World, task: (AskId, u64), event: Event) {
    let (id, task) = task;
    let lists = ShownBy::quiet(&mut world.data.chat_lists);
    lists.arrived.push(Arrived::Said {
        chat: key("a"),
        id,
        task,
        event,
        trouble: None,
        timing: None,
    });
}

fn task(world: &World, read: bool) -> (AskId, u64) {
    let lists = ShownBy::peek(&world.data.chat_lists);
    lists
        .tasks
        .iter()
        .find_map(|((key, id), task)| {
            (key.1 == "a" && task.read_over.is_some() == read).then_some((*id, task.number))
        })
        .unwrap()
}

#[test]
fn same_as_of_notice_and_read_answer_land_in_either_transport_order() {
    for together in [false, true] {
        for notice_first in [false, true] {
            let mut world = World::new();
            let notes = world.here.next_live_events(WATCH);
            let _waiting = world.here.pause_reply(READ);
            world.show(&[(PANE, key("a"), sees(View::Simple))]);
            notes.send(bytes(&sparse_end("simple", "newest"))).unwrap();
            world.until("the short end's read", |world| {
                asked(&world.here, READ).len() == 1
            });
            let watch = task(&world, false);
            let read = task(&world, true);
            let answer = Event::Answer(
                read.0,
                Ok(bytes(&read_reply(2, None, &[entry(2, "012", "older")]))),
            );
            let mut spoke = notice(1, &[]);
            spoke["view"] = "simple".into();
            let notice = Event::Notice(watch.0, bytes(&spoke));
            let answer = (read, answer);
            let notice = (watch, notice);
            let order = if notice_first {
                [notice, answer]
            } else {
                [answer, notice]
            };
            let [(first, first_event), (second, second_event)] = order;
            transport(&mut world, first, first_event);
            if !together {
                world.poll();
                assert!(!world.data.holds_entry(&key("a"), "m012"));
            }
            transport(&mut world, second, second_event);
            world.poll();
            assert!(world.data.holds_entry(&key("a"), "m012"));
        }
    }
}

#[test]
fn a_read_from_the_replaced_watch_does_not_fill_the_new_one() {
    let (mut follow, ask, watch) = make_a_read();
    follow.handle(
        Event::Answer(
            ask.id,
            Ok(bytes(&read_reply(2, None, &[entry(2, "012", "older")]))),
        ),
        2,
    );
    follow.handle(Event::Ended(watch, Ok(())), 3);
    let mut out = follow.handle(Event::Tick, 2000);
    let new = out.asks.remove(0).id;
    assert_ne!(new, watch);
    let mut opened = sparse_end("simple", "newest");
    opened["after"] = 1.into();
    opened["asOf"] = 2.into();
    out = follow.handle(Event::Notice(new, bytes(&opened)), 2001);
    assert!(follow.held().entry("m012").is_none());
    assert!(out.asks.iter().any(
        |it| matches!(&it.what, What::Read { of: Of::Before(before), .. } if before == "060")
    ));
}

fn tell_end(
    world: &mut World,
    screens: &[(Screen, Key, Sees)],
    session: &str,
) -> UnboundedSender<Vec<u8>> {
    let notes = world.here.next_live_events(WATCH);
    world.show(screens);
    notes.send(bytes(&sparse_end("full", session))).unwrap();
    world.until("the full-view rows", |world| {
        world.said(session).len() == 60
    });
    notes
}

fn read_ahead(world: &mut World, panes: &[AheadPane]) {
    world.ahead = true;
    world.live.show_chat_lists(
        &mut world.data,
        &world.screens,
        &world.quick,
        Some(AheadScreens {
            screen: Screen(1_000),
            panes,
        }),
    );
}

#[test]
fn ahead_favors_the_focused_pane_one_read_at_a_time_after_a_minute() {
    let mut world = World::new();
    ShownBy::quiet(&mut world.data.chat_lists).clock.pause();
    world.pass(58);
    let one = shown(PANE, "a");
    let two = shown(Screen(2), "b");
    let _a = tell_end(&mut world, std::slice::from_ref(&one), "a");
    let _b = tell_end(&mut world, &[one, two], "b");
    world.here.reply(
        READ,
        bytes(&read_reply(1, None, &[entry(1, "012", "older")])),
    );
    let paused = world.here.pause_reply(READ);
    let panes = [
        AheadPane {
            chat: key("a"),
            focused: true,
        },
        AheadPane {
            chat: key("b"),
            focused: false,
        },
    ];
    world.pass(1);
    read_ahead(&mut world, &panes);
    assert!(asked(&world.here, READ).is_empty());
    world.pass(1);
    read_ahead(&mut world, &panes);
    world.until("one speculative read", |world| {
        asked(&world.here, READ).len() == 1
    });
    let since = Instant::now();
    for _ in 0..10_000 {
        let sight = std::hint::black_box(Some(AheadScreens {
            screen: Screen(1_000),
            panes: &panes,
        }));
        world.live.read_chat_ahead(&mut world.data, sight);
    }
    eprintln!(
        "unchanged polls with one read ahead under way: {} ns/poll (10,000 calls)",
        since.elapsed().as_nanos() / 10_000
    );
    assert_eq!(sessions_asked(&world.here, READ), ["a"]);
    paused.send(()).unwrap();
    world.until("the speculative answer", |world| {
        world.data.holds_entry(&key("a"), "m012")
    });
    // Both levels can now share the chat's existing watch and held list.
    world
        .screens
        .push((Screen(3), key("a"), sees(View::Simple)));
    read_ahead(&mut world, &panes);
    world.until("the second speculative read", |world| {
        asked(&world.here, READ).len() == 2
    });
    assert_eq!(sessions_asked(&world.here, READ), ["a", "b"]);
    assert_eq!(sessions_asked(&world.here, WATCH), ["a", "b"]);
}

#[test]
fn ahead_departure_does_not_change_held_or_watched_chats() {
    let play = |ahead| {
        let mut world = World::new();
        world.pass(61);
        let a = shown(PANE, "a");
        let b = shown(Screen(2), "b");
        let _a = tell_end(&mut world, std::slice::from_ref(&a), "a");
        let _b = tell_end(&mut world, &[a, b], "b");
        let _waiting = world.here.pause_reply(READ);
        if ahead {
            read_ahead(
                &mut world,
                &[AheadPane {
                    chat: key("a"),
                    focused: true,
                }],
            );
            world.until("the speculative read", |world| {
                asked(&world.here, READ).len() == 1
            });
        }
        world.show(&[]);
        let names = (0..ROOM.held)
            .map(|i| format!("chat-{i}"))
            .collect::<Vec<_>>();
        let of_interest = names
            .iter()
            .map(String::as_str)
            .chain(["a", "b"])
            .collect::<Vec<_>>();
        let mut snapshots = Vec::new();
        for name in &names {
            world.show(&[shown(PANE, name)]);
            let lists = ShownBy::peek(&world.data.chat_lists);
            let held = of_interest
                .iter()
                .filter(|name| lists.chats.of(&key(name)).is_some())
                .map(|name| name.to_string())
                .collect::<Vec<_>>();
            let mut watched = lists
                .tasks
                .iter()
                .filter(|(_, task)| task.read_over.is_none())
                .map(|((key, _), _)| key.1.clone())
                .collect::<Vec<_>>();
            watched.sort();
            snapshots.push((held, watched));
        }
        snapshots
    };
    assert_eq!(play(true), play(false));
}

#[test]
fn ahead_does_not_read_paired_chats_over_idle_links_or_the_relay() {
    let mut world = World::new();
    world.pass(61);
    let workshop = chat_views();
    world.fonso("planner");
    world.moves("planner", Some(&workshop));
    let notes = workshop.next_live_events(WATCH);
    world.show(&[shown(PANE, "ses_planner")]);
    notes.send(bytes(&sparse_end("full", "newest"))).unwrap();
    world.until("the paired chat's newest rows", |world| {
        world.said("ses_planner").len() == 60
    });
    let panes = [AheadPane {
        chat: key("ses_planner"),
        focused: true,
    }];
    for (tunnel, carrier) in [
        ("idle", "direct"),
        ("established", "relay"),
        ("established", "direct"),
    ] {
        let (inventory, errors) = alfonso_core::wire::computers::inventory(&bytes(&json!({"devices":[{
            "fingerprint": WORKSHOP, "device_class":"computer", "tunnel":tunnel, "carrier":carrier,
        }]}))).unwrap();
        assert!(errors.is_empty());
        world.data.computers.inventory = Some(inventory);
        read_ahead(&mut world, &panes);
        if carrier == "direct" && tunnel == "established" {
            world.until("the direct link's speculative read", |_| {
                asked(&workshop, READ).len() == 1
            });
        } else {
            assert!(ShownBy::peek(&world.data.chat_lists).ahead.active.is_none());
            assert!(asked(&workshop, READ).is_empty());
        }
    }
}

#[test]
fn ahead_failure_is_not_a_visible_refusal_or_retried_on_the_same_visit() {
    let mut world = World::new();
    world.pass(61);
    let one = shown(PANE, "a");
    let _a = tell_end(&mut world, std::slice::from_ref(&one), "a");
    let _waiting = world.here.pause_reply(READ);
    let panes = [AheadPane {
        chat: key("a"),
        focused: true,
    }];
    read_ahead(&mut world, &panes);
    world.until("the first speculative read", |world| {
        asked(&world.here, READ).len() == 1
    });
    let read = task(&world, true);
    transport(
        &mut world,
        read,
        Event::Answer(
            read.0,
            Err(Failure::Refused {
                code: "permission_denied".into(),
                message: "not allowed".into(),
                detail: None,
            }),
        ),
    );
    world.poll();
    let chat = key("a");
    let follow = world.data.held_chat_list(&chat).unwrap();
    assert!(follow.refused().is_none() && follow.trouble().is_none());
    read_ahead(&mut world, &panes);
    assert!(ShownBy::peek(&world.data.chat_lists).ahead.active.is_none());
    world.show(&[]);
    world.show(&[one]);
    read_ahead(&mut world, &panes);
    assert!(ShownBy::peek(&world.data.chat_lists).ahead.active.is_none());
    assert_eq!(asked(&world.here, READ).len(), 1);
}
