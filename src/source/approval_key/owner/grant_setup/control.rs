//! The setup controls a permission review's footer draws: Set up, Set up
//! again, Check again, Confirm and Cancel. Each press is captured against
//! the exact review, setup binding and painted control, and then goes
//! through the same registration rules as the Computers row.

use alfonso_core::approval_registration::first_allow::FirstAllow;
use alfonso_core::approval_registration::{GrantSetupAction, LiveRoutes};
use alfonso_core::gate::{Operation, Press};
use alfonso_core::grant_approval::{Reviewed, SetupOffer};
use alfonso_core::panes::approval_key::RowAction;
use alfonso_core::panes::computers::LOCAL_ROW;
use rune::Tx;

use super::super::{RowPress, Seat, drawn, presses};
use super::{App, Attempt, Chain, Routes, Shown, Surface, WindowId, WritePlace, valid};
use crate::source::approval_key::grant::{self, Evidence, Setup, setup};
use crate::source::screen_reader::{self, Target};

#[derive(Clone, PartialEq)]
pub(crate) struct GrantControl {
    binding: u64,
    /// The revision under which the review's footer painted this control.
    /// A control drawn again, even under the same binding, has another, so
    /// a press checked before a resize, a cover or a repaint never acts on
    /// what is shown afterwards.
    paint: u64,
    button: RowPress,
    /// The Allow this control draws in place of Set up approvals: its press
    /// sets approvals up here and then answers the review.
    allow: Option<FirstAllow<Reviewed>>,
}

/// The control showing `action` (none for Cancel) under the setup binding
/// `binding` in the permission review on top of `window`, as its footer
/// painted it. None unless the driver still offers that exact setup there
/// and a frame painted the control as the footer draws it now.
pub(crate) fn capture_grant(
    s: &App,
    window: WindowId,
    binding: u64,
    action: Option<RowAction>,
) -> Option<GrantControl> {
    let paint = crate::panes::ask_dialog::setup_paint(s, window, binding, action)?;
    let (serial, id, place, setup) = setup::pressed(s, window, binding)?;
    let allowed = match setup {
        Setup::Offer(offer) => {
            Some(match offer.0.action() {
                GrantSetupAction::Local | GrantSetupAction::Paired => RowAction::SetUp,
                GrantSetupAction::Again => RowAction::SetUpAgain,
            }) == action
        }
        Setup::CheckAgain(_) => action == Some(RowAction::CheckAgain),
        Setup::Typed(_) => action.is_none() || action == Some(RowAction::Confirm),
        _ => false,
    };
    if !allowed {
        return None;
    }
    let surface = Surface::Grant {
        serial,
        id: id.into(),
    };
    let row = match place {
        WritePlace::Here => LOCAL_ROW,
        WritePlace::Paired { fingerprint, .. } => fingerprint,
        WritePlace::Waiting(_) => return None,
    };
    let allow = match setup {
        Setup::Offer(offer) if first_allow(s, &offer.0) => Some(FirstAllow::new(
            s.data.approval_keys.registration.prepare_local_setup()?,
            offer.0.reviewed(),
        )?),
        _ => None,
    };
    Some(GrantControl {
        binding,
        paint,
        allow,
        button: RowPress {
            window,
            drawn: drawn(&s.data.approval_keys, window, row, &surface, action),
            surface,
            row: row.into(),
            action,
        },
    })
}

/// Whether the review draws `offer`, a set-up of this computer itself, as
/// its own Allow ([`crate::source::approval_key::first_allow`]).
fn first_allow(s: &App, offer: &SetupOffer) -> bool {
    offer.action() == GrantSetupAction::Local && s.data.approval_keys.first_allow_offered()
}

impl GrantControl {
    pub(crate) fn control(&self) -> &'static str {
        match self.button.action {
            Some(RowAction::SetUp | RowAction::SetUpAgain) => "review-setup-begin",
            Some(RowAction::Confirm) => "review-setup-confirm",
            Some(RowAction::CheckAgain) => "review-setup-status",
            _ => "review-setup-cancel",
        }
    }

    /// The person pressed this control in the window `tx` runs in. Set up
    /// and Confirm go through this computer's check first; Check again and
    /// Cancel write nothing and act at once.
    pub(crate) fn press(&self, s: &mut App, tx: &mut Tx) {
        if tx.key_repeat() {
            return;
        }
        let Some(window) = s.windows.id(tx.window_key()) else {
            return;
        };
        if self.checked(s, window).is_none() {
            return;
        }
        let press = s.press_kind(self.control(), tx);
        match self.button.action {
            Some(RowAction::SetUp | RowAction::SetUpAgain | RowAction::Confirm) => {
                screen_reader::perform_grant_setup(s, tx, press, self.clone());
            }
            None | Some(RowAction::CheckAgain) => self.dispatch(s, window, press),
            _ => {}
        }
    }

    pub(crate) fn check_target(&self, s: &App, window: WindowId) -> Option<(String, Target)> {
        self.operation(s, window)?;
        let Surface::Grant { id, .. } = &self.button.surface else {
            return None;
        };
        let evidence = Evidence::capture(&s.data, id, None)?;
        let summary = match self.button.action {
            // This Allow answers the review, so the check says so.
            Some(RowAction::SetUp) if self.allow.is_some() => grant::allow_summary(s, id)?,
            Some(RowAction::SetUp) => "Set up permission approvals".to_owned(),
            Some(RowAction::SetUpAgain) => "Set up permission approvals again".to_owned(),
            Some(RowAction::Confirm) => "Confirm permission approval setup".to_owned(),
            _ => return None,
        };
        let captured = self.clone();
        let drawn = self.button.clone();
        Some((
            summary,
            Target::new(
                move |s, which| captured.operation(s, which),
                move |data, _| evidence.holds(data) && drawn.still_drawn(&data.approval_keys),
            ),
        ))
    }

    pub(crate) fn admit(&self, s: &mut App, window: WindowId, operation: &Operation, press: Press) {
        // A system check can outlast the registration challenge. Do not
        // authorize a press after the operation it confirmed has expired.
        if self.button.action == Some(RowAction::Confirm) {
            let now = crate::gate::now(s);
            s.data.approval_keys.expire_setup_challenges(now);
        }
        if self.operation(s, window).as_ref() == Some(operation) {
            self.dispatch(s, window, press);
        }
    }

    fn operation(&self, s: &App, window: WindowId) -> Option<Operation> {
        self.checked(s, window)?;
        match &self.allow {
            Some(allow) => first_allow_now(s, window, self.binding)
                .filter(|now| now == allow)
                .map(|now| now.operation()),
            None => self.button.setup_operation(),
        }
    }

    fn checked<'a>(&self, s: &'a App, window: WindowId) -> Option<(Seat, &'a Setup)> {
        let seat = self.button.checked_seat(s, window, self.control())?;
        // Still painted exactly as it was pressed: a Confirm the footer can
        // no longer show whole with its confirmation is left out, and one
        // drawn again has a new revision.
        if crate::panes::ask_dialog::setup_paint(s, window, self.binding, self.button.action)
            != Some(self.paint)
        {
            return None;
        }
        let (_, _, _, setup) = setup::pressed(s, window, self.binding)?;
        if let Setup::Typed(typed) = setup {
            let data = &s.data;
            let live = Shown::peek(&s.live).as_ref()?;
            let device = data.approval_keys.current_device();
            let routes = Routes::for_data(&live.consumer, data, device.as_ref());
            let (_, owned) = data.approval_keys.grant_step(&typed.attempt)?;
            if !valid(data, &routes, owned, s.app_clock_ms()) {
                return None;
            }
        }
        Some((seat, setup))
    }

    fn dispatch(&self, s: &mut App, window: WindowId, press: Press) {
        let Some((seat, setup)) = self.checked(s, window) else {
            return;
        };
        match setup {
            Setup::Offer(offer) => {
                let offer = offer.0.clone();
                let chain = match offer.action() {
                    GrantSetupAction::Local => Chain::Here,
                    GrantSetupAction::Paired => Chain::SetUp(self.button.row.clone()),
                    GrantSetupAction::Again => Chain::SetUpAgain(self.button.row.clone()),
                };
                let zone = s.zone();
                let keys = &s.data.approval_keys;
                let prior = keys.owners.0.get(&chain).map(|owned| owned.ticket.clone());
                let pairing = keys
                    .registration
                    .pairing_identity(offer.computer())
                    .map(|pairing| pairing.stamp().clone());
                let losses = keys
                    .computers
                    .get(offer.computer())
                    .map_or(0, |held| held.losses);
                let Some(place) =
                    crate::source::approval_key::grant::setup::pressed(s, window, self.binding)
                        .map(|(_, _, place, _)| place.clone())
                else {
                    return;
                };
                match &self.allow {
                    Some(allow) => {
                        let Surface::Grant { serial, .. } = &seat.surface else {
                            return;
                        };
                        crate::source::approval_key::first_allow::begin(
                            s,
                            seat.clone(),
                            *serial,
                            allow.clone(),
                            press,
                            crate::source::approval_key::first_allow::Answer::Grant,
                        );
                    }
                    None => self.button.dispatch(s, seat.clone(), press),
                }
                let keys = &mut s.data.approval_keys;
                if let Some(owned) = keys
                    .owners
                    .0
                    .get_mut(&chain)
                    .filter(|owned| owned.seat == seat && Some(&owned.ticket) != prior.as_ref())
                {
                    owned.grant = Some(Attempt {
                        offer,
                        pairing,
                        zone,
                        read_allowed: true,
                        place,
                        losses,
                        settle_read: false,
                        first_allow: self.allow.is_some(),
                    });
                    s.wake_for_poll();
                }
            }
            Setup::Typed(_) => {
                self.button.dispatch(s, seat, press);
                s.wake_for_poll();
            }
            Setup::CheckAgain(_) => check_again(s, &seat, &self.button.row, self.binding, press),
            _ => {}
        }
    }
}

/// The Allow the review drawn under `binding` in `window` would press now.
fn first_allow_now(s: &App, window: WindowId, binding: u64) -> Option<FirstAllow<Reviewed>> {
    let (_, _, _, Setup::Offer(offer)) = setup::pressed(s, window, binding)? else {
        return None;
    };
    first_allow(s, &offer.0).then_some(())?;
    FirstAllow::new(
        s.data.approval_keys.registration.prepare_local_setup()?,
        offer.0.reviewed(),
    )
}

fn check_again(s: &mut App, seat: &Seat, row: &str, binding: u64, press: Press) {
    if !presses::read_only_press(s, seat, row, press) {
        return;
    }
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let data = &s.data;
    let keys = &data.approval_keys;
    let device = keys.current_device();
    let routes = Routes::for_data(&live.consumer, data, device.as_ref());
    let (route, pairing) = if row == LOCAL_ROW {
        (routes.here(), None)
    } else {
        let Some(identity) = keys.registration.pairing_identity(row) else {
            return;
        };
        let losses = keys.computers.get(row).map_or(0, |held| held.losses);
        (routes.paired(row), Some((identity.stamp().clone(), losses)))
    };
    if let Some(route) = route {
        let pairing = pairing.as_ref().map(|(stamp, losses)| (stamp, *losses));
        if live.read_review_status(&mut s.data, &route, pairing, true) {
            s.data.approval_keys.retry_unavailable_key();
            setup::retire_control(s, seat.window, binding);
            s.wake_for_poll();
        }
    }
}
