//! Drawing a key an automation waits for in its details: the line that says
//! which key, Add key… at its end, and under it the form the button opened.
//! The form is the one an install card opens under a row, drawn by the same
//! code; a single key's step looks as it does there.

use std::rc::{Rc, Weak};

use alfonso_core::connect::ADD_KEY;
use alfonso_core::panes::flows as rules;
use alfonso_core::sign_ins::state::{Close, FlowKey, FlowStep};
use alfonso_core::sign_ins::{key_name, words};
use alfonso_core::wire::flows::KeyNeeded;
use alfonso_core::wire::login::Mode;
use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col};

use super::super::connect::{self, Of};
use super::super::key_form;
use super::super::{list, note, session};
use super::{
    Offer, Open, can_add, can_save, dismiss, form_escape, form_key, media_answered, offered,
    open_in, usable_name,
};
use crate::panes::flow_details::{fact_row, keys_shown};
use crate::panes::flows::line;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Painted, Size, Weight};
use crate::ui::scale::{BODY, S4, S6, S8, S10};
use crate::ui::{REGULAR, key_cap};

/// The field a single key is typed in.
pub(super) const FIELD: &str = "flow-key-field";
pub(super) const SAVE: &str = "flow-key-save";
/// The field for the name of a single key whose own name is taken, and the
/// button that starts again under it.
pub(super) const NAME: &str = "flow-key-name";
pub(super) const CONTINUE: &str = "flow-key-continue";
pub(super) const RETRY: &str = "flow-key-retry";
/// The line that says another sign-in is open.
pub(super) const WAITS: &str = "flow-key-waits";
/// The button that leaves the form: Cancel, or Close once nothing can follow.
pub(super) const LEAVE: &str = "flow-key-leave";

/// The Add key… buttons a pane drew last, each with the press it stands for.
/// A press that began on one button never lands on another drawn in its
/// place, even for a key that reads the same.
#[derive(Default)]
pub(crate) struct Buttons {
    drawn: Vec<(KeyNeeded, Weak<Painted<Offer>>)>,
    revision: u64,
}

impl Buttons {
    fn bind(&mut self, offer: Offer) -> Rc<Painted<Offer>> {
        self.drawn.retain(|(_, drawn)| drawn.strong_count() > 0);
        let key = offer.held.key();
        let at = match self.drawn.iter().position(|(drawn, _)| drawn == key) {
            Some(at) => at,
            None => {
                self.drawn.push((key.clone(), Weak::new()));
                self.drawn.len() - 1
            }
        };
        Painted::bind(&mut self.drawn[at].1, &mut self.revision, offer, ADD_KEY)
    }
}

/// The key of the button for `asked` in pane `pane`. It stands for all that
/// tells one key from another, some of which is long and none of which is
/// for a log to show.
pub(super) fn button_key(pane: u64, asked: &KeyNeeded) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    asked.hash(&mut hasher);
    format!("flow-key-add-{pane}-{:016x}", hasher.finish())
}

/// What the button for `asked` would do, while it is offered in `window`.
fn offer(s: &App, window: WindowId, asked: &KeyNeeded) -> Option<Offer> {
    Some(Offer {
        definition: offered(s, window, &asked.key)?,
        held: s.data.flows.hold_key(asked, s.app_clock_ms())?,
    })
}

/// The details' line for `asked` in pane `pane`, and all that belongs to it.
pub(crate) fn row(s: &InWindow, pane: u64, asked: KeyNeeded, buttons: &mut Buttons) -> El {
    let vault = &s.panes.sign_ins.vault;
    let described = vault.flow_service_name(&asked.key.provider);
    let fact = rules::key_fact(asked.clone(), described);
    let spoken = format!("Add key for {}", fact.value);
    let line = fact_row(s, fact);
    if let Some(open) = open_in(s, s.id(), pane).filter(|open| *open.key() == asked) {
        // While its form is open, the form's own buttons stand in for it.
        return col()
            .w_full()
            .min_w(0.)
            .mt(S4)
            .gap(S8)
            .child(line)
            .children(form(s, open));
    }
    let Some(offer) = offer(s, s.id(), &asked) else {
        return line;
    };
    let waits = vault.sign_in_open();
    let button = if vault.flow_key_may_open() {
        let drawn = buttons.bind(offer);
        let (revision, rect) = (drawn.revision, drawn.rect.clone());
        let press = move |s: &mut App, tx: &mut Tx| {
            if drawn.painted() {
                super::open(s, pane, &drawn.action, tx);
            }
        };
        let button = add_button(s, pane, &asked, spoken, true, press).drawn_rect_into(&rect);
        rune::row()
            .key(format!("flow-key-{revision}"))
            .child(button)
    } else {
        // The vault takes one sign-in or new key at a time, wherever in the
        // app it was started. This button has no press to keep to one offer.
        let button = add_button(s, pane, &asked, spoken, false, |_: &mut App, _: &mut Tx| {});
        rune::row().key("flow-key-waiting").child(button)
    };
    let line = rune::row()
        .w_full()
        .min_w(0.)
        // The button is taller than the words of the lines above it.
        .mt(S4)
        .center_y()
        .gap(S10)
        .child(line.grow(1.).shrink())
        .child(button);
    if !waits {
        return line;
    }
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(line)
        .child(connect::another_open(s, WAITS.into()))
}

fn add_button(
    s: &App,
    pane: u64,
    asked: &KeyNeeded,
    spoken: String,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    list::command(s, ADD_KEY, Weight::Plain, Size::Compact, enabled, press)
        .press_on_return()
        .key(button_key(pane, asked))
        .label(spoken)
}

/// The form open in pane `pane` once the line it stood under has gone: it
/// waits for the answer to a key already sent, or shows how that ended.
/// `drawn` are the keys whose lines the pane shows.
pub(crate) fn left_open(s: &InWindow, pane: u64, drawn: &[KeyNeeded]) -> Option<El> {
    let open = open_in(s, s.id(), pane).filter(|open| !drawn.contains(open.key()))?;
    form(s, open)
}

fn form(s: &InWindow, open: &Open) -> Option<El> {
    let vault = &s.panes.sign_ins.vault;
    let opening = open.opening;
    let form = vault.flow_key().filter(|form| form.opening() == opening)?;
    let of = Of::Flow(opening);
    // Drawn as Sign-ins & keys draws them, but in this form's own box: there
    // the row they open under is their frame and names the service.
    let boxed = |step: El| {
        let title = words::panel(Mode::Key, form.service(), form.service()).title;
        session::step_box(s, format!("flow-key-step-{opening}"), &title).child(step.pb(0.))
    };
    let body = match (form.step(), &open.values) {
        (FlowStep::Media, _) => boxed(connect::media_step(s, &of, open.media, None)),
        (FlowStep::Fields, Some(values)) => {
            boxed(connect::key_form(s, &of, values, open.asks_media, None))
        }
        _ => key_step(s, form, open),
    };
    Some(
        col()
            .key(form_key(opening))
            .w_full()
            .min_w(0.)
            .child(body)
            .on_key(move |s: &mut App, event, tx| form_escape(s, opening, event, tx)),
    )
}

/// A single key's step, and the words any form ends in: the key field or the
/// Name field while there is one, what went wrong or what happens next, and
/// the buttons. Once a name was chosen it stands above the key it is for.
fn key_step(s: &App, form: &FlowKey, open: &Open) -> El {
    let opening = open.opening;
    let naming = form.step() == FlowStep::Name;
    let wording = words::panel(Mode::Key, form.service(), form.service());
    let name = open.name.text.trim();
    let wrong = naming.then(|| form.name_problem(name)).flatten();
    let caption = naming.then(|| form.name_caption()).flatten();
    let takes_key = open.key_field;
    let sends = s.panes.sign_ins.vault.flow_key_may_send(opening);
    // What the vault asks a person to read before entering this provider's
    // key stands under the form's explanation and over the field's label,
    // before anything is typed, and never holds saving back.
    let provider_note = takes_key
        .then(|| s.panes.sign_ins.vault.flow_key_note(form.provider()))
        .flatten();
    // A refusal or caption still stands under the field; the form's own
    // explanation does too unless it already stands above the field's note.
    let words_below = if let Some(message) = form.problem().or(wrong.as_deref()) {
        Some(session::problem_line(s, message))
    } else if let Some(caption) = caption.as_ref().filter(|_| provider_note.is_some()) {
        Some(note(s, caption.as_str()))
    } else if provider_note.is_none() {
        Some(note(s, caption.as_deref().unwrap_or(&wording.text)))
    } else {
        None
    };
    session::step_box(s, format!("flow-key-step-{opening}"), &wording.title)
        .children(naming.then(|| name_field(s, open)))
        .children((!naming && form.asks_name()).then(|| {
            let chosen = line(name, BODY.size, REGULAR, s.palette.ink)
                .label(format!("{}: {name}", key_name::NAME))
                .wrap_anywhere();
            // It takes the room the label leaves, as a field does: a long
            // name would otherwise narrow the label.
            let chosen = col().w(0.).grow(1.).min_w(0.).child(chosen);
            session::field_line(s, key_name::NAME, chosen).key("flow-key-chosen-name")
        }))
        .children(provider_note.into_iter().flat_map(|words| {
            [
                note(s, &wording.text).key("flow-key-explanation"),
                key_form::note(s, words).key("flow-key-note"),
            ]
        }))
        .children(takes_key.then(|| key_field(s, form, open)))
        .children(words_below.map(|words| words.key("flow-key-words")))
        .children(
            ((naming || form.retry_label().is_some()) && s.panes.sign_ins.vault.sign_in_open())
                .then(|| connect::another_open(s, WAITS.into())),
        )
        .child(
            rune::row()
                .key("flow-key-buttons")
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gap(S8)
                .child(action(
                    s,
                    form.leave_label(),
                    LEAVE,
                    session::DISMISSES,
                    Some("Esc"),
                    true,
                    move |s, tx| dismiss(s, opening, Close::Panel, tx),
                ))
                .children(form.retry_label().map(|label| {
                    action(s, label, RETRY, session::ENDS, None, sends, move |s, tx| {
                        super::retry(s, opening, tx)
                    })
                }))
                .children(naming.then(|| {
                    action(
                        s,
                        words::CONTINUE,
                        CONTINUE,
                        session::ENDS,
                        Some("Return"),
                        usable_name(s, opening).is_some(),
                        move |s, tx| super::rename(s, opening, tx),
                    )
                }))
                .children(takes_key.then(|| {
                    action(
                        s,
                        words::SAVE_KEY,
                        SAVE,
                        session::ENDS,
                        Some("Return"),
                        can_save(s, opening),
                        move |s, tx| super::save(s, opening, tx),
                    )
                })),
        )
}

/// A button of a single key's step, with the key that presses it beside it.
/// Return presses it too while it has the keyboard.
fn action(
    s: &App,
    label: &str,
    key: &'static str,
    (weight, size): (Weight, Size),
    hint: Option<&str>,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    rune::row()
        .key(format!("{key}-slot"))
        .min_w(0.)
        .center_y()
        .gap(S6)
        .child(
            list::command(s, label, weight, size, enabled, press)
                .press_on_return()
                .key(key),
        )
        .children(hint.map(|key| key_cap(key, &s.palette).a11y_hidden()))
}

/// The Name field of a single key, with the label and the placeholder of the
/// Add form's.
fn name_field(s: &App, open: &Open) -> El {
    let opening = open.opening;
    let field = session::input(s, &open.name, NAME, key_name::NAME, key_name::PLACEHOLDER)
        .on_input_key(move |s: &mut App, event, tx| step_key(s, opening, event, tx, super::rename))
        .on_edit(move |s: &mut App| s.editor_or_spare(|s| super::name_edit(s, opening)));
    session::field_line(s, key_name::NAME, session::input_row(s, field)).key("flow-key-name-entry")
}

/// A key pressed in a field of form `opening`: Return runs `send`, once
/// however long it is held, and Esc closes the form.
fn step_key(
    s: &mut App,
    opening: u64,
    event: &KeyEvent,
    tx: &mut Tx,
    send: fn(&mut App, u64, &mut Tx),
) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    match event.key {
        Key::Escape => dismiss(s, opening, Close::Escape, tx),
        Key::Enter if !tx.key_repeat() => send(s, opening, tx),
        Key::Enter => {}
        _ => return false,
    }
    true
}

/// The field a single key is typed in. It has the keyboard from the press
/// on, and takes typing once the vault's step is open.
fn key_field(s: &App, form: &FlowKey, open: &Open) -> El {
    let opening = open.opening;
    let typed_for = form.key_field();
    let empty = TextEdit::default().secure();
    let value = if open.secret.belongs_to(typed_for) {
        &open.secret.text
    } else {
        &empty
    };
    let mut field = session::input(s, value, FIELD, words::API_KEY, words::KEY_PLACEHOLDER)
        .secure()
        .a11y_value(words::HIDDEN_VALUE)
        .focusable(true)
        .on_input_key(move |s: &mut App, event, tx| step_key(s, opening, event, tx, super::save));
    if let Some(id) = typed_for {
        field = field
            .on_edit(move |s: &mut App| s.editor_or_spare(|s| super::secret_edit(s, opening, id)));
    }
    session::field_line_with(
        s,
        words::API_KEY,
        session::input_row(s, field),
        flow_link(s, form),
    )
    .key("flow-key-entry")
}

/// The link to the page where the provider makes this key, when its
/// description gives an address.
fn flow_link(s: &App, form: &FlowKey) -> Option<El> {
    let url = s
        .panes
        .sign_ins
        .vault
        .flow_key_url(form.provider())?
        .to_owned();
    let opening = form.opening();
    let provider = form.provider().to_owned();
    let for_check = url.clone();
    key_form::link(
        s,
        key_form::link_key(FIELD),
        Some(&url),
        form.service(),
        None,
        move |s: &App| {
            let vault = &s.panes.sign_ins.vault;
            vault
                .flow_key()
                .is_some_and(|form| form.opening() == opening)
                && vault.flow_key_url(&provider) == Some(for_check.as_str())
        },
    )
}

/// The controls Tab stops at in pane `pane`, in the order drawn: each key's
/// button while it can be pressed, or the controls of its open form.
pub(super) fn stops(s: &App, window: WindowId, pane: u64) -> Vec<String> {
    let keys = keys_shown(s, window, s.app_clock_ms());
    let open = open_in(s, window, pane);
    let may_open = s.panes.sign_ins.vault.flow_key_may_open();
    let mut stops = Vec::new();
    for asked in &keys {
        if let Some(open) = open.filter(|open| open.key() == asked) {
            stops.extend(form_stops(s, open));
        } else if may_open && offered(s, window, &asked.key).is_some() {
            stops.push(button_key(pane, asked));
        }
    }
    if let Some(open) = open.filter(|open| !keys.contains(open.key())) {
        stops.extend(form_stops(s, open));
    }
    stops
}

fn form_stops(s: &App, open: &Open) -> Vec<String> {
    let vault = &s.panes.sign_ins.vault;
    let opening = open.opening;
    let Some(form) = vault.flow_key() else {
        return Vec::new();
    };
    let of = Of::Flow(opening);
    let sends = vault.flow_key_may_send(opening);
    let mut stops = Vec::new();
    match (form.step(), &open.values) {
        (FlowStep::Media, _) => {
            stops.extend([of.media_key(), of.cancel_key()]);
            stops.extend(sends.then(|| of.continue_key()));
        }
        (FlowStep::Fields, Some(values)) => {
            for at in 0..values.fields.len() {
                stops.push(of.field_key(at));
                if at == 0
                    && let Some(key) = of.first_link_key(s)
                {
                    stops.push(key);
                }
            }
            stops.push(of.label_key());
            let asks_media = open.asks_media && !media_answered(s, opening);
            stops.extend(asks_media.then(|| of.media_key()));
            stops.push(of.cancel_key());
            stops.extend(can_add(s, opening).then(|| of.add_key()));
        }
        (FlowStep::Name, _) => {
            stops.extend([NAME, LEAVE].map(str::to_owned));
            stops.extend(usable_name(s, opening).map(|_| CONTINUE.to_owned()));
        }
        _ => {
            stops.extend(open.key_field.then(|| FIELD.to_owned()));
            if open.key_field && vault.flow_key_url(form.provider()).is_some() {
                stops.push(key_form::link_key(FIELD));
            }
            stops.push(LEAVE.to_owned());
            stops.extend((form.retry_label().is_some() && sends).then(|| RETRY.to_owned()));
            stops.extend(can_save(s, opening).then(|| SAVE.to_owned()));
        }
    }
    stops
}
