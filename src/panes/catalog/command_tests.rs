//! The Catalog's commands in the Ask dialog's flat button style, drawn from
//! the place's sample scenes: Add MCP Server… and the list's Try again,
//! the package side's own commands and the removal box's answers at the
//! form height, a tool row's commands at the row height and its open
//! draft's answers at the form height, and a review disclosure's Try again
//! beside its line at the row height. Each is checked for its height, fill,
//! border, words and its hover and pressed fills, whole in sight at the
//! three window sizes the app is checked at; a command that can't be
//! pressed keeps its look under the pointer and takes no press; long words
//! give way inside a command that still says them whole; and a click and a
//! key each still act.

use alfonso_core::panes::catalog::review::Answered;
use alfonso_core::wire::projects::review as wire;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use subc_client_rs::CallError;

use crate::dialog::Dialog;
use crate::screen_tests::buttons::{
    COMPACT, FEEDBACK_FRAMES, FORM, assert_flat, command, scene, words_of,
};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::catalog_reads::reviews::HERE;
use crate::state::App;
use crate::ui::action::Weight;

/// The window most checks draw in.
const SIZE: (f32, f32) = (1280., 800.);
/// The window sizes every command must stay whole and in sight at.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// Scrolls the button named `id` (its key, its key's end or its spoken
/// label) into sight in whatever scrolls it.
fn reveal(rt: &mut Runtime<App>, id: &str) {
    let key = command(rt, id)
        .key
        .unwrap_or_else(|| panic!("{id} has no key to scroll to"));
    rt.update(move |_, tx| tx.scroll_into_view(key));
    settle(rt, 3);
}

/// Reveals the button named `id` and checks it is the shared flat command
/// of `weight`, `height` tall.
fn flat(rt: &mut Runtime<App>, id: &str, weight: Weight, height: f32) {
    reveal(rt, id);
    assert_flat(rt, id, weight, height);
}

/// Checks the button named `id` in scene `name` at window `size`: once
/// scrolled to, it stands whole in sight at `height`, its words inside it,
/// and words that give way are still said whole.
fn assert_in_sight(rt: &mut Runtime<App>, name: &str, size: (f32, f32), id: &str, height: f32) {
    reveal(rt, id);
    let button = command(rt, id);
    assert_eq!(button.rect[3], height, "{name} {size:?}: {id}'s height");
    assert_eq!(
        button.visible, button.rect,
        "{name} {size:?}: {id} isn't whole in sight"
    );
    let words = words_of(rt, id);
    let [x, _, w, _] = words.visible;
    let [bx, _, bw, _] = button.rect;
    assert!(
        x >= bx && x + w <= bx + bw,
        "{name} {size:?}: {id}'s words {:?} stand outside it {:?}",
        words.visible,
        button.rect
    );
    if words.text_cut {
        assert_eq!(
            button.label, words.text,
            "{name} {size:?}: {id}'s words gave way and aren't said whole"
        );
    }
}

/// Every labelled command a tool's row draws in `rt`, by key and words.
fn tool_commands(rt: &Runtime<App>) -> Vec<(String, String)> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "button" && !e.exiting)
        .filter_map(|e| {
            // A row's title opens it; it is a disclosure, not a command.
            let key = e
                .key
                .filter(|key| key.contains("-tool-") && !key.ends_with("-open"))?;
            // A screen reader hears the tool's title after the words.
            let label = e.label.unwrap_or_default();
            let (words, _title) = label.split_once(": ")?;
            Some((key, words.to_owned()))
        })
        .collect()
}

#[test]
fn the_list_s_commands_stand_alone_at_the_form_height() {
    let mut rt = scene("catalog-mcp-servers", SIZE);
    flat(
        &mut rt,
        crate::dialog::add_server::words::ENTRY,
        Weight::Plain,
        FORM,
    );
    let mut rt = scene("catalog-offline", SIZE);
    flat(&mut rt, "catalog-try-again", Weight::Plain, FORM);
}

#[test]
fn the_review_offers_check_status_as_a_form_command_when_the_answer_is_lost() {
    let mut rt = scene("catalog-package-lost", SIZE);
    let key = super::review::ACT;
    assert_eq!(command(&mut rt, key).label.as_deref(), Some("Check status"));
    flat(&mut rt, key, Weight::Plain, FORM);
}

#[test]
fn the_package_side_s_own_commands_and_the_removal_s_answers_take_the_form_height() {
    let mut rt = scene("skill-new", SIZE);
    flat(&mut rt, "-action", Weight::Primary, FORM);
    // Sign in again is the main command when the connection needs a sign-in.
    let mut rt = scene("catalog-signin", SIZE);
    flat(&mut rt, "-sign-in-again", Weight::Primary, FORM);
    let mut rt = scene("skill-update", SIZE);
    flat(&mut rt, "-review-update", Weight::Plain, FORM);
    flat(&mut rt, "-remove", Weight::Plain, FORM);
    let mut rt = scene("skill-remove", SIZE);
    flat(&mut rt, "-remove-confirm", Weight::PlainDanger, FORM);
    flat(&mut rt, "-remove-close", Weight::Plain, FORM);
}

#[test]
fn a_tool_s_row_commands_take_the_row_height_and_its_draft_s_answers_the_form_height() {
    let mut seen = Vec::new();
    for name in ["server-tools", "server-tools-open"] {
        let mut rt = scene(name, SIZE);
        let commands = tool_commands(&rt);
        assert!(!commands.is_empty(), "{name}: no tool command is drawn");
        for (key, words) in commands {
            let weight = match words.as_str() {
                "Review" => Weight::Primary,
                "Turn off" | "Change label" => Weight::Plain,
                other => panic!("{name}: a tool command {other:?} this check doesn't know"),
            };
            flat(&mut rt, &key, weight, COMPACT);
            seen.push(words);
        }
    }
    for words in ["Review", "Turn off", "Change label"] {
        assert!(
            seen.iter().any(|seen| seen == words),
            "no {words} was checked"
        );
    }
    let mut rt = scene("server-review", SIZE);
    flat(&mut rt, "-tools-draft-cancel", Weight::Plain, FORM);
    flat(&mut rt, "-tools-draft-approve", Weight::Primary, FORM);
    // Save waits, dimmed, until a label other than the tool's own is chosen.
    let mut rt = scene("server-label", SIZE);
    flat(&mut rt, "-tools-draft-cancel", Weight::Plain, FORM);
    flat(&mut rt, "-tools-draft-save", Weight::Preparing, FORM);
}

/// The open comparison of the update the review in `s` shows, its read
/// answered with no answer, as a lost reply leaves it. False when the
/// review claims no comparison.
fn comparison_unanswered(s: &mut App) -> bool {
    let Some(Dialog::CatalogReview(opened)) = &mut *s.windows.scene_mut().dialog else {
        panic!("the scene shows a review");
    };
    let dialog = &mut opened.dialog;
    let Some(package) = dialog
        .reviewed()
        .and_then(|shown| shown.assessment().comparable.first())
        .map(|pair| pair.package.clone())
    else {
        return false;
    };
    let asked = dialog
        .open_comparison(&package)
        .expect("opening the comparison asks for it");
    let answered = Answered {
        route: HERE.into(),
        opening: dialog.opening().id,
    };
    let lost = CallError::OutcomeUnknown("The answer was lost on its way.".into());
    let _ = dialog.comparison_answered(
        &answered,
        asked.ticket,
        wire::compare_reply(Err(lost)),
        &mut || "test-key".to_owned(),
    );
    true
}

#[test]
fn a_disclosure_s_try_again_stands_beside_its_line_at_the_row_height() {
    // A flow's script whose read got no answer.
    let mut rt = scene("catalog-package-failed", SIZE);
    flat(&mut rt, "catalog-review-retry", Weight::Plain, COMPACT);
    // The comparison of an update whose read got no answer.
    let mut compared = false;
    for name in [
        "catalog-package-update",
        "catalog-package-update-with-picks",
        "catalog-package-plugin-update-url",
    ] {
        let mut rt = scene(name, SIZE);
        let details = rect_of(&rt, "catalog-update-details").expect("update review has Details");
        click(&mut rt, details);
        settle(&mut rt, 3);
        let mut claims = false;
        rt.update(|s, _| claims = comparison_unanswered(s));
        if !claims {
            continue;
        }
        settle(&mut rt, 3);
        // The files stand under Details.
        let details = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == "tab" && e.label.as_deref() == Some("Details"));
        click(&mut rt, details.expect("the update has a Details tab").rect);
        settle(&mut rt, 3);
        let line = alfonso_core::panes::catalog::review::COMPARE_FAILED;
        flat(&mut rt, "catalog-review-retry", Weight::Plain, COMPACT);
        // It stands beside the words that say why, not under them.
        let retry = command(&mut rt, "catalog-review-retry");
        let mut lines = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(line));
        let said = lines
            .next()
            .unwrap_or_else(|| panic!("{name}: the comparison doesn't say it got no answer"));
        assert!(
            lines.next().is_none(),
            "{name}: the comparison error appeared twice"
        );
        let middle = |e: &ElementInfo| e.rect[1] + e.rect[3] / 2.;
        assert!(
            said.rect[0] + said.rect[2] <= retry.rect[0]
                && (middle(&said) - middle(&retry)).abs() <= said.rect[3] / 2.,
            "{name}: Try again {:?} isn't beside its line {:?}",
            retry.rect,
            said.rect
        );
        compared = true;
        break;
    }
    assert!(compared, "no update scene claims a comparison to check");
}

#[test]
fn a_command_that_can_t_be_pressed_keeps_its_look_under_the_pointer_and_takes_no_press() {
    // Use for a project… waits for the list of projects, and the label
    // editor's Save for a label other than the tool's own.
    for (name, id) in [
        ("catalog-all", "-action"),
        ("server-label", "-tools-draft-save"),
    ] {
        let mut rt = scene(name, SIZE);
        flat(&mut rt, id, Weight::Preparing, FORM);
        let rest = command(&mut rt, id);
        assert!(
            rest.disabled && !rest.focusable,
            "{name}: {id} can be pressed"
        );
        let [x, y, w, h] = rest.rect;
        let (cx, cy) = (x + w / 2., y + h / 2.);
        rt.pointer_move(cx, cy);
        settle(&mut rt, FEEDBACK_FRAMES);
        let over = command(&mut rt, id);
        assert_eq!(
            over.effective_fill, rest.effective_fill,
            "{name}: {id} lit up under the pointer"
        );
        assert_eq!(over.rect, rest.rect, "{name}: {id} moved under the pointer");
        rt.pointer_down(cx, cy);
        settle(&mut rt, FEEDBACK_FRAMES);
        let held = command(&mut rt, id);
        assert_eq!(
            held.effective_fill, rest.effective_fill,
            "{name}: {id} darkened under a press"
        );
        assert!(held.disabled && !held.focused, "{name}: a press woke {id}");
        rt.pointer_up(cx, cy);
        settle(&mut rt, 3);
        // The click opened nothing: no project picker, and the label
        // editor stays as it was.
        let after = command(&mut rt, id);
        assert!(
            after.disabled && !after.focused,
            "{name}: {id} after a click"
        );
        assert_eq!(after.effective_fill, rest.effective_fill);
        assert!(
            rect_of(&rt, crate::ui::picker::PANEL).is_none(),
            "{name}: a click opened a picker"
        );
    }
}

/// The commands each window size must show whole once scrolled to: the
/// scene, the command and its height.
const IN_SIGHT: &[(&str, &str, f32)] = &[
    (
        "catalog-mcp-servers",
        crate::dialog::add_server::words::ENTRY,
        FORM,
    ),
    ("catalog-offline", "catalog-try-again", FORM),
    ("skill-new", "-action", FORM),
    ("catalog-signin", "-sign-in-again", FORM),
    ("catalog-signin-long", "-sign-in-again", FORM),
    ("skill-update", "-review-update", FORM),
    ("skill-update", "-remove", FORM),
    ("skill-remove", "-remove-confirm", FORM),
    ("skill-remove", "-remove-close", FORM),
    ("catalog-remove-long", "-remove-confirm", FORM),
    ("catalog-remove-long", "-remove-close", FORM),
    ("server-tools", "-review", COMPACT),
    ("server-tools-open", "-change-label", COMPACT),
    ("server-tools-long", "-tools-draft-approve", FORM),
    ("server-review", "-tools-draft-cancel", FORM),
    ("server-review", "-tools-draft-approve", FORM),
    ("server-label", "-tools-draft-save", FORM),
    ("catalog-package-failed", "catalog-review-retry", COMPACT),
    ("catalog-package-lost", super::review::ACT, FORM),
];

#[test]
fn every_command_stays_whole_in_sight_at_each_window_size() {
    for size in SIZES {
        for (name, id, height) in IN_SIGHT {
            let mut rt = scene(name, size);
            assert_in_sight(&mut rt, name, size, id, *height);
        }
    }
}

#[test]
fn a_long_name_gives_way_inside_the_removal_s_answer_which_still_says_it_whole() {
    for size in SIZES {
        let mut rt = scene("catalog-remove-long", size);
        reveal(&mut rt, "-remove-confirm");
        let button = command(&mut rt, "-remove-confirm");
        let words = words_of(&rt, "-remove-confirm");
        assert!(words.text_cut, "{size:?}: the long name didn't give way");
        let label = button.label.clone().unwrap_or_default();
        assert_eq!(
            Some(&label),
            words.text.as_ref(),
            "{size:?}: the words drawn aren't the words said"
        );
        assert!(
            label.starts_with("Remove from ") && label.len() > 60,
            "{size:?}: the spoken label {label:?} lost the long name"
        );
        assert_in_sight(
            &mut rt,
            "catalog-remove-long",
            size,
            "-remove-confirm",
            FORM,
        );
    }
}

#[test]
fn a_click_on_remove_opens_the_removal_with_the_keyboard_on_its_close() {
    let mut rt = scene("skill-used", SIZE);
    reveal(&mut rt, "-remove");
    let remove = command(&mut rt, "-remove");
    assert_eq!(remove.rect[3], FORM);
    click(&mut rt, remove.rect);
    let close = command(&mut rt, "-remove-close");
    assert_eq!(close.rect[3], FORM);
    for _ in 0..60 {
        if command(&mut rt, "-remove-close").focused {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(
        command(&mut rt, "-remove-close").focused,
        "the removal's Close doesn't hold the keyboard"
    );
}

#[test]
fn space_on_change_label_opens_the_editor_on_the_tool_s_row() {
    let mut rt = scene("server-tools-open", SIZE);
    let change = command(&mut rt, "-change-label");
    assert_eq!(change.rect[3], COMPACT);
    let key = change.key.clone().expect("Change label… has a key");
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(&mut rt, 2);
    assert!(command(&mut rt, "-change-label").focused);
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    let save = command(&mut rt, "-tools-draft-save");
    assert_eq!(save.rect[3], FORM, "the editor's Save");
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.role == "radiogroup"),
        "the editor's labels aren't drawn"
    );
}
