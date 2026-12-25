//! The Add dialog's form for a catalog key the vault keeps as several
//! values, such as App Store Connect's: each field the vault lists under
//! the vault's label, a file field's Choose file… with the chosen file's
//! name, the optional name on a row of its own, the line under them, and
//! the vault's refusal. The values are kept as an install card's key form
//! keeps them (`super::super::key_form`), so both fill, read files and
//! clear them alike.

use alfonso_core::connect;
use alfonso_core::sign_ins::{gateway, key_fields};
use rune::{El, TextEdit, Tx, col, row, text, text_input};

use super::super::key_form::{self, Value};
use super::{FieldsForm, Form, editable, field_key as press_on_return, fields_creation};
use crate::dialog::Dialog;
use crate::panes::sign_ins::add::field_frame;
use crate::state::{App, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, S4, S12, S16, TEXT};

/// The Name field.
pub(in crate::panes::sign_ins) const NAME_FIELD: &str = "sign-ins-key-name";

/// The key of the field for the vault's field `at`: a text field, or a
/// file field's Choose file….
pub(in crate::panes::sign_ins) fn field_key(at: usize) -> String {
    format!("sign-ins-key-field-{at}")
}

/// Fits App Store Connect's longest label, “Private key (.p8)”, on one
/// line. Longer labels wrap rather than narrowing the fields.
const LABELS: f32 = 114.;

/// The form's fields and the lines under them, as the dialog's body.
pub(super) fn draw(s: &App, form: &FieldsForm) -> El {
    let p = &s.palette;
    let creation = fields_creation(&s.panes.sign_ins.vault, form.number);
    let refused = creation.and_then(|creation| creation.refused_name());
    let open = editable(s);
    let values = &form.values;
    let mut body = col()
        .key("sign-ins-create-form")
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12);
    for (at, (field, value)) in values.fields.iter().zip(&values.values).enumerate() {
        let marked = refused == Some(field.name.as_str());
        body = body.child(match value {
            Value::Text(edit) => {
                let marked = marked || !key_fields::fits(field, &edit.text);
                let number = form.number;
                labelled_with(
                    s,
                    &field.label,
                    framed(
                        s,
                        input(s, edit, &field_key(at), &field.label, "", marked, open).on_edit(
                            move |s: &mut App| s.editor_or_spare(|s| text_of(s, number, at)),
                        ),
                        marked,
                    ),
                    first_link(s, form, at),
                )
            }
            Value::File {
                name,
                too_large,
                picker_problem,
                ..
            } => labelled_with(
                s,
                &field.label,
                file_field(
                    s,
                    form.number,
                    at,
                    &field.label,
                    name.as_deref(),
                    picker_problem
                        .map(str::to_owned)
                        .or_else(|| (*too_large).then(|| connect::too_large(field.max_bytes))),
                    marked,
                    open,
                ),
                first_link(s, form, at),
            ),
        });
    }
    let number = form.number;
    let problem = key_fields::name_problem(&values.label.text);
    body = body.child(labelled(
        s,
        gateway::NAME,
        framed(
            s,
            input(
                s,
                &values.label,
                NAME_FIELD,
                gateway::NAME,
                key_fields::NAME_PLACEHOLDER,
                problem.is_some(),
                open,
            )
            .on_edit(move |s: &mut App| s.editor_or_spare(|s| name_of(s, number))),
            problem.is_some(),
        ),
    ));
    if key_fields::offers_local(&form.entry) {
        let local = form.this_computer_only;
        let available = s.data.module_names.local_token_keys();
        let note = if creation.is_some_and(|c| c.checking()) {
            "Checking where the vault saved this key…"
        } else if local && !available {
            "The vault can’t confirm support for local keys. Update or reconnect the vault before saving."
        } else if local {
            "The vault won’t sync this key to your other computers."
        } else {
            "The vault can sync this key to your other computers."
        };
        const LABEL: &str = "This computer only";
        body = body.child(
            row()
                .key("local-key-choice")
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S12)
                .child(
                    col()
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .gap(S4)
                        .child(
                            text(LABEL)
                                .font(BODY)
                                .color(p.ink)
                                .wrap_anywhere()
                                .a11y_hidden(),
                        )
                        .child(
                            text(note)
                                .font(TEXT)
                                .color(if local && !available {
                                    p.danger
                                } else {
                                    p.ink_2
                                })
                                .w_full()
                                .min_w(0.)
                                .wrap_anywhere()
                                .role("status"),
                        ),
                )
                .child(
                    crate::ui::kit::switch(s, LABEL, local, open, move |s, tx| {
                        if !tx.key_repeat()
                            && editable(s)
                            && let Some(form) = form_of(s, number)
                            && form.this_computer_only == local
                            && key_fields::offers_local(&form.entry)
                        {
                            form.this_computer_only = !local;
                            tx.instant();
                        }
                    })
                    .key(super::LOCAL_KEY),
                ),
        );
    }
    body.children(problem.map(|reason| {
        text(reason)
            .font(TEXT)
            .color(p.danger)
            .w_full()
            .min_w(0.)
            .wrap_anywhere()
            .role("status")
    }))
    .child(
        text(key_fields::NOTE)
            .font(TEXT)
            .color(p.ink_2)
            .w_full()
            .min_w(0.)
            .wrap_anywhere(),
    )
    .children(
        creation
            .and_then(|creation| creation.problem())
            .map(|problem| {
                text(problem)
                    .font(BODY)
                    .color(p.danger)
                    .w_full()
                    .min_w(0.)
                    .wrap_anywhere()
                    .role("status")
            }),
    )
}

/// `control` with the field's label before it, in the column every field
/// of the form lines up on. The control speaks its own label.
fn labelled(s: &App, label: &str, control: El) -> El {
    labelled_with(s, label, control, None)
}

/// [`labelled`] with `link` at the row's right end, after `control`.
fn labelled_with(s: &App, label: &str, control: El, link: Option<El>) -> El {
    let row = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            text(label)
                .font(TEXT)
                .color(s.palette.ink_3)
                .w(LABELS)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .child(control);
    match link {
        Some(link) => row.child(link),
        None => row,
    }
}

/// The link to the page where the entry's provider makes its key, on the
/// first field's label line only: one link for the whole form. A key with
/// file fields has one only when the service gives an address.
fn first_link(s: &App, form: &FieldsForm, at: usize) -> Option<El> {
    if at != 0 {
        return None;
    }
    let url = form.entry.key_url.clone()?;
    let number = form.number;
    let for_check = url.clone();
    key_form::link(
        s,
        key_form::link_key(&field_key(0)),
        Some(&url),
        &form.entry.display_name,
        None,
        move |s: &App| match s.panes.sign_ins.create.as_ref() {
            Some(Form::Fields(form)) if form.number == number => {
                form.entry.key_url.as_deref() == Some(for_check.as_str())
            }
            _ => false,
        },
    )
}

/// A text field in the frame every field of the dialog has, ringed in the
/// danger colour while `marked`.
fn framed(s: &App, field: El, marked: bool) -> El {
    field_frame(s, field, marked)
}

/// A text field for one value. `marked` when the vault refused the value,
/// it is longer than the field takes, or (for the name) it isn't a name
/// the vault keeps a key under. Return presses Add key once the form is
/// complete. While the form's write is on its way, or its lost answer
/// waits for Try again, it takes no typing.
fn input(
    s: &App,
    edit: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    marked: bool,
    open: bool,
) -> El {
    let p = &s.palette;
    let mut field = text_input(edit, BODY)
        .key(key.to_owned())
        .label(label.to_owned())
        .single_line()
        .placeholder(placeholder.to_owned(), p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .focusable(open)
        .on_input_key(press_on_return);
    if marked {
        field = field.invalid(true);
    }
    field
}

/// A file field: Choose file…, compact beside the field as a button that
/// helps fill a field is, then the chosen file's name, and under them the
/// sentence saying a chosen file is too large. The button speaks the
/// field's label with its own words, since the label beside it is only for
/// the eye.
#[allow(clippy::too_many_arguments)]
fn file_field(
    s: &App,
    number: u64,
    at: usize,
    label: &str,
    name: Option<&str>,
    too_large: Option<String>,
    marked: bool,
    open: bool,
) -> El {
    let p = &s.palette;
    let chosen = name.filter(|_| too_large.is_none()).map(|name| {
        text(name.to_owned())
            .font(TEXT)
            .color(if marked { p.danger } else { p.ink_3 })
            .min_w(0.)
            .shrink()
            .truncate()
    });
    col()
        .grow(1.)
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .center_y()
                .child(
                    crate::panes::sign_ins::list::command(
                        s,
                        connect::CHOOSE_FILE,
                        Weight::Plain,
                        Size::Compact,
                        open,
                        move |s: &mut App, tx: &mut Tx| choose_file(s, number, at, tx),
                    )
                    .press_on_return()
                    .key(field_key(at))
                    .label(format!("{label}: {}", connect::CHOOSE_FILE)),
                )
                .children(chosen),
        )
        .children(too_large.map(|words| {
            text(words)
                .font(TEXT)
                .color(p.danger)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .role("status")
        }))
}

/// The open fields form, while it is the one opened under `number`.
fn form_of(s: &mut App, number: u64) -> Option<&mut FieldsForm> {
    match s.panes.sign_ins.create.as_mut()? {
        Form::Fields(form) if form.number == number => Some(form),
        _ => None,
    }
}

/// The text of field `at` of the form opened under `number`, for its
/// editor, while that form is open and takes typing.
fn text_of(s: &mut App, number: u64, at: usize) -> Option<&mut TextEdit> {
    if !editable(s) {
        return None;
    }
    match form_of(s, number)?.values.values.get_mut(at)? {
        Value::Text(edit) => Some(edit),
        Value::File { .. } => None,
    }
}

fn name_of(s: &mut App, number: u64) -> Option<&mut TextEdit> {
    if !editable(s) {
        return None;
    }
    Some(&mut form_of(s, number)?.values.label)
}

/// Choose file… on file field `at` of the form opened under `number`: the
/// computer's file chooser, whose answer is read only while that same
/// form is still open in this window's dialog, uncovered and taking
/// values. An answer that comes after the form closed, or after Back and
/// Continue opened the form again, is dropped.
pub(in crate::panes::sign_ins) fn choose_file(s: &mut App, number: u64, at: usize, tx: &mut Tx) {
    if tx.key_repeat() || !editable(s) || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = form_of(s, number) else {
        return;
    };
    form.values.set_file_problem(at, None);
    crate::chat::files::pick_files(s, tx, "Choose file", move |s, answer, tx| {
        if let Err(error) = &answer {
            use alfonso_core::panes::picker::{Kind, unavailable};
            if s.windows.has(window)
                && matches!(
                    s.windows.get(window).dialog.as_ref(),
                    Some(Dialog::AddSignIn(_))
                )
                && editable(s)
                && let Some(form) = form_of(s, number)
            {
                form.values
                    .set_file_problem(at, Some(unavailable(Kind::File, error)));
            }
            return;
        }
        let Ok(Some(paths)) = answer else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        if chosen(s, window, number, at, &path) {
            tx.instant();
        }
    });
}

/// The file at `path` was chosen, in `window`, for file field `at` of the
/// form opened under `number`. It is read, no further than the field
/// allows, only while `window` still shows that form in the Add dialog and
/// the form takes values; its bytes are never logged. Returns whether the
/// form changed.
pub(in crate::panes::sign_ins) fn chosen(
    s: &mut App,
    window: WindowId,
    number: u64,
    at: usize,
    path: &std::path::Path,
) -> bool {
    let shown = s.windows.has(window)
        && matches!(
            s.windows.get(window).dialog.as_ref(),
            Some(Dialog::AddSignIn(_))
        );
    if !shown || !editable(s) {
        return false;
    }
    let Some((name, file)) =
        form_of(s, number).and_then(|form| key_form::read_file(&form.values, at, path))
    else {
        return false;
    };
    let Some(form) = form_of(s, number) else {
        return false;
    };
    form.values.choose(at, name, file);
    true
}
