//! The vault's sign-in that the list's Continue started, as a step of the
//! dialog: the key to type, the browser page to finish on, or the code to
//! type there, with what the vault said went wrong. Its controls act
//! through the same calls as a row's sign-in (`session`), and the foot
//! holds Back, Cancel and the step's own action.

use alfonso_core::sign_ins::state::{Panel, PanelPhase, WriteId};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::login::{Mode, Provider, ProviderMode};
use rune::{El, Key, KeyEvent, TextEdit, Tx, row, text, text_input};

use super::super::key_form;
use super::super::list::command;
use super::super::personal;
use super::super::session::{self, Face};
use super::{
    Pick, add_panel, body, body_line, entry, field_row_with, labelled, primary_button, problem,
    step_frame,
};
use crate::dialog::{FootAction, Frame};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, FIGURE, S8};

/// Whether the step's key field takes the keyboard: the vault asks for a
/// key, or refused the one typed.
pub(in crate::panes::sign_ins) fn takes_key(panel: &Panel) -> bool {
    key_face(panel.phase())
}

fn key_face(phase: &PanelPhase) -> bool {
    matches!(
        phase,
        PanelPhase::Live(Mode::Key)
            | PanelPhase::Failed {
                key_rejected: true,
                ..
            }
    )
}

/// The step to show: the flow's own sign-in, or the sample a scene
/// draws in its place.
pub(super) fn face(s: &App) -> Option<Face<'_>> {
    let state = &s.panes.sign_ins;
    add_panel(&state.vault).map(Face::from).or_else(|| {
        let name = started(s).map_or("", |entry| entry.display_name.as_str());
        state.preview.and_then(|scene| scene.add_step(name))
    })
}

/// The catalog entry the list started, while the list still has it picked.
fn started(s: &App) -> Option<&Provider> {
    s.panes
        .sign_ins
        .add
        .as_ref()
        .and_then(|picker| match &picker.entry {
            Some(Pick::Provider(id)) => entry(s, id),
            _ => None,
        })
}

/// The step's title, from the entry the list started: adding its key, or
/// signing in to it. A sign-in the list no longer knows the entry of keeps
/// the vault's own words.
fn title(s: &App, face: &Face<'_>) -> String {
    match started(s) {
        Some(entry) => words::add_step_title(entry.mode == ProviderMode::Key, &entry.display_name),
        None => face
            .words
            .as_ref()
            .map_or(words::SIGNING_IN.to_owned(), |w| w.title.to_string()),
    }
}

pub(super) fn frame(s: &App, face: Face<'_>) -> Frame {
    let title = title(s, &face);
    let (body, cancel, primary) = parts(s, face);
    step_frame(s, title, body, cancel, primary)
}

/// What a step shows of the vault's sign-in `face`, whichever dialog shows
/// it: its body, the words on its Cancel, and its own action, if any.
pub(in crate::panes::sign_ins) fn parts(
    s: &App,
    face: Face<'_>,
) -> (El, &'static str, Option<FootAction>) {
    let keyed = key_face(&face.phase);
    let failure = matches!(
        face.phase,
        PanelPhase::Failed {
            key_rejected: false,
            ..
        } | PanelPhase::UnknownMode
    );
    let id = face.id;
    // A sign-in made with the person's own app finishes in the browser on
    // this computer: the vault hears the browser's answer itself, so its
    // step offers no field to paste an address into and no Continue.
    let browser_only = face.personal && face.phase == PanelPhase::Live(Mode::Loopback);
    let mut lines = Vec::new();
    match &face.phase {
        PanelPhase::Starting => lines.push(body_line(s, words::SIGNING_IN).role("status")),
        _ if browser_only => {
            lines.push(body_line(s, personal::BROWSER_STEP));
            lines.extend(page(s, &face));
            lines.extend(face.problem.map(|message| problem(s, message)));
        }
        _ if keyed => {
            // What the vault asks a person to read before entering this
            // provider's key stands under the form's explanation and above
            // the field's label, before anything is typed. It never holds
            // saving back and asks nothing.
            let note = started(s).and_then(|entry| entry.note.as_deref());
            if let Some(note) = note {
                if let Some(w) = &face.words {
                    lines.push(body_line(s, &w.text));
                }
                lines.push(key_form::note(s, note).key("sign-ins-add-key-note"));
            }
            lines.push(secret(
                s,
                &face,
                words::API_KEY,
                words::KEY_PLACEHOLDER,
                key_link(s, &face),
            ));
            if let Some(account) = face.account_id {
                lines.push(labelled(
                    s,
                    words::ACCOUNT_ID,
                    text(account)
                        .font(BODY.mono())
                        .color(s.palette.ink)
                        .min_w(0.)
                        .wrap_anywhere()
                        .label(format!("{}: {account}", words::ACCOUNT_ID)),
                ));
            }
            // A refusal says what to change; otherwise the line says the
            // vault checks the key before it saves it, unless that line
            // already stands above the field with the provider's note.
            lines.extend(match face.problem {
                Some(message) => Some(problem(s, message)),
                None if note.is_none() => face.words.as_ref().map(|w| body_line(s, &w.text)),
                None => None,
            });
        }
        PanelPhase::Live(Mode::Loopback | Mode::Paste) => {
            lines.extend(face.words.as_ref().map(|w| body_line(s, &w.text)));
            lines.extend(page(s, &face));
            lines.push(secret(
                s,
                &face,
                words::CALLBACK,
                words::CALLBACK_PLACEHOLDER,
                None,
            ));
            lines.extend(face.problem.map(|message| problem(s, message)));
        }
        PanelPhase::Live(Mode::Device) => {
            lines.extend(face.words.as_ref().map(|w| body_line(s, &w.title)));
            lines.extend(face.words.as_ref().map(|w| body_line(s, &w.text)));
            lines.extend(face.verification.map(|address| body_line(s, address)));
            lines.extend(face.code.map(|code| {
                text(code)
                    .font(FIGURE.mono())
                    .color(s.palette.ink)
                    .min_w(0.)
                    .wrap_anywhere()
            }));
            lines.extend(face.problem.map(|message| problem(s, message)));
            lines.push(
                row()
                    .min_w(0.)
                    .flex_wrap()
                    .gap(S8)
                    .children(face.code.map(|_| {
                        control(s, words::COPY_CODE, session::COPY, id, session::copy_code)
                    }))
                    .children(page(s, &face)),
            );
        }
        // A failed sign-in's words already carry the vault's refusal in
        // place of their own text, so the refusal is drawn from one of the
        // two, never both: drawing each showed the same sentence twice.
        _ => {
            lines.extend(match face.problem {
                Some(message) => Some(problem(s, message)),
                None => face.words.as_ref().map(|w| problem(s, &w.text)),
            });
        }
    }
    let primary = if let Some(label) = face.retry {
        Some(action(
            s,
            label,
            session::RETRY,
            true,
            id,
            session::start_again,
        ))
    } else if face.submit.is_some() && !browser_only {
        let typed = face.sample_key
            || (s.panes.sign_ins.secret.belongs_to(id) && !s.panes.sign_ins.secret.empty());
        let label = if keyed {
            words::SAVE_KEY
        } else {
            words::CONTINUE
        };
        Some(action(
            s,
            label,
            session::SUBMIT,
            typed,
            id,
            session::submit_secret,
        ))
    } else {
        None
    };
    let cancel = if failure { words::CLOSE } else { words::CANCEL };
    (body(lines), cancel, primary)
}

/// A session may have a code but no link. Don't offer a missing page.
fn page(s: &App, face: &Face<'_>) -> Option<El> {
    (face.page || face.copy_link).then(|| {
        row()
            .min_w(0.)
            .gap(S8)
            .flex_wrap()
            .children(face.page.then(|| {
                control(
                    s,
                    words::OPEN_PAGE,
                    session::PAGE,
                    face.id,
                    session::open_page,
                )
            }))
            .children(face.copy_link.then(|| {
                control(
                    s,
                    words::COPY_LINK,
                    session::COPY_LINK,
                    face.id,
                    session::copy_link,
                )
            }))
    })
}

/// A button in the step's body that acts on the sign-in `id`. It helps with
/// the sign-in rather than ending it, so it stays compact.
fn control(
    s: &App,
    label: &str,
    key: &'static str,
    id: Option<WriteId>,
    pick: fn(&mut App, WriteId, &mut Tx),
) -> El {
    command(
        s,
        label,
        Weight::Plain,
        Size::Compact,
        true,
        move |s: &mut App, tx: &mut Tx| {
            if let Some(id) = id {
                pick(s, id, tx);
            }
        },
    )
    .key(key)
}

/// The step's primary action in the foot, acting on the sign-in `id`.
fn action(
    s: &App,
    label: &str,
    key: &'static str,
    ready: bool,
    id: Option<WriteId>,
    pick: fn(&mut App, WriteId, &mut Tx),
) -> FootAction {
    primary_button(s, key, label, ready, move |s: &mut App, tx: &mut Tx| {
        if let Some(id) = id {
            pick(s, id, tx);
        }
    })
}

/// The link to the page where the picked key's provider makes it, when the
/// catalog gives one. Only Add's own key step offers it.
fn key_link(s: &App, face: &Face<'_>) -> Option<rune::El> {
    if face.personal {
        return None;
    }
    let entry = started(s)?;
    let url = entry.key_url.clone()?;
    let id = face.id;
    let for_check = url.clone();
    key_form::link(
        s,
        key_form::link_key(session::SECRET),
        Some(&url),
        &entry.display_name,
        None,
        move |s: &App| {
            let panel_ok = match id {
                Some(id) => s
                    .panes
                    .sign_ins
                    .vault
                    .panel()
                    .is_some_and(|panel| panel.id() == id && key_face(panel.phase())),
                None => true,
            };
            panel_ok
                && started(s).and_then(|entry| entry.key_url.as_deref()) == Some(for_check.as_str())
        },
    )
}

/// The field the key, or the page's code or address, is typed into. What
/// is typed belongs to this sign-in alone, and leaves the field with the
/// press that sends it.
fn secret(s: &App, face: &Face<'_>, label: &str, placeholder: &str, link: Option<rune::El>) -> El {
    let p = &s.palette;
    let id = face.id;
    let sample = TextEdit::new(if face.sample_key {
        "example-key-for-the-picture"
    } else {
        ""
    })
    .secure();
    let held = &s.panes.sign_ins.secret;
    let value = if held.belongs_to(id) {
        &held.text
    } else {
        &sample
    };
    let mut field = text_input(value, BODY)
        .key(session::SECRET)
        .label(label.to_owned())
        .single_line()
        .placeholder(placeholder.to_owned(), p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .secure()
        .a11y_value(words::HIDDEN_VALUE)
        .focusable(true)
        .on_input_key(move |s: &mut App, event, tx| {
            if event.mods != rune::Mods::default() || event.key != Key::Enter {
                return false;
            }
            if !tx.key_repeat()
                && let Some(id) = id
            {
                session::submit_secret(s, id, tx);
            }
            true
        });
    if face.submit.is_some()
        && let Some(id) = id
    {
        field = field.on_edit(move |s: &mut App| {
            if s.panes
                .sign_ins
                .vault
                .panel()
                .is_none_or(|panel| panel.id() != id || panel.submission().is_none())
            {
                s.wake_for_poll();
            }
            s.panes.sign_ins.secret.editor(id)
        });
    }
    if id.is_none() {
        field = field.autofocus();
    }
    field_row_with(s, label, field, false, link)
}

/// Keys the step takes outside its text field: c copies the code, s starts
/// a failed sign-in again.
pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(panel) = add_panel(&s.panes.sign_ins.vault) else {
        return false;
    };
    let id = panel.id();
    let Key::Text(letter) = &event.key else {
        return false;
    };
    if tx.focused() == Some(session::SECRET) {
        return false;
    }
    let pick = match letter.as_str() {
        "c" if panel.device_code().is_some() => session::copy_code,
        "s" if panel.start_again_label().is_some() => session::start_again,
        _ => return false,
    };
    if !tx.key_repeat() {
        pick(s, id, tx);
    }
    true
}
