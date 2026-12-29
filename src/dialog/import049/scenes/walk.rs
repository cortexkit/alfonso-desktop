//! Pictures of three new projects brought over on a computer that has no
//! project yet: a page with no model to pick, the workspace named on the page
//! before, the review, and an import that stopped at the last project.

use alfonso_core::panes::import049::chats::GroupKey;
use alfonso_core::panes::import049::launch::Refusal;
use alfonso_core::panes::import049::setup::Listing as Models;
use alfonso_core::panes::import049::{Stage, chats};
use alfonso_core::wire::harness_programs::Programs;
use alfonso_core::wire::projects::{CheckedStop, Failure};
use rune::{TextEdit, Tx};
use serde_json::json;

use super::super::{Launching, opened, opened_mut, reviewed, wanted_art};
use super::{
    HOUR, OPENCODE_INSTALLING, OPENCODE_MISSING, OPENCODE_READY, beside_pi, chat, offered,
};
use crate::shown::Shown;
use crate::state::App;

/// The sheet at `stage` with its names filled in and no workspace picked.
/// Routing's list for OpenCode 2 is `models`, and the programs stand as
/// `programs` says.
pub(crate) fn prepare(s: &mut App, stage: Stage, models: Models, programs: &[u8]) {
    crate::panes::projects::scene(s, "");
    s.data.projects.registry = Some(
        serde_json::from_value(json!({"workspaces": [], "projects": []})).expect("a registry"),
    );
    let now = s.fleet_model().now;
    let mut scan = super::scan(now, None);
    scan.opencode1_chats = Some(0);
    scan.chats = [
        ("Before the move", "old-notes", HOUR, 310),
        ("Watering", "garden", 2 * HOUR, 96),
        ("Opening hours", "shop", 3 * HOUR, 640),
        ("Price list", "shop", 4 * HOUR, 210),
    ]
    .into_iter()
    .map(|(title, project, ago, messages)| {
        chat(now, "opencode2", title, project, ago, messages, Some(2))
    })
    .collect();
    s.data.harness_programs.programs = Programs::shown(beside_pi(programs));
    Shown::quiet(&mut s.data.import049).seed(scan, Default::default(), None);
    super::super::open(s, &mut Tx::default());
    Shown::quiet(&mut s.data.import049)
        .models
        .insert("opencode2".into(), models);
    let window = s.windows.first_id();
    let scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("the seeded scan");
    let known = super::super::known(s);
    let groups = chats::groups(&scan, &known);
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.picks.seed(&scan);
    let mut kinds = 0u8;
    sheet.setup.follow(&groups, &sheet.picks, || {
        kinds += 1;
        super::super::art::random(Some(kinds.wrapping_mul(37))).expect("an avatar")
    });
    let names = ["Notes", "Beds", "Till", "Prices"];
    for (one, name) in sheet
        .setup
        .projects
        .iter_mut()
        .flat_map(|project| &mut project.alfonsos)
        .zip(names)
    {
        one.name = name.into();
        sheet.names.insert(one.chat.clone(), TextEdit::new(name));
    }
    sheet.stage = stage;
    let wanted = wanted_art(sheet);
    sheet.art.draw_now(wanted, 2.);
}

/// The same for a picture, which sends nothing.
fn open(s: &mut App, stage: Stage, models: Models, programs: &[u8]) {
    prepare(s, stage, models, programs);
    s.windows.scene_mut().gate.look_only();
}

fn models() -> Models {
    Models::plain(&[offered("anthropic", "claude-opus-4-7")])
}

/// Names a new workspace on the first page, which the next `pages` take over.
pub(crate) fn name_workspace(s: &mut App, name: &str, pages: usize) {
    let known = super::super::known(s);
    let scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("the seeded scan");
    let groups = chats::groups(&scan, &known);
    let window = s.windows.first_id();
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.setup.make_workspace(0);
    let key = sheet.setup.projects[0].key.clone();
    sheet.setup.name_workspace(&key, name.into());
    for at in 1..=pages {
        sheet.setup.start_with_the_last(at, &groups);
    }
}

/// The shop's page, whose two chats run in a program that isn't there.
pub(super) fn missing(s: &mut App) {
    open(s, Stage::Project(2), Models::EMPTY, OPENCODE_MISSING);
    name_workspace(s, "Home", 2);
}

pub(super) fn installing(s: &mut App) {
    open(s, Stage::Project(2), Models::EMPTY, OPENCODE_INSTALLING);
    name_workspace(s, "Home", 2);
}

/// The program is there, and nobody signed in to a service for it.
pub(super) fn no_model(s: &mut App) {
    open(s, Stage::Project(2), no_login_fits(), OPENCODE_READY);
    super::super::super::empty_models::sample_routing_version(s, "0.1.2");
    Shown::quiet(&mut s.data.import049).seed_fresh("opencode2");
    name_workspace(s, "Home", 2);
}

pub(super) fn found_no_model(s: &mut App) {
    open(s, Stage::Found, no_login_fits(), OPENCODE_READY);
    super::super::super::empty_models::sample_routing_version(s, "0.1.2");
}

fn no_login_fits() -> Models {
    use alfonso_core::wire::head_model::{Choices, EmptyReason};
    let choices = Choices {
        catalog_version: "41".into(),
        runner_module: "thalamus-like".into(),
        models: Vec::new(),
        empty_reason: Some(EmptyReason::NoLoginFits),
    };
    Models::read(choices, false)
}

/// The program is there, and routing offers no model for it because the vault
/// keeps the company gateway's key from it.
pub(super) fn keys_withheld(s: &mut App) {
    crate::source::vault_access::sample(&mut s.data);
    let list = alfonso_core::wire::head_model::Choices {
        catalog_version: "41".into(),
        runner_module: "thalamus-like".into(),
        models: Vec::new(),
        empty_reason: Some(alfonso_core::wire::head_model::EmptyReason::KeysWithheld(
            vec!["llm-gateway".into()],
        )),
    };
    open(
        s,
        Stage::Project(2),
        Models::read(list, false),
        OPENCODE_READY,
    );
    name_workspace(s, "Home", 2);
}

/// Routing couldn't be asked.
pub(super) fn unread(s: &mut App) {
    open(
        s,
        Stage::Project(2),
        Models::Failed("Routing isn't running right now.".into()),
        OPENCODE_READY,
    );
    name_workspace(s, "Home", 2);
}

/// The second page's Workspace menu, with the workspace of the first.
pub(super) fn workspace(s: &mut App) {
    open(s, Stage::Project(1), models(), OPENCODE_READY);
    name_workspace(s, "Home", 1);
    super::super::draw::open_workspaces(s, 1, &mut Tx::default());
}

pub(super) fn review(s: &mut App) {
    open(s, Stage::Review, models(), OPENCODE_READY);
    name_workspace(s, "Home", 2);
}

/// Back on the review after the person declined the third project's check.
pub(super) fn declined(s: &mut App) {
    review(s);
    stop(s);
}

pub(super) fn cannot_ask(s: &mut App) {
    use alfonso_core::wire::import_run;
    use subc_client_rs::CallError;

    review(s);
    crate::dialog::setup::scenes::service_setup_required(s);
    let window = s.windows.first_id();
    let sheet = opened(s, window).expect("the sheet");
    let launch = reviewed(s, sheet).expect("a review to send");
    let reply = CallError::Module(
        serde_json::from_value(json!({
            "code": "operator_presence_unavailable", "message": "could not ask",
            "detail": {"reason": "setup_required"}
        }))
        .unwrap(),
    );
    let failure = import_run::start_reply(Err(reply)).unwrap_err();
    let refusal = Refusal::of(&failure, &launch.projects);
    opened_mut(s, window).expect("the sheet").launching = Some(Launching {
        launch,
        sending: false,
        failure: Some(refusal),
    });
}

fn stop(s: &mut App) {
    let window = s.windows.first_id();
    let sheet = opened(s, window).expect("the sheet");
    let launch = reviewed(s, sheet).expect("a review to send");
    let names = launch.projects.clone();
    let added: Vec<String> = launch.writes()[..2]
        .iter()
        .map(|write| write.target().to_owned())
        .collect();
    let stop = CheckedStop::from(Failure::Refusal("operator_declined".into()));
    let refusal = Refusal::of_write(&launch.writes()[2], &stop, &names);
    opened_mut(s, window).expect("the sheet").launching = Some(Launching {
        launch: launch.having_added(added),
        sending: false,
        failure: Some(refusal),
    });
}

/// The same with a long word in every place that holds a name.
pub(super) fn long(s: &mut App) {
    let long = "with-a-name-that-goes-on-and-on-and-on-and-on-and-on-and-on-and-on-and-on";
    open(s, Stage::Review, models(), OPENCODE_READY);
    if let Some(Ok(scan)) = &mut Shown::quiet(&mut s.data.import049).scan {
        for chat in &mut scan.chats {
            chat.folder = format!("{}-{long}", chat.folder);
        }
    }
    let scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("the seeded scan");
    let known = super::super::known(s);
    let groups = chats::groups(&scan, &known);
    let window = s.windows.first_id();
    let sheet = opened_mut(s, window).expect("the sheet");
    // The folders are other ones now, so their pages are made anew.
    let mut names = Vec::new();
    for one in sheet.setup.projects.iter().flat_map(|one| &one.alfonsos) {
        names.push((one.name.clone(), one.avatar.clone()));
    }
    let mut avatars = names.iter().map(|(_, avatar)| avatar.clone());
    sheet
        .setup
        .follow(&groups, &sheet.picks, || avatars.next().expect("an avatar"));
    for (one, (name, _)) in sheet
        .setup
        .projects
        .iter_mut()
        .flat_map(|project| &mut project.alfonsos)
        .zip(&names)
    {
        one.name.clone_from(name);
    }
    name_workspace(s, &format!("Home {long}"), 2);
    stop(s);
}

/// The shop's folder was renamed or deleted since.
pub(super) fn gone(s: &mut App) {
    open(s, Stage::Project(2), models(), OPENCODE_READY);
    name_workspace(s, "Home", 2);
    Shown::quiet(&mut s.data.import049).seed_gone(super::folder("shop"));
}

pub(super) fn gone_review(s: &mut App) {
    review(s);
    Shown::quiet(&mut s.data.import049).seed_gone(super::folder("shop"));
}

/// Its chats got another folder.
pub(super) fn moved(s: &mut App) {
    gone_review(s);
    let window = s.windows.first_id();
    super::super::folders::chosen(
        s,
        window,
        &GroupKey::Folder(super::folder("shop")),
        &super::folder("corner-shop"),
        &mut Tx::default(),
    );
}

/// The program was installed a moment ago and hasn't started once yet.
pub(super) fn starting(s: &mut App) {
    open(s, Stage::Project(2), Models::EMPTY, OPENCODE_READY);
    super::super::super::empty_models::sample_routing_version(s, "0.1.2");
    Shown::quiet(&mut s.data.import049).seed_fresh("opencode2");
    name_workspace(s, "Home", 2);
}
