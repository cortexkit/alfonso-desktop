use std::io::Read;
use std::sync::{Arc, mpsc};

use alfonso_core::doctor::check::Section;
use alfonso_core::doctor::inputs::{AgentInput, ApiKey};
use alfonso_core::panes::doctor::talk::{
    self as rules, Button, Card, Column, Control, Preview, SendState,
};
use alfonso_core::panes::words::{Body, Mark, Page, Words};
use rune::{Cursor, El, Key, KeyEvent, Mods, TextEdit, Tx, row, text};
use rune_kit::TextArea;

use super::{MESSAGE, Style, bound, face, key_for, local_press};
use crate::dialog::{Dialog, SURFACE, words};
use crate::icons;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S6, S8};
use crate::ui::{REGULAR, icon, pressable};

pub(in crate::dialog::doctor) struct Fields {
    pub(super) key: TextEdit,
    pub(super) provider: Option<String>,
    pub(in crate::dialog::doctor) provider_focused: bool,
    pub(in crate::dialog::doctor) message: TextEdit,
    started: bool,
    preview: Option<mpsc::Receiver<String>>,
}

impl Fields {
    /// Whether a message or a key is typed that didn't go to the assistant.
    pub(in crate::dialog::doctor) fn holds_changes(&self) -> bool {
        !self.message.text.trim().is_empty() || !self.key.text.is_empty()
    }
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            key: TextEdit::default().secure(),
            provider: None,
            provider_focused: false,
            message: TextEdit::default(),
            started: false,
            preview: None,
        }
    }
}

pub(super) fn active(s: &App, which: impl Which) -> Option<&Fields> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Doctor(opened)) => Some(&opened.talk),
        _ => None,
    }
}

fn active_mut(s: &mut App, which: impl Which) -> Option<&mut Fields> {
    super::super::active_mut(s, which).map(|opened| &mut opened.talk)
}

pub(super) fn key_edit(s: &mut App, which: impl Which) -> &mut TextEdit {
    &mut active_mut(s, which)
        .expect("the secure field belongs to the open doctor")
        .key
}

pub(super) fn provider_focus(s: &mut App, focused: bool, tx: &mut Tx) {
    if active(s, tx.window_key()).is_some_and(|fields| fields.provider_focused != focused)
        && let Some(fields) = active_mut(s, tx.window_key())
    {
        fields.provider_focused = focused;
    }
}

fn message_edit(s: &mut App, which: impl Which) -> &mut TextEdit {
    &mut active_mut(s, which)
        .expect("the message box belongs to the open doctor")
        .message
}

/// The editor of the secure field or the message box, for its edit
/// handler, which Rune may call once the doctor has closed.
pub(super) fn field_editor(
    s: &mut App,
    window: crate::state::WindowId,
    field: fn(&mut Fields) -> &mut TextEdit,
) -> &mut TextEdit {
    s.editor_or_spare(|s| active_mut(s, window).map(field))
}

pub(super) fn picked(talk: &Column, fields: &Fields) -> Option<usize> {
    let Some(Card::Signin { providers, .. }) = talk.card() else {
        return None;
    };
    if providers.len() == 1 {
        return Some(0);
    }
    let id = fields.provider.as_ref()?;
    providers.iter().position(|provider| &provider.id == id)
}

pub(super) fn key_enabled(talk: &Column, fields: &Fields) -> bool {
    picked(talk, fields).is_some() && !fields.key.text.is_empty()
}

pub(super) fn suggestions(s: &App, opened: &super::super::Opened, talk: &Column) -> Vec<String> {
    let count = s.data.doctor.as_ref().map_or(0, |read| {
        read.state.report.as_ref().map_or_else(
            || {
                read.state
                    .groups
                    .groups
                    .iter()
                    .flat_map(|group| &group.findings)
                    .filter(|finding| finding.section == Section::Attention)
                    .count() as u64
            },
            |report| report.counts.attention,
        )
    });
    talk.suggestions(count, &opened.from)
}

pub(super) fn suggestion_chips(
    s: &App,
    opened: &super::super::Opened,
    talk: &Column,
) -> Option<El> {
    let questions = suggestions(s, opened, talk);
    (!questions.is_empty()).then(|| {
        row()
            .key("doctor-talk-suggestions")
            .w_full()
            .min_w(0.)
            .gap(S6)
            .flex_wrap()
            .children(
                questions
                    .iter()
                    .enumerate()
                    .map(|(i, question)| bound(s, Control::Suggestion(i), question, Style::Pill)),
            )
    })
}

pub(super) fn composer(s: &InWindow, fields: &Fields, talk: &Column) -> El {
    let window = s.id();
    let p = &s.palette;
    let choices = talk.composer(&fields.message.text);
    let reason = match choices.button {
        Button::Send(state) | Button::Stop { next: state } => state.reason(),
        Button::Neither => None,
    };
    let area = if choices.typing {
        let area = TextArea::new(&fields.message)
            .plain()
            .auto_grow(1, 5)
            .width(None)
            .label(Control::Message.spoken())
            .placeholder(rules::ASK)
            .wrap_anywhere()
            .on_edit(move |s: &mut App| field_editor(s, window, |fields| &mut fields.message))
            .on_submit(|s: &mut App, tx| {
                if !tx.key_repeat() {
                    act(s, Control::Send, tx);
                }
            });
        let area = if let Some(reason) = reason {
            area.description(reason)
        } else {
            area
        };
        area.build(&s.kit).key(MESSAGE)
    } else {
        text(rules::ASK)
            .font(face(13., REGULAR))
            .color(p.ink_3)
            .truncate()
    };
    let send = match choices.button {
        Button::Neither => None,
        button => {
            let stop = matches!(button, Button::Stop { .. });
            let control = if stop { Control::Stop } else { Control::Send };
            let enabled = stop || button == Button::Send(SendState::Ready);
            let glyph = if stop {
                &icons::SQUARE
            } else {
                &icons::ARROW_UP
            };
            let button = row()
                .key(key_for(control))
                .size(28., 28.)
                .radius(14.)
                .center()
                .role("button")
                .label(if let Some(reason) = reason.filter(|_| !enabled) {
                    format!("{}: {reason}", control.spoken())
                } else {
                    control.spoken().into()
                })
                .focusable(enabled)
                .disabled(!enabled)
                .keyboard_focus_only()
                .fill(if enabled { p.picked_mark } else { p.sheet_2 })
                .child(icon(glyph, 16., if enabled { p.main_ink } else { p.ink_4 }).a11y_hidden());
            Some(if enabled {
                pressable(button.cursor(Cursor::Pointer), move |s, tx| {
                    act(s, control, tx)
                })
            } else {
                button
            })
        }
    };
    row()
        .key("doctor-talk-box")
        .w_full()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .pl(14.)
        .pr(S6)
        .py(S6)
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .child(area.grow(1.).min_w(0.).shrink())
        .children(send)
}

fn gate_input(s: &mut App, control: Control, input: &AgentInput<'_>, tx: &Tx) -> bool {
    let operation = rules::operation(&s.doctor_check.agent.identity(), input);
    s.allows(&key_for(control), &operation, tx)
}

fn write(s: &mut App, control: Control, input: AgentInput<'_>, tx: &Tx) -> bool {
    if !gate_input(s, control, &input, tx) {
        return false;
    }
    s.doctor_check.agent.send(input)
}

pub(super) fn act(s: &mut App, control: Control, tx: &mut Tx) {
    let Some(Dialog::Doctor(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Some(talk) = s.data.doctor_talk.as_ref() else {
        return;
    };
    match control {
        Control::Setup => {
            write(s, control, AgentInput::Setup, tx);
        }
        Control::Start | Control::Decline => {
            write(
                s,
                control,
                AgentInput::Consent {
                    accept: control == Control::Start,
                },
                tx,
            );
        }
        Control::Stop => {
            write(s, control, AgentInput::Stop, tx);
        }
        Control::Send => {
            if talk.composer(&opened.talk.message.text).button != Button::Send(SendState::Ready) {
                return;
            }
            let question = opened.talk.message.text.trim().to_owned();
            if write(s, control, AgentInput::Ask { text: &question }, tx) {
                message_edit(s, tx.window_key()).clear();
            }
        }
        Control::UseKey => use_key(s, tx),
        Control::Provider(index) => {
            let Some(Card::Signin { providers, .. }) = talk.card() else {
                return;
            };
            let Some(provider) = providers.get(index) else {
                return;
            };
            let provider = provider.id.clone();
            if opened.talk.provider.as_deref() == Some(&provider) {
                return;
            }
            if local_press(s, control, &provider, tx) {
                let state = active_mut(s, tx.window_key()).expect("the doctor is open");
                state.provider = Some(provider);
                state.key.clear();
                crate::ui::focus(tx, key_for(control));
            }
        }
        Control::Suggestion(i) => {
            let Some(words) = suggestions(s, opened, talk).into_iter().nth(i) else {
                return;
            };
            if local_press(s, control, &words, tx) {
                let field = message_edit(s, tx.window_key());
                field.replace_text(&words);
                field.set_caret(words.len());
                crate::ui::focus(tx, MESSAGE);
            }
        }
        Control::Copy => {
            let Some(Card::Signin { command, .. }) = talk.card() else {
                return;
            };
            let command = command.clone();
            if local_press(s, control, &command, tx) {
                crate::panes::document::copy_text(s, command, tx);
            }
        }
        Control::Preview => {
            let Some(Card::Consent { preview, .. }) = talk.card() else {
                return;
            };
            let preview = preview.clone();
            if local_press(s, control, control.label(), tx) {
                show_preview(s, preview, tx);
            }
        }
        Control::Restart => {
            let Some(card @ Card::Ended { .. }) = talk.card() else {
                return;
            };
            if local_press(s, control, card.label(control), tx) {
                *active_mut(s, tx.window_key()).expect("the doctor is open") = Fields::default();
                let parent = crate::source::doctor::agent::parent_window(s);
                let Some(crate::dialog::Dialog::Doctor(opened)) =
                    &*s.windows.get(tx.window_key()).dialog
                else {
                    return;
                };
                s.doctor_check.agent.restart(
                    &mut s.data,
                    s.live.as_ref(),
                    crate::instance::Run::current(),
                    parent,
                    opened.context_path(),
                );
                crate::ui::focus(tx, SURFACE);
            }
        }
        Control::Key | Control::Message => (),
    }
}

fn use_key(s: &mut App, tx: &Tx) {
    let Some(fields) = active(s, tx.window_key()) else {
        return;
    };
    let Some(talk) = s.data.doctor_talk.as_ref() else {
        return;
    };
    let Some(Card::Signin { providers, .. }) = talk.card() else {
        return;
    };
    let Some(index) = picked(talk, fields).filter(|_| !fields.key.text.is_empty()) else {
        return;
    };
    let provider = providers[index].id.clone();
    // Only the provider names the operation; the key isn't even moved out of
    // the editor until the app admits the press.
    if !gate_input(
        s,
        Control::UseKey,
        &AgentInput::ApiKey {
            provider: &provider,
            key: ApiKey::new(String::new()),
        },
        tx,
    ) {
        return;
    }
    let field = key_edit(s, tx.window_key());
    let secret = ApiKey::new(std::mem::take(&mut field.text));
    field.clear();
    s.doctor_check.agent.send(AgentInput::ApiKey {
        provider: &provider,
        key: secret,
    });
}

pub(in crate::dialog::doctor) fn radio_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Left | Key::Right) {
        return false;
    }
    let Some(index) = tx
        .focused()
        .and_then(|key| key.strip_prefix("doctor-talk-provider-"))
        .and_then(|index| index.parse::<usize>().ok())
    else {
        return false;
    };
    let Some(Card::Signin { providers, .. }) = s.data.doctor_talk.as_ref().and_then(Column::card)
    else {
        return false;
    };
    let n = providers.len();
    if n < 2 {
        return false;
    }
    let next = if ev.key == Key::Left {
        (index + n - 1) % n
    } else {
        (index + 1) % n
    };
    if !tx.key_repeat() {
        act(s, Control::Provider(next), tx);
    }
    true
}

fn preview_page(content: impl Into<Arc<str>>) -> Arc<Page> {
    Arc::new(Page {
        title: Control::Preview.label().into(),
        mark: Mark::Notice,
        time: String::new(),
        woke: None,
        reason: None,
        body: Body::Text(Words {
            text: content.into(),
            excerpt: true,
            ..Words::default()
        }),
        origin: Default::default(),
    })
}

const PREVIEW_CARD: &str = "doctor-consent-preview";

fn show_preview(s: &mut App, preview: Preview, tx: &mut Tx) {
    let (send, receive) = mpsc::channel();
    let wake = s.poll_waker();
    let reader = std::thread::Builder::new()
        .name("doctor-preview".into())
        .spawn(move || {
            let words = read_preview(&preview).unwrap_or_else(|| rules::PREVIEW_FAILURE.into());
            if send.send(words).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });
    if reader.is_ok() {
        active_mut(s, tx.window_key())
            .expect("the doctor is open")
            .preview = Some(receive);
        words::open(s, preview_page(""), Some(PREVIEW_CARD.into()), tx);
    } else {
        words::open(
            s,
            preview_page(rules::PREVIEW_FAILURE),
            Some(PREVIEW_CARD.into()),
            tx,
        );
    }
}

fn read_preview(preview: &Preview) -> Option<String> {
    if !std::fs::metadata(&preview.path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(&preview.path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(preview.limit()).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx, changed: bool) -> bool {
    if changed && let Some(fields) = active(s, tx.window_key()) {
        let talk = s.data.doctor_talk.as_ref();
        let signin = matches!(talk.and_then(Column::card), Some(Card::Signin { .. }));
        let forgot = !signin
            && (!fields.key.text.is_empty()
                || fields.provider.is_some()
                || fields.provider_focused);
        let started = !fields.started && talk.is_some_and(|talk| talk.composer("").typing);
        if (forgot || started)
            && let Some(fields) = active_mut(s, tx.window_key())
        {
            if forgot {
                fields.key.clear();
                fields.provider = None;
                fields.provider_focused = false;
            }
            if started {
                fields.started = true;
                crate::ui::focus_when_shown(tx, MESSAGE);
            }
        }
    }
    if !matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Words(opened)) if opened.card.as_deref() == Some(PREVIEW_CARD))
    {
        return false;
    }
    let Some((Dialog::Doctor(doctor), _)) = s.windows.get(tx.window_key()).covered_dialogs.last()
    else {
        return false;
    };
    let Some(receiver) = &doctor.talk.preview else {
        return false;
    };
    let Ok(content) = receiver.try_recv() else {
        return false;
    };
    if let Some(Dialog::Words(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        opened.page = preview_page(content);
    }
    true
}
