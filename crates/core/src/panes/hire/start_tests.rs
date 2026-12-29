//! The Starts in row: which folder a project hire's first chat starts in,
//! how the choice holds while the project's folders change, and the
//! `start_folder` each hire sends, against Prefrontal's `hire-app-v1` and
//! `agent-details-v1` samples.

use crate::wire::harness_switch::OPENCODE;
use serde_json::{Value, json};

use super::start::{CHOOSING, GONE, NONE_HERE, ONLY_FOLDER, READING, UNREAD};
use super::*;
use crate::wire::hire::{Decision, Proposed};

const SAMPLES: &str = include_str!("../../../../../fixtures/hire-app-v1/samples.json");
const PROJECT_REPORT: &str =
    include_str!("../../../../../fixtures/agent-details-v1/project-report.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples[name].clone()
}

/// What the form sends for a sampled hire. A sample gives a persona from the
/// Catalog by its id, and the form names its package, as the sample
/// `hire-paired-desktop` does.
pub(super) fn sent_for(name: &str) -> Value {
    let mut params = case(name)["request"]["params"].clone();
    if let Some(package) = params["persona"].as_str().filter(|id| id.starts_with('@')) {
        params["persona"] = json!({ "package": package });
    }
    params
}

fn listed(paths: &[&str]) -> Folders {
    Folders::Listed(paths.iter().map(|path| (*path).to_owned()).collect())
}

fn head() -> Option<Head> {
    Some(Head {
        id: "agent_00000002".into(),
        name: "head".into(),
    })
}

/// A form with its personas and models read, so only the folder can keep
/// one press from hiring.
fn ready(mut form: Form) -> Form {
    let reply = serde_json::to_vec(&case("persona-choices-before-hire")["reply"]).unwrap();
    form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(reply)));
    form.start_models(OPENCODE);
    let body = json!({"result": {"catalog_version": "1", "runner_module": "thalamus-harness",
        "models": [{"provider": "anthropic", "model": "claude-opus-4-7", "service_tiers": ["standard"]}]}});
    form.finish_models(
        OPENCODE,
        crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap()),
    );
    form
}

fn hire_into(folders: Folders) -> Form {
    ready(Form::new(
        Place::project("project-reef", "reef", head(), folders),
        0,
        None,
    ))
}

const PURPOSE: &str = "Triage new GitHub issues for this project.";

#[test]
fn unverifiable_folders_are_not_hire_choices() {
    use crate::panes::projects::FOLDER_MISSING;
    let registry_folders = |another| {
        let mut roots = vec!["/work/reef"];
        let mut records = vec![json!({"root":"/work/reef", "identity":"unverifiable",
            "approval":{"state":"unapproved"}})];
        if another {
            roots.push("/work/other");
            records.push(json!({"root":"/work/other", "approval":{"state":"approved"}}));
        }
        Folders::of(
            &serde_json::from_value(json!({"name":"reef", "roots":roots,
            "rootRecords":records}))
            .unwrap(),
        )
    };
    let mut form = hire_into(listed(&["/work/reef"]));
    form.set_folders(registry_folders(true));
    assert_eq!(
        form.starts_in().unwrap().note(),
        (FOLDER_MISSING.into(), true)
    );
    assert_eq!(sends(&form), Err(FOLDER_MISSING));
    assert_eq!(
        form.folder_choices()
            .iter()
            .map(|one| one.path)
            .collect::<Vec<_>>(),
        ["/work/other"]
    );
}

/// The `start_folder` one press would send, or why it can't press.
fn sends(form: &Form) -> Result<Option<String>, &'static str> {
    match form.request(PURPOSE, "hiree", || "hiree".into()) {
        Some((_, request, _)) => Ok(request.params()["start_folder"].as_str().map(str::to_owned)),
        None => Err(form.blocked(PURPOSE, "hiree").expect("a reason")),
    }
}

/// An ordinary hire starts in the project's first folder and names it in
/// `start_folder` as well, byte for byte the sampled supervised hire.
#[test]
fn an_ordinary_hire_starts_in_the_first_folder_and_names_it() {
    let form = hire_into(listed(&["/work/hire-app/project"]));
    let (_, request, _) = form.request(PURPOSE, "hiree", || "hiree".into()).unwrap();
    assert_eq!(request.params(), &sent_for("hire-supervised-resumed"));

    let form = hire_into(listed(&["/work/phrasebook", "/work/website", "/work/docs"]));
    let shown = form.starts_in().unwrap();
    assert_eq!(
        shown,
        StartsIn::Chosen {
            path: "/work/phrasebook",
            count: 3
        }
    );
    assert_eq!(shown.value().as_deref(), Some("/work/phrasebook"));
    assert_eq!(
        shown.note(),
        (
            "Choose which of the project\u{2019}s three folders the chat starts in.".into(),
            false
        )
    );
    assert!(shown.changeable());
    assert_eq!(sends(&form), Ok(Some("/work/phrasebook".into())));
}

/// The folder a project hire's details report it started in is the one
/// its hire named, among the project's folders as that report lists them.
#[test]
fn the_folder_the_details_report_is_the_one_the_hire_named() {
    let report: Value = serde_json::from_str(PROJECT_REPORT).unwrap();
    let details = &report["reply"]["result"];
    let roots: Vec<&str> = details["project"]["roots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|root| root.as_str().unwrap())
        .collect();
    let form = hire_into(listed(&roots));
    assert_eq!(
        sends(&form),
        Ok(details["start_folder"].as_str().map(str::to_owned))
    );
}

/// The choice is held by its path: a list in another order keeps it, and
/// a list without it keeps the old path in sight and stops Hire until the
/// person chooses another, even when only one folder remains. Nothing picks
/// the first folder in its place.
#[test]
fn a_reordered_list_keeps_the_choice_and_a_list_without_it_stops_hire() {
    let mut form = hire_into(listed(&["/work/a", "/work/b", "/work/c"]));
    form.open_folders();
    form.step_folder(1);
    assert!(form.choose_folder(1));
    let (before, ..) = form.request(PURPOSE, "hiree", || "k".into()).unwrap();

    assert!(form.set_folders(listed(&["/work/c", "/work/b", "/work/a"])));
    assert!(!form.set_folders(listed(&["/work/c", "/work/b", "/work/a"])));
    assert_eq!(sends(&form), Ok(Some("/work/b".into())));
    let reordered: Vec<_> = form.folder_choices().iter().map(|c| c.picked).collect();
    assert_eq!(reordered, [false, true, false]);

    form.set_folders(listed(&["/work/a", "/work/c"]));
    let shown = form.starts_in().unwrap();
    assert_eq!(
        shown,
        StartsIn::Gone {
            path: "/work/b",
            count: 2
        }
    );
    assert_eq!(shown.value().as_deref(), Some("/work/b"));
    assert_eq!(shown.note(), (GONE.into(), true));
    assert_eq!(
        GONE,
        "This folder is no longer in the project. Choose another."
    );
    assert_eq!(sends(&form), Err(GONE));

    form.set_folders(listed(&["/work/c"]));
    let shown = form.starts_in().unwrap();
    assert!(
        shown.changeable(),
        "one folder left is chosen again, not taken"
    );
    assert_eq!(sends(&form), Err(GONE));
    assert_eq!(form.open_folders(), Some(0));
    assert!(form.choose_folder(0));
    let (after, ..) = form.request(PURPOSE, "hiree", || "k".into()).unwrap();
    assert_eq!(sends(&form), Ok(Some("/work/c".into())));
    // A new folder is a new operation, which needs a press of its own.
    assert_ne!(before, after);
}

/// Change… opens the list on the folder chosen; the arrows move and stop
/// at either end, Return chooses, and Esc leaves the choice as it was.
/// Opening it changes nothing, but Hire waits while it is open.
#[test]
fn the_list_opens_on_the_choice_the_arrows_move_and_esc_keeps_it() {
    let mut form = hire_into(listed(&["/work/a", "/work/b", "/work/c"]));
    let choices: Vec<_> = form
        .folder_choices()
        .iter()
        .map(|c| (c.path, c.picked, c.default))
        .collect();
    assert_eq!(
        choices,
        [
            ("/work/a", true, true),
            ("/work/b", false, false),
            ("/work/c", false, false)
        ]
    );
    assert_eq!(form.choosing_folder(), None);
    assert_eq!(
        form.step_folder(1),
        None,
        "the arrows move only an open list"
    );
    assert!(!form.choose_folder(1), "a closed list chooses nothing");

    assert_eq!(form.open_folders(), Some(0));
    assert_eq!(sends(&form), Err(CHOOSING), "Hire waits while it is open");
    assert_eq!(form.step_folder(-1), Some(0));
    assert_eq!(form.step_folder(5), Some(2));
    assert!(form.close_folders());
    assert!(!form.close_folders());
    assert_eq!(
        sends(&form),
        Ok(Some("/work/a".into())),
        "Esc keeps the choice"
    );

    form.open_folders();
    form.step_folder(1);
    assert!(form.choose_folder(1));
    assert_eq!(form.choosing_folder(), None);
    assert_eq!(
        form.open_folders(),
        Some(1),
        "it opens on the folder chosen"
    );
    form.close_folders();
    assert_eq!(sends(&form), Ok(Some("/work/b".into())));
}

/// A folder chosen after a refusal clears it: the refusal spoke of the
/// folder that was sent.
#[test]
fn choosing_another_folder_clears_the_last_refusal() {
    let mut form = hire_into(listed(&["/work/a", "/work/b"]));
    form.refuse(refusal("invalid_start_folder", None, "", "", "", None));
    form.open_folders();
    form.choose_folder(0);
    assert!(
        form.refused().is_some(),
        "the same folder again changes nothing"
    );
    form.open_folders();
    form.choose_folder(1);
    assert_eq!(form.refused(), None);
}

/// A project with one folder needs no list to choose from.
#[test]
fn a_project_with_one_folder_offers_no_list() {
    let mut form = hire_into(listed(&["/work/phrasebook"]));
    let shown = form.starts_in().unwrap();
    assert_eq!(shown.note(), (ONLY_FOLDER.into(), false));
    assert_eq!(ONLY_FOLDER, "The project\u{2019}s only folder.");
    assert!(!shown.changeable());
    assert_eq!(form.open_folders(), None);
    assert_eq!(sends(&form), Ok(Some("/work/phrasebook".into())));
}

/// A project made with no folder starts in a private folder Prefrontal
/// makes, and its hire names none, byte for byte the sampled hire.
#[test]
fn a_project_with_no_folder_starts_in_a_private_folder_and_names_none() {
    let params = &sent_for("hire-rootless-project-head");
    let form = ready(Form::new(
        Place::project("project-cove", "cove", None, Folders::Private),
        0,
        None,
    ));
    let shown = form.starts_in().unwrap();
    assert_eq!(shown.value().as_deref(), Some("A private folder"));
    assert_eq!(shown.note(), ("This project has no folders.".into(), false));
    assert!(!shown.changeable());
    let key = params["request_key"].as_str().unwrap().to_owned();
    let name = params["name"].as_str().unwrap();
    let (_, request, _) = form.request(PURPOSE, name, || key.clone()).unwrap();
    assert_eq!(request.params(), params);
}

/// A list that hasn't come is never a project without folders: the row
/// says so and Hire waits, and the first folder is chosen once it comes.
/// One the registry can't give, or one with no folder on this computer,
/// stops Hire, with a dash for the folder.
#[test]
fn an_unread_list_is_not_a_project_without_folders() {
    let mut form = hire_into(Folders::Reading);
    let shown = form.starts_in().unwrap();
    assert_eq!(shown, StartsIn::Reading);
    assert_eq!(shown.value(), None);
    assert_eq!(shown.note(), (READING.into(), false));
    assert_eq!(READING, "Reading folders\u{2026}");
    assert_eq!(sends(&form), Err(READING));
    assert!(form.set_folders(listed(&["/work/a", "/work/b"])));
    assert_eq!(sends(&form), Ok(Some("/work/a".into())));

    let form = hire_into(Folders::Unread);
    let shown = form.starts_in().unwrap();
    assert_eq!(shown.value().as_deref(), Some("\u{2014}"));
    assert_eq!(shown.note(), (UNREAD.into(), true));
    assert_eq!(sends(&form), Err(UNREAD));

    let form = hire_into(listed(&[]));
    let shown = form.starts_in().unwrap();
    assert_eq!(shown, StartsIn::NoneHere);
    assert_eq!(shown.value().as_deref(), Some("\u{2014}"));
    assert_eq!(shown.note(), (NONE_HERE.into(), true));
    assert_eq!(sends(&form), Err(NONE_HERE));
    for reason in [READING, UNREAD, NONE_HERE, GONE, CHOOSING] {
        assert!(start::row_says(reason), "{reason}");
    }
    assert!(!start::row_says(READING_PERSONAS));
}

/// A list that comes back with no folders at all doesn't hide the folder
/// chosen: its path stays in sight with why Hire waits, and there is
/// nothing to choose until the project lists a folder again.
#[test]
fn a_list_emptied_under_the_choice_keeps_it_in_sight() {
    let mut form = hire_into(listed(&["/work/a", "/work/b"]));
    assert!(form.set_folders(listed(&[])));
    let shown = form.starts_in().unwrap();
    assert_eq!(
        shown,
        StartsIn::Gone {
            path: "/work/a",
            count: 0
        }
    );
    assert_eq!(shown.value().as_deref(), Some("/work/a"));
    assert_eq!(shown.note(), (GONE.into(), true));
    assert!(!shown.changeable(), "no folder to choose instead");
    assert_eq!(form.open_folders(), None);
    assert_eq!(sends(&form), Err(GONE));

    form.set_folders(listed(&["/work/c"]));
    assert!(form.starts_in().unwrap().changeable());
    assert_eq!(sends(&form), Err(GONE), "no folder is put in its place");
    form.open_folders();
    form.choose_folder(0);
    assert_eq!(sends(&form), Ok(Some("/work/c".into())));

    // The same for a proposal's folder the project no longer lists at all.
    let mut form = changing(&proposed(Some("/work/b")), listed(&[]));
    assert_eq!(
        form.starts_in(),
        Some(StartsIn::Gone {
            path: "/work/b",
            count: 0
        })
    );
    assert_eq!(sends(&form), Err(GONE));
    form.set_folders(listed(&["/work/a"]));
    assert_eq!(sends(&form), Err(GONE));
}

/// The folders changing while the list is open close it on the folder
/// chosen, so a press or a key on a row of the old list can't choose the
/// folder that now stands at its place.
#[test]
fn a_list_that_changes_while_open_closes_on_the_choice() {
    let mut form = hire_into(listed(&["/work/a", "/work/b", "/work/c"]));
    form.open_folders();
    form.step_folder(1);
    assert_eq!(form.choosing_folder(), Some(1));
    assert!(form.set_folders(listed(&["/work/a", "/work/c"])));
    assert_eq!(form.choosing_folder(), None);
    assert!(
        !form.choose_folder(1),
        "a row of the old list chooses nothing"
    );
    assert_eq!(form.step_folder(1), None);
    assert_eq!(sends(&form), Ok(Some("/work/a".into())));

    // A list opened again offers the new rows.
    assert_eq!(form.open_folders(), Some(0));
    assert!(form.choose_folder(1));
    assert_eq!(sends(&form), Ok(Some("/work/c".into())));
}

/// The registry's row gives the folders in the project's own order, as it
/// spells them, approved or not; a project made with no folder is private,
/// and a row that lists no folders at all is unread, not empty.
#[test]
fn the_registry_row_gives_the_folders_in_its_own_order() {
    let row =
        |value: Value| -> crate::wire::projects::Project { serde_json::from_value(value).unwrap() };
    let project = row(json!({
        "projectId": "p", "name": "P",
        "roots": ["/work/z", "C:\\Work\\a"],
        "rootRecords": [
            {"root": "C:\\Work\\a", "approval": {"state": "approved"}},
            {"root": "/work/z", "approval": {"state": "unapproved"}}
        ]
    }));
    assert_eq!(Folders::of(&project), listed(&["/work/z", "C:\\Work\\a"]));
    let private = row(json!({"projectId": "p", "name": "P", "roots": [], "rootless": true}));
    assert_eq!(Folders::of(&private), Folders::Private);
    let unsaid = row(json!({"projectId": "p", "name": "P"}));
    assert_eq!(Folders::of(&unsaid), Folders::Unread);
    let elsewhere = row(json!({"projectId": "p", "name": "P", "roots": []}));
    assert_eq!(Folders::of(&elsewhere), Folders::Listed(Vec::new()));
}

/// Paths of macOS, Linux and Windows are kept and compared as written: a
/// path in another case, with another separator or a trailing separator is
/// another path, never taken for the one chosen.
#[test]
fn paths_of_every_system_are_compared_as_written() {
    for paths in [
        [
            "/Users/ada/My Site",
            "/Users/ada/my site",
            "/Users/ada/My Site/",
        ],
        ["/home/ada/site", "/home/ada/Site", "/home/ada//site"],
        [
            "C:\\Users\\ada\\Site",
            "c:\\users\\ana\\site",
            "C:/Users/ada/Site",
        ],
        [
            "\\\\nas\\share\\site",
            "\\\\NAS\\share\\site",
            "//nas/share/site",
        ],
    ] {
        let [chosen, other, again] = paths;
        let mut form = hire_into(listed(&[chosen]));
        assert_eq!(sends(&form), Ok(Some(chosen.to_owned())));
        form.set_folders(listed(&[other, again]));
        assert_eq!(
            form.starts_in(),
            Some(StartsIn::Gone {
                path: chosen,
                count: 2
            }),
            "{chosen}"
        );
    }
}

/// A workspace head keeps its Works in row and names no folder.
#[test]
fn a_workspace_head_names_no_folder() {
    let mut form = ready(Form::new(
        Place::cto("workspace-ocean", "Ocean", Some("/work".into())),
        0,
        None,
    ));
    assert_eq!(form.starts_in(), None);
    assert_eq!(form.open_folders(), None);
    let (_, request, _) = form.request("", "lead", || "lead".into()).unwrap();
    assert_eq!(request.params().get("start_folder"), None);
}

/// The open proposal Prefrontal's samples hold, with its folder as given.
fn proposed(start_folder: Option<&str>) -> Proposed {
    let list = serde_json::to_vec(&case("ask-list-open-proposals")["reply"]).unwrap();
    let (rows, _) = crate::wire::asks::pending(&list).unwrap();
    let Some(Decision::Hire(proposed)) = rows[0].ask.hire.clone() else {
        panic!("a hire proposal");
    };
    assert_eq!(
        proposed.start_folder.as_deref(),
        Some("/work/hire-app/project")
    );
    Proposed {
        start_folder: start_folder.map(str::to_owned),
        ..proposed
    }
}

fn changing(proposed: &Proposed, folders: Folders) -> Form {
    let place = Place::project("project-reef", "reef", head(), folders);
    ready(Form::changing(place, "ask-hire-started", proposed, Vec::new()).unwrap())
}

/// Change first opens on the folder the proposal froze, even when it isn't
/// the first, and the changed hire names it.
#[test]
fn change_first_starts_in_the_proposals_folder_not_the_first() {
    let form = changing(
        &proposed(Some("/work/b")),
        listed(&["/work/a", "/work/b", "/work/c"]),
    );
    assert_eq!(
        form.starts_in(),
        Some(StartsIn::Chosen {
            path: "/work/b",
            count: 3
        })
    );
    let (_, request, _) = form.request(PURPOSE, "hiree", || "k".into()).unwrap();
    assert_eq!(request.params()["start_folder"], "/work/b");
    assert_eq!(request.params()["proposal"], "ask-hire-started");

    // Frozen before the registry answered, it is checked once it does.
    let mut form = changing(&proposed(Some("/work/b")), Folders::Reading);
    assert_eq!(sends(&form), Err(READING));
    form.set_folders(listed(&["/work/a", "/work/c"]));
    assert_eq!(
        form.starts_in(),
        Some(StartsIn::Gone {
            path: "/work/b",
            count: 2
        })
    );
}

/// A proposal's folder the project no longer lists stays in sight and
/// stops Hire, even with one folder left, until the person chooses.
#[test]
fn change_first_on_a_removed_folder_waits_for_a_choice() {
    let mut form = changing(&proposed(Some("/work/old-site")), listed(&["/work/a"]));
    let shown = form.starts_in().unwrap();
    assert_eq!(shown.value().as_deref(), Some("/work/old-site"));
    assert!(shown.changeable());
    assert_eq!(sends(&form), Err(GONE));
    form.open_folders();
    form.choose_folder(0);
    assert_eq!(sends(&form), Ok(Some("/work/a".into())));
}

/// A proposal that froze no folder starts, as any hire does, on the
/// project's first folder, approved or not, and names it, also when the
/// registry answers only after the form opened.
#[test]
fn change_first_without_a_folder_starts_on_the_first_listed() {
    let row: crate::wire::projects::Project = serde_json::from_value(json!({
        "projectId": "project-reef", "name": "reef",
        "roots": ["/work/a", "/work/b"],
        "rootRecords": [
            {"root": "/work/a", "approval": {"state": "unapproved"}},
            {"root": "/work/b", "approval": {"state": "approved"}}
        ]
    }))
    .unwrap();
    let form = changing(&proposed(None), Folders::of(&row));
    assert_eq!(
        form.starts_in(),
        Some(StartsIn::Chosen {
            path: "/work/a",
            count: 2
        })
    );
    assert_eq!(sends(&form), Ok(Some("/work/a".into())));

    let mut form = changing(&proposed(None), Folders::Reading);
    assert_eq!(sends(&form), Err(READING));
    form.set_folders(Folders::of(&row));
    assert_eq!(sends(&form), Ok(Some("/work/a".into())));
}

/// Each of the five ways Prefrontal can refuse or stop a hire over its
/// folder reads apart from the others and from a hire that just failed.
#[test]
fn every_folder_refusal_reads_apart() {
    let codes = [
        "invalid_start_folder",
        "folder_missing",
        "folder_not_approved",
        "placement_root_changed",
        "rootless_workspace_unavailable",
    ];
    let words: Vec<String> = codes
        .iter()
        .map(|code| refusal(code, None, "hiree", OPENCODE, "Opus", None))
        .collect();
    let generic = refusal("no_such_code", None, "hiree", OPENCODE, "Opus", None);
    for (code, said) in codes.iter().zip(&words) {
        assert_ne!(*said, generic, "{code}");
        assert_eq!(
            words.iter().filter(|other| *other == said).count(),
            1,
            "{code}"
        );
    }
    assert_eq!(
        words[0],
        "That folder is no longer in the project. Choose another."
    );
}

/// What the row says among several folders, counted in words up to ten.
#[test]
fn the_count_of_folders_reads_in_words() {
    assert_eq!(
        start::choose(2),
        "Choose which of the project\u{2019}s two folders the chat starts in."
    );
    assert_eq!(
        start::choose(10),
        "Choose which of the project\u{2019}s ten folders the chat starts in."
    );
    assert_eq!(
        start::choose(12),
        "Choose which of the project\u{2019}s 12 folders the chat starts in."
    );
}
