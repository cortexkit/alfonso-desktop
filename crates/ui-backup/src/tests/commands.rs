//! Backup & Restore's labelled commands in the app's shared flat face: the
//! page's main command and a box's answers at the form height, the
//! commands beside a line or a row at the compact one, and the Restore…
//! of every row whole in the column the rows keep for it.

use alfonso_desktop::area;
use alfonso_desktop::state::App;
use alfonso_desktop::test_support::buttons::{self, COMPACT, FORM, assert_flat, command, words_of};
use alfonso_desktop::ui::action::Weight;
use rune::Runtime;

use super::AREAS;

/// The sample scene `name` in a window of `size`.
fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    area::set_for_tests(&AREAS);
    buttons::scene(name, size)
}

#[test]
fn the_page_s_main_command_answers_at_form_height() {
    let mut rt = scene("backup-rest", (1280., 800.));
    assert_flat(&mut rt, "button:pause", Weight::Plain, FORM);
    assert_flat(&mut rt, "button:limit-change", Weight::Plain, COMPACT);
    let mut rt = scene("backup-paused", (1280., 800.));
    assert_flat(&mut rt, "button:resume", Weight::Primary, FORM);
}

#[test]
fn the_job_line_and_the_recovery_card_use_compact_commands() {
    let mut rt = scene("backup-running", (1280., 800.));
    assert_flat(&mut rt, "button:cancel", Weight::Plain, COMPACT);
    let mut rt = scene("backup-done", (1280., 800.));
    assert_flat(&mut rt, "button:show", Weight::Plain, COMPACT);
    assert_flat(&mut rt, "button:dismiss", Weight::Primary, COMPACT);
    // The Recovery card stands last in the side column: a taller window
    // shows it whole.
    let mut rt = scene("backup-recovery-ready", (1280., 1100.));
    assert_flat(&mut rt, "button:recovery-move", Weight::Primary, COMPACT);
    let before = command(&mut rt, "button:recovery-move");
    // The same compact command stays in the focus order while it cannot act.
    let mut rt = scene("backup-recovery-moving", (1280., 1100.));
    assert_flat(&mut rt, "button:recovery-move", Weight::Primary, COMPACT);
    let moving = command(&mut rt, "button:recovery-move");
    assert_eq!(moving.rect, before.rect);
    assert_eq!(moving.opacity, 0.55);
    assert!(moving.disabled && moving.focusable);
}

#[test]
fn a_box_s_answers_take_form_height_and_its_side_commands_compact() {
    let mut rt = scene("backup-delete-confirm", (1280., 800.));
    assert_flat(&mut rt, "button:delete", Weight::Plain, COMPACT);
    assert_flat(&mut rt, "button:delete-confirm", Weight::Danger, FORM);
    assert_flat(&mut rt, "button:box-close", Weight::Plain, FORM);
    let mut rt = scene("backup-export", (1280., 800.));
    assert_flat(&mut rt, "button:export", Weight::Plain, COMPACT);
    assert_flat(&mut rt, "button:export-change", Weight::Plain, COMPACT);
    assert_flat(&mut rt, "button:export-confirm", Weight::Plain, FORM);
    let mut rt = scene("backup-limit", (1280., 800.));
    assert_flat(&mut rt, "button:limit-save", Weight::Plain, FORM);
    assert_flat(&mut rt, "button:limit-cancel", Weight::Plain, FORM);
    assert_flat(&mut rt, "button:older", Weight::Plain, COMPACT);
    let mut rt = scene("backup-older-preview", (1280., 800.));
    assert_flat(&mut rt, "button:older-confirm", Weight::Danger, FORM);
}

#[test]
fn restore_fits_its_column_whole_at_every_width() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        for name in ["backup-opened", "backup-long"] {
            let mut rt = scene(name, size);
            assert_flat(&mut rt, "button:restore:0", Weight::Plain, COMPACT);
            let restore = command(&mut rt, "button:restore:0");
            assert_eq!(restore.rect[2], super::super::draw::RESTORE_COLUMN);
            assert!(
                restore
                    .label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Restore ")),
                "{name} {size:?}: Restore is said with the row's name"
            );
            let words = words_of(&rt, "button:restore:0");
            assert_eq!(words.text.as_deref(), Some("Restore\u{2026}"));
            assert!(!words.text_cut, "{name} {size:?}: Restore\u{2026} cut");
        }
    }
}

#[test]
fn the_restore_dialog_s_choose_is_compact_beside_its_folder() {
    let mut rt = scene("backup-restore", (1280., 800.));
    assert_flat(&mut rt, "button:choose", Weight::Plain, COMPACT);
    let choose = command(&mut rt, "button:choose");
    assert!(
        choose.focusable,
        "Choose\u{2026} stays in the dialog's keys"
    );
}
