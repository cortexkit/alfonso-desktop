//! A list's note: the line Fonsos and Projects adds under a list's label,
//! replayed on the synthetic Linear update of `plugin-update-picks-note.json`,
//! and on copies of it whose label or note isn't plain text.

use super::*;
use crate::wire::projects::review::apply_reply;

const FILE: &str = "plugin-update-picks-note.json";
const PREPARE: &str = "phone-plugin-update-picks-note-prepare";
const NOTE: &str = "Fonsos that already use it keep their access.";

#[test]
fn the_recorded_note_stands_under_its_list_and_the_approval_is_as_recorded() {
    let mut reviewed = reviewed(FILE, PREPARE);
    assert_eq!(reviewed.assessment().blockers, []);
    let lists = picks::shown(&reviewed.assessment().picks, reviewed.picked());
    let section = &lists[0].sections[0];
    assert_eq!(
        (section.label, section.note),
        ("Give more Fonsos access to Linear?", Some(NOTE))
    );
    assert!(reviewed.toggle_pick("alfonsos", "agent_0000000000000001"));
    let sent = reviewed
        .approval()
        .unwrap()
        .request("phone-plugin-update-picks-note");
    assert_eq!(
        body(&sent),
        request(FILE, "phone-plugin-update-picks-note-apply")
    );
    let Reply::Read(applied) = apply_reply(result(FILE, "phone-plugin-update-picks-note-apply"))
    else {
        panic!("the recorded apply was not accepted")
    };
    assert_eq!(applied.generation, 8);
    // Service Connections reads back exactly what was picked.
    let status = answer(FILE, "phone-plugin-update-picks-note-plexus-card-status");
    assert_eq!(
        status["result"]["selections"]["plexus"],
        json!({"alfonsos": ["agent_0000000000000001"]})
    );
}

#[test]
fn a_list_whose_label_or_note_isnt_plain_text_is_never_offered() {
    let section = |edit: &dyn Fn(&mut Value)| {
        changed(FILE, PREPARE, |review| {
            edit(&mut review["picks"]["sections"][0])
        })
    };
    let unplain = [
        '\n', '\u{7}', '\u{2028}', '\u{2029}', '\u{61c}', '\u{200e}', '\u{202e}', '\u{2067}',
    ];
    for ch in unplain {
        for member in ["label", "note"] {
            let reviewed = section(&|list| list[member] = json!(format!("Keep{ch}access")));
            assert!(
                blocked(&reviewed, &Blocker::Choice("alfonsos".into())),
                "{member} with {ch:?}: {:?}",
                reviewed.assessment().blockers
            );
            assert!(
                reviewed.assessment().picks.is_empty(),
                "{member} with {ch:?}"
            );
            assert_eq!(applies(&reviewed), 0, "{member} with {ch:?}");
        }
    }
    // A note with nothing visible would stand there empty.
    let blank = section(&|list| list["note"] = json!(" \u{200b} "));
    assert!(blocked(&blank, &Blocker::Choice("alfonsos".into())));
    // Without a note, the list is as before.
    let bare = section(&|list| {
        list.as_object_mut().unwrap().remove("note");
    });
    assert_eq!(bare.assessment().blockers, []);
    let lists = picks::shown(&bare.assessment().picks, bare.picked());
    assert_eq!(lists[0].sections[0].note, None);
}

#[test]
fn a_note_that_isnt_text_makes_the_review_unreadable() {
    let mut json = answer(FILE, PREPARE);
    json["result"]["picks"]["sections"][0]["note"] = json!(7);
    assert!(matches!(
        review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&json).unwrap())
        ),
        Reply::Unreadable(Failure::Malformed(_))
    ));
}

/// Fonsos whose access an update ends start picked. The person can take one
/// out, and the approval names only who is picked then. Opening the review
/// anew starts from its own list again.
#[test]
fn fonsos_an_update_starts_with_are_picked_until_the_person_changes_them() {
    let all: Vec<String> = (1..=3).map(|at| format!("agent_{at:016}")).collect();
    let starting = |ids: Value| {
        changed(FILE, PREPARE, |review| {
            let list = &mut review["picks"]["sections"][0];
            list["options"] = all
                .iter()
                .zip(["Ada", "Sam", "Juniper"])
                .map(|(id, label)| json!({"id": id, "label": label}))
                .collect();
            list["max"] = json!(3);
            list["preselected"] = ids;
        })
    };

    let mut review = starting(json!([all[0], all[1]]));
    assert_eq!(review.assessment().blockers, []);
    assert_eq!(review.picked()["alfonsos"], all[..2]);
    let lists = picks::shown(&review.assessment().picks, review.picked());
    let ticked: Vec<bool> = lists[0].sections[0]
        .options
        .iter()
        .map(|option| option.picked)
        .collect();
    assert_eq!(ticked[..2], [true, true]);
    assert!(ticked[2..].iter().all(|picked| !picked));
    assert!(review.toggle_pick("alfonsos", &all[0]));
    let sent = review.approval().unwrap().request("start-picked");
    let sent: Value = serde_json::from_str(&body(&sent)).unwrap();
    assert_eq!(sent["params"]["selections"]["alfonsos"], json!([all[1]]));
    assert_eq!(starting(json!([all[0]])).picked()["alfonsos"], all[..1]);

    for wrong in [
        json!([]),
        json!(["agent_not_listed"]),
        json!([all[0], all[0]]),
        json!([all[1], all[0]]),
    ] {
        let review = starting(wrong.clone());
        assert!(
            blocked(&review, &Blocker::Choice("alfonsos".into())),
            "{wrong}"
        );
        assert!(review.picked().is_empty(), "{wrong}");
    }
}

/// The same with recorded reviews of an update that ends every Fonso's
/// access: the ones that had it start picked, when the review is made and
/// when it is read back.
#[test]
fn recorded_updates_start_with_the_fonsos_that_had_access() {
    const RECORDED: &str = "plugin-update-picks-preselected.json";
    let [ada, other_ada, sam] = [2, 1, 3].map(|at| format!("agent_{at:016}"));
    for (name, had) in [
        ("one_of_three", vec![ada.clone()]),
        ("all_three", vec![ada, other_ada, sam]),
        ("not_accepted", vec![]),
    ] {
        let case = |step: &str| format!("phone-plugin-update-picks-preselected-{name}-{step}");
        let prepare = case("prepare");
        let read_back = decoded(&answer(RECORDED, &case("get")));
        for review in [
            reviewed(RECORDED, &prepare),
            Reviewed::new(opened(RECORDED, &prepare), &here(), read_back),
        ] {
            assert_eq!(review.assessment().blockers, [], "{name}");
            let picked = review.picked().get("alfonsos").cloned().unwrap_or_default();
            assert_eq!(picked, had, "{name}");
        }
    }
}
