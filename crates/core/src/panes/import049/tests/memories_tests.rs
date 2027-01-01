//! Projects that come with their memories and notes and no chat: which rows
//! are ticked, what each page says of them, what the start sends, and the
//! run, over Prefrontal's recorded samples.

use serde_json::{Value, json};

use super::super::chats::Place;
use super::super::launch::{Refusal, launch};
use super::super::memories::{self, Memories, Tick};
use super::super::programs::{Installs, Missing, needed, nothing_came, off_words, without};
use super::super::review;
use super::super::run::{self, Button, Line, Mark, Supervisors};
use super::*;
use crate::wire::harness_programs::{OPENCODE, Programs};
use crate::wire::import_run::{KNOWLEDGE_ONLY, Run, StartFailure};
use crate::wire::mc_import::projects::Counts;
use crate::wire::projects::Listing as Registry;

const BILLING: &str = "/home/ada/Work/billing-api";
const NOTES: &str = "/home/ada/Work/field-notes";

fn scan_of(chats: Vec<Chat>) -> Scan {
    Scan { chats, ..scan() }
}

/// billing-api with a chat of each program, field-notes with only an
/// OpenCode chat and the recipes with only a Pi chat.
fn mixed() -> Scan {
    scan_of(vec![
        chat("opencode2", "Invoices", BILLING, HOUR),
        chat("pi", "Load", BILLING, 2 * HOUR),
        chat("opencode2", "Notes app", NOTES, 3 * HOUR),
        chat("pi", "Menu", "/home/ada/Work/recipes", 4 * HOUR),
    ])
}

/// The groups of `scan` while the programs `out` keep their chats out.
fn offered<'a>(scan: &'a Scan, known: &'a Known, out: &[&str]) -> Vec<chats::Group<'a>> {
    let mut groups = chats::groups(scan, known);
    memories::offer(&mut groups, scan, out, None, known);
    groups
}

fn ticks(groups: &[chats::Group], picks: &Picks) -> Vec<(String, Option<Tick>)> {
    groups
        .iter()
        .map(|group| (group.name(), group.tick(picks)))
        .collect()
}

fn group<'g, 'a>(groups: &'g [chats::Group<'a>], name: &str) -> &'g chats::Group<'a> {
    groups.iter().find(|group| group.name() == name).unwrap()
}

/// What a sheet with these picks sets up, with every name and workspace.
fn filled(groups: &[chats::Group], picks: &Picks) -> Setup {
    let mut setup = Setup::default();
    setup.follow(groups, picks, avatar);
    for (at, project) in setup.projects.iter_mut().enumerate() {
        if project.workspace == Workspace::Unpicked {
            project.workspace = Workspace::Existing("wk-personal".into());
        }
        for (n, one) in project.alfonsos.iter_mut().enumerate() {
            one.name = format!("Name {at} {n}");
        }
    }
    setup
}

/// A row starts ticked only where the project's chats can't come because
/// their program is missing, is ticked and fixed while a chat of it is
/// picked, and is the person's to tick everywhere else.
#[test]
fn a_row_starts_ticked_only_where_a_missing_program_keeps_every_chat_out() {
    let (raw, known) = (mixed(), known());
    let mut picks = Picks::default();
    picks.seed(&raw);
    let row = |name: &str, tick| (name.to_owned(), Some(tick));

    // Every program is there: each project's chats are picked.
    let groups = offered(&raw, &known, &[]);
    assert_eq!(
        ticks(&groups, &picks),
        [
            row("billing-api", Tick::WithChats),
            row("field-notes", Tick::WithChats),
            row("recipes", Tick::WithChats),
        ]
    );
    // Without its chat, a project whose chats can come starts empty.
    let mut fewer = picks.clone();
    fewer.toggle(&chats::key(&raw.chats[3]), &raw);
    assert_eq!(ticks(&groups, &fewer)[2], row("recipes", Tick::Off));

    // OpenCode is missing.
    let out = [OPENCODE];
    let shown = without(&raw, &out);
    let groups = offered(&shown, &known, &out);
    assert_eq!(
        ticks(&groups, &fewer),
        [
            row("billing-api", Tick::WithChats),
            row("recipes", Tick::Off),
            row("field-notes", Tick::On),
        ]
    );
    assert_eq!(
        chats::about(&groups, &fewer),
        "1 chat picked in 1 project, and the memories of 1 more"
    );

    // The person's own word wins, and a picked chat's row can't be changed.
    let mut own = fewer.clone();
    assert!(!own.toggle_memories(group(&groups, "billing-api")));
    assert!(own.toggle_memories(group(&groups, "recipes")));
    assert!(own.toggle_memories(group(&groups, "field-notes")));
    assert_eq!(ticks(&groups, &own)[1], row("recipes", Tick::On));
    assert_eq!(ticks(&groups, &own)[2], row("field-notes", Tick::Off));

    // A chat that came before brought them already, and a chat its own
    // harness can't hand over isn't one that waits for a program.
    let came = off(
        chat("opencode2", "Before", NOTES, HOUR),
        Reason::Imported,
        None,
    );
    let old = off(
        chat("opencode2", "Old", NOTES, HOUR),
        Reason::Unsupported,
        Some("unproven_version"),
    );
    let waits = chat("opencode2", "Waits", NOTES, HOUR);
    for (chats, first) in [
        (vec![came, waits.clone()], Tick::Off),
        (vec![old.clone()], Tick::Off),
        (vec![old, waits], Tick::On),
    ] {
        let raw = scan_of(chats);
        let shown = without(&raw, &out);
        let groups = offered(&shown, &known, &out);
        assert_eq!(groups[0].tick(&Picks::default()), Some(first));
    }
}

/// The row says what is known: its numbers once they are read, else no
/// number. A count of zero is left out.
#[test]
fn a_row_shows_only_counts_that_are_known() {
    let (raw, known) = (mixed(), known());
    let counted = |counts| {
        let mut groups = chats::groups(&raw, &known);
        groups[0].memories = Some(Memories {
            counts,
            first: false,
            waits: false,
        });
        memories::row(&groups[0], &Picks::default()).unwrap().sub
    };
    assert_eq!(
        counted(None),
        "What its agents remembered there, and its indexed commits."
    );
    for (memories, notes, words) in [
        (412, 38, "412 memories, 38 notes"),
        (1204, 0, "1,204 memories"),
        (1, 1, "1 memory, 1 note"),
        (0, 2, "2 notes"),
    ] {
        assert_eq!(counted(Some(Counts { memories, notes })), words);
    }

    let mut picks = Picks::default();
    picks.seed(&raw);
    let groups = offered(&raw, &known, &[]);
    let row = memories::row(&groups[0], &picks).unwrap();
    assert_eq!(row.sub, "Come with its chats");
    assert_eq!(
        row.spoken,
        "Memories and notes, billing-api, picked. Come with its chats"
    );

    // An old store that isn't there, or can't be read, brings nothing.
    for state in [
        StoreState::None,
        StoreState::Unreadable,
        StoreState::Other("moved".into()),
    ] {
        let mut lost = mixed();
        lost.store.state = state;
        let groups = offered(&lost, &known, &[]);
        assert!(groups.iter().all(|group| group.memories.is_none()));
    }
}

/// The row is the first under its folder for the arrow keys, also while it
/// can't be changed, so that a pick never moves the rows after it.
#[test]
fn the_keyboard_reaches_each_row_before_its_chats() {
    let (raw, known) = (mixed(), known());
    let groups = offered(&raw, &known, &[]);
    let order = chats::order(&groups);
    let memories = |at: usize| Place::Memories(groups[at].key.clone());
    let chat = |at: usize| Place::Chat(chats::key(&raw.chats[at]));
    assert_eq!(
        order,
        [
            memories(0),
            chat(0),
            chat(1),
            memories(1),
            chat(2),
            memories(2),
            chat(3),
        ]
    );
    assert_eq!(chats::step(&order, None, 1), Some(memories(0)));
    assert_eq!(chats::step(&order, Some(&chat(1)), 1), Some(memories(1)));
    assert_eq!(chats::step(&order, Some(&memories(1)), -1), Some(chat(1)));

    // A chat that can't come is passed over; its project's row isn't.
    let out = [OPENCODE];
    let shown = without(&raw, &out);
    let groups = offered(&shown, &known, &out);
    let order = chats::order(&groups);
    assert_eq!(order.len(), 5);
    assert_eq!(order[4], Place::Memories(groups[2].key.clone()));
}

/// Select all picks every chat and ticks the rows of projects whose chats
/// can't come; Deselect all leaves nothing picked.
#[test]
fn select_all_reaches_the_rows_no_chat_brings_along() {
    let (raw, known) = (mixed(), known());
    let out = [OPENCODE];
    let shown = without(&raw, &out);
    let groups = offered(&shown, &known, &out);
    let mut picks = Picks::default();
    assert!(
        chats::any_picked(&groups, &picks),
        "field-notes starts ticked"
    );
    let mut all = |select| {
        picks.set_all(&shown, select);
        picks.set_all_memories(&groups, select);
        (
            chats::about(&groups, &picks),
            chats::any_picked(&groups, &picks),
            chats::any_unpicked(&groups, &picks),
        )
    };
    assert_eq!(all(false), (chats::NONE_PICKED.into(), false, true));
    assert_eq!(
        all(true),
        (
            "2 chats picked in 2 projects, and the memories of 1 more".into(),
            true,
            false
        )
    );
    // A project whose chat the person takes away again starts empty.
    picks.toggle(&chats::key(&raw.chats[3]), &shown);
    assert_eq!(
        group(&groups, "recipes").tick(&picks),
        Some(Tick::Off),
        "Select all ticked only its chat"
    );
}

/// The head line, the button and Review's lines in every mix.
#[test]
fn every_mix_of_chats_and_memories_says_what_comes() {
    let known = known();
    let says = |raw: &Scan, out: &[&str]| {
        let shown = without(raw, out);
        let groups = offered(&shown, &known, out);
        let mut picks = Picks::default();
        picks.seed(raw);
        let setup = filled(&groups, &picks);
        let cards = review::cards(&setup, &groups, &known, &models(), &Default::default());
        [
            chats::about(&groups, &picks),
            review::about(&setup, &groups),
            review::import_words(&setup),
            cards
                .iter()
                .map(|card| format!("{}: {}, {}", card.name, card.knowledge, card.lines.len()))
                .collect::<Vec<_>>()
                .join("; "),
            review::promise(&setup).to_owned(),
        ]
    };
    let along = review::KNOWLEDGE;
    let mixed = mixed();
    assert_eq!(
        says(&mixed, &[]),
        [
            "4 chats picked in 3 projects".to_owned(),
            "Import makes 4 Fonsos in 3 projects, and brings each project’s knowledge.".into(),
            "Import 4 chats".into(),
            format!("billing-api: {along}, 2; field-notes: {along}, 1; recipes: {along}, 1"),
            review::PROMISE.into(),
        ]
    );
    assert_eq!(
        says(&mixed, &[OPENCODE]),
        [
            "2 chats picked in 2 projects, and the memories of 1 more".to_owned(),
            "Import makes 2 Fonsos in 2 projects with each project’s knowledge, and brings the memories and notes of 1 more.".into(),
            "Import 2 chats and the memories of 1 project".into(),
            format!(
                "billing-api: {along}, 1; recipes: {along}, 1; field-notes: Memories and notes only, 0"
            ),
            review::PROMISE.into(),
        ]
    );
    let one = scan_of(vec![
        chat("pi", "Load", BILLING, HOUR),
        chat("opencode2", "Notes app", NOTES, HOUR),
    ]);
    assert_eq!(
        says(&one, &[OPENCODE])[1..3],
        [
            "Import makes 1 Fonso in 1 project with the project’s knowledge, and brings the memories and notes of 1 more.",
            "Import 1 chat and the memories of 1 project",
        ]
    );
    let two = scan_of(vec![
        chat("opencode2", "Invoices", BILLING, HOUR),
        chat("opencode2", "Notes app", NOTES, HOUR),
    ]);
    assert_eq!(
        says(&two, &[OPENCODE]),
        [
            "The memories of 2 projects picked",
            "Import brings the memories and notes of 2 projects, and makes no Fonso.",
            "Import the memories of 2 projects",
            "billing-api: Memories and notes only, 0; field-notes: Memories and notes only, 0",
            review::PROMISE_ALONE,
        ]
    );
    let last = scan_of(vec![chat("opencode2", "Notes app", NOTES, HOUR)]);
    assert_eq!(
        says(&last, &[OPENCODE])[..3],
        [
            "The memories of 1 project picked",
            "Import brings the memories and notes of 1 project, and makes no Fonso.",
            "Import the memories of 1 project",
        ]
    );

    // Known counts stand on the card.
    let shown = without(&last, &[OPENCODE]);
    let mut groups = chats::groups(&shown, &known);
    groups[0].memories = Some(Memories {
        counts: Some(Counts {
            memories: 412,
            notes: 38,
        }),
        first: true,
        waits: false,
    });
    let setup = filled(&groups, &Picks::default());
    let cards = review::cards(&setup, &groups, &known, &models(), &Default::default());
    assert_eq!(
        cards[0].knowledge,
        "Memories and notes only \u{b7} 412 memories and 38 notes in use, and older ones that were put away."
    );
}

/// Without rows of memories the sheet is what it was: the same head line,
/// button, keys and projects.
#[test]
fn without_the_offer_nothing_of_the_sheet_changes() {
    let (raw, known) = (mixed(), known());
    let out = [OPENCODE];
    let shown = without(&raw, &out);
    let groups = chats::groups(&shown, &known);
    let mut picks = Picks::default();
    picks.seed(&raw);
    picks.set_all_memories(&groups, true);
    assert!(groups.iter().all(|group| {
        group.tick(&picks).is_none()
            && !group.alone(&picks)
            && memories::row(group, &picks).is_none()
    }));
    assert_eq!(
        chats::about(&groups, &picks),
        "2 chats picked in 2 projects"
    );
    assert!(
        chats::order(&groups)
            .iter()
            .all(|place| matches!(place, Place::Chat(_)))
    );
    let setup = filled(&groups, &picks);
    assert_eq!(setup.projects.len(), 2);
    assert_eq!(review::import_words(&setup), "Import 2 chats");
}

/// Only a Prefrontal that declares it takes such a project.
#[test]
fn the_offer_needs_prefrontals_declaration() {
    let catalog = |module: &str, provides: &[&str]| {
        serde_json::from_value::<subc_client_rs::CatalogList>(json!({
            "generation": 1,
            "modules": [{
                "module_id": module, "roles": [], "control_ops": [],
                "capabilities": {"provides": provides}
            }]
        }))
        .unwrap()
    };
    assert!(memories::offered(&catalog("prefrontal", &[KNOWLEDGE_ONLY])));
    assert!(!memories::offered(&catalog(
        "prefrontal",
        &["persona-authoring/v2"]
    )));
    assert!(!memories::offered(&catalog("prefrontal", &[])));
    assert!(!memories::offered(&catalog(
        "magic-context",
        &[KNOWLEDGE_ONLY]
    )));
}

/// Such a project's page has its folder and workspace alone, waits only for
/// the workspace, and says when the chats can join.
#[test]
fn a_page_without_a_chat_asks_only_for_the_workspace() {
    let (raw, known) = (mixed(), known());
    let out = [OPENCODE];
    let shown = without(&raw, &out);
    let groups = offered(&shown, &known, &out);
    let mut picks = Picks::default();
    picks.toggle_memories(group(&groups, "recipes"));
    let mut setup = Setup::default();
    setup.follow(&groups, &picks, || panic!("no Fonso, no avatar"));
    let names: Vec<_> = setup
        .projects
        .iter()
        .map(|project| {
            let held = groups.iter().find(|group| group.key == project.key);
            held.unwrap().name()
        })
        .collect();
    assert_eq!(names, ["recipes", "field-notes"]);
    assert!(setup::models_needed(&setup).is_empty());

    let page = |setup: &Setup, at: usize, name: &str| {
        let group = group(&groups, name);
        let page = setup::page(&setup.projects[at], group, &known, at, 2);
        assert!(page.cards.is_empty() && page.heads.is_empty() && page.head.is_none());
        let missing = missing_in(&setup.projects[at], group, setup, &Models::default());
        (page.alone, page.workspace_says, missing)
    };
    assert_eq!(
        page(&setup, 1, "field-notes"),
        (
            Some(
                "No Fonso is made here. When its chats can be brought over, import again, and they join these memories."
            ),
            "Pick one, or make a new one.",
            Some("Pick a workspace.".into())
        )
    );
    assert_eq!(
        page(&setup, 0, "recipes").0,
        Some(
            "No Fonso is made here. You can import again later with its chats, and they join these memories."
        )
    );
    setup.projects[1].workspace = Workspace::Existing("wk-personal".into());
    let (_, says, missing) = page(&setup, 1, "field-notes");
    assert_eq!(says, "The project belongs to this workspace.");
    assert_eq!(missing, None);

    // Nothing has to be installed or looked at for it.
    assert!(needed(&setup).is_empty());
    let programs = Programs::default();
    assert_eq!(
        Installs::for_import(&setup, &programs, &Missing::default()),
        None
    );
    assert_eq!(off_words(&setup, &programs, &Missing::default()), None);
}

/// A program found missing only on Review takes the chats off it; their
/// project stays where its memories are ticked.
#[test]
fn a_project_left_without_a_chat_stays_for_its_memories() {
    let (raw, known) = (mixed(), known());
    let groups = offered(&raw, &known, &[]);
    let mut picks = Picks::default();
    picks.seed(&raw);
    let whole = filled(&groups, &picks);
    let opencode = |chat: &ChatRef| chat.harness == OPENCODE2;

    let mut stays = whole.clone();
    let notes = GroupKey::Folder(NOTES.into());
    let gone = stays.leave_out(opencode, |project| *project == notes);
    assert_eq!(gone.len(), 2);
    assert_eq!(
        review::import_words(&stays),
        "Import 2 chats and the memories of 1 project"
    );
    // It stays when another program is found missing after that.
    stays.leave_out(|chat| chat.harness == PI, |_| false);
    assert_eq!(
        review::import_words(&stays),
        "Import the memories of 1 project"
    );

    let mut goes = whole;
    goes.leave_out(opencode, |_| false);
    assert_eq!(goes.projects.len(), 2);
    assert_eq!(review::import_words(&goes), "Import 2 chats");
}

fn registry(projects: &[(&str, &str)]) -> Registry {
    serde_json::from_value(json!({
        "workspaces": [{"workspaceId": "wk-acme", "name": "Acme"}],
        "projects": projects.iter().map(|(id, root)| json!({
            "projectId": id, "name": id.trim_start_matches("pj-"),
            "workspaceId": "wk-acme", "roots": [root]
        })).collect::<Vec<_>>()
    }))
    .unwrap()
}

/// What the app sends for `chats` in projects of the registry is, byte for
/// byte, the request in the recorded `sample`, after `known_differences`
/// are taken from the sample.
fn sends(
    sample: &str,
    projects: &[(&str, &str)],
    chats: Vec<Chat>,
    known_differences: impl Fn(&mut Value),
) {
    let listing = registry(projects);
    let known = Known::read(Some(&listing), &Default::default(), None);
    let raw = scan_of(chats);
    let out = [OPENCODE];
    let shown = without(&raw, &out);
    let groups = offered(&shown, &known, &out);
    let mut picks = Picks::default();
    picks.seed(&raw);
    let mut setup = Setup::default();
    setup.follow(&groups, &picks, avatar);
    for one in setup.projects.iter_mut().flat_map(|one| &mut one.alfonsos) {
        one.name = "Ada".into();
    }
    let choices = crate::wire::head_model::choices(
        &serde_json::to_vec(&json!({"result": {
            "catalog_version": "2", "runner_module": "thalamus-harness", "models": [
                {"provider": "anthropic", "model": "claude", "variants": ["fast"],
                 "service_tiers": ["standard"]}
            ],
        }}))
        .unwrap(),
    );
    let models = Models::from([("pi".to_owned(), ModelList::read(choices.unwrap(), false))]);
    let effort = Selection {
        variant: Some("fast".into()),
        ..Selection::plain("anthropic", "claude")
    };
    for one in setup.projects.iter_mut().flat_map(|one| &mut one.alfonsos) {
        assert!(setup::pick(&models, one, &effort));
    }
    let mut wanted = recorded(sample)["request"].clone();
    let key = wanted["params"]["requestKey"].as_str().unwrap().to_owned();
    let sent = launch(&setup, &groups, &listing, &models, || key.clone(), "x").unwrap();
    known_differences(&mut wanted);
    wanted.sort_all_objects();
    assert_eq!(
        sent.operation().choice,
        serde_json::to_string(&wanted).unwrap(),
        "{sample}: one operation, and nothing before the start"
    );
    assert_eq!(
        String::from_utf8(sent.start().body()).unwrap(),
        serde_json::to_string(&wanted).unwrap(),
        "{sample}"
    );
}

/// The app sends an avatar of its own, which Prefrontal otherwise draws. It names the
/// project's folder, where the sample has the chat's own folder inside it.
fn drawn_here(request: &mut Value) {
    let head = &mut request["params"]["projects"][0]["head"];
    assert_eq!(head["folder"], "/import-sample/nested");
    head["folder"] = json!("/import-sample");
    head["avatar"] = avatar().wire();
}

#[test]
fn a_start_with_memories_alone_is_the_recorded_request() {
    let ada = || {
        let mut chat = chat("pi", "Ada", "/import-sample/nested", HOUR);
        chat.session = "chat-049".into();
        chat
    };
    sends(
        "start-knowledge-only.json",
        &[("pj-maple-notes", "/maple")],
        vec![chat("opencode2", "Maple", "/maple", HOUR)],
        |_| {},
    );
    sends(
        "start-chat-after-knowledge.json",
        &[("pj-maple-notes", "/import-sample")],
        vec![ada()],
        drawn_here,
    );
    sends(
        "start-knowledge-and-chat.json",
        &[("pj-ada", "/import-sample"), ("pj-maple-notes", "/maple")],
        vec![ada(), chat("opencode2", "Maple", "/maple", HOUR)],
        |request| {
            drawn_here(request);
            // The sample gives the project without a chat an empty list of
            // hires, which Prefrontal takes as well. The app never sends
            // hires without a head, so it leaves the list out.
            let alone = request["params"]["projects"][1].as_object_mut().unwrap();
            assert_eq!(alone.remove("hires"), Some(json!([])));
        },
    );
}

/// The press names a folder that is no project yet as well: it is registered
/// into its workspace first, under the same one operation.
#[test]
fn a_new_folder_is_registered_before_a_start_without_chats() {
    let known = known();
    let raw = scan_of(vec![chat("opencode2", "Notes app", NOTES, HOUR)]);
    let shown = without(&raw, &[OPENCODE]);
    let groups = offered(&shown, &known, &[OPENCODE]);
    let setup = filled(&groups, &Picks::default());
    let sent = launch(
        &setup,
        &groups,
        &registry(&[]),
        &Models::default(),
        || "k".into(),
        "x",
    )
    .unwrap();
    let parts: Vec<Value> = sent
        .operation()
        .choice
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["method"], "register");
    assert_eq!(parts[0]["params"]["workspaceId"], "wk-personal");
    assert_eq!(
        parts[1]["params"]["projects"],
        json!([{"projectId": "pj-field-notes-x"}])
    );
    assert_eq!(sent.projects["pj-field-notes-x"], "field-notes");
    assert!(sent.avatars.is_empty());
}

/// A refusal that names a project without a chat stands on its card, any
/// other in the foot.
#[test]
fn a_refused_project_says_so_on_its_card() {
    let refused = |project: Option<&str>| {
        Refusal::of(
            &StartFailure::Refused {
                code: "project_not_found".into(),
                message: String::new(),
                project: project.map(str::to_owned),
                import: None,
                cannot_ask: false,
            },
            &BTreeMap::new(),
        )
    };
    let project = |alone: bool| setup::Project {
        key: GroupKey::Project("pj-f".into()),
        workspace: Workspace::Existing("wk-personal".into()),
        head: None,
        alfonsos: if alone {
            Vec::new()
        } else {
            set_up(&scan(), &known()).projects[0].alfonsos.clone()
        },
    };
    assert_eq!(
        refused(Some("pj-f"))
            .on_card_of(&project(true), Some("pj-f"), None)
            .as_deref(),
        Some("This project no longer exists.")
    );
    assert_eq!(
        refused(Some("pj-f")).on_card_of(&project(false), Some("pj-f"), None),
        None
    );
    assert_eq!(
        refused(Some("pj-other")).on_card_of(&project(true), Some("pj-f"), None),
        None
    );
    assert_eq!(
        refused(None).on_card_of(&project(true), Some("pj-f"), None),
        None
    );
    assert_eq!(
        refused(None).words,
        "One of the chosen projects no longer exists."
    );
}

fn read(sample: &Value) -> Run {
    let reply = json!({"result": sample["replies"][0]}).to_string();
    crate::wire::import_run::status_reply(Ok(reply.into_bytes())).unwrap()
}

fn shown(run: &Run, counts: bool) -> run::View {
    let names = BTreeMap::from([
        ("pj-ada".to_owned(), "ada".to_owned()),
        ("pj-maple-notes".to_owned(), "maple-notes".to_owned()),
    ]);
    run::view(
        run,
        &names,
        Supervisors {
            now: &|_| None,
            seen: &BTreeMap::new(),
            installable: &|_| false,
            counts,
            model_name: &|_, model| model.model.clone(),
        },
    )
}

/// Every recorded status of an import with a project without a chat reads as
/// the run page shows it.
#[test]
fn the_run_page_reads_every_recorded_status() {
    let lines = |view: &run::View| {
        view.groups
            .iter()
            .flat_map(|group| {
                group.lines.iter().map(|line: &Line| {
                    (
                        format!("{}: {}: {}", group.name, line.name, line.says),
                        line.mark,
                        line.button.clone(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let line = |words: &str, mark, button| (words.to_owned(), mark, button);
    let maple = || Some(Button::Memories("pj-maple-notes".into()));
    let ada = || Some(Button::Open("agent_imported".into()));
    for (sample, head, rows) in [
        (
            "status-knowledge-only-running.json",
            "Importing \u{b7} 0 of 1 done",
            vec![line(
                "maple-notes: Knowledge: Waits its turn",
                Mark::Pending,
                None,
            )],
        ),
        (
            "status-knowledge-only-done.json",
            "1 project is done",
            vec![line(
                "maple-notes: Knowledge: 812 memories and 14 notes are here now.",
                Mark::Done,
                maple(),
            )],
        ),
        (
            "status-knowledge-only-stopped.json",
            "0 of 1 project is done \u{b7} 1 couldn’t come",
            vec![line(
                "maple-notes: Knowledge: Couldn’t bring its memories and notes.",
                Mark::Failed,
                None,
            )],
        ),
        (
            "status-knowledge-and-chat-running.json",
            "Importing \u{b7} 0 of 3 done",
            vec![
                line("ada: Knowledge: Waits its turn", Mark::Pending, None),
                line(
                    "ada: Ada: Waits for the project’s knowledge",
                    Mark::Pending,
                    None,
                ),
                line(
                    "maple-notes: Knowledge: Waits its turn",
                    Mark::Pending,
                    None,
                ),
            ],
        ),
        (
            "status-knowledge-and-chat-done.json",
            "1 Fonso is ready \u{b7} 1 more project is done",
            vec![
                line(
                    "ada: Knowledge: 812 memories and 14 notes are here now.",
                    Mark::Done,
                    None,
                ),
                line(
                    "ada: Ada: Ready \u{b7} its chat continues here",
                    Mark::Done,
                    ada(),
                ),
                line(
                    "maple-notes: Knowledge: 812 memories and 14 notes are here now.",
                    Mark::Done,
                    maple(),
                ),
            ],
        ),
        (
            "status-chat-after-knowledge-done.json",
            "1 Fonso is ready",
            vec![
                line(
                    "maple-notes: Knowledge: 812 memories and 14 notes are here now.",
                    Mark::Done,
                    None,
                ),
                line(
                    "maple-notes: Ada: Ready \u{b7} its chat continues here",
                    Mark::Done,
                    ada(),
                ),
            ],
        ),
    ] {
        let run = read(&recorded(sample));
        let view = shown(&run, true);
        assert_eq!(view.line, head, "{sample}");
        assert_eq!(lines(&view), rows, "{sample}");
        assert_eq!(nothing_came(&run), None, "{sample}");
    }
    // One of a run's two projects without a chat stopped, and then both did.
    let mut both = recorded("status-knowledge-and-chat-done.json");
    let stopped = recorded("status-knowledge-only-stopped.json");
    both["replies"][0]["import"]["state"] = json!("stopped");
    let rows = both["replies"][0]["import"]["rows"].as_array_mut().unwrap();
    let mut other = stopped["replies"][0]["import"]["rows"][0].clone();
    other["projectId"] = json!("pj-other");
    rows.push(other.clone());
    assert_eq!(
        shown(&read(&both), true).line,
        "1 of 1 Fonso is ready \u{b7} 1 of 2 more projects are done \u{b7} 1 couldn’t come"
    );
    let rows = both["replies"][0]["import"]["rows"].as_array_mut().unwrap();
    rows[2] = stopped["replies"][0]["import"]["rows"][0].clone();
    assert_eq!(
        shown(&read(&both), true).line,
        "1 of 1 Fonso is ready \u{b7} 2 couldn’t come"
    );
    let done = shown(&read(&recorded("status-knowledge-only-done.json")), true);
    assert_eq!(run::foot_return(&done), Some("Open"));
    // Where the sheet doesn't take such projects, a project's row over its
    // chats says what it always did.
    let before = shown(
        &read(&recorded("status-chat-after-knowledge-done.json")),
        false,
    );
    assert_eq!(before.groups[0].lines[0].says, run::KNOWLEDGE_DONE);
}

/// How much a project holds where a count is zero, one or missing, which no
/// sample has: written by hand onto the recorded rows.
#[test]
fn a_done_project_counts_what_is_there() {
    let says = |sample: &str, brought: Value| {
        let mut sample = recorded(sample);
        sample["replies"][0]["import"]["rows"][0]["brought"] = brought;
        let view = shown(&read(&sample), true);
        let line = &view.groups[0].lines[0];
        assert_eq!(line.mark, Mark::Done, "never a warning");
        (line.says.clone(), line.button.is_some())
    };
    for (brought, words, opens) in [
        (
            json!({"memories": 812, "notes": 0}),
            "812 memories are here now.",
            true,
        ),
        (
            json!({"memories": 1, "notes": 14}),
            "1 memory and 14 notes are here now.",
            true,
        ),
        (
            json!({"memories": 0, "notes": 1}),
            "1 note is here now.",
            true,
        ),
        (
            json!({"memories": 1204}),
            "1,204 memories are here now.",
            true,
        ),
        (json!({"notes": 0}), run::HERE, true),
        (json!({}), run::HERE, true),
        (Value::Null, run::HERE, true),
        (
            json!({"memories": 0, "notes": 0}),
            "Nothing was remembered for this project.",
            false,
        ),
    ] {
        assert_eq!(
            says("status-knowledge-only-done.json", brought.clone()),
            (words.to_owned(), opens)
        );
        assert_eq!(
            says("status-chat-after-knowledge-done.json", brought),
            (words.to_owned(), false),
            "the same words over the project's chats"
        );
    }
}
