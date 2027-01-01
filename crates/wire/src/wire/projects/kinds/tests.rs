use serde_json::Value;
use subc_client_rs::CallError;

use super::*;

const BOTH: &str = include_str!("../../../../../../fixtures/project-kinds-v1/both.json");
const EMPTY: &str = include_str!("../../../../../../fixtures/project-kinds-v1/empty.json");
const TITLED: &str =
    include_str!("../../../../../../fixtures/project-kinds-v1/with-display-text.json");
const MIXED: &str = include_str!("../../../../../../fixtures/catalog-installed-v1/mixed.json");
const NONE: &str = include_str!("../../../../../../fixtures/catalog-installed-v1/empty.json");
const CERTIFIED: &str = include_str!("../../../../../../fixtures/catalog-installed-v1/r4.json");

fn record(file: &str) -> Value {
    let all: Value = serde_json::from_str(file).unwrap();
    all[0].clone()
}

fn reply(record: &Value) -> Vec<u8> {
    serde_json::to_vec(&record["reply"]).unwrap()
}

/// The request the app sends is the one the sample records, under the same
/// operation name.
fn asks_as_recorded(request: &Request, record: &Value) {
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(body["method"], record["op"]);
    assert_eq!(body["params"], record["request"]);
}

/// Many installed packages: each is read, with its own title as it was sent.
#[test]
fn an_installed_list_of_300_packages_is_read_whole() {
    let record = record(fixture!("catalog-installed-many-pretag/many-packages.json"));
    asks_as_recorded(&installed(), &record);
    let rows = installed_reply(&reply(&record)).unwrap();
    assert_eq!(rows.len(), 300);
    let chosen = rows
        .iter()
        .filter(|row| row.selection.selected == Some(true));
    assert_eq!(chosen.count(), 280);
    let sent = record["reply"]["result"]["packages"].as_array().unwrap();
    for (row, sent) in rows.iter().zip(sent) {
        assert_eq!(sent["name"], row.name);
        assert_eq!(sent["title"].as_str(), row.title.as_deref());
    }
}

#[test]
fn the_kinds_read_lists_each_kind_with_its_default_pack() {
    let record = record(BOTH);
    asks_as_recorded(&kinds(), &record);
    let kinds = kinds_reply(&reply(&record)).unwrap();
    let domains: Vec<_> = kinds.iter().map(|kind| kind.domain.as_str()).collect();
    assert_eq!(
        domains,
        [
            "@cortexkit/domain-research",
            "@cortexkit/domain-software",
            "@example/domain-design"
        ]
    );
    assert_eq!(
        kinds[1]
            .default_pack
            .as_ref()
            .map(|pack| pack.name.as_str()),
        Some("@cortexkit/memory-swe")
    );
    // A kind only an installed pack names has no default pack.
    assert_eq!(kinds[2].default_pack, None);
    assert!(
        kinds_reply(&reply(&self::record(EMPTY)))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_kind_reads_its_title_and_summary_when_the_defaults_list_gives_them() {
    let record = record(TITLED);
    asks_as_recorded(&kinds(), &record);
    let kinds = kinds_reply(&reply(&record)).unwrap();
    assert_eq!(kinds[0].domain, "@cortexkit/domain-research");
    assert_eq!(kinds[0].title(), None);
    assert_eq!(kinds[0].summary(), None);
    assert_eq!(kinds[1].title(), Some("Software engineering"));
    assert_eq!(
        kinds[1].summary(),
        Some("Project memory for software work.")
    );
    // A title past the list's 40 bytes is left unused rather than cut.
    let long: Kind = serde_json::from_value(serde_json::json!({
        "domain": "@example/domain-long", "sources": ["defaults"],
        "title": "x".repeat(41), "summary": ""
    }))
    .unwrap();
    assert_eq!(long.title(), None);
    assert_eq!(long.summary(), None);
}

/// The fleet's one install, with what uses each package: Alfonsos,
/// projects, or a computer as a whole.
#[test]
fn installed_packages_read_with_what_uses_them() {
    let record = record(MIXED);
    asks_as_recorded(&installed(), &record);
    let packages = installed_reply(&reply(&record)).unwrap();
    let names: Vec<_> = packages.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(
        names,
        ["@cortexkit/flow", "@example/base", "@example/memory"]
    );
    assert_eq!(packages[0].kind, "flow");
    assert_eq!(
        packages[0].used_by.agents,
        ["agent_0000000000000002", "agent_0000000000000003"]
    );
    assert!(packages[0].used_by.projects.is_empty());
    assert!(packages[0].used_by.computer.is_empty());
    assert_eq!(
        packages[1].used_by.computer,
        ["a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0"]
    );
    assert!(packages[1].used_by.agents.is_empty());
    assert_eq!(
        packages[2].used_by.projects,
        ["another-project", "served-project"]
    );
    assert!(
        installed_reply(&reply(&self::record(NONE)))
            .unwrap()
            .is_empty()
    );
    // An Entorhinal from before the fleet install names no computers.
    let older: Installed = serde_json::from_value(serde_json::json!({
        "kind": "flow", "name": "@cortexkit/flow", "version": "1.0.0",
        "publisher": {"scope": "@cortexkit"},
        "used_by": {"agents": ["agent_1"], "projects": []}
    }))
    .unwrap();
    assert!(older.used_by.computer.is_empty());
}

#[test]
fn catalog_title_stays_with_the_exact_installed_version() {
    let previous = serde_json::json!({
        "kind": "flow", "name": "@lichen/stone-notes", "version": "1.0.0",
        "publisher": { "scope": "@lichen" }, "used_by": { "agents": [], "projects": [] },
        "pinned": false, "here": "active"
    });
    let mut selected = previous.clone();
    selected["version"] = serde_json::json!("2.0.0");
    selected["pinned"] = serde_json::json!(true);
    selected["title"] = serde_json::json!("Field Notes");
    for (previous_title, expected) in [
        (None, None),
        (Some(Value::Null), None),
        (Some(serde_json::json!(42)), None),
        (Some(serde_json::json!("Stone Notes")), Some("Stone Notes")),
    ] {
        let mut previous = previous.clone();
        if let Some(title) = previous_title {
            previous["title"] = title;
        }
        let bytes = serde_json::to_vec(&serde_json::json!({
            "result": { "packages": [previous, selected] }
        }))
        .unwrap();
        let rows = installed_reply(&bytes).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "@lichen/stone-notes");
        assert_eq!(rows[0].name, rows[1].name);
        assert_eq!(rows[0].version, "1.0.0");
        assert_eq!(rows[0].local, Local::Previous);
        assert_eq!(rows[0].title.as_deref(), expected);
        assert_eq!(rows[1].version, "2.0.0");
        assert_eq!(rows[1].local, Local::Selected(Readiness::Active));
        assert_eq!(rows[1].title.as_deref(), Some("Field Notes"));
    }
}

#[test]
fn the_local_update_can_list_two_versions_of_one_package_with_the_same_users() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/readiness.json")).unwrap();
    assert_eq!(rows.len(), 7);
    for (row, count) in rows.iter().zip([1, 1, 2, 2, 2, 2, 1]) {
        asks_as_recorded(&installed(), row);
        let packages = installed_reply(&reply(row)).unwrap();
        assert_eq!(packages.len(), count);
        for (one, sent) in packages
            .iter()
            .zip(row["reply"]["result"]["packages"].as_array().unwrap())
        {
            assert_eq!(one.name, sent["name"]);
            assert_eq!(one.version, sent["version"]);
            assert_eq!(one.kind, sent["kind"]);
        }
    }
    let update = installed_reply(&reply(&rows[3])).unwrap();
    assert_eq!(update[0].name, update[1].name);
    assert_eq!(update[0].version, "1.0.0");
    assert_eq!(update[1].version, "2.0.0");
    assert_eq!(update[0].used_by, update[1].used_by);
    assert_eq!(update[1].used_by.projects, ["served-project"]);
}

/// Entorhinal says a package is CortexKit's own only where it holds the
/// certification: without the member, even a `@cortexkit` name is not.
#[test]
fn a_package_is_first_party_only_where_entorhinal_says_so() {
    let packages = installed_reply(&reply(&record(MIXED))).unwrap();
    let Origin::Catalog { publisher } = &packages[0].origin else {
        panic!("a signed package names its publisher");
    };
    assert_eq!(publisher.scope, "@cortexkit");
    assert!(!packages[0].first_party());
    let certified = installed_reply(&reply(&record(CERTIFIED))).unwrap();
    assert_eq!(certified[0].name, "@cortexkit/flow");
    assert!(certified[0].first_party());
    assert!(!certified[1].first_party());
}

/// The `catalog.installed` reply in Entorhinal's tagged GitHub samples: one
/// skill pinned from GitHub, as the read answers it.
fn github_reply() -> Value {
    let all: Vec<Value> =
        serde_json::from_str(fixture!("catalog-github-skills-v1/install.json")).unwrap();
    let record = all.iter().find(|one| one["case"] == "installed").unwrap();
    asks_as_recorded_bytes(&installed(), record["request_bytes"].as_str().unwrap());
    serde_json::from_str(record["reply_bytes"].as_str().unwrap()).unwrap()
}

fn asks_as_recorded_bytes(request: &Request, recorded: &str) {
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    assert_eq!(body, recorded);
}

/// A skill pinned from GitHub has no publisher, and both readers of the
/// installed list keep it, so the list stays complete. Without a publisher,
/// only a GitHub skill is a row: any other row is left out.
#[test]
fn a_skill_pinned_from_github_is_read_without_a_publisher() {
    let served = github_reply();
    let bytes = serde_json::to_vec(&served).unwrap();
    let rows = installed_reply(&bytes).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows.len(),
        super::super::review::readiness(&bytes).unwrap().rows.len()
    );
    let row = &rows[0];
    assert_eq!(row.kind, "skill");
    assert_eq!(row.name, "github:cortexkit/skills#board-usage");
    assert_eq!(row.version, "0123456789abcdef0123456789abcdef01234567");
    let Origin::Github(github) = &row.origin else {
        panic!("a GitHub pin names its source");
    };
    assert_eq!(github.repository, "cortexkit/skills");
    assert_eq!(github.skill, "board-usage");
    assert!(!row.first_party());
    let one = &served["result"]["packages"][0];
    let mut without_source = one.clone();
    without_source.as_object_mut().unwrap().remove("source");
    let mut other_source = one.clone();
    other_source["source"] = Value::from("gitlab");
    let mut not_a_skill = one.clone();
    not_a_skill["kind"] = Value::from("flow");
    for row in [without_source, other_source, not_a_skill] {
        let bytes =
            serde_json::to_vec(&serde_json::json!({"result": {"packages": [row]}})).unwrap();
        assert!(installed_reply(&bytes).unwrap().is_empty(), "{row}");
    }
}

fn refused(code: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(serde_json::json!({"code": code, "message": "refused"})).unwrap(),
    ))
}

/// An Entorhinal older than these reads refuses the operation itself; that
/// reads as "not yet", apart from a read that failed.
#[test]
fn an_entorhinal_without_the_read_answers_not_yet() {
    for code in ["unknown_op", "unknown_method", "method_not_found"] {
        assert_eq!(
            answer(Op::ProjectKinds, refused(code), kinds_reply),
            Answer::NotYet
        );
    }
    assert_eq!(
        answer(Op::ProjectKinds, refused("unavailable"), kinds_reply),
        Answer::Failed
    );
    assert_eq!(
        answer(Op::ProjectKinds, Ok(b"{}".to_vec()), kinds_reply),
        Answer::Failed
    );
    let read = answer(Op::ProjectKinds, Ok(reply(&record(EMPTY))), kinds_reply);
    assert_eq!(read, Answer::Read(Vec::new()));
}

/// Each route of the memory profile samples, the app's and the paired
/// phone's: a row carries `memory_profile` only for a version whose own
/// manifest Entorhinal verified.
#[test]
fn a_memory_profile_is_read_only_for_a_verified_manifest_of_that_version() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/memory-profiles.json")).unwrap();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        asks_as_recorded(&installed(), row);
        let packages = installed_reply(&reply(row)).unwrap();
        let names: Vec<_> = packages.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "@example/agent-memory",
                "@example/base",
                "@example/memory",
                "@example/not-held"
            ]
        );
        let profile = |at: usize| packages[at].memory_profile.as_ref();
        assert_eq!(profile(0).unwrap().role, Role::Agent);
        assert!(profile(0).unwrap().serves.is_empty());
        assert_eq!(profile(1).unwrap().role, Role::Base);
        assert_eq!(
            profile(2),
            Some(&MemoryProfile {
                role: Role::Project,
                serves: vec!["@example/software".into()],
                default_for: vec!["@example/software".into()],
                summary: "Fixture memory profile".into(),
            })
        );
        // No manifest for that version: the row stays, with no profile.
        assert_eq!(profile(3), None);
        assert_eq!(packages[3].local, Local::Selected(Readiness::Unknown));
    }
}

/// A profile that doesn't read as a manifest's (an unknown or misspelt
/// role, a member of the wrong shape or missing) is left out, and the
/// package keeps its row.
#[test]
fn a_malformed_memory_profile_is_left_out_and_the_row_kept() {
    let row = |profile: Value| {
        serde_json::json!({
            "kind": "memory-profile", "name": "@example/memory", "version": "1.0.0",
            "publisher": {"scope": "@example"},
            "used_by": {"agents": [], "projects": [], "computer": []},
            "pinned": true, "here": "active", "memory_profile": profile
        })
    };
    let good = serde_json::json!({"role": "project", "serves": ["@example/software"],
        "default_for": [], "summary": "A pack."});
    let mut bad = Vec::new();
    for (member, value) in [
        ("role", serde_json::json!("Project")),
        ("role", serde_json::json!("team")),
        ("role", serde_json::json!(null)),
        ("role", serde_json::json!(["project"])),
        ("serves", serde_json::json!("@example/software")),
        ("serves", serde_json::json!([1])),
        ("default_for", serde_json::json!(null)),
        ("summary", serde_json::json!(7)),
    ] {
        let mut profile = good.clone();
        profile[member] = value;
        bad.push(row(profile));
    }
    for member in ["role", "serves", "default_for", "summary"] {
        let mut profile = good.clone();
        profile.as_object_mut().unwrap().remove(member);
        bad.push(row(profile));
    }
    bad.push(row(serde_json::json!("project")));
    bad.push(row(serde_json::json!(null)));
    let count = bad.len();
    bad.push(row(good));
    let reply = serde_json::to_vec(&serde_json::json!({"result": {"packages": bad}})).unwrap();
    let packages = installed_reply(&reply).unwrap();
    assert_eq!(packages.len(), count + 1, "every row is kept");
    for (at, one) in packages[..count].iter().enumerate() {
        assert_eq!(one.memory_profile, None, "row {at}");
        assert_eq!(one.local, Local::Selected(Readiness::Active), "row {at}");
    }
    assert_eq!(
        packages[count].memory_profile.as_ref().map(|one| one.role),
        Some(Role::Project)
    );
}
