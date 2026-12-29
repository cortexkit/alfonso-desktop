//! One question for several plugins of a review, on the recorded reviews of
//! `plugin-picks-packages.json`, and the updates of
//! `update-removed-and-github.json` that drop or move a package.

use super::super::picks;
use super::super::present::{Block, blocks};
use super::*;
use crate::wire::projects::review::PackageRef;

const FILE: &str = "plugin-picks-packages.json";
const ADA: &str = "agent_0000000000000001";
const GRACE: &str = "agent_0000000000000002";

/// A list's key, and who is ticked in it.
type Ticked<'a> = (&'a str, &'a [&'a str]);
/// What an edited list is like, and the edit.
type Edit = (&'static str, fn(&mut Value));

/// Every recorded answer goes out once under its list's key, byte for byte,
/// whether the list is for one plugin or for several.
#[test]
fn each_recorded_answer_goes_out_under_its_lists_key() {
    let cases: [(&str, &[Ticked], &[usize]); 4] = [
        ("phone-three-new", &[("alfonsos", &[ADA])], &[3]),
        // Grace has access now and starts ticked; Ada takes her place.
        ("phone-two-updates", &[("alfonsos", &[GRACE, ADA])], &[2]),
        (
            "phone-shared-and-single",
            &[("alfonsos", &[ADA]), ("alfonsos-2", &[ADA])],
            &[2, 1],
        ),
        (
            "phone-three-new-split",
            &[
                ("alfonsos", &[ADA]),
                ("alfonsos-2", &[GRACE]),
                ("alfonsos-3", &[ADA]),
            ],
            &[1, 1, 1],
        ),
    ];
    for (case, presses, plugins) in cases {
        let mut reviewed = reviewed(FILE, &format!("{case}-prepare"));
        assert_eq!(reviewed.assessment().blockers, [], "{case}");
        let lists = picks::shown(&reviewed.assessment().picks, reviewed.picked());
        assert_eq!(
            lists
                .iter()
                .map(|lists| lists.packages.len())
                .collect::<Vec<_>>(),
            plugins,
            "{case}"
        );
        // Every list asks its own question, so none stands under a caption.
        let shown = blocks(&reviewed, reviewed.opening().operation, Noun::Skill);
        assert_eq!(
            shown
                .iter()
                .filter(|block| matches!(block, Block::Picks))
                .count(),
            1,
            "{case}"
        );
        assert!(
            !shown.contains(&Block::Caption(super::super::present::CHOOSE.into())),
            "{case}"
        );
        for (list, ids) in presses {
            for id in *ids {
                assert!(reviewed.toggle_pick(list, id), "{case}: {list}");
            }
        }
        let apply = reviewed.approval().expect("approvable").request(case);
        assert_eq!(body(&apply), request(FILE, &format!("{case}-apply")));
    }
}

fn blocked_by(edit: impl FnOnce(&mut Value)) -> Vec<Blocker> {
    changed(FILE, "phone-two-updates-prepare", |json| {
        edit(&mut json["picks"]["sections"])
    })
    .assessment()
    .blockers
    .clone()
}

/// Every plugin a list names passes the same checks as the one of a list for
/// one. Anything else holds the approval as a choice the app can't make.
#[test]
fn a_shared_list_is_offered_only_when_every_plugin_of_it_could_be() {
    assert_eq!(blocked_by(|_| {}), []);
    let edits: [Edit; 7] = [
        ("a plugin the review doesn't list", |lists| {
            lists[0]["packages"][1]["package"] = json!("@example/plugin-other");
        }),
        ("another version of one", |lists| {
            lists[0]["packages"][1]["version"] = json!("9.0.0");
        }),
        ("a package that is no plugin", |lists| {
            lists[0]["packages"][1]["package"] = json!("@example/skill-plugin-set");
        }),
        ("one package alone", |lists| {
            lists[0]["packages"].as_array_mut().unwrap().pop();
        }),
        ("the same one twice", |lists| {
            lists[0]["packages"][1] = lists[0]["packages"][0].clone();
        }),
        ("both forms at once", |lists| {
            lists[0]["package"] = json!("@example/plugin-alpha");
            lists[0]["version"] = json!("2.0.0");
        }),
        ("a key of another service", |lists| {
            lists[0]["key"] = json!("alfonsos-1");
        }),
    ];
    for (case, edit) in edits {
        let blockers = blocked_by(edit);
        assert!(
            matches!(blockers.as_slice(), [Blocker::Choice(_)]),
            "{case}: {blockers:?}"
        );
        assert_eq!(blockers[0].words(), NEEDS_CARD, "{case}");
    }
}

/// Two lists that ask about the same plugin could be answered against each
/// other, so neither is offered.
#[test]
fn no_plugin_is_asked_about_twice() {
    let blockers = blocked_by(|lists| {
        let mut second = lists[0].clone();
        second["key"] = json!("alfonsos-2");
        let second_list = second.as_object_mut().unwrap();
        second_list.remove("packages");
        second_list.insert("package".into(), json!("@example/plugin-beta"));
        second_list.insert("version".into(), json!("2.0.0"));
        lists.as_array_mut().unwrap().push(second);
    });
    assert_eq!(blockers, [Blocker::Choice("alfonsos-2".into())]);
}

/// A list starts with Fonsos ticked only where every plugin of it has been
/// in use: one that is new has nobody with access yet.
#[test]
fn a_shared_list_starts_ticked_only_when_all_its_plugins_are_updates() {
    let blockers = changed(FILE, "phone-three-new-prepare", |json| {
        json["picks"]["sections"][0]["preselected"] = json!([ADA]);
    })
    .assessment()
    .blockers
    .clone();
    assert_eq!(blockers, [Blocker::Choice("alfonsos".into())]);
}

/// A change of a shared list is a change of the choice for each plugin of it.
#[test]
fn a_changed_shared_list_names_each_of_its_plugins() {
    let before = reviewed(FILE, "phone-three-new-prepare");
    let after = changed(FILE, "phone-three-new-prepare", |json| {
        let list = &mut json["picks"]["sections"][0];
        list["options"].as_array_mut().unwrap().pop();
        list["max"] = json!(1);
    });
    let expected: Vec<Difference> = ["alpha", "beta", "gamma"]
        .into_iter()
        .map(|name| Difference::Choices {
            package: format!("@example/plugin-{name}"),
            version: "1.0.0".into(),
        })
        .collect();
    assert_eq!(
        differences(before.assessment(), after.assessment()),
        expected
    );
    assert_eq!(
        before.assessment().picks[0].packages[0],
        PackageRef {
            package: "@example/plugin-alpha".into(),
            version: "1.0.0".into()
        }
    );
}

/// An update that drops a flow, or a skill pinned on GitHub, says so on the
/// dropped package's own row and can be approved. The skill's row names its
/// repository, and nobody is asked to trust what only leaves.
#[test]
fn what_an_update_drops_stands_on_its_own_row() {
    let file = "update-removed-and-github.json";
    for (case, role, package) in [
        (
            "phone-update-removes-package",
            "Automation",
            "@example/flow-remind-at",
        ),
        (
            "phone-update-removes-github-skill",
            "Skill",
            "github:cortexkit/skills#release-notes",
        ),
    ] {
        let reviewed = reviewed(file, case);
        assert_eq!(reviewed.assessment().blockers, [], "{case}");
        let shown = blocks(&reviewed, reviewed.opening().operation, Noun::Persona);
        let row = shown
            .iter()
            .find_map(|block| match block {
                Block::Package(row) if row.package.as_ref()?.package == package => Some(row),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{case}: no row for {package}"));
        assert_eq!(
            (row.role.as_str(), row.status.as_deref()),
            (role, Some("Will remove")),
            "{case}"
        );
        assert!(
            !reviewed
                .assessment()
                .outside
                .iter()
                .any(|outside| outside.package == package && package.starts_with("github:")),
            "{case}"
        );
    }
}
