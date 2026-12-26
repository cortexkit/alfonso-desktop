//! The first sign-in to Google Workspace or Slack that a plugin under
//! review in Catalog needs, when the vault says that sign-in is made with
//! the person's own OAuth app. The review's Sign in… on that service's row
//! sends nothing: it shows the setup step in place of the review, in the
//! review's own dialog, with the body every setup draws
//! ([`super::personal::body`]), Back, Cancel and Continue. Only Continue,
//! pressed afresh through the window's gate for the form and values it
//! showed, reviews and starts the sign-in: for exactly that need, under the
//! one catalog entry the vault lists for the service, asking for exactly
//! the permissions the plugin's checked review lists, in its order. The
//! vault's answer then shows in the same place as Add shows its own: the
//! browser on this computer finishes it.
//!
//! The step belongs to the one review it was opened from. Back, Cancel,
//! closing or replacing the review, a review that changed, the service's
//! catalog entry changing, and a lost connection to the vault all end it
//! the same way: the values typed are erased, and the vault forgets what
//! was reviewed or started from it
//! ([`alfonso_core::sign_ins::state::State::invalidate_personal_opening`]),
//! sending nothing. The vault's session is then left to expire. Only a
//! sign-in whose page the person opened goes on without its review, in
//! Sign-ins & keys, unless they pressed Back or Cancel ([`let_go`]).

use alfonso_core::connect::{self, Need};
use alfonso_core::gate::Press;
use alfonso_core::panes::catalog::review::Assessment;
use alfonso_core::sign_ins::state::{
    ConnectTarget, Panel, PersonalConnect, PersonalFacts, PersonalOrigin, ReviewRefusal,
};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::connect::{Answer, Client, Described};
use alfonso_core::wire::login::Provider;
use alfonso_core::wire::projects::review::Connector;
use rune::{Tx, col, row};

use super::add::{self, step};
use super::personal::{self, Bound, Form, Owner};
use super::session::Face;
use crate::dialog::{Dialog, FootAction, Frame};
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::ui::scale::S16;

/// The start of the keys of the step's controls.
pub(in crate::panes::sign_ins) const PREFIX: &str = "catalog-sign-in-setup";
/// The step's Continue.
pub(in crate::panes::sign_ins) const CONTINUE: &str = "catalog-sign-in-setup-continue";
/// The step's Back and Cancel, before their parents are keyed by the
/// opening they were drawn for.
pub(in crate::panes::sign_ins) const BACK: &str = "catalog-sign-in-setup-back";
pub(in crate::panes::sign_ins) const CANCEL: &str = "catalog-sign-in-setup-cancel";

/// The step as the review it stands in keeps it.
pub(in crate::panes::sign_ins) struct CardSetup {
    /// The window whose review dialog shows it.
    window: WindowId,
    /// That review dialog's opening.
    review: u64,
    /// The row's need, which names the service.
    need: Need,
    /// The vault's catalog entry for the service as the row's Sign in…
    /// found it, under whose id the new account is saved.
    entry: Provider,
    /// The checked review as it stood then. Any change to it ends the step.
    assessment: Assessment,
    pub(in crate::panes::sign_ins) form: Form,
    /// Whether Continue started the vault's sign-in, which the step then
    /// shows while the vault keeps it for this opening.
    started: bool,
}

const OWNER: Owner = Owner {
    prefix: PREFIX,
    form: form_of,
    submit: press,
};

/// The step's form, while it is the one opened under `opening`.
fn form_of(s: &mut App, opening: u64) -> Option<&mut Form> {
    s.panes
        .sign_ins
        .card_setup
        .as_mut()
        .map(|setup| &mut setup.form)
        .filter(|form| form.opening() == opening)
}

/// The review dialog over `window`, while it shows a checked review: its
/// opening and the review.
fn review(s: &App, window: WindowId) -> Option<(u64, &Assessment)> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::CatalogReview(opened) => {
            Some((opened.opening_id(), opened.dialog.reviewed()?.assessment()))
        }
        _ => None,
    }
}

/// The service the review's plugins that need `need` connect to, when they
/// all name the same one. Its permissions are the only ones the sign-in
/// may ask for.
fn connector<'a>(assessment: &'a Assessment, need: &Need) -> Option<&'a Connector> {
    let mut found: Option<&Connector> = None;
    for card in assessment.plugins() {
        let Some(server) = &card.connector else {
            continue;
        };
        if !connect::review_needs(&card.needs).contains(need) {
            continue;
        }
        match found {
            Some(seen) if seen != server => return None,
            _ => found = Some(server),
        }
    }
    found
}

/// The permissions `connector` lists, exactly as written, in its order.
fn scopes(connector: &Connector) -> Vec<String> {
    connector
        .scopes
        .iter()
        .flatten()
        .map(|scope| scope.scope.clone())
        .collect()
}

/// The vault's one catalog entry for a first sign-in to `provider` with the
/// person's own app; none while the catalog is unread, or lists none or
/// more than one.
fn entry<'a>(s: &'a App, provider: &str) -> Option<&'a Provider> {
    let mut own = s
        .panes
        .sign_ins
        .vault
        .providers()?
        .iter()
        .filter(|entry| entry.provider == provider && personal::Setup::of(entry).is_some());
    match (own.next(), own.next()) {
        (Some(entry), None) => Some(entry),
        _ => None,
    }
}

/// Whether a press on Sign in… for `need` in the review over `window` is
/// this step's: the service is one whose setup this app explains, and the
/// vault's description of it or its catalog entry says its sign-in takes
/// the person's own app. Such a press never starts a sign-in the way other
/// rows do, even when the step can't open.
pub(super) fn own_app(s: &App, window: WindowId, need: &Need) -> bool {
    if review(s, window).is_none() {
        return false;
    }
    let state = &s.panes.sign_ins;
    let described = state
        .connect
        .answer(&super::connect::window_needs(s, window))
        .and_then(|answer| answer.providers.get(&need.provider))
        .is_some_and(|described| {
            matches!(described, Described::Known(service) if service.client == Client::Own)
        });
    let listed = state.vault.providers().is_some_and(|catalog| {
        catalog
            .iter()
            .any(|entry| entry.provider == need.provider && entry.client == Client::Own)
    });
    personal::Setup::for_provider(&need.provider).is_some() && (described || listed)
}

/// Sign in… on `need`'s row of the review over the window `tx` runs in:
/// the setup opens in place of the review ([`open_for`]), its client ID
/// field taking the keyboard. Nothing is sent.
pub(super) fn open(s: &mut App, need: &Need, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if let Some(opening) = open_for(s, window, need) {
        crate::ui::focus_when_shown(tx, personal::client_id_key(PREFIX, opening));
    }
}

/// Opens the setup for `need` in place of the review over `window`, under
/// a new number, empty, and returns that number. It opens only for a need
/// tied to no server address, while no sign-in holds the vault, with one
/// catalog entry for the service and one service, listing its permissions,
/// that the review's plugins connect to.
pub(in crate::panes::sign_ins) fn open_for(
    s: &mut App,
    window: WindowId,
    need: &Need,
) -> Option<u64> {
    let (review, assessment) = review(s, window)?;
    let vault = &s.panes.sign_ins.vault;
    if need.resource.is_some() || vault.unrecognised() || vault.sign_in_open() {
        return None;
    }
    let entry = entry(s, &need.provider)?;
    let setup = personal::Setup::of(entry)?;
    if connector(assessment, need).is_none_or(|server| scopes(server).is_empty()) {
        return None;
    }
    let (entry, assessment) = (entry.clone(), assessment.clone());
    let state = &mut *s.panes.sign_ins;
    drop_setup(state);
    let opening = state.open_personal_form();
    state.card_setup = Some(CardSetup {
        window,
        review,
        need: need.clone(),
        entry,
        assessment,
        form: Form::new(setup, opening),
        started: false,
    });
    Some(opening)
}

/// Lets the step go, if one is open: its values are erased, and the vault
/// forgets anything reviewed or started for it, sending nothing.
pub(in crate::panes::sign_ins) fn drop_setup(state: &mut super::State) {
    if let Some(setup) = state.card_setup.take() {
        state
            .vault
            .invalidate_personal_opening(setup.form.opening());
    }
}

/// The review the step stood in is gone: a sign-in in the browser goes on
/// without the step, and anything else ends with it.
fn let_go(state: &mut super::State) {
    let goes_on = state
        .card_setup
        .as_ref()
        .and_then(|setup| started_panel(state, setup))
        .is_some_and(Panel::in_browser);
    if goes_on {
        state.card_setup = None;
    } else {
        drop_setup(state);
    }
}

/// The page a sign-in was begun on, or the window `gone`, is left while the
/// vault stays open: the step goes with its window. One in another window
/// stays while its card does (`stays`), with what was typed in it, and so
/// does one whose sign-in runs there.
pub(super) fn step_away(state: &mut super::State, gone: Option<WindowId>, stays: bool) {
    let Some(setup) = &state.card_setup else {
        return;
    };
    if Some(setup.window) == gone {
        let_go(state);
    } else if !stays && started_panel(state, setup).is_none() {
        drop_setup(state);
    }
}

/// Lets the step go when the dialog over `window` leaves: closed, or
/// replaced by another, even another review of the same plugin.
pub(crate) fn left(s: &mut App, window: WindowId) {
    if Shown::peek(&s.panes.sign_ins)
        .card_setup
        .as_ref()
        .is_some_and(|setup| setup.window == window)
    {
        let_go(&mut s.panes.sign_ins);
    }
}

/// Whether the step stands for what the window shows now: its review is
/// still open over its window, unchanged, still needing its need of the
/// same service; and the vault still lists the same catalog entry for it.
fn current(s: &App, setup: &CardSetup) -> bool {
    review(s, setup.window).is_some_and(|(review, assessment)| {
        review == setup.review
            && *assessment == setup.assessment
            && connector(assessment, &setup.need).is_some()
    }) && entry(s, &setup.need.provider) == Some(&setup.entry)
}

/// Ends the step once it no longer stands for what its window shows
/// ([`current`]), or once the sign-in it started is over: done, so the
/// review's row says the service is connected, or let go of. Returns
/// whether the step went.
pub(super) fn update(s: &mut App) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    let Some(setup) = state.card_setup.as_ref() else {
        return false;
    };
    let finished = setup.started && started_panel(state, setup).is_none();
    if finished || !current(s, setup) {
        let_go(&mut s.panes.sign_ins);
        return true;
    }
    false
}

/// The vault's sign-in the step started, while the vault keeps it for the
/// step's opening.
fn started_panel<'a>(state: &'a super::State, setup: &CardSetup) -> Option<&'a Panel> {
    state
        .vault
        .panel()
        .filter(|panel| panel.opening() == Some(setup.form.opening()))
}

/// The step to draw in place of the review `review` over `window`, if it
/// stands there: the setup, or the sign-in it started.
pub(crate) fn frame(s: &App, window: WindowId, review: u64) -> Option<Frame> {
    let state = &s.panes.sign_ins;
    let setup = state
        .card_setup
        .as_ref()
        .filter(|setup| setup.window == window && setup.review == review)?;
    let title = words::add_step_title(false, &setup.entry.display_name);
    if setup.started {
        let panel = started_panel(state, setup)?;
        let (body, cancel, primary) = step::parts(s, Face::from(panel));
        return Some(keyed_frame(s, setup, title, body, cancel, primary));
    }
    let form = &setup.form;
    let drawn = form.bound();
    let ready = form.ready();
    let link = state.route.epoch();
    let primary = add::primary_button(s, CONTINUE, words::CONTINUE, ready, move |s, tx| {
        press(s, drawn, tx);
    })
    .for_review(drawn.opening, drawn.revision, link, Some(review), ready);
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .child(personal::body(s, form, &OWNER));
    Some(keyed_frame(
        s,
        setup,
        title,
        body,
        words::CANCEL,
        Some(primary),
    ))
}

/// The step's frame, Add's step frame with this step's own Back and
/// Cancel. Their parents are keyed by the opening they were drawn for, so a
/// click held while the step changed acts on nothing.
fn keyed_frame(
    s: &App,
    setup: &CardSetup,
    title: String,
    body: rune::El,
    cancel: &str,
    primary: Option<FootAction>,
) -> Frame {
    let parent = format!("{PREFIX}-{}", setup.form.opening());
    let keyed = |action: FootAction, part: &str| {
        action.bind(|control| row().key(format!("{parent}-{part}")).child(control))
    };
    add::frame_with(
        s,
        title,
        body,
        keyed(add::back_with(s, BACK, end), "back"),
        keyed(add::cancel_with(s, CANCEL, cancel, end), "cancel"),
        primary,
    )
}

/// Back, Cancel (or Close), Escape and the head's close button on the
/// step: it ends, sending nothing, and the review shows again, its row's
/// Sign in… holding the keyboard while the row offers it.
pub(crate) fn end(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(need) = Shown::peek(&s.panes.sign_ins)
        .card_setup
        .as_ref()
        .filter(|setup| setup.window == window)
        .map(|setup| setup.need.clone())
    else {
        return;
    };
    drop_setup(&mut s.panes.sign_ins);
    crate::ui::focus_when_shown(tx, super::connect::button_key(&need));
}

/// Whether the step stands in place of the review over `window`.
pub(crate) fn shown_in(s: &App, window: WindowId) -> bool {
    review(s, window).is_some_and(|(review, _)| frame_stands(s, window, review))
}

fn frame_stands(s: &App, window: WindowId, review: u64) -> bool {
    let state = &s.panes.sign_ins;
    state.card_setup.as_ref().is_some_and(|setup| {
        setup.window == window
            && setup.review == review
            && (!setup.started || started_panel(state, setup).is_some())
    })
}

/// What the step's Continue reviews and presses, besides the vault's
/// description: taken afresh from the review and the step at the press.
struct Facts {
    need: Need,
    connector: Connector,
    scopes: Vec<String>,
    entry_id: String,
}

impl Facts {
    fn at<'a>(&'a self, drawn: Bound, described: &'a Answer) -> PersonalFacts<'a> {
        PersonalFacts {
            opening: drawn.opening,
            field_revision: drawn.revision,
            origin: PersonalOrigin::Connect(PersonalConnect {
                need: &self.need,
                described,
                connector: &self.connector,
                scopes: &self.scopes,
                target: ConnectTarget::New {
                    entry_id: &self.entry_id,
                },
            }),
        }
    }
}

/// What a Continue on `setup` would review now, while the step hasn't
/// started its sign-in and still stands for its review ([`current`]).
fn facts_now(s: &App, setup: &CardSetup) -> Option<Facts> {
    if setup.started || !current(s, setup) {
        return None;
    }
    let (_, assessment) = review(s, setup.window)?;
    let connector = connector(assessment, &setup.need)?.clone();
    Some(Facts {
        need: setup.need.clone(),
        scopes: scopes(&connector),
        connector,
        entry_id: setup.entry.id.clone(),
    })
}

/// The vault's description of the providers the review's `needs` name, as
/// the rows were drawn from it; an empty one when there is none, which the
/// vault's review refuses.
fn described<'a>(
    cards: &'a super::connect::Cards,
    needs: &[Need],
    empty: &'a Answer,
) -> &'a Answer {
    cards.answer(needs).unwrap_or(empty)
}

/// The step's Continue, for the form and values `drawn` names. A press for
/// a step that has gone or no longer stands for its review, or for values
/// since changed, does nothing; so does one the window's gate won't take,
/// which keeps what was typed. Otherwise the sign-in is reviewed for the
/// row's need, under the catalog entry the step was opened for, with the
/// permissions the review lists now, and pressed through the gate, the two
/// values moved out of their fields as the request takes them. What the
/// vault refuses before anything is sent is said under the note.
fn press(s: &mut App, drawn: Bound, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(facts) = Shown::peek(&s.panes.sign_ins)
        .card_setup
        .as_ref()
        .filter(|setup| setup.window == window && setup.form.is(drawn) && setup.form.ready())
        .and_then(|setup| facts_now(s, setup))
    else {
        return;
    };
    let needs = super::connect::window_needs(s, window);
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
    let empty = Answer::default();
    let state = &mut *s.panes.sign_ins;
    // What can be told before the values leave their fields is told here,
    // so the person doesn't type them again; the press checks it again.
    let review = if state.vault.sign_in_open() {
        Err(ReviewRefusal::PanelOpen)
    } else if state.vault.personal_start_pending() {
        Err(ReviewRefusal::StartOutstanding)
    } else {
        let described = described(&state.connect, &needs, &empty);
        state.vault.review_personal(facts.at(drawn, described))
    };
    let review = match review {
        Ok(review) => review,
        Err(refusal) => {
            refused(state, refusal);
            return;
        }
    };
    let Some((client_id, client_secret)) = state.card_setup.as_mut().map(|setup| setup.form.take())
    else {
        return;
    };
    super::actions::with_input(s, press, tx, move |state, input| {
        let empty = Answer::default();
        let described = described(&state.connect, &needs, &empty);
        match state.vault.press_personal(
            &review,
            facts.at(drawn, described),
            Some(client_id),
            Some(client_secret),
            input,
        ) {
            Ok(effect) => {
                // The vault's sign-in takes the setup's place.
                if let Some(setup) = state.card_setup.as_mut() {
                    setup.started = true;
                }
                Some(effect)
            }
            Err(refusal) => {
                refused(state, refusal);
                None
            }
        }
    });
    if Shown::peek(&s.panes.sign_ins)
        .card_setup
        .as_ref()
        .is_some_and(|setup| setup.started)
    {
        crate::ui::focus_when_shown(tx, BACK);
    }
}

fn refused(state: &mut super::State, refusal: ReviewRefusal) {
    if let Some(setup) = state.card_setup.as_mut() {
        setup.form.refused(refusal);
    }
}

/// For a sample scene: the open step's form, typed in as `form` makes it for
/// the step's service and number, in place of the empty one
/// [`open_for`] opened.
pub(in crate::panes::sign_ins) fn fill_in_scene(
    s: &mut App,
    form: impl FnOnce(personal::Setup, u64) -> Form,
) {
    if let Some(setup) = s.panes.sign_ins.card_setup.as_mut() {
        setup.form = form(setup.form.setup(), setup.form.opening());
    }
}

/// For a sample scene: what the vault refused a Continue on the open step for.
pub(in crate::panes::sign_ins) fn refuse_in_scene(s: &mut App, refusal: ReviewRefusal) {
    refused(&mut s.panes.sign_ins, refusal);
}

/// For a sample scene: starts the open step's sign-in in core as its Continue
/// would, through a gate of the scene's own settled a moment ago, and
/// gives the vault's answer `reply` to it. The request built goes nowhere.
/// Returns whether the sign-in started.
pub(in crate::panes::sign_ins) fn start_in_scene(s: &mut App, reply: &[u8]) -> bool {
    let Some((facts, drawn, window)) = s
        .panes
        .sign_ins
        .card_setup
        .as_ref()
        .and_then(|setup| Some((facts_now(s, setup)?, setup.form.bound(), setup.window)))
    else {
        return false;
    };
    let needs = super::connect::window_needs(s, window);
    let start = crate::gate::now(s);
    let mut gate = alfonso_core::gate::Gate::default();
    gate.set_active(0, true, start);
    let later = start + std::time::Duration::from_secs(5);
    let empty = Answer::default();
    let state = &mut *s.panes.sign_ins;
    let described = described(&state.connect, &needs, &empty);
    let Ok(review) = state.vault.review_personal(facts.at(drawn, described)) else {
        return false;
    };
    let Some((client_id, client_secret)) = state.card_setup.as_mut().map(|setup| setup.form.take())
    else {
        return false;
    };
    let Ok(alfonso_core::sign_ins::state::Effect::Write { id, .. }) = state.vault.press_personal(
        &review,
        facts.at(drawn, described),
        Some(client_id),
        Some(client_secret),
        alfonso_core::sign_ins::state::Input {
            gate: &mut gate,
            press: Press::Direct,
            now: later,
        },
    ) else {
        return false;
    };
    let _ = state.vault.start_reply(id, Ok(reply));
    if let Some(setup) = state.card_setup.as_mut() {
        setup.started = true;
    }
    true
}

/// Ties the open step to the review opening `review`, as a review checked
/// again in its own opening keeps it, so a test can change what the review
/// says and nothing else.
#[cfg(test)]
pub(in crate::panes::sign_ins) fn retie_for_test(state: &mut super::State, review: u64) {
    if let Some(setup) = state.card_setup.as_mut() {
        setup.review = review;
    }
}

/// Delivers a press on the step's Continue drawn for `drawn`, straight to
/// its handler, as a press reaches it when the keyed part around Continue
/// was drawn for the same form and values: a test can so show what the
/// handler itself does with a stale binding.
#[cfg(test)]
pub(in crate::panes::sign_ins) fn press_as_drawn(s: &mut App, drawn: Bound, tx: &mut Tx) {
    press(s, drawn, tx);
}
