//! Pictures of what a computer's row goes on to once it is paired, step by
//! step, with no input and no calls. Registered in `scene_table.rs`.

use alfonso_core::panes::computers::desktop::{PairState, Unpaired};
use alfonso_core::panes::computers::onward::{self as rules, End};
use alfonso_core::panes::computers::together::refused_words;
use alfonso_core::wire::remote_pairing_batch::{Failure, Refusal};

use super::super::approvals_scenes::{off_view, on_view};
use super::super::desktop::scenes::{self as account, Step as Account};
use super::super::pairing::scenes::paired_box;
use crate::state::App;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    /// The app isn't in the account yet.
    Join,
    ComputersPaired,
    /// The app went along with the pairing and is being added.
    Together,
    /// The app couldn't go along, so its own button is back.
    Refused,
    Comparing,
    /// The account had removed the computer before it joined it again.
    JoinedAgain,
    NotAllowed,
    Failed,
    AppPaired,
    Reading,
    Ready,
    LongNames,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-onward-join", |s| show(s, Scene::Join)),
    ("computers-onward-paired", |s| {
        show(s, Scene::ComputersPaired)
    }),
    ("computers-onward-together", |s| show(s, Scene::Together)),
    ("computers-onward-refused", |s| show(s, Scene::Refused)),
    ("computers-onward-app-codes", |s| show(s, Scene::Comparing)),
    ("computers-onward-joined-again", |s| {
        show(s, Scene::JoinedAgain)
    }),
    ("computers-onward-not-allowed", |s| {
        show(s, Scene::NotAllowed)
    }),
    ("computers-onward-app-failed", |s| show(s, Scene::Failed)),
    ("computers-onward-app-paired", |s| show(s, Scene::AppPaired)),
    ("computers-onward-reading", |s| show(s, Scene::Reading)),
    ("computers-onward-ready", |s| show(s, Scene::Ready)),
    ("computers-onward-long", |s| show(s, Scene::LongNames)),
    ("computers-list-empty", |s| {
        super::super::storyboard(s, super::super::Storyboard::Rest);
        if let Some(Ok(list)) = &mut s.data.computers.read {
            list.devices.clear();
        }
        s.panes.computers.storyboard = None;
        account::joined(s);
    }),
];

fn show(s: &mut App, scene: Scene) {
    let id = paired_box(s, scene == Scene::LongNames);
    // The account stands in for itself here, so its card shows what the
    // person would see beside the row.
    s.panes.computers.storyboard = None;
    let step = match scene {
        Scene::Join => Account::NotJoined,
        Scene::Comparing | Scene::JoinedAgain => Account::Compare,
        Scene::AppPaired | Scene::Reading | Scene::Ready => Account::Paired,
        _ => Account::Joined,
    };
    account::with(s, step, id);
    let went_on = |s: &mut App| s.panes.computers.onward.went_on(id);
    match scene {
        Scene::NotAllowed | Scene::LongNames => fail(
            s,
            id,
            PairState::Refused {
                words: "",
                check: false,
            },
            true,
        ),
        Scene::Together => s.panes.computers.together.scene_adding(id),
        Scene::Refused => {
            let busy = Failure::Refused(Refusal::Busy);
            let words = refused_words("Build box", super::local_name(s), &busy);
            s.panes.computers.onward.refuse(id, words);
        }
        Scene::Failed => fail(s, id, PairState::NotGranted(Unpaired::Unreachable), false),
        Scene::AppPaired => {
            went_on(s);
            s.data.approval_keys.scene(id, off_view());
        }
        Scene::Reading => went_on(s),
        Scene::Ready => {
            went_on(s);
            s.data.approval_keys.scene(id, on_view(false));
        }
        Scene::JoinedAgain => {
            let account = &mut s.panes.computers.account;
            account.joined_again_scene(id.to_owned());
        }
        Scene::Join | Scene::ComputersPaired | Scene::Comparing => {}
    }
}

fn fail(s: &mut App, id: &str, state: PairState<'_>, not_allowed: bool) {
    if let Some(End::Failed(failed)) = rules::end("Build box", state, not_allowed) {
        s.panes.computers.onward.fail(id, failed);
    }
}
