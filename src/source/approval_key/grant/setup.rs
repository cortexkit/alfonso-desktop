//! Registration availability for a held permission review. Only the grant
//! rules can offer setup; the registration states explain why it can't start.

use alfonso_core::approval_registration::{
    Busy, ConnectedDevices, GrantSetupAction, LocalState, Permission, Ticket,
};
use alfonso_core::grant_approval::{SetupOffer, SetupReadiness};
use alfonso_core::panes::approval_key::{Observer, RowAction};
use alfonso_core::panes::ask_dialog::approval::permission::footer;

use super::{Current, Held, Rules, Zone};
use crate::source::reach::WritePlace;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Setup {
    CannotFit,
    Offer(Offered),
    Checking,
    SettingUp,
    KeyUnavailable,
    Status(StatusNote),
    CheckAgain(StatusNote),
    Typed(Typed),
    Observer(Observer),
    /// No key this computer can have signs the answer to this review.
    Phone,
}

impl Setup {
    pub(super) fn has_controls(&self) -> bool {
        matches!(self, Self::Offer(_) | Self::CheckAgain(_) | Self::Typed(_))
    }

    /// The action of the control the review draws first for this setup,
    /// which number key 1 presses, if it draws one.
    pub(crate) fn primary(&self) -> Option<RowAction> {
        match self {
            Self::Offer(offer) => Some(match offer.0.action() {
                GrantSetupAction::Local | GrantSetupAction::Paired => RowAction::SetUp,
                GrantSetupAction::Again => RowAction::SetUpAgain,
            }),
            Self::CheckAgain(_) => Some(RowAction::CheckAgain),
            Self::Typed(_) => Some(RowAction::Confirm),
            _ => None,
        }
    }

    /// This setup as the review's footer words it. `whole` says whether a
    /// typed confirmation fits whole in the footer, if measured, and `again`
    /// whether setup under way is Set up again ([`super::Drawn::setup_again`]).
    pub(crate) fn footer(&self, whole: Option<bool>, again: bool) -> footer::State<'_> {
        let status = |note: &StatusNote| match *note {
            StatusNote::Local(state) => footer::Status::Here(state),
            StatusNote::Paired(permission) => footer::Status::Paired(permission),
            StatusNote::PairedKey { gone } => footer::Status::PairedKey { gone },
        };
        match self {
            Self::CannotFit => footer::State::CannotFit,
            Self::Offer(offer) => match offer.0.action() {
                GrantSetupAction::Local | GrantSetupAction::Paired => footer::State::SetUp,
                GrantSetupAction::Again => footer::State::SetUpAgain,
            },
            Self::Checking => footer::State::Checking,
            Self::SettingUp if again => footer::State::SettingUpAgain,
            Self::SettingUp => footer::State::SettingUp,
            Self::KeyUnavailable => footer::State::KeyUnavailable,
            Self::Status(note) => footer::State::Explained(status(note)),
            Self::CheckAgain(note) => footer::State::Recheck(status(note)),
            Self::Typed(typed) => footer::State::Typed {
                words: &typed.words,
                whole,
            },
            Self::Observer(observer) => footer::State::Observer(*observer),
            Self::Phone => footer::State::Phone,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Typed {
    pub(crate) words: String,
    pub(in crate::source::approval_key) attempt: Ticket,
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Typed").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusNote {
    Local(LocalState),
    Paired(Permission),
    /// The paired computer that asks has another key registered than this
    /// computer's, or, where `gone`, this computer has none.
    PairedKey {
        gone: bool,
    },
}

/// Keep the grant rules' exact proof alongside the drawn action. A new
/// proof must replace the drawn value even if the action stays the same.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Offered(pub(crate) SetupOffer);

impl std::fmt::Debug for Offered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Offered")
            .field("computer", &self.0.computer())
            .field("action", &self.0.action())
            .finish()
    }
}

#[derive(Default)]
pub(super) struct Readiness {
    pub(super) drawn: Option<Setup>,
    /// The setup under way is Set up again. Only the footer's words use it.
    pub(super) again: bool,
    pub(super) status_demand: StatusDemand,
    pub(super) binding: Option<u64>,
}

/// A visit can wait for a timely review or use one status read. Already
/// corroborated status uses up that visit too; losing it does not rearm it.
#[derive(Clone, Copy, Default)]
pub(in crate::source::approval_key) enum StatusDemand {
    #[default]
    Wait,
    Read,
    Done,
}

impl Readiness {
    pub(super) fn of(
        held: &Held,
        rules: &Rules,
        current: &Current<'_, Zone>,
        local_card_reading: bool,
        key_half_made: bool,
    ) -> Self {
        let Some(opening) = held.opening.as_ref() else {
            return Self::default();
        };
        if held.attempt.is_some()
            || held.check.is_some()
            || held.note.is_some()
            || !held.found.whole
        {
            return Self::default();
        }
        let readiness = rules.setup_readiness(current, opening);
        if matches!(
            readiness,
            SetupReadiness::NoStatusProof | SetupReadiness::UnavailableRegistration
        ) && left_to_the_phone(held, current)
        {
            return Self {
                drawn: Some(Setup::Phone),
                status_demand: StatusDemand::Done,
                ..Self::default()
            };
        }
        let status_demand = match &readiness {
            SetupReadiness::Unavailable => StatusDemand::Wait,
            SetupReadiness::NoStatusProof if key_half_made => StatusDemand::Wait,
            SetupReadiness::NoStatusProof => StatusDemand::Read,
            _ => StatusDemand::Done,
        };
        let drawn = match readiness {
            SetupReadiness::CannotFit => Some(Setup::CannotFit),
            SetupReadiness::Unavailable | SetupReadiness::Registered => None,
            SetupReadiness::Offer(offer) => Some(Setup::Offer(Offered(offer))),
            SetupReadiness::NoStatusProof | SetupReadiness::UnavailableRegistration
                if key_half_made =>
            {
                Some(Setup::KeyUnavailable)
            }
            SetupReadiness::NoStatusProof | SetupReadiness::UnavailableRegistration => {
                registration_status(
                    held,
                    current,
                    local_card_reading,
                    readiness == SetupReadiness::UnavailableRegistration,
                )
            }
        };
        let again = drawn == Some(Setup::SettingUp) && setting_up_again(held, current);
        Self {
            drawn,
            again,
            status_demand,
            binding: None,
        }
    }
}

/// The setup a press on the control drawn under `binding` in `which` acts
/// on, with the review's opening serial, filing id and place, while the
/// review the driver holds there is exactly the one that drew it, nothing
/// else is under way on it, and the rules still offer that setup.
pub(in crate::source::approval_key) fn pressed(
    s: &crate::state::App,
    which: crate::state::WindowId,
    binding: u64,
) -> Option<(u64, &str, &WritePlace, &Setup)> {
    use super::{probe, with_current};
    let window = s.windows.find(which)?;
    let now = probe(s, window)?;
    let driver = &s.data.approval_keys.grant;
    let held = driver.held.get(&s.windows.number(which))?;
    if held.setup.binding != Some(binding)
        || !now.is(&held.found)
        || held.attempt.is_some()
        || held.check.is_some()
        || held.note.is_some()
        || !matches!(
            held.phase(&driver.rules),
            None | Some(super::SlotPhase::Free)
        )
    {
        return None;
    }
    let setup = held.setup.drawn.as_ref()?;
    let opening = held.opening.as_ref()?;
    let valid = with_current(s, |rules, current| match setup {
        Setup::Offer(Offered(offer)) => rules.setup_offer_valid(current, opening, offer),
        Setup::CheckAgain(_) => {
            let local_read = s
                .data
                .approval_keys
                .local_card_read
                .as_ref()
                .is_some_and(|ticket| current.registration.local_read_out(ticket));
            Readiness::of(held, rules, current, local_read, driver.key_half_made)
                .drawn
                .as_ref()
                == Some(setup)
        }
        // The captured registration control compares the challenge ticket
        // and its owning surface before it can act.
        Setup::Typed(_) => true,
        _ => false,
    })?;
    valid.then_some((now.serial, now.id, now.place, setup))
}

/// Stops the control drawn under `binding` in `which` from acting again,
/// so the next poll draws a fresh one.
pub(in crate::source::approval_key) fn retire_control(
    s: &mut crate::state::App,
    which: crate::state::WindowId,
    binding: u64,
) {
    let driver = &mut s.data.approval_keys.grant;
    if let Some(held) = driver.held.get_mut(&s.windows.number(which))
        && held.setup.binding == Some(binding)
    {
        held.setup.binding = None;
        driver.due = true;
    }
}

/// Whether no key can sign the answer to this review here, now or after any
/// setup. The Credential Vault keeps a key only for this computer's own
/// requests, so without a key store a paired computer's have none.
fn left_to_the_phone(held: &Held, current: &Current<'_, Zone>) -> bool {
    match &held.found.place {
        WritePlace::Here => current.registration.answered_elsewhere(),
        WritePlace::Paired { .. } => current.registration.no_key_store(),
        WritePlace::Waiting(_) => false,
    }
}

/// Whether the paired filing computer's setup under way is Set up again.
/// This computer's own registration has no Set up again.
fn setting_up_again(held: &Held, current: &Current<'_, Zone>) -> bool {
    let WritePlace::Paired { fingerprint, .. } = &held.found.place else {
        return false;
    };
    matches!(
        current.registration.permission(fingerprint),
        Some(Permission::SettingUpAgain | Permission::ConfirmingAgain)
    )
}

fn registration_status(
    held: &Held,
    current: &Current<'_, Zone>,
    local_card_reading: bool,
    proven: bool,
) -> Option<Setup> {
    let registration = current.registration;
    match &held.found.place {
        WritePlace::Waiting(_) => None,
        WritePlace::Here => match registration.local_state()? {
            LocalState::Reading => Some(Setup::Checking),
            LocalState::SettingUp | LocalState::Confirming => Some(Setup::SettingUp),
            _ if local_card_reading => Some(Setup::Checking),
            LocalState::Off if proven => Some(Setup::KeyUnavailable),
            LocalState::Off | LocalState::On | LocalState::TurningOff => None,
            LocalState::KeyUnavailable => Some(Setup::KeyUnavailable),
            // Reading again changes nothing here: the row in Computers sets
            // a key up in place of the registered one.
            state @ (LocalState::KeyGone | LocalState::DifferentKey) => {
                Some(Setup::Status(StatusNote::Local(state)))
            }
            state => Some(Setup::CheckAgain(StatusNote::Local(state))),
        },
        WritePlace::Paired { fingerprint, .. } => {
            match registration.busy(fingerprint) {
                Some(Busy::Checking) => return Some(Setup::Checking),
                Some(Busy::SettingUp)
                    if registration.connected_devices(fingerprint)
                        == Some(ConnectedDevices::ConfirmOutcomeUnknown) =>
                {
                    return Some(Setup::Checking);
                }
                Some(Busy::SettingUp) => return Some(Setup::SettingUp),
                Some(Busy::TurningOff) => return None,
                None => {}
            }
            if registration.confirmation_summary(fingerprint).is_some() {
                return Some(Setup::SettingUp);
            }
            match registration.permission(fingerprint)? {
                Permission::Reading => Some(Setup::Checking),
                Permission::SettingUpAgain | Permission::ConfirmingAgain => Some(Setup::SettingUp),
                Permission::Off if proven => Some(Setup::KeyUnavailable),
                Permission::Off | Permission::Eligible | Permission::Lost => None,
                Permission::KeyUnavailable => Some(Setup::KeyUnavailable),
                Permission::RegisteredElsewhere => Some(Setup::Status(StatusNote::PairedKey {
                    gone: registration.no_approval_key(),
                })),
                state => Some(Setup::CheckAgain(StatusNote::Paired(state))),
            }
        }
    }
}
