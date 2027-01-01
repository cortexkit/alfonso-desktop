//! Named account-card pictures hold only display facts, never a connection.

use alfonso_core::panes::computers::desktop::{
    Joining, KeyStore, NotOpened, PairState, Unpaired, WaitReason, Way, cant_ask,
};
use alfonso_core::panes::device_approvals::OwnRequest;

use crate::state::App;
use crate::views::Component;

pub(crate) const GITHUB_CODE: crate::Scene = ("desktop-github-code", |s| show(s, Step::Browser));
pub(crate) const GITHUB_WAITING: crate::Scene =
    ("desktop-github-waiting", |s| show(s, Step::BrowserWaiting));
pub(crate) const GITHUB_COPIED: crate::Scene =
    ("desktop-github-copied", |s| show(s, Step::BrowserCopied));
pub(crate) const KEY_STORE_ASKING: crate::Scene = ("desktop-key-store-asking", |s| {
    show(s, Step::AskingKeyStore)
});
pub(crate) const KEY_STORE_LINUX_MISSING: crate::Scene = ("desktop-key-store-linux-missing", |s| {
    show(s, Step::NoKeyStore(KeyStore::LinuxMissing))
});
pub(crate) const KEY_STORE_LINUX_NO_DEFAULT: crate::Scene =
    ("desktop-key-store-linux-no-default", |s| {
        show(s, Step::NoKeyStore(KeyStore::LinuxNoDefault))
    });
pub(crate) const KEY_STORE_LINUX_LOCKED: crate::Scene = ("desktop-key-store-linux-locked", |s| {
    show(s, Step::NoKeyStore(KeyStore::LinuxLocked))
});
pub(crate) const KEY_STORE_MAC: crate::Scene = ("desktop-key-store-mac", |s| {
    show(s, Step::NoKeyStore(KeyStore::MacOs))
});
pub(crate) const KEY_STORE_WINDOWS: crate::Scene = ("desktop-key-store-windows", |s| {
    show(s, Step::NoKeyStore(KeyStore::Windows))
});
pub(crate) const NOT_OPENED: crate::Scene = ("desktop-not-opened", |s| {
    show(s, Step::NotOpened(NotOpened::Unusable))
});
pub(crate) const NEWER_ACCOUNT: crate::Scene = ("desktop-newer-account", |s| {
    show(s, Step::NotOpened(NotOpened::Newer))
});
pub(crate) const TYPE_CODE: crate::Scene = ("desktop-type-code", |s| show(s, Step::TypeCode));
/// The answer to a new request couldn't be checked, so nothing was saved.
pub(crate) const KEY_UNPROVEN: crate::Scene =
    ("desktop-key-unproven", |s| light(s, Step::KeyUnproven));
/// The same after the request was approved on another device: it stays.
pub(crate) const APPROVED_KEY_UNPROVEN: crate::Scene = ("desktop-approved-key-unproven", |s| {
    light(s, Step::ApprovedKeyUnproven)
});
pub(crate) const HAS_ACCOUNT: crate::Scene = ("desktop-has-account", |s| show(s, Step::HasAccount));
pub(crate) const COOLDOWN: crate::Scene = ("desktop-join-cooldown", |s| {
    light(s, Step::Cooldown { tomorrow: false })
});
pub(crate) const COOLDOWN_TOMORROW: crate::Scene = ("desktop-join-cooldown-tomorrow", |s| {
    light(s, Step::Cooldown { tomorrow: true })
});
pub(crate) const CONTINUE_IN_SETUP: crate::Scene = ("computers-continue-in-setup", |s| {
    light(s, Step::ContinueInSetup);
});
pub(crate) const CONTINUE_IN_SETUP_DARK: crate::Scene = ("computers-continue-in-setup-dark", |s| {
    s.pick_theme(alfonso_core::appearance::Theme::Dark);
    show(s, Step::ContinueInSetup);
});
pub(crate) const CONTINUE_IN_APP_SETUP: crate::Scene = ("computers-continue-in-app-setup", |s| {
    light(s, Step::ContinueInAppSetup);
});

#[derive(Clone, Copy)]
pub(crate) enum Step {
    NotJoined,
    ContinueInSetup,
    ContinueInAppSetup,
    /// Left the account, which may still list this app.
    MayBeListed,
    Choose,
    /// The key store hasn't answered for a second.
    AskingKeyStore,
    NoKeyStore(KeyStore),
    Email,
    Asking,
    Browser,
    BrowserWaiting,
    BrowserCopied,
    TypeCode,
    Sending,
    Failed,
    Cooldown {
        tomorrow: bool,
    },
    KeyUnproven,
    ApprovedKeyUnproven,
    /// The address already has an account reached by two ways.
    HasAccount,
    Approving,
    /// Waiting for approval, in the Computers place, where this computer's
    /// Device approvals lists this app's own request below the join card.
    ApprovingHere,
    Installing,
    Joined,
    Leaving,
    Cleanup,
    /// The file of the saved account can't be opened.
    NotOpened(NotOpened),
    Unavailable,
    Pairing,
    Compare,
    Mismatch,
    Paired,
    PairWaiting,
    PairUnknown,
    PairChecking,
    PairRefused,
    /// The attempt ran out before the computer answered.
    PairExpired,
    /// Pair pressed when this computer couldn't be asked to confirm, so
    /// nothing started.
    PairCantAsk,
    Long,
}

pub(in crate::panes::computers) struct Preview {
    pub(in crate::panes::computers) joining: Joining,
    pub(super) refusal: Option<String>,
    pub(super) target: Option<String>,
    /// Why nothing started, named with the computers of the scene.
    cant_ask: Option<String>,
    step: Step,
    pub(super) progress: Option<f32>,
    /// The deletion step a deletion scene shows.
    pub(super) deletion: Option<super::deletion::Preview>,
}

pub(in crate::panes::computers) struct Pair<'a> {
    pub paired: bool,
    pub panel: Option<PairState<'a>>,
}

impl Preview {
    pub(super) fn continue_in_setup(&self) -> bool {
        matches!(self.step, Step::ContinueInSetup | Step::ContinueInAppSetup)
    }

    pub(super) fn can_continue_in_setup(&self) -> bool {
        matches!(self.step, Step::ContinueInAppSetup)
    }

    pub(super) fn copied(&self) -> bool {
        matches!(self.step, Step::BrowserCopied)
    }

    pub(super) fn may_be_listed(&self) -> bool {
        matches!(self.step, Step::MayBeListed)
    }

    pub(in crate::panes::computers) fn pairing(&self, fingerprint: &str) -> Option<Pair<'_>> {
        if !matches!(self.joining, Joining::Joined { .. })
            || self.target.as_deref() != Some(fingerprint)
        {
            return None;
        }
        Some(Pair {
            paired: matches!(self.step, Step::Paired),
            panel: match self.step {
                Step::Pairing => Some(PairState::Connecting),
                Step::Compare | Step::Long => Some(PairState::Compare {
                    code: "604118",
                    here: Some(Some("604 118")),
                    armed: false,
                }),
                Step::Mismatch => Some(PairState::Mismatch),
                Step::PairWaiting => Some(PairState::AwaitingGrant),
                Step::PairUnknown => Some(PairState::Unknown),
                Step::PairChecking => Some(PairState::Checking),
                Step::PairRefused => Some(PairState::Refused {
                    words: "That computer has no way to be reached for pairing right now.",
                    check: false,
                }),
                Step::PairExpired => Some(PairState::NotGranted(Unpaired::Expired)),
                Step::PairCantAsk => self.cant_ask.as_deref().map(|words| PairState::Refused {
                    words,
                    check: false,
                }),
                _ => None,
            },
        })
    }
}

fn light(s: &mut App, step: Step) {
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    show(s, step);
}

fn unproven_words() -> String {
    alfonso_fed::desktop::refusal_words(&alfonso_fed::RuntimeError::AccountKeyUnproven)
}

pub(crate) fn show(s: &mut App, step: Step) {
    if matches!(step, Step::ApprovingHere) {
        own_request_listed(s);
    } else {
        crate::live_computers_scene(s);
    }
    let mut target = None;
    let mut target_name = None;
    let long = matches!(step, Step::Long);
    if let Some(Ok(list)) = &mut s.data.computers.read
        && let Some(first) = list
            .devices
            .iter_mut()
            .find(|computer| computer.state == "paired")
    {
        target = Some(first.fingerprint.clone());
        if long {
            first.name = format!("{} — {}", first.name, "Interoperability".repeat(12));
        }
        target_name = Some(first.name.clone());
    }
    if long && let Some(local) = &mut s.data.computers.inventory {
        local.name = Some("Communications and accessibility workstation ".repeat(5));
    }
    let joined = || Joining::Joined {
        computers: Some(Ok(if long {
            vec![
                "Regional communications and accessibility office ".repeat(7),
                "Interoperability".repeat(15),
            ]
        } else {
            vec!["Mac Studio".into(), "Workshop PC".into()]
        })),
    };
    let joining = match step {
        Step::NotJoined | Step::MayBeListed | Step::ContinueInSetup | Step::ContinueInAppSetup => {
            Joining::NotJoined { ended: None }
        }
        Step::Choose => Joining::Choosing,
        Step::AskingKeyStore => Joining::AskingKeyStore,
        Step::NoKeyStore(store) => Joining::NoKeyStore(store),
        Step::Email => Joining::EmailAddress,
        Step::Asking => Joining::Asking,
        Step::Browser | Step::BrowserWaiting | Step::BrowserCopied => Joining::Browser {
            way: Way::GitHub,
            code: "WDJB-MJHT".into(),
            opened: matches!(step, Step::BrowserWaiting),
            notice: None,
            silent: false,
        },
        Step::TypeCode => Joining::TypeCode {
            way: Way::Passkey,
            page: true,
        },
        Step::Sending => Joining::Sending,
        Step::Failed => Joining::Failed(
            "The sign-in provider had a problem. Try again, or choose another way.".into(),
        ),
        Step::Cooldown { tomorrow } => {
            // The sample day at noon UTC, with the longer wait ending at 09:10.
            let noon = 1_800_014_400_000;
            s.clock.pin_sample_at(noon);
            s.model.now = noon;
            let minutes = if tomorrow { 12 * 60 + 9 * 60 + 10 } else { 12 };
            Joining::Cooldown {
                received: noon,
                until: noon + minutes * 60_000,
                reason: WaitReason::Other(alfonso_fed::desktop::refusal_words(
                    &alfonso_fed::RuntimeError::EnrollmentRefused,
                )),
            }
        }
        Step::KeyUnproven => Joining::Failed(unproven_words()),
        Step::ApprovedKeyUnproven => Joining::Unproven(unproven_words()),
        Step::HasAccount => Joining::HasAccount {
            ways: vec![Way::GitHub, Way::Passkey],
            tried: Way::Email,
        },
        Step::Approving => {
            let now = 1_798_654_620_000;
            s.clock.pin_sample_at(now);
            s.model.now = now;
            Joining::Approving {
                code: Some("418207963551".into()),
                activate_after_ms: Some(1_798_741_020_000),
                terminal_here: false,
                own: None,
            }
        }
        Step::ApprovingHere => {
            let code = "4182-0796-3551";
            let card = s
                .data
                .device_approvals
                .pending()
                .into_iter()
                .find(|card| card.device_name == OWN_NAME)
                .expect("the pinned join, named as this app");
            Joining::Approving {
                code: Some(code.into()),
                activate_after_ms: card.due_at,
                terminal_here: false,
                own: OwnRequest::new(&card.id, OWN_FINGERPRINT, Some(code)),
            }
        }
        Step::Installing => Joining::Installing,
        Step::Cleanup => Joining::CleanupRequired,
        Step::NotOpened(why) => Joining::NotOpened(why),
        Step::Unavailable => Joining::Unavailable { asking: false },
        _ => joined(),
    };
    let cant_ask = target_name
        .filter(|_| matches!(step, Step::PairCantAsk))
        .map(|name| {
            cant_ask(
                s.data
                    .computers
                    .inventory
                    .as_ref()
                    .and_then(|here| here.name.as_deref())
                    .unwrap_or("This computer"),
                &name,
            )
        });
    s.panes.computers.desktop.preview = Some(Preview {
        joining,
        refusal: long.then(|| "No answer came back, so it isn’t known whether it went through. Check below for the account’s reply. ".repeat(4)),
        target,
        cant_ask,
        step,
        progress: matches!(step, Step::Leaving).then_some(0.55),
        deletion: None,
    });
}

/// A paired computer's open row while this app is in no account, or in it and
/// not paired with that computer.
pub(crate) fn row_tells_why(s: &mut App, joined: bool) {
    show(
        s,
        if joined {
            Step::Joined
        } else {
            Step::NotJoined
        },
    );
    let preview = s.panes.computers.desktop.preview.as_ref();
    let Some(id) = preview.and_then(|preview| preview.target.clone()) else {
        return;
    };
    open_row_of(s, &id);
}

fn open_row_of(s: &mut App, id: &str) {
    let root = &s.view_of(crate::state::SCENE).root;
    let mut panes = root.panes().into_iter();
    let shown = panes.find(|(_, kind)| *kind == Component::Computers);
    if let Some((pane, _)) = shown {
        super::super::open_row(s, crate::state::SCENE, pane, id);
    }
}

/// Where the notice in the chat of a Fonso that moved to Birch leads: Birch's
/// open row, while this app isn't paired with that computer.
pub(crate) fn moved_to_birch(s: &mut App) {
    super::super::storyboard(s, super::super::Storyboard::Rest);
    // Of its example only the computers stay. The app is in the account here.
    s.panes.computers.storyboard = None;
    let name = crate::source::moved_away::BIRCH[2];
    let mut target = None;
    if let Some(Ok(list)) = &mut s.data.computers.read
        && let Some(birch) = list.devices.first_mut()
    {
        birch.name = name.into();
        target = Some(birch.fingerprint.clone());
    }
    if let Some(inventory) = &mut s.data.computers.inventory
        && let Some(birch) = inventory.devices.first_mut()
    {
        birch.name = Some(name.into());
    }
    let id = target.expect("the example's computer");
    with(s, Step::Joined, &id);
    open_row_of(s, &id);
}

/// The account at `step`, with the app's own pairing about the computer
/// `target`, over whatever list the scene shows.
pub(in crate::panes::computers) fn with(s: &mut App, step: Step, target: &str) {
    s.panes.computers.desktop.preview = Some(Preview {
        joining: match step {
            Step::NotJoined => Joining::NotJoined { ended: None },
            _ => Joining::Joined {
                computers: Some(Ok(Vec::new())),
            },
        },
        refusal: None,
        target: Some(target.into()),
        cant_ask: None,
        step,
        progress: None,
        deletion: None,
    });
}

/// The account joined, with no pairing under way: for pictures of the
/// cards under the computer list.
pub(crate) fn joined(s: &mut App) {
    s.panes.computers.desktop.preview = Some(Preview {
        joining: Joining::Joined {
            computers: Some(Ok(Vec::new())),
        },
        refusal: None,
        target: None,
        cant_ask: None,
        step: Step::Joined,
        progress: None,
        deletion: None,
    });
}

/// A connected computer this app can pair with, for offline scenes.
pub(crate) fn one_app_pairing_missing(s: &mut App) {
    use alfonso_core::wire::computers::{Candidate, Candidates, Device};

    if !s.sample() {
        return;
    }
    const ID: &str = "51515151515151515151515151515151";
    const NAME: &str = "Garden shed";
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: ID.into(),
                name: NAME.into(),
                platform: "linux".into(),
                state: "paired".into(),
                online: Some(true),
                last_seen_ms: None,
            }],
            automatic_shares: None,
        },
        vec![],
    )));
    s.data
        .computers
        .inventory
        .get_or_insert_with(Default::default)
        .devices
        .push(Device {
            fingerprint: ID.into(),
            name: Some(NAME.into()),
            platform: Some("linux".into()),
            class: "computer".into(),
            trust: Some("verified".into()),
            tunnel: "established".into(),
            ..Device::default()
        });
    with(s, Step::Joined, ID);
}

/// The name the app gives its own request to join, as the account lists it.
const OWN_NAME: &str = "Alfonso on mac-garden";
/// The approval fingerprint of the pinned join's synthetic keys, which this app
/// would know from its own keys: Callosum's join cards leave it off.
const OWN_FINGERPRINT: &str = "8b5391699779104ad11d3b6f1eac7bd57ff27610650560a3177a3da8b9dc8dd9";

/// The Computers place drawn from the recorded module replies kept in
/// `fixtures/`, with the recorded join named as this app's own request.
fn own_request_listed(s: &mut App) {
    crate::live_device_approval_readings(s);
    crate::live_permission_readings(s);
    // The approvals and the computers readings each set the window's clock
    // to their recording's time. The computers' goes last, so their rows
    // read as they do in the other account scenes.
    crate::live_computers_readings(s);
    s.show_view_keyed("Computers");
    let held = &mut s.data.device_approvals;
    let mut cards = held.pending();
    if let Some(join) = cards.first_mut() {
        join.device_name = OWN_NAME.into();
    }
    held.landed(Ok((cards.into(), vec![])));
}
