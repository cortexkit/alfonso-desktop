//! Pictures of "Update all…" on the Updates page, with invented packages:
//! the page with its button, and the dialog while it checks, with nine
//! updates that change nothing in their access, with one that asks for more
//! and two that aren't in the update, with two that ask for more, after the
//! update with two packages still on their way, and with long names. The
//! reviews are made up from the service's recorded ones
//! (`review::update_all::sample`) and read through the live decoder and
//! core's rules. A picture sends nothing: an approval is taken as far as
//! core's own state.

use alfonso_core::panes::catalog::review::computers::Reading;
use alfonso_core::panes::catalog::review::update_all::sample::{self as made_up, Made, Said};
use alfonso_core::panes::catalog::review::update_all::{Offer, Updates as Together};
use alfonso_core::panes::catalog::review::{Answered, Asked, Inventory, Now};
use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::updates::{Computer, PackageUpdate, Section, Updates};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::review as wire;
use serde_json::{Value, json};

use super::super::sample;
use crate::dialog::Dialog;
use crate::panes::catalog::review::update_all::Opened;
use crate::shown::Shown;
use crate::source::catalog_reads::reviews::HERE;
use crate::source::catalog_reads::{local_scene, review_facts, scene_settle};
use crate::state::App;

mod mock;
pub(crate) use mock::packages as mock_packages;
#[cfg(test)]
pub(crate) use mock::scrolls as scrolling_packages;

pub(crate) const UPDATE_ALL_SCENES: &[crate::Scene] = &[
    ("settings-updates-all", page),
    ("settings-updates-all-checking", |s| {
        dialog(s, &everything(), Then::Checking)
    }),
    ("settings-updates-all-nine", |s| {
        dialog(s, &everything()[..9], Then::Reviewed)
    }),
    ("settings-updates-all-held", |s| {
        dialog(s, &everything()[..3], Then::Held)
    }),
    ("settings-updates-all-asks", |s| {
        dialog(s, &mixed(), Then::Reviewed)
    }),
    ("settings-updates-all-two", |s| {
        dialog(s, &two(), Then::Reviewed)
    }),
    ("settings-updates-all-saved", |s| {
        dialog(s, &everything()[..9], Then::Saved)
    }),
    ("settings-updates-all-long", |s| {
        dialog(s, &long(), Then::Reviewed)
    }),
    ("settings-updates-all-mock", |s| {
        light_dialog(s, &mock_packages(), Then::Reviewed)
    }),
    ("settings-updates-all-open", |s| {
        light_dialog(s, &mock_packages(), Then::Unticked)
    }),
    ("settings-updates-all-scroll", |s| {
        light_dialog(s, &mock::scrolls(), Then::Reviewed)
    }),
];

/// An invented package: the name the page shows and its update.
pub(crate) type Package = (&'static str, Made<'static>);

const fn package(
    name: &'static str,
    package: &'static str,
    from: &'static str,
    to: &'static str,
    said: Said,
) -> Package {
    (
        name,
        Made {
            package,
            from,
            to,
            said,
            parents: &[],
        },
    )
}

/// Ten automations that change nothing in their access.
pub(crate) fn everything() -> Vec<Package> {
    vec![
        package(
            "Board tidy",
            "@cortexkit/flow-board-tidy",
            "9.0.2",
            "9.0.3",
            Said::Same,
        ),
        package(
            "Daily check-in",
            "@cortexkit/flow-daily-check-in",
            "2.0.0",
            "2.0.1",
            Said::Same,
        ),
        package(
            "Release notes",
            "@cortexkit/flow-release-notes",
            "1.4.0",
            "1.4.2",
            Said::Same,
        ),
        package(
            "Stale branches",
            "@cortexkit/flow-stale-branches",
            "3.1.0",
            "3.1.1",
            Said::Same,
        ),
        package(
            "Weekly review",
            "@cortexkit/flow-weekly-review",
            "1.0.4",
            "1.0.5",
            Said::Same,
        ),
        package(
            "Quiet hours",
            "@cortexkit/flow-quiet-hours",
            "2.2.0",
            "2.2.1",
            Said::Same,
        ),
        package(
            "Ask reminders",
            "@cortexkit/flow-ask-reminders",
            "1.1.0",
            "1.1.1",
            Said::Same,
        ),
        package(
            "Budget watch",
            "@cortexkit/flow-budget-watch",
            "4.0.0",
            "4.0.1",
            Said::Same,
        ),
        package(
            "Room digest",
            "@cortexkit/flow-room-digest",
            "1.3.0",
            "1.3.1",
            Said::Same,
        ),
        package(
            "Meeting prep",
            "@cortexkit/flow-meeting-prep",
            "1.0.0",
            "1.0.1",
            Said::Same,
        ),
    ]
}

/// Five that change nothing, a plugin that asks for more, an automation
/// that needs more access and one that asks the person to choose.
pub(crate) fn mixed() -> Vec<Package> {
    let mut all = everything();
    all.truncate(5);
    all.insert(
        2,
        package(
            "Issue tracker",
            "@cortexkit/plugin-issue-tracker",
            "1.6.0",
            "1.7.0",
            Said::PluginActions,
        ),
    );
    all.push(package(
        "CI watch",
        "@cortexkit/flow-ci-watch",
        "3.0.0",
        "3.0.1",
        Said::Wider,
    ));
    all.push(package(
        "Morning mail",
        "@cortexkit/flow-morning-mail",
        "1.2.0",
        "1.3.0",
        Said::Choice,
    ));
    all
}

/// Two plugins that ask for more, each with changes of its own, and one
/// automation that changes nothing.
fn two() -> Vec<Package> {
    let plugin = |name, id, from, to| package(name, id, from, to, Said::PluginActions);
    let mut all = everything();
    all.truncate(1);
    all.push(plugin(
        "Issue tracker",
        "@cortexkit/plugin-issue-tracker",
        "1.6.0",
        "1.7.0",
    ));
    all.push(plugin(
        "Shared calendar",
        "@cortexkit/plugin-shared-calendar",
        "2.1.0",
        "2.2.0",
    ));
    all
}

/// Long words in every place a name goes.
fn long() -> Vec<Package> {
    vec![
        package(
            "Keeps every project board tidy and tells each owner what moved overnight",
            "@cortexkit/flow-keeps-every-project-board-tidy-and-tells-each-owner",
            "10.120.3-beta.20261215",
            "10.121.0-beta.20261222",
            Said::Same,
        ),
        package(
            "Issue tracker for very large engineering organisations with many teams",
            "@cortexkit/plugin-issue-tracker-for-very-large-engineering-organisations",
            "10.120.3-beta.20261215",
            "10.121.0-beta.20261222",
            Said::PluginActions,
        ),
        package(
            "Watches the builds of every repository and wakes whoever broke one",
            "@cortexkit/flow-watches-the-builds-of-every-repository",
            "10.120.3-beta.20261215",
            "10.121.0-beta.20261222",
            Said::Wider,
        ),
    ]
}

/// The page as it lists `packages`.
pub(crate) fn listed(packages: &[Package]) -> Updates {
    Updates {
        checked_at: None,
        own: Default::default(),
        computer: Section::Known(Computer::default()),
        catalog: Section::Known(
            packages
                .iter()
                .map(|(name, made)| PackageUpdate {
                    name: (*name).into(),
                    package: made.package.into(),
                    from: made.from.into(),
                    to: made.to.into(),
                })
                .collect(),
        ),
    }
}

fn page(s: &mut App) {
    sample::setup(s, Page::Updates);
    let facts = Updates {
        checked_at: Some(s.model.now),
        ..listed(&everything())
    };
    super::updates::install(s, facts);
}

/// `catalog.installed` with each of `packages` selected and in use at the
/// version its update moves it from.
pub(crate) fn installed(packages: &[Package]) -> Value {
    let rows: Vec<Value> = packages
        .iter()
        .map(|(_, made)| row(made, made.from, "active"))
        .collect();
    json!({"result": {"packages": rows}})
}

/// The same list once the update was saved: the last `behind` packages
/// aren't ready at their new version yet.
pub(crate) fn installed_after(packages: &[Package], behind: usize) -> Value {
    let ready = packages.len().saturating_sub(behind);
    let rows: Vec<Value> = packages
        .iter()
        .enumerate()
        .map(|(at, (_, made))| {
            let here = if at < ready { "active" } else { "waiting" };
            row(made, made.to, here)
        })
        .collect();
    json!({"result": {"packages": rows}})
}

fn row(made: &Made<'_>, version: &str, here: &str) -> Value {
    json!({
        "kind": "flow",
        "name": made.package,
        "version": version,
        "selected": true,
        "pinned": true,
        "here": here,
        "publisher": {"scope": "@cortexkit", "first_party": true},
        "used_by": {"agents": [], "projects": [], "computer": []},
    })
}

/// The made-up answer to the request `body` for a review of some of
/// `packages`.
pub(crate) fn answer(packages: &[Package], id: &str, body: &[u8]) -> Vec<u8> {
    let body: Value = serde_json::from_slice(body).expect("a request");
    let update = &body["params"]["change"]["update"];
    let asked = match update {
        Value::Array(list) => list.iter().collect(),
        one => vec![one],
    };
    let chosen: Vec<Made<'_>> = asked
        .into_iter()
        .map(|one| {
            packages
                .iter()
                .map(|(_, made)| *made)
                .find(|made| one["name"] == made.package)
                .expect("a listed package")
        })
        .collect();
    let mut review = made_up::review(id, &chosen, &[]);
    mock::add_notes(&mut review);
    serde_json::to_vec(&review).expect("a review")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    Checking,
    Reviewed,
    Held,
    Saved,
    Unticked,
}

fn light_dialog(s: &mut App, packages: &[Package], then: Then) {
    dialog(s, packages, then);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
}

fn dialog(s: &mut App, packages: &[Package], then: Then) {
    sample::setup(s, Page::Updates);
    super::updates::install(s, listed(packages));
    // This computer's list is read before the review, as a live window has
    // it before anyone opens one.
    local_scene(s, serde_json::to_vec(&installed(packages)).expect("a list"));
    scene_settle(s);
    let id = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .next_opening();
    let offers = packages
        .iter()
        .map(|(name, made)| Offer {
            package: made.package.into(),
            name: (*name).into(),
            from: made.from.into(),
            to: made.to.into(),
        })
        .collect();
    let mut attempts =
        std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let (mut dialog, mut asked): (Together, Option<Asked>) =
        Together::open(HERE, id, offers, &attempts);
    let mut count = 0;
    if then != Then::Checking {
        prepare(packages, id, &mut dialog, asked.take(), &mut count);
    }
    if then == Then::Unticked {
        dialog.disclose(mock::FAILURES);
        let subset = dialog.toggle(mock::WEEKLY);
        prepare(packages, id, &mut dialog, subset, &mut count);
    }
    let mut waiting = None;
    if matches!(then, Then::Held | Then::Saved) {
        let (connection, current, revision) = review_facts(&s.data.cloud_catalog);
        let list = s.data.cloud_catalog.installed.clone();
        let now = Now {
            connection,
            origin: None,
            inventory: Inventory {
                answer: list.as_ref(),
                current,
                revision,
            },
        };
        let drawn = dialog.drawn(&attempts, &now);
        let review = (then == Then::Held).then(|| dialog.view(&attempts, &now, Reading::Unread));
        // A picture's press is dispatched here and goes nowhere.
        if let Ok(sent) = dialog.dispatch(&drawn, &now, &mut attempts, |_| true) {
            if then == Then::Saved {
                let applied = json!({"result": {
                    "state": "applied",
                    "generation": 12,
                    "pin_digest": "8c7188af850905d2b4d4b188fa6876434032fee9a7e0a195c01c3adf28b362cf",
                }});
                let applied = serde_json::to_vec(&applied).expect("an answer");
                attempts.apply_answered(&sent.key, wire::apply_reply(Ok(applied)));
                let after = serde_json::to_vec(&installed_after(packages, 2)).expect("a list");
                Shown::quiet(&mut s.data.cloud_catalog).readiness_here =
                    Some(wire::readiness(&after).map_err(|_| ()));
            } else {
                waiting = review.map(|view| (view, drawn));
            }
        }
    }
    Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts = attempts;
    *s.windows.scene_mut().dialog = Some(Dialog::UpdateAll(Box::new(
        Opened::scene(dialog).scene_waiting(waiting),
    )));
}

fn prepare(
    packages: &[Package],
    id: u64,
    dialog: &mut Together,
    mut asked: Option<Asked>,
    count: &mut usize,
) {
    while let Some(one) = asked.take() {
        *count += 1;
        let review = answer(packages, &format!("made-up-{count}"), &one.request.body());
        let (reply, named) = wire::updates_reply(Op::CatalogReviewPrepare, Ok(review));
        let answered = Answered {
            route: HERE.into(),
            opening: id,
        };
        asked = dialog.prepared(&answered, one.ticket, reply, &named, &mut || {
            "scene-key".to_owned()
        });
    }
}
