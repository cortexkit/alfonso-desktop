//! Folders that can't be projects as they stand, in the recorded reply of
//! Magic Context: maple, whose worktree is gone and whose other copy is on a
//! drive that isn't connected, and two old projects without a folder.

use std::borrow::Cow;

use serde_json::{Value, json};

use super::super::launch::launch;
use super::super::memories::{self, Tick};
use super::super::places::{self, Choice, Choices, Entry, Folders, Places, Stands};
use super::super::review;
use super::*;
use crate::wire::import_run::OLD_PROJECTS;
use crate::wire::mc_import::projects::{Projects, projects};
use crate::wire::projects::Listing as Registry;

const MAPLE: &str = "/home/anna/maple";
const FIX: &str = "/home/anna/maple-fix";
const DRIVE: &str = "/media/anna/usb-disk/maple";
const TREE: &str = "relative/maple-worktree";
const LETTERS: &str = "/home/anna/old-laptop/letters";
const GARDEN: &str = "/home/anna/garden";
const SHOP: &str = "/home/anna/shop";
const MAPLE_ID: &str = "git:5dd1e9f0bd6f4800131f7c6887d174ffceac99d6";
const LETTERS_ID: &str = "dir:675ef6e47e0e";
const NAMELESS_ID: &str = "dir:2b0699dfcc20";

fn read() -> Projects {
    projects(fixture_bytes!(
        "mc-import-projects-v2/projects.without_folder.reply.json"
    ))
    .unwrap()
}

fn registry() -> Registry {
    serde_json::from_value(json!({
        "workspaces": [{"workspaceId": "wk-home", "name": "Home"}],
        "projects": [
            {"projectId": "pj-shop", "name": "shop", "workspaceId": "wk-home", "roots": [SHOP]},
            {"projectId": "pj-garden", "name": "Garden", "workspaceId": "wk-home",
             "roots": [GARDEN]},
        ],
    }))
    .unwrap()
}

/// The sheet's state at one moment.
struct Sheet {
    scan: Scan,
    read: Option<Projects>,
    known: Known,
    choices: Choices,
    picks: Picks,
    by_id: bool,
}

impl Sheet {
    fn new(chats: &[(&str, &str)]) -> Self {
        let chats = chats.iter().enumerate();
        let scan = Scan {
            chats: chats
                .map(|(at, (title, folder))| chat("pi", title, folder, (at as i64 + 1) * HOUR))
                .collect(),
            ..scan()
        };
        let mut picks = Picks::default();
        picks.seed(&scan);
        Self {
            scan,
            read: Some(read()),
            known: Known::read(
                Some(&registry()),
                &Default::default(),
                Some("/home/anna".into()),
            ),
            choices: Choices::new(),
            picks,
            by_id: true,
        }
    }

    fn choose(&mut self, old: &str, into: &str) {
        self.choices.insert(old.into(), Choice::Into(into.into()));
    }

    fn places(&self) -> Places {
        Places::read(&self.scan, self.read.as_ref(), &self.known, &self.choices)
    }

    /// Hands `with` the page's folders and the projects they go into.
    fn show<T>(&self, with: impl FnOnce(&Folders<'_>, &[chats::Group<'_>]) -> T) -> T {
        let places = self.places();
        let read = self.read.as_ref();
        let marked = places.marked(Cow::Borrowed(&self.scan));
        let placed = places.placed(marked.clone());
        let grouped = |scan: &'_ Scan| -> Vec<GroupKey> {
            chats::groups(scan, &self.known)
                .into_iter()
                .map(|group| group.key)
                .collect()
        };
        assert_eq!(
            grouped(&marked),
            grouped(&self.scan),
            "nothing moves for a choice"
        );
        let mut groups = chats::groups(&marked, &self.known);
        memories::offer(&mut groups, &marked, &[], read, &self.known);
        let folders = places::folders(
            groups,
            &places,
            read,
            &self.known,
            &self.choices,
            &self.picks,
            (self.by_id, true),
        );
        let mut groups = chats::groups(&placed, &self.known);
        memories::offer(&mut groups, &placed, &[], read, &self.known);
        places::bring(&mut groups, &folders, &places, &marked, &self.known);
        with(&folders, &groups)
    }

    /// Each folder's heading, its menu, and the line under it.
    fn lines(&self) -> Vec<(String, String, String, String)> {
        self.show(|folders, _| {
            folders
                .groups
                .iter()
                .map(|group| {
                    let row = memories::row(group, &self.picks).map(|row| row.sub);
                    let elsewhere = group.elsewhere.as_ref();
                    let under = row.or(group.note.clone()).or_else(|| {
                        elsewhere.map(|(_, folder)| super::super::counts::elsewhere_words(folder))
                    });
                    (
                        group.folder.clone(),
                        group.going_words().unwrap_or_else(|| group.says()),
                        group
                            .menu_words()
                            .map(|(before, shown)| format!("{before} {shown}"))
                            .unwrap_or_default(),
                        under.unwrap_or_default(),
                    )
                })
                .collect()
        })
    }

    fn line(&self, folder: &str) -> (String, String, String) {
        let lines = self.lines();
        let (_, says, menu, under) = lines
            .iter()
            .find(|line| line.0 == folder)
            .unwrap_or_else(|| panic!("no {folder} in {lines:#?}"))
            .clone();
        (says, menu, under)
    }

    fn menu(&self, old: &str) -> Vec<Entry> {
        self.show(|folders, _| {
            let key = GroupKey::Folder(old.into());
            let group = folders.groups.iter().find(|group| group.key == key);
            places::menu(group.expect("the folder"), &self.known)
        })
    }

    /// The projects set up with every name and workspace filled in.
    fn set_up(&self, groups: &[chats::Group]) -> Setup {
        let mut setup = Setup::default();
        setup.follow(groups, &self.picks, avatar);
        for (at, project) in setup.projects.iter_mut().enumerate() {
            project.workspace = Workspace::Existing("wk-home".into());
            for (n, one) in project.alfonsos.iter_mut().enumerate() {
                one.name = format!("Ada {at}{n}");
            }
        }
        setup
    }

    /// The projects of the start that Import sends: each one's id, its
    /// Fonsos' folders, and the old projects that come into it.
    fn sent(&self) -> Vec<(String, Vec<String>, Value)> {
        self.show(|_, groups| {
            let setup = self.set_up(groups);
            let sent = launch(&setup, groups, &registry(), &models(), || "k".into(), "x").unwrap();
            let projects = sent.start().params()["projects"]
                .as_array()
                .unwrap()
                .clone();
            projects
                .into_iter()
                .map(|project| {
                    let hires = project["hires"].as_array().cloned().unwrap_or_default();
                    let fonsos = project.get("head").cloned().into_iter().chain(hires);
                    (
                        project["projectId"].as_str().unwrap().to_owned(),
                        fonsos
                            .map(|one| one["folder"].as_str().unwrap().to_owned())
                            .collect(),
                        project.get("oldProjects").cloned().unwrap_or_default(),
                    )
                })
                .collect()
        })
    }

    fn cards(&self) -> Vec<(String, String, Vec<String>)> {
        self.show(|_, groups| {
            let setup = self.set_up(groups);
            let names = Default::default();
            review::cards(&setup, groups, &self.known, &models(), &names)
                .into_iter()
                .map(|card| {
                    let titles = card.lines.into_iter().map(|line| line.title).collect();
                    (card.name, card.knowledge, titles)
                })
                .collect()
        })
    }
}

fn own(words: (&str, &str, &str)) -> (String, String, String) {
    (words.0.into(), words.1.into(), words.2.into())
}

#[test]
fn an_old_folder_goes_into_its_living_project_unless_the_person_says_otherwise() {
    let mut sheet = Sheet::new(&[
        ("Leaves", MAPLE),
        ("Fix the sap", FIX),
        ("On the stick", DRIVE),
        ("In the worktree", TREE),
    ]);
    let come = "Its memories come with ~/maple.";
    assert_eq!(
        sheet.line("~/maple"),
        own(("New project", "", "Come with its chats"))
    );
    assert_eq!(
        sheet.line("~/maple-fix"),
        own(("gone, goes into maple", "Its chats go into: maple", come))
    );
    assert_eq!(
        sheet.line(DRIVE),
        own((
            "This folder is on a drive that isn’t connected",
            "or put its chats into: Choose…",
            come,
        ))
    );
    assert_eq!(
        sheet.line(TREE),
        own(("goes into maple", "Its chats go into: maple", come))
    );
    let picked = |sheet: &Sheet| {
        sheet.show(|folders, groups| {
            let rows = folders
                .groups
                .iter()
                .flat_map(|group| chats::rows(group, &sheet.known, &sheet.picks, now(), Zone::Utc));
            let off: Vec<_> = rows.filter(|row| !row.can).collect();
            (
                chats::about(groups, &sheet.picks),
                off.iter().map(|row| row.sub.clone()).collect::<Vec<_>>(),
            )
        })
    };
    assert_eq!(
        picked(&sheet),
        (
            "3 chats picked in 1 project".to_owned(),
            vec![
                "Connect the drive and scan again, or choose where these chats go first."
                    .to_owned()
            ]
        )
    );
    // One project, all of them in its own folder, and no id: that folder
    // leads to the memories.
    assert_eq!(
        sheet.sent(),
        [("pj-maple-x".into(), vec![MAPLE.to_owned(); 3], Value::Null)]
    );
    assert_eq!(
        sheet.cards()[0].2,
        [
            "Leaves",
            "Fix the sap · from ~/maple-fix",
            "In the worktree · from relative/maple-worktree",
        ]
    );

    let names = |sheet: &Sheet, old: &str| -> Vec<(String, Option<String>, bool)> {
        let entries = sheet.menu(old).into_iter();
        entries
            .map(|entry| (entry.name, entry.under, entry.on))
            .collect()
    };
    let line = |name: &str, under: &str, on| (name.to_owned(), Some(under.to_owned()), on);
    assert_eq!(
        names(&sheet, TREE),
        [
            ("A project of its own".to_owned(), None, false),
            line("maple", "~/maple", true),
            line("Garden", "~/garden", false),
            line("shop", "~/shop", false),
        ]
    );
    assert_eq!(names(&sheet, FIX)[0], line("maple", "~/maple", true));

    // A project of its own finds the same memories by its own folder.
    sheet.choices.insert(TREE.into(), Choice::Own);
    let both = "Both projects get the 812 memories and 14 notes.";
    assert_eq!(
        sheet.line(TREE),
        own((
            "New project",
            "Its chats go into: A project of its own",
            both
        ))
    );
    let sent = sheet.sent();
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|(_, _, old)| old.is_null()));
    assert!(names(&sheet, TREE)[0].2);
    for (name, knowledge, _) in sheet.cards() {
        assert_eq!(knowledge, format!("{} {both}", review::KNOWLEDGE), "{name}");
    }

    // The drive's chats go into another project, and take what is remembered
    // of maple there by its id.
    sheet.choose(DRIVE, GARDEN);
    assert_eq!(
        sheet.line(DRIVE),
        own((
            "not connected, goes into Garden",
            "Its chats go into: Garden",
            "Its 812 memories and 14 notes go into Garden, too.",
        ))
    );
    assert_eq!(picked(&sheet).0, "4 chats picked in 3 projects");
    // A second folder can't take the same ones into a third project.
    sheet.choose(FIX, SHOP);
    assert_eq!(
        sheet.line("~/maple-fix").2,
        "Its 812 memories and 14 notes go into shop, too."
    );
    assert_eq!(
        sheet.line(DRIVE).2,
        "Its memories come with ~/maple-fix.",
        "one project alone can name them"
    );
    let ids: Vec<Value> = sheet.sent().into_iter().map(|(_, _, old)| old).collect();
    assert_eq!(
        ids.iter().filter(|old| !old.is_null()).collect::<Vec<_>>(),
        [&json!([MAPLE_ID])]
    );
}

#[test]
fn a_gone_projects_chats_and_memories_wait_for_a_choice() {
    let mut sheet = Sheet::new(&[("Dear Ada", LETTERS), ("Weekly menu", "/home/anna/recipes")]);
    let letters = "~/old-laptop/letters";
    assert_eq!(
        sheet.line(letters),
        own((
            "This folder isn’t there any more",
            "Its chats go into: Choose…",
            "Choose where these chats go first.",
        ))
    );
    let old = "An old project";
    assert_eq!(
        sheet.line(old),
        own((
            "Its folder wasn’t found",
            "Its memories go into: Choose…",
            "Choose where these memories go first.",
        ))
    );
    // Both have rows here, so the line under the list has nothing to add.
    assert!(super::super::counts::notes(&read(), true).is_empty());
    assert_eq!(super::super::counts::notes(&read(), false).len(), 1);
    let places = |sheet: &Sheet| sheet.show(|folders, _| chats::order(&folders.groups));
    let key = |folder: &str| GroupKey::Folder(folder.into());
    let recipes = "/home/anna/recipes";
    let order = places(&sheet);
    assert_eq!(order.len(), 5, "two menus, a row and a chat: {order:?}");
    assert_eq!(order[0], chats::Place::Goes(key(LETTERS)));
    assert!(!order.contains(&chats::Place::Memories(key(LETTERS))));

    // Select all passes over what waits.
    let marked = sheet
        .places()
        .marked(Cow::Borrowed(&sheet.scan))
        .into_owned();
    let mut picks = sheet.picks.clone();
    let dear = chats::key(&sheet.scan.chats[0]);
    assert!(!picks.toggle(&dear, &marked));
    picks.set_all(&marked, true);
    let about = |sheet: &Sheet| sheet.show(|_, groups| chats::about(groups, &sheet.picks));
    assert_eq!(about(&sheet), "1 chat picked in 1 project");
    assert_eq!(
        sheet.sent(),
        [("pj-recipes-x".into(), vec![recipes.to_owned()], Value::Null)]
    );

    sheet.choose(LETTERS, GARDEN);
    let too = "Its 40 memories and 2 notes go into Garden, too.";
    assert_eq!(
        sheet.line(letters),
        own(("gone, goes into Garden", "Its chats go into: Garden", too))
    );
    assert_eq!(about(&sheet), "2 chats picked in 2 projects");
    let garden = |sheet: &Sheet| {
        let sent = sheet.sent();
        sent.into_iter().find(|(id, ..)| id == "pj-garden")
    };
    assert_eq!(
        garden(&sheet),
        Some((
            "pj-garden".into(),
            vec![GARDEN.to_owned()],
            json!([LETTERS_ID])
        ))
    );
    let card = sheet
        .cards()
        .into_iter()
        .find(|card| card.0 == "Garden")
        .unwrap();
    assert_eq!(
        card.1,
        format!(
            "{} So do the 40 memories and 2 notes of ~/old-laptop/letters.",
            review::KNOWLEDGE
        )
    );
    assert_eq!(card.2, ["Dear Ada · from ~/old-laptop/letters"]);

    // Without its chat the memories still come, until the person unticks them.
    let scan = sheet.scan.clone();
    assert!(sheet.picks.toggle(&dear, &scan));
    assert_eq!(sheet.line(letters).2, too);
    assert_eq!(
        garden(&sheet),
        Some(("pj-garden".into(), vec![], json!([LETTERS_ID])))
    );
    let mut picks = sheet.picks.clone();
    sheet.show(|folders, _| {
        let group = folders.groups.iter().find(|one| one.key == key(LETTERS));
        assert_eq!(group.unwrap().tick(&sheet.picks), Some(Tick::On));
        assert!(picks.toggle_memories(group.unwrap()));
    });
    sheet.picks = picks;
    assert_eq!(sheet.line(letters).2, "40 memories, 2 notes");
    assert_eq!(garden(&sheet), None);

    // The one without a known folder goes there as well, for itself.
    sheet.choose(NAMELESS_ID, GARDEN);
    assert_eq!(
        sheet.line(old),
        own((
            "goes into Garden",
            "Its memories go into: Garden",
            "Its 3 memories and 1 note go into Garden, too.",
        ))
    );
    assert_eq!(
        garden(&sheet),
        Some(("pj-garden".into(), vec![], json!([NAMELESS_ID])))
    );
}

/// Without the feature the chats can move, and the memories can't.
#[test]
fn memories_stay_behind_where_no_id_is_taken() {
    let mut sheet = Sheet::new(&[("Dear Ada", LETTERS), ("Fix the sap", FIX)]);
    sheet.by_id = false;
    let later =
        "What its agents remembered can’t come along yet. Import again after the next update.";
    let letters = "~/old-laptop/letters";
    assert_eq!(sheet.line(letters).2, later);
    assert_eq!(sheet.lines().len(), 4, "with maple's and the recipes' rows");
    sheet.choose(LETTERS, GARDEN);
    sheet.choose(FIX, SHOP);
    assert_eq!(sheet.line(letters).2, later);
    assert_eq!(sheet.line("~/maple-fix").2, later);
    assert!(sheet.sent().iter().all(|(_, _, old)| old.is_null()));
    let cards = sheet.cards();
    assert_eq!(cards.len(), 2);
    for (name, knowledge, _) in cards {
        assert_eq!(knowledge, gone::REMEMBERED, "{name}");
    }

    let declares = |prefrontal: &[&str], context: &[&str]| {
        let module = |id: &str, provides: &[&str]| {
            json!({"module_id": id, "roles": [], "control_ops": [],
                   "capabilities": {"provides": provides}})
        };
        places::offered(
            &serde_json::from_value(json!({"generation": 1, "modules": [
                module("prefrontal", prefrontal), module("magic-context", context),
            ]}))
            .unwrap(),
        )
    };
    assert!(declares(&[OLD_PROJECTS], &[OLD_PROJECTS]));
    assert!(!declares(&[OLD_PROJECTS], &[]));
    assert!(!declares(&[], &[OLD_PROJECTS]));
}

/// A folder that only a look at it, or the registry, found to be gone.
#[test]
fn a_folder_found_to_be_gone_later_keeps_its_choice() {
    let mut sheet = Sheet::new(&[("Beds", "/home/anna/beds")]);
    sheet.read = None;
    assert_eq!(sheet.places(), Places::default());
    let mut places = sheet.places();
    assert_eq!(places.send_on("/home/anna/beds", SHOP), ["/home/anna/beds"]);
    // The second time it is the first folder that goes on.
    assert_eq!(
        places.send_on(SHOP, GARDEN),
        ["/home/anna/beds", SHOP],
        "with the chats of the folder between"
    );
    sheet.choose("/home/anna/beds", GARDEN);
    assert_eq!(
        sheet.line("~/beds"),
        own((
            "gone, goes into Garden",
            "Its chats go into: Garden",
            places::LATER,
        ))
    );
    assert_eq!(sheet.cards()[0].1, gone::REMEMBERED);
    sheet.show(|folders, _| {
        let going = folders.groups[0].going.as_ref().unwrap();
        assert_eq!(going.stands, Stands::Gone);
    });
}

/// Magic Context still names the main folder as one that is there, or names the
/// folder nowhere: the choice made on a later page holds on the chats' page.
#[test]
fn a_choice_holds_whatever_magic_context_says_of_the_folder() {
    let mut sheet = Sheet::new(&[("Leaves", MAPLE), ("Beds", "/home/anna/beds")]);
    sheet.choose(MAPLE, GARDEN);
    sheet.choose("/home/anna/beds", SHOP);
    assert_eq!(
        sheet.line("~/maple"),
        own((
            "gone, goes into Garden",
            "Its chats go into: Garden",
            "Its 812 memories and 14 notes go into Garden, too.",
        ))
    );
    let sent = sheet.sent();
    let of = |id: &str| sent.iter().find(|one| one.0 == id).unwrap().2.clone();
    assert_eq!(of("pj-garden"), json!([MAPLE_ID]));
    assert_eq!(of("pj-shop"), Value::Null);
    let cards = sheet.cards();
    let shop = cards.iter().find(|card| card.0 == "shop").unwrap();
    assert_eq!(shop.1, gone::REMEMBERED);
}
