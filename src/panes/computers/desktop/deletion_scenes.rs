//! Named pictures of deleting the account. Each holds only display facts:
//! the step, the sign-in's own state, and how far a hold has got. Nothing is
//! connected, so nothing can be sent.

use alfonso_core::panes::computers::deletion::{End, Notice, Pending, Retry, Step};
use alfonso_core::panes::computers::desktop::{Joining, Way};
use chrono::TimeZone as _;

use super::deletion::Preview;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("delete-row", |s| show(s, Scene::Row)),
    ("delete-page", |s| show(s, Scene::Page)),
    ("delete-confirm", |s| show(s, Scene::Confirm)),
    ("delete-code", |s| show(s, Scene::Code)),
    ("delete-email", |s| show(s, Scene::Email)),
    ("delete-sign-in-failed", |s| show(s, Scene::SignInFailed)),
    ("delete-address-has-account", |s| {
        s.pick_theme(alfonso_core::appearance::Theme::Light);
        show(s, Scene::AddressHasAccount);
    }),
    ("delete-expired", |s| show(s, Scene::Expired)),
    ("delete-hold", |s| show(s, Scene::Hold)),
    ("delete-holding", |s| show(s, Scene::Holding)),
    ("delete-ready", |s| show(s, Scene::Ready)),
    ("delete-sending", |s| show(s, Scene::Sending)),
    ("delete-undecided", |s| show(s, Scene::Undecided)),
    ("delete-no-answer", |s| show(s, Scene::NoAnswer)),
    ("delete-apple", |s| show(s, Scene::Apple)),
    ("delete-apple-sign-in", |s| show(s, Scene::AppleSignIn)),
    ("delete-waiting", |s| show(s, Scene::Waiting)),
    ("delete-held", |s| show(s, Scene::Held)),
    ("delete-cancelling", |s| show(s, Scene::Cancelling)),
    ("delete-cancel-failed", |s| show(s, Scene::CancelFailed)),
    ("delete-apple-failed", |s| show(s, Scene::AppleFailed)),
    ("delete-admin", |s| show(s, Scene::Admin)),
    ("delete-not-available", |s| show(s, Scene::NotAvailable)),
    ("delete-too-many", |s| show(s, Scene::TooMany)),
    ("delete-cancelled", |s| show(s, Scene::Cancelled)),
    ("delete-deleted", |s| show(s, Scene::Deleted)),
];

#[derive(Clone, Copy)]
enum Scene {
    Row,
    Page,
    Confirm,
    Code,
    Email,
    SignInFailed,
    AddressHasAccount,
    Expired,
    Hold,
    Holding,
    Ready,
    Sending,
    Undecided,
    NoAnswer,
    Apple,
    AppleSignIn,
    Waiting,
    Held,
    Cancelling,
    CancelFailed,
    AppleFailed,
    Admin,
    NotAvailable,
    TooMany,
    Cancelled,
    Deleted,
}

/// The waiting deletion the pictures show: asked on Monday 7 December at
/// 20:40, and able to start 48 hours later.
fn pending(held: bool) -> Pending {
    let at = |day| {
        chrono::Utc
            .with_ymd_and_hms(2026, 12, day, 20, 40, 0)
            .unwrap()
            .timestamp_millis()
    };
    Pending {
        starts_ms: at(9),
        asked_ms: at(7),
        held,
        method: "email".into(),
    }
}

fn show(s: &mut App, scene: Scene) {
    crate::live_computers_scene(s);
    super::scenes::joined(s);
    // The window's clock a minute after the deletion was asked for, as in
    // the reference pictures.
    s.model.now = pending(false).asked_ms + 60_000;
    let waiting = |held, cancelling, notice| Step::Waiting {
        pending: pending(held),
        cancelling,
        notice,
    };
    let (step, sign_in) = match scene {
        Scene::Row => (Step::Offered { cancelled: false }, None),
        Scene::Page => (Step::Page, None),
        Scene::Confirm => (Step::SignIn { expired: false }, None),
        Scene::Code => (
            Step::SignIn { expired: false },
            Some(Joining::Browser {
                way: Way::GitHub,
                code: "WDJB-MJHT".into(),
                opened: false,
                notice: None,
                silent: false,
            }),
        ),
        Scene::Email => (
            Step::SignIn { expired: false },
            Some(Joining::TypeCode {
                way: Way::Email,
                page: false,
            }),
        ),
        Scene::SignInFailed => (
            Step::SignIn { expired: false },
            Some(Joining::Failed(
                "The sign-in provider had a problem. Try again, or choose another way.".into(),
            )),
        ),
        Scene::AddressHasAccount => (
            Step::SignIn { expired: false },
            Some(Joining::HasAccount {
                ways: vec![Way::GitHub, Way::Passkey],
                tried: Way::Email,
            }),
        ),
        Scene::Expired => (Step::SignIn { expired: true }, None),
        Scene::Hold | Scene::Holding | Scene::Ready => (Step::Hold { retry: None }, None),
        Scene::Sending => (Step::Sending, None),
        Scene::Undecided => (
            Step::Hold {
                retry: Some(Retry::Undecided),
            },
            None,
        ),
        Scene::NoAnswer => (
            Step::Hold {
                retry: Some(Retry::NoAnswer),
            },
            None,
        ),
        Scene::Apple => (
            Step::Apple {
                pending: pending(false),
                signing_in: false,
            },
            None,
        ),
        Scene::AppleSignIn => (
            Step::Apple {
                pending: pending(false),
                signing_in: true,
            },
            Some(Joining::TypeCode {
                way: Way::Apple,
                page: true,
            }),
        ),
        Scene::Waiting => (waiting(false, false, None), None),
        Scene::Held => (waiting(true, false, None), None),
        Scene::Cancelling => (waiting(false, true, None), None),
        Scene::CancelFailed => (waiting(false, false, Some(Notice::CancelFailed)), None),
        Scene::AppleFailed => (waiting(false, false, Some(Notice::AppleFailed)), None),
        Scene::Admin => (Step::Ended(End::OrgAdmin), None),
        Scene::NotAvailable => (Step::Ended(End::NotAvailable), None),
        Scene::TooMany => (Step::Ended(End::TooMany), None),
        Scene::Cancelled => (Step::Offered { cancelled: true }, None),
        Scene::Deleted => (Step::Deleted, None),
    };
    let Some(preview) = &mut s.panes.computers.desktop.preview else {
        return;
    };
    if matches!(scene, Scene::Deleted) {
        // The account's saved details are gone by then: the app isn't joined.
        preview.joining = Joining::NotJoined { ended: None };
    }
    preview.deletion = Some(Preview {
        step,
        sign_in,
        progress: matches!(scene, Scene::Holding).then_some(0.55),
        ready: matches!(scene, Scene::Ready),
    });
}
