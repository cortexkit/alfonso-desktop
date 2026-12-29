//! Window tests of the approvals row drawn from stand-in states: in each
//! state its words and tone, and its controls in order, each a button with
//! its spoken label that takes the keyboard only when it acts. Nothing is
//! cut, overlaps or leaves the window at any of the three reference
//! sizes. A stand-in state sends nothing, so these check what is
//! drawn; the tests in `source::approval_key` press the rows the rules draw.

use alfonso_core::approval_registration::{
    Busy, ConnectedDevices, LocalNote, LocalState, Permission, PermissionNote,
};
use alfonso_core::panes::approval_key::{self as words, KeyState, Remote, System};
use alfonso_core::panes::computers::LOCAL_ROW;
use rune::Runtime;

use super::super::approvals_scenes::{off_view, on_view};
use super::super::{Storyboard, storyboard};
use crate::screen_tests::{offers, settle, window_of};
use crate::source::approval_key::{HereView, View};
use crate::state::App;
use crate::views::Component;

/// Pairing id of Test VM, a sample paired computer.
const VM: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
/// The reference window sizes.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
/// A typed confirmation's summary over two lines.
const SUMMARY: &str = "Let Alfonso Desktop on this computer approve permission requests?\nIt asks for Touch ID each time you approve.";

#[test]
fn computers_vault_on_hold_gets_its_own_row_without_a_retry() {
    let mut rt = window_of((1280., 960.));
    rt.update(|s, _| {
        storyboard(s, Storyboard::Opened);
        s.data.approval_keys.system = System::Windows;
        let mut view = on_view(false);
        view.vault = Some(alfonso_core::approval_registration::Vault::Held);
        s.data.approval_keys.scene(VM, view);
    });
    settle(&mut rt, 5);
    for words in [
        words::READY,
        words::SAVED_SIGN_INS_AND_KEYS,
        "The Credential Vault is on hold on Test VM.",
    ] {
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && !e.text_cut && e.text.as_deref() == Some(words)),
            "{words}"
        );
    }
    assert!(!rt.elements().iter().any(|e| {
        !e.exiting
            && e.label.as_deref().is_some_and(|label| {
                label.starts_with("Try again") && label.contains(words::SAVED_SIGN_INS_AND_KEYS)
            })
    }));
}

/// Where a control stands on the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    TurnOff,
    Cancel,
    Main,
}

/// The colour role of the state line.
#[derive(Clone, Copy, Debug)]
enum Ink {
    Off,
    On,
    Warn,
}

/// One state of the row: the state line, its tone, its controls left to
/// right with whether each acts, the quiet line under it and the note.
struct Case {
    name: &'static str,
    status: String,
    ink: Ink,
    controls: Vec<(Slot, &'static str, bool)>,
    scope: Option<&'static str>,
    note: Option<String>,
}

fn case(name: &'static str, status: impl Into<String>, ink: Ink) -> Case {
    Case {
        name,
        status: status.into(),
        ink,
        controls: Vec::new(),
        scope: None,
        note: None,
    }
}

impl Case {
    fn with(mut self, slot: Slot, label: &'static str, live: bool) -> Self {
        self.controls.push((slot, label, live));
        self
    }

    fn quietly(mut self, scope: &'static str) -> Self {
        self.scope = Some(scope);
        self
    }

    fn noting(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

fn paired(permission: Permission, view: View) -> View {
    View {
        permission: Some(permission),
        ..view
    }
}

/// Every state of a paired computer's row, those with reference pictures
/// included.
fn paired_cases() -> Vec<(View, Case)> {
    use Slot::*;
    let other = "Test VM";
    vec![
        (
            off_view(),
            case(
                "off",
                format!("Off. Set up this desktop to answer approvals on {other}."),
                Ink::Off,
            )
            .with(Main, words::SET_UP, true),
        ),
        (
            on_view(false),
            case("ready", words::READY, Ink::On).with(Main, words::TURN_OFF, true),
        ),
        (
            on_view(true),
            case("password", words::PASSWORD_ONLY, Ink::Warn).with(Main, words::TURN_OFF, true),
        ),
        (
            paired(Permission::Lost, on_view(false)),
            case(
                "paired",
                format!("On for other approvals. Set up again to approve permissions on {other}."),
                Ink::Warn,
            )
            .with(TurnOff, words::TURN_OFF, true)
            .with(Main, words::SET_UP_AGAIN, true),
        ),
        (
            View {
                devices: Some(ConnectedDevices::ConfirmOutcomeUnknown),
                ..paired(Permission::SetupUnconfirmed, off_view())
            },
            case(
                "pending",
                format!("{other} hasn\u{2019}t confirmed setup yet."),
                Ink::Off,
            )
            .with(Main, words::CHECK_AGAIN, true),
        ),
        (
            paired(Permission::Reading, off_view()),
            case("reading", words::READING, Ink::Off),
        ),
        (
            View {
                busy: Some(Busy::SettingUp),
                ..off_view()
            },
            case("registering", words::FINISH_SETUP, Ink::Off).with(
                Main,
                words::SETTING_UP,
                false,
            ),
        ),
        (
            View {
                busy: Some(Busy::TurningOff),
                ..on_view(false)
            },
            case("removing", words::TURNING_OFF_APPROVALS, Ink::Off).with(
                Main,
                words::TURNING_OFF,
                false,
            ),
        ),
        (
            View {
                devices: Some(ConnectedDevices::TypedConfirmationNeeded),
                typed: Some(SUMMARY.into()),
                ..off_view()
            },
            case("typed", SUMMARY, Ink::Off)
                .with(Cancel, words::CANCEL, true)
                .with(Main, words::CONFIRM, true),
        ),
        (
            View {
                again_typed: Some(SUMMARY.into()),
                ..paired(Permission::ConfirmingAgain, on_view(false))
            },
            case("typed again", SUMMARY, Ink::Off)
                .with(Cancel, words::CANCEL, true)
                .with(Main, words::CONFIRM, true),
        ),
        (
            paired(Permission::SettingUpAgain, on_view(false)),
            case("setting up again", words::SETTING_UP_AGAIN, Ink::Off).with(
                Main,
                words::SETTING_UP,
                false,
            ),
        ),
        (
            paired(Permission::Unverified, on_view(false)),
            case(
                "unverified",
                format!(
                    "On for other approvals. Couldn\u{2019}t verify permission approvals on {other}."
                ),
                Ink::Warn,
            )
            .with(TurnOff, words::TURN_OFF, true)
            .with(Main, words::CHECK_AGAIN, true),
        ),
        (
            paired(Permission::CheckFailed, on_view(false)),
            case("check failed, registered", words::CHECK_FAILED, Ink::Warn)
                .with(TurnOff, words::TURN_OFF, true)
                .with(Main, words::CHECK_AGAIN, true),
        ),
        (
            paired(Permission::CheckFailed, off_view()),
            case("check failed", words::CHECK_FAILED, Ink::Warn).with(
                Main,
                words::CHECK_AGAIN,
                true,
            ),
        ),
        (
            paired(Permission::TurnOffUnconfirmed, on_view(false)),
            case(
                "turn off unconfirmed",
                format!("{other} hasn\u{2019}t confirmed the change yet."),
                Ink::Off,
            )
            .with(Main, words::CHECK_AGAIN, true),
        ),
        (
            paired(Permission::KeyUnavailable, on_view(false)),
            case("key unavailable", words::KEY_UNAVAILABLE, Ink::Warn).with(
                Main,
                words::CHECK_AGAIN,
                true,
            ),
        ),
        (
            View {
                key: KeyState::Found {
                    password_only: false,
                },
                remote: Remote::Registered { ours: false },
                ..paired(Permission::RegisteredElsewhere, off_view())
            },
            case(
                "registered elsewhere",
                words::DIFFERENT_KEY,
                Ink::Warn,
            )
            .quietly(words::STAYS_ALLOWED)
            .with(Main, words::SET_UP_AGAIN, true),
        ),
        (
            View {
                permission_note: Some(PermissionNote::VoucherRefused),
                ..paired(Permission::Lost, on_view(false))
            },
            case(
                "voucher refused",
                format!("On for other approvals. Set up again to approve permissions on {other}."),
                Ink::Warn,
            )
            .with(TurnOff, words::TURN_OFF, true)
            .with(Main, words::SET_UP_AGAIN, true)
            .noting(format!(
                "This computer can\u{2019}t confirm desktops on {other}."
            )),
        ),
        (
            View {
                permission_note: Some(PermissionNote::Expired),
                ..paired(Permission::Lost, on_view(false))
            },
            case(
                "expired",
                format!("On for other approvals. Set up again to approve permissions on {other}."),
                Ink::Warn,
            )
            .with(TurnOff, words::TURN_OFF, true)
            .with(Main, words::SET_UP_AGAIN, true)
            .noting(words::TYPED_EXPIRED),
        ),
    ]
}

fn here(state: LocalState) -> HereView {
    HereView {
        key: KeyState::Found {
            password_only: false,
        },
        state,
        note: None,
        typed: None,
        registered: false,
        vault: false,
    }
}

/// Every state of this computer's own row, the one with a reference
/// picture included.
fn here_cases() -> Vec<(HereView, Case)> {
    use Slot::*;
    vec![
        (
            HereView {
                key: KeyState::Missing,
                ..here(LocalState::Off)
            },
            case("here", words::HERE_OFF, Ink::Off).with(Main, words::SET_UP, true),
        ),
        (
            here(LocalState::Reading),
            case("reading", words::READING, Ink::Off),
        ),
        (
            here(LocalState::SettingUp),
            case("registering", words::FINISH_SETUP, Ink::Off).with(Main, words::SETTING_UP, false),
        ),
        (
            here(LocalState::TurningOff),
            case("removing", words::TURNING_OFF_APPROVALS, Ink::Off).with(
                Main,
                words::TURNING_OFF,
                false,
            ),
        ),
        (
            HereView {
                typed: Some(SUMMARY.into()),
                ..here(LocalState::Confirming)
            },
            case("typed", SUMMARY, Ink::Off)
                .with(Cancel, words::CANCEL, true)
                .with(Main, words::CONFIRM, true),
        ),
        (
            HereView {
                registered: true,
                vault: false,
                ..here(LocalState::On)
            },
            case("ready", words::READY, Ink::On).with(Main, words::TURN_OFF, true),
        ),
        (
            HereView {
                key: KeyState::Found {
                    password_only: true,
                },
                registered: true,
                vault: false,
                ..here(LocalState::On)
            },
            case("password", words::PASSWORD_ONLY, Ink::Warn).with(Main, words::TURN_OFF, true),
        ),
        (
            here(LocalState::DifferentKey),
            case("different key", words::DIFFERENT_KEY, Ink::Warn)
                .quietly(words::STAYS_ALLOWED)
                .with(Main, words::SET_UP_AGAIN, true),
        ),
        (
            here(LocalState::KeyGone),
            case("key gone", words::KEY_GONE, Ink::Warn)
                .quietly(words::STAYS_ALLOWED)
                .with(Main, words::SET_UP_AGAIN, true),
        ),
        (
            here(LocalState::KeyUnavailable),
            case("key unavailable", words::KEY_UNAVAILABLE, Ink::Warn).with(
                Main,
                words::CHECK_AGAIN,
                true,
            ),
        ),
        (
            HereView {
                registered: true,
                vault: false,
                ..here(LocalState::CheckUnavailable)
            },
            case(
                "can't confirm, registered",
                words::CANT_CONFIRM_NOW,
                Ink::Warn,
            )
            .with(TurnOff, words::TURN_OFF, true)
            .with(Main, words::CHECK_AGAIN, true),
        ),
        (
            here(LocalState::CheckUnavailable),
            case("can't confirm", words::CANT_CONFIRM_NOW, Ink::Warn).with(
                Main,
                words::CHECK_AGAIN,
                true,
            ),
        ),
        (
            HereView {
                registered: true,
                vault: false,
                ..here(LocalState::CheckFailed)
            },
            case("check failed, registered", words::CHECK_FAILED, Ink::Warn)
                .with(TurnOff, words::TURN_OFF, true)
                .with(Main, words::CHECK_AGAIN, true),
        ),
        (
            here(LocalState::CheckFailed),
            case("check failed", words::CHECK_FAILED, Ink::Warn).with(
                Main,
                words::CHECK_AGAIN,
                true,
            ),
        ),
        (
            here(LocalState::Unconfirmed),
            case("unconfirmed", words::HERE_UNCONFIRMED, Ink::Off).with(
                Main,
                words::CHECK_AGAIN,
                true,
            ),
        ),
        (
            HereView {
                note: Some(LocalNote::TurnOffFailed),
                registered: true,
                vault: false,
                ..here(LocalState::On)
            },
            case("turn off failed", words::READY, Ink::On)
                .with(Main, words::TURN_OFF, true)
                .noting(words::TURN_OFF_FAILED),
        ),
        (
            HereView {
                note: Some(LocalNote::NotConfirmed),
                ..here(LocalState::Off)
            },
            case("not confirmed", words::HERE_OFF, Ink::Off)
                .with(Main, words::SET_UP, true)
                .noting(words::NOT_CONFIRMED),
        ),
        (
            HereView {
                note: Some(LocalNote::Wait),
                ..here(LocalState::Off)
            },
            case("wait", words::HERE_OFF, Ink::Off)
                .with(Main, words::SET_UP, true)
                .noting(words::WAIT),
        ),
    ]
}

/// The first Computers pane of the window.
fn pane_of(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0
}

fn key_of(slot: Slot, pane: u64, row: &str) -> String {
    match slot {
        Slot::Main => super::button_key(pane, row),
        Slot::Cancel => super::cancel_key(pane, row),
        Slot::TurnOff => super::turn_off_key(pane, row),
    }
}

/// Whether two rects share any area.
fn overlap([ax, ay, aw, ah]: [f32; 4], [bx, by, bw, bh]: [f32; 4]) -> bool {
    ax < bx + bw - 0.5 && bx < ax + aw - 0.5 && ay < by + bh - 0.5 && by < ay + ah - 0.5
}

/// Checks the row `row` in the window as `case` says, at window width
/// `width`.
fn check(rt: &Runtime<App>, row: &str, title: &str, case: &Case, width: f32) {
    let at = format!("{} at {width}", case.name);
    let pane = pane_of(rt);
    let elements: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let palette = &rt.state.palette;
    let ink = match case.ink {
        Ink::Off => palette.ink_3,
        Ink::On => palette.ok,
        Ink::Warn => palette.page_warning,
    };
    let text = |words: &str| {
        elements
            .iter()
            .find(|e| e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("{at}: {words:?} is not drawn"))
    };
    assert!(text(title).text_color.is_some(), "{at}: the title");
    let status = text(&case.status);
    assert_eq!(status.text_color, Some(ink), "{at}: the state's tone");
    if let Some(scope) = case.scope {
        assert_eq!(
            text(scope).text_color,
            Some(palette.ink_3),
            "{at}: the quiet line"
        );
    }
    if let Some(note) = &case.note {
        assert_eq!(
            text(note).text_color,
            Some(palette.page_warning),
            "{at}: the note"
        );
    }
    // Every control the row may have: drawn as the case says, or not at all.
    let mut drawn = Vec::new();
    for slot in [Slot::TurnOff, Slot::Cancel, Slot::Main] {
        let key = key_of(slot, pane, row);
        let control = elements.iter().find(|e| e.key.as_deref() == Some(&*key));
        match case.controls.iter().find(|(listed, ..)| *listed == slot) {
            None => assert!(control.is_none(), "{at}: {slot:?} is drawn"),
            Some((_, label, live)) => {
                let control = control.unwrap_or_else(|| panic!("{at}: {slot:?} is missing"));
                assert_eq!(control.role, "button", "{at}: {slot:?}'s role");
                assert!(
                    offers(control, label),
                    "{at}: {slot:?}: {:?}",
                    control.label
                );
                assert_eq!(control.focusable, *live, "{at}: {slot:?} and the keyboard");
                assert_eq!(control.disabled, !*live, "{at}: {slot:?} acts");
                assert!(
                    control.rect[0] >= 0. && control.rect[0] + control.rect[2] <= width + 0.5,
                    "{at}: {slot:?} leaves the window: {:?}",
                    control.rect
                );
                drawn.push((slot, control.rect));
            }
        }
    }
    // Left to right in the order given, none over another or over the words.
    let words = crate::screen_tests::rect_of(rt, &super::words_key(pane, row))
        .unwrap_or_else(|| panic!("{at}: the words' column"));
    for pair in drawn.windows(2) {
        let ((first, a), (second, b)) = (pair[0], pair[1]);
        assert!(
            a[0] + a[2] <= b[0] + 0.5,
            "{at}: {first:?} isn't before {second:?}: {a:?} {b:?}"
        );
    }
    for (slot, rect) in &drawn {
        assert!(
            !overlap(*rect, words),
            "{at}: {slot:?} covers the words: {rect:?} {words:?}"
        );
    }
    // Nothing on the row is cut short.
    let cut: Vec<_> = elements
        .iter()
        .filter(|e| e.path.contains("approval-controls-") && e.text_cut)
        .filter_map(|e| e.text.clone())
        .collect();
    assert!(cut.is_empty(), "{at}: cut short: {cut:?}");
}

#[test]
fn an_unrecognized_copy_names_the_launcher_instead_of_blanking_the_reason() {
    use alfonso_core::approval_registration::{ConfirmReason, Failure};
    for (system, launcher) in [
        (System::Windows, "Start menu"),
        (System::Linux, "applications menu"),
        (System::Mac, "Applications"),
    ] {
        let mut rt = window_of((1280., 900.));
        rt.update(move |s, _| {
            storyboard(s, Storyboard::Opened);
            s.data.approval_keys.system = system;
            let mut view =
                super::super::approvals_scenes::refused(Failure::Refused(ConfirmReason::AppOnly));
            view.key = KeyState::Found {
                password_only: false,
            };
            s.data.approval_keys.scene(VM, view);
        });
        settle(&mut rt, 5);
        assert!(rt.elements().iter().any(|e| !e.exiting
            && !e.text_cut
            && e.text.as_ref().is_some_and(
                |t| t.contains("CortexKit doesn’t recognize this copy") && t.contains(launcher)
            )));
    }
}

/// A paired computer's row in every state, at each of the three sizes.
#[test]
fn every_paired_row_state_draws_its_words_and_controls() {
    for size in SIZES {
        let mut rt = window_of(size);
        rt.update(|s, _| {
            storyboard(s, Storyboard::Opened);
            s.data.approval_keys.system = System::Mac;
        });
        for (view, case) in paired_cases() {
            rt.update(move |s, _| s.data.approval_keys.scene(VM, view));
            settle(&mut rt, 3);
            check(&rt, VM, words::ROW_LABEL, &case, size.0);
        }
    }
}

/// This computer's own row in every state, at each of the three sizes.
#[test]
fn every_row_state_of_this_computer_draws_its_words_and_controls() {
    for size in SIZES {
        let mut rt = window_of(size);
        rt.update(|s, _| {
            storyboard(s, Storyboard::ThisComputer);
            s.data.approval_keys.system = System::Mac;
        });
        for (view, case) in here_cases() {
            rt.update(move |s, _| s.data.approval_keys.scene_here(view));
            settle(&mut rt, 3);
            check(&rt, LOCAL_ROW, words::HERE_ROW_LABEL, &case, size.0);
        }
    }
}

/// While set-up is under way the row's button shows its progress but
/// can't be reached by the keyboard or pressed.
#[test]
fn a_busy_row_button_takes_no_focus() {
    let mut rt = window_of((1200., 1100.));
    let (_, scene) = super::super::APPROVAL_SCENES
        .iter()
        .find(|(name, _)| *name == "computers-approvals-setting-up")
        .unwrap();
    rt.update(|s, _| scene(s));
    settle(&mut rt, 3);
    let button = rt
        .elements()
        .into_iter()
        .find(|node| {
            !node.exiting
                && node
                    .key
                    .as_deref()
                    .is_some_and(|key| key.contains("-approvals-") && !key.contains("cancel"))
        })
        .expect("the row's button");
    assert!(
        offers(&button, super::words::SETTING_UP),
        "{:?}",
        button.label
    );
    assert!(!button.focusable, "a busy button takes the keyboard");
}

/// The Computers pane with this computer's row open is built again when
/// what its approvals row draws from changes, so a kept pane never shows
/// or presses a stale row; so is a paired computer's.
#[test]
fn a_change_to_an_open_rows_approvals_builds_the_pane_again() {
    use crate::screen_tests::pane_cells::{after_change, assert_kept};
    for (story, row) in [
        (Storyboard::ThisComputer, LOCAL_ROW),
        (Storyboard::Opened, VM),
    ] {
        let mut rt = window_of((1280., 800.));
        rt.update(move |s, _| {
            storyboard(s, story);
            s.data.approval_keys.system = System::Mac;
            s.data.approval_keys.scene(VM, off_view());
            s.data.approval_keys.scene_here(here(LocalState::Off));
        });
        assert_kept(&mut rt);
        let pane = pane_of(&rt);
        let built = after_change(&mut rt, move |s| {
            if row == LOCAL_ROW {
                s.data
                    .approval_keys
                    .scene_here(here(LocalState::Unconfirmed));
            } else {
                s.data
                    .approval_keys
                    .scene(VM, paired(Permission::TurnOffUnconfirmed, on_view(false)));
            }
        });
        assert!(
            built.contains(&pane),
            "{row}: the change did not build the pane again: {built:?}"
        );
        settle(&mut rt, 3);
        let label = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&*super::button_key(pane, row)))
            .and_then(|e| e.label);
        let again = format!("{}: ", words::CHECK_AGAIN);
        assert!(
            label
                .as_deref()
                .is_some_and(|label| label.starts_with(&again)),
            "{row}: {label:?}"
        );
    }
}
