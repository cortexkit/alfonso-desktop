//! The dialog that takes the recovery key the person's other computers keep
//! onto this computer, opened from the Recovery key strip on Sign-ins &
//! keys. Its steps, and what each answer does, are core's
//! ([`alfonso_core::sign_ins::key_import`]); this file draws them and turns
//! each press into what it does:
//!
//! - Continue on the first step shows the word fields, or opens the
//!   system's window to choose a file, as does Choose another file…. Neither
//!   sends anything, so neither passes the input gate, and a window that
//!   only looks opens no chooser.
//! - Continue on the second step passes the gate once, for opening what the
//!   person gave and taking the key from it. For a passkey file the system's
//!   passkey window opens the file first, and its answer sends the import
//!   without a press of its own ([`crate::panes::sign_ins::recovery`] runs
//!   the window and the call). Closing the dialog, or the window showing
//!   another page, ends that chain; a refused try needs a fresh press.
//!
//! What the person gives never sits in a step: the words stay in masked
//! fields, the password in a masked field, and the file's bytes here. A
//! refusal wipes what core says it must, and closing the dialog, by Done,
//! Cancel or Escape, wipes them all ([`Opened`]'s drop).

use std::path::Path;

use alfonso_core::sign_ins::key_import::{
    self as rules, File, Phase, Source, Step, Target, Wipe, words,
};
use alfonso_core::sign_ins::words::HIDDEN_VALUE;
use alfonso_core::wire::recovery::WORD_COUNT;
use alfonso_core::wire::recovery::import::{self as wire, FileBytes, PasskeyFile};
use rune::{Cursor, El, FileDialogOptions, TextEdit, Tx, col, text, text_input};

mod transfer;

#[cfg(test)]
pub(crate) use transfer::press_drawn;

use super::passkey_file::named_file;
use super::recovery_key::{WIDTH, allowed, button, notice, para};
use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::panes::sign_ins::recovery::{self as page, Call, Purpose};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::choice_card;
use crate::ui::scale::{BODY, CONTROL_REGULAR, LABEL, S6, S10, S12, S16};
use crate::ui::secret_words::{self, Marks, SecretWords};

pub(crate) const CONTINUE: &str = "import-continue";
pub(crate) const ANOTHER: &str = "import-another";
pub(crate) const DONE: &str = "import-done";
/// The first step's cards, one per source, followed by the source's name.
pub(crate) const SOURCE: &str = "import-source";
/// The word fields, each followed by its place from 0.
pub(crate) const WORD: &str = "import-word";
pub(crate) const PASSWORD: &str = "import-password";
/// The box naming the chosen file.
pub(crate) const FILE: &str = "import-file";
/// A step's first paragraph, and the one on old words.
const LEAD: &str = "import-lead";
const OLD_WORDS: &str = "import-old-words";
/// The grid of word fields, and the password field with its name.
const GRID: &str = "import-words";
const PASSWORD_FIELD: &str = "import-password-field";
/// A step's line saying why nothing changed.
pub(crate) const NOTICE: &str = "import-notice";

pub struct Opened {
    pub(crate) target: Target,
    pub(crate) step: Step,
    pub(crate) words: SecretWords,
    /// The word field that has the keyboard: its last word may still be
    /// being typed, so it isn't marked yet.
    pub(crate) typing: Option<usize>,
    pub(crate) password: TextEdit,
    /// The chosen file's bytes, which wipe themselves: none for a file
    /// larger than the vault opens.
    pub(crate) file: Option<FileBytes>,
    /// The page the window showed when Continue went. A passkey window's
    /// answer sends nothing once the window shows another.
    pub(crate) view: Option<String>,
    /// The number [`page::next_attempt`] gave the last press that sent or
    /// asked something (Continue, Choose another file…). Only answers
    /// carrying it change the dialog: an answer for an earlier press, or for
    /// this window's dialog before it was closed and opened again, is not
    /// this one's.
    pub(crate) attempt: u64,
    picker_problem: Option<&'static str>,
    transfer_choice: transfer::Choice,
    start_id: Option<String>,
}

impl Opened {
    /// Whether words, a password or a file are given that brought no key.
    pub(super) fn holds_changes(&self) -> bool {
        !matches!(self.step, Step::Done)
            && (self.words.typed() > 0 || !self.password.text.is_empty() || self.file.is_some())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        secret_words::wipe(&mut self.password);
    }
}

/// Opens the dialog over the window `which` on its first step, for taking
/// the key `target`.
pub(crate) fn open(s: &mut App, which: impl Which, target: Target) {
    open_on(s, which, target, Step::choose());
    if page::transfer::enabled(s) {
        page::transfer::refresh(s);
    }
}

/// Opens the dialog over the window `which` on `step`, as a scene draws it.
pub(crate) fn open_on(s: &mut App, which: impl Which, target: Target, step: Step) {
    let mut fields = SecretWords::default();
    fields.ready(WORD_COUNT);
    s.open_dialog(
        which,
        Dialog::RecoveryImport(Box::new(Opened {
            target,
            step,
            words: fields,
            typing: None,
            password: TextEdit::default().secure(),
            file: None,
            view: None,
            attempt: 0,
            picker_problem: None,
            transfer_choice: transfer::Choice::default(),
            start_id: None,
        })),
    );
}

/// The dialog over the window `which`, for an answer or a press to change.
pub(crate) fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::RecoveryImport(opened) => Some(opened),
        _ => None,
    }
}

/// The dialog over the window `which`, as it stands.
pub(crate) fn opened_in(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::RecoveryImport(opened) => Some(opened),
        _ => None,
    }
}

/// Whether the dialog in `window` still waits on the press numbered
/// `attempt`.
fn current(s: &App, window: WindowId, attempt: u64) -> bool {
    s.windows.has(window) && opened_in(s, window).is_some_and(|opened| opened.attempt == attempt)
}

/// Wipes what a refusal says can't be sent again as it was.
pub(crate) fn wipe(opened: &mut Opened, wipe: Wipe) {
    match wipe {
        Wipe::Nothing => {}
        Wipe::Words => opened.words.clear(),
        Wipe::Password => secret_words::wipe(&mut opened.password),
    }
}

/// Whether this computer's passkey window can open a passkey file.
pub(super) fn passkey_offered(s: &App) -> bool {
    s.panes.sign_ins.recovery.passkey.offered()
}

/// The first step's cards, the picked one ringed.
fn sources(s: &App, picked: Option<Source>, enabled: bool) -> El {
    let choices = Source::offered(passkey_offered(s));
    cards(
        s,
        choices,
        picked,
        enabled,
        |source| (format!("{SOURCE}-{}", source_key(source)), source.words()),
        pick,
    )
}

/// A stack of cards for one answer, with the picked card ringed.
pub(super) fn radio_cards<T: Copy + Eq + 'static>(
    s: &App,
    choices: &[T],
    picked: T,
    label: impl Fn(T) -> (String, (&'static str, &'static str)),
    pick: impl Fn(&mut App, T, &mut Tx) + Copy + 'static,
) -> El {
    cards(s, choices, Some(picked), true, label, pick)
}

fn cards<T: Copy + Eq + 'static>(
    s: &App,
    choices: &[T],
    picked: Option<T>,
    enabled: bool,
    label: impl Fn(T) -> (String, (&'static str, &'static str)),
    pick: impl Fn(&mut App, T, &mut Tx) + Copy + 'static,
) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .children(choices.iter().map(|&source| {
            let (key, (label, detail)) = label(source);
            let detail = [detail.to_owned()];
            choice_card::choice_card(
                s,
                choice_card::Card {
                    key,
                    label,
                    detail: &detail,
                    mark: choice_card::Mark::Radio(Some(source) == picked),
                    current: Some(source) == picked,
                    aside: None,
                    note: None,
                    danger: false,
                },
                move |s, tx| pick(s, source, tx),
            )
            .disabled(!enabled)
            .focusable(enabled)
        }))
}

pub(crate) fn source_key(source: Source) -> &'static str {
    match source {
        Source::Words => "words",
        Source::PasskeyFile => "passkey",
        Source::PasswordFile => "password",
    }
}

/// The 24 masked word fields, a word that isn't in the word list marked
/// once it is no longer being typed.
fn word_grid(s: &InWindow, opened: &Opened) -> El {
    let window = s.id();
    let typing = opened.typing;
    let marked = move |at: usize, text: &str| rules::marked(text, typing == Some(at));
    secret_words::marked_grid(
        s,
        &opened.words,
        WORD,
        move |s, at| word_field(s, window, at),
        |_, _, _| false,
        Marks {
            marked: &marked,
            spoken: words::NOT_IN_LIST,
            focus: move |s: &mut App, at: usize, on: bool| typing_in(s, window, at, on),
        },
    )
}

fn word_field(s: &mut App, window: WindowId, at: usize) -> &mut TextEdit {
    s.editor_or_spare(|s| Some(opened_mut(s, window)?.words.field(at)))
}

/// A word field took the keyboard, or lost it.
fn typing_in(s: &mut App, window: WindowId, at: usize, on: bool) {
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let typing = match (on, opened.typing) {
        (true, _) => Some(at),
        (false, Some(was)) if was == at => None,
        (false, was) => was,
    };
    if opened.typing != typing {
        opened.typing = typing;
    }
}

/// The password field, under its name.
fn password_field(s: &InWindow, opened: &Opened, ready: bool) -> El {
    let window = s.id();
    masked_field(
        s,
        PASSWORD,
        words::PASSWORD,
        &opened.password,
        ready,
        move |s| s.editor_or_spare(|s| opened_mut(s, window).map(|opened| &mut opened.password)),
    )
}

pub(super) fn masked_field(
    s: &App,
    key: &'static str,
    label: &'static str,
    edit: &TextEdit,
    ready: bool,
    update: impl Fn(&mut App) -> &mut TextEdit + 'static,
) -> El {
    let p = &s.palette;
    let field = text_input(edit, BODY)
        .key(key)
        .label(label)
        .single_line()
        .secure()
        .a11y_value(HIDDEN_VALUE)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .w_full()
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .align_y(rune::Align::Center)
        .px(S10)
        .focus_visible_within_ring(crate::ui::scale::S2, 0., p.control_ring)
        .tab_index(BODY_TAB)
        .disabled(!ready)
        .on_edit(update);
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(text(label).font(LABEL).color(p.ink_2).a11y_hidden())
        .child(crate::ui::field(field, p))
}

/// The chosen file, and what it is.
fn file_box(s: &App, source: Source, file: &File) -> El {
    let line = match source {
        Source::PasswordFile => words::password_file_line(file.size),
        _ => words::passkey_file_line(file.size, file.passkey.as_deref()),
    };
    named_file(s, FILE, &file.name, &line)
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let mut foot = Foot::new([]);
    let mut body = Vec::new();
    let step = &opened.step;
    let title = match step {
        Step::Choose { source, .. } => {
            if transfer::progress(s, &mut body, &mut foot) {
                return frame(s, words::TITLE, body, foot);
            }
            if opened.target.joining {
                body.push(para(s, words::CHOOSE_NEW_BODY).key(LEAD));
            } else {
                body.push(para(s, words::CHOOSE_BODY).key(LEAD));
                body.push(para(s, words::OLD_WORDS).key(OLD_WORDS));
            }
            let chooser = transfer::Chooser::new(s, opened);
            chooser.draw(s, &mut body);
            body.push(
                sources(
                    s,
                    chooser.selected().is_none().then_some(*source),
                    !chooser.checking,
                )
                .key(SOURCE),
            );
            body.extend(
                opened
                    .picker_problem
                    .map(|line| notice(s, line, false).key(NOTICE)),
            );
            foot.cancel = true;
            if chooser.checking {
                foot.note = Some(transfer::rules::CHECKING.into());
            }
            foot.actions.push(chooser.continue_button(s, opened));
            words::TITLE
        }
        Step::Give {
            source,
            file,
            choosing,
            phase,
            notice: line,
            ..
        } => {
            let at_rest = *phase == Phase::Ready && !choosing;
            match source {
                Source::Words => {
                    body.push(para(s, words::WORDS_BODY).key(LEAD));
                    body.push(word_grid(s, opened).key(GRID));
                }
                Source::PasskeyFile => body.push(para(s, words::PASSKEY_BODY).key(LEAD)),
                Source::PasswordFile => body.push(para(s, words::PASSWORD_BODY).key(LEAD)),
            }
            body.extend(file.as_ref().map(|file| file_box(s, *source, file)));
            if *source == Source::PasswordFile {
                body.push(password_field(s, opened, at_rest).key(PASSWORD_FIELD));
            }
            body.extend(
                opened
                    .picker_problem
                    .or(*line)
                    .map(|line| notice(s, line, false).key(NOTICE)),
            );
            foot.cancel = true;
            foot.note = match phase {
                Phase::Passkey => Some(words::IN_PASSKEY_WINDOW.into()),
                Phase::Checking | Phase::Lost => Some(words::CHECKING.into()),
                Phase::Ready => None,
            };
            if source.file() {
                foot.actions.push(
                    foot_action(s, ANOTHER, words::CHOOSE_ANOTHER, Weight::Plain).bind(|el| {
                        el.focusable(at_rest)
                            .disabled(!at_rest)
                            .tab_index(BODY_TAB)
                            .press_on_return()
                            .cursor(if at_rest {
                                Cursor::Pointer
                            } else {
                                Cursor::Default
                            })
                            .on_press(choose_another)
                    }),
                );
            }
            foot.actions.push(button(
                s,
                CONTINUE,
                words::CONTINUE,
                step.ready(),
                continue_pressed,
            ));
            words::TITLE
        }
        Step::Done => {
            body.push(para(s, words::DONE_BODY).key(LEAD));
            if !opened.target.joining {
                body.push(para(s, words::DONE_OLD_WORDS).key(OLD_WORDS));
            }
            foot.actions
                .push(button(s, DONE, words::DONE, true, super::close));
            words::DONE_TITLE
        }
    };
    frame(s, title, body, foot)
}

fn frame(s: &InWindow, title: &'static str, body: Vec<El>, foot: Foot) -> Frame {
    Frame {
        width: WIDTH,
        label: title.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .children(body),
        foot,
    }
}

/// A card on the first step.
fn pick(s: &mut App, source: Source, tx: &mut Tx) {
    if page::transfer::visible(s).is_some_and(|state| state.checking() || state.attempt().is_some())
    {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if let Some(opened) = opened_mut(s, window) {
        opened.step.pick(source);
        opened.picker_problem = None;
        opened.transfer_choice = transfer::Choice::Manual;
    }
    tx.instant();
}

/// Continue on the first step: the word fields, or the system's window to
/// choose the file. Nothing is sent.
fn choice_made(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() {
        return;
    }
    if opened_in(s, window).is_some_and(|opened| {
        let chooser = transfer::Chooser::new(s, opened);
        chooser.checking || chooser.selected().is_some()
    }) {
        return;
    }
    let file_source = matches!(
        opened_in(s, window).map(|opened| &opened.step),
        Some(Step::Choose { source, .. }) if source.file()
    );
    // A window that only looks opens no chooser.
    if file_source && s.windows.get(window).gate.looks_only() {
        return;
    }
    let Some(chooser) = opened_mut(s, window).map(|opened| {
        opened.picker_problem = None;
        opened.step.choice_made()
    }) else {
        return;
    };
    match chooser {
        Some(_) => choose_file(s, window, tx),
        None => crate::ui::focus_when_shown(tx, secret_words::field_key(WORD, 0)),
    }
    tx.instant();
}

/// Choose another file…: the system's window again.
fn choose_another(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).gate.looks_only() {
        return;
    }
    if opened_mut(s, window)
        .and_then(|opened| opened.step.choose_another())
        .is_some()
    {
        choose_file(s, window, tx);
    }
    tx.instant();
}

/// Opens the system's window to choose a file. What the person picks is
/// read at once, up to the vault's limit, if the dialog still waits on this
/// chooser; the bytes stay in the dialog.
fn choose_file(s: &mut App, window: WindowId, tx: &mut Tx) {
    let attempt = page::next_attempt(s);
    if let Some(opened) = opened_mut(s, window) {
        opened.attempt = attempt;
        opened.picker_problem = None;
    }
    tx.open_file(
        FileDialogOptions {
            title: words::TITLE.into(),
            ..Default::default()
        },
        move |s: &mut App, answer, tx| {
            use crate::ui::file_dialog::{Kind, answer as picked};
            let answer = picked(answer, Kind::File, "recovery import: file picker");
            if !current(s, window, attempt) {
                return;
            }
            match answer {
                Ok(Some(path)) => chosen(s, window, &path),
                not_chosen => {
                    if let Some(opened) = opened_mut(s, window) {
                        opened.step.chooser_closed();
                        opened.picker_problem = not_chosen.err();
                    }
                }
            }
            tx.instant();
        },
    );
}

/// The file at `path` was chosen: it is read, and the step shows it.
fn chosen(s: &mut App, window: WindowId, path: &Path) {
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Some(source) = opened.step.source() else {
        return;
    };
    let bytes = read(path);
    let size = bytes.as_ref().map_or_else(
        || std::fs::metadata(path).map_or(0, |meta| meta.len() as usize),
        |bytes| bytes.bytes().len(),
    );
    let header = bytes
        .as_ref()
        .and_then(|bytes| PasskeyFile::read(bytes.bytes()));
    let usable = bytes.is_some() && (source != Source::PasskeyFile || header.is_some());
    let file = File {
        name: path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
        size,
        passkey: header.as_ref().map(rules::passkey_name),
    };
    secret_words::wipe(&mut opened.password);
    opened.file = bytes.filter(|_| usable);
    opened.step.file_chosen(file, usable);
}

/// The file's bytes, or none when it can't be read or is larger than the
/// vault opens.
fn read(path: &Path) -> Option<FileBytes> {
    match std::fs::File::open(path).and_then(FileBytes::read) {
        Ok(bytes) => bytes,
        Err(error) => {
            alfonso_core::log_line!("recovery import: the chosen file couldn't be read: {error}");
            None
        }
    }
}

/// Continue on the second step: the gate lets it through once, for
/// opening what the person gave and taking the key from it.
fn continue_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_in(s, window) else {
        return;
    };
    if !opened.step.ready() {
        return;
    }
    let operation = rules::operation(&opened.target.expect_id);
    if !allowed(s, CONTINUE, Some(operation), tx) {
        return;
    }
    let view = s.view_of(window).id.clone();
    let attempt = page::next_attempt(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Some(source) = opened.step.continue_pressed() else {
        return;
    };
    opened.view = Some(view);
    opened.attempt = attempt;
    let expect_id = opened.target.expect_id.clone();
    // The words stay in their fields, so a wrong one can be put right; the
    // request holds its own copy, which it wipes once sent. However many
    // there are, the vault decides whether they make the key.
    let request = match source {
        Source::Words => Some(wire::words_request(&expect_id, &opened.words.joined())),
        Source::PasswordFile => opened.file.as_ref().map(|file| {
            wire::password_file_request(&expect_id, file.bytes(), &opened.password.text)
        }),
        Source::PasskeyFile => None,
    };
    match (source, request) {
        (Source::PasskeyFile, _) => page::open_passkey_file(s, window, attempt),
        (_, Some(request)) => page::send(
            s,
            Call::Secret(request),
            Purpose::Import(window, attempt),
            tx,
        ),
        (_, None) => {}
    }
    tx.instant();
}
