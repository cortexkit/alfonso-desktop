//! Pictures of the window with pages: each page once with something of every
//! kind on it, the pages that open inside one, a Fonso on another computer, a
//! chat that didn't start, changes that wait for Save, long words in every
//! place, and values that aren't known or don't exist. Each sets
//! its state as the details' other pictures do.

use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::own_bot::{Accounts, Standing};
use rune::Tx;

use super::super::scenes::{self, browse, computer, elsewhere, harness, remote};
use super::super::{Opened, opened, opened_mut};
use super::show;
use crate::Scene;
use crate::dialog::persona_config::{one_list_scenes as list, scenes as made};
use crate::state::{App, SCENE};

pub(in crate::dialog::details) const SCENES: &[Scene] = &[
    ("details-window-about", |s| page(s, Part::About)),
    ("details-window-abilities", |s| page(s, Part::Abilities)),
    ("details-window-skills", |s| page(s, Part::Skills)),
    ("details-window-automations", |s| page(s, Part::Automations)),
    ("details-window-automations-there", automations_there),
    ("details-window-folders", |s| page(s, Part::Folders)),
    ("details-window-github", |s| page(s, Part::GitHub)),
    ("details-window-memory", |s| page(s, Part::Memory)),
    ("details-window-tools", |s| page(s, Part::Tools)),
    ("details-window-workers", |s| page(s, Part::Workers)),
    ("details-window-elsewhere", |s| there(s, true)),
    ("details-window-silent", |s| there(s, false)),
    ("details-window-approvals", |s| {
        remote::story(s, false);
    }),
    ("details-window-not-started", not_started),
    ("details-window-name", |s| {
        with(s, scenes::rename);
        held(s).edit = rune::TextEdit::new("Juniper");
    }),
    ("details-window-avatar", |s| with(s, scenes::avatar_type)),
    ("details-window-level", level),
    ("details-window-persona", |s| {
        with(s, |s| scenes::persona_catalog(s, false, false));
    }),
    ("details-window-harness", |s| with(s, harness::pick_runner)),
    ("details-window-computer", |s| with(s, computer::pick)),
    ("details-window-moving", |s| with(s, computer::running)),
    ("details-window-add-folder", |s| with(s, browse::list)),
    ("details-window-bot", |s| {
        page(s, Part::GitHub);
        super::open_bot(s, &mut Tx::default());
    }),
    ("details-window-archive", |s| with(s, scenes::archive_ready)),
    ("details-window-archived", |s| with(s, scenes::archive_done)),
    ("details-window-retire", |s| with(s, scenes::retire)),
    ("details-window-retired", |s| with(s, scenes::retired)),
    ("details-window-heads", |s| {
        with(s, |s| scenes::heads(s, "more"));
    }),
    ("details-window-draft", draft),
    ("details-window-draft-skills", |s| {
        draft(s);
        show(s, Part::Skills, &mut Tx::default());
    }),
    ("details-window-long", long),
    ("details-window-long-about", |s| {
        long(s);
        show(s, Part::About, &mut Tx::default());
    }),
    ("details-window-abilities-open", |s| {
        abilities(s, list::open)
    }),
    ("details-window-abilities-open-warm", |s| {
        warm(s, |s| abilities(s, list::open));
    }),
    ("details-window-abilities-switched", |s| {
        abilities(s, list::switched);
    }),
    ("details-window-abilities-switched-warm", |s| {
        warm(s, |s| abilities(s, list::switched));
    }),
    ("details-window-abilities-many", |s| {
        abilities(s, list::many)
    }),
    ("details-window-abilities-many-warm", |s| {
        warm(s, |s| abilities(s, list::many));
    }),
    ("details-window-abilities-found", |s| {
        abilities(s, list::found)
    }),
    ("details-window-abilities-nothing-found", |s| {
        abilities(s, list::nothing_found);
    }),
    ("details-window-abilities-refused", |s| {
        abilities(s, list::refused);
    }),
    ("details-window-abilities-refused-warm", |s| {
        warm(s, |s| abilities(s, list::refused));
    }),
    ("details-window-abilities-confirm", |s| {
        abilities(s, list::confirm);
    }),
    ("details-window-abilities-confirm-by-press", |s| {
        abilities(s, list::confirm_by_press);
    }),
    ("details-window-abilities-confirm-two", |s| {
        abilities(s, list::confirm_two);
    }),
    ("details-window-abilities-not-yet", |s| {
        abilities(s, list::not_yet);
    }),
    ("details-window-abilities-long", |s| {
        abilities(s, list::long)
    }),
    ("details-window-abilities-none", |s| {
        abilities(s, list::none)
    }),
    ("details-window-about-warm", |s| {
        warm(s, |s| page(s, Part::About));
    }),
    ("details-window-draft-warm", |s| warm(s, draft)),
    ("details-window-closing", closing),
    ("details-window-closing-warm", |s| warm(s, closing)),
    ("details-window-no-project", no_project),
    ("details-window-unread", unread),
];

/// The level of questions in the sample's Settings.
const LEVEL: f64 = 0.4;

const PURPOSE: &str =
    "Plans the orders and the pickup times, and keeps the shop\u{2019}s pages up to date.";

fn held(s: &mut App) -> &mut Opened {
    opened_mut(s, SCENE).expect("the scene opened the details")
}

fn agent(s: &App) -> String {
    opened(s, SCENE)
        .expect("the scene opened the details")
        .agent()
        .to_owned()
}

/// What every page shows of the sample Fonso, over what `start` set up.
fn with(s: &mut App, start: impl FnOnce(&mut App)) {
    start(s);
    fill(s);
}

fn fill(s: &mut App) {
    let id = agent(s);
    if let Some(details) = s.data.details.by_agent.get_mut(&id) {
        details.purpose.get_or_insert_with(|| PURPOSE.to_owned());
    }
    made::fill(s, &id);
    crate::panes::catalog::sample_logos::hold(s);
    super::super::questions::settings_say(s, SCENE, LEVEL);
    s.data.own_bots.accounts = Accounts {
        own: Some("ada-example".into()),
        organizations: Vec::new(),
    };
    s.data.own_bots.bots.entry(id).or_default().standing = Some(Standing::NoBot { key: true });
}

fn page(s: &mut App, part: Part) {
    with(s, |s| {
        harness::begin(s, false);
    });
    show(s, part, &mut Tx::default());
}

/// The page of abilities, with `then` on it.
fn abilities(s: &mut App, then: impl FnOnce(&mut App)) {
    page(s, Part::Abilities);
    then(s);
}

fn warm(s: &mut App, scene: impl FnOnce(&mut App)) {
    s.pick_theme(alfonso_core::appearance::Theme::Warm);
    scene(s);
}

/// Changes on three pages that wait for Save.
fn draft(s: &mut App) {
    page(s, Part::Tools);
    made::change_three(s);
}

/// The question before the window closes over them.
fn closing(s: &mut App) {
    draft(s);
    super::holds(s, &mut Tx::default());
}

/// On another computer, which answers or doesn't.
fn there(s: &mut App, answers: bool) {
    let id = if answers {
        remote::story(s, true).map(|(id, _)| id)
    } else {
        scenes::start(s, false, false);
        elsewhere::away(s, "laptop", false)
    };
    let Some(id) = id else {
        return;
    };
    elsewhere::rename(s, &id, "Clio");
    fill(s);
}

/// The automations of a Fonso on another computer, as that computer gives
/// them.
fn automations_there(s: &mut App) {
    there(s, true);
    let id = agent(s);
    crate::panes::flows::there_scenes::of_fonso(s, &id);
    show(s, Part::Automations, &mut Tx::default());
}

fn not_started(s: &mut App) {
    crate::start_scenes::details(s);
}

/// The level of questions moved to another stop, waiting for its Save.
fn level(s: &mut App) {
    page(s, Part::About);
    super::super::questions::stage_for_scene(s, SCENE);
}

/// Long words in every place a name or a title goes, on the tools.
fn long(s: &mut App) {
    made::long(s);
    let id = agent(s);
    if let Some(details) = s.data.details.by_agent.get_mut(&id) {
        details.purpose = Some(
            "Plans the orders and the pickup times for every branch of the shop, answers the \
             suppliers, keeps the shop\u{2019}s pages and its price list up to date, and writes \
             the weekly report about all of it for everybody who asks for one. "
                .repeat(2),
        );
    }
    let name = "AProjectWithAnExtraordinarilyLongUnbrokenName".repeat(3);
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.project = name.clone();
        if let Some(workspace) = &mut agent.workspace {
            workspace.name = "AWorkspaceWithAnExtraordinarilyLongUnbrokenName".repeat(2);
        }
        agent.harness = "AHarnessWithAnExtraordinarilyLongUnbrokenName".repeat(2);
    }
    held(s).original.project = name;
    *s.data.this_computer = Some("AnUnusuallyLongComputerName".repeat(4));
}

/// A Fonso with no project, and one whose persona says nothing of itself.
fn no_project(s: &mut App) {
    page(s, Part::About);
    let id = agent(s);
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.project_id = None;
        agent.project.clear();
    }
    if let Some(details) = s.data.details.by_agent.get_mut(&id) {
        details.purpose = None;
    }
    let held = held(s);
    held.original.project_id = None;
    held.original.project.clear();
}

/// Nothing has been read about the Fonso yet.
fn unread(s: &mut App) {
    scenes::start(s, false, false);
    let id = agent(s);
    s.data.details.by_agent.remove(&id);
    let held = held(s);
    held.pack = Reading::InFlight;
    held.folders.listing = Reading::InFlight;
}
