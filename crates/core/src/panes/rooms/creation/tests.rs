use super::*;
use serde_json::json;

#[test]
fn a_blank_title_or_a_send_already_on_its_way_cannot_create_a_room() {
    let mut draft = Draft::new("first".into());
    assert!(matches!(draft.prepare(" \t ", Press::Direct), Create::Note));
    assert_eq!(draft.note(), Some("A room needs a title."));
    assert!(matches!(
        draft.prepare("Title", Press::Refused),
        Create::Ignore
    ));
    draft.sent();
    assert_eq!(draft.button(false), "Creating…");
    assert_eq!(draft.button(true), "Waiting for your main computer");
    assert_eq!(draft.note(), None);
    assert!(matches!(
        draft.prepare("Title", Press::Direct),
        Create::Ignore
    ));
}

#[test]
fn create_reuses_the_id_and_current_choices_after_no_answer_but_changes_id_after_refusal() {
    let mut draft = Draft::new("first".into());
    let Create::Ready { operation, params } = draft.prepare("  My room  ", Press::Direct) else {
        panic!("the first press must be eligible to send");
    };
    assert_eq!(operation.kind, "rooms.create");
    assert_eq!(operation.target, "first");
    assert_eq!(operation.choice, "  My room  ");
    assert_eq!(
        params,
        json!({"title": "  My room  ", "join_policy": "invite_only", "sendId": "first"})
    );
    draft.sent();
    let now = Instant::now();
    assert_eq!(
        draft.finished(
            Err(NotDone::Unknown("No answer.".into()).into()),
            || panic!("the id must be kept"),
            now
        ),
        None
    );
    assert_eq!(
        draft.note(),
        Some("No answer. Press Create again: it makes the room at most once.")
    );

    draft.toggle("agent-second");
    draft.toggle("agent-first");
    draft.open = true;
    let Create::Ready { operation, params } = draft.prepare("New words", Press::Direct) else {
        panic!("the second press must be eligible to send");
    };
    assert_eq!(operation.target, "first");
    assert_eq!(operation.choice, "New words");
    assert_eq!(
        params,
        json!({"title": "New words", "join_policy": "open", "sendId": "first", "invitees": [{"agent_id": "agent-second"}, {"agent_id": "agent-first"}]})
    );
    draft.sent();
    assert_eq!(
        draft.finished(
            Err(NotDone::Refused("The room is full.".into()).into()),
            || "next".into(),
            now
        ),
        None
    );
    assert_eq!(draft.note(), Some("The room is full."));
    assert_eq!(draft.params("New words")["sendId"], "next");
    assert!(!draft.held(), "a refusal asks for no wait");
    assert_eq!(
        draft
            .finished(
                Ok("new-room".into()),
                || panic!("success never needs another id"),
                now
            )
            .as_deref(),
        Some("new-room")
    );
}

/// The fleet's entry for one Alfonso, named `name`.
fn listed(id: &str, name: &str) -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": id, "displayName": name, "tag": "", "labels": [], "role": "head",
    }))
    .unwrap()
}

/// A model whose fleet holds exactly the Alfonsos `named`, as (id, name).
fn fleet_model(named: &[(&str, &str)]) -> Model {
    let mut model = Model::sample(0);
    let template = model.agents[0].clone();
    model.agents = named
        .iter()
        .map(|(id, name)| Agent {
            id: (*id).into(),
            name: (*name).into(),
            ..template.clone()
        })
        .collect();
    model
}

#[test]
fn every_change_to_the_form_is_counted_but_moving_through_the_list_is_not() {
    let model = fleet_model(&[("agent-ada", "Ada"), ("agent-lin", "Lin")]);
    let agents = agents(&model);
    let mut draft = Draft::new("first".into());
    assert_eq!(draft.edits(), 0);
    draft.title_edited();
    assert_eq!(draft.edits(), 1, "a title edit");
    draft.pick_policy(false);
    assert_eq!(draft.edits(), 1, "picking the policy already picked");
    draft.pick_policy(true);
    assert!(draft.open());
    assert_eq!(draft.edits(), 2, "a policy change");
    draft.toggle("agent-ada");
    draft.toggle("agent-ada");
    assert_eq!(
        draft.edits(),
        4,
        "picking an Alfonso and taking it off again"
    );
    assert!(draft.list_key("down", &agents));
    assert!(draft.list_key("up", &agents));
    assert_eq!(draft.edits(), 4, "moving through the list");
    assert!(draft.list_key("space", &agents));
    assert_eq!(draft.edits(), 5, "toggling from the list");
}

#[test]
fn create_offers_the_exact_request_with_the_names_shown_and_changes_nothing() {
    let model = fleet_model(&[("agent-ada", "Ada"), ("agent-lin", "Lin")]);
    let unread = Fleet::default();
    let mut draft = Draft::new("first".into());
    draft.toggle("agent-lin");
    draft.toggle("agent-ada");
    let reviewed = draft
        .review(" Plans ", &model, &unread)
        .expect("a titled form offers");
    assert!(draft.still(" Plans ", &reviewed, &model, &unread));
    let Create::Ready { operation, params } = draft.prepare(" Plans ", Press::Direct) else {
        panic!("the press is eligible");
    };
    assert_eq!(
        operation,
        Operation {
            kind: "rooms.create",
            target: "first".into(),
            choice: " Plans ".into(),
        }
    );
    assert_eq!(params, draft.params(" Plans "));
    assert!(
        draft.still(" Plans ", &reviewed, &model, &unread),
        "preparing the press changed what it reviewed"
    );
    let mut fleet = Fleet::default();
    fleet.replace(vec![listed("agent-ada", "Ada"), listed("agent-lin", "Lin")]);
    assert!(reviewed.named_in(&fleet));
    assert!(draft.still(" Plans ", &reviewed, &model, &fleet));

    // A blank title offers nothing, and unlike a press it says nothing.
    assert!(draft.review(" \t", &model, &unread).is_none());
    assert_eq!(draft.note(), None);
    // Once the room is on its way, Create offers nothing either.
    draft.sent();
    assert!(draft.review(" Plans ", &model, &unread).is_none());
    assert!(!draft.still(" Plans ", &reviewed, &model, &unread));
}

#[test]
fn an_invited_alfonso_gone_from_the_fleet_makes_create_offer_nothing_and_keeps_the_draft() {
    let model = fleet_model(&[("agent-ada", "Ada"), ("agent-lin", "Lin")]);
    let unread = Fleet::default();
    let mut draft = Draft::new("first".into());
    draft.toggle("agent-lin");
    let gone = fleet_model(&[("agent-ada", "Ada")]);
    assert!(draft.review("Plans", &gone, &unread).is_none());
    // The fleet's own list, once read, counts even while the window's
    // Alfonsos still show the pick as it was.
    let mut fleet = Fleet::default();
    fleet.replace(vec![listed("agent-ada", "Ada")]);
    assert!(
        draft.review("Plans", &model, &fleet).is_none(),
        "gone from the list"
    );
    fleet.replace(vec![
        listed("agent-ada", "Ada"),
        listed("agent-lin", "Lin Two"),
    ]);
    assert!(
        draft.review("Plans", &model, &fleet).is_none(),
        "renamed in the list"
    );
    assert_eq!(draft.note(), None, "a stale pick has no reason");
    assert_eq!(draft.params("Plans")["sendId"], "first");
    assert_eq!(draft.invited_count(), "1 Fonso");
    assert!(draft.review("Plans", &model, &unread).is_some());
    fleet.replace(vec![listed("agent-ada", "Ada"), listed("agent-lin", "Lin")]);
    assert!(draft.review("Plans", &model, &fleet).is_some());
}

/// A fresh form with id `id` and the Alfonsos `picked`, in that order.
fn picked(id: &str, picked: &[&str]) -> Draft {
    let mut draft = Draft::new(id.into());
    for agent in picked {
        draft.toggle(agent);
    }
    draft
}

#[test]
fn what_a_press_reviewed_differs_after_any_change_to_the_form_or_the_names_shown() {
    let model = fleet_model(&[("agent-ada", "Ada"), ("agent-lin", "Lin")]);
    let unread = Fleet::default();
    let mut draft = picked("first", &["agent-ada"]);
    let reviewed = draft.review("Plans", &model, &unread).unwrap();
    assert_eq!(draft.review("Plans", &model, &unread).unwrap(), reviewed);
    assert!(draft.still("Plans", &reviewed, &model, &unread));

    // A letter typed and taken back leaves the title as it was, but not the
    // count of changes.
    draft.title_edited();
    draft.title_edited();
    assert!(!draft.still("Plans", &reviewed, &model, &unread));
    assert_ne!(draft.review("Plans", &model, &unread).unwrap(), reviewed);

    let draft = picked("first", &["agent-ada"]);
    assert!(
        draft.still("Plans", &reviewed, &model, &unread),
        "the same form"
    );
    let renamed = fleet_model(&[("agent-ada", "Ada Two"), ("agent-lin", "Lin")]);
    assert!(
        !draft.still("Plans", &reviewed, &renamed, &unread),
        "renamed"
    );
    let gone = fleet_model(&[("agent-lin", "Lin")]);
    assert!(!draft.still("Plans", &reviewed, &gone, &unread), "gone");
    assert!(
        !draft.still("Plans again", &reviewed, &model, &unread),
        "title"
    );
    let mut anyone = picked("first", &["agent-ada"]);
    anyone.pick_policy(true);
    anyone.edits -= 1;
    assert!(!anyone.still("Plans", &reviewed, &model, &unread), "policy");
    let another = picked("second", &["agent-ada"]);
    assert!(
        !another.still("Plans", &reviewed, &model, &unread),
        "send id"
    );
    let both = picked("first", &["agent-ada", "agent-lin"]);
    let reviewed_both = both.review("Plans", &model, &unread).unwrap();
    let swapped = picked("first", &["agent-lin", "agent-ada"]);
    assert!(
        !swapped.still("Plans", &reviewed_both, &model, &unread),
        "the order of the invitees"
    );

    // The fleet's own list, once read, is compared on its own, before the
    // window's Alfonsos are built again from it.
    let mut fleet = Fleet::default();
    fleet.replace(vec![
        listed("agent-ada", "Ada Two"),
        listed("agent-lin", "Lin"),
    ]);
    assert!(!reviewed.named_in(&fleet), "renamed");
    assert!(!draft.still("Plans", &reviewed, &model, &fleet), "renamed");
    fleet.replace(vec![listed("agent-lin", "Lin")]);
    assert!(!reviewed.named_in(&fleet), "gone");
    assert!(!draft.still("Plans", &reviewed, &model, &fleet), "gone");
    fleet.replace(vec![listed("agent-ada", "Ada")]);
    assert!(reviewed.named_in(&fleet), "another Alfonso gone");
    assert!(draft.still("Plans", &reviewed, &model, &fleet));

    // A list read at the press has to stay read.
    let read = draft.review("Plans", &model, &fleet).unwrap();
    assert!(read.named_in(&fleet));
    assert!(!read.named_in(&unread), "the list read at the press went");
    assert!(!draft.still("Plans", &read, &model, &unread));

    let nobody = Draft::new("second".into());
    let alone = nobody.review("Plans", &model, &unread).unwrap();
    assert!(alone.named_in(&unread));
}

/// A creation the room hub turned away before reserving anything, asking
/// for `millis` before another try.
fn not_ready(millis: u64) -> Result<String, NotCreated> {
    Err(NotCreated::NotReady {
        retry_after: Duration::from_millis(millis),
    })
}

// A creation the hub turned away for a wait, twice, keeps the form and its
// send id each time; during each wait no press of any kind offers or
// prepares anything, the wait's end only turns Create on, and the fresh
// press after it offers the same request again.
#[test]
fn a_creation_turned_away_for_a_wait_keeps_its_id_and_offers_nothing_until_the_wait_ends() {
    let model = fleet_model(&[("agent-ada", "Ada"), ("agent-lin", "Lin")]);
    let unread = Fleet::default();
    let mut draft = picked("first", &["agent-lin", "agent-ada"]);
    draft.pick_policy(true);
    let expected = json!({
        "title": "Plans", "join_policy": "open", "sendId": "first",
        "invitees": [{"agent_id": "agent-lin"}, {"agent_id": "agent-ada"}],
    });
    let mut now = Instant::now();
    for (attempt, millis) in [(1, 1_500), (2, 2_000)] {
        let reviewed = draft.review("Plans", &model, &unread).unwrap();
        let Create::Ready { operation, params } = draft.prepare("Plans", Press::Direct) else {
            panic!("attempt {attempt}: the press is eligible");
        };
        assert_eq!(operation.target, "first", "attempt {attempt}");
        assert_eq!(params, expected, "attempt {attempt}");
        let edits = draft.edits();
        draft.sent();
        assert_eq!(
            draft.finished(not_ready(millis), || panic!("the id must be kept"), now),
            None,
            "attempt {attempt}"
        );
        assert_eq!(
            draft.note(),
            Some("Shared rooms aren\u{2019}t ready on this computer yet. Try again in a moment."),
            "attempt {attempt}: the words, exactly"
        );
        assert!(draft.held(), "attempt {attempt}");
        assert_eq!(draft.params("Plans"), expected, "attempt {attempt}");
        assert_eq!(draft.edits(), edits, "attempt {attempt}: the form changed");
        assert!(draft.open() && draft.invited("agent-ada") && draft.invited("agent-lin"));
        let wait = Duration::from_millis(millis);
        assert_eq!(draft.wait_left(now), Some(wait), "attempt {attempt}");
        let almost = now + wait - Duration::from_millis(1);
        for at in [now, almost] {
            draft.end_wait(at);
            assert!(draft.held(), "attempt {attempt}: on before the wait's end");
            for press in [Press::Direct, Press::Assistive] {
                assert!(
                    matches!(draft.prepare("Plans", press), Create::Ignore),
                    "attempt {attempt}: {press:?} during the wait"
                );
            }
            assert!(draft.review("Plans", &model, &unread).is_none());
            assert!(!draft.still("Plans", &reviewed, &model, &unread));
            assert_eq!(draft.note(), Some(NOT_READY), "attempt {attempt}");
        }
        assert_eq!(
            draft.wait_left(almost),
            Some(Duration::from_millis(1)),
            "attempt {attempt}"
        );
        now += wait;
        assert_eq!(draft.wait_left(now), Some(Duration::ZERO));
        draft.end_wait(now);
        assert!(!draft.held(), "attempt {attempt}: still off after the wait");
        assert_eq!(draft.wait_left(now), None, "attempt {attempt}");
        assert_eq!(
            draft.review("Plans", &model, &unread),
            Some(reviewed),
            "attempt {attempt}: the same request is offered again"
        );
        now += Duration::from_secs(1);
    }
    let Create::Ready { params, .. } = draft.prepare("Plans", Press::Direct) else {
        panic!("the press after the second wait is eligible");
    };
    assert_eq!(params, expected);
    draft.sent();
    assert_eq!(
        draft
            .finished(Ok("new-room".into()), || panic!("no new id"), now)
            .as_deref(),
        Some("new-room")
    );
}

// A wait whose end the clock can't count neither overflows nor ends: Create
// stays off for as long as the form is open, and no wake is asked for.
#[test]
fn a_wait_past_what_the_clock_can_count_keeps_create_off_without_overflowing() {
    let mut draft = Draft::new("first".into());
    draft.sent();
    let now = Instant::now();
    let endless = Err(NotCreated::NotReady {
        retry_after: Duration::MAX,
    });
    assert_eq!(draft.finished(endless, || panic!("no new id"), now), None);
    assert!(draft.held());
    assert_eq!(draft.wait_left(now), None);
    draft.end_wait(now + Duration::from_secs(365 * 24 * 60 * 60));
    assert!(draft.held());
    assert!(matches!(
        draft.prepare("Plans", Press::Direct),
        Create::Ignore
    ));
    assert_eq!(draft.params("Plans")["sendId"], "first");
}
