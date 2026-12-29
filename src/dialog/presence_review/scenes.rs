//! Full review pictures with example facts and no service or answer handler.

use super::{Card, Entry, Section, Standing, When, open};
use alfonso_core::{appearance::Theme, panes::approval_key as words};
use std::{rc::Rc, time::Duration};

use crate::{dialog::one_holder::By, state::App};

fn show(s: &mut App, when: When, status: Option<&str>, local: bool) {
    s.pick_theme(Theme::Light);
    let window = s.windows.first_id();
    let card = Card {
        title: "Update CortexKit".into(),
        asked_by: "CortexKit".into(),
        computer: if local {
            "Studio"
        } else {
            "Ada’s MacBook Pro"
        }
        .into(),
        opened_by: "CortexKit installer".into(),
        check_code: "D40-B2D".into(),
        shared: true,
        sections: vec![Section {
            heading: "Services".into(),
            entries: vec![Entry {
                label: "Update the CortexKit service".into(),
                detail: Some("Keep existing settings".into()),
            }],
        }],
    };
    let available = (status.is_none() && matches!(when, When::Left(_))).then_some(1);
    open(
        s,
        By::Itself(window),
        ("sample-review".into(), "update".into()),
        card,
        Standing {
            when,
            cancelled: false,
            refusal: None,
            status: status.map(Into::into),
            approve: available,
            decline: available,
            answering: None,
        },
        Rc::new(|_, _, _| {}),
    );
}

const LEFT: When = When::Left(Duration::from_secs(268));

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-key-review-open", |s| show(s, LEFT, None, true)),
    ("approval-key-review-disconnected", |s| {
        show(s, LEFT, Some(words::LOCAL_WATCH_CLOSED), true)
    }),
    ("approval-key-review-ended", |s| {
        show(s, When::Ended(words::SHARED_ENDED), None, false)
    }),
    ("approval-key-review-not-counted", |s| {
        show(
            s,
            When::NotCounted(words::AnswerFailure::InvalidProof),
            None,
            false,
        )
    }),
];
