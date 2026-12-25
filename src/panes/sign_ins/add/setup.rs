//! Add's setup step for a sign-in made with the person's own OAuth app.
//! Continue on Google Workspace in the list opens it in place of the list
//! and sends nothing; going Back or typing sends nothing either. Only the
//! setup's own Continue, pressed afresh through the window's gate for the
//! form and values it showed, reviews and starts the sign-in, for exactly
//! the catalog entry the list picked. The vault's answer then shows as any
//! of Add's sign-ins does ([`super::step`]).
//!
//! Slack's first sign-in is made from its plugin in Catalog, never here:
//! the list says so in place of Continue. No entry that signs in with the
//! person's own app is ever started the way the list starts the others.

use alfonso_core::gate::Press;
use alfonso_core::sign_ins::state::{PersonalFacts, PersonalOrigin, ReviewRefusal, State as Vault};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::login::Provider;
use rune::{Tx, col, row};

use super::super::personal::{self, Bound, Form, Owner};
use super::{BACK, add_panel, primary_button, step_frame};
use crate::dialog::{FootAction, Frame};
use crate::shown::Shown;
use crate::state::App;
use crate::ui::scale::S16;

/// The start of the keys of the setup's controls.
pub(in crate::panes::sign_ins) const PREFIX: &str = "sign-ins-setup";
/// The setup's own Continue.
pub(in crate::panes::sign_ins) const CONTINUE: &str = "sign-ins-setup-continue";

/// The setup as Add keeps it: the catalog entry as the list's Continue
/// found it, and the form.
pub(in crate::panes::sign_ins) struct Setup {
    pub(in crate::panes::sign_ins) entry: Provider,
    /// Once the form opens, a refresh of the list behind it must not
    /// change the account the person chose.
    pub(in crate::panes::sign_ins) label: Option<String>,
    pub(in crate::panes::sign_ins) form: Form,
}

const OWNER: Owner = Owner {
    prefix: PREFIX,
    form: form_of,
    submit: press,
};

/// Add's setup form, while it is the one opened under `opening`.
fn form_of(s: &mut App, opening: u64) -> Option<&mut Form> {
    s.panes
        .sign_ins
        .setup
        .as_mut()
        .map(|setup| &mut setup.form)
        .filter(|form| form.opening() == opening)
}

/// Whether the list's Continue may open a setup for `entry`: only Google
/// Workspace's is made from Add, while no sign-in holds the vault.
pub(super) fn may_open(vault: &Vault, entry: &Provider) -> bool {
    personal::Setup::of(entry) == Some(personal::Setup::Google)
        && !vault.unrecognised()
        && vault.panel().is_none()
}

/// The list's Continue on the catalog entry `id`, whose first sign-in
/// needs the person's own app: its setup opens under a new number, empty,
/// in place of the list, which stays for Back. Nothing is sent.
pub(in crate::panes::sign_ins) fn open(s: &mut App, id: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let vault = &Shown::peek(&s.panes.sign_ins).vault;
    let Some(entry) = vault.add_entries("").find(|entry| entry.id == id) else {
        return;
    };
    if !may_open(vault, entry) {
        return;
    }
    let label = if super::takes_name(s, entry) {
        let Some(picker) = s.panes.sign_ins.add.as_ref() else {
            return;
        };
        let Ok(label) = super::key_name::name(&picker.name.text) else {
            return;
        };
        label.map(str::to_owned)
    } else {
        None
    };
    let entry = entry.clone();
    let state = &mut *s.panes.sign_ins;
    drop_setup(state);
    let opening = state.open_personal_form();
    state.setup = Some(Setup {
        entry,
        label,
        form: Form::new(personal::Setup::Google, opening),
    });
    if let Some(picker) = state.add.as_mut() {
        picker.continued = true;
    }
    crate::ui::focus_when_shown(tx, first_field(opening));
}

/// The field that takes the keyboard when the setup opened under
/// `opening` is shown.
pub(super) fn first_field(opening: u64) -> String {
    personal::client_id_key(PREFIX, opening)
}

/// Lets the setup go, if one is open: its values are erased, and the vault
/// forgets anything reviewed for it before the setup can be used again.
pub(in crate::panes::sign_ins) fn drop_setup(state: &mut super::super::State) {
    if let Some(setup) = state.setup.take() {
        state
            .vault
            .invalidate_personal_opening(setup.form.opening());
    }
}

/// The setup's frame: the entry's sign-in title, the body every caller of
/// the setup draws, and Back, Cancel and Continue in the foot. Continue
/// stays off until both values are typed. Its parent, and Back's and
/// Cancel's, are keyed by what they were drawn for, so a click held while
/// the form, its values or the link changed acts on nothing.
pub(super) fn frame(s: &App, setup: &Setup) -> Frame {
    let form = &setup.form;
    let drawn = form.bound();
    let ready = form.ready();
    let link = Shown::peek(&s.panes.sign_ins).route.epoch();
    let primary = primary_button(s, CONTINUE, words::CONTINUE, ready, move |s, tx| {
        press(s, drawn, tx);
    })
    .for_review(drawn.opening, drawn.revision, link, None, ready);
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .child(personal::body(s, form, &OWNER));
    let mut frame = step_frame(
        s,
        words::add_step_title(false, &setup.entry.display_name),
        body,
        words::CANCEL,
        Some(primary),
    );
    let parent = format!("{PREFIX}-{}", drawn.opening);
    let keyed = |action: FootAction, part: &str| {
        action.bind(|control| row().key(format!("{parent}-{part}")).child(control))
    };
    frame.foot.leading = frame.foot.leading.map(|back| keyed(back, "back"));
    // The foot holds Cancel, then Continue, which is keyed already.
    frame.foot.actions = std::mem::take(&mut frame.foot.actions)
        .into_iter()
        .enumerate()
        .map(|(at, action)| {
            if at == 0 {
                keyed(action, "cancel")
            } else {
                action
            }
        })
        .collect();
    frame
}

/// The setup's Continue, for the form and values `drawn` names. A press
/// for a form that has gone, or for values since changed, does nothing;
/// so does one the window's gate won't take, which keeps what was typed.
/// Otherwise the sign-in is reviewed for exactly the entry the list picked
/// and pressed through the gate, the two values moved out of their fields
/// as the request takes them. What the vault refuses before anything is
/// sent is said under the note.
fn press(s: &mut App, drawn: Bound, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some((entry_id, label)) = Shown::peek(&s.panes.sign_ins)
        .setup
        .as_ref()
        .filter(|setup| setup.form.is(drawn) && setup.form.ready())
        .map(|setup| (setup.entry.id.clone(), setup.label.clone()))
    else {
        return;
    };
    let press = super::actions::pressed(s, CONTINUE, tx);
    // As the press will be judged when it acts: a window that can't send
    // takes no press at all.
    let press = if tx.window_visible() && s.panes.sign_ins.run_effect.is_some() {
        press
    } else {
        Press::Refused
    };
    let now = crate::gate::now(s);
    if s.windows
        .get(tx.window_key())
        .gate
        .check_press(press, now)
        .is_err()
    {
        return;
    }
    let facts = PersonalFacts {
        opening: drawn.opening,
        field_revision: drawn.revision,
        origin: PersonalOrigin::Add {
            entry_id: &entry_id,
            label: label.as_deref(),
        },
    };
    let state = &mut *s.panes.sign_ins;
    // What can be told before the values leave their fields is told here,
    // so the person doesn't type them again; the press checks it again.
    let review = if state.vault.panel().is_some() {
        Err(ReviewRefusal::PanelOpen)
    } else if state.vault.personal_start_pending() {
        Err(ReviewRefusal::StartOutstanding)
    } else {
        state.vault.review_personal(facts)
    };
    let review = match review {
        Ok(review) => review,
        Err(refusal) => {
            refused(state, refusal);
            return;
        }
    };
    let Some((client_id, client_secret)) = state.setup.as_mut().map(|setup| setup.form.take())
    else {
        return;
    };
    super::actions::with_input(s, press, tx, move |state, input| {
        match state.vault.press_personal(
            &review,
            facts,
            Some(client_id),
            Some(client_secret),
            input,
        ) {
            Ok(effect) => {
                // The vault's sign-in takes the setup's place.
                state.setup = None;
                Some(effect)
            }
            Err(refusal) => {
                refused(state, refusal);
                None
            }
        }
    });
    if add_panel(&s.panes.sign_ins.vault).is_some() {
        crate::ui::focus_when_shown(tx, BACK);
    }
}

fn refused(state: &mut super::super::State, refusal: ReviewRefusal) {
    if let Some(setup) = state.setup.as_mut() {
        setup.form.refused(refusal);
    }
}

/// Lets the setup go once the vault no longer lists its entry as it was
/// picked: gone, or another provider's under the same id. The list shows
/// again, as Back shows it. Returns whether the setup went.
pub(super) fn update(s: &mut App) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    let changed = state.setup.as_ref().is_some_and(|setup| {
        state.vault.providers().is_some_and(|catalog| {
            !catalog.iter().any(|entry| {
                entry.id == setup.entry.id
                    && entry.provider == setup.entry.provider
                    && personal::Setup::of(entry) == Some(setup.form.setup())
            })
        })
    });
    if changed {
        let state = &mut *s.panes.sign_ins;
        drop_setup(state);
        if let Some(picker) = state.add.as_mut() {
            picker.continued = false;
        }
    }
    changed
}
