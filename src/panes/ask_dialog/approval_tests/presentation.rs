use super::*;

use alfonso_core::wire::consent::{self, Update};
use rune::accesskit::Role;

fn fixture(raw: &str) -> Value {
    serde_json::from_str(raw).expect("recorded approval exchange")
}

fn listed(reply: &Value, read: &Value) -> Value {
    reply["result"]["records"]
        .as_array()
        .expect("listed approvals")
        .iter()
        .find(|row| row["elicitationId"] == read["result"]["elicitationId"])
        .expect("the read and the list show the same request")
        .clone()
}

fn exchanges() -> Vec<(&'static str, Value, Value)> {
    let session_list = fixture(include_str!(
        "../../../../fixtures/session-cards-v1/desktop-list-reply.json"
    ));
    let command = fixture(include_str!(
        "../../../../fixtures/session-cards-v1/sandbox-desktop-get-reply.json"
    ));
    let file = fixture(include_str!(
        "../../../../fixtures/session-cards-v1/access-desktop-get-reply.json"
    ));
    let grants = fixture(include_str!(
        "../../../../fixtures/grant-card-v2.3/cases.json"
    ));
    let permission = grants["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "use-mixed")
        .expect("recorded permission request");
    let settings = fixture(include_str!(
        "../../../../fixtures/config-plan-local-v1.1/dedup-key.json"
    ));
    let vault_list = fixture(include_str!(
        "../../../../fixtures/vault-access-cards-served-v1/desktop-list-reply.json"
    ));
    let vault = fixture(include_str!(
        "../../../../fixtures/vault-access-cards-served-v1/grant-with-computer-get-reply.json"
    ));

    [
        ("command", &session_list, &command),
        ("file", &session_list, &file),
        (
            "permission",
            &permission["list"]["reply"],
            &permission["get"]["reply"],
        ),
        (
            "settings",
            &settings["operator_reads"][0]["reply"],
            &settings["operator_reads"][1]["reply"],
        ),
        ("vault", &vault_list, &vault),
        ("opens by itself", &session_list, &command),
    ]
    .map(|(name, list, read)| (name, listed(list, read), read.clone()))
    .into()
}

#[derive(Debug)]
struct Frame {
    drawn: bool,
    dialog: Option<(Option<String>, Option<String>)>,
    focus: String,
    focus_inside: bool,
}

impl Frame {
    fn print(&self, name: &str, phase: &str, frame: usize) {
        // JSON preserves newlines and spacing inside a description as well as
        // the difference between an absent node and an absent description.
        println!(
            "APPROVAL_FRAME {}",
            serde_json::json!({
                "case": name, "phase": phase, "frame": frame, "drawn": self.drawn,
                "dialog": self.dialog.is_some(), "focus": self.focus,
                "focus_inside": self.focus_inside,
                "label": self.dialog.as_ref().and_then(|(label, _)| label.as_deref()),
                "description": self.dialog.as_ref().and_then(|(_, words)| words.as_deref()),
            })
        );
    }
}

fn snapshot(rt: &Runtime<App>) -> Frame {
    let tree = rt.accessibility_tree();
    let panel = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(crate::dialog::SURFACE));
    // Rune also gives the modal boundary a Dialog role. The card's name and
    // description belong to the named surface inside that boundary.
    let dialog = panel.as_ref().and_then(|panel| {
        let label = panel.label.as_deref()?;
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Dialog && node.label() == Some(label))
    });
    let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
    let mut pending = dialog.map(|(id, _)| vec![*id]).unwrap_or_default();
    let mut focus_inside = false;
    while let Some(next) = pending.pop() {
        if next == tree.focus {
            focus_inside = true;
            break;
        }
        if let Some((_, node)) = tree.nodes.iter().find(|(id, _)| *id == next) {
            pending.extend(node.children());
        }
    }
    Frame {
        drawn: panel.is_some(),
        dialog: dialog.map(|(_, node)| {
            (
                node.label().map(str::to_owned),
                node.description().map(str::to_owned),
            )
        }),
        focus: focus.map_or_else(
            || format!("{:?} (not in tree)", tree.focus),
            |(id, node)| format!("{id:?} {:?} {:?}", node.role(), node.label()),
        ),
        focus_inside,
    }
}

#[test]
fn approval_presentation_lists_command() {
    trace("command");
}

#[test]
fn approval_presentation_lists_file() {
    trace("file");
}

#[test]
fn approval_presentation_lists_permission() {
    trace("permission");
}

#[test]
fn approval_presentation_lists_settings() {
    trace("settings");
}

#[test]
fn approval_presentation_lists_vault() {
    trace("vault");
}

#[test]
fn approval_presentation_opens_by_itself() {
    trace("opens by itself");
}

fn trace(name: &str) {
    let (_, row, read) = exchanges()
        .into_iter()
        .find(|(kind, ..)| *kind == name)
        .expect("recorded exchange for this card");
    let listing = serde_json::json!({"result": {"records": [row]}});
    let (mut cards, _, diagnostics) = consent::page(&serde_json::to_vec(&listing).unwrap())
        .expect("the pending list with its result wrapper");
    assert!(diagnostics.is_empty(), "{name}: {diagnostics:?}");
    let listed = cards.pop().expect("the listed card");
    let id = listed.id.clone();
    let read = consent::card_from_bytes(&serde_json::to_vec(&read).unwrap())
        .expect("the card read with its result wrapper");
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.model.now = listed.created_at + 1_000;
        s.test_clock = Some(Rc::new(std::cell::Cell::new(s.model.now)));
        s.model.source = Source::Live;
        s.windows.first_mut().gate.look_only();
        s.data.apply_approval(Update::All(vec![listed]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    rt.window_focus(true);
    settle(&mut rt, 3);

    if name != "opens by itself" {
        rt.key(KeyEvent {
            key: Key::Command('P'),
            mods: Mods {
                cmd: true,
                shift: true,
                ..Mods::default()
            },
        });
        rt.frame(1. / 60.);
        assert!(rt.state.windows.first().approvals_panel.is_some(), "{name}");
    }
    snapshot(&rt).print(name, "before opening", 0);
    if name == "opens by itself" {
        rt.update(|s, _| {
            assert!(open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &id
            ));
        });
    } else {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
    }
    snapshot(&rt).print(name, "opening", 0);
    rt.frame(1. / 60.);
    let first = snapshot(&rt);
    first.print(name, "before read arrives", 1);
    assert!(first.focus_inside, "{name}: {first:?}");
    assert!(
        first.dialog.as_ref().is_some_and(|(label, description)| {
            label.as_ref().is_some_and(|words| !words.is_empty())
                && description.as_ref().is_some_and(|words| !words.is_empty())
        }),
        "{name} first focused without a described dialog: {first:?}"
    );
    for frame in 2..=4 {
        rt.frame(1. / 60.);
        let current = snapshot(&rt);
        current.print(name, "before read arrives", frame);
        assert_eq!(
            current.dialog, first.dialog,
            "{name}, opening frame {frame}"
        );
    }
    assert_eq!(opened(&rt).id, id, "{name}");

    // Play the read into the same card store as a list refresh. Opening
    // an already listed card need not send a new read of its own.
    rt.update(|s, _| {
        s.data.apply_approval(Update::Changed(Box::new(read)));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        crate::shown::Shown::touch(&s.windows.first().dialog);
    });
    snapshot(&rt).print(name, "read arrives", 0);
    for frame in 1..=4 {
        rt.frame(1. / 60.);
        let current = snapshot(&rt);
        current.print(name, "after read arrives", frame);
        assert_eq!(current.dialog, first.dialog, "{name}, read frame {frame}");
    }
}

#[test]
fn approval_presentation_keeps_its_description_after_refusal() {
    let reason = "This approval was already answered with another choice.";
    outcome(
        "refused answer",
        Ok(Answered::Closed(reason.into())),
        reason,
    );
}

#[test]
fn approval_presentation_keeps_its_description_after_failure() {
    outcome(
        "failed answer",
        Err("The connection stopped before the answer arrived.".into()),
        approval::sheet::NOT_ANSWERED,
    );
}

fn outcome(name: &str, result: Result<Answered, String>, reason: &str) {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    let before = snapshot(&rt);
    before.print(name, "open", 0);
    assert!(before.focus_inside, "{before:?}");
    assert!(
        before
            .dialog
            .as_ref()
            .is_some_and(|(_, description)| description.is_some())
    );
    hit(&mut rt, "option-1", 0.);
    hit(&mut rt, "option-1", 14.);
    assert_eq!(wire.borrow().len(), 1);
    rt.update(|s, _| {
        *s.windows.first_mut().window_active = true;
        s.screen_reader.recorded = Some(crate::source::screen_reader::Recorder::new(8));
    });
    reply(&mut rt, &wire, result);

    for frame in 1..=4 {
        rt.frame(0.2);
        snapshot(&rt).print(name, "after outcome", frame);
    }
    assert_eq!(opened(&rt).id, id);
    assert!(
        top_of(&rt, reason).is_some(),
        "{reason} should stay in the card"
    );
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some(reason) || node.value() == Some(reason) }),
        "the reason should still be reachable as text: {reason}"
    );
    let said = &rt.state.screen_reader.recorded.as_ref().unwrap().announced;
    println!("APPROVAL_OUTCOME {name}: {said:?}");
    assert_eq!(
        said,
        &[reason],
        "the only announcement should be the reason"
    );
    assert_eq!(snapshot(&rt).dialog, before.dialog, "{name}");
}

#[test]
fn approval_presentation_keeps_its_description_after_the_deadline() {
    let card = consent::card(&vault_access_scenes::record("grant")).expect("the vault card");
    let deadline = card.expires_at.expect("the request expires");
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        vault_access_scenes::install(s, card, false);
    });
    rt.window_focus(true);
    settle(&mut rt, 3);
    let before = snapshot(&rt);
    before.print("passed deadline", "open", 0);
    assert!(before.focus_inside, "{before:?}");
    assert!(
        before.dialog.as_ref().is_some_and(|(_, description)| {
            description
                .as_ref()
                .is_some_and(|words| words.contains("Open until"))
        }),
        "{before:?}"
    );
    rt.update(|s, _| s.model.now = deadline + 1);
    for frame in 1..=4 {
        rt.frame(1. / 60.);
        snapshot(&rt).print("passed deadline", "after expiry", frame);
    }
    assert!(rect_of(&rt, "approval-deadline").is_none());
    assert!(top_of(&rt, alfonso_core::vault_access_view::EXPIRED).is_some());
    assert_eq!(snapshot(&rt).dialog, before.dialog);
}

#[test]
fn approval_presentation_describes_a_new_revision_of_the_open_card() {
    let (mut rt, id, _) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    let serial = opened(&rt).serial();
    let before = snapshot(&rt).dialog.unwrap().1.unwrap();
    const OLD: &str = "Check the export preview";
    const NEW: &str = "Check the import preview";
    assert!(before.contains(OLD) && !before.contains(NEW), "{before}");

    rt.update(|s, _| {
        let mut card = s.data.approvals.cards.get(&id).unwrap().clone();
        card.round += 1;
        card.facts = vec![("Purpose".into(), NEW.into())];
        s.data.apply_approval(Update::Changed(Box::new(card)));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 3);
    assert_eq!(opened(&rt).serial(), serial);
    let after = snapshot(&rt).dialog.unwrap().1.unwrap();
    assert!(after.contains(NEW) && !after.contains(OLD), "{after}");
}

#[test]
fn approval_presentation_keeps_recovery_transfer_facts_after_an_outcome() {
    use super::recovery_transfer_scenes::{Picture, SCENES};

    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| (SCENES[0].1)(s));
    settle(&mut rt, 3);
    let before = snapshot(&rt).dialog.unwrap();
    let words = before.1.as_deref().unwrap();
    assert!(
        words.contains("If you don’t answer") && words.contains("Expires at"),
        "{words}"
    );
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("the recovery transfer is not open");
        };
        opened.recovery_transfer_picture = Some(Picture::Allowed);
    });
    settle(&mut rt, 3);
    assert!(rt.elements().iter().any(|element| {
        !element.exiting
            && element
                .text
                .as_deref()
                .is_some_and(|text| text.starts_with("You allowed it."))
    }));
    assert_eq!(snapshot(&rt).dialog, Some(before));
}
