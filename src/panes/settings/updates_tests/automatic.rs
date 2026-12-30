use super::*;
use crate::source::catalog_reads::{stand_in_offers, stand_in_switch};
use alfonso_core::panes::catalog::update::{
    automatic as rules,
    service::{DiscoveryStamp, Freshness, Projection},
};
use alfonso_core::wire::projects::automatic::Setting;
use alfonso_core::wire::{Op, projects::update_check};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn snapshot(name: &str) -> update_check::Snapshot {
    let rows: Vec<Value> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/catalog-auto-updates-v1/inventory.json"
    )))
    .unwrap();
    let row = rows.iter().find(|row| row["case"] == name).unwrap();
    update_check::installed_reply(row["reply_bytes"].as_str().unwrap().as_bytes()).unwrap()
}

fn reading(name: &str, number: u64) -> Projection {
    Projection::from_read(
        snapshot(name),
        DiscoveryStamp {
            generation: 1,
            target: "local:1".into(),
            accepted_read: number,
        },
        Freshness::Current,
    )
}

/// The switch the recorded inventory `name` carries.
fn switch_in(name: &str) -> Option<Setting> {
    snapshot(name).automatic
}

/// The key the switch in `pane` is drawn under for the token at `serial`.
fn switch_key(pane: u64, serial: u64) -> String {
    format!("automatic-{pane}-{serial}")
}

/// The key of the switch itself in `pane`, whatever it is drawn for.
fn own_key(pane: u64) -> String {
    format!("automatic-{pane}")
}

fn facts(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Default::default(),
        computer: Section::Known(Computer::default()),
        catalog: Section::Known(vec![PackageUpdate {
            name: "Meeting Notes".into(),
            package: "@cortexkit/plugin-auto".into(),
            from: "1.0.0".into(),
            to: "1.1.0".into(),
        }]),
    }
}

/// The switch's place on the card, and that it follows the switch's own
/// reads: offers that are read again leave the rows' reasons and the switch
/// as they were, and only a read without a readable switch makes it
/// unavailable.
#[test]
fn automatic_offer_and_switch_fit_together_and_an_offer_read_again_keeps_its_reason() {
    for (width, height) in SIZES {
        let (mut rt, _) = on_updates((width, height), facts);
        rt.update(|s, _| {
            stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
            stand_in_switch(s, switch_in("terminal-automatic"));
        });
        settle(&mut rt, 3);
        let pane = pane_id(&rt.state);
        let switch = rect_of(&rt, &switch_key(pane, 0)).unwrap();
        let title = text_rect(&rt, rules::TITLE, [0., 0., width, height]);
        assert!(switch[0] >= title[0] + title[2] - 0.5 && switch[0] + switch[2] <= width);
        let mut bottom = switch[1] + switch[3];
        for line in [rules::SCOPE, rules::ACCESS, rules::explanation(false)] {
            let [x, y, w, h] = text_rect(&rt, line, [0., 0., width, height]);
            assert!(
                y >= bottom - 0.5 && x + w <= width && y + h <= height,
                "{line} at {width}: {x},{y},{w},{h}, previous bottom {bottom}"
            );
            bottom = y + h;
        }
        let card = rect_of(&rt, &piece_key(pane, Part::Catalog, 0)).unwrap();
        assert!(card[1] >= bottom + 12.);
        let reason = |rt: &Runtime<App>| {
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|t| t.ends_with("Eligible for automatic updates"))
            })
        };
        assert!(reason(&rt));
        rt.update(|s, _| stand_in_offers(s, |slot| slot.as_mut().unwrap().invalidate()));
        settle(&mut rt, 3);
        assert!(reason(&rt));
        assert!(rect_of(&rt, &switch_key(pane, 0)).is_some());
        rt.update(|s, _| stand_in_switch(s, None));
        settle(&mut rt, 3);
        assert!(has(&rt, rules::UNAVAILABLE));
        assert!(rect_of(&rt, &switch_key(pane, 0)).is_none());
    }
}

#[test]
fn the_automatic_update_warning_is_readable_on_its_card() {
    use crate::palette::{Palette, Theme};

    for theme in [Theme::DEFAULT_LIGHT, Theme::WARM_LIGHT] {
        let (mut rt, _) = on_updates((980., 640.), facts);
        rt.update(move |s, _| {
            *s.palette = Palette::of(&theme);
            let mut offers = reading("terminal-automatic", 1);
            offers.invalidate();
            stand_in_offers(s, |slot| *slot = Some(offers));
        });
        settle(&mut rt, 3);
        let ink = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(rules::UNAVAILABLE))
            .and_then(|e| e.text_color)
            .expect("the unavailable setting explains how to check again")
            .luminance();
        let ground = rt.state.palette.raised.luminance();
        let ratio = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
        assert!(
            ratio >= 4.5,
            "automatic update warning contrast is {ratio:.2}:1"
        );
    }
}

/// A change that may not have been saved is never sent again on its own,
/// and the next press waits for a read sent after the answer. That press
/// is a new request, under a new key.
#[test]
fn a_lost_answer_never_changes_the_setting_and_needs_a_fresh_read_and_press() {
    let (mut rt, _) = on_updates((1280., 800.), facts);
    let pane = pane_id(&rt.state);
    let log = Arc::new(Mutex::new(Vec::new()));
    let sent = log.clone();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.data.cloud_catalog.calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::CatalogAutoUpdatesSet);
            sent.lock().unwrap().push(request.params().clone());
            Ok(br#"{"result":{}}"#.to_vec())
        }));
        stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
        stand_in_switch(s, switch_in("terminal-automatic"));
    });
    let switch = switch_key(pane, 0);
    enter(&mut rt, &own_key(pane));
    wait_for(&mut rt, |rt| {
        has(
            rt,
            "Couldn’t tell if the change was saved. Refresh Updates to check.",
        )
    });
    assert_eq!(log.lock().unwrap().len(), 1);
    // The value shown may predate the change until a read sent after the
    // answer comes back: nothing stands in the switch's place, and nothing
    // there can be pressed.
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &switch).is_none());
    assert!(!has(&rt, "Saving…"));
    assert!(!has(&rt, "Unavailable"));
    assert_eq!(log.lock().unwrap().len(), 1);
    rt.update(|s, _| stand_in_switch(s, switch_in("terminal-automatic")));
    settle(&mut rt, 3);
    assert_eq!(log.lock().unwrap().len(), 1);
    // An identical read leaves the switch's token, and so its control, as
    // they were; the answer's words stay under it.
    assert!(has(
        &rt,
        "Couldn’t tell if the change was saved. Refresh Updates to check."
    ));
    enter(&mut rt, &own_key(pane));
    wait_for(&mut rt, |_| log.lock().unwrap().len() == 2);
    let writes = log.lock().unwrap();
    let key = |write: &Value| write["request_key"].as_str().unwrap().to_owned();
    assert_ne!(key(&writes[0]), key(&writes[1]));
    for write in writes.iter() {
        assert_eq!(
            write,
            &json!({"on":true,"expect_log_position":0,"request_key":key(write)})
        );
    }
}

#[test]
fn automatic_updates_setup_offer_clears_the_refusal_without_flipping_the_switch() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    use subc_client_rs::CallError;
    for reason in ["setup_required", "timeout"] {
        let (mut rt, _) = on_updates((1280., 800.), facts);
        let pane = pane_id(&rt.state);
        let log = Arc::new(Mutex::new(Vec::new()));
        let sent = log.clone();
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
            setup::service_setup_required(s);
            s.data.cloud_catalog.calls = Some(Arc::new(move |request| {
                assert_eq!(request.op(), Op::CatalogAutoUpdatesSet);
                sent.lock().unwrap().push(request.params().clone());
                Err(CallError::Module(serde_json::from_value(json!({
                    "code": "operator_presence_unavailable", "message": "Verification unavailable",
                    "detail": {"reason": reason}
                })).unwrap()))
            }));
            stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
            stand_in_switch(s, switch_in("terminal-automatic"));
        });
        enter(&mut rt, &own_key(pane));
        let offer = format!("automatic-{pane}-setup-operator-prompt");
        if reason == "timeout" {
            wait_for(&mut rt, |rt| has(rt, "Verifying it’s you took too long."));
            assert!(rect_of(&rt, &offer).is_none());
        } else {
            wait_for(&mut rt, |rt| rect_of(rt, &offer).is_some());
            rt.update(|s, _| stand_in_switch(s, switch_in("terminal-automatic")));
            let before = crate::source::catalog_reads::automatic::drawn(&rt.state)
                .unwrap()
                .0;
            setup::visit_sheet(&mut rt, &offer);
            rt.update(|s, _| setup::service_ready(s));
            wait_for(&mut rt, |rt| {
                rect_of(rt, &offer).is_none() && rect_of(rt, &own_key(pane)).is_some()
            });
            assert_eq!(
                crate::source::catalog_reads::automatic::drawn(&rt.state)
                    .unwrap()
                    .0,
                before
            );
        }
        assert_eq!(log.lock().unwrap().len(), 1);
    }
}

/// A recorded change shows the busy state until the read sent after the
/// answer comes back, and then the switch at the value that read gives.
#[test]
fn a_recorded_change_shows_saving_until_its_read_shows_the_new_value() {
    let (mut rt, _) = on_updates((1280., 800.), facts);
    let pane = pane_id(&rt.state);
    let after = json!({
        "on": true, "log_position": 1, "changed_at_ms": 100, "changed_on": "a0".repeat(16),
    });
    let reply = serde_json::to_vec(&json!({ "result": after })).unwrap();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.data.cloud_catalog.calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::CatalogAutoUpdatesSet);
            Ok(reply.clone())
        }));
        stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
        stand_in_switch(s, switch_in("terminal-automatic"));
    });
    enter(&mut rt, &own_key(pane));
    wait_for(&mut rt, |rt| {
        has(rt, "Saving…") && has(rt, "Waiting for you to verify it\u{2019}s you.")
    });
    // The answer has come back, yet the busy state stays until the read.
    settle(&mut rt, 3);
    assert!(!crate::source::catalog_reads::automatic::change_out(
        &rt.state
    ));
    assert!(has(&rt, "Saving…") && has(&rt, "Waiting for you to verify it\u{2019}s you."));
    assert!(!has(&rt, "Unavailable"));
    assert!(rect_of(&rt, &switch_key(pane, 0)).is_none());
    assert!(rect_of(&rt, &switch_key(pane, 1)).is_none());

    rt.update(|s, _| stand_in_switch(s, serde_json::from_value(after.clone()).ok()));
    settle(&mut rt, 3);
    assert!(!has(&rt, "Saving…"));
    assert!(rect_of(&rt, &switch_key(pane, 1)).is_some());
    assert!(has(&rt, rules::explanation(true)), "the switch is on");
}

/// A read sent after an unclear answer that comes back without a readable
/// switch shows what any such read shows, with the answer's words.
#[test]
fn a_failed_read_after_an_unclear_answer_shows_the_setting_unavailable() {
    let (mut rt, _) = on_updates((1280., 800.), facts);
    let pane = pane_id(&rt.state);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.data.cloud_catalog.calls = Some(Arc::new(|_| {
            Err(subc_client_rs::CallError::Module(
                subc_protocol::ErrorBody::new("hub_not_ready", ""),
            ))
        }));
        stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
        stand_in_switch(s, switch_in("terminal-automatic"));
    });
    enter(&mut rt, &own_key(pane));
    let words = "This computer is still catching up. Refresh Updates to try again.";
    wait_for(&mut rt, |rt| has(rt, words));
    assert!(rect_of(&rt, &switch_key(pane, 0)).is_none());
    assert!(!has(&rt, "Saving…") && !has(&rt, "Unavailable"));
    rt.update(|s, _| stand_in_switch(s, None));
    settle(&mut rt, 3);
    assert!(has(&rt, "Unavailable") && has(&rt, words));
    assert!(rect_of(&rt, &switch_key(pane, 0)).is_none());
}

/// A press kept from a switch drawn before its value was withdrawn and
/// read again does nothing, even though the same value is shown again: the
/// press carries the token it was drawn for.
#[test]
fn a_press_drawn_before_a_withdrawal_sends_nothing() {
    use crate::panes::settings::updates_page::press_as_drawn;
    let (mut rt, _) = on_updates((1280., 800.), facts);
    let pane = pane_id(&rt.state);
    let log = Arc::new(Mutex::new(Vec::new()));
    let sent = log.clone();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.data.cloud_catalog.calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::CatalogAutoUpdatesSet);
            sent.lock().unwrap().push(request.params().clone());
            Err(subc_client_rs::CallError::Module(
                subc_protocol::ErrorBody::new("operator_declined", ""),
            ))
        }));
        stand_in_offers(s, |slot| *slot = Some(reading("terminal-automatic", 1)));
        stand_in_switch(s, switch_in("terminal-automatic"));
    });
    settle(&mut rt, 3);
    let (key, stale) = press_as_drawn(&rt.state, pane).expect("the switch is shown");
    assert_eq!(key, switch_key(pane, 0));
    // A read without the switch withdraws it; the next shows it again.
    rt.update(|s, _| {
        stand_in_switch(s, None);
        stand_in_switch(s, switch_in("terminal-automatic"));
    });
    settle(&mut rt, 3);
    let (key, current) = press_as_drawn(&rt.state, pane).expect("the switch is shown again");
    assert_eq!(key, switch_key(pane, 1));
    rt.update(|s, tx| stale(s, tx));
    settle(&mut rt, 3);
    assert!(log.lock().unwrap().is_empty());
    // The same press drawn for the current token is let through.
    rt.update(|s, tx| current(s, tx));
    wait_for(&mut rt, |rt| has(rt, "The change was declined."));
    assert_eq!(log.lock().unwrap().len(), 1);
}
