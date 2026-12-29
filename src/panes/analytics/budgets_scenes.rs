//! Pictures of Budgets with no connection: the Spending Tracker's tagged
//! `budget-fleet-v1.1` status replies for the totals and the computers,
//! laid over the Spending page's own sample of the fleet, Projects, the
//! vault and the named limits (`settings::spending_scene`), at the time
//! the replies were recorded. A picture with a data gap changes one member
//! of an unchanged recording.

use alfonso_core::analytics::Tab;
use alfonso_core::wire::spend_limits::{self as wire, Status};
use serde_json::Value;

use crate::Scene;
use crate::panes::settings::{SpendingPicture, spending_scene};

#[cfg(test)]
tests_in! { analytics:
    #[path = "budgets_scenes_tests.rs"]
    pub(super) mod tests;
}
use crate::shown::Shown;
use crate::state::App;

/// When the samples were recorded: 2 Jan 2026, 10:33 UTC, inside their day
/// and month.
pub(crate) const RECORDED: i64 = 1_767_350_000_000;
/// The samples' day reset.
pub(crate) const DAY_RESET: i64 = 1_767_398_400_000;

/// The Budgets pictures.
pub(crate) const SCENES: &[Scene] = &[
    ("analytics-budgets-credit", |s| {
        stage(s, Sample::InPeriod);
        let recorded: Value = serde_json::from_str(include_str!(
            "../../../fixtures/paid-extras-v1-pretag/fleet-budget-status.json"
        ))
        .unwrap();
        let (status, _) =
            wire::status_reply(&serde_json::to_vec(&recorded["reply"]).unwrap()).unwrap();
        let held = Shown::quiet(&mut s.data.spending);
        let read = held.read.as_mut().unwrap().as_mut().unwrap();
        read.status = status;
    }),
    ("analytics-budgets", |s| stage(s, Sample::InPeriod)),
    ("analytics-budgets-local", |s| stage(s, Sample::Local)),
    ("analytics-budgets-differ", |s| {
        stage(s, Sample::LimitsDiffer)
    }),
    ("analytics-budgets-rollover", |s| {
        stage(s, Sample::StaleRollover)
    }),
    ("analytics-budgets-waiting", |s| {
        stage(s, Sample::InPeriod);
        s.model.now = DAY_RESET;
    }),
    ("analytics-budgets-gaps", |s| stage(s, Sample::Gaps)),
    ("analytics-budgets-none", |s| stage(s, Sample::NoLimits)),
    ("analytics-budgets-reading", |s| stage(s, Sample::Reading)),
    ("analytics-budgets-stop", |s| stage(s, Sample::Stop)),
    ("analytics-budgets-unreadable", |s| {
        stage(s, Sample::UnreadComputer)
    }),
    ("budgets-home", |s| approved(s, State::Home)),
    ("budgets-one", |s| approved(s, State::One)),
    ("budgets-details", |s| approved(s, State::Details)),
    ("budgets-edit", |s| approved(s, State::Edit)),
    ("budgets-agent", |s| approved(s, State::Agent)),
    ("budgets-lower", |s| approved(s, State::Lower)),
    ("budgets-draft", |s| approved(s, State::Draft)),
    ("budgets-review", |s| approved(s, State::Review)),
    ("budgets-rules", |s| approved(s, State::Rules)),
    ("budgets-rollover", |s| approved(s, State::Rollover)),
    ("budgets-waiting", |s| approved(s, State::Waiting)),
    ("budgets-stop", |s| approved(s, State::Stop)),
    ("budgets-settings", |s| approved(s, State::Settings)),
    // The home state with a long name in every place a name goes.
    ("budgets-long-names", long_names),
];

/// The thirteen states of Budgets and of Settings' Spending entry, each
/// drawn from [`Sample`]'s replies with
/// this computer's saved limits as the status says they are in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Three computers, each counted in both periods.
    Home,
    /// This computer alone.
    One,
    /// The named other computer's Details open.
    Details,
    /// The overall row's editor open with its day raised, the keyboard in
    /// that field.
    Edit,
    /// An Alfonso's editor open with its month raised, the keyboard in that
    /// field and the list moved down to the Alfonsos.
    Agent,
    /// The list moved down to the Alfonsos.
    Lower,
    /// The overall day's raise held in the draft, counted in the bar under
    /// the list.
    Draft,
    /// The review of that raise.
    Review,
    /// Budget rules, with both rules.
    Rules,
    /// Yesterday's reports from the other computers still count this month.
    Rollover,
    /// A computer with no report yet, which the totals leave out.
    Waiting,
    /// Paid work stops on this computer until it first syncs.
    Stop,
    /// Settings, whose Spending entry opens Budgets.
    Settings,
}

impl State {
    /// Every state, in its listed order, with its scene's name.
    #[cfg(test)]
    pub(crate) const ALL: [(Self, &'static str); 13] = [
        (Self::Home, "budgets-home"),
        (Self::One, "budgets-one"),
        (Self::Details, "budgets-details"),
        (Self::Edit, "budgets-edit"),
        (Self::Agent, "budgets-agent"),
        (Self::Lower, "budgets-lower"),
        (Self::Draft, "budgets-draft"),
        (Self::Review, "budgets-review"),
        (Self::Rules, "budgets-rules"),
        (Self::Rollover, "budgets-rollover"),
        (Self::Waiting, "budgets-waiting"),
        (Self::Stop, "budgets-stop"),
        (Self::Settings, "budgets-settings"),
    ];

    /// The reply the state's picture shows.
    pub(crate) fn sample(self) -> Sample {
        match self {
            Self::One => Sample::Local,
            Self::Rollover => Sample::StaleRollover,
            Self::Waiting => Sample::NoReport,
            Self::Stop => Sample::Stop,
            _ => Sample::InPeriod,
        }
    }
}

/// Budgets in the first window in state `state`. The
/// editors, dialogs and saved settings are set up by the Spending page's
/// scenes, which hold the settings' sample.
pub(crate) fn approved(s: &mut App, state: State) {
    spending_scene(s, SpendingPicture::Budgets(state));
}

/// The id of the computer the samples name Workshop Desk.
pub(crate) const WORKSHOP_DESK: &str = "00000000000000000000000000000002";

/// A name longer than any row has room for.
pub(crate) const LONG: &str = "Continuous Integration Release Verification and Nightly Regression";

/// The home state with [`LONG`] in every name a row shows: each Alfonso,
/// project, sign-in and the named other computer.
pub(crate) fn long_names(s: &mut App) {
    approved(s, State::Home);
    for (at, agent) in s.model.agents.iter_mut().enumerate() {
        agent.name = format!("{LONG} Fonso {at}");
    }
    if let Some(projects) = s
        .data
        .projects
        .registry
        .as_mut()
        .and_then(|listing| listing.projects.as_mut())
    {
        for (at, project) in projects.iter_mut().enumerate() {
            project.name = format!("{LONG} Project {at}");
        }
    }
    if let Some(list) = s.data.settings.credential_keys.list() {
        let mut list = list.to_vec();
        for (at, row) in list.iter_mut().enumerate() {
            row.name = format!("{LONG} Sign-in {at}");
            if let Some(gateway) = row.gateway.as_mut() {
                gateway.name.clone_from(&row.name);
            }
        }
        s.data.settings.credential_keys.receive::<()>(Ok(list));
    }
    Shown::apply(&mut s.data.spending, |held| {
        if let Some(Ok(read)) = held.read.as_mut()
            && let wire::Sent::Read(computers) = &mut read.status.fleet.computers
        {
            for computer in computers.iter_mut().filter(|c| c.name.is_some()) {
                computer.name = Some(format!("{LONG} Computer"));
            }
        }
        true
    });
}

/// Which reply the picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sample {
    /// Three computers, each counted in both periods.
    InPeriod,
    /// This computer alone.
    Local,
    /// A named computer reports different limits.
    LimitsDiffer,
    /// Yesterday's reports from the other computers still count this month.
    StaleRollover,
    /// The in-period reply with the day's total unreadable, one computer's
    /// month unreadable and a computer listed twice.
    Gaps,
    /// No limit anywhere.
    NoLimits,
    /// Before the Spending Tracker's first answer.
    Reading,
    /// Paid work stops on this computer until it first syncs.
    Stop,
    /// Another computer whose spending record can't be read.
    UnreadComputer,
    /// The in-period reply with its third computer named Portable, which
    /// has never written a report and has no amount in either period, so
    /// the totals leave it out.
    NoReport,
}

fn reply(sample: Sample) -> Value {
    let text = match sample {
        Sample::Local => {
            include_str!("../../../fixtures/budget-fleet-v1.1/status-local.reply.json")
        }
        Sample::LimitsDiffer => {
            include_str!("../../../fixtures/budget-fleet-v1.1/status-limits-differ.reply.json")
        }
        Sample::StaleRollover => {
            include_str!("../../../fixtures/budget-fleet-v1.1/status-stale-rollover.reply.json")
        }
        Sample::UnreadComputer => {
            include_str!(
                "../../../fixtures/budget-fleet-v1.6-pretag/status-unreadable-computer.reply.json"
            )
        }
        Sample::InPeriod
        | Sample::Gaps
        | Sample::NoLimits
        | Sample::Reading
        | Sample::Stop
        | Sample::NoReport => {
            include_str!("../../../fixtures/budget-fleet-v1.1/status-in-period.reply.json")
        }
    };
    let mut reply: Value = serde_json::from_str(text).expect("a pinned status");
    let result = &mut reply["result"];
    match sample {
        Sample::Gaps => {
            result["overall"]["day"]["priced_nanos"] = Value::from("unreadable");
            let remote = "00000000000000000000000000000002";
            result["overall"]["month"]["by_computer"][remote]["held_nanos"] = Value::from(-1);
            let again = result["computers"][2].clone();
            result["computers"]
                .as_array_mut()
                .expect("a list")
                .push(again);
        }
        Sample::Stop => result["when_unreachable"] = Value::from("stop"),
        // The recording counts its third computer's zero reports, which
        // add nothing to either total: taken out, the reported amounts
        // still sum to the totals. The name is the optional one v1.1 adds.
        Sample::NoReport => {
            let portable = "00000000000000000000000000000003";
            let computer = &mut result["computers"][2];
            computer["name"] = Value::from("Portable");
            computer["written_at_ms"] = Value::Null;
            for period in ["day", "month"] {
                let cells = result["overall"][period]["by_computer"]
                    .as_object_mut()
                    .expect("the period's reports");
                cells.remove(portable).expect("a zero report to take out");
            }
        }
        _ => {}
    }
    reply
}

/// The tagged reply's totals and computers, with the Spending page
/// sample's named limits and default in place of the reply's empty ones.
/// The named rows take the reply's own resets, so every column ends with
/// the tagged day and month.
fn status(sample: Sample, named: &Status) -> Status {
    let reply = reply(sample);
    let reset = |period: &str| reply["result"]["overall"][period]["resets_at_ms"].as_i64();
    let resets = (reset("day"), reset("month"));
    let body = serde_json::to_vec(&reply).expect("a status");
    let mut status = wire::status_reply(&body).expect("the status reads").0;
    if sample != Sample::NoLimits {
        status.alfonso.clone_from(&named.alfonso);
        status.project.clone_from(&named.project);
        status.sign_in.clone_from(&named.sign_in);
        status.alfonso_default = named.alfonso_default.clone();
        for row in [
            &mut status.alfonso,
            &mut status.project,
            &mut status.sign_in,
        ]
        .into_iter()
        .flatten()
        .flat_map(|rows| rows.values_mut())
        {
            (row.day.resets_at_ms, row.month.resets_at_ms) = resets;
        }
    } else {
        for period in [&mut status.overall.day, &mut status.overall.month]
            .into_iter()
            .flatten()
        {
            period.limit_nanos = None;
            period.reached = false;
            period.source = None;
        }
    }
    status
}

/// Budgets showing `sample` in the first window, with the sample fleet.
pub(crate) fn stage(s: &mut App, sample: Sample) {
    let picture = if sample == Sample::NoLimits {
        SpendingPicture::None
    } else {
        SpendingPicture::Set
    };
    spending_scene(s, picture);
    let held = Shown::quiet(&mut s.data.spending);
    let named = match held.read.take() {
        Some(Ok(read)) => read,
        _ => panic!("the Spending page's sample is installed"),
    };
    if sample == Sample::Reading {
        *held = wire::Held::default();
    } else {
        held.read = Some(Ok(wire::Read {
            status: status(sample, &named.status),
            ..named
        }));
    }
    s.model.now = RECORDED;
    s.data.analytics.tab = Tab::Budgets;
    s.show_view_keyed("Analytics");
}
