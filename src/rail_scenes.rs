//! Named pictures of the rail: its lists in each order with the header's
//! panels open, its right-click menu and holds, including how a personal
//! sleep looks in chat, and reports under their supervisors. They need no
//! connection to the daemon.

use alfonso_core::dnd::HoldKind;
use alfonso_core::model::{AskKind, DndLayer, HoldClaim, Workspace};
use alfonso_core::panes::rail::{Choice, Sort};
use alfonso_core::wire::dnd::{Change, Failure};
use rune::Tx;

use crate::Scene;
use crate::state::App;
use crate::{dialog, rail, shell};

/// Gives the sample rail a known session so its stop command can open the confirmation.
pub(crate) fn context_rail(s: &mut App, long: bool) {
    s.show_page("Focus");
    *s.windows.scene_mut().focus = "Clio".into();
    dialog::agent_scenes::stop(s, dialog::agent_scenes::Stop::Rest);
    s.close_dialog(s.windows.first_id());
    if long && let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == "Clio") {
        agent.name =
            "TranscontinentalReleaseObservatoryCoordinatorAcrossAllOperatingSystems".repeat(2);
    }
}

pub(crate) enum RailDndScene {
    Menu,
    Times,
    Quiet,
    Itself,
    Narrow,
    Refused,
}

// The sample's date at 19:42 UTC, so the time menu shows "until 20:42"
// for one hour and "tomorrow" for the next 08:00.
pub(crate) const RAIL_DND_SCENE_NOW: i64 = 1_792_870_920_000;

pub(crate) fn rail_dnd_scene(s: &mut App, scene: RailDndScene) {
    s.pin_sample_time(RAIL_DND_SCENE_NOW);
    context_rail(s, false);
    let held = match scene {
        RailDndScene::Quiet => Some(("Clio", "user_agent")),
        RailDndScene::Itself => Some(("Clio", "agent_self")),
        RailDndScene::Narrow => Some(("Celia", "user_agent")),
        _ => None,
    };
    if let Some((id, layer)) = held {
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .expect("sample Fonso");
        agent.dnd = vec![DndLayer::until(layer, RAIL_DND_SCENE_NOW + 118 * 60_000)];
    }
    let refused = match scene {
        RailDndScene::Refused => Some("Clio"),
        RailDndScene::Narrow => Some("Mae"),
        _ => None,
    };
    if let Some(id) = refused {
        s.data.finish_dnd(
            id,
            Change::Set(Some(RAIL_DND_SCENE_NOW + 3_600_000)),
            Err(Failure::UnknownHead),
        );
    }
    let point = [118., shell::TITLE_BAR + 28.];
    let mut tx = Tx::default();
    match scene {
        RailDndScene::Narrow => *s.windows.scene_mut().rail_open = false,
        RailDndScene::Times => shell::rail_hold_times(
            s,
            "Clio",
            alfonso_core::dnd::HoldKind::DoNotDisturb,
            point,
            &mut tx,
        ),
        _ => shell::rail_menu(s, "Clio", point, &mut tx),
    }
}

pub(crate) enum RailSleepScene {
    Menu,
    Times,
    Asleep,
    NoEnd,
    Restart,
    Both,
    Narrow,
    Refused,
    Long,
}

const MORNING: i64 = RAIL_DND_SCENE_NOW + (12 * 60 + 18) * 60_000;
const RESTART: i64 = RAIL_DND_SCENE_NOW + 118 * 60_000;

fn sleep(s: &mut App, agent: &str, claims: &[(&str, Option<i64>)]) {
    let row = s
        .model
        .agents
        .iter_mut()
        .find(|row| row.id == agent)
        .expect("sample Fonso");
    row.dnd.push(DndLayer {
        layer: "move_hold".into(),
        until_ms: claims
            .iter()
            .map(|(_, time)| *time)
            .collect::<Option<Vec<_>>>()
            .and_then(|times| times.into_iter().max()),
        held_by: claims
            .iter()
            .map(|&(claim, until_ms)| HoldClaim {
                claim: claim.into(),
                until_ms,
            })
            .collect(),
    });
}

pub(crate) fn rail_sleep_scene(s: &mut App, scene: RailSleepScene) {
    use RailSleepScene::*;
    s.pin_sample_time(RAIL_DND_SCENE_NOW);
    context_rail(s, matches!(scene, Long));
    match scene {
        Asleep | Long => sleep(s, "Clio", &[("person", Some(MORNING))]),
        NoEnd | Refused => sleep(s, "Clio", &[("person", None)]),
        Restart => sleep(s, "Clio", &[("restart", Some(RESTART))]),
        Both => sleep(
            s,
            "Clio",
            &[("person", Some(MORNING)), ("restart", Some(RESTART))],
        ),
        Narrow => {
            let celia = s
                .model
                .agents
                .iter_mut()
                .find(|row| row.id == "Celia")
                .expect("sample Fonso");
            celia.dnd.push(DndLayer::until("user_agent", RESTART));
            sleep(s, "Mae", &[("person", Some(MORNING))]);
        }
        Menu | Times => {}
    }
    if matches!(scene, Refused | Long) {
        // These are displayed replies, not writes from the picture.
        use alfonso_core::dnd::Refused;
        for (agent, change) in [("Clio", Change::Wake), ("Celia", Change::Sleep(None))] {
            s.data.keep_dnd_refusal(
                agent,
                HoldKind::Sleep,
                Some(Refused {
                    change,
                    why: Failure::Unanswered,
                    from: None,
                }),
            );
        }
    }
    let x = if matches!(scene, Refused) { 245. } else { 118. };
    let point = [x, shell::TITLE_BAR + 28.];
    let mut tx = Tx::default();
    match scene {
        Narrow => *s.windows.scene_mut().rail_open = false,
        Times => shell::rail_hold_times(s, "Clio", HoldKind::Sleep, point, &mut tx),
        _ => shell::rail_menu(s, "Clio", point, &mut tx),
    }
}

pub(crate) fn chat_asleep(s: &mut App) {
    let agent = "Clio";
    s.pin_sample_time(RAIL_DND_SCENE_NOW);
    s.show_alone(agent.into());
    s.chat_pick(
        s.windows.first_id(),
        agent,
        crate::chat::levels::Level::Conversation,
    );
    sleep(s, agent, &[("person", None)]);
    s.chat_draft(s.windows.first_id(), agent)
        .insert("Can you check the release notes?");
}

// One function for each Sleep scene, so the scene table names each in a line.
pub(crate) fn sleep_menu(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Menu)
}

pub(crate) fn sleep_times(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Times)
}

pub(crate) fn sleep_asleep(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Asleep)
}

pub(crate) fn sleep_no_end(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::NoEnd)
}

pub(crate) fn sleep_restart(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Restart)
}

pub(crate) fn sleep_both(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Both)
}

pub(crate) fn sleep_narrow(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Narrow)
}

pub(crate) fn sleep_refused(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Refused)
}

pub(crate) fn sleep_long(s: &mut App) {
    rail_sleep_scene(s, RailSleepScene::Long)
}

/// The sample fleet with each Alfonso in a project of its own, named as the sample
/// names it, except Stella, Abel, Milo and Celia, who share one. The rail lists
/// them by project, nesting reports within their project.
fn reports_fleet(s: &mut App, long: bool) {
    context_rail(s, long);
    s.windows.scene_mut().rail_list.sort = Sort::Project;
    for agent in s.model.agents.iter_mut() {
        if ["Stella", "Abel", "Milo", "Celia"].contains(&agent.id.as_str()) {
            agent.project = "bakery-kitchen".into();
        }
        agent.project_id = Some(format!("p-{}", agent.project));
        if agent.id == "Abel" {
            agent.harness = "Model Runner".into();
        }
    }
}

fn agent<'a>(s: &'a mut App, id: &str) -> &'a mut alfonso_core::model::Agent {
    s.model
        .agents
        .iter_mut()
        .find(|agent| agent.id == id)
        .expect("sample Fonso")
}

/// Makes `report` a hire under `head` in their project.
fn hire(s: &mut App, report: &str, head: &str) {
    agent(s, report).project_supervisor = Some(head.into());
}

/// Puts `report` under the workspace head `head`.
fn head(s: &mut App, report: &str, head: &str) {
    agent(s, report).reporting.reports_to = Some(alfonso_core::wire::reporting::ReportLink {
        agent_id: head.into(),
        name: head.into(),
    });
}

/// Abel and Milo are hires under Stella in its project, so they stand under it;
/// Conrad reports to Clio, who is in another project, so it names it.
pub(crate) fn reports(s: &mut App) {
    reports_fleet(s, false);
    hire(s, "Abel", "Stella");
    hire(s, "Milo", "Stella");
    head(s, "Conrad", "Clio");
}

/// The same, with the rail folded to its creatures, which keeps the order
/// and draws nothing more.
pub(crate) fn reports_folded(s: &mut App) {
    reports(s);
    *s.windows.scene_mut().rail_open = false;
}

/// Workspace heads, who have no project, in two workspaces: Theodore and
/// Alma report to Clio in its workspace and stand under it, and Conrad
/// reports to Clio from the other workspace, so it names it.
pub(crate) fn reports_heads(s: &mut App) {
    reports_fleet(s, false);
    for agent in s.model.agents.iter_mut() {
        let (id, name) = if ["Mae", "Conrad"].contains(&agent.id.as_str()) {
            ("w-ocean", "Ocean Lab")
        } else {
            ("w-bakehouse", "Bakehouse")
        };
        agent.workspace = Some(alfonso_core::model::Workspace {
            id: id.into(),
            name: name.into(),
        });
        if ["Clio", "Alma", "Theodore", "Conrad"].contains(&agent.id.as_str()) {
            agent.project_id = None;
        }
    }
    head(s, "Theodore", "Clio");
    head(s, "Alma", "Clio");
    head(s, "Conrad", "Clio");
}

/// Two levels: Celia reports to Milo, who reports to Stella beside Abel; and
/// Theodore, hired under Celia, would be a third level, so it stands at the left
/// edge again, right after Celia, and names Celia.
fn reports_deep_fleet(s: &mut App, long: bool) {
    reports_fleet(s, long);
    agent(s, "Theodore").project = "bakery-kitchen".into();
    agent(s, "Theodore").project_id = Some("p-bakery-kitchen".into());
    hire(s, "Abel", "Stella");
    hire(s, "Milo", "Stella");
    hire(s, "Celia", "Milo");
    hire(s, "Theodore", "Celia");
    head(s, "Conrad", "Clio");
}

pub(crate) fn reports_deep(s: &mut App) {
    reports_deep_fleet(s, false)
}

/// The two levels with long names: a supervisor's (Clio), and those of
/// Alfonsos standing one and two levels down.
pub(crate) fn reports_long(s: &mut App) {
    reports_deep_fleet(s, true);
    agent(s, "Milo").name = "MotorControlForEveryOperatingSystemAtOnce".into();
    agent(s, "Celia").name = "CerebellumCoordinationAcrossAllTheProjects".into();
}

/// The pictures of the rail's lists in each order and with each of the header's
/// panels open. They show the sample rows listed in [`LIST_ROWS`], the rail working
/// out their order and badges itself.
pub(crate) const LIST_SCENES: &[Scene] = &[
    ("rail-lists-rest", |s| lists(s, Sort::Asks)),
    ("rail-lists-chosen", |s| {
        lists(s, Sort::Asks);
        s.windows.scene_mut().rail_list.choices = two_projects();
    }),
    ("rail-lists-name", |s| lists(s, Sort::Name)),
    ("rail-lists-project", |s| lists(s, Sort::Project)),
    ("rail-lists-new", |s| {
        lists(s, Sort::Asks);
        rail::panel::scene_new(s);
    }),
    ("rail-lists-collapsed", |s| {
        lists(s, Sort::Asks);
        *s.windows.scene_mut().rail_open = false;
        rail::panel::scene_lists(s);
    }),
    ("rail-lists-filter", |s| {
        lists(s, Sort::Asks);
        two_workspaces(s);
        rail::panel::scene_filter_drafting(s, two_projects());
    }),
];

/// The rail's Sessions list with and without support on this computer.
pub(crate) const SESSION_SCENES: &[Scene] = &[
    ("rail-sessions-untitled", untitled_sessions),
    ("rail-sessions-needs-update", |s| {
        if s.sample() {
            s.show_page("Focus");
            crate::source::quick_sessions::scene::needs_update(s);
        }
    }),
];

pub(crate) const PAUSE_SCENES: &[Scene] = &[
    ("fleet-before-pause", |s| pause_fleet(s, false)),
    ("fleet-paused", |s| pause_fleet(s, true)),
    ("fleet-paused-long", |s| {
        pause_fleet(s, true);
        agent(s, "Mae").name =
            "Mae of the Intercontinental Release and Readiness Observatory".into();
    }),
];

pub(crate) const PAUSE_NEXT: i64 = 1_798_931_700_000;

/// A fixed date keeps the retry line the same each time the scene is drawn.
pub(crate) fn pause_fleet(s: &mut App, paused: bool) {
    use alfonso_core::model::AgentState;
    use alfonso_core::wire::residence::TurnPause;

    s.pin_sample_time(1_798_634_520_000);
    s.show_page("Fleet");
    *s.windows.scene_mut().rail_open = true;
    s.model
        .agents
        .retain(|agent| ["Colin", "Mae", "Celia"].contains(&agent.id.as_str()));
    s.model.asks.clear();
    let since = s.model.now - 16 * 60_000;
    for row in &mut s.model.agents {
        row.workspace = Some(Workspace {
            id: "cloud".into(),
            name: "Cloud".into(),
        });
    }
    let mae = agent(s, "Mae");
    mae.since = since;
    mae.state = if paused {
        AgentState::Paused
    } else {
        AgentState::Working
    };
    mae.paused = paused.then(|| TurnPause {
        reason: "account_limit".into(),
        since_ms: since,
        next_ms: Some(PAUSE_NEXT),
    });
}

fn untitled_sessions(s: &mut App) {
    use crate::source::quick_sessions::{Line, Rail, WindowChoice};
    use alfonso_core::panes::quick_sessions::{OwnerKey, RowKey};

    const HERE: &str = "11111111111111111111111111111111";
    const PAIRED: &str = "22222222222222222222222222222222";
    if !s.sample() {
        return;
    }
    s.show_page("Focus");
    let now = s.model.now;
    // This computer gives its id where it has no name to give.
    let rows = [
        (HERE, HERE, None, "/Users/me/garden", 4),
        (PAIRED, "Workshop", None, "/Users/me/bakery-orders", 25),
        (
            HERE,
            HERE,
            Some("Check the release notes"),
            "/Users/me/trail-club",
            70,
        ),
    ];
    let rows = rows
        .map(|(owner, computer, title, folder, minutes)| Line {
            key: RowKey {
                owner: OwnerKey::new(owner),
                id: format!("session-{minutes}"),
            },
            title: title.map(str::to_owned),
            folder: folder.into(),
            own_folder: false,
            computer: computer.into(),
            here: owner == HERE,
            activity: None,
            last_activity_at_ms: None,
            last_turn_failed: None,
            created_at_ms: u64::try_from(now - minutes * 60_000).unwrap_or_default(),
        })
        .to_vec();
    let window = s.windows.first_id();
    *s.windows.scene_mut().quick_sessions = WindowChoice {
        sessions: true,
        ..WindowChoice::default()
    };
    let number = s.windows.number(window);
    crate::shown::ShownBy::apply(&mut s.data.quick_session_rails, |rails| {
        rails.insert(
            number,
            Rail {
                identified: true,
                rows: std::sync::Arc::new(rows),
                ..Rail::default()
            },
        );
        crate::shown::Change::Keys(vec![number])
    });
}

/// Runs on OpenCode, as against Model Runner.
const OPEN_CODE: bool = true;
const MODEL_RUNNER: bool = false;

/// The Alfonsos these rail pictures list: each one's name, how many asks and
/// approvals wait on the person, its project, and whether it runs on OpenCode.
/// Eight are the design sample's own, drawn with their creatures; Cora, Chloe, Ava,
/// Paula, Clara and Walter stand only in these pictures, with no creature, so their
/// places are left blank rather than lettered. This is not the rail's order: the
/// rail sorts them itself.
pub(crate) const LIST_ROWS: [(&str, usize, &str, bool); 14] = [
    ("Clio", 24, "bakery-orders", OPEN_CODE),
    ("Abel", 16, "word-search", MODEL_RUNNER),
    ("Mae", 11, "phrasebook", MODEL_RUNNER),
    ("Cora", 6, "shop-signs", OPEN_CODE),
    ("Conrad", 6, "trail-maps", OPEN_CODE),
    ("Colin", 5, "trail-app", OPEN_CODE),
    ("Alma", 5, "trail-club", MODEL_RUNNER),
    ("Celia", 4, "home-energy", OPEN_CODE),
    ("Stella", 4, "bakery-kitchen", MODEL_RUNNER),
    ("Chloe", 0, "bakery-kitchen", MODEL_RUNNER),
    ("Ava", 2, "cake-photos", OPEN_CODE),
    ("Paula", 2, "price-list", MODEL_RUNNER),
    ("Clara", 3, "order-emails", OPEN_CODE),
    ("Walter", 2, "walk-songs", OPEN_CODE),
];

/// The projects of the first workspace in the picture of Filter and sort:
/// exactly the five its tree shows, so nothing is cut off to fit.
const FIRST_WORKSPACE_PROJECTS: [&str; 5] = [
    "bakery-orders",
    "trail-app",
    "phrasebook",
    "trail-club",
    "bakery-kitchen",
];

fn workspace(id: &str, name: &str) -> Option<Workspace> {
    Some(Workspace {
        id: id.into(),
        name: name.into(),
    })
}

/// The Focus page on Clio, the rail listing [`LIST_ROWS`] in the one
/// workspace Bakehouse, in the order `sort`. Chloe is a hire under Stella
/// in their project, and Conrad is asleep with no end set.
fn lists(s: &mut App, sort: Sort) {
    s.show_page("Focus");
    let template = agent(s, "Stella").clone();
    s.model
        .agents
        .retain(|agent| LIST_ROWS.iter().any(|(id, ..)| *id == agent.id));
    for &(id, waiting, project, open_code) in &LIST_ROWS {
        if !s.model.agents.iter().any(|agent| agent.id == id) {
            let mut added = template.clone();
            added.id = id.into();
            added.name = id.into();
            added.status.clear();
            s.model.agents.push(added);
        }
        // The badge counts Prefrontal's count of the asks waiting, less
        // those kept for later, and adds the approvals listed. Giving that
        // count lets the rail's own counting arrive at `waiting`.
        let listed = |kind: AskKind, kept: bool| {
            s.model
                .asks
                .iter()
                .filter(|ask| ask.agent == id && ask.kind == kind && ask.kept.is_some() == kept)
                .count()
        };
        let approvals = listed(AskKind::Approval, false) + listed(AskKind::Approval, true);
        let kept = listed(AskKind::Ask, true);
        let row = agent(s, id);
        row.project = project.into();
        row.project_id = Some(format!("p-{project}"));
        row.workspace = workspace("bakehouse", "Bakehouse");
        row.harness = if open_code {
            "OpenCode 2"
        } else {
            "Model Runner"
        }
        .into();
        row.pending = Some((waiting + kept - approvals) as u64);
    }
    hire(s, "Chloe", "Stella");
    sleep(s, "Conrad", &[("person", None)]);
    *s.windows.scene_mut().focus = "Clio".into();
    s.windows.scene_mut().rail_list.sort = sort;
}

/// Keeps the first workspace's projects in Bakehouse and moves the rest to
/// Studio, but for Walter, who is left in no workspace.
fn two_workspaces(s: &mut App) {
    for row in &mut s.model.agents {
        if row.id == "Walter" {
            row.workspace = None;
        } else if !FIRST_WORKSPACE_PROJECTS.contains(&row.project.as_str()) {
            row.workspace = workspace("studio", "Studio");
        }
    }
}

/// Two projects of Bakehouse, whose Alfonsos are Clio and Colin.
fn two_projects() -> Vec<Choice> {
    ["bakery-orders", "trail-app"]
        .map(|project| Choice::Project(format!("p-{project}")))
        .to_vec()
}
