//! The recovery key's strip and dialog, drawn from the vault's pinned
//! samples for pictures. Every scene's window only looks: nothing is sent.

use alfonso_core::sign_ins::recovery::{Ids, Intent, Known, Step, words};
use alfonso_core::wire::recovery::{Status, Words, decode_status};

use crate::dialog::recovery_key;
use crate::panes::sign_ins::scenes::{Preview, show};
use crate::state::{App, SCENE};

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

/// Words a picture shows in place of a real key's: sample words that
/// open no vault.
pub(super) const PICTURE_WORDS: &str = "harbor violin meadow copper lantern orbit thistle canvas ember quarry willow saddle glacier pepper nomad ribbon falcon marble juniper ledger summit velvet anchor cobalt";

fn status(sample: &str) -> Status {
    decode_status(Ok(sample.as_bytes())).expect("a pinned status sample")
}

fn none() -> Status {
    status(status_sample!("status.no-key.json"))
}

/// The kept sample the other computers agree on: this computer's key is
/// theirs.
fn kept() -> Status {
    status(status_sample!("status.kept-agreeing.json"))
}

/// No key here, and one that the other computers share: the vault's recorded
/// state on such a computer.
fn joining() -> Status {
    let samples: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/recovery-create-fleet-key-v1/samples.json"
    ))
    .expect("the recorded replies");
    let mut joining = status(&samples["status_after_it"]["reply"].to_string());
    // The recording's id is one letter 32 times.
    joining.fleet_recovery_key_id = Some("98eb754175c8f03265af4994858466a0".into());
    joining
}

/// The ids the prepare samples give a new key, and their deadline.
fn ids() -> Ids {
    Ids {
        request_id: "00000000000000000000000000000001".into(),
        recovery_key_id: "00000000000000000000000000000002".into(),
        expires_at_ms: 1_800_000_600_000,
    }
}

/// Sign-ins & keys with the strip for `strip`, and the dialog on `step`.
fn page(s: &mut App, strip: Status, step: Option<Step>) {
    show(s, Preview::Rest);
    s.panes.sign_ins.recovery.known = Known {
        status: Some(strip),
        failure: None,
    };
    if let Some(step) = step {
        let words = step.shows_words();
        recovery_key::open(s, SCENE, step);
        if words {
            s.windows.scene_mut().recovery_words = Words::from_text(PICTURE_WORDS);
        }
    }
}

fn unsure(restarting: bool) -> Step {
    Step::Unsure {
        intent: Intent::Replace,
        ids: ids(),
        sent_at_ms: 1_800_000_100_000,
        restarting,
        notice: None,
    }
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("recovery-page-none", |s| page(s, none(), None)),
    ("recovery-page-kept", |s| page(s, kept(), None)),
    ("recovery-page-unfinished", |s| {
        page(s, status(status_sample!("status.pending.json")), None)
    }),
    ("recovery-page-unreadable", |s| {
        page(s, status(status_sample!("status.unreadable.json")), None)
    }),
    ("recovery-page-fleet-conflict", |s| {
        page(
            s,
            status(status_sample!("status.fleet-conflict.json")),
            None,
        )
    }),
    ("recovery-page-fleet-differs", |s| {
        page(s, status(status_sample!("status.kept.json")), None)
    }),
    ("recovery-page-unknown", |s| {
        show(s, Preview::Rest);
        s.panes.sign_ins.recovery.known = Known {
            status: None,
            failure: Some(alfonso_core::wire::recovery::Failure::NotSent),
        };
    }),
    ("recovery-create", |s| {
        page(s, none(), Some(Step::intro(Intent::Create)))
    }),
    // A new key asked for all the same: the shared one is offered first.
    ("recovery-one-key", |s| {
        page(s, joining(), Some(Step::intro(Intent::Create)))
    }),
    ("recovery-checking", |s| {
        super::choice_scenes::choose(s, false, true, None);
    }),
    ("recovery-declined", |s| {
        super::choice_scenes::choose(s, false, false, Some(words::DECLINED));
    }),
    ("recovery-replace", |s| {
        page(s, kept(), Some(Step::intro(Intent::Replace)))
    }),
    ("recovery-replace-unreadable", |s| {
        page(
            s,
            status(status_sample!("status.unreadable.json")),
            Some(Step::intro(Intent::ReplaceUnreadable)),
        )
    }),
    ("recovery-words", |s| {
        page(
            s,
            none(),
            Some(Step::Words {
                intent: Intent::Create,
                ids: ids(),
                confirming: false,
                notice: None,
            }),
        )
    }),
    ("recovery-kept", |s| {
        page(s, kept(), Some(Step::Kept { replaced: false }))
    }),
    ("recovery-replaced", |s| {
        page(s, kept(), Some(Step::Kept { replaced: true }))
    }),
    ("recovery-unsure", |s| page(s, none(), Some(unsure(false)))),
    ("recovery-restarting", |s| {
        page(s, none(), Some(unsure(true)))
    }),
    ("recovery-discarded", |s| {
        page(s, none(), Some(Step::Discarded { notice: None }))
    }),
    ("recovery-finish", |s| {
        page(
            s,
            status(status_sample!("status.pending.json")),
            Some(Step::finish()),
        )
    }),
    ("recovery-finished", |s| {
        page(
            s,
            kept(),
            Some(Step::Finished {
                next: Intent::Replace,
            }),
        )
    }),
];
