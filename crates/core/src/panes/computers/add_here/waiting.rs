//! The card a saved request leaves when there is no program to show its code.

use crate::account_login::{JoinRequest, JoinState};
use crate::clock::Zone;
use crate::times::{days_from, local};

use super::{Act, Part, Place, Shown, Tone, button, line};

#[derive(Clone, Copy, Default)]
pub struct WaitingWords {
    pub now_ms: i64,
    pub zone: Zone,
    pub busy: bool,
    pub cancelled: bool,
    /// The app itself is in no account, so its own list of device approvals
    /// can't show the request.
    pub app_out: bool,
}

impl WaitingWords {
    /// Where the person approves this computer, without the full stop.
    pub(super) fn approve(self) -> &'static str {
        if self.app_out {
            "Approve this computer on your phone or on another computer of yours"
        } else {
            "Approve this computer on your phone, or below under Device approvals"
        }
    }

    pub(super) fn called_off(self) -> Option<Part> {
        self.cancelled
            .then(|| line("The last request was called off.", Tone::Quiet))
    }
}

pub(super) fn email() -> Part {
    line(
        "One of your devices has to allow this computer. If nobody answers, it gets in after 48 hours, or 7 days.",
        Tone::Quiet,
    )
}

pub(super) fn card(request: &JoinRequest, facts: WaitingWords) -> Shown {
    let reason = reason(Place::Joining(request));
    let (title, parts) = match request.state {
        JoinState::Waiting => (
            "Waiting for approval",
            std::iter::once(line(
                if facts.busy {
                    "This computer is being added right now.".to_owned()
                } else {
                    format!("{}.", facts.approve())
                },
                Tone::Main,
            ))
            .chain(deadline(Place::Joining(request), facts))
            .chain(reason)
            .chain([Part::Buttons(vec![super::Button {
                enabled: !facts.busy,
                ..button("here-show-code", "Show the code", true, Act::Add)
            }])])
            .collect(),
        ),
        JoinState::Approved => (
            "Approved",
            std::iter::once(line(
                if reason.is_some() {
                    "This computer is being added."
                } else {
                    "This computer is being added. That can take some minutes."
                },
                Tone::Main,
            ))
            .chain(reason)
            .collect(),
        ),
        JoinState::Unknown => (
            "This computer asked to join your account",
            vec![line(
                "How the request stands couldn’t be checked. Alfonso asks again by itself.",
                Tone::Main,
            )],
        ),
        JoinState::Cancelled => unreachable!("a cancelled request goes back to the Add card"),
    };
    Shown::Card {
        title: title.into(),
        parts,
    }
}

pub(super) fn reason(place: Place<'_>) -> Option<Part> {
    let Place::Joining(request) = place else {
        return None;
    };
    let reason = request.reason.as_ref()?;
    let words = match reason.code.as_str() {
        "account_key_unproven" => {
            "This computer couldn’t check that the answer really came from CortexKit. \
             If you’re in a company network, try again from another one."
        }
        _ => &reason.message,
    };
    Some(line(words, Tone::Soft))
}

pub(super) fn deadline(place: Place<'_>, facts: WaitingWords) -> Option<Part> {
    let Place::Joining(request) = place else {
        return None;
    };
    let ms = request.by_itself_at_ms?;
    let at = local(ms, facts.zone)?;
    let now = local(facts.now_ms, facts.zone)?;
    let when = if ms <= facts.now_ms {
        "any minute now".into()
    } else {
        let clock = at.format("%H:%M");
        match days_from(now.date_naive(), at.date_naive()) {
            0 => format!("today at {clock}"),
            1 => format!("tomorrow at {clock}"),
            _ => format!("on {} at {clock}", at.format("%-d %B")),
        }
    };
    Some(line(
        format!("Without an answer, it’s added by itself {when}."),
        Tone::Quiet,
    ))
}

pub(super) fn before_cancel(place: Place<'_>, facts: WaitingWords) -> Part {
    let at = match place {
        Place::Joining(request) => request.by_itself_at_ms,
        _ => None,
    };
    line(
        super::super::desktop::waiting_words("this computer", at, facts.now_ms, facts.zone),
        Tone::Quiet,
    )
}
