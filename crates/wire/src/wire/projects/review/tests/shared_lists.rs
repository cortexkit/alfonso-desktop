//! `plugin-picks-packages.json`: one question for several plugins of a
//! review, asked only of a service that says it can.

use std::collections::BTreeMap;

use serde_json::json;
use subc_client_rs::CatalogList;

use super::*;

const OLDER: &str = "the app always says it accepts such a list once the service offers it";
const SET: &str = "@example/skill-plugin-set";

fn recorded() -> Recording {
    recording(
        "plugin-picks-packages.json",
        fixture!("catalog-review-v2/plugin-picks-packages.json"),
        &[
            ("phone-three-new-prepare", Use::Built),
            ("phone-three-new-get", Use::Built),
            (
                "phone-three-new-get-without-accepts",
                Use::DecodeOnly(OLDER),
            ),
            ("phone-three-new-apply", Use::Built),
            ("phone-two-updates-prepare", Use::Built),
            ("phone-two-updates-get", Use::Built),
            (
                "phone-two-updates-get-without-accepts",
                Use::DecodeOnly(OLDER),
            ),
            ("phone-two-updates-apply", Use::Built),
            ("phone-shared-and-single-prepare", Use::Built),
            ("phone-shared-and-single-get", Use::Built),
            (
                "phone-shared-and-single-get-without-accepts",
                Use::DecodeOnly(OLDER),
            ),
            ("phone-shared-and-single-apply", Use::Built),
            ("phone-three-new-split-prepare", Use::Built),
            ("phone-three-new-split-get", Use::Built),
            ("phone-three-new-split-apply", Use::Built),
        ],
    )
}

/// Each list of `review`: its key and the packages it is for.
fn lists(review: &Review) -> Vec<(&str, Vec<&str>)> {
    review
        .picks
        .iter()
        .flat_map(|picks| &picks.sections)
        .map(|pick| {
            let packages = pick.packages.iter().map(|one| one.package.as_str());
            (pick.key.as_str(), packages.collect())
        })
        .collect()
}

#[test]
fn one_question_for_several_plugins_replays_and_its_answer_goes_out_once() {
    let recording = recorded();
    let (alpha, beta, gamma) = (
        "@example/plugin-alpha",
        "@example/plugin-beta",
        "@example/plugin-gamma",
    );
    let (ada, grace) = ("agent_0000000000000001", "agent_0000000000000002");
    let add = Change::Add {
        name: SET,
        version: "1.0.0",
    };
    let update = Change::Update {
        name: SET,
        version: "2.0.0",
    };
    let cases = [
        (
            "phone-three-new",
            add,
            true,
            vec![("alfonsos", vec![alpha, beta, gamma])],
            vec![("alfonsos", ada)],
        ),
        (
            "phone-two-updates",
            update,
            true,
            vec![("alfonsos", vec![alpha, beta])],
            vec![("alfonsos", ada)],
        ),
        (
            "phone-shared-and-single",
            update,
            true,
            vec![("alfonsos", vec![alpha, beta]), ("alfonsos-2", vec![gamma])],
            vec![("alfonsos", ada), ("alfonsos-2", grace)],
        ),
        (
            "phone-three-new-split",
            add,
            false,
            vec![
                ("alfonsos", vec![alpha]),
                ("alfonsos-2", vec![beta]),
                ("alfonsos-3", vec![gamma]),
            ],
            vec![
                ("alfonsos", ada),
                ("alfonsos-2", grace),
                ("alfonsos-3", ada),
            ],
        ),
    ];
    for (case, change, shared, expected, answer) in cases {
        let asked = |request: Request| {
            if shared {
                accepting_shared_lists(request)
            } else {
                request
            }
        };
        let name = format!("{case}-prepare");
        let sent = recording.sent(&name, &asked(prepare(change, None)));
        let review = read(&name, review_reply(Op::CatalogReviewPrepare, sent));
        assert_eq!(lists(&review), expected, "{case}");
        let name = format!("{case}-get");
        let sent = recording.sent(&name, &asked(get(&review.review_id)));
        assert_eq!(
            read(&name, review_reply(Op::CatalogReviewGet, sent)),
            review
        );
        if shared {
            let name = format!("{case}-get-without-accepts");
            assert!(matches!(
                review_reply(Op::CatalogReviewGet, recording.decode_only(&name)),
                Reply::Refused(Refusal::Code(Code::Unrecognized(code)))
                    if code == "review_requires_newer_app"
            ));
        }
        let selections: BTreeMap<String, Vec<String>> = answer
            .into_iter()
            .map(|(list, id)| (list.to_owned(), vec![id.to_owned()]))
            .collect();
        let name = format!("{case}-apply");
        let sent = recording.sent(
            &name,
            &apply(
                &review.review_id,
                &review.review_digest,
                case,
                Some(&selections),
            ),
        );
        read(&name, apply_reply(sent));
    }
    recording.done();
}

/// Only preparing and reading a review say what the app accepts. Everything
/// else goes out as before, also to a service that offers the feature.
#[test]
fn only_a_prepare_and_a_read_say_what_the_app_accepts() {
    let review = ReviewId::try_from("<review-1>".to_owned()).unwrap();
    let digest = ReviewDigest::try_from("<review-digest-1>".to_owned()).unwrap();
    for request in [
        compare(&review, SET),
        apply(&review, &digest, "key", None),
        status("key"),
    ] {
        assert_eq!(accepting_shared_lists(request.clone()), request);
    }
}

#[test]
fn the_feature_is_offered_only_where_agents_and_projects_advertises_it() {
    let catalog = |module: &str, provides: &[&str]| -> CatalogList {
        serde_json::from_value(json!({
            "generation": 1,
            "modules": [{
                "module_id": module, "ready": true, "roles": [], "control_ops": [],
                "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
            }],
        }))
        .unwrap()
    };
    let feature = "catalog-review-picks-packages/v1";
    assert!(shared_lists_served(&catalog(
        "entorhinal",
        &["x/v1", feature]
    )));
    assert!(!shared_lists_served(&catalog("entorhinal", &["x/v1"])));
    assert!(!shared_lists_served(&catalog("plexus", &[feature])));
}

/// A list says which packages it is for in one of two ways. One that uses
/// neither or both, or names several badly, reads as being for none, so the
/// review still shows and the list can't be offered.
#[test]
fn a_list_that_names_its_packages_badly_is_for_none() {
    let recording = recorded();
    let whole: Value = serde_json::from_slice(
        &recording
            .sent(
                "phone-three-new-prepare",
                &accepting_shared_lists(prepare(
                    Change::Add {
                        name: SET,
                        version: "1.0.0",
                    },
                    None,
                )),
            )
            .unwrap(),
    )
    .unwrap();
    let one =
        |at: usize| json!({"package": format!("@example/plugin-{at:02}"), "version": "1.0.0"});
    let many = move |count: usize| Value::from((0..count).map(one).collect::<Vec<_>>());
    type Edit = Box<dyn Fn(&mut Value)>;
    let edits: Vec<(&str, bool, Edit)> = vec![
        (
            "two",
            true,
            Box::new(move |list| list["packages"] = many(2)),
        ),
        (
            "sixteen",
            true,
            Box::new(move |list| list["packages"] = many(16)),
        ),
        (
            "one",
            false,
            Box::new(move |list| list["packages"] = many(1)),
        ),
        (
            "seventeen",
            false,
            Box::new(move |list| list["packages"] = many(17)),
        ),
        (
            "out of order",
            false,
            Box::new(move |list| list["packages"] = json!([one(2), one(1)])),
        ),
        (
            "one twice",
            false,
            Box::new(move |list| list["packages"] = json!([one(1), one(1)])),
        ),
        (
            "both forms",
            false,
            Box::new(|list| {
                list["package"] = json!("@example/plugin-alpha");
                list["version"] = json!("1.0.0");
            }),
        ),
        (
            "neither form",
            false,
            Box::new(|list| {
                list.as_object_mut().unwrap().remove("packages");
            }),
        ),
        (
            "a package without its version",
            false,
            Box::new(|list| {
                list.as_object_mut().unwrap().remove("packages");
                list["package"] = json!("@example/plugin-alpha");
            }),
        ),
    ];
    for (case, reads, edit) in edits {
        let mut json = whole.clone();
        edit(&mut json["result"]["picks"]["sections"][0]);
        let bytes = serde_json::to_vec(&json).unwrap();
        let review = read(case, review_reply(Op::CatalogReviewPrepare, Ok(bytes)));
        assert_eq!(!lists(&review)[0].1.is_empty(), reads, "{case}");
    }
}
