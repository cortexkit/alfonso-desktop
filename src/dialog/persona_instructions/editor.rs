//! The Persona instructions and Advanced template show the same editable text.
//!
//! The text field holds the whole template. Template tags are coloured apart
//! from the words they hold, so a condition Insert wrote reads as ordinary
//! template text the person can go on editing. Instructions the app doesn't
//! know (a copy's, or an edit's before its read) show a dash, and nothing here
//! changes them.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::draft::Field;
use alfonso_core::panes::persona_template::condition::{
    INSERT_CONDITION, INSERT_VALUE, INSTRUCTIONS, PREVIEW, TEMPLATE_INPUTS, preview_title, tags,
};
use rune::{Color, El, Span, TextStyle, Tx, auto_grow, col, row, text, text_input};
use rune_kit::syntax::Syntax;

use super::{condition, editor_on_top, field_key, key};
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::dialog::{BODY_TAB, persona_insert, persona_preview};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S4, S16};
use crate::ui::{REGULAR, SEMIBOLD};

/// The size of the question and of the instructions' words, and of the
/// note under them.
const TEXT_SIZE: f32 = 14.;
const NOTE_SIZE: f32 = 12.5;
const HEADING_STYLE: TextStyle = TextStyle::new(TEXT_SIZE, SEMIBOLD).lh(18.);
/// The room between the buttons beside the question.
const BUTTON_GAP: f32 = 9.;
/// The text field: the room above it, its height, the room inside its
/// edge, and its words, one template line to a line.
const FIELD_HEIGHT: f32 = 154.;
const FIELD_INSET_X: f32 = 12.;
const FIELD_INSET_Y: f32 = 9.;
const FIELD_LINE: f32 = 18.;
const FIELD_STYLE: TextStyle = TextStyle::new(TEXT_SIZE, REGULAR).lh(FIELD_LINE);
/// The text field shows this many lines, then scrolls.
const FIELD_LINES: usize = ((FIELD_HEIGHT - 2. - 2. * FIELD_INSET_Y) / FIELD_LINE) as usize;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(16.);

/// The colour template tags take in the text field: the kit's colour for
/// a keyword in code, which template tags are.
fn tag_ink(s: &InWindow) -> Color {
    crate::palette::syntax_theme(&s.kit).color(Syntax::Keyword)
}

/// Template controls live on Advanced so ordinary instructions stay uncluttered.
pub(crate) fn tab(s: &InWindow, opened: &Editor) -> El {
    let p = &s.palette;
    let token = opened.token();
    let rules = &opened.instructions.rules;
    let editable = rules.editable();
    let buttons = row()
        .gap(BUTTON_GAP)
        .child(button(
            s,
            token,
            "insert-value",
            INSERT_VALUE,
            editable,
            open_value,
        ))
        .child(button(
            s,
            token,
            "insert-condition",
            INSERT_CONDITION,
            editable,
            condition::open,
        ))
        .child(button(
            s,
            token,
            "template-inputs",
            TEMPLATE_INPUTS,
            true,
            open_inputs,
        ))
        .child(button(
            s,
            token,
            "preview",
            PREVIEW,
            rules.known(),
            open_preview,
        ));
    col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .child(
            text("Instruction template")
                .font(HEADING_STYLE)
                .color(p.ink)
                .a11y_hidden(),
        )
        .child(buttons)
        .child(field(s, opened, true))
        .children(crate::dialog::persona_editor::problem_at(
            s, opened, "prompt",
        ))
}

pub(in crate::dialog) fn plain(s: &InWindow, opened: &Editor) -> El {
    let has_commands = !tags(&opened.instructions.edit.text).is_empty();
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            text(INSTRUCTIONS)
                .font(HEADING_STYLE)
                .color(s.palette.ink)
                .a11y_hidden(),
        )
        .child(field(s, opened, false))
        .children(has_commands.then(|| {
            text("This text has template commands. Advanced explains them.")
                .font(NOTE)
                .color(s.palette.ink_3)
                .wrap()
        }))
}

/// A button of the tab, pressing `act` for opening `token` when `enabled`.
fn button(
    s: &InWindow,
    token: OpeningToken,
    control: &str,
    words: &str,
    enabled: bool,
    act: fn(&mut App, WindowId, OpeningToken, &mut Tx),
) -> El {
    let window = s.id();
    let button = action::button(&s.palette, words, Weight::Plain, Size::Form, enabled)
        .key(key(token, control))
        .tab_index(BODY_TAB);
    if enabled {
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            act(s, window, token, tx)
        })
    } else {
        button
    }
}

/// The instructions' box: white with a hairline, as text to write in reads.
fn field_box(s: &InWindow) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .px(FIELD_INSET_X)
        .py(FIELD_INSET_Y)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
}

/// The text field holding the whole template, or, while the instructions
/// aren't known, where their read stands.
fn field(s: &InWindow, opened: &Editor, template: bool) -> El {
    let p = &s.palette;
    let token = opened.token();
    let window = s.id();
    let instructions = &opened.instructions;
    if !instructions.rules.known() {
        return field_box(s).children(crate::dialog::persona_editor::unread(s, opened));
    }
    let ink = tag_ink(s);
    let command_tags = if template {
        tags(&instructions.edit.text)
    } else {
        Vec::new()
    };
    let mut marks: Vec<Span> = command_tags
        .into_iter()
        .map(|range| Span::new(range.start, range.end).color(ink))
        .collect();
    // The field paints its selection itself, focused or not, so the text
    // the person selected stays in sight while the keyboard moves on to
    // Insert condition…, which acts on it.
    let (start, end) = instructions.edit.range();
    if start < end {
        marks.push(Span::new(start, end).bg(p.text_selection, 0.));
    }
    let input = text_input(&instructions.edit, FIELD_STYLE)
        .key(field_key(token))
        .label(if template {
            "Instruction template"
        } else {
            INSTRUCTIONS
        })
        .color(p.ink)
        .caret(p.ink, Color::TRANSPARENT)
        .return_inserts_newline(true)
        .spans(marks)
        .w_full()
        .min_w(0.)
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(move |s| {
                held_mut(s, window, token).map(|editor| &mut editor.instructions.edit)
            })
        })
        .on_input_change(move |s: &mut App, _: &mut Tx| edited(s, window, token));
    let input = if instructions.rules.editable() {
        input
    } else {
        input.read_only(true)
    };
    field_box(s)
        .focus_visible_within_ring(2., 0., p.control_ring)
        .role("textbox")
        .child(auto_grow(input, FIELD_LINES, FIELD_LINES))
}

// --- What the presses do ----------------------------------------------------------

/// The text field of opening `token` changed: the instructions take what
/// it holds now. A change that reaches an editor opened again since takes
/// nothing: its field's editor was a throwaway one.
fn edited(s: &mut App, window: WindowId, token: OpeningToken) {
    let Some(editor) = held_mut(s, window, token) else {
        return;
    };
    let instructions = &mut editor.instructions;
    let typed = instructions.edit.text.clone();
    instructions.rules.set_text(&typed);
}

/// Opens Insert value over the editor of opening `token`, when it is on
/// top and its instructions may change.
fn open_value(s: &mut App, window: WindowId, token: OpeningToken, _: &mut Tx) {
    persona_insert::open_value(s, window, token, key(token, "insert-value"));
}

/// Opens the preview of the instructions over the editor of opening
/// `token`, when it is on top and its instructions are known.
fn open_preview(s: &mut App, window: WindowId, token: OpeningToken, _: &mut Tx) {
    let Some(editor) = editor_on_top(s, window, token) else {
        return;
    };
    if !editor.instructions.rules.known() {
        return;
    }
    let typed = editor
        .draft()
        .text(Field::Title)
        .filter(|title| !title.trim().is_empty());
    let title = preview_title(
        typed
            .or(editor.instructions.title.as_deref())
            .unwrap_or_default(),
    );
    persona_preview::open(s, window, token, title, key(token, "preview"));
}

/// Opens the list of template inputs over the editor of opening `token`,
/// when it is on top.
fn open_inputs(s: &mut App, window: WindowId, token: OpeningToken, _: &mut Tx) {
    persona_insert::open_inputs(s, window, token, key(token, "template-inputs"));
}

/// The keyboard to the text field of opening `token`, with the caret at
/// byte `caret`, for the main button of a dialog that inserted text.
pub(in crate::dialog) fn caret_to(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    caret: usize,
) {
    if let Some(editor) = held_mut(s, window, token) {
        let instructions = &mut editor.instructions;
        if let Some(text) = instructions.rules.text() {
            instructions.edit = rune::TextEdit::new(text);
            instructions.edit.set_caret(caret.min(text.len()));
        }
    }
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

/// Hands the text field's change to the editor as a change made while
/// opening `token` was drawn would arrive.
#[cfg(test)]
pub(super) fn edited_as_drawn(s: &mut App, window: WindowId, token: OpeningToken) {
    edited(s, window, token);
}

/// Presses Insert value…, Preview… or Template inputs… as drawn for
/// opening `token`.
#[cfg(test)]
pub(super) fn open_value_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    open_value(s, window, token, tx);
}

#[cfg(test)]
pub(super) fn open_preview_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    tx: &mut Tx,
) {
    open_preview(s, window, token, tx);
}

#[cfg(test)]
pub(super) fn open_inputs_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    tx: &mut Tx,
) {
    open_inputs(s, window, token, tx);
}
