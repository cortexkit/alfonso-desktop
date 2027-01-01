use std::collections::BTreeMap;

use chrono::TimeZone;

use super::chats::{self, GroupKey, Picks};
use super::found::{self, Off};
use super::setup::Listing as ModelList;
use super::setup::{self, Alfonso, Models, Setup, Workspace};
use super::*;

#[test]
fn our_import_copy_calls_it_legacy_magic_context_not_its_version() {
    for words in [
        TITLE,
        OPEN,
        found::READING,
        found::STORE_PLUGIN,
        found::STORE_NONE,
        found::STORE_UNREADABLE,
        review::PROMISE,
        review::PROMISE_ALONE,
        run::AFTER,
        gone::REMEMBERED,
        programs::REMEMBERED,
    ] {
        assert!(!words.contains("0.49"), "{words}");
        assert!(
            words.contains("Legacy Magic Context") || words.contains("the old plugin"),
            "{words}"
        );
    }
}
use crate::panes::details_dialog::harness::Offered;
use crate::wire::harness_switch::ModelRef;
use crate::wire::head_model::Billing;
use crate::wire::head_model::Selection;
use crate::wire::import_run::NewAvatar;
use crate::wire::mc_import::{
    Chat, Failure, History, Imported, Listing as ScanListing, Listings, Reason, Scan, Store,
    StoreState, Subagent,
};

mod counts_tests;
mod launch_tests;
mod memories_tests;
mod model_tests;
mod places_tests;
mod program_tests;
mod run_tests;
mod together_tests;
mod walk_tests;

#[test]
fn the_first_page_needs_a_definite_empty_answer_for_every_eligible_program() {
    use crate::wire::head_model::{Choices, EmptyReason};

    let mut scan = scan();
    scan.chats = vec![
        chat(OPENCODE2, "First", "/home/ada/work", HOUR),
        chat(OPENCODE2, "Second", "/home/ada/work", HOUR),
        chat(OH_MY_PI, "Third", "/home/ada/notes", HOUR),
        off(
            chat(PI, "Fourth", "/home/ada/notes", HOUR),
            Reason::Imported,
            None,
        ),
    ];
    let harnesses = found::model_harnesses(&scan, &[]);
    assert_eq!(harnesses, ["opencode2", "broca"]);
    assert_eq!(found::model_harnesses(&scan, &["opencode"]), ["broca"]);

    let answer = |reason| {
        ModelList::read(
            Choices {
                catalog_version: "41".into(),
                runner_module: "example-picker".into(),
                models: Vec::new(),
                empty_reason: Some(reason),
            },
            false,
        )
    };
    let missing = answer(EmptyReason::NoLoginFits);
    let mut lists = Models::from([("opencode2".into(), missing.clone())]);
    assert!(!found::needs_sign_ins(&harnesses, &lists));
    for other in [
        ModelList::EMPTY,
        ModelList::InFlight,
        ModelList::Failed("Unavailable".into()),
        answer(EmptyReason::ListPending),
    ] {
        lists.insert("broca".into(), other);
        assert!(!found::needs_sign_ins(&harnesses, &lists));
    }
    lists.insert("broca".into(), missing);
    assert!(found::needs_sign_ins(&harnesses, &lists));
    assert!(!found::needs_sign_ins(&[], &lists));
}

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// Noon UTC on 8 Dec 2026, the sheet's "now" in these tests.
fn now() -> i64 {
    chrono::Utc
        .with_ymd_and_hms(2026, 12, 8, 12, 0, 0)
        .unwrap()
        .timestamp_millis()
}

pub(super) fn chat(harness: &str, title: &str, folder: &str, ago: i64) -> Chat {
    Chat {
        harness: harness.into(),
        session: format!("ses-{title}"),
        title: title.into(),
        folder: folder.into(),
        created_ms: now() - 30 * DAY,
        updated_ms: now() - ago,
        messages: 860,
        subagent: Subagent::No,
        history: Some(History {
            summaries: 2,
            highest_tag: 40,
        }),
        importable: true,
        reason: None,
        code: None,
        imported: None,
        writer_version: None,
        old_projects: Vec::new(),
    }
}

fn off(mut chat: Chat, reason: Reason, code: Option<&str>) -> Chat {
    chat.importable = false;
    chat.reason = Some(reason);
    chat.code = code.map(str::to_owned);
    chat.history = None;
    chat
}

/// The picture's two projects: billing-api, already a project, and
/// field-notes, a folder that is none yet.
pub(super) fn scan() -> Scan {
    let mut retired = off(
        chat("pi", "Photo import", "/home/ada/Work/field-notes", 6 * DAY),
        Reason::Imported,
        None,
    );
    retired.imported = Some(Imported {
        agent_id: "agent-maple".into(),
        session_ref: "session:maple/pi".into(),
        at_ms: now() - 6 * DAY,
    });
    let mut subagent = chat(
        "pi",
        "Search the notes",
        "/home/ada/Work/field-notes",
        6 * DAY,
    );
    subagent.subagent = Subagent::Maybe;
    let mut sync = chat(
        "pi",
        "Sync conflicts",
        "/home/ada/Work/field-notes",
        5 * DAY,
    );
    sync.history = Some(History {
        summaries: 1,
        highest_tag: 9,
    });
    let mut load = chat(
        "pi",
        "Load test for the ledger",
        "/home/ada/Work/billing-api/load",
        3 * DAY,
    );
    load.history = None;
    let mut billing = chat(
        "opencode2",
        "Billing API: invoices and retries",
        "/home/ada/Work/billing-api",
        2 * HOUR,
    );
    billing.messages = 2140;
    Scan {
        store: Store {
            state: StoreState::Plugin,
            schema: Some(105),
        },
        listings: Listings {
            thalamus: ScanListing::Ok,
            model_runner: ScanListing::Unavailable,
            harnesses: Default::default(),
        },
        opencode1_chats: Some(3),
        chats: vec![
            chat(
                "opencode2",
                "Field notes app",
                "/home/ada/Work/field-notes/",
                5 * HOUR,
            ),
            billing,
            chat(
                "opencode2",
                "Stripe webhooks rewrite",
                "/home/ada/Work/billing-api",
                DAY,
            ),
            load,
            off(
                chat(
                    "opencode2",
                    "Ledger migration, first try",
                    "/home/ada/Work/billing-api",
                    26 * DAY,
                ),
                Reason::Unsupported,
                Some("unproven_version"),
            ),
            sync,
            subagent,
            retired,
        ],
    }
}

pub(super) fn known() -> Known {
    Known {
        projects: vec![KnownProject {
            id: "pj-billing".into(),
            name: "billing-api".into(),
            workspace: Some("wk-acme".into()),
            roots: vec!["/home/ada/Work/billing-api".into()],
            head: None,
        }],
        workspaces: vec![
            KnownWorkspace {
                id: "wk-personal".into(),
                name: "Personal".into(),
                projects: 2,
            },
            KnownWorkspace {
                id: "wk-acme".into(),
                name: "Acme".into(),
                projects: 4,
            },
        ],
        agents: BTreeMap::from([("agent-maple".into(), "Maple".into())]),
        home: Some("/home/ada".into()),
    }
}

pub(super) fn avatar() -> NewAvatar {
    NewAvatar {
        kind: "motor".into(),
        genome: vec![1, 2, 3].into(),
        version: None,
    }
}

/// One of Prefrontal's recorded import-run samples, pinned in
/// `fixtures/import-run-app-v1`.
pub(super) fn recorded(name: &str) -> serde_json::Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/import-run-app-v1")
        .join(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("no sample {name}"));
    serde_json::from_slice(&bytes).unwrap()
}

/// A model routing offers; `paid` ones are billed by the token, and the rest
/// carry no billing mark at all.
fn model(provider: &str, name: &str, paid: bool) -> Offered {
    Offered {
        model: ModelRef {
            provider: provider.into(),
            model: name.into(),
        },
        billing: if paid {
            Billing::PayPerToken
        } else {
            Billing::Unknown
        },
    }
}

/// Routing's lists: a paid model listed first, which the default passes
/// over, as the hire form's does.
pub(super) fn models() -> Models {
    Models::from([
        (
            "opencode2".into(),
            ModelList::plain(&[
                model("openai", "gpt-paid", true),
                model("anthropic", "claude-opus-4-7", false),
            ]),
        ),
        (
            "pi".into(),
            ModelList::plain(&[model("openai", "gpt-6.2", false)]),
        ),
    ])
}

/// The picture's choices: both projects set up, with every name filled.
pub(super) fn set_up(scan: &Scan, known: &Known) -> Setup {
    let groups = chats::groups(scan, known);
    let mut picks = Picks::default();
    picks.seed(scan);
    let mut setup = Setup::default();
    setup.follow(&groups, &picks, avatar);
    let names = [
        ["Ledger", "Hook", "Load"].as_slice(),
        ["Notes", "Sync"].as_slice(),
    ];
    for (project, names) in setup.projects.iter_mut().zip(names) {
        for (one, name) in project.alfonsos.iter_mut().zip(names) {
            one.name = (*name).into();
        }
    }
    setup.projects[1].workspace = Workspace::Existing("wk-personal".into());
    setup
}

/// Gives page `at` a new workspace of its own, called `name`.
pub(super) fn name_new(setup: &mut Setup, at: usize, name: &str) {
    let key = setup.projects[at].key.clone();
    setup.projects[at].workspace = Workspace::New(key.clone());
    setup.name_workspace(&key, name.into());
}

/// [`setup::missing`] while nothing is known about the programs.
pub(super) fn missing_in(
    project: &setup::Project,
    group: &chats::Group,
    setup: &Setup,
    models: &Models,
) -> Option<String> {
    let stands = programs::Stands {
        programs: &Default::default(),
        missing: &Default::default(),
        fresh: &Default::default(),
        routing: None,
    };
    setup::missing(project, group, setup, models, stands)
}

#[test]
fn the_found_page_counts_each_harness_and_says_why_the_rest_cant_come() {
    let found::Page::Found { store, cards } = found::page(Some(&Ok(scan()))) else {
        panic!("a found page")
    };
    assert_eq!(store, found::STORE_PLUGIN);
    let words: Vec<_> = cards
        .iter()
        .map(|card| {
            (
                card.name.as_str(),
                card.count.as_deref(),
                card.lines.clone(),
                card.quiet,
            )
        })
        .collect();
    assert_eq!(
        words,
        vec![
            (
                "OpenCode 2",
                Some("4 chats"),
                vec![
                    "3 can come now.".to_owned(),
                    "1 started on a release before 2.4 and can’t come yet.".to_owned()
                ],
                false
            ),
            (
                "Pi",
                Some("4 chats"),
                vec![
                    "3 can come now; 1 may be a subagent and is marked.".to_owned(),
                    "1 was imported before.".to_owned()
                ],
                false
            ),
            (
                "Oh My Pi",
                None,
                vec!["Model Runner couldn’t list these chats.".to_owned()],
                true
            ),
            (
                "OpenCode 1",
                Some("3 chats"),
                vec![found::CONVERT.to_owned()],
                true
            ),
        ]
    );
    assert_eq!(cards[2].say, Some(found::SCAN_LATER));
    assert!(found::can_pick(Some(&Ok(scan()))));
}

/// A chat in a project that already has a head can come like any other,
/// and its group's line names that head; the scan's reasons a chat can't
/// come each have their own words. A group that brings nothing comes after
/// the groups that do, however recent its chats.
#[test]
fn each_chat_that_cant_come_says_why() {
    let mut known = known();
    known.projects[0].head = Some("Ada".into());
    let mut scan = scan();
    // A folder whose only chat is the newest of all, and was imported and
    // retired already.
    scan.chats.push(off(
        chat("pi", "Archived notes", "/home/ada/Work/archive", HOUR),
        Reason::Retired,
        None,
    ));
    let groups = chats::groups(&scan, &known);
    let picks = Picks::default();
    assert_eq!(
        groups.last().map(|group| &group.key),
        Some(&GroupKey::Folder("/home/ada/Work/archive".into())),
        "the group that brings nothing comes last"
    );
    let headed = groups
        .iter()
        .position(|group| group.project.is_some_and(|project| project.head.is_some()))
        .unwrap();
    assert_eq!(headed, 0, "a project with a head sorts like any other");
    assert_eq!(
        groups[headed].says(),
        "Project: billing-api \u{b7} New Fonsos report to Ada"
    );
    let billing = chats::rows(&groups[headed], &known, &picks, now(), Zone::Utc);
    assert_eq!(
        billing.iter().map(|row| row.can).collect::<Vec<_>>(),
        vec![true, true, true, false],
        "every chat its harness can read can come"
    );
    assert_eq!(billing[0].sub, "2,140 messages");
    assert_eq!(billing[0].why, None);
    assert_eq!(billing[0].mark, None);
    let ledger = billing
        .iter()
        .find(|row| row.title.starts_with("Ledger"))
        .unwrap();
    assert_eq!(ledger.mark, Some(chats::Mark("Can’t import yet".into())));
    assert_eq!(ledger.sub, "Started on an OpenCode release before 2.4.");
    assert_eq!(ledger.why, Some(ledger.sub.clone()));
    let notes = chats::rows(&groups[1], &known, &picks, now(), Zone::Utc);
    let photo = notes
        .iter()
        .find(|row| row.title == "Photo import")
        .unwrap();
    assert_eq!(
        photo.mark,
        Some(chats::Mark("Imported \u{b7} Maple".into()))
    );
    assert_eq!(photo.sub, "Continues as Maple");
    assert_eq!(photo.history, "");
    let archived = chats::rows(groups.last().unwrap(), &known, &picks, now(), Zone::Utc);
    assert_eq!(
        (archived[0].can, archived[0].sub.as_str()),
        (false, "Its Fonso was retired")
    );
    let found::Page::Found { cards, .. } = found::page(Some(&Ok(scan.clone()))) else {
        unreachable!()
    };
    assert_eq!(
        cards[0].lines,
        vec![
            "3 can come now.".to_owned(),
            "1 started on a release before 2.4 and can’t come yet.".to_owned()
        ],
        "the chats of a project with a head count with those that can come"
    );
    assert!(
        cards[1]
            .lines
            .contains(&"1 was imported once and retired.".to_owned())
    );
    let mut unnamed = known.clone();
    unnamed.agents.clear();
    let notes = chats::rows(&groups[1], &unnamed, &picks, now(), Zone::Utc);
    let photo = notes
        .iter()
        .find(|row| row.title == "Photo import")
        .unwrap();
    assert_eq!(photo.sub, "Imported before, as a Fonso not shown here.");
    let retired = off(chat("pi", "Old", "/x", DAY), Reason::Retired, None);
    assert_eq!(found::off(&retired), Some(Off::Retired));
    let other = off(
        chat("pi", "Odd", "/x", DAY),
        Reason::Unsupported,
        Some("pi_format"),
    );
    assert_eq!(
        found::off(&other),
        Some(Off::Unsupported(Some("pi_format".into())))
    );
}

#[test]
fn imported_chats_do_not_propose_a_new_project_at_an_old_folder() {
    let imported = off(
        chat("pi", "Photo import", "/old-notes", DAY),
        Reason::Imported,
        None,
    );
    let next = chat("pi", "New chat", "/old-notes", DAY);
    let known = known();
    let mut group = chats::empty_group("/old-notes", &known);
    group.chats.push(&imported);
    assert_eq!(group.says(), "Already imported");
    group.chats.push(&next);
    assert_eq!(group.says(), "New project");
}

#[test]
fn one_memory_or_one_note_takes_a_singular_verb() {
    use crate::wire::mc_import::projects::Counts;
    let line = |memories, notes| counts::going_into(Counts { memories, notes }, "Garden");
    assert_eq!(line(1, 0), "Its 1 memory goes into Garden, too.");
    assert_eq!(line(0, 1), "Its 1 note goes into Garden, too.");
    assert_eq!(line(1, 1), "Its 1 memory and 1 note go into Garden, too.");
}

/// Chats group under the project their folder lies in, or their own
/// folder; groups and rows go newest first; each row has its size, harness,
/// age and Legacy Magic Context history.
#[test]
fn chats_group_by_project_newest_first() {
    let (scan, known) = (scan(), known());
    let groups = chats::groups(&scan, &known);
    let heads: Vec<_> = groups
        .iter()
        .map(|group| (group.key.clone(), group.folder.as_str(), group.says()))
        .collect();
    assert_eq!(
        heads,
        vec![
            (
                GroupKey::Project("pj-billing".into()),
                "~/Work/billing-api",
                "Already a project: billing-api".to_owned()
            ),
            (
                GroupKey::Folder("/home/ada/Work/field-notes".into()),
                "~/Work/field-notes",
                "New project".to_owned()
            ),
        ]
    );
    let mut picks = Picks::default();
    picks.seed(&scan);
    let rows = chats::rows(&groups[0], &known, &picks, now(), Zone::Utc);
    let words: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.title.as_str(),
                row.sub.as_str(),
                row.harness.as_str(),
                row.when.as_str(),
                row.history.as_str(),
                row.picked,
            )
        })
        .collect();
    assert_eq!(
        words,
        vec![
            (
                "Billing API: invoices and retries",
                "2,140 messages",
                "OpenCode 2",
                "Today",
                "2 summaries",
                true
            ),
            (
                "Stripe webhooks rewrite",
                "860 messages",
                "OpenCode 2",
                "Yesterday",
                "2 summaries",
                true
            ),
            (
                "Load test for the ledger",
                "860 messages",
                "Pi",
                "5 Dec",
                "None",
                true
            ),
            (
                "Ledger migration, first try",
                "Started on an OpenCode release before 2.4.",
                "OpenCode 2",
                "12 Nov",
                "",
                false
            ),
        ]
    );
    assert_eq!(
        chats::about(&groups, &picks),
        "5 chats picked in 2 projects"
    );
}

/// A chat that may be a subagent starts unpicked; a second scan keeps what
/// the person picked; a chat that can't come can't be picked.
#[test]
fn picks_start_from_the_scan_and_then_follow_the_person() {
    let (scan, known) = (scan(), known());
    let mut picks = Picks::default();
    assert!(picks.seed(&scan));
    let by_title =
        |title: &str| chats::key(scan.chats.iter().find(|chat| chat.title == title).unwrap());
    let subagent = scan
        .chats
        .iter()
        .find(|chat| chat.title == "Search the notes")
        .unwrap();
    assert!(!picks.picked(subagent));
    assert!(picks.toggle(&by_title("Search the notes"), &scan));
    assert!(picks.toggle(&by_title("Sync conflicts"), &scan));
    assert!(!picks.toggle(&by_title("Photo import"), &scan));
    assert!(!picks.toggle(&by_title("Ledger migration, first try"), &scan));
    assert!(!picks.seed(&scan));
    let sync = scan
        .chats
        .iter()
        .find(|chat| chat.title == "Sync conflicts")
        .unwrap();
    assert!(picks.picked(subagent));
    assert!(!picks.picked(sync));
    let groups = chats::groups(&scan, &known);
    let order = chats::order(&groups);
    assert_eq!(order.len(), 6);
    assert_eq!(chats::step(&order, None, 1), Some(order[0].clone()));
    assert_eq!(
        chats::step(&order, Some(&order[5]), 1),
        Some(order[5].clone())
    );
    assert_eq!(
        chats::step(&order, Some(&order[1]), -1),
        Some(order[0].clone())
    );
    let mut none = Picks::default();
    none.seed(&Scan {
        chats: vec![],
        ..scan.clone()
    });
    assert_eq!(chats::about(&groups, &none), chats::NONE_PICKED);
}

#[test]
fn chat_dates_show_the_day_without_telling_the_time() {
    let at = |ago: i64| last_active(now(), now() - ago, Zone::Utc);
    assert_eq!(at(20_000), "Today");
    assert_eq!(at(25 * 60_000), "Today");
    assert_eq!(at(2 * HOUR), "Today");
    assert_eq!(at(5 * HOUR), "Today");
    assert_eq!(at(DAY), "Yesterday");
    assert_eq!(at(5 * DAY), "3 Dec");
    assert_eq!(at(26 * DAY), "12 Nov");
    assert_eq!(at(400 * DAY), "3 Nov 2025");
    assert_eq!(thousands(4380), "4,380");
    assert_eq!(thousands(1_234_567), "1,234,567");
    assert_eq!(folder_words("/home/ada", Some("/home/ada/")), "~");
    assert_eq!(
        folder_words("/home/adaline/a", Some("/home/ada")),
        "/home/adaline/a"
    );
    assert_eq!(folder_name("/home/ada/Work/field-notes/"), "field-notes");
}

/// One page per project with a pick: the head is the newest picked chat, an
/// existing project starts in its workspace and a new one in none, and every
/// name starts empty.
#[test]
fn each_project_with_a_pick_gets_a_page() {
    let (scan, known) = (scan(), known());
    let groups = chats::groups(&scan, &known);
    let mut picks = Picks::default();
    picks.seed(&scan);
    let mut setup = Setup::default();
    setup.follow(&groups, &picks, avatar);
    assert_eq!(setup.projects.len(), 2);
    let billing = &setup.projects[0];
    assert_eq!(billing.workspace, Workspace::Existing("wk-acme".into()));
    assert_eq!(
        billing.head.as_ref().unwrap().session,
        "ses-Billing API: invoices and retries"
    );
    assert!(billing.alfonsos.iter().all(|one| one.name.is_empty()));
    assert_eq!(setup.projects[1].workspace, Workspace::Unpicked);
    let page = setup::page(billing, &groups[0], &known, 0, 2);
    assert_eq!(page.count, "Project 1 of 2");
    assert_eq!(page.name, "billing-api");
    assert_eq!(page.folder_says, "Already a project: billing-api");
    assert_eq!(page.head, None, "a project with no head offers the choice");
    assert_eq!(page.heads.len(), 3);
    assert_eq!(page.kept_workspace, None);
    assert_eq!(page.cards[0].role, "Head");
    assert_eq!(page.cards[1].role, "Reports to the head");
    assert_eq!(page.cards[1].continues, "Continues Stripe webhooks rewrite");
    let fields = setup::page(&setup.projects[1], &groups[1], &known, 1, 2);
    assert_eq!(fields.folder_says, setup::NEW_FOLDER);
    assert_eq!(fields.workspace_says, setup::PICK_OR_MAKE);
    assert_eq!(setup::next_words(0, 2), setup::NEXT_PROJECT);
    assert_eq!(setup::next_words(1, 2), setup::REVIEW);

    // Naming an Alfonso and picking another head survive a change of picks.
    setup.projects[0].alfonsos[1].name = "Hook".into();
    let stripe = setup.projects[0].alfonsos[1].chat.clone();
    setup.projects[0].head = Some(stripe.clone());
    picks.toggle(&setup.projects[0].alfonsos[2].chat.clone(), &scan);
    setup.follow(&groups, &picks, || panic!("no new Fonso"));
    assert_eq!(setup.projects[0].alfonsos.len(), 2);
    assert_eq!(setup.projects[0].head, Some(stripe));
    assert_eq!(
        setup::reports_to(&setup.projects[0], &groups[0]),
        "Reports to Hook"
    );
    assert_eq!(setup.projects[0].ordered()[0].name, "Hook");
}

/// The foot says what is missing until the workspace and every name are
/// there, then the page can go on.
#[test]
fn next_waits_for_a_workspace_and_every_name() {
    let (scan, known) = (scan(), known());
    let mut setup = set_up(&scan, &known);
    let models = models();
    let groups = chats::groups(&scan, &known);
    let missing =
        |setup: &Setup, at: usize| missing_in(&setup.projects[at], &groups[at], setup, &models);
    assert_eq!(missing(&setup, 0), None);
    assert_eq!(missing(&setup, 1), None);
    setup.projects[1].workspace = Workspace::Unpicked;
    setup.projects[1].alfonsos[0].name.clear();
    assert_eq!(
        missing(&setup, 1).as_deref(),
        Some("Pick a workspace and name the head.")
    );
    name_new(&mut setup, 1, " ");
    assert_eq!(
        missing(&setup, 1).as_deref(),
        Some("Name the new workspace and name the head.")
    );
    name_new(&mut setup, 1, "Field");
    setup.projects[1].alfonsos[1].name.clear();
    assert_eq!(missing(&setup, 1).as_deref(), Some("Name every Fonso."));
    setup.projects[1].alfonsos[0].name = "Ledger".into();
    setup.projects[1].alfonsos[1].name = "A name far longer than allowed".into();
    assert_eq!(
        missing(&setup, 1).as_deref(),
        Some("Give each name 1 to 24 characters.")
    );
    setup.projects[1].alfonsos[1].name = "Sync".into();
    assert_eq!(
        missing(&setup, 1).as_deref(),
        Some("Give each Fonso its own name.")
    );
    setup.projects[1].alfonsos[0].name = "Notes".into();
    assert_eq!(missing(&setup, 1), None);
    let reading = Models::new();
    assert_eq!(
        missing_in(&setup.projects[1], &groups[1], &setup, &reading).as_deref(),
        Some(setup::READING_MODELS)
    );
    assert_eq!(setup::models_needed(&setup), vec!["opencode2", "pi"]);
}

/// Each Alfonso starts on the first model the hire form would offer, the
/// plan's before those paid per use, and the person can pick another.
#[test]
fn each_alfonso_starts_on_the_hire_forms_first_model() {
    let models = models();
    let mut alfonso = Alfonso {
        chat: ChatRef {
            harness: "opencode2".into(),
            session: "s".into(),
        },
        name: "Ledger".into(),
        model: None,
        avatar: avatar(),
    };
    assert_eq!(
        setup::model(&models, &alfonso).unwrap().model,
        "claude-opus-4-7"
    );
    assert_eq!(setup::runs_on(&alfonso), Some("opencode2"));
    let paid = Selection::plain("openai", "gpt-paid");
    assert!(setup::pick(&models, &mut alfonso, &paid));
    assert_eq!(setup::model(&models, &alfonso).unwrap().model, "gpt-paid");
    let unknown = Selection::plain("nobody", "gpt-paid");
    assert!(!setup::pick(&models, &mut alfonso, &unknown));
    assert_eq!(setup::model(&models, &alfonso).unwrap().model, "gpt-paid");
    assert_eq!(runner_of("oh-my-pi"), Some(("broca", "broca")));
    assert_eq!(runner_of("pi"), Some(("thalamus-harness", "pi")));
}

#[test]
fn the_review_says_what_one_press_does() {
    let (scan, known) = (scan(), known());
    let mut setup = set_up(&scan, &known);
    let groups = chats::groups(&scan, &known);
    let names = crate::wire::model_names::Names::default();
    assert_eq!(
        review::about(&setup, &groups),
        "Import makes 5 Fonsos in 2 projects, and brings each project’s knowledge."
    );
    name_new(&mut setup, 1, "Garden");
    assert_eq!(
        review::about(&setup, &groups),
        "Import makes 5 Fonsos in 2 projects, and the new workspace Garden.",
        "billing-api goes into one that is there"
    );
    assert_eq!(review::import_words(&setup), "Import 5 chats");
    let cards = review::cards(&setup, &groups, &known, &models(), &names);
    assert_eq!(cards[0].sub, "Acme workspace \u{b7} already a project");
    assert_eq!(cards[1].sub, "Garden workspace \u{b7} new project");
    assert_eq!(cards[0].note, None, "a project with no head has no note");
    let lines: Vec<_> = cards[0]
        .lines
        .iter()
        .map(|line| (line.name.as_str(), line.role.as_str(), line.title.as_str()))
        .collect();
    assert_eq!(
        lines,
        vec![
            ("Ledger", "Head", "Billing API: invoices and retries"),
            ("Hook", "Reports to Ledger", "Stripe webhooks rewrite"),
            ("Load", "Reports to Ledger", "Load test for the ledger"),
        ]
    );
    assert!(cards[0].lines[2].runs.starts_with("Pi \u{b7} "));
}

/// Routing's lists in the live reply shape, wrapped in `result`.
/// OpenCode 2 offers GPT-6 Luna on the OpenAI
/// plan and by the token through OpenAI Platform, and Pi offers Claude Opus
/// 5.5 the same two ways.
fn billing_models() -> Models {
    let list = |models: serde_json::Value| -> ModelList {
        let body = serde_json::json!({"result": {
            "catalog_version": "41", "runner_module": "thalamus-harness", "models": models
        }});
        let choices =
            crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap()).unwrap();
        ModelList::read(choices, false)
    };
    let both = |model: &str, plan: &str, platform: &str| {
        serde_json::json!([
            {"provider": plan, "model": model, "service_tiers": ["standard"],
                "billing": "subscription"},
            {"provider": platform, "model": model, "service_tiers": ["standard"],
                "billing": "per_token"}
        ])
    };
    Models::from([
        (
            "opencode2".into(),
            list(both("gpt-6-luna", "openai", "openai-platform")),
        ),
        (
            "pi".into(),
            list(both("claude-opus-5-5", "anthropic", "anthropic-platform")),
        ),
    ])
}

#[test]
fn import_reviews_the_selected_provider_in_both_recorded_platform_lists() {
    let mut models = Models::new();
    for (runner, body) in [
        (
            "opencode2",
            fixture_bytes!("route-head-choices-platform-v1/opencode2.json").as_slice(),
        ),
        (
            "pi",
            fixture_bytes!("route-head-choices-platform-v1/pi.json").as_slice(),
        ),
    ] {
        let pair: serde_json::Value = serde_json::from_slice(body).unwrap();
        assert_eq!(pair["request"]["params"]["harness"], runner);
        let choices =
            crate::wire::head_model::choices(&serde_json::to_vec(&pair["reply"]).unwrap()).unwrap();
        models.insert(runner.into(), ModelList::read(choices, false));
    }
    let (scan, known) = (scan(), known());
    let mut setup = set_up(&scan, &known);
    let names = crate::wire::model_names::Names::default();
    for (index, at, provider, model, detail) in [
        (
            1,
            4,
            "openai-platform",
            "shared-fixture",
            "OpenAI Platform · Pay per token",
        ),
        (
            2,
            3,
            "anthropic-platform",
            "shared",
            "Anthropic Platform · Pay per token",
        ),
        (
            2,
            7,
            "openai-platform",
            "shared",
            "OpenAI Platform · Pay per token",
        ),
    ] {
        let selected = &mut setup.projects[0].alfonsos[index];
        let choice = &setup::offers(&models, selected).unwrap().models[at];
        assert_eq!((&*choice.provider, &*choice.model), (provider, model));
        let wanted = Selection::plain(provider, model);
        assert!(setup::pick(&models, selected, &wanted));
        assert_eq!(setup::model(&models, selected), Some(wanted));
        let label = setup::model_label(&models, selected, &names).unwrap();
        assert_eq!(label.detail.as_deref(), Some(detail));
        let cards = review::cards(
            &setup,
            &chats::groups(&scan, &known),
            &known,
            &models,
            &names,
        );
        assert_eq!(cards[0].lines[index].detail.as_deref(), Some(detail));
        assert_eq!(cards[0].lines[0].detail.as_deref(), Some("OpenAI"));
    }
}

#[test]
fn the_model_field_and_the_review_keep_each_models_provider_and_billing() {
    let (scan, known) = (scan(), known());
    let mut setup = set_up(&scan, &known);
    let groups = chats::groups(&scan, &known);
    let models = billing_models();
    let names = crate::wire::model_names::Names::default();
    let detail = |words: &str| Some(words.to_owned());
    let (ledger, hook, load) = (0, 1, 2);
    assert_eq!(setup.projects[0].alfonsos[hook].name, "Hook");

    let shown = |alfonso: &Alfonso| {
        let label = setup::model_label(&models, alfonso, &names).unwrap();
        (label.name, label.detail)
    };
    assert_eq!(
        shown(&setup.projects[0].alfonsos[hook]),
        ("GPT-6 Luna".into(), detail("OpenAI"))
    );

    for (one, provider, model) in [
        (hook, "openai-platform", "gpt-6-luna"),
        (load, "anthropic-platform", "claude-opus-5-5"),
    ] {
        assert!(setup::pick(
            &models,
            &mut setup.projects[0].alfonsos[one],
            &Selection::plain(provider, model)
        ));
    }
    assert_eq!(
        setup::model(&models, &setup.projects[0].alfonsos[hook]),
        Some(Selection::plain("openai-platform", "gpt-6-luna"))
    );
    assert_eq!(
        setup::model_label(&models, &setup.projects[0].alfonsos[hook], &names)
            .unwrap()
            .detail,
        detail("OpenAI Platform \u{b7} Pay per token")
    );

    let cards = review::cards(&setup, &groups, &known, &models, &names);
    let lines: Vec<_> = [ledger, hook, load]
        .map(|at| &cards[0].lines[at])
        .iter()
        .map(|line| (line.name.as_str(), line.runs.as_str(), line.detail.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            ("Ledger", "OpenCode 2 \u{b7} GPT-6 Luna", detail("OpenAI")),
            (
                "Hook",
                "OpenCode 2 \u{b7} GPT-6 Luna",
                detail("OpenAI Platform \u{b7} Pay per token")
            ),
            (
                "Load",
                "Pi \u{b7} Claude Opus 5.5",
                detail("Anthropic Platform \u{b7} Pay per token")
            ),
        ]
    );
}

/// The sample's billing-api with Ada as its head: the known projects with
/// that head, and the setup the pages hold for them.
fn headed() -> (Scan, Known, Setup) {
    let (scan, mut known) = (scan(), known());
    known.projects[0].head = Some("Ada".into());
    let setup = set_up(&scan, &known);
    (scan, known, setup)
}

/// The chats of a project that already has a head get their first picks
/// like any others, and the head itself is no chat to count.
#[test]
fn the_chats_of_a_project_with_a_head_are_picked_like_any() {
    let (scan, known, setup) = headed();
    let groups = chats::groups(&scan, &known);
    let mut picks = Picks::default();
    picks.seed(&scan);
    assert_eq!(
        groups[0].picked(&picks).len(),
        3,
        "every chat of billing-api that can come starts picked"
    );
    assert_eq!(
        chats::about(&groups, &picks),
        "5 chats picked in 2 projects"
    );
    assert_eq!(chats::order(&groups).len(), 6);
    assert_eq!(setup.projects.len(), 2);
    assert_eq!(setup.projects[0].alfonsos.len(), 3);
}

/// A project that already has a head shows that head and its workspace as
/// facts, and every card reports to that head. Its workspace stands even
/// when the page held another before the registry showed the head, so
/// nothing asks for one; without a workspace, the person picks one as
/// usual. No chat is its head, so an unnamed one asks for every name.
#[test]
fn a_project_with_a_head_shows_it_and_its_workspace_as_facts() {
    let (scan, mut known, mut setup) = headed();
    let models = models();
    let groups = chats::groups(&scan, &known);
    let page = setup::page(&setup.projects[0], &groups[0], &known, 0, 2);
    assert_eq!(page.head.as_deref(), Some("Ada"));
    assert!(page.heads.is_empty(), "no choice of head");
    assert_eq!(page.kept_workspace.as_deref(), Some("Acme"));
    assert_eq!(page.folder_says, "Already a project: billing-api");
    let cards: Vec<_> = page
        .cards
        .iter()
        .map(|card| (card.continues.as_str(), card.role.as_str(), card.head))
        .collect();
    assert_eq!(
        cards,
        vec![
            (
                "Continues Billing API: invoices and retries",
                "Reports to Ada",
                false
            ),
            ("Continues Stripe webhooks rewrite", "Reports to Ada", false),
            (
                "Continues Load test for the ledger",
                "Reports to Ada",
                false
            ),
        ]
    );
    for held in [
        Workspace::Unpicked,
        Workspace::Existing("wk-personal".into()),
        Workspace::New(setup.projects[0].key.clone()),
    ] {
        setup.projects[0].workspace = held;
        let project = &setup.projects[0];
        assert_eq!(
            setup::workspace_of(project, &groups[0]),
            Workspace::Existing("wk-acme".into())
        );
        assert_eq!(
            setup::workspace_words(&setup, project, &groups[0], &known).as_deref(),
            Some("Acme")
        );
        assert_eq!(missing_in(project, &groups[0], &setup, &models), None);
    }
    setup.projects[0].alfonsos[0].name.clear();
    assert_eq!(
        missing_in(&setup.projects[0], &groups[0], &setup, &models).as_deref(),
        Some("Name every Fonso.")
    );
    setup.projects[0].alfonsos[0].name = "Ledger".into();

    known.projects[0].workspace = None;
    setup.projects[0].workspace = Workspace::Unpicked;
    let groups = chats::groups(&scan, &known);
    let page = setup::page(&setup.projects[0], &groups[0], &known, 0, 2);
    assert_eq!(page.kept_workspace, None);
    assert_eq!(page.workspace_says, setup::PICK_OR_MAKE);
    assert_eq!(page.head.as_deref(), Some("Ada"));
    assert_eq!(
        missing_in(&setup.projects[0], &groups[0], &setup, &models).as_deref(),
        Some("Pick a workspace.")
    );
    setup.projects[0].workspace = Workspace::Existing("wk-personal".into());
    assert_eq!(
        setup::workspace_words(&setup, &setup.projects[0], &groups[0], &known).as_deref(),
        Some("Personal")
    );
}

/// The review lists a project with a head with every Alfonso reporting to
/// it, in the order the import sends them, and a note naming the first as
/// the one that would head the project if it had no head at the start. A
/// project without one keeps its head and that head's hires.
#[test]
fn the_review_of_a_project_with_a_head_names_who_would_head_it_instead() {
    let (scan, known, setup) = headed();
    let groups = chats::groups(&scan, &known);
    let names = crate::wire::model_names::Names::default();
    let cards = review::cards(&setup, &groups, &known, &models(), &names);
    assert_eq!(cards[0].sub, "Acme workspace \u{b7} already a project");
    let lines = |card: &review::Card| {
        card.lines
            .iter()
            .map(|line| (line.name.clone(), line.role.clone()))
            .collect::<Vec<_>>()
    };
    let pair = |name: &str, role: &str| (name.to_owned(), role.to_owned());
    assert_eq!(
        lines(&cards[0]),
        vec![
            pair("Ledger", "Reports to Ada"),
            pair("Hook", "Reports to Ada"),
            pair("Load", "Reports to Ada"),
        ]
    );
    assert_eq!(
        cards[0].note.as_deref(),
        Some(
            "New Fonsos report to whoever heads the project at import. If it has no head then, Ledger takes that role."
        )
    );
    assert_eq!(
        lines(&cards[1]),
        vec![pair("Notes", "Head"), pair("Sync", "Reports to Notes")]
    );
    assert_eq!(cards[1].note, None);
    assert_eq!(
        review::about(&setup, &groups),
        "Import makes 5 Fonsos in 2 projects, and brings each project’s knowledge."
    );
    assert_eq!(review::import_words(&setup), "Import 5 chats");
}

#[test]
fn the_foot_names_the_keys_of_each_page() {
    let words = |hints: Vec<Hint>| hints.iter().map(|hint| hint.1).collect::<Vec<_>>();
    assert_eq!(
        words(hints(Stage::Found, false, None)),
        vec!["Next control"]
    );
    assert_eq!(
        words(hints(Stage::Chats, false, None)),
        vec!["Move", "Pick", "Next control"]
    );
    assert_eq!(
        words(hints(Stage::Project(0), true, None)),
        vec!["Move", "Pick"]
    );
    assert_eq!(escape(true), "Close the menu");
    assert_eq!(
        words(hints(Stage::Import, false, Some(TRY_AGAIN))),
        vec!["Move", "Try again"]
    );
    assert_eq!(words(hints(Stage::Import, false, None)), vec!["Move"]);
}

#[test]
fn the_entry_shows_while_something_is_left_to_import() {
    let scan = scan();
    assert!(found::offered(Some(&Ok(scan.clone())), false));
    // Every listing answered: a listing that didn't could still hide chats
    // to import, which keeps the entry by itself.
    let imported = Scan {
        listings: Listings {
            thalamus: ScanListing::Ok,
            model_runner: ScanListing::Ok,
            harnesses: Default::default(),
        },
        opencode1_chats: Some(0),
        chats: scan
            .chats
            .iter()
            .filter(|chat| chat.reason == Some(Reason::Imported))
            .cloned()
            .collect(),
        ..scan.clone()
    };
    assert!(!found::offered(Some(&Ok(imported.clone())), false));
    assert!(found::offered(Some(&Ok(imported)), true));
    assert!(!found::offered(None, false));
}

#[test]
fn a_partial_model_runner_listing_does_not_mark_the_other_listings_incomplete() {
    let mut scan = scan();
    scan.chats
        .push(chat("oh-my-pi", "Notes", "/sample/notes", HOUR));
    let cards = found::cards(&scan);
    assert_eq!(cards[0].name, "OpenCode 2");
    assert_eq!(cards[1].name, "Pi");
    assert_eq!(cards[0].say, None);
    assert_eq!(cards[1].say, None);
    assert_eq!(cards[2].name, "Oh My Pi");
    assert_eq!(cards[2].count.as_deref(), Some("1 chat"));
    assert_eq!(
        cards[2].say,
        Some("Some chats may be missing. Scan again to check.")
    );
    scan.listings.model_runner = ScanListing::Ok;
    let recovered = found::cards(&scan);
    assert_eq!(recovered[2].say, None);
    assert_eq!(recovered[2].count, cards[2].count);
}

/// OpenCode 1 keeps its store where OpenCode 2 does, so on a computer that
/// never had OpenCode 2 only that one listing can fail. Pi's chats stay.
#[test]
fn a_listing_that_failed_takes_no_other_harness_with_it() {
    let mut scan = scan();
    scan.chats.retain(|chat| chat.harness != "opencode2");
    scan.listings.thalamus = ScanListing::Unavailable;
    scan.listings.harnesses = [
        ("opencode2".to_owned(), ScanListing::Unavailable),
        ("pi".to_owned(), ScanListing::Ok),
        ("oh-my-pi".to_owned(), ScanListing::Ok),
    ]
    .into();
    let cards = found::cards(&scan);
    let of = |name| cards.iter().find(|card| card.name == name);
    let opencode = of("OpenCode 2").unwrap();
    assert_eq!(opencode.count, None);
    assert_eq!(
        opencode.lines,
        ["Third-Party Harnesses couldn’t list these chats."]
    );
    assert_eq!(of("Pi").unwrap().count.as_deref(), Some("4 chats"));
    assert_eq!(of("Pi").unwrap().say, None);
    assert!(of("Oh My Pi").is_none(), "it answered, with no chats");
    assert!(found::can_pick(Some(&Ok(scan))));
}

#[test]
fn an_unknown_conversion_count_is_neither_a_number_nor_a_conversion_prompt() {
    let mut scan = scan();
    scan.opencode1_chats = None;
    scan.listings.model_runner = ScanListing::Ok;
    assert!(found::can_pick(Some(&Ok(scan.clone()))));
    scan.chats.clear();
    for listing in [ScanListing::Ok, ScanListing::Unavailable] {
        scan.listings.thalamus = listing;
        let cards = found::cards(&scan);
        let card = cards.iter().find(|c| c.name == found::OPENCODE1).unwrap();
        assert_eq!(card.count, None);
        assert_eq!(card.lines, [found::COUNT_UNKNOWN]);
        assert!(card.quiet);
        assert!(found::offered(Some(&Ok(scan.clone())), false));
        assert!(!found::can_pick(Some(&Ok(scan.clone()))));
    }
    scan.listings.thalamus = ScanListing::Ok;
    scan.opencode1_chats = Some(0);
    assert!(found::cards(&scan).is_empty());
    assert!(!found::offered(Some(&Ok(scan)), false));
}

/// Once the listing names OpenCode 1's chats, they come like any others, under
/// the program the person knows them from. Nobody is told to convert them
/// first, even while they are still counted as not converted.
#[test]
fn chats_of_opencode_1_come_without_being_converted_first() {
    let mut scan = scan();
    let old = |title: &str, version: Option<&str>| {
        let mut one = chat("opencode2", title, "/home/ada/Work/old-notes", DAY);
        one.writer_version = version.map(str::to_owned);
        one
    };
    let refused = off(old("Lost files", Some("1.2.0")), Reason::Unsupported, None);
    scan.chats = vec![
        old("Garden plan", Some("1.19.6")),
        refused,
        old("Recipes", Some("2.4.5")),
        old("Letters", None),
    ];
    for counted in [Some(2), Some(0), None] {
        scan.opencode1_chats = counted;
        let cards = found::cards(&scan);
        let of = |name: &str| cards.iter().find(|card| card.name == name).unwrap();
        assert_eq!(of("OpenCode 2").count.as_deref(), Some("2 chats"));
        let older = of(found::OPENCODE1);
        assert_eq!(older.count.as_deref(), Some("2 chats"));
        assert_eq!(older.lines, ["1 can come now.", "1 can’t come yet."]);
        assert!(!older.quiet);
        assert_eq!(
            cards
                .iter()
                .filter(|card| card.name == found::OPENCODE1)
                .count(),
            1
        );
    }

    let known = known();
    let groups = chats::groups(&scan, &known);
    let rows = chats::rows(&groups[0], &known, &Picks::default(), now(), Zone::Utc);
    let program = |title: &str| {
        let row = rows.iter().find(|row| row.title == title).unwrap();
        row.harness.clone()
    };
    assert_eq!(program("Garden plan"), "OpenCode 1");
    assert_eq!(program("Recipes"), "OpenCode 2");
    assert_eq!(program("Letters"), "OpenCode 2");

    // All of them imported: nothing is left to offer, whatever is counted.
    for chat in &mut scan.chats {
        chat.importable = false;
        chat.reason = Some(Reason::Imported);
    }
    scan.opencode1_chats = Some(2);
    scan.listings.model_runner = ScanListing::Ok;
    assert!(!found::offered(Some(&Ok(scan)), false));
}

/// A scan that failed says nothing about what is left, so the entry stays
/// and the sheet shows why it couldn't look.
#[test]
fn the_entry_shows_when_the_scan_failed() {
    for failure in [
        Failure::Refused("caller_forbidden".into()),
        Failure::Refused("busy".into()),
        Failure::Unreadable,
        Failure::Unreachable("Magic Context isn't running right now.".into()),
    ] {
        assert!(
            found::offered(Some(&Err(failure.clone())), false),
            "{failure:?}"
        );
    }
}

/// A store whose chats a listing couldn't name, or that couldn't be read,
/// says nothing about what is left either. With no store there is nothing to
/// look for, whatever the listings said.
#[test]
fn the_entry_shows_when_a_store_was_found_but_not_fully_listed() {
    let base = scan();
    assert_eq!(base.store.state, StoreState::Plugin);
    let empty = Scan {
        listings: Listings {
            thalamus: ScanListing::Ok,
            model_runner: ScanListing::Ok,
            harnesses: Default::default(),
        },
        opencode1_chats: Some(0),
        chats: vec![],
        ..base.clone()
    };
    assert!(!found::offered(Some(&Ok(empty.clone())), false));
    let unlisted = |thalamus: ScanListing, model_runner: ScanListing| Scan {
        listings: Listings {
            thalamus,
            model_runner,
            harnesses: Default::default(),
        },
        ..empty.clone()
    };
    for scan in [
        unlisted(ScanListing::Unavailable, ScanListing::Ok),
        unlisted(ScanListing::Ok, ScanListing::Unavailable),
        unlisted(ScanListing::Other("later".into()), ScanListing::Ok),
    ] {
        assert!(found::offered(Some(&Ok(scan.clone())), false), "{scan:?}");
    }
    for state in [StoreState::Unreadable, StoreState::Other("later".into())] {
        let scan = Scan {
            store: Store {
                state,
                schema: None,
            },
            ..empty.clone()
        };
        assert!(found::offered(Some(&Ok(scan.clone())), false), "{scan:?}");
    }
    let none = Scan {
        store: Store {
            state: StoreState::None,
            schema: None,
        },
        ..unlisted(ScanListing::Unavailable, ScanListing::Unavailable)
    };
    assert!(!found::offered(Some(&Ok(none)), false));
}

/// A row shows a chat's title as one line of plain words: a migration's
/// leading comment, line breaks and Markdown marks go, and a title left
/// with no words reads as untitled.
#[test]
fn a_chat_title_is_one_plain_line() {
    assert_eq!(
        chats::title_line(
            "<!-- migrated from OpenCode session ses_example at 2026-06-14 -->\nContinue please."
        ),
        "Continue please."
    );
    assert_eq!(
        chats::title_line(
            "**BEFORE (steady, page = 4 parts):**\n`~/order-page-notes`\n\n- First slow"
        ),
        "BEFORE (steady, page = 4 parts): ~/order-page-notes First slow"
    );
    assert_eq!(
        chats::title_line("<!-- migrated from OpenCode session"),
        chats::UNTITLED
    );
    assert_eq!(chats::title_line("  \n\t "), chats::UNTITLED);
    assert_eq!(chats::title_line("Just say ACK"), "Just say ACK");
}
