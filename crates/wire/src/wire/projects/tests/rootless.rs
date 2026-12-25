//! Projects made with no folder, as Entorhinal's `projects-place-v1`
//! samples record them: registered with `roots: []`, marked `rootless` in
//! the list, and the refusals a write about one can meet.

use super::*;
use crate::wire::projects::ROOTLESS as ROOTLESS_WORDS;

const ROOTLESS: &str =
    include_str!("../../../../../../fixtures/projects-place-v1/rootless-projects.json");
const SHARING: &str =
    include_str!("../../../../../../fixtures/projects-place-v1/rootless-sharing.json");
const EXPLICIT_ID: &str =
    include_str!("../../../../../../fixtures/projects-place-v1/rootless-explicit-id.json");
const DEFAULT_PACK: &str =
    include_str!("../../../../../../fixtures/projects-place-v1/rootless-default-pack.json");

fn case(file: &str, case: &str) -> Value {
    samples(file)
        .find(|(record, _)| record["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))
        .0
}

/// A project registration and a Catalog review check the same computer
/// records. A hub that is unavailable, or a computer that doesn't take a
/// project with no folder, is a refusal to say, never the computer that
/// must update CortexKit before it can review packages: only a method the
/// computer doesn't offer is that.
#[test]
fn unavailable_computer_records_do_not_mean_an_old_build() {
    use crate::wire::projects::review::{Code, Refusal, Reply, review_reply};
    let unavailable = case(
        include_str!(
            "../../../../../../fixtures/projects-place-v1/rootless-sharing-unavailable.json"
        ),
        "peer-capabilities-unavailable",
    );
    assert_eq!(unavailable["reply"]["code"], "hub_unavailable");
    let old = case(SHARING, "peer-does-not-advertise-rootless");
    for record in [unavailable, old] {
        let reply = review_reply(Op::CatalogReviewPrepare, response(&record));
        assert!(
            matches!(&reply, Reply::Refused(Refusal::Code(code)) if *code != Code::UnknownMethod),
            "{reply:?}"
        );
    }
}

/// A project with no folder goes as `register` with `roots: []` under the
/// app's own id and request key, byte for byte as Entorhinal's sample of
/// that shape records it, and so does a rename of one, which keeps it with
/// no folder; the replies are the answers to those requests.
#[test]
fn a_project_with_no_folder_is_registered_with_no_roots() {
    for (name, key, case_name) in [
        (
            "Hiring plan",
            "desk-new-alfonso-1",
            "create-rootless-with-explicit-id",
        ),
        (
            "Hiring plan",
            "desk-new-alfonso-1",
            "repeat-same-request-key",
        ),
        (
            "Hiring plan",
            "desk-new-alfonso-2",
            "repeat-with-new-request-key",
        ),
        (
            "Hiring plan revised",
            "desk-rename-1",
            "rename-rootless-with-explicit-id",
        ),
    ] {
        let (record, exact) = samples(EXPLICIT_ID)
            .find(|(record, _)| record["case"] == case_name)
            .unwrap_or_else(|| panic!("no sample {case_name}"));
        let write = Write::register("pj-hiring-plan", name, None, Some("wk-studio"), key);
        assert_eq!(write.request().body(), exact.as_bytes(), "{case_name}");
        let Ok(Written::Registered(got)) = write.accept(response(&record)) else {
            panic!("{case_name} wasn't the answer to its register")
        };
        assert_eq!(got.roots, Some(Vec::new()), "{case_name}");
        assert_eq!(
            Some(got.noop),
            record["reply"]["result"]["noop"].as_bool(),
            "{case_name}"
        );
    }
    let refused = case(
        EXPLICIT_ID,
        "register-folder-refuses-rootless-with-explicit-id",
    );
    assert_eq!(
        write_reply(Op::ProjectRegister, response(&refused)),
        Err(Failure::Refusal("project_rootless".into()))
    );

    // A new workspace's first project goes before its workspace is made,
    // with no workspace, as the samples make one.
    let pending = Pending::add_workspace(
        NewProject {
            id: "pj-garden-notes",
            name: "Garden Notes",
            folder: None,
            key: "notes-key",
        },
        NewWorkspace {
            id: "wk-garden",
            name: "Garden",
            key: "garden-key",
            folder: None,
        },
    );
    let choice = pending.operation().unwrap().choice;
    let mut lines = choice
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let register = lines.next().unwrap();
    assert_eq!(register["params"]["roots"], json!([]));
    assert_eq!(register["params"]["workspaceId"], Value::Null);
    assert_eq!(
        register["params"]["name"],
        case(ROOTLESS, "register-before-creating-named-workspace")["request"]["params"]["name"]
    );
    let assign = lines.next().unwrap();
    assert_eq!(
        assign["params"]["workspaceName"],
        case(ROOTLESS, "create-named-workspace-with-rootless-project")["request"]["params"]["workspaceName"]
    );
}

/// The reply to a register with no roots is read as any register's, and
/// one naming the project the app asked for is the answer to its request.
#[test]
fn a_project_with_no_folder_reads_back_as_registered() {
    for (file, name) in [
        (
            ROOTLESS,
            "register-in-existing-workspace-alongside-same-name-rooted-project",
        ),
        (ROOTLESS, "repeat-registration"),
        (ROOTLESS, "register-before-creating-named-workspace"),
        (DEFAULT_PACK, "register-with-kind"),
    ] {
        let record = case(file, name);
        let Ok(Written::Registered(got)) = write_reply(Op::ProjectRegister, response(&record))
        else {
            panic!("{name} wasn't read as registered")
        };
        let want = &record["reply"]["result"];
        assert_eq!(got.project_id, want["projectId"], "{name}");
        assert_eq!(got.roots, Some(Vec::new()), "{name}");
        let write = Write::register(
            want["projectId"].as_str().unwrap(),
            "Personal",
            None,
            None,
            "key",
        );
        assert!(write.accept(response(&record)).is_ok(), "{name}");
    }
}

/// The list marks a project with no folder by `rootless` alone: a row with
/// empty `roots` and no mark is a project whose folders this computer
/// doesn't list, not one without a folder.
#[test]
fn a_project_without_a_folder_is_read_from_its_rootless_mark() {
    let mut record = case(ROOTLESS, "enumerate");
    let bytes = response(&record).unwrap();
    let list = listing(&bytes).unwrap();
    let marked = |list: &Listing, id: &str| list.project(id).unwrap().without_folder();
    assert!(marked(&list, "pj-c75aac5ccd74adfb"));
    assert!(marked(&list, "pj-cd1f13e8cf6f8d47"));
    assert!(!marked(&list, "pj-atlas"));
    assert_eq!(
        list.project("pj-c75aac5ccd74adfb").unwrap().roots,
        Some(Vec::new())
    );

    let garden = record["reply"]["result"]["projects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["projectId"] == "pj-cd1f13e8cf6f8d47")
        .unwrap();
    garden.as_object_mut().unwrap().remove("rootless");
    let unmarked = listing(&response(&record).unwrap()).unwrap();
    let garden = unmarked.project("pj-cd1f13e8cf6f8d47").unwrap();
    assert_eq!(garden.roots, Some(Vec::new()));
    assert!(
        !garden.without_folder(),
        "empty roots with no rootless mark were read as a project without a folder"
    );
    // An older Entorhinal's list, with no such member anywhere, has none.
    let older = listing(&response(&case(LIST, "list")).unwrap()).unwrap();
    assert!(
        older
            .projects
            .unwrap()
            .iter()
            .all(|row| !row.without_folder())
    );
}

/// The refusals of a project with no folder: every way of giving it a
/// folder later, another computer that doesn't know such projects (with
/// the computers it names), and a name whose project is already there.
#[test]
fn a_project_with_no_folder_meets_each_recorded_refusal() {
    for (file, name, want) in [
        (
            ROOTLESS,
            "add_root-refuses-rootless-project",
            Failure::Refusal("project_rootless".into()),
        ),
        (
            ROOTLESS,
            "register-refuses-rootless-project",
            Failure::Refusal("project_rootless".into()),
        ),
        (
            ROOTLESS,
            "same-name-different-workspace",
            Failure::Refusal("workspace_conflict".into()),
        ),
        (
            ROOTLESS,
            "derived-id-occupied-by-another-project",
            Failure::Refusal("project_id_occupied".into()),
        ),
        (
            SHARING,
            "peer-does-not-advertise-rootless",
            Failure::PeerTooOld(vec!["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into()]),
        ),
        (
            SHARING,
            "same-derived-id-received-from-shared-log",
            Failure::Refusal("project_id_occupied".into()),
        ),
    ] {
        let record = case(file, name);
        let op = match record["request"]["method"].as_str().unwrap() {
            "add_root" => Op::ProjectAddRoot,
            _ => Op::ProjectRegister,
        };
        assert_eq!(write_reply(op, response(&record)), Err(want), "{name}");
    }
    assert_eq!(
        Failure::Refusal("project_rootless".into()).words(),
        ROOTLESS_WORDS
    );
    // A refusal that names no computer still says what happened.
    let mut record = case(SHARING, "peer-does-not-advertise-rootless");
    record["reply"]["detail"] = Value::Null;
    let failure = write_reply(Op::ProjectRegister, response(&record)).unwrap_err();
    assert_eq!(failure, Failure::PeerTooOld(Vec::new()));
    assert!(failure.words().contains("older CortexKit"));
}
