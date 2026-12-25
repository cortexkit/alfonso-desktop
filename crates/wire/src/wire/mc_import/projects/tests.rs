//! Magic Context's recorded replies, each read whole.

use std::path::PathBuf;

use super::*;

fn bytes(name: &str) -> Vec<u8> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mc-import-projects-v2-pretag");
    std::fs::read(folder.join(name)).unwrap_or_else(|_| panic!("no sample {name}"))
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap()
}

/// Asks once, with `reply` as the answer, and gives the params asked with.
fn asked(reply: Result<Vec<u8>, CallError>) -> (Result<Projects, Failure>, Vec<Value>) {
    use std::task::{Context, Poll, Waker};
    let mut params = Vec::new();
    let mut reply = Some(reply);
    let mut future = Box::pin(projects_using(
        |one| {
            params.push(one);
            std::future::ready(reply.take().expect("one call"))
        },
        |_| std::future::ready(()),
    ));
    let Poll::Ready(result) = future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("a recorded call answers at once")
    };
    drop(future);
    (result, params)
}

#[test]
fn the_request_is_the_recorded_one() {
    let (_, params) = asked(Ok(bytes("projects.reply.json")));
    assert_eq!(params.len(), 1);
    let (target, _, body) = request(Op::McImportProjects, &params[0]);
    assert_eq!(target, request(Op::McImportScan, &json!({})).0);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        sample("projects.request.json")
    );
}

#[test]
fn every_recorded_reply_reads_whole() {
    let maple = || Project {
        id: Some("git:5dd1e9f0bd6f4800131f7c6887d174ffceac99d6".into()),
        folder: "/home/anna/maple".into(),
        folders: Folders {
            all: vec![
                "/home/anna/maple-fix".into(),
                "/media/anna/usb-disk/maple".into(),
                "/home/anna/maple".into(),
                "relative/maple-worktree".into(),
            ],
            missing: vec!["/home/anna/maple-fix".into()],
            unreachable: vec!["/media/anna/usb-disk/maple".into()],
        },
        counts: Counts {
            memories: 812,
            notes: 14,
        },
    };
    let recipes = || Project {
        id: Some("dir:31a188a521fe".into()),
        folder: "/home/anna/recipes".into(),
        folders: Folders {
            all: vec!["/home/anna/recipes".into()],
            ..Folders::default()
        },
        counts: Counts {
            memories: 0,
            notes: 1,
        },
    };
    let plugin = || (StoreState::Plugin, Some(95));
    let gone = |memories, notes| Counts { memories, notes };
    let lost = |id: &str, folders: Folders, counts| WithoutFolder {
        id: id.into(),
        folders,
        counts,
    };
    let letters = || Folders {
        all: vec![
            "/home/anna/old-laptop/letters".into(),
            "relative/letters-worktree".into(),
        ],
        missing: vec!["/home/anna/old-laptop/letters".into()],
        ..Folders::default()
    };
    let nowhere = Folders::default;
    let (ok, away) = (Listing::Ok, Listing::Unavailable);
    for (name, store, runner, projects, lost, without_folder) in [
        (
            "projects.reply.json",
            plugin(),
            &ok,
            vec![maple(), recipes()],
            vec![],
            gone(0, 0),
        ),
        (
            "projects.listing_unavailable.reply.json",
            plugin(),
            &away,
            vec![maple()],
            vec![lost("dir:31a188a521fe", nowhere(), gone(0, 1))],
            gone(0, 1),
        ),
        (
            "projects.without_folder.reply.json",
            plugin(),
            &ok,
            vec![maple(), recipes()],
            vec![
                lost("dir:675ef6e47e0e", letters(), gone(40, 2)),
                lost("dir:2b0699dfcc20", nowhere(), gone(3, 1)),
            ],
            gone(43, 3),
        ),
        (
            "projects.empty.reply.json",
            plugin(),
            &ok,
            vec![],
            vec![],
            gone(0, 0),
        ),
        (
            "projects.store_none.reply.json",
            (StoreState::None, None),
            &ok,
            vec![],
            vec![],
            gone(0, 0),
        ),
        (
            "projects.store_unreadable.reply.json",
            (StoreState::Unreadable, None),
            &ok,
            vec![],
            vec![],
            gone(0, 0),
        ),
    ] {
        let wanted = Projects {
            store: Store {
                state: store.0,
                schema: store.1,
            },
            listings: Listings {
                thalamus: Listing::Ok,
                model_runner: runner.clone(),
                harnesses: Default::default(),
            },
            projects,
            projects_without_folder: Some(lost),
            without_folder,
            truncated: false,
        };
        assert_eq!(asked(Ok(bytes(name))).0, Ok(wanted), "{name}");
        // The reply comes wrapped; a bare one isn't taken for it.
        let bare = serde_json::to_vec(&sample(name)["result"]).unwrap();
        assert!(super::projects(&bare).is_err(), "{name}");
    }
}

/// The Magic Context before this one names no project and looks at no folder,
/// and only counts what the projects without a folder hold.
#[test]
fn an_older_reply_reads_without_what_it_doesnt_say() {
    let mut reply = sample("projects.without_folder.reply.json");
    let result = reply["result"].as_object_mut().unwrap();
    result.remove("projects_without_folder");
    for project in result["projects"].as_array_mut().unwrap() {
        let project = project.as_object_mut().unwrap();
        for new in ["id", "missing_folders", "unreachable_folders"] {
            project.remove(new);
        }
    }
    let read = asked(Ok(serde_json::to_vec(&reply).unwrap())).0.unwrap();
    assert_eq!(read.projects_without_folder, None);
    assert_eq!((read.without_folder.memories, read.projects.len()), (43, 2));
    let maple = &read.projects[0];
    assert_eq!((&maple.id, maple.folders.all.len()), (&None, 4));
    assert!(maple.folders.missing.is_empty() && maple.folders.unreachable.is_empty());
}

/// No sample has the flag: the README says it comes with more than 500
/// projects. A row that can't be read fails the reply, and a refusal ends it.
#[test]
fn a_cut_list_says_so_and_a_broken_one_is_no_list() {
    let mut reply = sample("projects.reply.json");
    reply["result"]["truncated"] = json!(true);
    let read = |reply: &Value| asked(Ok(serde_json::to_vec(reply).unwrap())).0;
    assert!(read(&reply).unwrap().truncated);
    reply["result"]["projects"][1]["notes"] = json!("one");
    assert_eq!(read(&reply), Err(Failure::Unreadable));
    let refusal = serde_json::from_value(json!({"code": "caller_forbidden", "message": "no"}));
    assert_eq!(
        asked(Err(CallError::Module(refusal.unwrap()))).0,
        Err(Failure::Refused("caller_forbidden".into()))
    );
}
