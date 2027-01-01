//! The Updates page's scenes, with sample facts that stand in for a real
//! source of updates: three states (two updates to this computer's
//! software, one waiting for a restart, and only a catalog package to
//! update), a catalog check that couldn't reach every package (with and
//! without an update it could confirm), a page with nothing to update, one
//! whose facts couldn't be read, one with long names everywhere a name
//! goes, and four reports with reference pictures, where a check also left
//! some software as it is or found a restart and an update together. A
//! press on any of them is only written down ([`install`]); nothing is
//! checked, installed, restarted or opened.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::updates::{
    Action, Computer, Failed, Finish, Notes, Own, PackageUpdate, Pending, Ready, Section, Skipped,
    Updates,
};
use alfonso_core::setup::upgrade::{Fix, StillToDo};

use super::super::sample;
use crate::panes::settings::UpdatesSource;
use crate::state::App;

mod many;
mod more_info;

pub(crate) const UPDATES_SCENES: &[crate::Scene] = &[
    ("settings-updates-more-info", more_info::closed),
    ("settings-updates-more-info-message", more_info::message),
    ("settings-updates-more-info-edge", more_info::edge),
    ("settings-updates-many", many::show),
    ("settings-updates-many-narrow", many::narrow),
    ("settings-updates-many-open-short", many::open_short),
    (
        "settings-updates-many-open-short-dark",
        many::open_short_dark,
    ),
    ("settings-updates-many-open-long", many::open_long),
    ("settings-updates-many-no-changes", many::no_changes),
    ("settings-updates-ready", |s| scene(s, ready)),
    ("settings-updates-restart", |s| scene(s, restart)),
    ("settings-updates-catalog", |s| scene(s, catalog)),
    ("settings-updates-catalog-incomplete", |s| {
        scene(s, catalog_incomplete)
    }),
    ("settings-updates-catalog-incomplete-none", |s| {
        scene(s, catalog_incomplete_none)
    }),
    ("settings-updates-current", |s| scene(s, current)),
    ("settings-updates-unavailable", |s| scene(s, unavailable)),
    ("settings-updates-cut-off", |s| scene(s, cut_off)),
    ("settings-updates-long", |s| scene(s, long)),
    ("settings-updates-mixed", |s| scene(s, mixed)),
    ("settings-updates-partial", |s| scene(s, partial)),
    ("settings-updates-skipped", |s| scene(s, skipped)),
    ("settings-updates-still-to-do", |s| {
        light_report(s, still_to_do)
    }),
    ("settings-updates-together", |s| scene(s, together)),
    ("settings-updates-ready-check-failed", |s| {
        light_report(s, |at| reported(at, true, false))
    }),
    ("settings-updates-ready-with-updates", |s| {
        light_report(s, |at| reported(at, false, false))
    }),
    ("settings-updates-install-check-failed", |s| {
        light_report(s, |at| reported(at, true, true))
    }),
];

fn light_report(s: &mut App, facts: fn(Option<i64>) -> Updates) {
    scene(s, facts);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
}

fn reported(checked_at: Option<i64>, check_failed: bool, install_failed: bool) -> Updates {
    use alfonso_core::panes::settings::software;
    use serde_json::{Value, json};

    let mut report: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/updates-v1/ck-app-place-failed.json"
    ))
    .unwrap();
    report["app"]["staged"]["version"] = json!("0.3.0");
    report["app"]["installed"] = json!("0.2.0");
    report["app_placement"]["version"] = json!("0.3.0");
    if check_failed {
        report["index"] = json!({
            "state": "unavailable", "signed_at_ms": null,
            "reason": {"code": "offline", "message": "offline"}
        });
        report["plan_digest"] = Value::Null;
    } else {
        report["updates"] = json!([
            {"id": "alfonso-desktop", "name": "Alfonso", "from": "0.2.0",
             "to": "0.3.0", "finish": "app_restart", "notes_url": null},
            {"id": "voice-media", "name": "Voice & Media", "from": "1.2.0",
             "to": "1.2.1", "finish": "module_restart", "notes_url": null}
        ]);
    }
    let placement = report["app_placement"].clone();
    let mut status =
        subc_client_rs::UpdatesStatus::new(Some(serde_json::from_value(report).unwrap()), false);
    status.app_placement = install_failed.then_some(placement);
    let mut facts = Updates {
        checked_at: checked_at.filter(|_| !check_failed),
        computer: Section::Checking,
        own: Own::default(),
        catalog: Section::Known(Vec::new()),
    };
    software::take_status(&mut facts, &status);
    facts
}

/// Settings open on the Updates page, with `facts` as checked just now.
fn scene(s: &mut App, facts: fn(Option<i64>) -> Updates) {
    sample::setup(s, Page::Updates);
    let now = s.model.now;
    install(s, facts(Some(now)));
}

/// Gives the app `facts` as its source of updates, with a press only
/// written down in the list this returns, in the order made.
pub(crate) fn install(s: &mut App, facts: Updates) -> Rc<RefCell<Vec<Action>>> {
    let pressed = Rc::new(RefCell::new(Vec::new()));
    let record = pressed.clone();
    *s.data.updates = Some(UpdatesSource {
        opening: None,
        facts,
        installs: true,
        record: Some(Rc::new(
            move |_: &mut App, action: Action, _: &mut rune::Tx| {
                record.borrow_mut().push(action);
            },
        )),
    });
    pressed
}

/// Settings open on the Updates page as the app itself shows it, with
/// `facts` in place of a report. Its buttons do what they do in the app,
/// as far as a window drawn for a picture lets them.
pub(crate) fn as_reported(s: &mut App, facts: fn(Option<i64>) -> Updates) {
    sample::setup(s, Page::Updates);
    let now = s.model.now;
    *s.data.updates = Some(UpdatesSource {
        opening: None,
        facts: facts(Some(now)),
        record: None,
        installs: alfonso_core::panes::settings::updates::UPDATE_FROM_APP,
    });
}

/// Settings on the live Updates page as it is once the app can update this
/// computer: its presses act, and a scene still starts nothing.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn live(s: &mut App) {
    scene(s, ready);
    if let Some(source) = &mut *s.data.updates {
        source.record = None;
    }
}

fn pending(id: &str, name: &str, from: &str, to: &str, finish: Finish) -> Pending {
    Pending {
        id: id.into(),
        name: name.into(),
        from: Some(from.into()),
        to: to.into(),
        finish,
        changes: None,
        notes: Some(
            Notes::from_url(&format!(
                "https://github.com/cortexkit/example/releases/tag/{id}-example"
            ))
            .unwrap(),
        ),
    }
}

/// An update whose source has no release notes to show.
fn without_notes(update: Pending) -> Pending {
    Pending {
        notes: None,
        ..update
    }
}

fn skip(name: &str, reason: &str) -> Skipped {
    Skipped {
        name: name.into(),
        reason: reason.into(),
    }
}

/// What a check found: only updates to install.
fn only_pending(pending: Vec<Pending>) -> Computer {
    Computer {
        pending,
        ..Computer::default()
    }
}

/// The catalog package shown with an update.
pub(crate) fn persona() -> PackageUpdate {
    PackageUpdate {
        name: "CTO persona".into(),
        package: "@cortexkit/persona-cto".into(),
        from: "1.0.0".into(),
        to: "1.0.1".into(),
    }
}

/// Two updates to this computer's software, and one catalog package.
pub(crate) fn ready(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(only_pending(vec![
            pending(
                "alfonso-desktop",
                "Alfonso",
                "0.1.0",
                "0.1.1",
                Finish::RestartAlfonso,
            ),
            pending(
                "voice-media",
                "Voice & Media",
                "1.2.0",
                "1.2.1",
                Finish::ModuleRestarts,
            ),
        ])),
        catalog: Section::Known(vec![persona()]),
    }
}

/// A new version of Alfonso that couldn't be put in place and still
/// waits, so its row offers the restart again.
pub(crate) fn failed(checked_at: Option<i64>) -> Updates {
    let mut updates = restart(checked_at);
    updates.own.failed = Some(Failed {
        version: "0.1.1".into(),
        message: "The version you have wasn\u{2019}t changed.".into(),
    });
    updates
}

/// A version that waits for something other than Alfonso closing.
pub(crate) fn by_hand(checked_at: Option<i64>) -> Updates {
    let mut updates = restart(checked_at);
    updates.own.by_hand = true;
    updates
}

/// An update installed and waiting for Alfonso to restart.
pub(crate) fn restart(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        computer: Section::Known(Computer::default()),
        own: Own {
            restart: Some(alfonso_ready()),
            ..Own::default()
        },
        catalog: Section::Known(vec![persona()]),
    }
}

/// Alfonso installed and waiting for Alfonso to restart.
fn alfonso_ready() -> Ready {
    Ready {
        name: "Alfonso".into(),
        version: "0.1.1".into(),
    }
}

/// This computer up to date, with a catalog package to update.
pub(crate) fn catalog(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(Computer::default()),
        catalog: Section::Known(vec![persona()]),
    }
}

/// This computer up to date, and a catalog check that couldn't reach
/// every package but confirmed one update. A check that is incomplete is
/// never one both sections passed, so the page says nothing of when it
/// last checked.
pub(crate) fn catalog_incomplete(_: Option<i64>) -> Updates {
    Updates {
        checked_at: None,
        own: Own::default(),
        computer: Section::Known(Computer::default()),
        catalog: Section::Incomplete(vec![persona()]),
    }
}

/// This computer up to date, and a catalog check that couldn't reach
/// every package and confirmed no update.
pub(crate) fn catalog_incomplete_none(_: Option<i64>) -> Updates {
    Updates {
        checked_at: None,
        own: Own::default(),
        computer: Section::Known(Computer::default()),
        catalog: Section::Incomplete(Vec::new()),
    }
}

/// Nothing to update anywhere.
pub(crate) fn current(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(Computer::default()),
        catalog: Section::Known(Vec::new()),
    }
}

/// Neither section could be read, and no check is known to have worked.
pub(crate) fn unavailable(_: Option<i64>) -> Updates {
    Updates {
        checked_at: None,
        own: Own::default(),
        computer: Section::Unavailable,
        catalog: Section::Unavailable,
    }
}

/// The computer lost its power in the middle of an update.
pub(crate) fn cut_off(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::CutOff(
            "The last update was cut off before it was finished. Start it again to finish it."
                .into(),
        ),
        catalog: Section::Known(Vec::new()),
    }
}

/// Long names and versions in every place a name goes.
pub(crate) fn long(checked_at: Option<i64>) -> Updates {
    let name = "Agent Foundational Toolkit with an unusually long display name for its module";
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(only_pending(vec![
            pending(
                "aft",
                name,
                "10.120.3-beta.20261215.build.4471",
                "10.121.0-beta.20261222.build.4502",
                Finish::ModuleRestarts,
            ),
            pending(
                "alfonso-desktop",
                "Alfonso",
                "0.1.0",
                "0.1.1",
                Finish::RestartAlfonso,
            ),
        ])),
        catalog: Section::Known(vec![PackageUpdate {
            name: "Chief technology officer persona for very large engineering organisations"
                .into(),
            package:
                "@cortexkit/persona-chief-technology-officer-for-large-engineering-organisations"
                    .into(),
            from: "1.0.0".into(),
            to: "12.40.1".into(),
        }]),
    }
}

/// Two updates with no release notes, one of them to the background
/// service, and a program the update leaves out.
pub(crate) fn mixed(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(Computer {
            pending: vec![
                without_notes(pending(
                    "aft",
                    "Agent Foundational Toolkit",
                    "1.0.0",
                    "2.0.0",
                    Finish::ModuleRestarts,
                )),
                without_notes(pending(
                    "core",
                    "CortexKit",
                    "1.0.0",
                    "2.0.0",
                    Finish::ServiceRestarts,
                )),
            ],
            skipped: vec![model_catalog()],
            ..Computer::default()
        }),
        catalog: Section::Known(vec![persona()]),
    }
}

/// One update that leaves some of its own parts as they are, so its
/// program shows both among the updates and among what they leave out.
pub(crate) fn partial(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(Computer {
            pending: vec![without_notes(pending(
                "credential-vault",
                "Credential Vault",
                "1.0.0",
                "2.0.0",
                Finish::ModuleRestarts,
            ))],
            skipped: vec![
                skip("Automations", "The installed version is unknown."),
                skip(
                    "Credential Vault",
                    "Some parts will stay as they are because their versions are unknown.",
                ),
            ],
            ..Computer::default()
        }),
        catalog: Section::Known(vec![persona()]),
    }
}

/// Nothing to install on this computer, only programs the check left as
/// they are.
pub(crate) fn skipped(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(Computer {
            skipped: vec![
                skip("Automations", "No release is available for this computer."),
                model_catalog(),
            ],
            ..Computer::default()
        }),
        catalog: Section::Known(vec![persona()]),
    }
}

/// Everything is current, and CortexKit will finish one thing by itself.
pub(crate) fn still_to_do(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own::default(),
        computer: Section::Known(Computer {
            still_to_do: vec![StillToDo {
                code: Some("chrome_extension".into()),
                module_id: Some("cerebellum".into()),
                name: "Browser and Computer Use".into(),
                sentence: "The extension for your own Chrome isn’t up to date yet.".into(),
                fix: Some(Fix::Upgrade),
                part: None,
                message: None,
            }],
            ..Computer::default()
        }),
        catalog: Section::Known(Vec::new()),
    }
}

/// An update waiting for Alfonso to restart, and another to install.
pub(crate) fn together(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Own {
            restart: Some(alfonso_ready()),
            ..Own::default()
        },
        computer: Section::Known(Computer {
            pending: vec![pending(
                "voice-media",
                "Voice and Media",
                "1.2.0",
                "1.2.1",
                Finish::ModuleRestarts,
            )],
            ..Computer::default()
        }),
        catalog: Section::Known(vec![persona()]),
    }
}

/// A copy the check leaves alone because the setup didn't install it.
fn model_catalog() -> Skipped {
    skip(
        "Model Catalog",
        "CortexKit setup does not manage this copy.",
    )
}
