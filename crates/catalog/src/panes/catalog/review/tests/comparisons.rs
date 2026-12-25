//! Comparing the two archives an update moves a package between: only
//! through the pair the review claims (`compare.json`, `phone.json`), and
//! every way a comparison fails (`states.json` and copies of the recorded
//! answers with one thing changed).

use super::*;
use crate::wire::projects::review::DiffChange;

const HELLO: &str = "@example/hello-skill";

/// The hello-skill update review with its comparison open, and its read.
fn opened_hello() -> (Reviewed, Asked) {
    let mut reviewed = reviewed("compare.json", "prepare-update");
    let asked = reviewed.open_comparison(HELLO).unwrap();
    (reviewed, asked)
}

/// A comparison like the recorded one, with `change` made to it first.
fn comparison_with(change: impl FnOnce(&mut Value)) -> Reply<Comparison> {
    let mut json = answer("compare.json", "compare");
    change(&mut json["result"]);
    compare_reply(Ok(serde_json::to_vec(&json).unwrap()))
}

/// Checks that `reviewed` ended with `why`, even once the comparison is
/// closed.
fn assert_ended(mut reviewed: Reviewed, why: Invalid, words: &str) {
    assert_eq!(reviewed.invalid(), Some(&why));
    assert_eq!(why.words(), words);
    assert_eq!(applies(&reviewed), 0);
    reviewed.close_comparison(HELLO);
    assert_eq!(applies(&reviewed), 0);
    assert_eq!(reviewed.open_comparison(HELLO), None);
    assert_eq!(reviewed.retry_comparison(HELLO), None);
}

#[test]
fn an_update_compares_only_the_archive_pair_its_review_claims() {
    let mut reviewed = reviewed("compare.json", "prepare-update");
    assert_eq!(reviewed.assessment().blockers, []);
    let pair = &reviewed.assessment().comparable;
    assert_eq!(pair.len(), 1);
    assert_eq!(
        (
            pair[0].package.as_str(),
            pair[0].from.version.as_str(),
            pair[0].to.version.as_str()
        ),
        (HELLO, "1.0.0", "2.0.0")
    );
    // The recording also asks about a package the review doesn't update;
    // the app never asks that.
    assert_eq!(reviewed.open_comparison("@cortexkit/alpha-skill"), None);
    assert_eq!(reviewed.comparison(HELLO), Disclosure::Closed);
    assert_eq!(applies(&reviewed), 1);

    let asked = reviewed.open_comparison(HELLO).unwrap();
    assert_eq!(asked.route, ROUTE);
    assert_eq!(body(&asked.request), request("compare.json", "compare"));
    assert_eq!(reviewed.comparison(HELLO), Disclosure::Loading);
    assert_eq!(applies(&reviewed), 0);
    reviewed.comparison_answered(
        &here(),
        asked.ticket,
        compare_reply(result("compare.json", "compare")),
    );
    let Disclosure::Shown(compared) = reviewed.comparison(HELLO) else {
        panic!("not compared");
    };
    assert_eq!(compared.pair, reviewed.assessment().comparable[0]);
    let files: Vec<_> = compared
        .files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                &file.change,
                file.old_size,
                file.new_size,
            )
        })
        .collect();
    assert_eq!(
        files,
        [("ck.json", &DiffChange::Changed, Some(439), Some(439))]
    );
    assert_eq!((compared.truncated, compared.used_by_total), (false, 0));
    assert_eq!(applies(&reviewed), 1);
    // Read once; opening it again asks nothing.
    reviewed.close_comparison(HELLO);
    assert_eq!(reviewed.open_comparison(HELLO), None);
    assert!(matches!(reviewed.comparison(HELLO), Disclosure::Shown(_)));
}

#[test]
fn board_tidys_update_on_a_phone_compares_its_claimed_pair() {
    let mut reviewed = compared_flow("phone.json", "phone-prepare-board-tidy-update");
    let asked = reviewed
        .open_comparison("@example/flow-board-tidy")
        .unwrap();
    assert_eq!(
        body(&asked.request),
        request("phone.json", "phone-compare-board-tidy-update")
    );
    reviewed.comparison_answered(
        &here(),
        asked.ticket,
        compare_reply(result("phone.json", "phone-compare-board-tidy-update")),
    );
    let Disclosure::Shown(compared) = reviewed.comparison("@example/flow-board-tidy") else {
        panic!("not compared");
    };
    let changes: Vec<_> = compared
        .files
        .iter()
        .map(|file| (file.path.as_str(), &file.change))
        .collect();
    assert_eq!(
        changes,
        [
            ("README.md", &DiffChange::Added),
            ("ck.json", &DiffChange::Changed)
        ]
    );
    assert_eq!(applies(&reviewed), 1);
}

#[test]
fn an_add_or_an_update_with_no_claimed_pair_offers_no_comparison() {
    let mut add = reviewed("cto-pair.json", "prepare-cto");
    assert_eq!(add.assessment().comparable, []);
    assert_eq!(add.open_comparison("@example/flow-board-tidy"), None);

    let mut unpaired = changed("compare.json", "prepare-update", |review| {
        review["update"]["rows"] = json!([]);
    });
    assert_eq!(unpaired.assessment().comparable, []);
    assert_eq!(unpaired.open_comparison(HELLO), None);
}

#[test]
fn a_pair_whose_versions_arent_the_packages_is_never_compared() {
    for (side, version) in [("to", "2.0.1"), ("from", "0.9.0")] {
        let mut reviewed = changed("compare.json", "prepare-update", |review| {
            review["update"]["rows"][0][side]["version"] = json!(version);
        });
        assert_eq!(
            reviewed.assessment().blockers,
            [Blocker::Archives(HELLO.into())]
        );
        assert_eq!(reviewed.assessment().comparable, []);
        assert_eq!(reviewed.open_comparison(HELLO), None);
        assert_eq!(applies(&reviewed), 0);
    }
    let reviewed = changed("compare.json", "prepare-update", |review| {
        let row = review["update"]["rows"][0].clone();
        review["update"]["rows"] = json!([row.clone(), row]);
    });
    assert_eq!(reviewed.assessment().comparable, []);
    assert_eq!(applies(&reviewed), 0);
}

#[test]
fn a_comparison_whose_files_contradict_their_change_ends_the_review() {
    let cases: [fn(&mut Value); 5] = [
        |diff| diff["diff"][0]["change"] = json!("renamed"),
        |diff| diff["diff"][0]["change"] = json!("added"),
        |diff| diff["diff"][0]["change"] = json!("removed"),
        |diff| diff["diff"][0]["new_sha256"] = json!(null),
        |diff| diff["used_by_total"] = json!(0),
    ];
    for (at, change) in cases.into_iter().enumerate() {
        let (mut reviewed, asked) = opened_hello();
        let reply = if at == 4 {
            comparison_with(|diff| {
                diff["used_by"] = json!([{"agent": "Alma"}]);
                change(diff);
            })
        } else {
            comparison_with(change)
        };
        reviewed.comparison_answered(&here(), asked.ticket, reply);
        assert_ended(reviewed, Invalid::Comparison, MISMATCH);
    }
}

#[test]
fn a_comparison_says_truthfully_what_it_left_out() {
    let (mut reviewed, asked) = opened_hello();
    let reply = comparison_with(|diff| {
        diff["truncated"] = json!(true);
        diff["used_by_total"] = json!(12);
        diff["diff"][0].as_object_mut().unwrap().remove("text_diff");
    });
    reviewed.comparison_answered(&here(), asked.ticket, reply);
    let Disclosure::Shown(compared) = reviewed.comparison(HELLO) else {
        panic!("not compared");
    };
    assert_eq!((compared.truncated, compared.used_by_total), (true, 12));
    assert_eq!(compared.files[0].text_diff, None);
}

#[test]
fn a_comparison_over_the_apps_limit_ends_the_review_as_too_large() {
    let (mut reviewed, asked) = opened_hello();
    let oversize = vec![b' '; crate::wire::projects::review::COMPARE_REPLY_MAX + 1];
    reviewed.comparison_answered(&here(), asked.ticket, compare_reply(Ok(oversize)));
    assert_ended(reviewed, Invalid::TooLarge, TOO_LARGE);
}

#[test]
fn a_refused_comparison_ends_the_review_even_once_closed() {
    for (name, case, code, words) in [
        (
            "compare.json",
            "compare-not-in-review",
            Code::NotInReview,
            MISMATCH,
        ),
        (
            "states.json",
            "compare-replaced",
            Code::ReviewReplaced,
            CHANGED,
        ),
        (
            "states.json",
            "compare-expired",
            Code::ReviewExpired,
            EXPIRED,
        ),
    ] {
        let (mut reviewed, asked) = opened_hello();
        reviewed.comparison_answered(&here(), asked.ticket, compare_reply(result(name, case)));
        assert_ended(reviewed, Invalid::Refused(code), words);
    }
}

#[test]
fn a_comparison_with_no_answer_offers_try_again_and_holds_approval_only_while_open() {
    let (mut reviewed, asked) = opened_hello();
    reviewed.comparison_answered(&here(), asked.ticket, no_answer());
    assert_eq!(reviewed.comparison(HELLO), Disclosure::Retry);
    assert_eq!(reviewed.invalid(), None);
    assert_eq!(applies(&reviewed), 0);
    assert_eq!(COMPARE_FAILED, "Couldn\u{2019}t compare these versions.");

    let again = reviewed.retry_comparison(HELLO).unwrap();
    assert_eq!(body(&again.request), request("compare.json", "compare"));
    assert_eq!(applies(&reviewed), 0);
    // The first read's ticket is spent.
    reviewed.comparison_answered(
        &here(),
        asked.ticket,
        compare_reply(result("compare.json", "compare")),
    );
    assert_eq!(reviewed.comparison(HELLO), Disclosure::Loading);

    // Closing lets approval go, and drops the answer to the read that was
    // out.
    reviewed.close_comparison(HELLO);
    assert_eq!(applies(&reviewed), 1);
    reviewed.comparison_answered(
        &here(),
        again.ticket,
        compare_reply(result("compare.json", "compare-not-in-review")),
    );
    assert_eq!((reviewed.invalid(), applies(&reviewed)), (None, 1));
    assert_eq!(reviewed.comparison(HELLO), Disclosure::Closed);
}

#[test]
fn a_comparison_answered_over_another_connection_or_for_another_opening_is_dropped() {
    let (mut reviewed, asked) = opened_hello();
    for answered in [
        Answered {
            route: "workshop".into(),
            opening: OPENING,
        },
        Answered {
            route: ROUTE.into(),
            opening: OPENING + 1,
        },
    ] {
        reviewed.comparison_answered(
            &answered,
            asked.ticket,
            compare_reply(result("states.json", "compare-expired")),
        );
        assert_eq!(reviewed.comparison(HELLO), Disclosure::Loading);
        assert_eq!(reviewed.invalid(), None);
    }
}
