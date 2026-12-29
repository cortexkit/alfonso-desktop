//! The editor's Insert value and Insert condition dialogs, and the list of
//! template inputs, which take what they offer from `persona.preview`'s
//! reply (core's `persona_template::vocabulary`): Insert value
//! ([`value`]), Insert condition on served inputs such as the model or a
//! tool ([`condition`]) and Template inputs… ([`inputs`]). Insert
//! condition on the author's own options is drawn by
//! `persona_instructions::condition`; a pick in either condition form's
//! first picker moves between the two.
//!
//! Every press acts only on the dialog it was drawn for, over the editor
//! opening it was opened from: a press that reaches a dialog or an editor
//! opened again since changes nothing.

pub(in crate::dialog) mod condition;
mod inputs;
#[cfg(test)]
tests_in! { persona: mod tests; }
mod value;

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::vocabulary::Served;
use alfonso_core::wire::persona_authoring::preview::{ContextKeys, Target, Vocabulary};
use rune::{Color, El, Key, Mods, TextStyle, Tx, row, text};

use super::persona_editor::{Opened as Editor, Step, step_frame};
use super::persona_instructions::condition as options_condition;
use super::persona_preview::InputRead;
use super::{BODY_TAB, Dialog, Frame};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, icon};

pub(crate) use inputs::open as open_inputs;
pub(crate) use value::open as open_value;

/// The dialog as it is open: its title and width, and the form it shows.
pub struct Opened {
    step: Step,
    pub(super) read: Option<InputRead>,
    /// Insert condition on the author's options, with its form.
    pub(in crate::dialog) condition: Option<options_condition::Opened>,
    /// Insert value, Insert condition on served inputs, or Template
    /// inputs, with its form.
    pub(in crate::dialog) form: Option<Form>,
}

impl Opened {
    /// Whether a value or a condition was picked and not yet inserted.
    pub(super) fn holds_changes(&self) -> bool {
        let condition = self.condition.as_ref();
        condition.is_some_and(options_condition::Opened::holds_changes)
            || match &self.form {
                Some(Form::Value(form)) => form.holds_changes(),
                Some(Form::Rows(form)) => form.holds_changes(),
                Some(Form::Inputs(_)) | None => false,
            }
    }
}

/// The form one of this module's dialogs shows.
pub(in crate::dialog) enum Form {
    Value(Box<value::Opened>),
    Rows(Box<condition::Opened>),
    Inputs(inputs::Opened),
}

impl Opened {
    fn with(step: Step, form: Form) -> Self {
        Self {
            step,
            read: None,
            condition: None,
            form: Some(form),
        }
    }

    /// Insert condition on the author's options, with its form.
    pub(in crate::dialog) fn condition(step: Step, form: options_condition::Opened) -> Self {
        Self {
            step,
            read: None,
            condition: Some(form),
            form: None,
        }
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    if let Some(read) = opened.read {
        let window = s.id();
        // The author’s own options work even when the service can’t supply
        // the model and tool names. Keep them available beside the retry.
        let mut frame = if let Some(condition) = opened.condition.as_ref() {
            options_condition::draw(s, condition)
        } else {
            step_frame(
                s,
                &opened.step,
                format!("persona-inputs-{}-read", read.serial),
            )
        };
        let message = read.problem().unwrap_or("Reading template inputs…");
        let mut status = row().w_full().min_w(0.).center_y().gap(S10).child(
            words(message, BODY, s.palette.ink_2)
                .min_w(0.)
                .shrink()
                .wrap(),
        );
        if read.problem().is_some() {
            let again = crate::ui::action::button(
                &s.palette,
                "Check again",
                crate::ui::action::Weight::Plain,
                crate::ui::action::Size::Form,
                true,
            )
            .key(format!("persona-inputs-{}-retry", read.serial))
            .tab_index(BODY_TAB);
            status = status.child(crate::ui::pressable(
                again,
                move |s: &mut App, _: &mut Tx| {
                    if on_top(s, window)
                        .is_some_and(|o| o.read.is_some_and(|r| r.serial == read.serial))
                    {
                        start(s, window, read.token);
                    }
                },
            ));
        }
        frame.foot.over = Some(status);
        return frame;
    }
    match (&opened.condition, &opened.form) {
        (Some(form), _) => options_condition::draw(s, form),
        (None, Some(Form::Value(form))) => value::draw(s, form),
        (None, Some(Form::Rows(form))) => condition::draw(s, form),
        (None, Some(Form::Inputs(form))) => inputs::draw(s, form),
        (None, None) => {
            let mut frame = step_frame(s, &opened.step, "persona-insert".into());
            frame.body = frame.body.child(
                words(
                    "There are no template inputs to test. Add an option on the Options tab.",
                    BODY,
                    s.palette.ink_2,
                )
                .min_w(0.)
                .wrap(),
            );
            frame
        }
    }
}

// --- Shared by the dialogs --------------------------------------------------------

/// The dialog's words.
const WORDS_SIZE: f32 = 13.;
const BODY: TextStyle = TextStyle::new(WORDS_SIZE, REGULAR).lh(17.);
/// A picker's height and its chevron.
const FIELD_HEIGHT: f32 = 31.;
const CHEVRON: f32 = 13.;
/// The widest a foot button may draw.
const BUTTON_MAX: f32 = 240.;

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// The editor of opening `token`, under the dialog in window `s`.
fn editor_under<'a>(s: &'a InWindow, token: OpeningToken) -> Option<&'a Editor> {
    covered_editor(s, s.id(), token)
}

/// The editor of opening `token` in window `window`, covered by a dialog.
fn covered_editor(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    s.windows
        .get(window)
        .covered_dialogs
        .iter()
        .rev()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

/// The dialog open on top of window `window`, when it is one of these.
fn on_top(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut() {
        Some(Dialog::PersonaInsert(opened)) => Some(opened),
        _ => None,
    }
}

/// The editor of opening `token` when it is on top of window `window`.
fn editor_on_top(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaEditor(opened)) if opened.token() == token => Some(opened),
        _ => None,
    }
}

/// Opens `opened` over the editor in window `window`, handing the keyboard
/// back to `back` when it closes.
pub(in crate::dialog) fn cover(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    opened: Opened,
    back: String,
) {
    s.cover_with_reader(window, Dialog::PersonaInsert(Box::new(opened)), Some(back));
    if needs_inputs(s) {
        start(s, window, token);
    }
}

/// A scene supplies its own recorded answer. A real opening reads the
/// current draft, never a vocabulary saved from another draft or setup.
fn needs_inputs(s: &App) -> bool {
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return true;
    }
    s.live.is_some()
}

fn start(s: &mut App, window: WindowId, token: OpeningToken) {
    let Some(editor) = crate::dialog::persona_editor::held_mut(s, window, token) else {
        return;
    };
    editor.served = None;
    let read = InputRead::start(s, window, token);
    if let Some(opened) = on_top(s, window) {
        opened.read = Some(read);
    }
}

pub(super) fn read_finished(s: &mut App, window: WindowId, read: InputRead) {
    let Some(opened) = on_top(s, window) else {
        return;
    };
    if read.problem().is_some() {
        opened.read = Some(read);
        return;
    }
    opened.read = None;
    if opened.condition.is_none() && opened.form.is_none() {
        let rows = covered_editor(s, window, read.token).and_then(condition::loaded);
        if let Some(opened) = on_top(s, window) {
            opened.form = rows;
        }
    }
}

/// A picker: what is picked and a chevron, with the key `anchor`. A press,
/// or Return or Space while it holds the keyboard, opens its menu with
/// `opens`.
fn picker(
    s: &InWindow,
    anchor: String,
    label: &str,
    shown: &str,
    opens: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    let on_key = opens.clone();
    crate::menu::trigger(
        row()
            .h(FIELD_HEIGHT)
            .center_y()
            .px(S10)
            .radius(RADIUS_CONTROL)
            .fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
            .key(anchor)
            .role("button")
            .label(format!("{label}, {shown}"))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .justify_between()
            .gap(S10)
            .child(
                words(shown, BODY, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| opens(s, tx))
            .on_key(move |s: &mut App, ev, tx| {
                let opening = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opening || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    on_key(s, tx);
                }
                true
            }),
        menu_open,
    )
}

/// A row of a list as a control: a press, Space, or Return while it holds
/// the keyboard does `action` (a held Return acts once), and Up and Down
/// move the keyboard to the row before or after, as a list answers;
/// `before` and `after` are their keys, when there are rows there.
fn list_row(
    row: El,
    before: Option<String>,
    after: Option<String>,
    action: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    row.on_press(action.clone())
        .on_key(move |s: &mut App, ev, tx| {
            if ev.mods != Mods::default() {
                return false;
            }
            let to = match ev.key {
                Key::Enter => {
                    if !tx.key_repeat() {
                        action(s, tx);
                    }
                    return true;
                }
                Key::Up => before.clone(),
                Key::Down => after.clone(),
                _ => return false,
            };
            if let Some(to) = to {
                crate::ui::focus(tx, to);
            }
            true
        })
}

/// The keys of `keys` around place `at`: the one before and the one after.
fn around(keys: &[String], at: usize) -> (Option<String>, Option<String>) {
    let before = at.checked_sub(1).and_then(|at| keys.get(at)).cloned();
    (before, keys.get(at + 1).cloned())
}

// --- Sample ---

/// The v1.2 persona authoring recordings whose vocabularies name their
/// words (each entry's title and group, and the groups in order).
const NAMED: &str = include_str!("../../../fixtures/persona-authoring-v1.2/preview.json");

/// What the pinned recordings serve for a head persona: the head
/// vocabulary, and the context keys of the preview of the sample setup (a
/// web search tool, one server, two harness features). Scenes and tests
/// stand it in for a live preview.
pub(crate) fn served_sample() -> Served {
    let recordings: serde_json::Value = serde_json::from_str(NAMED).expect("the pinned samples");
    let vocabulary: Vocabulary = serde_json::from_value(recordings["vocabularies"]["head"].clone())
        .expect("the pinned head vocabulary");
    let keys: ContextKeys = serde_json::from_value(
        recordings["samples"]["sample-context"]["reply"]["result"]["context_keys"].clone(),
    )
    .expect("the pinned context keys");
    Served::new(Target::Head, vocabulary, keys)
}

/// The editor on top of the first window, or under the dialog over it,
/// for a scene.
fn scene_editor(s: &mut App) -> Option<&mut Editor> {
    let window = s.windows.get_mut(s.windows.first_id());
    let covered = window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
    window
        .dialog
        .as_mut()
        .into_iter()
        .chain(covered)
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&mut **opened),
            _ => None,
        })
}

/// The editor's instructions with their last line written as `line`, and `part`
/// of it selected, for a scene.
fn last_line_selected(s: &mut App, line: &str, part: &str) -> Option<OpeningToken> {
    let editor = scene_editor(s)?;
    let instructions = &mut editor.instructions;
    let held = instructions.rules.text()?;
    let kept = held.rfind('\n').map_or("", |at| &held[..=at]);
    let text = format!("{kept}{line}");
    let start = text.rfind(line)? + line.find(part)?;
    instructions.type_for_scene(&text, start..start + part.len());
    Some(editor.token())
}

pub(crate) use condition::{model_condition_scene, tool_condition_scene};
pub(crate) use inputs::vocabulary_scene;
pub(crate) use value::{optional_scene, values_scene};
