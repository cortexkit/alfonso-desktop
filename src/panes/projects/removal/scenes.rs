//! Offline previews of the records review, with replies shaped like
//! the services' recordings. The pictures cannot send a removal.

use std::{cell::RefCell, mem, rc::Rc};

use alfonso_core::{
    panes::projects::removal::editor::{
        Answered, Confirmation, Control, Link, Member, Opening, Pressed, Read, Roster, Shown,
        Toggle, Write,
    },
    wire::{
        Op,
        projects::removal::{Plan, Target, preview, review::GroupId},
    },
};
use serde_json::{Value, json};

use super::review::{Hosted, Port};
use crate::{dialog::Dialog, state::App};

const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const THERE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const NOW: u64 = 1_800_000_060_000;
const PROJECT: &str = "quincefold";

#[derive(Clone, Copy)]
struct Names<'a> {
    project: &'a str,
    here: &'a str,
    there: &'a str,
    workspace: &'a str,
}

fn names(long: bool) -> Names<'static> {
    if long {
        Names {
            project: "QuincefoldFieldNotesAndResearchForTheWholeYearWithoutSpaces",
            here: "KitchenTableWithTheLargeDisplayAtTheEndOfTheHallway",
            there: "GardenShedWithTheSmallComputerBesideTheWindow",
            workspace: "HomeProjectsAndNotesFromAllTheComputersInTheHouse",
        }
    } else {
        Names {
            project: PROJECT,
            here: "Kitchen table",
            there: "Garden shed",
            workspace: "Home",
        }
    }
}

fn plan(names: Names<'_>) -> Value {
    json!({
        "project": {"project_id": PROJECT, "name": names.project},
        "workspace": {"workspace_id": "home", "name": names.workspace},
        "shared": true,
        "computers": [
            {"machine_id": HERE, "name": names.here, "folders": 1},
            {"machine_id": THERE, "name": names.there, "folders": 1}
        ],
        "effects": [
            {"code": "registration_removed"}, {"code": "folders_kept"}, {"code": "workspace_kept"},
            {"code": "folder_approvals_removed", "count": 1}
        ],
        "plan_digest": "a".repeat(64),
    })
}

fn preview_plan(names: Names<'_>) -> Plan {
    preview(
        &Target::Project(PROJECT.into()),
        Ok(json!({"result": plan(names)}).to_string().into_bytes()),
    )
    .unwrap()
}

fn background(s: &mut App) -> u64 {
    if let Some((palette, kit)) = crate::theme::window(
        &crate::palette::Theme::DEFAULT_LIGHT,
        s.palette.accent,
        Some(&s.palette),
    ) {
        *s.palette = palette;
        *s.kit = kit;
    }
    super::super::scenes::scene(s, "project");
    super::super::visible(s, s.windows.first_id()).expect("Projects is visible in the scene")
}

#[derive(Clone, Default)]
struct Replies(Rc<RefCell<Vec<Read>>>);

impl Port for Replies {
    fn read(&mut self, read: Read) {
        self.0.borrow_mut().push(read);
    }

    fn write(&mut self, _: Write) {
        unreachable!("a picture cannot send a removal");
    }
}

pub(super) fn records(s: &mut App, long: bool) {
    let pane = background(s);
    let names = names(long);
    let link = Link {
        computer: HERE.into(),
        epoch: 1,
    };
    let members = [(HERE, names.here), (THERE, names.there)]
        .map(|(id, name)| Member {
            id: id.into(),
            name: Some(name.into()),
        })
        .to_vec();
    let mut keys = 0;
    let opening = Opening {
        id: 1,
        plan: preview_plan(names),
        link: link.clone(),
        roster: Roster { link, members },
        keys: Box::new(move || {
            keys += 1;
            format!("scene-removal-{keys}")
        }),
    };
    let replies = Replies::default();
    let mut hosted = Hosted::open(opening, pane, NOW, Box::new(replies.clone()));
    replay(&mut hosted, &replies, names);

    // The sample shows the review after choices have been made, not the
    // default checks it would open with for a person.
    for (computer, group) in [
        (HERE, GroupId::MemoriesShared),
        (HERE, GroupId::QuickSessions),
        (HERE, GroupId::Chats),
        (THERE, GroupId::QuickSessions),
        (THERE, GroupId::Records),
    ] {
        hosted.update(|editor| {
            let draw = editor.draw(NOW);
            assert_eq!(
                editor.toggle(
                    Toggle {
                        opening: draw.opening,
                        revision: draw.revision,
                        control: Control::Group {
                            computer: computer.into(),
                            group
                        },
                        checked: true,
                    },
                    NOW
                ),
                Pressed::Changed
            );
        });
        replay(&mut hosted, &replies, names);
    }
    assert!(matches!(
        hosted.picture().shown,
        Shown::Review {
            confirmation: Confirmation::Ready { .. },
            ..
        }
    ));
    s.open_dialog(
        s.windows.first_id(),
        Dialog::RemovalReview(Box::new(hosted)),
    );
}

fn replay(hosted: &mut Hosted, replies: &Replies, names: Names<'_>) {
    loop {
        let reads = mem::take(&mut *replies.0.borrow_mut());
        if reads.is_empty() {
            break;
        }
        for read in reads {
            let result = if read.request.op() == Op::ProjectRemovePreview {
                combined(&read, names)
            } else if read.request.op().name() == "chats.removal_preview" {
                // These chats have no tool or delivery records.
                json!({
                    "computer": read.computer, "projectId": PROJECT, "reviewDigest": "b".repeat(64),
                    "groups": [
                        {"group": "display", "chats": 0, "cards": 0, "outputs": 0, "outputBytes": 0, "notices": 0},
                        {"group": "send_records", "chats": 0, "held": 0, "records": 0}
                    ]
                })
            } else {
                match read.request.op().far_module() {
                    Some("magic-context") => memory_review(&read.computer),
                    Some("prefrontal") => chat_review(&read.computer),
                    module => unreachable!("no removal review reply from {module:?}"),
                }
            };
            assert_eq!(
                hosted.answer(
                    read.ticket,
                    Ok(json!({"result": result}).to_string().into_bytes()),
                    NOW
                ),
                Answered::Accepted
            );
        }
    }
}

fn combined(read: &Read, names: Names<'_>) -> Value {
    let mut result = plan(names);
    let rows: Vec<_> = read.request.params()["owners"].as_array().unwrap().iter().map(|owner| {
        let ids = owner.get("shared_with").map_or_else(|| vec![owner["computer"].clone()], |ids| ids.as_array().unwrap().clone());
        json!({
            "computers": ids.iter().map(|id| json!({"id": id, "name": if id == HERE { names.here } else { names.there }})).collect::<Vec<_>>(),
            "module": owner["module"], "scope": owner["scope"],
            "selected_groups": owner["selected"].as_array().unwrap().len(),
        })
    }).collect();
    result["affected"] = json!(rows);
    result["plan_digest"] = json!("c".repeat(64));
    result["operator_summary"] = json!("Remove the project and delete the selected records.");
    result
}

fn memory_review(computer: &str) -> Value {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/mc-project-removal-v2/review-sharing-on.json"
    ))
    .unwrap();
    let result = &mut sample["result"];
    result["computer"] = json!(computer);
    let groups = result["groups"].as_array_mut().unwrap();
    groups.retain(|group| match group["group"].as_str().unwrap() {
        "memories_shared" | "answers_shared" | "records" => true,
        "chats" => computer == HERE,
        _ => false,
    });
    if let Some(chats) = groups.iter_mut().find(|group| group["group"] == "chats") {
        chats["chats"].as_array_mut().unwrap().truncate(1);
        chats["counts"] = json!({"chats": 1, "notes_in_chats": 0, "summaries": 1});
        chats["label"] = json!("Summaries and search index of 1 chat");
    }
    result.take()
}

fn chat_review(computer: &str) -> Value {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/prefrontal-project-removal-v1.1/review.json"
    ))
    .unwrap();
    let result = &mut sample["reply"]["result"];
    result["computer"] = json!(computer);
    result["held"] = json!({"quick_sessions": 0, "worker_chats": 0});
    let groups = result["groups"].as_array_mut().unwrap();
    groups.retain(|group| group["group"] == "quick_sessions");
    if computer == THERE {
        groups[0]["chats"].as_array_mut().unwrap().push(json!({
            "harness": "broca", "runner": "broca", "session_id": "another-quick-session",
        }));
        groups[0]["counts"]["chats"] = json!(2);
    }
    result.take()
}
