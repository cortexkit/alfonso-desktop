use alfonso_core::vault_view::LOOK_IN_PERMISSIONS;
use alfonso_core::wire::vault_answer::Stopped;
use alfonso_core::wire::{Op, consent::ALLOWED_HERE};

use super::commit_tests::{AGAIN, recording};
use super::*;

pub(super) fn record_status(w: &mut Fleet) {
    w.update(|s| s.panes.ask_dialog.vault_status_wire = s.panes.ask_dialog.vault_wire.clone());
}

fn wait(w: &mut Fleet, what: &str, ready: impl Fn(&Fleet) -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !ready(w) {
        assert!(std::time::Instant::now() < until, "waiting for {what}");
        w.rt.frame(0.);
    }
}

fn no_retry_or_second_message(w: &Fleet) {
    assert_eq!(w.goes_on_with(), None);
    assert!(!w.drawn("vault-stopped-message"));
    assert!(!w.reads(alfonso_core::panes::ask_dialog::NO_LONGER_WAITING));
}

fn picture(w: &mut Fleet, name: &str) {
    let Some(folder) = std::env::var_os("ALFONSO_LOST_APPROVAL_PICTURES") else {
        return;
    };
    w.update(|s| s.windows.first_mut().gate.look_only());
    let (width, height) = (1728, 1080);
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(width, height);
    let pixels = pictures.capture(&mut w.rt);
    rune::render::write_png(
        &std::path::PathBuf::from(folder).join(name),
        width,
        height,
        &pixels,
    )
    .unwrap();
}

fn lost_commit(w: &mut Fleet) {
    record_status(w);
    w.press("1");
    assert_eq!(w.commits(), 1);
    w.lose();
    wait(w, "the listed card to offer Try again", |w| {
        w.goes_on_with().as_deref() == AGAIN
    });
    assert!(w.calls(Op::ConsentGet).is_empty());
}

#[test]
fn lost_vault_status_saved_login_has_one_neutral_line_and_no_retry() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = super::sign_in_tests::worker_record();
    let mut w = super::sign_in_tests::opened(&card);
    lost_commit(&mut w);
    let _ = crate::gate::take_attempted();
    w.leaves_its_list();
    wait(&mut w, "one status read", |w| {
        w.calls(Op::ConsentGet).len() == 1
    });
    assert_eq!(
        w.calls(Op::ConsentGet)[0]["params"]["elicitationId"],
        card.id
    );
    w.lose();
    wait(&mut w, "Look in Permissions", |w| {
        w.reads(LOOK_IN_PERMISSIONS)
    });
    no_retry_or_second_message(&w);
    assert_eq!(w.commits(), 1);
    assert!(w.choices().is_empty());
    assert!(
        crate::gate::take_attempted().is_empty(),
        "the read never asks the input gate"
    );
    picture(&mut w, "look-in-permissions.png");
}

#[test]
fn lost_vault_status_fleet_waits_for_a_new_connection_at_most_once() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    lost_commit(&mut w);
    w.leaves_its_list();
    wait(&mut w, "the status read on the original connection", |w| {
        w.calls(Op::ConsentGet).len() == 1
    });
    assert_eq!(
        w.calls(Op::ConsentGet)[0]["params"],
        recording(V4)["params"]
    );
    w.update(|s| s.data.sign_ins_transport_epoch = Some(0));
    w.lose();
    wait(&mut w, "the fallback without a connection", |w| {
        w.reads(LOOK_IN_PERMISSIONS)
    });
    assert_eq!(w.calls(Op::ConsentGet).len(), 1);
    w.update(|s| connected(s, EPOCH + 1, Some(M)));
    wait(&mut w, "a read on the new connection", |w| {
        w.calls(Op::ConsentGet).len() == 2
    });
    assert_eq!(w.calls(Op::ConsentGet)[0], w.calls(Op::ConsentGet)[1]);
    w.update(|s| s.data.sign_ins_transport_epoch = Some(0));
    w.lose();
    w.update(|s| connected(s, EPOCH + 2, Some(M)));
    assert_eq!(w.calls(Op::ConsentGet).len(), 2);
    no_retry_or_second_message(&w);
    assert_eq!(w.commits(), 1);
    assert!(w.choices().is_empty());
}

#[test]
fn lost_vault_status_pending_does_not_restore_the_card_or_enable_retry() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    lost_commit(&mut w);
    w.leaves_its_list();
    wait(&mut w, "the status read", |w| {
        w.calls(Op::ConsentGet).len() == 1
    });
    w.answer(Ok(recording(V4)["reply"].clone()));
    let stopped = alfonso_core::wire::vault_answer::Stopped::Unconfirmed.message();
    wait(&mut w, "the unconfirmed approval line", |w| {
        w.reads(&stopped)
    });
    no_retry_or_second_message(&w);
    assert!(!w.rt.state.data.approvals.cards.contains_key(&card.id));
    w.update(move |s| {
        listed_here(s, Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    wait(&mut w, "the matching watch card and Retry", |w| {
        w.goes_on_with().as_deref() == AGAIN
    });
    assert_eq!(w.calls(Op::ConsentGet).len(), 1);
    assert_eq!(w.commits(), 1, "Retry waits for another press");
}

fn ordinary_reply(sample: &str) -> Value {
    let path = format!("{}/fixtures/{sample}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn ended() -> Value {
    ordinary_reply("secret-use-fleet-statements-v1.10-pretag/local-desktop-v4-ended.json")
}

#[test]
fn lost_vault_status_fleet_replays_the_recorded_ended_cards() {
    let _on = fleet_secret_card::allow_for_tests();
    let replies = ended();
    for (name, words) in [
        ("allowed", ALLOWED_HERE),
        (
            "declined",
            "This approval was already answered with “Decline”.",
        ),
        ("withdrawn", "The Fonso withdrew this approval."),
        ("expired", "This approval expired before the answer."),
        ("allowed_a_day_later", LOOK_IN_PERMISSIONS),
    ] {
        let card = card_of(&served(V4));
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        lost_commit(&mut w);
        w.leaves_its_list();
        wait(&mut w, "one status read", |w| {
            w.calls(Op::ConsentGet).len() == 1
        });
        let request = &w.calls(Op::ConsentGet)[0];
        assert_eq!(request["method"], replies[name]["method"]);
        assert_eq!(request["params"], replies[name]["params"]);
        w.answer(Ok(replies[name]["reply"].clone()));
        wait(&mut w, words, |w| w.reads(words));
        no_retry_or_second_message(&w);
        assert_eq!(w.commits(), 1);
        assert!(w.choices().is_empty());
        assert_eq!(w.calls(Op::ConsentGet).len(), 1);
        if name == "allowed" {
            picture(&mut w, "allowed-here.png");
        }
    }
}

fn ordinary_lost(id: &str) -> Fleet {
    let listed = ordinary_reply("desktop-dev-cards-v1/secret-use-list.json");
    let mut card = consent::card(&listed["reply"]["result"]["records"][0]).unwrap();
    // Keep the vault request on the test card, with the ID from the recorded
    // Approvals reply. No card fields are added to the reply.
    card.id = id.into();
    card.kind = "consent".into();
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    record_status(&mut w);
    w.update(move |s| {
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("expected a vault card");
        };
        let allow = opened
            .taken
            .options
            .iter()
            .find(|option| option.grant)
            .unwrap();
        let selection = opened
            .vault
            .selection(&opened.taken, allow, true)
            .unwrap()
            .unwrap();
        let authority = Authority::Confirm(F.into());
        let answer = s
            .panes
            .ask_dialog
            .vault_answers
            .begin(&card, selection, s.model.now, &authority)
            .unwrap();
        s.data.vault_replies.push(VaultReply::Returned(
            Box::new(answer),
            Err(Stopped::Unconfirmed),
        ));
    });
    wait(&mut w, "the ordinary vault card to offer Try again", |w| {
        w.goes_on_with().as_deref() == AGAIN
    });
    w.leaves_its_list();
    wait(&mut w, "the ordinary vault status read", |w| {
        w.calls(Op::ConsentGet).len() == 1
    });
    assert_eq!(
        w.calls(Op::ConsentGet)[0]["params"],
        json!({
            "elicitationId": id, "clientFeatures": ["secret-use-approval"],
        })
    );
    w
}

#[test]
fn lost_vault_status_ordinary_card_uses_each_recorded_outcome() {
    let answered = ordinary_reply("sealed-text-v1.1/desktop-read-back-reply.json");
    let mut allowed = answered.clone();
    allowed["result"]["answeredChoiceId"] = json!("allow");
    let withdrawn = ordinary_reply("consent-sign-in-v1/closed-without-reason.json");
    let timeline = ordinary_reply("phone-ordinary-cards-v1.4/consent.json");
    let expired = timeline["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| {
            step["route"] == "phone"
                && step["request"]["method"] == "consent.get"
                && step["reply"]["result"]["state"] == "expired"
        })
        .unwrap();
    for (reply, words) in [
        (&allowed, None),
        (
            &answered,
            Some("This approval was already answered with “Allow once”."),
        ),
        (
            &withdrawn["apps_get"]["local_desktop"]["reply"],
            Some("The Fonso withdrew this approval."),
        ),
        (
            &expired["reply"],
            Some("This approval expired before the answer."),
        ),
    ] {
        let mut w = ordinary_lost(reply["result"]["elicitationId"].as_str().unwrap());
        w.answer(Ok(reply.clone()));
        if let Some(words) = words {
            wait(&mut w, words, |w| w.reads(words));
            no_retry_or_second_message(&w);
        } else {
            wait(&mut w, "the same close as an ordinary Allow", |w| {
                w.rt.state.windows.first().dialog.is_none()
            });
        }
        assert!(w.choices().is_empty());
        assert_eq!(w.commits(), 0, "status started no vault work");
    }
}

#[test]
fn lost_vault_status_ordinary_even_a_failed_read_can_reconnect_only_if_offline() {
    let mut w = ordinary_lost("el_1");
    w.update(|s| s.data.sign_ins_transport_epoch = Some(0));
    w.lose();
    wait(&mut w, "the fallback without a connection", |w| {
        w.reads(LOOK_IN_PERMISSIONS)
    });
    no_retry_or_second_message(&w);
    w.update(|s| connected(s, EPOCH + 1, Some(M)));
    wait(&mut w, "a read on the new connection", |w| {
        w.calls(Op::ConsentGet).len() == 2
    });
    w.lose();
    wait(&mut w, "the fallback after another failed read", |w| {
        w.reads(LOOK_IN_PERMISSIONS)
    });
    w.update(|s| connected(s, EPOCH + 2, Some(M)));
    assert_eq!(w.calls(Op::ConsentGet).len(), 2);
    no_retry_or_second_message(&w);
    assert_eq!(w.commits(), 0);
}

#[test]
fn lost_vault_status_late_result_does_not_speak_for_another_card_or_round() {
    let _on = fleet_secret_card::allow_for_tests();
    for new_id in [false, true] {
        let card = card_of(&served(V4));
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        lost_commit(&mut w);
        w.leaves_its_list();
        wait(&mut w, "the status read for the first card", |w| {
            w.calls(Op::ConsentGet).len() == 1
        });
        let mut replacement = served(V4);
        if new_id {
            replacement["elicitationId"] = json!("el_next");
        } else {
            replacement["round"] = json!(1);
        }
        let replacement = card_of(&replacement);
        let id = replacement.id.clone();
        w.update(move |s| {
            listed_here(s, Update::All(vec![replacement]));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            *s.windows.first_mut().dialog = None;
            assert!(open(s, By::Itself(s.windows.first_id()), &id));
        });
        wait(&mut w, "the replacement card's Allow", Fleet::allow_drawn);
        w.answer(Ok(ended()["allowed"]["reply"].clone()));
        assert!(w.allow_drawn());
        assert!(!w.reads(LOOK_IN_PERMISSIONS));
        assert!(!w.reads(ALLOWED_HERE));
        assert_eq!(w.over(), None);
    }
}
