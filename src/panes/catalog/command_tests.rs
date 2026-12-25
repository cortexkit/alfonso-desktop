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

use std::cell::RefCell;

use alfonso_core::panes::catalog::review::Answered;
use alfonso_core::wire::projects::review as wire;
use rune::{AppSpec, Color, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::json;
use subc_client_rs::CallError;

use crate::dialog::Dialog;
use crate::screen_tests::buttons::{
    COMPACT, FEEDBACK_FRAMES, FORM, assert_flat, command, scene, words_of,
};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::catalog_reads::reviews::HERE;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};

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
            Some((key, e.label.unwrap_or_default()))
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
    // Sign in again is the main command while the sign-in was refused, and
    // a plain one while the connection only answers badly.
    let mut rt = scene("catalog-signin", SIZE);
    flat(&mut rt, "-sign-in-again", Weight::Primary, FORM);
    let mut rt = scene("catalog-degraded", SIZE);
    flat(&mut rt, "-sign-in-again", Weight::Plain, FORM);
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
                "Review\u{2026}" => Weight::Primary,
                "Turn off" | "Change label\u{2026}" => Weight::Plain,
                other => panic!("{name}: a tool command {other:?} this check doesn't know"),
            };
            flat(&mut rt, &key, weight, COMPACT);
            seen.push(words);
        }
    }
    for words in ["Review\u{2026}", "Turn off", "Change label\u{2026}"] {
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
        let mut claims = false;
        rt.update(|s, _| claims = comparison_unanswered(s));
        if !claims {
            continue;
        }
        settle(&mut rt, 3);
        let line = alfonso_core::panes::catalog::review::COMPARE_FAILED;
        flat(&mut rt, "catalog-review-retry", Weight::Plain, COMPACT);
        // It stands beside the words that say why, not under them.
        let retry = command(&mut rt, "catalog-review-retry");
        let said = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(line))
            .unwrap_or_else(|| panic!("{name}: the comparison doesn't say it got no answer"));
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

// ---- Pictures for crates/design-check

/// One command to picture: the board and state design-check files it
/// under, the scene it is drawn in, the command, how the shared button
/// draws it (emphasis, height, and whether it can be pressed), and where
/// the pointer is.
struct Picture {
    board: &'static str,
    state: &'static str,
    scene: &'static str,
    id: &'static str,
    look: (Weight, Size, bool),
    pointer: Pointer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pointer {
    Away,
    Over,
    Pressed,
}

/// How the shared button draws a command: emphasis, height, and whether it
/// can be pressed.
const PLAIN_FORM: (Weight, Size, bool) = (Weight::Plain, Size::Form, true);
const PLAIN_ROW: (Weight, Size, bool) = (Weight::Plain, Size::Compact, true);
const PRIMARY_FORM: (Weight, Size, bool) = (Weight::Primary, Size::Form, true);
const PRIMARY_ROW: (Weight, Size, bool) = (Weight::Primary, Size::Compact, true);
const DANGER_FORM: (Weight, Size, bool) = (Weight::PlainDanger, Size::Form, true);
const WAITING_FORM: (Weight, Size, bool) = (Weight::Primary, Size::Form, false);

const ENTRY: &str = crate::dialog::add_server::words::ENTRY;
const OPEN_FILE: &str = crate::dialog::add_server::keys::OPEN_FILE;

const PICTURES: &[Picture] = &[
    picture(
        ("catalog", "review-lost-pressed"),
        "catalog-package-lost",
        super::review::ACT,
        PLAIN_FORM,
        Pointer::Pressed,
    ),
    picture(
        ("catalog", "add-server-rest"),
        "catalog-mcp-servers",
        ENTRY,
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "add-server-hover"),
        "catalog-mcp-servers",
        ENTRY,
        PLAIN_FORM,
        Pointer::Over,
    ),
    picture(
        ("catalog", "add-server-pressed"),
        "catalog-mcp-servers",
        ENTRY,
        PLAIN_FORM,
        Pointer::Pressed,
    ),
    picture(
        ("catalog", "try-again-rest"),
        "catalog-offline",
        "catalog-try-again",
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "install-rest"),
        "skill-new",
        "-action",
        PRIMARY_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "install-hover"),
        "skill-new",
        "-action",
        PRIMARY_FORM,
        Pointer::Over,
    ),
    picture(
        ("catalog", "install-pressed"),
        "skill-new",
        "-action",
        PRIMARY_FORM,
        Pointer::Pressed,
    ),
    picture(
        ("catalog", "use-for-project-disabled"),
        "catalog-all",
        "-action",
        WAITING_FORM,
        Pointer::Pressed,
    ),
    picture(
        ("catalog", "sign-in-again-rest"),
        "catalog-signin",
        "-sign-in-again",
        PRIMARY_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "sign-in-again-plain-rest"),
        "catalog-degraded",
        "-sign-in-again",
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "review-update-rest"),
        "skill-update",
        "-review-update",
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "remove-rest"),
        "skill-update",
        "-remove",
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "remove-confirm-rest"),
        "skill-remove",
        "-remove-confirm",
        DANGER_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "remove-confirm-pressed"),
        "skill-remove",
        "-remove-confirm",
        DANGER_FORM,
        Pointer::Pressed,
    ),
    picture(
        ("catalog", "remove-close-rest"),
        "skill-remove",
        "-remove-close",
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "remove-long-rest"),
        "catalog-remove-long",
        "-remove-confirm",
        DANGER_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "tool-review-rest"),
        "server-tools",
        "-review",
        PRIMARY_ROW,
        Pointer::Away,
    ),
    picture(
        ("catalog", "tool-review-hover"),
        "server-tools",
        "-review",
        PRIMARY_ROW,
        Pointer::Over,
    ),
    picture(
        ("catalog", "tool-change-label-rest"),
        "server-tools-open",
        "-change-label",
        PLAIN_ROW,
        Pointer::Away,
    ),
    picture(
        ("catalog", "draft-cancel-rest"),
        "server-review",
        "-tools-draft-cancel",
        PLAIN_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "draft-approve-rest"),
        "server-review",
        "-tools-draft-approve",
        PRIMARY_FORM,
        Pointer::Away,
    ),
    picture(
        ("catalog", "draft-save-disabled"),
        "server-label",
        "-tools-draft-save",
        WAITING_FORM,
        Pointer::Over,
    ),
    picture(
        ("catalog", "review-retry-rest"),
        "catalog-package-failed",
        "catalog-review-retry",
        PLAIN_ROW,
        Pointer::Away,
    ),
    picture(
        ("add-server", "open-file-rest"),
        "add-server-http",
        OPEN_FILE,
        PLAIN_ROW,
        Pointer::Away,
    ),
    picture(
        ("add-server", "open-file-pressed"),
        "add-server-http",
        OPEN_FILE,
        PLAIN_ROW,
        Pointer::Pressed,
    ),
];

const fn picture(
    (board, state): (&'static str, &'static str),
    scene: &'static str,
    id: &'static str,
    look: (Weight, Size, bool),
    pointer: Pointer,
) -> Picture {
    Picture {
        board,
        state,
        scene,
        id,
        look,
        pointer,
    }
}

/// Room left round a command in its picture, in points.
const MARGIN: f32 = 4.;

/// What the shared button's own window draws: the words, emphasis and
/// height, whether it can be pressed, the ground it stands on, where it
/// stands and the window's size.
struct Shared {
    words: String,
    weight: Weight,
    size: Size,
    enabled: bool,
    ground: Color,
    at: [f32; 2],
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

/// The shared button alone on its ground, as [`SHARED`] names it.
fn shared_view(s: &App, _: &mut rune::Cx<App>) -> El {
    SHARED.with_borrow(|shared| {
        let shared = shared.as_ref().expect("a shared button to draw");
        col().w_full().h_full().fill(shared.ground).child(
            action::button(
                &s.palette,
                &shared.words,
                shared.weight,
                shared.size,
                shared.enabled,
            )
            .absolute(shared.at[0], shared.at[1]),
        )
    })
}

/// The fill of the nearest solid ancestor of the element at `at`, which
/// stands round the command's corners.
fn ground_of(elements: &[ElementInfo], mut at: usize, fallback: Color) -> Color {
    while let Some(parent) = elements[at].parent {
        let fill = elements[parent].fill;
        if fill.a >= 1. {
            return fill;
        }
        at = parent;
    }
    fallback
}

/// The pixels of `rgba`, `width` pixels wide, inside `[x, y, w, h]`.
fn crop(rgba: &[u8], width: usize, [x, y, w, h]: [usize; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = (row * width + x) * 4;
        out.extend_from_slice(&rgba[start..start + w * 4]);
    }
    out
}

/// Moves the pointer onto the middle of `rect`, and holds it down there for
/// `Pointer::Pressed`, letting the fill ease in.
fn point(rt: &mut Runtime<App>, pointer: Pointer, [x, y, w, h]: [f32; 4]) {
    let (cx, cy) = (x + w / 2., y + h / 2.);
    if pointer != Pointer::Away {
        rt.pointer_move(cx, cy);
        settle(rt, FEEDBACK_FRAMES);
    }
    if pointer == Pointer::Pressed {
        rt.pointer_down(cx, cy);
        settle(rt, FEEDBACK_FRAMES);
    }
}

/// The boxes design-check compares: the command and its words, measured
/// from the picture's corner at `origin`.
fn boxes(button: &ElementInfo, words: &ElementInfo, origin: [f32; 2]) -> serde_json::Value {
    let place = |id: &str, [x, y, w, h]: [f32; 4], text: bool| json!({ "id": id, "x": x - origin[0], "y": y - origin[1], "w": w, "h": h, "text": text });
    json!([
        place("command", button.rect, false),
        place("words", words.visible, true),
    ])
}

/// Writes `rgba`, `size` pixels, and its frame for design-check under
/// `dir/<board>/<state>`.
fn write(
    dir: &std::path::Path,
    one: &Picture,
    size: [usize; 2],
    rgba: &[u8],
    boxes: serde_json::Value,
) {
    let folder = dir.join(one.board);
    std::fs::create_dir_all(&folder).unwrap();
    rune::render::write_png(
        &folder.join(format!("{}.png", one.state)),
        size[0] as u32,
        size[1] as u32,
        rgba,
    )
    .unwrap();
    let frame = json!({
        "board": one.board,
        "state": one.state,
        "width": size[0],
        "height": size[1],
        "scale": 1,
        "boxes": boxes,
    });
    std::fs::write(
        folder.join(format!("{}.json", one.state)),
        serde_json::to_vec_pretty(&frame).unwrap(),
    )
    .unwrap();
}

/// Draws each command of [`PICTURES`] where the app draws it, and the
/// shared button alone with the same words, emphasis, height and state on
/// the same ground at the same place within a pixel, and writes both crops
/// with the command's and its words' exact boxes for `crates/design-check`:
/// the app's under `$CATALOG_COMMANDS_OUT/native`, the shared button's
/// under `$CATALOG_COMMANDS_OUT/reference`. Run by hand, on a computer
/// with a graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_command_beside_the_shared_button() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("CATALOG_COMMANDS_OUT").expect("CATALOG_COMMANDS_OUT names a folder"),
    );
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(width as u32, height as u32);
    for one in PICTURES {
        let (weight, size, enabled) = one.look;
        let mut rt = scene(one.scene, SIZE);
        reveal(&mut rt, one.id);
        let rest = command(&mut rt, one.id);
        point(&mut rt, one.pointer, rest.rect);
        let button = command(&mut rt, one.id);
        assert_eq!(
            button.disabled, !enabled,
            "{}: {} can be pressed {}",
            one.state, one.id, !button.disabled
        );
        let words = words_of(&rt, one.id);
        let elements = rt.elements();
        let at = elements
            .iter()
            .position(|e| e.key == button.key && !e.exiting)
            .unwrap();
        let ground = ground_of(&elements, at, rt.state.palette.sheet);
        let [x, y, w, h] = button.rect;
        let left = (x - MARGIN).floor().max(0.);
        let top = (y - MARGIN).floor().max(0.);
        let room = [
            ((x + w + MARGIN).ceil() - left) as usize,
            ((y + h + MARGIN).ceil() - top) as usize,
        ];
        let rgba = pictures.capture(&mut rt);
        let native = crop(
            &rgba,
            width,
            [left as usize, top as usize, room[0], room[1]],
        );
        write(
            &dir.join("native"),
            one,
            room,
            &native,
            boxes(&button, &words, [left, top]),
        );

        // The shared button alone, at the same place within the picture.
        let label = button.label.clone().unwrap_or_default();
        SHARED.with_borrow_mut(|shared| {
            *shared = Some(Shared {
                words: label,
                weight,
                size,
                enabled,
                ground,
                at: [x - left, y - top],
            });
        });
        let spec = AppSpec {
            families: ("System Font, Segoe UI, Inter", "ui-monospace"),
            ..AppSpec::new("shared button", SIZE, App::default, shared_view)
        };
        let mut alone = rune::App::new(spec).headless_runtime(SIZE, Env::new(false, 1.));
        let palette = *rt.state.palette;
        alone.update(move |s, _| *s.palette = palette);
        settle(&mut alone, 3);
        let shared = alone
            .elements()
            .into_iter()
            .find(|e| e.role == "button" && !e.exiting)
            .expect("the shared button is drawn");
        point(&mut alone, one.pointer, shared.rect);
        let elements = alone.elements();
        let at = elements
            .iter()
            .position(|e| e.role == "button" && !e.exiting)
            .unwrap();
        let shared = elements[at].clone();
        let shared_words = elements
            .iter()
            .find(|e| e.parent == Some(at) && e.text.is_some())
            .expect("the shared button draws its words")
            .clone();
        let rgba = pictures.capture(&mut alone);
        let reference = crop(&rgba, width, [0, 0, room[0], room[1]]);
        write(
            &dir.join("reference"),
            one,
            room,
            &reference,
            boxes(&shared, &shared_words, [0., 0.]),
        );
    }
}
