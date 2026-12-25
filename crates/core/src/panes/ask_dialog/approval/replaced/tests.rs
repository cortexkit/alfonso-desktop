use super::*;
use crate::wire::consent::{self, Card, Item, Update};
use serde_json::{Value, json};

const STUDIO: &str = "studio";

fn sample() -> Value {
    serde_json::from_str(fixture!("config-plan-waiting-v1-pretag/replaced-card.json")).unwrap()
}

/// What the watch sent, one item at a time, as the app reads it.
fn watched() -> Vec<Card> {
    sample()["open_page"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(
            |item| match consent::item(&serde_json::to_vec(item).unwrap()).unwrap() {
                Item::Changed { card, .. } => *card,
                other => panic!("{other:?}"),
            },
        )
        .collect()
}

fn apply(approvals: &mut Approvals, computer: Option<&str>, update: Update) {
    match computer {
        Some(at) => approvals.apply_there(at, update),
        None => approvals.apply(update),
    };
}

fn changed(approvals: &mut Approvals, computer: Option<&str>, card: &Card) {
    apply(approvals, computer, Update::Changed(Box::new(card.clone())));
}

fn page<'a>(id: &'a str, computer: Option<&'a str>) -> Page<'a> {
    Page {
        id,
        computer,
        answer: Answer::None,
        since: None,
        told: false,
    }
}

fn goes(id: &str) -> Next {
    Next::Goes(id.to_owned())
}

/// The recorded watch, on this computer and on a paired one: the page waits
/// quietly while there is no card, then goes over, twice in a row.
#[test]
fn the_page_follows_a_request_that_changes_twice() {
    let sent = watched();
    let ids: Vec<_> = sent
        .iter()
        .map(|card| (card.id.as_str(), card.state.as_str()))
        .collect();
    assert_eq!(
        ids,
        [
            ("el_1", "pending"),
            ("el_1", "withdrawn"),
            ("el_2", "pending"),
            ("el_2", "withdrawn"),
            ("el_3", "pending"),
        ]
    );
    for computer in [None, Some(STUDIO)] {
        let now = Instant::now();
        let mut approvals = Approvals::default();
        let mut follow = |at: usize, open: &str| {
            changed(&mut approvals, computer, &sent[at]);
            next(&page(open, computer), &approvals, now)
        };
        assert_eq!(follow(0, "el_1"), Next::Listed);
        assert_eq!(follow(1, "el_1"), Next::Waits(Some(now + WAIT)));
        assert_eq!(follow(2, "el_1"), goes("el_2"));
        assert_eq!(follow(3, "el_2"), Next::Waits(Some(now + WAIT)));
        assert_eq!(follow(4, "el_2"), goes("el_3"));
        // A page that missed the card between goes straight to the newest.
        assert_eq!(next(&page("el_1", computer), &approvals, now), goes("el_3"));
    }
}

/// The recorded list read alone, after a connection was lost, is enough.
#[test]
fn a_list_read_takes_the_page_over_too() {
    let list = serde_json::to_vec(&sample()["list_now"]["reply"]).unwrap();
    let (cards, _, unreadable) = consent::page(&list).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    for computer in [None, Some(STUDIO)] {
        let now = Instant::now();
        let mut approvals = Approvals::default();
        changed(&mut approvals, computer, &watched()[0]);
        apply(&mut approvals, computer, Update::All(cards.clone()));
        assert_eq!(next(&page("el_1", computer), &approvals, now), goes("el_3"));
        assert_eq!(approvals.cards.keys().collect::<Vec<_>>(), ["el_3"]);
    }
}

/// Without a new card the page speaks after the second, and still goes over
/// to one that comes later.
#[test]
fn the_page_speaks_after_the_second_and_still_takes_a_late_card() {
    let sent = watched();
    let start = Instant::now();
    let mut approvals = Approvals::default();
    changed(&mut approvals, None, &sent[0]);
    changed(&mut approvals, None, &sent[1]);
    let waiting = Page {
        since: Some(start),
        ..page("el_1", None)
    };
    let just_before = start + WAIT - Duration::from_millis(1);
    assert_eq!(
        next(&waiting, &approvals, just_before),
        Next::Waits(Some(start + WAIT))
    );
    assert_eq!(next(&waiting, &approvals, start + WAIT), Next::Over);
    let told = Page {
        told: true,
        ..waiting
    };
    let later = start + Duration::from_secs(60);
    assert_eq!(next(&told, &approvals, later), Next::Over);
    changed(&mut approvals, None, &sent[2]);
    assert_eq!(next(&told, &approvals, later), goes("el_2"));
}

/// Two computers can give their cards the same ids. A card of one never
/// takes the place of a card of the other.
#[test]
fn a_card_of_another_computer_never_takes_the_place() {
    let sent = watched();
    let now = Instant::now();
    for (open_on, comes_on) in [(None, Some(STUDIO)), (Some(STUDIO), None)] {
        let mut approvals = Approvals::default();
        changed(&mut approvals, open_on, &sent[0]);
        changed(&mut approvals, open_on, &sent[1]);
        changed(&mut approvals, comes_on, &sent[2]);
        let open = Page {
            since: Some(now),
            ..page("el_1", open_on)
        };
        assert_eq!(
            next(&open, &approvals, now),
            Next::Waits(Some(now + WAIT)),
            "{open_on:?}"
        );
        assert_eq!(next(&open, &approvals, now + WAIT), Next::Over);
    }
}

/// A card that was answered elsewhere, or left the list for a reason nobody
/// gave, says so at once: only a withdrawn one may have grown.
#[test]
fn only_a_withdrawn_card_waits_for_another() {
    let sent = watched();
    let now = Instant::now();
    let mut answered = sent[1].clone();
    answered.state = "answered".into();
    for update in [
        Update::Changed(Box::new(answered)),
        Update::Removed("el_1".into()),
        Update::All(Vec::new()),
    ] {
        let mut approvals = Approvals::default();
        changed(&mut approvals, None, &sent[0]);
        approvals.apply(update);
        assert_eq!(next(&page("el_1", None), &approvals, now), Next::Over);
    }
}

/// The person's own answer keeps the page on the old card: until its reply is
/// back, and for good when the reply was lost. An answer that the service
/// says came too late lets the page go over, and the line says so.
#[test]
fn an_answer_on_its_way_stays_the_old_cards() {
    let sent = watched();
    let now = Instant::now();
    let mut approvals = Approvals::default();
    changed(&mut approvals, None, &sent[0]);
    changed(&mut approvals, None, &sent[1]);
    changed(&mut approvals, None, &sent[2]);
    let with = |answer| {
        let page = Page {
            answer,
            ..page("el_1", None)
        };
        next(&page, &approvals, now)
    };
    assert_eq!(with(Answer::OnItsWay), Next::Waits(None));
    assert_eq!(with(Answer::Unsure), Next::Over);
    assert_eq!(with(Answer::TooLate), goes("el_2"));

    let refusal = json!({"result": {
        "ok": false, "code": "conflict", "message": "",
        "elicitation": sample()["first_card_now"]["reply"]["result"],
    }});
    let consent::AnswerDelivery::Settled(ended) =
        consent::classified_answer(&serde_json::to_vec(&refusal).unwrap())
    else {
        panic!("a refusal of a withdrawn card settles it")
    };
    let told = super::super::outcome(Ok(ended)).dialog.unwrap_err();
    assert_eq!(Answer::read(Some(&told)), Answer::TooLate);
    assert_eq!(Answer::read(None), Answer::None);
    assert_eq!(
        Answer::read(Some(&Refused {
            closed: true,
            ..Refused::new(crate::panes::ask_dialog::NO_LONGER_WAITING)
        })),
        Answer::Unsure
    );
    let not_taken = Refused::new(super::super::sheet::NOT_ANSWERED);
    assert_eq!(Answer::read(Some(&not_taken)), Answer::None);

    assert_eq!(line(Answer::None, None), CHANGED);
    assert_eq!(line(Answer::None, Some(CHANGED)), CHANGED);
    assert_eq!(line(Answer::TooLate, None), CHANGED_BEFORE_ANSWER);
    // It changed again before the person had read that.
    assert_eq!(
        line(Answer::None, Some(CHANGED_BEFORE_ANSWER)),
        CHANGED_BEFORE_ANSWER
    );
}
