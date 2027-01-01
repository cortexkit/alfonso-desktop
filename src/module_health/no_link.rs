//! The page for a window that has no connection to CortexKit: while it
//! connects, while the background service of an installed CortexKit isn't
//! running, starts or didn't start, while an update restarts it, and while it
//! can't be reached. When the page comes and what it says first are rules
//! without a window ([`alfonso_core::wire::reconnect::outage`]).

use alfonso_core::panes::doctor::CalledFrom;
use alfonso_core::stack::{self, Case};
use alfonso_core::wire::recognition::CHECK_COMPUTER;
use alfonso_core::wire::reconnect::outage::{self, Lost, Outage, Stage};
use alfonso_core::wire::reconnect::{BROKE, Notice, Unlinked};
use rune::{El, Tx};

use super::welcome::tile;
use super::whole::{self, Sheet};
use super::{CANCEL_START, DOCTOR_BUTTON, START_BUTTON};
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::app_icon;

pub(crate) const NO_LINK: &str = "no-link";
pub(crate) const TRY_NOW: &str = "connect-now";

/// How long there has been no connection, and what the window makes of it.
#[derive(Default)]
pub(crate) struct Absence {
    pub(super) watch: Outage,
    pub(super) stage: Stage,
    /// A page took the window at the last poll.
    pub(super) hid: bool,
    /// The keyboard was on the page's first button at the last poll.
    pub(super) on_first: bool,
    /// Which recovery page was on screen when the person pressed Start.
    pub(super) starting_from: Option<Case>,
}

impl Absence {
    /// For a picture: the window without a connection as it stands once
    /// nothing is waited for any more.
    pub(crate) fn fixed(stage: Stage) -> Self {
        Self {
            watch: Outage::fixed(stage),
            stage,
            ..Self::default()
        }
    }

    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn start_scene(&mut self) {
        self.starting_from = Some(Case::NotRunning);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoLink<'a> {
    /// The first try is only just out: an empty page.
    Quiet,
    Connecting,
    /// An update restarts CortexKit.
    Restarting,
    /// What the installed `ck` says of the service, or a press on Start.
    Service(Case),
    /// CortexKit can't be reached, and why.
    Unreachable(&'a str),
}

pub(super) fn lost(s: &App) -> Option<Lost<'_>> {
    // The program that sets CortexKit up never connects, and has pages of its
    // own.
    if s.run().is_setup() {
        return None;
    }
    outage::lost(
        s.model.source,
        s.live.is_some() || *s.connection_scene,
        &s.data.link,
        s.data.health.link_dropped(),
    )
}

pub(super) fn stands(s: &App) -> Option<NoLink<'_>> {
    let lost = lost(s)?;
    let service = match lost {
        Lost::Starting => None,
        Lost::Failed(_) | Lost::Broke => {
            let case = stack::case(s.data.stack.here, s.data.stack.start);
            (!matches!(case, Case::Usual | Case::NotSetUp)).then_some(NoLink::Service(case))
        }
    };
    let stage = s.outage.stage;
    if stage == Stage::Kept {
        // A service that is known to be stopped doesn't come back by itself in
        // the next moment.
        return service.filter(|_| !s.data.update_outside.restarting);
    }
    if s.data.update_outside.restarting {
        return Some(NoLink::Restarting);
    }
    Some(service.unwrap_or(match (stage, lost) {
        (Stage::Quiet, _) => NoLink::Quiet,
        (_, Lost::Failed(reason)) => NoLink::Unreachable(reason),
        (Stage::Overdue, Lost::Broke) => NoLink::Unreachable(BROKE),
        (_, Lost::Starting | Lost::Broke) => NoLink::Connecting,
    }))
}

/// Whether CortexKit is gone and nobody expects it back in a moment, so that
/// an update may be what stopped it.
pub(crate) fn stays_away(s: &App) -> bool {
    match lost(s) {
        Some(Lost::Failed(_)) => true,
        Some(Lost::Broke) => Shown::peek(&s.outage).stage != Stage::Kept,
        Some(Lost::Starting) | None => false,
    }
}

impl NoLink<'_> {
    /// Whether the page's buttons include the one that opens the doctor.
    pub(super) fn offers_doctor(self) -> bool {
        match self {
            Self::Quiet | Self::Connecting | Self::Restarting => false,
            Self::Service(case) => case != Case::Starting,
            Self::Unreachable(_) => true,
        }
    }
}

pub(super) fn draw(s: &InWindow, page: NoLink<'_>) -> El {
    let element = whole::draw(s, NO_LINK, sheet(s, page), Vec::new(), true);
    if page == NoLink::Service(Case::Starting) {
        element.on_key(|s, event, tx| {
            if event.key != rune::Key::Escape || event.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() && matches!(stands(s), Some(NoLink::Service(Case::Starting))) {
                super::cancel_start(s, tx);
            }
            true
        })
    } else {
        element
    }
}

/// What the page says, or none before it says anything.
fn sheet(s: &App, page: NoLink<'_>) -> Option<Sheet> {
    let p = &s.palette;
    let said = |mark, notice: &Notice<'_>| Sheet::new(mark, notice.title, notice.reason);
    Some(match page {
        NoLink::Quiet => return None,
        NoLink::Connecting => said(app_icon::page(), &Unlinked::Connecting.notice(true)),
        NoLink::Restarting => said(tile(p, &icons::REFRESH_CCW), &Notice::restarting()),
        NoLink::Unreachable(reason) => {
            let notice = Unlinked::Unavailable(reason).notice(*s.data.trying_link);
            let mut sheet = said(tile(p, &icons::TRIANGLE_ALERT), &notice);
            if let Some(retry) = notice.retry {
                sheet.note = Some(retry.after.to_owned());
                sheet.first = Some(TRY_NOW);
                sheet.buttons.push(if retry.disabled {
                    whole::busy(p, retry.label, TRY_NOW)
                } else {
                    whole::main(p, retry.label, TRY_NOW, |s, tx| {
                        super::connect_now(s, tx.window_key());
                    })
                });
            }
            sheet.buttons.extend(
                (notice.doctor).map(|words| whole::plain(p, words, DOCTOR_BUTTON, open_doctor)),
            );
            sheet
        }
        NoLink::Service(Case::Starting) if let Some(from) = s.outage.starting_from => {
            starting(p, from)
        }
        NoLink::Service(case) => {
            let mut shown = service(p, case);
            if matches!(case, Case::DidntStart | Case::Refused) && s.outage.starting_from.is_some()
            {
                shown.first = Some(START_BUTTON);
            }
            shown
        }
    })
}

fn starting(p: &Palette, from: Case) -> Sheet {
    use crate::ui::action::dim_waiting;
    use crate::ui::scale::{CONTROL_REGULAR, S4, S8};
    use rune::{col, row, text};

    let mut held = service(p, from);
    for (index, button) in held.buttons.iter_mut().enumerate() {
        let doctor = if matches!(from, Case::DidntStart | Case::Refused) {
            0
        } else {
            1
        };
        let face = dim_waiting(std::mem::replace(button, rune::el()));
        *button = if index == doctor {
            face.focusable(false)
        } else {
            face
        };
    }
    held.below_buttons = Some(
        col()
            .absolute(0., CONTROL_REGULAR + S8)
            .w_full()
            .items_center()
            .gap(S4)
            .child(row().child(whole::plain(
                p,
                stack::CANCEL,
                CANCEL_START,
                super::cancel_start,
            )))
            .child(
                text(stack::STARTING_TITLE)
                    .font(crate::ui::scale::TEXT)
                    .color(p.ink_3)
                    .nowrap(),
            ),
    );
    held
}

/// The page for what is known of the service.
fn service(p: &Palette, case: Case) -> Sheet {
    let (glyph, title, line) = match case {
        Case::NotRunning | Case::Usual | Case::NotSetUp => {
            (&icons::PLAY, stack::NOT_RUNNING, stack::NOT_RUNNING_REASON)
        }
        Case::StoppedByPerson => (&icons::PLAY, stack::STOPPED, stack::STOPPED_REASON),
        Case::Starting => (
            &icons::LOADER_CIRCLE,
            stack::STARTING_TITLE,
            stack::STARTING_REASON,
        ),
        Case::DidntStart => (
            &icons::CIRCLE_ALERT,
            stack::DIDNT_START,
            stack::DIDNT_START_REASON,
        ),
        Case::Refused => (
            &icons::CIRCLE_ALERT,
            stack::DIDNT_START,
            stack::REFUSED_REASON,
        ),
    };
    let (first, buttons) = match case {
        Case::Starting => (
            CANCEL_START,
            vec![
                whole::waiting(p, stack::STARTING),
                whole::plain(p, stack::CANCEL, CANCEL_START, super::cancel_start),
            ],
        ),
        Case::DidntStart | Case::Refused => (
            DOCTOR_BUTTON,
            vec![
                whole::main(p, stack::OPEN_DOCTOR, DOCTOR_BUTTON, open_doctor),
                whole::plain(p, stack::TRY_AGAIN, START_BUTTON, super::start),
            ],
        ),
        Case::NotRunning | Case::StoppedByPerson | Case::Usual | Case::NotSetUp => (
            START_BUTTON,
            vec![
                whole::main(p, stack::START, START_BUTTON, super::start),
                whole::plain(p, CHECK_COMPUTER, DOCTOR_BUTTON, open_doctor),
            ],
        ),
    };
    Sheet {
        buttons,
        first: Some(first),
        ..Sheet::new(tile(p, glyph), title, line)
    }
}

fn open_doctor(s: &mut App, tx: &mut Tx) {
    if super::offers_doctor(s) {
        s.press_doctor(
            CalledFrom::CantReach,
            None,
            Some(crate::dialog::doctor::ReturnTo::Notice),
            tx,
        );
    }
}
