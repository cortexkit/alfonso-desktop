//! When the line of a missing key has its button, and what is read for it.

use super::*;

/// Nothing is read before the vault said the request was filed here, and
/// the button stands once the vault described the provider and its catalog
/// has a key entry for it, whichever answers first.
#[test]
fn the_button_stands_once_the_vault_said_all_it_takes() {
    let mut rig = Rig::waiting(&asks("overview-first-waiting"));
    assert_eq!(
        rig.lines(),
        ["OpenAI"],
        "named before the vault says a name"
    );
    assert_eq!(rig.buttons(), []);
    assert_eq!(ROUTE.with_borrow(|route| route.homes.len()), 1);
    assert!(ROUTE.with_borrow(|route| route.reads.is_empty()));

    rig.answer_home(&home("confirm"));
    assert_eq!(rig.buttons(), []);
    assert_eq!(
        rig.asked(),
        ["secret.home", "login.providers", "connect.describe"]
    );
    let mut rig = Rig::waiting(&asks("overview-first-waiting"));
    rig.answer_home(&home("confirm"));
    let body = ROUTE.with_borrow(|route| route.reads[1].request().2.clone());
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": "connect.describe", "params": {"providers": ["openai"]}}),
        "only the provider asked for"
    );
    rig.answer_catalog(&providers("automatic"));
    assert_eq!(rig.buttons(), [], "the vault didn't describe OpenAI yet");
    rig.answer_services(&described());
    rig.assert_ready();

    // An answer that says some key connects OpenAI already is about any key.
    let mut rig = Rig::waiting(&asks("overview-first-waiting"));
    rig.answer_home(&home("confirm"));
    let mut connected = described();
    connected["result"]["providers"]["openai"]["connected"] = true.into();
    rig.answer_services(&connected);
    assert_eq!(rig.lines(), [OPENAI], "the vault's name, once it gave it");
    assert_eq!(rig.buttons(), [], "the catalog didn't answer yet");
    rig.answer_catalog(&providers("automatic"));
    rig.assert_ready();
    assert_eq!(ROUTE.with_borrow(|route| route.lists_watched), 0);
}

/// The line follows the overview alone; the button goes without a word when
/// any of what it takes is missing.
#[test]
fn a_line_without_what_the_button_takes_stands_alone() {
    let reply = asks("overview-first-waiting");
    let capability: &[&str] = &["connect-ref-bound/v1"];
    // The vault's module catalog doesn't say it binds keys, wasn't read, or
    // was read on another connection: not even the vault's home is asked.
    for (read_on, provides) in [
        (Some(1), &["approval-key-rsa/v1"][..]),
        (None, capability),
        (Some(2), capability),
    ] {
        let mut rig = Rig::connected(&reply, read_on, provides);
        assert_eq!(rig.lines(), ["OpenAI"], "{read_on:?}");
        assert_eq!(rig.buttons(), []);
        assert_eq!(rig.asked(), [""; 0]);
    }

    // Nothing but the fingerprint this computer confirms with, equal to the
    // request's vault, proves that the request was filed here.
    let mut malformed = confirms("11");
    let zeros = "00000000000000000000000000000000";
    let named_only = {
        let mut reply = home("confirm");
        reply["result"]["home_member_id"] = "fed-computer:00000000000000000000000000000011".into();
        reply["result"]
            .as_object_mut()
            .unwrap()
            .remove("desktop_approval");
        reply
    };
    malformed["result"]["home"] = true.into();
    for (what, proof) in [
        (
            "another computer",
            confirms("00000000000000000000000000000012"),
        ),
        ("zeros", confirms(zeros)),
        ("malformed", malformed),
        ("the home's member id alone", named_only),
        ("approvals off", home("off")),
        ("development", home("development")),
        ("refused", home("refused.unplaceable")),
    ] {
        let mut rig = Rig::waiting(&reply);
        rig.answer_home(&proof);
        assert_eq!(rig.lines(), ["OpenAI"], "{what}");
        assert_eq!(rig.buttons(), [], "{what}");
        assert_eq!(rig.asked(), ["secret.home"], "{what}: nothing more is read");
    }
    let to_zeros = asking(|asked| asked["vault"] = format!("fed-computer:{zeros}").into());
    let mut rig = Rig::waiting(&to_zeros);
    rig.answer_home(&confirms(zeros));
    assert_eq!(rig.lines(), ["OpenAI"]);
    assert_eq!(rig.asked(), ["secret.home"], "zeros prove nothing");
    let mut rig = Rig::waiting(&reply);
    rig.answer_home_with(Err(lost()));
    assert_eq!(rig.asked(), ["secret.home"], "a failed read isn't repeated");
    assert_eq!(rig.buttons(), []);

    // The vault's own answers: unknown to it, a sign-in, or no key entry.
    let mut signs_in = described();
    signs_in["result"]["providers"]["openai"]["mode"] = "browser".into();
    let mut unknown = described();
    unknown["result"]["providers"]["openai"] = json!({"unknown": true});
    let entries = |change: fn(&mut Vec<Value>)| {
        let mut catalog = providers("automatic");
        change(catalog["result"]["providers"].as_array_mut().unwrap());
        catalog
    };
    let no_entry = entries(|rows| rows.retain(|row| row["id"] != "apikey:openai"));
    let no_id = entries(|rows| {
        for row in rows.iter_mut().filter(|row| row["id"] == "apikey:openai") {
            row["id"] = "".into();
        }
    });
    for (what, catalog, services) in [
        ("unknown", providers("automatic"), unknown),
        ("a sign-in", providers("automatic"), signs_in),
        ("no key entry", no_entry, described()),
        ("no id", no_id, described()),
    ] {
        let mut rig = Rig::waiting(&reply);
        rig.answer_home(&home("confirm"));
        rig.answer_catalog(&catalog);
        rig.answer_services(&services);
        assert_eq!(rig.lines().len(), 1, "{what}");
        assert_eq!(rig.buttons(), [], "{what}");
    }

    // A read of either that failed before it ever answered.
    for failed in [ReadKind::Providers, ReadKind::FlowServices(Vec::new())] {
        let mut rig = Rig::waiting(&reply);
        rig.answer_home(&home("confirm"));
        if failed == ReadKind::Providers {
            rig.answer_services(&described());
            rig.answer_read(|kind| *kind == ReadKind::Providers, Err(lost()));
        } else {
            rig.answer_catalog(&providers("automatic"));
            rig.answer_read(
                |kind| matches!(kind, ReadKind::FlowServices(_)),
                Err(lost()),
            );
        }
        assert_eq!(rig.lines().len(), 1);
        assert_eq!(rig.buttons(), [], "{failed:?}");
        rig.asked();
        assert_eq!(rig.asked(), [""; 0], "{failed:?} isn't repeated by itself");
    }
}

/// Each key asked for has a line and a button of its own, in the overview's
/// order, and a press opens the form for that one alone.
#[test]
fn two_keys_of_one_provider_stay_two_even_when_they_read_alike() {
    let named = asking_for(&[|_| {}, |asked| asked["name"] = "openai-second".into()]);
    let alike = asking_for(&[|_| {}, |_| {}]);
    let second = format!("{OPENAI} · openai-second");
    for (reply, names) in [
        (named, [OPENAI, second.as_str()]),
        (alike, [OPENAI, OPENAI]),
    ] {
        for at in [0, 1] {
            let mut rig = Rig::ready(&reply, "automatic");
            assert_eq!(rig.lines(), names);
            let buttons = names.map(|name| (format!("Add key for {name}"), true));
            assert_eq!(rig.buttons(), buttons);
            let button = rig.button(at);
            rig.click(button);
            let reference = format!("{:032}", at + 1);
            assert_eq!(rig.sent_one(), start(&reference, None));
            let other = buttons[1 - at].0.clone();
            assert_eq!(
                rig.buttons(),
                [(other, false)],
                "the other key's button waits for this form"
            );
        }
    }
}

/// What isn't a key to add has neither line nor button.
#[test]
fn what_the_overview_does_not_settle_has_neither_line_nor_button() {
    let recorded = asks("overview-first-waiting");
    let same_reference = asking_for(&[
        |_| {},
        |asked| {
            asked["connect_ref"] = REF.into();
        },
    ]);
    let disagreeing = asking_for(&[
        |_| {},
        |asked| {
            asked["install"]["flow_install_id"] = "00000000000000000000000000000102".into();
        },
    ]);
    let unreadable = asking_for(&[
        |_| {},
        |asked| {
            asked["expires_at_ms"] = "soon".into();
        },
    ]);
    let mut twice = recorded.clone();
    let row = twice["flows"][0].clone();
    twice["flows"] = json!([row.clone(), row]);
    for (what, reply) in [
        ("a reference twice", same_reference),
        ("items that disagree", disagreeing),
        ("an unreadable item", unreadable),
        ("a flow listed twice", twice),
    ] {
        // Taken after a button stood, it goes with its line.
        let mut rig = Rig::ready(&recorded, "automatic");
        rig.assert_ready();
        rig.now_reads(&reply);
        assert_eq!(rig.lines(), [""; 0], "{what}");
        assert_eq!(rig.buttons(), [], "{what}");
    }

    // The key's own time: its line and button go at that moment, though
    // nothing else wakes the window.
    let mut rig = Rig::ready(&recorded, "automatic");
    rig.assert_ready();
    rig.clock.set(DEADLINE);
    let wake = rig.rt.next_wake().expect("a wake is set").as_secs_f64();
    rig.rt.frame(wake);
    assert_eq!(rig.lines(), [""; 0]);
    assert_eq!(rig.buttons(), []);
}

/// Picking the flow again asks the vault who it is again, and so does a new
/// connection; nothing else does. While that read is out or fails, the last
/// answer stands; one that says something else takes the button away.
#[test]
fn the_vaults_home_is_asked_once_and_again_on_a_new_pick_or_connection() {
    let two = beside_another(&asks("overview-first-waiting"));
    let mut rig = Rig::ready(&two, "automatic");
    rig.assert_ready();
    let pick = |rig: &mut Rig, id: &str| {
        let list = rig
            .rt
            .state
            .view_of(FIRST)
            .root
            .panes()
            .into_iter()
            .find(|(_, kind)| *kind == Component::Flows)
            .unwrap()
            .0;
        rig.press(&format!("flow-{list}-{id}"));
    };
    rig.now_reads(&two);
    assert_eq!(rig.asked(), [""; 0], "an equal overview asks nothing");
    pick(&mut rig, "another-flow");
    rig.assert_ready();
    assert_eq!(rig.asked(), [""; 0], "the window asked already");
    pick(&mut rig, FLOW);
    assert_eq!(rig.asked(), ["secret.home"], "picked again");
    rig.assert_ready();

    pick(&mut rig, FLOW);
    rig.answer_home_with(Err(lost()));
    rig.assert_ready();
    rig.asked();
    pick(&mut rig, FLOW);
    rig.answer_home(&home("off"));
    assert_eq!(rig.lines(), [OPENAI]);
    assert_eq!(
        rig.buttons(),
        [],
        "the vault takes no request filed here now"
    );

    // Another connection: everything is read afresh, and only what the
    // vault says on it counts.
    let mut rig = Rig::ready(&two, "automatic");
    rig.rt.update(|s, _| {
        s.panes.sign_ins.route.stand_in = Some(stand_in(Some(2)));
    });
    settle(&mut rig.rt, 3);
    assert_eq!(rig.lines(), ["OpenAI"]);
    assert_eq!(rig.buttons(), []);
    assert_eq!(rig.asked(), [""; 0], "the module catalog isn't read on it");
    rig.rt.update(|s, _| {
        s.data
            .local_vault
            .observe(2, Some(&modules(&["connect-ref-bound/v1"])));
    });
    settle(&mut rig.rt, 3);
    rig.answer_home(&home("confirm"));
    rig.answer_catalog(&providers("automatic"));
    rig.answer_services(&described());
    assert_eq!(
        rig.asked(),
        ["secret.home", "login.providers", "connect.describe"]
    );
    rig.assert_ready();
}

/// A window a script drives asks the vault nothing for a button it could
/// not press.
#[test]
fn a_look_only_window_shows_the_line_and_asks_nothing() {
    let mut rig = Rig::waiting(&asks("overview-first-waiting"));
    rig.asked();
    let mut rig = {
        rig.rt.update(|s, _| {
            s.panes.sign_ins.flow_keys.homes.clear();
            s.windows.first_mut().gate.look_only();
        });
        rig
    };
    assert_eq!(rig.lines(), ["OpenAI"]);
    assert_eq!(rig.buttons(), []);
    assert_eq!(rig.asked(), [""; 0]);
}
