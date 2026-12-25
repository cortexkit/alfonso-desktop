use super::*;

#[test]
fn one_editor_cannot_use_another_editors_press_and_only_one_write_leaves() {
    let mut s = Setup::chat();
    let other = create(&mut s.sessions, 2, &s.input, "window B");
    let press = s.review();
    assert_eq!(
        s.sessions
            .press_open(other, &press, s.input.snapshots(), OPEN_KEY, "same-id"),
        Err(OpenBlock::StalePress)
    );
    assert_eq!(s.sessions.open_draft(other).unwrap().text(), "window B");
    let newer = s.review();
    assert_eq!(s.send_with(&press, OPEN_KEY), Err(OpenBlock::StalePress));
    let (_, request) = s.send_with(&newer, OPEN_KEY).unwrap();
    assert_eq!(request.params()["message"]["text"], HELLO);
    assert_eq!(
        s.send_with(&newer, "another-key"),
        Err(OpenBlock::StalePress)
    );
    assert_eq!(
        s.sessions
            .review_open(s.id, s.input.snapshots())
            .unwrap_err(),
        OpenBlock::Pending
    );
    assert_eq!(s.text(), HELLO);
}

#[test]
fn a_press_revalidates_both_revisions_and_the_link_before_writing() {
    for changed in ["models", "folders", "owner", "generation", "lost", "edit"] {
        let mut s = Setup::chat();
        let press = s.review();
        let mut snapshots = s.input.snapshots();
        match changed {
            "models" => snapshots.models.revision += 1,
            "folders" => snapshots.folders.revision += 1,
            "owner" => {
                s.sessions.set_open_owner(s.id, OwnerKey::new("other"));
                assert!(s.sessions.open_draft(s.id).unwrap().picks().is_none());
                s.sessions.set_open_owner(s.id, s.input.owner.clone());
                s.sessions.set_open_picks(s.id, s.input.picks.clone());
            }
            "generation" => {
                s.sessions.connect(&s.input.owner, generation(2));
                read(
                    &mut s.sessions,
                    &s.input.owner,
                    &personae("read-default.json"),
                );
            }
            "lost" => s.sessions.link_lost(&s.input.owner, generation(1)),
            "edit" => {
                s.sessions.set_open_text(s.id, "different".into());
                s.sessions.set_open_text(s.id, HELLO.into());
            }
            _ => unreachable!(),
        }
        let result = s
            .sessions
            .press_open(s.id, &press, snapshots, OPEN_KEY, "message-example");
        let expected = if changed == "lost" {
            OpenBlock::LinkUnavailable
        } else {
            OpenBlock::StalePress
        };
        assert_eq!(result, Err(expected), "{changed}");
        assert_eq!(s.text(), HELLO);
        assert_eq!(s.sessions.open_state(s.id), None);
    }
}

#[test]
fn unavailable_current_models_folders_or_blank_text_never_authorize_send() {
    let mut s = Setup::chat();
    let original = s.input.snapshots();
    let mut empty = s.input.models.clone();
    empty.models.clear();
    for (state, notice) in [
        (
            ModelRead::Pending,
            ("Reading the models it can run…", false),
        ),
        (ModelRead::Failed("read failed"), ("read failed", true)),
        (
            ModelRead::Read(&empty),
            ("No model is offered here.", false),
        ),
    ] {
        let press = s.sessions.review_open(s.id, original).unwrap();
        let mut now = original;
        now.models.read = state;
        assert_eq!(state.notice(), Some(notice));
        assert_eq!(
            s.sessions
                .press_open(s.id, &press, now, OPEN_KEY, "message"),
            Err(OpenBlock::ModelUnavailable)
        );
        assert_eq!(s.sessions.open_draft(s.id).unwrap().text(), HELLO);
    }
    for folder in [None, Some("/NotApproved".into())] {
        let mut picks = s.input.picks.clone();
        picks.place = OpenPlace::Project {
            id: PROJECT.into(),
            folder,
        };
        s.sessions.set_open_picks(s.id, picks);
        assert_eq!(
            s.sessions.can_open(s.id, original),
            Err(OpenBlock::FolderUnavailable)
        );
    }
    for (variant, tier) in [
        (Some("unknown".into()), None),
        (None, Some("ultrafast".into())),
    ] {
        let mut picks = s.input.picks.clone();
        let model = picks.model.as_mut().unwrap();
        model.variant = variant;
        model.service_tier = tier;
        s.sessions.set_open_picks(s.id, picks);
        assert_eq!(
            s.sessions.can_open(s.id, original),
            Err(OpenBlock::ModelUnavailable)
        );
    }
    s.sessions.set_open_picks(s.id, s.input.picks.clone());
    s.sessions.set_open_text(s.id, " \n\t ".into());
    assert_eq!(
        s.sessions.can_open(s.id, original),
        Err(OpenBlock::BlankText)
    );
    assert_eq!(s.text(), " \n\t ");
}

#[test]
fn another_owners_successful_model_read_and_personas_do_not_enable_send() {
    let mut s = Setup::chat();
    let other = OwnerKey::new("other-computer");
    s.sessions.connect(&other, generation(1));
    s.sessions.set_open_owner(s.id, other.clone());
    s.sessions.set_open_picks(s.id, s.input.picks.clone());
    let mut snapshots = s.input.snapshots();
    snapshots.folders.owner = &other;
    assert_eq!(
        s.sessions.can_open(s.id, snapshots),
        Err(OpenBlock::ModelUnavailable)
    );
    snapshots.models.owner = &other;
    snapshots.models.read = ModelRead::Failed("not available on this computer");
    assert_eq!(
        s.sessions.can_open(s.id, snapshots),
        Err(OpenBlock::ModelUnavailable)
    );
    snapshots.models.read = ModelRead::Read(&s.input.models);
    assert_eq!(
        s.sessions.can_open(s.id, snapshots),
        Err(OpenBlock::Persona(PickBlock::Unverified))
    );
    assert_eq!(s.text(), HELLO);
}

#[test]
fn reordering_slots_and_refreshing_titles_preserves_the_original_press() {
    let mut s = Setup::chat();
    let press = s.review();
    let mut updated = personae("read-default.json");
    let slots = updated["result"]["slots"].as_array_mut().unwrap();
    slots.swap(0, 2);
    slots[2]["title"] = json!("A different title");
    read(&mut s.sessions, &s.input.owner, &updated);
    updated["result"]["slots"][2]["description"] = json!("A different description");
    read(&mut s.sessions, &s.input.owner, &updated);
    assert_eq!(
        s.send_with(&press, OPEN_KEY).unwrap().1.params()["persona"],
        CHAT
    );
}

fn candidate_mut<'a>(read: &'a mut Value, selector: &str) -> &'a mut Value {
    read["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["persona"] == selector)
        .unwrap()
}

#[test]
fn an_unseen_interruption_stales_only_the_changed_selector() {
    let original = personae("read-default.json");
    for change in [
        "removed",
        "state",
        "eligibility",
        "version",
        "duplicate",
        "missing candidate",
    ] {
        let mut s = Setup::chat();
        let a = s.review();
        let b_id = create(&mut s.sessions, 2, &s.input, "second draft");
        let mut picks = s.input.picks.clone();
        picks.persona = Some(CODE.into());
        s.sessions.set_open_picks(b_id, picks);
        let b = s.sessions.review_open(b_id, s.input.snapshots()).unwrap();

        let mut intervening = original.clone();
        match change {
            "removed" => intervening["result"]["slots"][0]["persona"] = json!("unoffered"),
            "state" => intervening["result"]["slots"][0]["state"] = json!("unsupported"),
            "eligibility" => candidate_mut(&mut intervening, CHAT)["eligible"] = json!(false),
            "version" => {
                candidate_mut(&mut intervening, CHAT)["version"] = json!("2");
                intervening["result"]["slots"][0]["version"] = json!("2");
            }
            "duplicate" => {
                let duplicate = candidate_mut(&mut intervening, CHAT).clone();
                intervening["result"]["candidates"]
                    .as_array_mut()
                    .unwrap()
                    .push(duplicate);
            }
            "missing candidate" => intervening["result"]["candidates"]
                .as_array_mut()
                .unwrap()
                .retain(|c| c["persona"] != CHAT),
            _ => unreachable!(),
        }
        assert_eq!(original["result"]["slots"][0]["persona"], CHAT);
        read(&mut s.sessions, &s.input.owner, &intervening);
        assert!(s.sessions.can_open(s.id, s.input.snapshots()).is_err() || change == "version");
        read(&mut s.sessions, &s.input.owner, &original);
        assert_eq!(
            s.send_with(&a, OPEN_KEY),
            Err(OpenBlock::StalePress),
            "{change}"
        );
        assert_eq!(s.text(), HELLO);
        let (_, write) = s
            .sessions
            .press_open(b_id, &b, s.input.snapshots(), "b-key", "message")
            .unwrap();
        assert_eq!(write.params()["persona"], CODE);
        let (_, write) = s.send(OPEN_KEY);
        assert_eq!(write.params()["persona"], CHAT);
    }
}

#[test]
fn private_digest_replacement_requires_a_fresh_pick_even_with_the_same_title() {
    let mut s = Setup::chat();
    let original = private_choices();
    let old = as_str(&original["result"]["slots"][0]["persona"]);
    read(&mut s.sessions, &s.input.owner, &original);
    let mut picks = s.input.picks.clone();
    picks.persona = Some(old.into());
    s.sessions.set_open_picks(s.id, picks.clone());
    let press = s.review();

    let digest = "2".repeat(64);
    let selector = format!("{}@{digest}", old.split_once('@').unwrap().0);
    let mut replacement = original.clone();
    replacement["result"]["slots"][0]["persona"] = json!(selector);
    replacement["result"]["slots"][0]["version"] = json!(digest);
    let candidate = candidate_mut(&mut replacement, old);
    candidate["persona"] = json!(selector);
    candidate["version"] = json!(digest);
    read(&mut s.sessions, &s.input.owner, &replacement);
    assert_eq!(
        s.send_with(&press, OPEN_KEY),
        Err(OpenBlock::Persona(PickBlock::NotChosen))
    );
    assert_eq!(s.text(), HELLO);
    picks.persona = Some(selector.clone());
    s.sessions.set_open_picks(s.id, picks);
    assert_eq!(s.send(OPEN_KEY).1.params()["persona"], selector);
}

#[test]
fn a_visible_but_unavailable_persona_never_authorizes_a_first_message() {
    let mut ineligible = personae("read-default.json");
    candidate_mut(&mut ineligible, CHAT)["eligible"] = json!(false);
    let mut unpaired = personae("read-default.json");
    unpaired["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .retain(|candidate| candidate["persona"] != CHAT);
    for (choices, selector, block) in [
        (
            personae("read-not-installed.json"),
            "@example/session-custom",
            PickBlock::SlotUnusable,
        ),
        (
            personae("read-unsupported.json"),
            "@example/session-custom",
            PickBlock::SlotNotReady,
        ),
        (ineligible, CHAT, PickBlock::Ineligible),
        (unpaired, CHAT, PickBlock::NoCandidate),
    ] {
        let mut s = Setup::chat();
        read(&mut s.sessions, &s.input.owner, &choices);
        let mut picks = s.input.picks.clone();
        picks.persona = Some(selector.into());
        s.sessions.set_open_picks(s.id, picks);
        assert_eq!(
            s.sessions
                .review_open(s.id, s.input.snapshots())
                .unwrap_err(),
            OpenBlock::Persona(block)
        );
        assert_eq!(s.text(), HELLO);
        assert_eq!(s.sessions.open_state(s.id), None);
    }
}

pub(super) fn private_choices() -> Value {
    let slots = personae("set-private.json")["result"]["slots"].clone();
    let private = &slots[0];
    let mut read = personae("read-default.json");
    read["result"]["slots"] = slots.clone();
    let candidates = read["result"]["candidates"].as_array_mut().unwrap();
    candidates.retain(|candidate| candidate["persona"] != private["persona"]);
    candidates.push(json!({
        "persona": private["persona"], "version": private["version"], "title": private["title"],
        "description": private["description"], "eligible": true
    }));
    read
}
