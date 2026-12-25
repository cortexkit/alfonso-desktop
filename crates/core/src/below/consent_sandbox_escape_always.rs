//! Tests of `crate::wire::consent::sandbox_escape` that need a page: its words, rows or controls.

use crate::panes::ask_dialog::approval;
use crate::wire::consent::sandbox_escape::*;

#[test]
fn sandbox_always_names_the_choice_and_the_box_to_the_gate() {
    let operation = approval::command_operation("el_1", Choice::Always, Some(true));
    assert_eq!(operation.kind, "ask.answer");
    assert_eq!(operation.target, "el_1");
    assert_eq!(
        operation.choice,
        r#"Always allow these programs for this project {"includeWorktrees":true}"#
    );
    assert_ne!(
        approval::command_operation("el_1", Choice::Always, Some(false)),
        operation
    );
    assert_eq!(
        approval::command_operation("el_2", Choice::Always, None),
        approval::operation("el_2", "Always allow these programs for this project")
    );
    assert_eq!(
        approval::command_operation("el_1", Choice::RunOnce, None),
        approval::operation("el_1", "Run once")
    );
}
