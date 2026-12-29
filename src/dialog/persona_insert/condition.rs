//! Insert condition on what the last preview served besides the author's
//! options: the model, its provider and effort, a tool, a server or a
//! module. Each row tests one input; with several, all or any must hold.
//! A value is typed; a tool, server or module is picked from those the
//! preview's context served, and testing it doesn't add it. Insert wraps
//! the selected text in ordinary template text (core's
//! `persona_template::vocabulary::Rows`) and closes; Cancel changes
//! nothing. Picking one of the author's options in a row's first picker
//! moves to the condition on options (`persona_instructions::condition`).

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::condition::{
    ADD_CONDITION, CANCEL, CONDITION_TITLE, INSERT,
};
use alfonso_core::panes::persona_template::options::Options;
use alfonso_core::panes::persona_template::vocabulary::{
    ALL_MATCH, ANY_MATCHES, INCLUDE_SELECTED_WHEN, INPUT, IS, IS_AVAILABLE, IS_NOT,
    IS_NOT_AVAILABLE, Input, NAME, REMOVE, Rows, Served, TEST, TOOL_NOTE, VALUE, key_words,
};
use alfonso_core::spoken;
use rune::{El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text_input};
use rune_kit::syntax::Syntax;

use super::{
    BODY, BUTTON_MAX, FIELD_HEIGHT, Form, Opened as Dialog, covered_editor, editor_under,
    last_line_selected, on_top, picker, scene_editor, words,
};
use crate::dialog::persona_editor::{Opened as Editor, Step, held_mut};
use crate::dialog::persona_instructions::{caret_to, condition as options_condition};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, SEMIBOLD, icon};

/// The dialog's width: 660 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
pub(in crate::dialog) const WIDTH: f32 = 708.;
/// The body's height and insets.
const BODY_HEIGHT: f32 = 334.;
const INSET: f32 = 22.;
/// The line over the rows, beside how they combine.
const HEAD_ABOVE: f32 = 15.;
const HEAD_WORDS_ABOVE: f32 = 9.3;
const HEADING_SIZE: f32 = 14.;
const HEADING: TextStyle = TextStyle::new(HEADING_SIZE, SEMIBOLD).lh(18.);
const COMBINE_WIDTH: f32 = 122.;
const COMBINE_ABOVE: f32 = 3.5;
/// The rows: the room above them and between them, and their pickers'
/// widths. A value's row: the input, the test and the typed value; a
/// presence row: the kind, the name and the test.
const ROWS_ABOVE: f32 = 10.;
const ROW_GAP: f32 = 9.;
const PICKER_GAP: f32 = 10.;
const INPUT_WIDTH: f32 = 183.;
const TEST_WIDTH: f32 = 82.;
const KIND_WIDTH: f32 = 122.;
const NAME_WIDTH: f32 = 275.;
const REMOVE_ROOM: f32 = 11.;
const REMOVE_SIZE: f32 = 24.;
const REMOVE_GLYPH: f32 = 14.;
/// The note under a tool's row, and the button under the rows.
const NOTE_ABOVE: f32 = 18.3;
const NOTE_SIZE: f32 = 12.5;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(16.);
const ADD_ABOVE_ROWS: f32 = 11.;
const ADD_ABOVE_NOTE: f32 = 21.7;
/// The room the rows take before the rule over the template text, which stands
/// in the same place however many rows there are.
const CHOOSING_HEIGHT: f32 = 221.;
const CODE_ABOVE: f32 = 10.8;
const CODE_SIZE: f32 = 12.5;
const CODE: TextStyle = TextStyle::new(CODE_SIZE, REGULAR).lh(18.);

/// The dialog as it is open: for which opening of the editor, its form,
/// and each row's value field.
pub(in crate::dialog) struct Opened {
    token: OpeningToken,
    form: Rows,
    /// The rows as the dialog opened.
    began: Rows,
    edits: Vec<TextEdit>,
}

impl Opened {
    pub(super) fn holds_changes(&self) -> bool {
        self.form != self.began
    }
}

/// The key of control `control` of opening `token`'s dialog.
pub(super) fn key(token: OpeningToken, control: &str) -> String {
    format!("persona-rows-{}-{control}", token.0)
}

/// The key of control `control` of row `at`.
fn row_key(token: OpeningToken, at: usize, control: &str) -> String {
    key(token, &format!("{at}-{control}"))
}

/// The dialog of opening `token`, when it is the dialog open on top of
/// window `window`.
fn dialog_mut(s: &mut App, window: WindowId, token: OpeningToken) -> Option<&mut Opened> {
    match on_top(s, window)?.form.as_mut() {
        Some(Form::Rows(opened)) if opened.token == token => Some(&mut **opened),
        _ => None,
    }
}

/// The form for the editor `editor`'s selection, with `input` in its
/// first row when given.
fn form_for(editor: &Editor, input: Option<Input>) -> Option<Rows> {
    let served = editor.served.as_ref()?;
    let instructions = &editor.instructions;
    let mut form = Rows::new(
        &instructions.rules,
        served,
        &editor.options,
        instructions.selection(),
    )?;
    if let Some(input) = input {
        form.set_input(0, input);
    }
    Some(form)
}

fn opened(token: OpeningToken, form: Rows) -> Opened {
    let edits = form
        .rows()
        .iter()
        .map(|row| TextEdit::new(&row.value))
        .collect();
    Opened {
        token,
        began: form.clone(),
        form,
        edits,
    }
}

/// Opens Insert condition on served inputs over the editor of opening
/// `token` in window `window`, on the text selected in its instructions,
/// when that editor is on top and something served can be tested.
/// Returns whether it opened. Closing it gives the keyboard back to
/// `back`.
pub(in crate::dialog) fn open(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    back: String,
) -> bool {
    let Some(editor) = super::editor_on_top(s, window, token) else {
        return false;
    };
    if !editor.instructions.rules.editable() {
        return false;
    }
    let form = if super::needs_inputs(s) {
        None
    } else if let Some(form) = form_for(editor, None) {
        Some(Form::Rows(Box::new(opened(token, form))))
    } else {
        return false;
    };
    let step = Step::new(CONDITION_TITLE, WIDTH);
    super::cover(
        s,
        window,
        token,
        Dialog {
            step,
            form,
            condition: None,
            read: None,
        },
        back,
    );
    true
}

pub(super) fn loaded(editor: &Editor) -> Option<Form> {
    let rows = form_for(editor, None)?;
    Some(Form::Rows(Box::new(opened(editor.token(), rows))))
}

/// Turns the condition on options open over the editor of opening `token`
/// into this one, with `input` in its first row: a pick of a served input
/// in its option picker.
pub(in crate::dialog) fn switch_to(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    input: Input,
) {
    let Some(form) = covered_editor(s, window, token).and_then(|e| form_for(e, Some(input))) else {
        return;
    };
    let Some(dialog) = on_top(s, window) else {
        return;
    };
    if dialog
        .condition
        .as_ref()
        .map(options_condition::Opened::token)
        != Some(token)
    {
        return;
    }
    *dialog = Dialog::with(
        Step::new(CONDITION_TITLE, WIDTH),
        Form::Rows(Box::new(opened(token, form))),
    );
}

/// What a value's input is called in its picker: "Model · Provider".
fn value_words(served: &Served, options: &Options, path: &str) -> Option<String> {
    let offer = served
        .compared(options)
        .into_iter()
        .find(|offer| offer.path == path)?;
    let group = served
        .groups()
        .into_iter()
        .find(|group| group.id == offer.group)
        .map_or(offer.group.clone(), |group| group.title);
    // "Model · ID", not "Model · Model ID": a title that starts with its
    // group's title and goes on with a name of its own drops the repeat.
    let title = offer
        .title
        .strip_prefix(&format!("{group} "))
        .filter(|rest| rest.starts_with(char::is_uppercase))
        .unwrap_or(&offer.title);
    Some(format!("{group} \u{b7} {title}"))
}

/// What a tool, server or module is called in its picker: "Web search
/// · web_search".
fn name_words(key: &str) -> String {
    format!("{} \u{b7} {key}", key_words(key))
}

/// The inputs a row's first picker offers, as words and what picking each
/// does: the author's options (which move to the condition on options),
/// then the served values, then the served kinds of presence test.
pub(in crate::dialog) fn inputs(editor: &Editor) -> Vec<(String, Pick)> {
    let mut offered = Vec::new();
    for option in editor.options.own().unwrap_or_default() {
        if !option.values.is_empty() {
            offered.push((option.title.clone(), Pick::Option(option.id.clone())));
        }
    }
    let Some(served) = editor.served.as_ref() else {
        return offered;
    };
    for offer in served.compared(&editor.options) {
        if let Some(words) = value_words(served, &editor.options, &offer.path) {
            offered.push((words, Pick::Input(Input::Value(offer.path))));
        }
    }
    for kind in served.kinds() {
        let Some(key) = kind.keys.first().cloned() else {
            continue;
        };
        offered.push((
            kind.title,
            Pick::Input(Input::Presence {
                parent: kind.parent,
                key,
            }),
        ));
    }
    offered
}

/// What a pick in a row's first picker does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::dialog) enum Pick {
    /// Moves to the condition on this option of the author's.
    Option(String),
    /// Tests this served input.
    Input(Input),
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let token = opened.token;
    let form = &opened.form;
    let editor = editor_under(s, token);
    let served = editor.and_then(|editor| editor.served.as_ref());
    let options = editor.map(|editor| &editor.options);
    let several = form.rows().len() > 1;
    let combine = several.then(|| {
        picker(
            s,
            key(token, "combine"),
            ALL_MATCH,
            if form.any() { ANY_MATCHES } else { ALL_MATCH },
            move |s: &mut App, tx: &mut Tx| open_combine(s, token, tx),
        )
        .w(COMBINE_WIDTH)
    });
    let head = row()
        .w_full()
        .min_w(0.)
        .pt(HEAD_ABOVE)
        .h(HEAD_ABOVE + COMBINE_ABOVE + FIELD_HEIGHT)
        .items_start()
        .justify_between()
        .gap(S10)
        .child(
            row().min_w(0.).shrink().pt(HEAD_WORDS_ABOVE).child(
                words(INCLUDE_SELECTED_WHEN, HEADING, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
        )
        .children(combine.map(|picker| row().pt(COMBINE_ABOVE).child(picker)));
    let rows = col()
        .w_full()
        .min_w(0.)
        .pt(ROWS_ABOVE)
        .gap(ROW_GAP)
        .children(
            form.rows()
                .iter()
                .enumerate()
                .map(|(at, condition)| row_of(s, opened, at, &condition.input, several)),
        );
    let tool = form
        .rows()
        .iter()
        .any(|row| matches!(&row.input, Input::Presence { parent, .. } if parent == "tools"));
    let note = tool.then(|| {
        row()
            .w_full()
            .min_w(0.)
            .pt(NOTE_ABOVE)
            .child(words(TOOL_NOTE, NOTE, p.ink_3).min_w(0.).shrink().wrap())
    });
    let window = s.id();
    let add = row()
        .w_full()
        .min_w(0.)
        .pt(if tool { ADD_ABOVE_NOTE } else { ADD_ABOVE_ROWS })
        .child(crate::ui::pressable(
            action::button(p, ADD_CONDITION, Weight::Plain, Size::Form, true)
                .key(key(token, "add"))
                .tab_index(BODY_TAB),
            move |s: &mut App, _: &mut Tx| add(s, window, token),
        ));
    let text = editor.and_then(|editor| editor.instructions.rules.text());
    let snippet = match (served, options, text) {
        (Some(served), Some(options), Some(text)) => form.snippet(text, served, options),
        _ => None,
    };
    let ink = crate::palette::syntax_theme(&s.kit).color(Syntax::Keyword);
    let selected = form.selected();
    let code = snippet.iter().flat_map(|snippet| {
        snippet
            .split('\n')
            .map(|line| {
                // The selected words keep their ink; the template text
                // around them takes the tags' colour, as in the field.
                let color = if selected.contains(line) && !line.trim_start().starts_with("{%") {
                    p.ink
                } else {
                    ink
                };
                words(line.to_owned(), CODE, color)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere()
            })
            .collect::<Vec<_>>()
    });
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(cancel_button(s, token));
    foot.actions
        .push(insert_button(s, token, snippet.is_some()));
    Frame {
        width: WIDTH,
        label: CONDITION_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, CONDITION_TITLE),
        body: col()
            .key(key(token, "form"))
            .w_full()
            .min_w(0.)
            .h(BODY_HEIGHT)
            .px(INSET)
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .h(CHOOSING_HEIGHT)
                    .scroll(ScrollSpec::default())
                    .child(head)
                    .child(rows)
                    .children(note)
                    .child(add),
            )
            .child(el().w_full().h(1.).fill(p.rule))
            .child(
                col()
                    .key(key(token, "will-insert"))
                    .w_full()
                    .min_w(0.)
                    .pt(CODE_ABOVE)
                    .children(code),
            ),
        foot,
    }
}

/// Row `at`: for a value, its input, its test and the typed value; for a
/// presence test, its kind, the name and the test. With several rows,
/// each has a button that removes it.
fn row_of(s: &InWindow, opened: &Opened, at: usize, input: &Input, removable: bool) -> El {
    let p = &s.palette;
    let token = opened.token;
    let window = s.id();
    let editor = editor_under(s, token);
    let negated = opened.form.rows()[at].negated;
    let first = move |s: &mut App, tx: &mut Tx| open_inputs(s, token, at, tx);
    let test = move |s: &mut App, tx: &mut Tx| open_tests(s, token, at, tx);
    let line = row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .gap(PICKER_GAP);
    // What the condition looks at, which tells its Remove and its test from the
    // other rows'.
    let mut about = String::new();
    let line = match input {
        Input::Value(path) => {
            let shown = editor
                .and_then(|editor| value_words(editor.served.as_ref()?, &editor.options, path))
                .unwrap_or_else(|| path.clone());
            about.clone_from(&shown);
            line.child(picker(s, row_key(token, at, "input"), INPUT, &shown, first).w(INPUT_WIDTH))
                .child(
                    picker(
                        s,
                        row_key(token, at, "test"),
                        &format!("{TEST}, {about}"),
                        if negated { IS_NOT } else { IS },
                        test,
                    )
                    .w(TEST_WIDTH),
                )
                .child(value_field(s, opened, at).grow(1.).min_w(0.).shrink())
        }
        Input::Presence { parent, key } => {
            let kind = editor
                .and_then(|editor| editor.served.as_ref())
                .and_then(|served| {
                    served
                        .kinds()
                        .into_iter()
                        .find(|kind| kind.parent == *parent)
                })
                .map_or_else(|| parent.clone(), |kind| kind.title);
            let names = move |s: &mut App, tx: &mut Tx| open_names(s, token, at, tx);
            about = format!("{kind} {}", name_words(key));
            line.child(picker(s, row_key(token, at, "input"), INPUT, &kind, first).w(KIND_WIDTH))
                .child(
                    picker(s, row_key(token, at, "name"), NAME, &name_words(key), names)
                        .w(NAME_WIDTH),
                )
                .child(
                    picker(
                        s,
                        row_key(token, at, "test"),
                        &format!("{TEST}, {about}"),
                        if negated {
                            IS_NOT_AVAILABLE
                        } else {
                            IS_AVAILABLE
                        },
                        test,
                    )
                    .grow(1.)
                    .min_w(0.)
                    .shrink(),
                )
        }
    };
    let remove = removable.then(|| {
        crate::ui::pressable(
            row()
                .key(row_key(token, at, "remove"))
                .size(REMOVE_SIZE, REMOVE_SIZE)
                .ml(REMOVE_ROOM - PICKER_GAP)
                .center()
                .radius(RADIUS_CONTROL)
                .role("button")
                .label(spoken::about(REMOVE, &about, sentences::Language::English))
                .focusable(true)
                .tab_index(BODY_TAB)
                .cursor(rune::Cursor::Pointer)
                .focus_visible_within_ring(2., 0., p.control_ring)
                .child(icon(&icons::X, REMOVE_GLYPH, p.ink_3).a11y_hidden()),
            move |s: &mut App, _: &mut Tx| remove(s, window, token, at),
        )
    });
    line.children(remove)
}

/// The typed value of row `at`.
fn value_field(s: &InWindow, opened: &Opened, at: usize) -> El {
    let p = &s.palette;
    let token = opened.token;
    let window = s.id();
    row()
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(
            text_input(&opened.edits[at], BODY)
                .key(row_key(token, at, "value"))
                .label(VALUE)
                .single_line()
                .color(p.ink)
                .caret(p.ink, p.text_selection)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .no_focus_ring()
                .tab_index(BODY_TAB)
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(move |s| {
                        dialog_mut(s, window, token).and_then(|opened| opened.edits.get_mut(at))
                    })
                })
                .on_input_change(move |s: &mut App, _: &mut Tx| typed(s, window, token, at)),
        )
}

/// Cancel: closes the dialog, changing nothing.
fn cancel_button(s: &InWindow, token: OpeningToken) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, CANCEL, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, CANCEL, Weight::Plain, Size::Form, true)
                .key(key(token, "cancel"))
                .tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

/// Insert: waits while a condition is incomplete.
fn insert_button(s: &InWindow, token: OpeningToken, enabled: bool) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(p, INSERT, Weight::Primary, Size::Form, None, BUTTON_MAX);
    let button = action::button(p, INSERT, Weight::Primary, Size::Form, enabled)
        .key(key(token, "insert"))
        .tab_index(BODY_TAB);
    let button = if enabled {
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            insert(s, window, token, tx)
        })
    } else {
        button
    };
    FootAction::fixed(button, width)
}

// --- What the presses do ----------------------------------------------------------

/// One item of a row's menu: its words, whether it is the one picked, and
/// what picking it does.
type MenuItem = (String, bool, Box<dyn Fn(&mut App)>);

/// Shows a menu anchored at `anchor` in the dialog of opening `token`,
/// with `items` as (words, whether checked, what picking does).
fn show_menu(s: &mut App, tx: &mut Tx, anchor: String, label: &'static str, items: Vec<MenuItem>) {
    if items.is_empty() {
        return;
    }
    let checked = items.iter().position(|(_, checked, _)| *checked);
    let items = items
        .into_iter()
        .map(|(words, _, act)| {
            crate::menu::Item::action(words, move |s: &mut App, _: &mut Tx| act(s))
        })
        .collect::<Vec<_>>();
    crate::menu::Opened::new(anchor, label, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// The editor under the dialog of opening `token` and the dialog's form,
/// for a menu.
fn menu_inputs(s: &App, window: WindowId, token: OpeningToken) -> Option<(&Editor, &Rows)> {
    let form = match s.windows.get(window).dialog.as_ref() {
        Some(crate::dialog::Dialog::PersonaInsert(opened)) => match &opened.form {
            Some(Form::Rows(opened)) if opened.token == token => &opened.form,
            _ => return None,
        },
        _ => return None,
    };
    Some((covered_editor(s, window, token)?, form))
}

/// Opens row `at`'s first menu: the author's options, the served values
/// and the kinds of presence test.
fn open_inputs(s: &mut App, token: OpeningToken, at: usize, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((editor, form)) = menu_inputs(s, window, token) else {
        return;
    };
    let Some(current) = form.rows().get(at).map(|row| row.input.clone()) else {
        return;
    };
    let items = inputs(editor)
        .into_iter()
        .map(|(words, pick)| {
            let checked = match (&pick, &current) {
                (Pick::Input(Input::Value(a)), Input::Value(b)) => a == b,
                (
                    Pick::Input(Input::Presence { parent: a, .. }),
                    Input::Presence { parent: b, .. },
                ) => a == b,
                _ => false,
            };
            let act: Box<dyn Fn(&mut App)> =
                Box::new(move |s: &mut App| pick_input(s, window, token, at, pick.clone()));
            (words, checked, act)
        })
        .collect();
    show_menu(s, tx, row_key(token, at, "input"), INPUT, items);
}

/// Opens row `at`'s test menu: "is" or "is not", "is available" or "is
/// not available".
fn open_tests(s: &mut App, token: OpeningToken, at: usize, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((_, form)) = menu_inputs(s, window, token) else {
        return;
    };
    let Some(row) = form.rows().get(at) else {
        return;
    };
    let (yes, no) = match row.input {
        Input::Value(_) => (IS, IS_NOT),
        Input::Presence { .. } => (IS_AVAILABLE, IS_NOT_AVAILABLE),
    };
    let negated = row.negated;
    let items = [(yes, false), (no, true)]
        .into_iter()
        .map(|(words, negate)| {
            let act: Box<dyn Fn(&mut App)> =
                Box::new(move |s: &mut App| set_negated(s, window, token, at, negate));
            (words.to_owned(), negate == negated, act)
        })
        .collect();
    show_menu(s, tx, row_key(token, at, "test"), TEST, items);
}

/// Opens row `at`'s name menu: the tools, servers or modules of its kind
/// that the preview's context served.
fn open_names(s: &mut App, token: OpeningToken, at: usize, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((editor, form)) = menu_inputs(s, window, token) else {
        return;
    };
    let Some(Input::Presence { parent, key }) = form.rows().get(at).map(|row| row.input.clone())
    else {
        return;
    };
    let Some(served) = editor.served.as_ref() else {
        return;
    };
    let items = served
        .keys(&parent)
        .into_iter()
        .map(|name| {
            let input = Input::Presence {
                parent: parent.clone(),
                key: name.to_owned(),
            };
            let act: Box<dyn Fn(&mut App)> = Box::new(move |s: &mut App| {
                pick_input(s, window, token, at, Pick::Input(input.clone()))
            });
            (name_words(name), name == key, act)
        })
        .collect();
    show_menu(s, tx, row_key(token, at, "name"), NAME, items);
}

/// Opens the menu of how the conditions combine.
fn open_combine(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((_, form)) = menu_inputs(s, window, token) else {
        return;
    };
    let now = form.any();
    let items = [(ALL_MATCH, false), (ANY_MATCHES, true)]
        .into_iter()
        .map(|(words, any)| {
            let act: Box<dyn Fn(&mut App)> =
                Box::new(move |s: &mut App| set_any(s, window, token, any));
            (words.to_owned(), any == now, act)
        })
        .collect();
    show_menu(s, tx, key(token, "combine"), ALL_MATCH, items);
}

/// A pick in row `at`'s first or name picker of the dialog of opening
/// `token`. Picking one of the author's options moves to the condition on
/// options, from the first row only, since that condition tests one
/// option alone.
fn pick_input(s: &mut App, window: WindowId, token: OpeningToken, at: usize, pick: Pick) {
    match pick {
        Pick::Input(input) => {
            if let Some(opened) = dialog_mut(s, window, token)
                && opened.form.set_input(at, input)
                && let Some(row) = opened.form.rows().get(at)
            {
                opened.edits[at] = TextEdit::new(&row.value);
            }
        }
        Pick::Option(id) => {
            if dialog_mut(s, window, token).is_some() {
                options_condition::switch_to(s, window, token, &id);
            }
        }
    }
}

fn set_negated(s: &mut App, window: WindowId, token: OpeningToken, at: usize, negated: bool) {
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.form.set_negated(at, negated);
    }
}

fn set_any(s: &mut App, window: WindowId, token: OpeningToken, any: bool) {
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.form.set_any(any);
    }
}

/// Row `at`'s value field changed: the form takes what it holds now.
fn typed(s: &mut App, window: WindowId, token: OpeningToken, at: usize) {
    if let Some(opened) = dialog_mut(s, window, token)
        && let Some(edit) = opened.edits.get(at)
    {
        let value = edit.text.clone();
        opened.form.set_value(at, &value);
    }
}

/// Add condition: another row, on the first served input.
fn add(s: &mut App, window: WindowId, token: OpeningToken) {
    let Some(editor) = covered_editor(s, window, token) else {
        return;
    };
    let (Some(served), options) = (editor.served.clone(), editor.options.clone()) else {
        return;
    };
    if let Some(opened) = dialog_mut(s, window, token)
        && opened.form.add(&served, &options)
    {
        opened.edits.push(TextEdit::new(""));
    }
}

/// Removes row `at`, while another is left.
fn remove(s: &mut App, window: WindowId, token: OpeningToken, at: usize) {
    if let Some(opened) = dialog_mut(s, window, token)
        && opened.form.remove(at)
    {
        opened.edits.remove(at);
    }
}

/// Wraps the selection in the instructions of the editor of opening
/// `token` in the form's condition, and closes the dialog. Nothing changes
/// when the dialog or the editor was opened again since, or when the
/// instructions changed since the dialog took its selection.
fn insert(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    if insert_into(s, window, token) {
        crate::dialog::close_now(s, tx);
    }
}

fn insert_into(s: &mut App, window: WindowId, token: OpeningToken) -> bool {
    let Some(form) = dialog_mut(s, window, token).map(|opened| opened.form.clone()) else {
        return false;
    };
    let Some(held) = held_mut(s, window, token) else {
        return false;
    };
    let Some(served) = held.served.clone() else {
        return false;
    };
    let Ok(inserted) = form.insert(&mut held.instructions.rules, &served, &held.options) else {
        return false;
    };
    let caret = if inserted.body.is_empty() {
        inserted.body.start
    } else {
        inserted.whole.end
    };
    caret_to(s, window, token, caret);
    true
}

// --- For scenes ---------------------------------------------------------------------

/// Opens the dialog over the editor in the first window, with its form
/// changed by `fill`, for a scene.
fn scene(
    s: &mut App,
    token: Option<OpeningToken>,
    fill: impl FnOnce(&mut App, WindowId, OpeningToken),
) {
    let window = s.windows.first_id();
    let Some(token) = token.or_else(|| scene_editor(s).map(|editor| editor.token())) else {
        return;
    };
    if open(s, window, token, String::new()) {
        fill(s, window, token);
    }
}

/// Types `value` into row `at`, as the field would.
fn type_value(s: &mut App, window: WindowId, token: OpeningToken, at: usize, value: &str) {
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.edits[at] = TextEdit::new(value);
    }
    typed(s, window, token, at);
}

/// The last sentence included only for one provider, model and effort.
pub(crate) fn model_condition_scene(s: &mut App) {
    let token = last_line_selected(
        s,
        "Include an example for each finding.",
        "Include an example for each finding.",
    );
    scene(s, token, |s, window, token| {
        add(s, window, token);
        add(s, window, token);
        for (at, (path, value)) in [
            ("model.provider", "openai"),
            ("model.id", "gpt-6.2-sol"),
            ("model.variant", "xhigh"),
        ]
        .into_iter()
        .enumerate()
        {
            pick_input(s, window, token, at, Pick::Input(Input::Value(path.into())));
            type_value(s, window, token, at, value);
        }
    });
}

/// A sentence included only while web search is available.
pub(crate) fn tool_condition_scene(s: &mut App) {
    let sentence = "Check version numbers with web search.";
    let token = last_line_selected(s, sentence, sentence);
    scene(s, token, |s, window, token| {
        let input = Input::Presence {
            parent: "tools".into(),
            key: "web_search".into(),
        };
        pick_input(s, window, token, 0, Pick::Input(input));
    });
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(super) fn open_inputs_as_drawn(s: &mut App, token: OpeningToken, at: usize, tx: &mut Tx) {
    open_inputs(s, token, at, tx);
}

#[cfg(test)]
pub(super) fn open_tests_as_drawn(s: &mut App, token: OpeningToken, at: usize, tx: &mut Tx) {
    open_tests(s, token, at, tx);
}

#[cfg(test)]
pub(super) fn open_names_as_drawn(s: &mut App, token: OpeningToken, at: usize, tx: &mut Tx) {
    open_names(s, token, at, tx);
}

#[cfg(test)]
pub(super) fn open_combine_as_drawn(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    open_combine(s, token, tx);
}

#[cfg(test)]
pub(super) fn pick_input_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    at: usize,
    pick: Pick,
) {
    pick_input(s, window, token, at, pick);
}

#[cfg(test)]
pub(super) fn set_negated_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    at: usize,
    negated: bool,
) {
    set_negated(s, window, token, at, negated);
}

#[cfg(test)]
pub(super) fn set_any_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, any: bool) {
    set_any(s, window, token, any);
}

#[cfg(test)]
pub(super) fn typed_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, at: usize) {
    typed(s, window, token, at);
}

#[cfg(test)]
pub(super) fn add_as_drawn(s: &mut App, window: WindowId, token: OpeningToken) {
    add(s, window, token);
}

#[cfg(test)]
pub(super) fn remove_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, at: usize) {
    remove(s, window, token, at);
}

#[cfg(test)]
pub(super) fn insert_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    insert(s, window, token, tx);
}

#[cfg(test)]
pub(super) fn type_value_for_test(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    at: usize,
    value: &str,
) {
    type_value(s, window, token, at, value);
}

#[cfg(test)]
impl Opened {
    pub(super) fn form(&self) -> &Rows {
        &self.form
    }
}
