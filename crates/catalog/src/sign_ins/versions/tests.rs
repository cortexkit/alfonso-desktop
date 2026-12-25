use std::time::Instant;

use super::*;
use crate::gate::{Gate, Press};

/// When Laptop, Studio and Office made their values: 14 Dec 2026 at 10:42,
/// 16 Dec 2026 at 17:06 and 17 Dec 2026 at 08:28, UTC.
const LAPTOP_AT: i64 = 1_797_244_920_000;
const STUDIO_AT: i64 = 1_797_440_760_000;
const OFFICE_AT: i64 = 1_797_496_080_000;

fn candidate(id: char, version: u64, owner: char, at: i64, in_use: bool) -> Candidate {
    Candidate {
        item_id: id.to_string().repeat(32),
        version,
        owner: owner.to_string().repeat(32),
        created_at_ms: at,
        in_use,
    }
}

fn names(owner: &str) -> Option<String> {
    match owner.chars().next()? {
        'a' => Some("Laptop".into()),
        'b' => Some("Studio".into()),
        'd' => Some("Office".into()),
        _ => None,
    }
}

fn subject() -> Subject {
    Subject {
        id: "credential:apikey:deepseek:work".into(),
        name: "DeepSeek \u{b7} work".into(),
        noun: Noun::Key,
        uses: vec!["AI models", "Search"],
    }
}

fn two() -> Vec<Candidate> {
    vec![
        candidate('1', 1, 'a', LAPTOP_AT, true),
        candidate('2', 1, 'b', STUDIO_AT, false),
    ]
}

fn face(chooser: &Chooser) -> Face {
    chooser.face(&names, Zone::Utc)
}

fn words(runs: &[Run]) -> String {
    runs.iter()
        .map(|run| {
            if run.bold {
                format!("**{}**", run.words)
            } else {
                run.words.clone()
            }
        })
        .collect()
}

#[test]
fn nothing_is_chosen_when_it_opens_and_each_value_shows_its_computer_and_time() {
    let chooser = Chooser::open(subject(), &two()).unwrap();
    let face = face(&chooser);
    assert_eq!(face.title, "Choose a version of DeepSeek \u{b7} work");
    assert_eq!(face.notice, None);
    assert_eq!(
        face.lead,
        "These keys have the same name but different values."
    );
    let shown: Vec<_> = face
        .choices
        .iter()
        .map(|choice| {
            (
                choice.computer.as_str(),
                choice.created.as_str(),
                choice.in_use,
                choice.picked,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Laptop", "Created 14 Dec 2026 at 10:42", true, false),
            ("Studio", "Created 16 Dec 2026 at 17:06", false, false),
        ]
    );
    assert_eq!(
        words(&face.summary),
        "Your computers will keep one version and remove the others."
    );
    assert_eq!(
        face.note,
        "Offline computers will switch when they next sync. This key is used for both AI models and Search."
    );
    assert_eq!(face.keep, KEEP_SELECTED);
    assert!(!face.can_keep && face.can_pick);
    assert_eq!(chooser.operation(&face), None);
    assert_eq!(chooser.request(&face), None);
    assert!(Chooser::open(subject(), &two()[..1]).is_none());
}

#[test]
fn choosing_names_the_kept_and_removed_computers_and_keeps_exactly_the_listed_set() {
    let mut chooser = Chooser::open(subject(), &two()).unwrap();
    let studio = two()[1].item();
    assert!(chooser.pick(&studio, &names, Zone::Utc));
    let face = face(&chooser);
    assert_eq!(
        words(&face.summary),
        "Keep the version from **Studio** on all computers and remove the one from **Laptop**."
    );
    assert_eq!(face.keep, "Keep version from Studio");
    assert!(face.can_keep);
    assert_eq!(
        chooser.operation(&face),
        Some(Operation {
            kind: RESOLVE,
            target: "credential:apikey:deepseek:work".into(),
            choice: "Keep version from Studio".into(),
        })
    );
    let (_, _, body) = chooser.request(&face).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({"method": "sync.resolve", "params": {
            "id": "credential:apikey:deepseek:work",
            "keep": "2".repeat(32),
            "candidates": [
                {"item_id": "1".repeat(32), "version": 1},
                {"item_id": "2".repeat(32), "version": 1},
            ],
        }})
    );
    // A value that isn't listed can't be chosen.
    assert!(!chooser.pick(&candidate('9', 1, 'a', 0, false).item(), &names, Zone::Utc));
}

#[test]
fn two_values_from_one_computer_are_told_apart_by_their_day_then_their_time() {
    let mut same = two();
    same[0].owner = "b".repeat(32);
    let mut chooser = Chooser::open(subject(), &same).unwrap();
    assert!(chooser.pick(&same[1].item(), &names, Zone::Utc));
    let face = face(&chooser);
    assert_eq!(face.choices[0].computer, "Studio");
    assert_eq!(face.choices[1].computer, "Studio");
    assert_eq!(
        words(&face.summary),
        "Keep the version from **16 Dec** on all computers and remove the one from **14 Dec**."
    );
    assert_eq!(face.keep, "Keep 16 Dec version");

    // The same day: the time tells them apart.
    same[0].created_at_ms = STUDIO_AT - 3_600_000;
    let mut chooser = Chooser::open(subject(), &same).unwrap();
    assert!(chooser.pick(&same[0].item(), &names, Zone::Utc));
    assert_eq!(face_of(&chooser).keep, "Keep 16 Dec at 16:06 version");
}

fn face_of(chooser: &Chooser) -> Face {
    face(chooser)
}

fn input(gate: &mut Gate, press: Press, now: Instant) -> Input<'_> {
    Input { gate, press, now }
}

/// Keep pressed on the chooser as it reads now, with the listing `listed`.
fn keep(
    chooser: &mut Chooser,
    listed: &[Candidate],
    gate: &mut Gate,
    press: Press,
    now: Instant,
) -> Option<Request> {
    let drawn = face(chooser);
    chooser.keep(
        Some(listed),
        &names,
        Zone::Utc,
        &drawn,
        input(gate, press, now),
    )
}

#[test]
fn values_that_read_alike_cannot_be_chosen_between() {
    let mut alike = two();
    alike[0].owner = "b".repeat(32);
    alike[0].created_at_ms = STUDIO_AT;
    let mut chooser = Chooser::open(subject(), &alike).unwrap();
    assert!(!chooser.pick(&alike[1].item(), &names, Zone::Utc));
    let face = face(&chooser);
    assert!(!face.can_pick && !face.can_keep);
    assert_eq!(face.notice.as_deref(), Some(CHANGED));
    assert_eq!(chooser.request(&face), None);
    // A chosen value stops counting once its computer's name makes two
    // read alike.
    let mut chooser = Chooser::open(subject(), &two()).unwrap();
    assert!(chooser.pick(&two()[1].item(), &names, Zone::Utc));
    let one_name = |_: &str| Some("Studio".to_owned());
    let mut both_now = two();
    both_now[0].created_at_ms = STUDIO_AT;
    assert_eq!(chooser.refresh(Some(&both_now)), Refresh::Same);
    let face = chooser.face(&one_name, Zone::Utc);
    assert!(!face.can_keep);
    assert!(face.choices.iter().all(|choice| !choice.picked));
}

#[test]
fn an_edit_in_place_or_a_new_value_resets_the_choice_and_says_so() {
    let mut chooser = Chooser::open(subject(), &two()).unwrap();
    assert!(chooser.pick(&two()[1].item(), &names, Zone::Utc));
    // Which value is served here moves: the set is the same, so the choice
    // stands.
    let mut moved = two();
    moved[0].in_use = false;
    moved[1].in_use = true;
    assert_eq!(chooser.refresh(Some(&moved)), Refresh::Same);
    assert!(face(&chooser).can_keep);
    assert!(face(&chooser).choices[1].in_use);

    // Studio's value edited in place: the same id, owner and time, a
    // raised version.
    let mut edited = moved.clone();
    edited[1].version = 2;
    assert_eq!(chooser.refresh(Some(&edited)), Refresh::Changed);
    let face = face(&chooser);
    assert_eq!(face.notice.as_deref(), Some(CHANGED));
    assert!(!face.can_keep);
    assert!(face.choices.iter().all(|choice| !choice.picked));
    assert_eq!(face.choices[1].item.version, 2);

    // A third computer's value arrives.
    assert!(chooser.pick(&edited[1].item(), &names, Zone::Utc));
    let mut three = edited.clone();
    three.push(candidate('5', 1, 'd', OFFICE_AT, false));
    assert_eq!(chooser.refresh(Some(&three)), Refresh::Changed);
    let face_three = face_of(&chooser);
    assert_eq!(face_three.choices.len(), 3);
    assert_eq!(face_three.choices[2].computer, "Office");
    assert_eq!(
        face_three.choices[2].created,
        "Created 17 Dec 2026 at 08:28"
    );
    assert!(chooser.pick(&three[2].item(), &names, Zone::Utc));
    assert_eq!(
        words(&face_of(&chooser).summary),
        "Keep the version from **Office** on all computers and remove the others."
    );
    // Nothing left to choose.
    assert_eq!(chooser.refresh(None), Refresh::Gone);
    assert_eq!(chooser.refresh(Some(&three[..1])), Refresh::Gone);
}

#[test]
fn keep_sends_once_only_through_the_gate_and_only_over_the_listed_set() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let mut chooser = Chooser::open(subject(), &two()).unwrap();
    // Nothing chosen: nothing to send.
    assert!(keep(&mut chooser, &two(), &mut gate, Press::Direct, now).is_none());
    assert!(chooser.pick(&two()[1].item(), &names, Zone::Utc));
    // A press the gate refuses sends nothing.
    assert!(keep(&mut chooser, &two(), &mut gate, Press::Refused, now).is_none());
    // The listing changed since the choice: the press resets it instead.
    let mut edited = two();
    edited[0].version = 3;
    assert!(keep(&mut chooser, &edited, &mut gate, Press::Direct, now).is_none());
    assert_eq!(face(&chooser).notice.as_deref(), Some(CHANGED));
    assert!(!face(&chooser).can_keep);

    assert!(chooser.pick(&edited[1].item(), &names, Zone::Utc));
    let request = keep(&mut chooser, &edited, &mut gate, Press::Direct, now).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&request.2).unwrap();
    assert_eq!(
        body["params"]["candidates"],
        serde_json::json!([
            {"item_id": "1".repeat(32), "version": 3},
            {"item_id": "2".repeat(32), "version": 1},
        ])
    );
    // While it is on its way, nothing else goes and nothing can be chosen.
    assert!(chooser.sending());
    assert!(!face(&chooser).can_keep && !face(&chooser).can_pick);
    assert!(keep(&mut chooser, &edited, &mut gate, Press::Direct, now).is_none());

    // The vault refuses it for a changed set: the choice resets, nothing is
    // sent again by itself.
    let refused = br#"{"result":{"error":{"class":"permanent","code":"not_found","message":"The requested item was not found."}}}"#;
    assert_eq!(chooser.reply(Ok(refused)), Answer::Changed);
    assert!(!chooser.sending());
    assert_eq!(face(&chooser).notice.as_deref(), Some(CHANGED));
    assert!(!face(&chooser).can_keep);

    // Another refusal leaves the choice and says so.
    assert!(chooser.pick(&edited[1].item(), &names, Zone::Utc));
    keep(&mut chooser, &edited, &mut gate, Press::Direct, now).unwrap();
    let other = br#"{"result":{"error":{"code":"store_error"}}}"#;
    assert_eq!(chooser.reply(Ok(other)), Answer::Failed);
    let after = face(&chooser);
    assert!(after.can_keep);
    assert_eq!(after.notice.as_deref(), Some("The vault refused this."));
    keep(&mut chooser, &edited, &mut gate, Press::Direct, now).unwrap();
    assert_eq!(
        chooser.reply(Ok(br#"{"result":{"status":"resolved"}}"#)),
        Answer::Kept
    );
}

#[test]
fn a_secret_and_a_sign_in_say_what_they_are_and_an_unnamed_computer_is_another() {
    let secret = Subject {
        id: "secret:github".into(),
        name: "github".into(),
        noun: Noun::Secret,
        uses: Vec::new(),
    };
    let mut candidates = two();
    candidates[1].owner = "f".repeat(32);
    let mut chooser = Chooser::open(secret, &candidates).unwrap();
    assert!(chooser.pick(&candidates[1].item(), &names, Zone::Utc));
    let face = face(&chooser);
    assert_eq!(
        face.lead,
        "These secrets have the same name but different values."
    );
    assert_eq!(face.note, OFFLINE);
    assert_eq!(face.choices[1].computer, UNNAMED);
    assert_eq!(face.keep, format!("Keep version from {UNNAMED}"));
    let sign_in = Subject {
        noun: Noun::SignIn,
        uses: vec!["AI models", "Search", "Voice & media"],
        ..subject()
    };
    let face = Chooser::open(sign_in, &two())
        .unwrap()
        .face(&names, Zone::Utc);
    assert_eq!(
        face.note,
        "Offline computers will switch when they next sync. This sign-in is used for AI models, Search and Voice & media."
    );
}

#[test]
fn keep_sends_only_the_review_that_was_drawn_for_the_press() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let mut chooser = Chooser::open(subject(), &two()).unwrap();
    assert!(chooser.pick(&two()[1].item(), &names, Zone::Utc));
    let drawn = face(&chooser);
    assert_eq!(drawn.keep, "Keep version from Studio");
    // The two computers swap names after the press was drawn: the chooser
    // now reads "Keep version from Laptop" for the same value, so the press
    // drawn for Studio sends nothing.
    let swapped = |owner: &str| match owner.chars().next()? {
        'a' => Some("Studio".to_owned()),
        'b' => Some("Laptop".to_owned()),
        _ => None,
    };
    assert!(
        chooser
            .keep(
                Some(&two()),
                &swapped,
                Zone::Utc,
                &drawn,
                input(&mut gate, Press::Direct, now)
            )
            .is_none()
    );
    assert!(!chooser.sending());
    // A fresh press after the names swap sends sync.resolve with the new wording.
    let redrawn = chooser.face(&swapped, Zone::Utc);
    assert_eq!(redrawn.keep, "Keep version from Laptop");
    let (_, _, body) = chooser
        .keep(
            Some(&two()),
            &swapped,
            Zone::Utc,
            &redrawn,
            input(&mut gate, Press::Direct, now),
        )
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["params"]["keep"], "2".repeat(32));
}
