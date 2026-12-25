use super::*;
use crate::wire::projects::kinds::installed_reply;
use serde_json::{Value, json};

const BOTH: &str = include_str!("../../../../../../fixtures/project-kinds-v1/both.json");
const INSTALLED: &str = include_str!("../../../../../../fixtures/catalog-installed-v1/mixed.json");
const PROFILES: &str =
    include_str!("../../../../../../fixtures/catalog-installed-v1/memory-profiles.json");

fn kinds() -> Vec<Kind> {
    let all: serde_json::Value = serde_json::from_str(BOTH).unwrap();
    crate::wire::projects::kinds::kinds_reply(&serde_json::to_vec(&all[0]["reply"]).unwrap())
        .unwrap()
}

/// The installed list the record at `at` of the sample `file` answered.
fn recorded(file: &str, at: usize) -> Answer<Vec<Installed>> {
    let all: serde_json::Value = serde_json::from_str(file).unwrap();
    Answer::Read(installed_reply(&serde_json::to_vec(&all[at]["reply"]).unwrap()).unwrap())
}

fn installed() -> Answer<Vec<Installed>> {
    recorded(INSTALLED, 0)
}

/// An installed list of `rows`, read by the reply's own decoder.
fn list(rows: &[Value]) -> Answer<Vec<Installed>> {
    let reply = json!({"result": {"packages": rows}});
    Answer::Read(installed_reply(&serde_json::to_vec(&reply).unwrap()).unwrap())
}

/// A memory pack's row at `version`, as the fleet's selection (`pinned`)
/// or not, with how it stands here and its verified manifest if any.
fn row(name: &str, version: &str, pinned: bool, here: &str, profile: Option<Value>) -> Value {
    let mut row = json!({
        "kind": "memory-profile", "name": name, "version": version,
        "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": [], "computer": []},
        "pinned": pinned, "here": here
    });
    if let Some(profile) = profile {
        row["memory_profile"] = profile;
    }
    row
}

/// A project pack's verified manifest, serving `serves` and claiming to be
/// the default for `default_for`, with `summary`.
fn profile(serves: &[&str], default_for: &[&str], summary: &str) -> Value {
    json!({"role": "project", "serves": serves, "default_for": default_for, "summary": summary})
}

const DESIGN: &str = "@example/domain-design";

/// The names `pack_choices` lists for a project of kind `domain`.
fn names(
    domain: Option<&str>,
    in_use: Option<&Pack>,
    default: Option<&str>,
    installed: Option<&Answer<Vec<Installed>>>,
) -> Vec<(String, String)> {
    pack_choices(domain, in_use, default, installed)
        .into_iter()
        .map(|choice| (choice.pack.name, choice.pack.version))
        .collect()
}

fn pair(name: &str, version: &str) -> (String, String) {
    (name.into(), version.into())
}

fn pack(name: &str, version: &str) -> Pack {
    Pack {
        name: name.into(),
        version: version.into(),
    }
}

#[test]
fn the_kind_menu_lists_entorhinals_kinds_by_name() {
    let kinds = kinds();
    assert_eq!(
        kind_choices(Some(&kinds), None, None),
        [
            "@example/domain-design",
            "@cortexkit/domain-research",
            "@cortexkit/domain-software"
        ]
    );
    assert_eq!(kind_name(SOFTWARE), "Software engineering");
    assert_eq!(
        kind_name("@example/domain-design"),
        "@example/domain-design"
    );
}

#[test]
fn without_entorhinals_kinds_the_menu_lists_the_catalog_defaults() {
    let defaults = [CatalogDefault {
        domain: SOFTWARE.into(),
        pack: "@cortexkit/memory-swe".into(),
    }];
    assert_eq!(
        kind_choices(None, Some(&defaults), Some("@example/old")),
        ["@example/old", SOFTWARE]
    );
    // The catalog defaults name the kind's default only where Entorhinal
    // doesn't offer the kinds read at all.
    assert_eq!(
        default_pack(SOFTWARE, Some(&Answer::NotYet), Some(&defaults)),
        Some("@cortexkit/memory-swe")
    );
    let kinds = Answer::Read(kinds());
    assert_eq!(
        default_pack(SOFTWARE, Some(&kinds), Some(&defaults)),
        Some("@cortexkit/memory-swe")
    );
    assert_eq!(default_pack(DESIGN, Some(&kinds), None), None);
}

/// A kinds read that failed or hasn't answered names no default: the
/// catalog defaults don't stand in for an answer that might differ.
#[test]
fn a_failed_or_unanswered_kinds_read_names_no_default() {
    let defaults = [CatalogDefault {
        domain: SOFTWARE.into(),
        pack: "@cortexkit/memory-swe".into(),
    }];
    assert_eq!(default_pack(SOFTWARE, None, Some(&defaults)), None);
    assert_eq!(
        default_pack(SOFTWARE, Some(&Answer::Failed), Some(&defaults)),
        None
    );
    assert_eq!(default_pack(SOFTWARE, Some(&Answer::NotYet), None), None);
}

#[test]
fn a_folder_with_a_git_repository_starts_as_software() {
    assert_eq!(folder_kind(true).domain, Some(SOFTWARE));
    assert!(folder_kind(true).reason.starts_with("Software because"));
    assert_eq!(folder_kind(false).domain, None);
    assert!(folder_kind(false).reason.starts_with("No kind, because"));
}

/// A checkout holds a `.git` folder; a worktree or a submodule holds a
/// `.git` file naming where its repository is. Both count.
#[test]
fn a_git_folder_or_a_git_file_counts_as_a_repository() {
    let root = std::env::temp_dir().join(format!("alfonso-git-{}", std::process::id()));
    let (checkout, worktree, plain) = (
        root.join("checkout"),
        root.join("worktree"),
        root.join("plain"),
    );
    std::fs::create_dir_all(checkout.join(".git")).unwrap();
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(worktree.join(".git"), "gitdir: /elsewhere").unwrap();
    std::fs::create_dir_all(&plain).unwrap();
    assert!(holds_git(&checkout));
    assert!(holds_git(&worktree));
    assert!(!holds_git(&plain));
    assert!(!holds_git(&root.join("missing")));
    std::fs::remove_dir_all(&root).unwrap();
}

/// From the recorded inventory, the picker offers exactly the one project
/// pack whose verified manifest serves the kind: not the base or agent
/// pack, and not a pinned pack whose manifest isn't held, even when the
/// kind's signed defaults name it.
#[test]
fn the_picker_offers_only_the_fleets_verified_project_pins() {
    const SOFTWARE_EXAMPLE: &str = "@example/software";
    for route in [0, 1] {
        let profiles = recorded(PROFILES, route);
        let choices = pack_choices(Some(SOFTWARE_EXAMPLE), None, None, Some(&profiles));
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].pack, pack("@example/memory", "1.0.0"));
        assert_eq!(
            choices[0].summary.as_deref(),
            Some("Fixture memory profile")
        );
        assert_eq!(choices[0].status, "Installed");
        assert!(!choices[0].first_party && !choices[0].in_use);
        for default in [
            "@example/not-held",
            "@example/base",
            "@example/agent-memory",
        ] {
            assert_eq!(
                names(Some(SOFTWARE_EXAMPLE), None, Some(default), Some(&profiles)),
                [pair("@example/memory", "1.0.0")],
                "{default} is named the default but has no verified project manifest"
            );
            assert_eq!(
                eligible(
                    default,
                    Some(SOFTWARE_EXAMPLE),
                    Some(default),
                    Some(&profiles)
                ),
                None
            );
        }
        // No kind, another kind, or a list that isn't read offers nothing.
        assert!(names(None, None, None, Some(&profiles)).is_empty());
        assert!(names(Some(DESIGN), None, None, Some(&profiles)).is_empty());
    }
    for unread in [None, Some(&Answer::Failed), Some(&Answer::NotYet)] {
        assert!(names(Some(SOFTWARE), None, None, unread).is_empty());
    }
    assert_eq!(
        picker_title(SOFTWARE, None),
        "Memory packs for Software engineering projects"
    );
}

/// An install recorded before Entorhinal reported the fleet's selection
/// names no version the fleet uses, so even the pack the kind's defaults
/// name isn't offered from it.
#[test]
fn an_install_record_without_the_fleets_selection_offers_nothing() {
    let installed = installed();
    assert!(
        installed
            .read()
            .unwrap()
            .iter()
            .all(|one| one.local == Local::Recorded)
    );
    assert!(
        names(
            Some(SOFTWARE),
            None,
            Some("@example/memory"),
            Some(&installed)
        )
        .is_empty()
    );
}

/// A project pack that doesn't serve the kind qualifies when the kind's
/// signed defaults name it, and never by its own claim to be the default.
#[test]
fn a_pack_qualifies_by_the_kinds_signed_default_and_never_by_its_own_claim() {
    const NAME: &str = "@example/claims";
    let claims = list(&[row(
        NAME,
        "1.0.0",
        true,
        "active",
        Some(profile(&[], &[DESIGN], "Claims design.")),
    )]);
    assert!(names(Some(DESIGN), None, None, Some(&claims)).is_empty());
    assert!(names(Some(DESIGN), None, Some("@example/other"), Some(&claims)).is_empty());
    let choices = pack_choices(Some(DESIGN), None, Some(NAME), Some(&claims));
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].pack, pack(NAME, "1.0.0"));
    assert_eq!(
        choices[0].status,
        "Installed \u{00b7} the default for this kind"
    );
    // Named the default of another kind, it is still not this kind's.
    assert!(names(Some(SOFTWARE), None, Some("@example/other"), Some(&claims)).is_empty());
}

/// Only the version the fleet selected qualifies, read by what each row
/// says rather than by where it comes in the list: its own manifest counts,
/// never the manifest of the older version still active beside it.
#[test]
fn only_the_selected_version_qualifies_in_either_row_order() {
    const NAME: &str = "@example/memory";
    let serves = || Some(profile(&[DESIGN], &[], "Old words."));
    let older_verified = [
        row(NAME, "1.0.0", false, "active", serves()),
        row(NAME, "2.0.0", true, "waiting", None),
    ];
    let newer_verified = [
        row(NAME, "1.0.0", false, "active", None),
        row(NAME, "2.0.0", true, "waiting", serves()),
    ];
    for reversed in [false, true] {
        let order = |rows: &[Value; 2]| {
            let mut rows = rows.to_vec();
            if reversed {
                rows.reverse();
            }
            list(&rows)
        };
        assert!(
            names(Some(DESIGN), None, None, Some(&order(&older_verified))).is_empty(),
            "reversed: {reversed}"
        );
        assert_eq!(
            names(Some(DESIGN), None, None, Some(&order(&newer_verified))),
            [pair(NAME, "2.0.0")],
            "reversed: {reversed}"
        );
    }
    // Two selected versions, or a report that can't name one, offer none.
    for rows in [
        [
            row(NAME, "1.0.0", true, "active", serves()),
            row(NAME, "2.0.0", true, "active", serves()),
        ],
        [
            row(NAME, "1.0.0", false, "waiting", serves()),
            row(NAME, "2.0.0", true, "active", serves()),
        ],
    ] {
        assert!(names(Some(DESIGN), None, None, Some(&list(&rows))).is_empty());
    }
    // A removal still pending is no selection either.
    let removing = list(&[row(NAME, "1.0.0", false, "active", serves())]);
    assert!(names(Some(DESIGN), None, None, Some(&removing)).is_empty());
    // Every readiness of the one selected version qualifies.
    for here in ["active", "waiting", "skipped", "unknown"] {
        let one = list(&[row(NAME, "1.0.0", true, here, serves())]);
        assert_eq!(
            names(Some(DESIGN), None, None, Some(&one)),
            [pair(NAME, "1.0.0")]
        );
    }
}

/// A manifest whose role is malformed, or a row of another kind of
/// package, never qualifies; a pack whose manifest says it is for a base
/// or an agent never does either.
#[test]
fn a_malformed_role_or_another_kind_of_package_never_qualifies() {
    let mut wrong_role = profile(&[DESIGN], &[], "A pack.");
    wrong_role["role"] = json!("Project");
    let mut base = profile(&[DESIGN], &[], "A pack.");
    base["role"] = json!("base");
    let mut skill = row(
        "@example/skill",
        "1.0.0",
        true,
        "active",
        Some(profile(&[DESIGN], &[], "A pack.")),
    );
    skill["kind"] = json!("skill");
    let rows = list(&[
        row("@example/base", "1.0.0", true, "active", Some(base)),
        row(
            "@example/misspelt",
            "1.0.0",
            true,
            "active",
            Some(wrong_role),
        ),
        skill,
    ]);
    assert_eq!(rows.read().unwrap().len(), 3, "every row is kept");
    for default in [None, Some("@example/misspelt"), Some("@example/base")] {
        assert!(names(Some(DESIGN), None, default, Some(&rows)).is_empty());
    }
}

/// The pack in use leads with its name and version whatever the list says
/// of it, and takes its summary and CortexKit mark only from the row of
/// that very version.
#[test]
fn the_pack_in_use_stays_listed_without_another_versions_words() {
    const NAME: &str = "@example/memory";
    let in_use = pack(NAME, "1.0.0");
    let mut newer = row(
        NAME,
        "2.0.0",
        true,
        "active",
        Some(profile(&[DESIGN], &[], "New words.")),
    );
    newer["publisher"]["first_party"] = json!(true);
    let other = row(
        "@example/other",
        "1.0.0",
        true,
        "active",
        Some(profile(&[DESIGN], &[], "Other.")),
    );
    for answer in [
        Some(list(&[newer.clone(), other.clone()])),
        Some(Answer::Failed),
        None,
    ] {
        let choices = pack_choices(Some(DESIGN), Some(&in_use), Some(NAME), answer.as_ref());
        assert_eq!(choices[0].pack, in_use);
        assert!(choices[0].in_use);
        assert_eq!(choices[0].summary, None);
        assert!(!choices[0].first_party);
        assert_eq!(
            choices[0].status,
            "In use \u{00b7} the default for this kind"
        );
        // The same pack at the selected version is not a second choice.
        assert!(choices[1..].iter().all(|choice| choice.pack.name != NAME));
    }
    let mut own = row(
        NAME,
        "1.0.0",
        false,
        "active",
        Some(profile(&[DESIGN], &[], "Own words.")),
    );
    own["publisher"]["first_party"] = json!(true);
    let choices = pack_choices(
        Some(DESIGN),
        Some(&in_use),
        None,
        Some(&list(&[own, newer, other])),
    );
    assert_eq!(choices[0].summary.as_deref(), Some("Own words."));
    assert!(choices[0].first_party);
    assert_eq!(choices[0].status, "In use");
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[1].pack, pack("@example/other", "1.0.0"));
    assert!(choices[1].note().starts_with("Before the pack changes"));
}

/// A pack handed over from the Catalog for a project of another kind says
/// whom it is for and what the project is, or that it has no kind.
#[test]
fn a_pack_for_another_kind_says_whom_it_is_for() {
    assert_eq!(
        other_kind(
            "memory-swe",
            "Software engineering projects",
            Some("Research")
        ),
        "memory-swe is for Software engineering projects. This project is Research."
    );
    assert_eq!(
        other_kind("memory-swe", "Software engineering projects", None),
        "memory-swe is for Software engineering projects. This project has no kind yet."
    );
}

const TITLED: &str =
    include_str!("../../../../../../fixtures/project-kinds-v1/with-display-text.json");

/// The title the signed defaults list gives a kind names it everywhere;
/// a kind without one keeps its built-in name, or else its id.
#[test]
fn a_kind_is_named_by_its_title_and_described_by_its_summary() {
    let all: serde_json::Value = serde_json::from_str(TITLED).unwrap();
    let mut kinds =
        crate::wire::projects::kinds::kinds_reply(&serde_json::to_vec(&all[0]["reply"]).unwrap())
            .unwrap();
    let renamed: Kind = serde_json::from_value(serde_json::json!({
        "domain": "@example/domain-design", "sources": ["installed"], "title": "Design",
        "summary": "Memory for design work."
    }))
    .unwrap();
    kinds.push(renamed);
    let kinds = Some(kinds.as_slice());
    assert_eq!(kind_title(SOFTWARE, kinds), "Software engineering");
    assert_eq!(
        kind_summary(SOFTWARE, kinds),
        Some("Project memory for software work.")
    );
    assert_eq!(kind_title("@cortexkit/domain-research", kinds), "Research");
    assert_eq!(kind_summary("@cortexkit/domain-research", kinds), None);
    assert_eq!(kind_title("@example/domain-design", kinds), "Design");
    assert_eq!(kind_title("@example/unknown", kinds), "@example/unknown");
    assert_eq!(
        picker_title("@example/domain-design", kinds),
        "Memory packs for Design projects"
    );
    // The menu orders the kinds by the names it shows.
    assert_eq!(
        kind_choices(kinds, None, None),
        [
            "@example/domain-design",
            "@cortexkit/domain-research",
            SOFTWARE
        ]
    );
}
