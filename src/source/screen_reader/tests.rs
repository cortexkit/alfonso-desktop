use alfonso_core::gate::Press;

use super::{CONTROLS, hardware};

mod again;

// The gate logs a refused press by its control's name, so two checked
// actions sharing a name could not be told apart in that log. A debug
// build also stops when `perform` is handed a name missing from the list,
// so the model dialog's "Change model" and the plan dialog's "Apply now"
// buttons must be listed before they ask for a computer check.
#[test]
fn every_checked_control_has_its_own_name_and_both_dialog_writes_are_listed() {
    for (at, name) in CONTROLS.iter().enumerate() {
        assert!(!CONTROLS[at + 1..].contains(name), "{name} is listed twice");
    }
    for name in ["change-model", "plan-apply", "plan-apply-next-view"] {
        assert!(CONTROLS.contains(&name), "{name} is not listed");
    }
}

// Every action has a stable name, even when it is offered in both a menu
// and a pane. The refusal log records only the action, never who or what
// it was for, the message text or the selected time.
#[test]
fn checked_writes_have_unique_names_across_panes_and_dialogs() {
    let expected = [
        "flow-uninstall",
        "flow-persona-switch",
        "permission-revoke",
        "permission-shared-revoke",
        "permissions-dismiss",
        "history-delete-confirm",
        "change-model",
        "plan-apply",
        "plan-apply-next-view",
        "create-room",
        "room-member-invite",
        "room-member-remove",
        "room-join",
        "room-leave",
        "room-adjourn",
        "room-post",
        "agent-dnd-set",
        "agent-dnd-clear",
        "agent-sleep",
        "agent-wake",
        "room-repair",
        "room-dismiss-rejection",
        "room-edit-rejection",
        "room-delete-rejection",
        "room-agree",
        "room-retry-post",
        "room-retry-agreement",
        "keep-for-later-send",
        "stop-keeping",
        "chat-send",
        "chat-retry",
        "chat-words-again",
        "chat-promote",
        "chat-take-back",
        "worker-control",
        "ask-answer",
        "approval-answer",
        "ask-clarify",
        "ask-dismiss",
        "ask-open-again",
        "ask-form",
        "send-notes",
        "grant-answer",
        "review-setup-begin",
        "review-setup-confirm",
        "save-key-cost",
        crate::module_health::machine::START,
        crate::module_health::machine::CONTINUE,
        crate::module_health::machine::NO_KEY,
    ];
    assert_eq!(CONTROLS.len(), expected.len());
    for (at, name) in CONTROLS.iter().enumerate() {
        assert!(!CONTROLS[at + 1..].contains(name), "{name} is listed twice");
    }
    for name in expected {
        assert!(CONTROLS.contains(&name), "{name} is not listed");
    }
}

// Rune can't put an assistive mark and a pointer location or a physical
// key on one real press, so the mixed cases are checked here, on the rule
// alone. The window tests press real controls for the others.
#[test]
fn only_an_unmarked_direct_press_with_a_pointer_or_identified_key_is_hardware() {
    for (case, press, assistive, point, key, expected) in [
        ("pointer", Press::Direct, false, true, false, true),
        ("physical key", Press::Direct, false, false, true, true),
        (
            "logical key alone",
            Press::Direct,
            false,
            false,
            false,
            false,
        ),
        ("screen reader", Press::Direct, true, false, false, false),
        (
            "screen reader with a point",
            Press::Direct,
            true,
            true,
            false,
            false,
        ),
        (
            "screen reader with a key",
            Press::Direct,
            true,
            false,
            true,
            false,
        ),
        (
            "screen reader with both",
            Press::Direct,
            true,
            true,
            true,
            false,
        ),
        (
            "marked assistive press",
            Press::Assistive,
            false,
            true,
            true,
            false,
        ),
        ("double click", Press::Refused, false, true, false, false),
        ("repeated key", Press::Refused, false, false, true, false),
    ] {
        assert_eq!(hardware(press, assistive, point, key), expected, "{case}");
    }
}
