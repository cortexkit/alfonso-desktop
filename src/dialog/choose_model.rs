//! "Choose a model": the Fonso's model picker ([`super::model`]) opened from
//! the Model field of a form that starts or makes a chat: New quick session,
//! New Fonso, and the import from Magic Context 0.49.
//!
//! The dialog belongs to exactly the form it was opened from, on the
//! computer and the runner the form had then. Once any of the three is
//! another, or the form is gone, it closes and changes nothing. "Use this
//! model" puts the pick into the form; nothing is sent from here.
//!
//! Each form's request names an effort and a level beside the model. Where
//! an import's can't name a level, its list offers only the usual one.
//!
//! The same dialog changes the model of a quick session that runs. There it
//! belongs to the window's visit to the session and to the link it opened
//! over, and "Use this model" sends the change to the session's computer
//! ([`models`]). The dialog waits for the answer: it closes once the session
//! has the model, and else says what became of the change.
//!
//! It also adds a model to a task's own order in AI Model Routing's settings.
//! There it lists what routing lets join that order, and its button asks for
//! the changed order, as the other controls of that page do.

use alfonso_core::panes::import049::ChatRef;
use alfonso_core::panes::model_dialog::{self as rules, Offers, Picker};
use alfonso_core::panes::quick_sessions::{ModelState, OpenDraftId, OwnerKey};
use alfonso_core::panes::stats::reads::Place;
use alfonso_core::wire::head_model::{Choices, Selection};
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::{El, HasPopup, Tx};

use super::model::{self, Around, Panel};
use super::{Dialog, Frame, hire, import049};
use crate::panes::settings;
use crate::shown::Shown;
use crate::source::model_lists;
use crate::source::quick_sessions::area::{Showing, showing};
use crate::source::quick_sessions::deletes::Asked;
use crate::source::quick_sessions::{forms, models};
use crate::source::reach::QuickReached;
use crate::source::stats_reads::quick_place;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Painted;

/// The main button, which puts the pick into the form.
pub(crate) const USE: &str = "use-model";

/// The form whose Model field opened the dialog.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Of {
    /// A quick session's, by its draft.
    Quick(OpenDraftId),
    /// New Fonso's, by its opening.
    Hire(String),
    /// The import's card for the Fonso that continues this chat.
    Import(ChatRef),
    ImportRetry(alfonso_core::wire::start_status::ImportRow),
    /// A quick session that runs, by the visit whose message box opened it.
    Session(Asked),
    /// The person's own order of models for this task.
    Order(String),
}

/// Where the chat will run, as the form says now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RunsOn {
    /// Tells a quick session's computers apart. A New Fonso's form that goes
    /// to another computer is a new opening, and an import is always made on
    /// this computer.
    pub(super) computer: Option<OwnerKey>,
    /// Empty for a task's order: no chat runs from it.
    pub(super) harness: &'static str,
}

/// A form's list of models.
pub(crate) enum List<'a> {
    Read(Offers<'a>),
    /// The same routing choices, without speed because retry can’t send it.
    Retry(Choices),
    /// What can join a task's order.
    Joins(Choices),
    /// Still to come, as after a new connection to the same computer.
    Reading,
    /// It couldn't be read. The form says so under the dialog.
    Failed,
}

/// What a form holds now, for the dialog over it.
pub(crate) struct Held<'a> {
    pub(super) runs_on: RunsOn,
    pub(super) list: List<'a>,
    /// The choice the picker edits, without a recommendation supplied by the form.
    pub(super) model: Option<Selection>,
}

impl Held<'_> {
    /// What a task's order holds for the dialog.
    pub(crate) fn of_order(list: List<'_>) -> Held<'_> {
        Held {
            runs_on: RunsOn {
                computer: None,
                harness: "",
            },
            list,
            model: None,
        }
    }
}

pub struct Opened {
    of: Of,
    runs_on: RunsOn,
    subtitle: String,
    /// The Model field, which has the keyboard again once the dialog closes.
    pub(super) return_focus: String,
    /// Whether the form has its list, so it can take a pick.
    ready: bool,
    /// Over a running session: how its change stands.
    over: Option<Over>,
    pub(super) panel: Panel,
}

impl Opened {
    /// The chat of the running session the dialog is over; none over a form.
    pub(super) fn session(&self) -> Option<&QuickChatKey> {
        match &self.of {
            Of::Session(asked) => Some(&asked.shown.chat),
            Of::Quick(_) | Of::Hire(_) | Of::Import(_) | Of::ImportRetry(_) | Of::Order(_) => None,
        }
    }
}

/// What a dialog over a running session holds besides its picks.
struct Over {
    /// The link the dialog opened over. A change goes over no other.
    link: QuickReached,
    /// The change pressed for here, by its number.
    sent: Option<u64>,
    /// Whether a change of the session's model is on its way, by any window,
    /// and how the one pressed for here ended, as the dialog says now.
    waits: bool,
    ended: Option<ModelState>,
}

/// Marks a Model field as one that opens this dialog, for a screen reader.
pub(crate) fn opener(field: El) -> El {
    field.has_popup(HasPopup::Dialog)
}

/// What the form `of` in the window `window` holds now; none once it is gone
/// or no longer takes a choice.
fn held<'a>(s: &'a App, window: WindowId, of: &Of) -> Option<Held<'a>> {
    match of {
        Of::Quick(id) => quick(s, window, *id),
        Of::Hire(opening) => hire::model_choice(s, window, opening),
        Of::Import(chat) => import049::model_choice(s, window, chat),
        Of::ImportRetry(target) => import049::retry_model::choice(s, window, target),
        Of::Session(asked) => session(s, window, asked),
        Of::Order(task) => settings::order_joins(s, window, task).map(Held::of_order),
    }
}

/// None once the window left the visit or the session is gone. While the
/// session's computer can't be reached or its row isn't proved, its list
/// counts as still to come.
fn session<'a>(s: &'a App, window: WindowId, asked: &Asked) -> Option<Held<'a>> {
    let shown = &asked.shown;
    if !asked.stands(s, window) {
        return None;
    }
    let model = models::current(s, shown)?;
    let (owner, harness) = (&shown.row.owner, models::harness(shown)?);
    let lists = forms::lists(s);
    let list = if !models::offered(s, shown) {
        List::Reading
    } else if let Some(models) = lists.models(owner, harness) {
        List::Read(models.offers_listed())
    } else if lists.models_failed(owner, harness) {
        List::Failed
    } else {
        List::Reading
    };
    Some(Held {
        runs_on: RunsOn {
            computer: Some(owner.clone()),
            harness,
        },
        list,
        model: Some(model.clone()),
    })
}

/// The computer and harness of each running session a window has this dialog
/// open over, whose models have to be read for it.
pub(crate) fn over_sessions(s: &App) -> Vec<(OwnerKey, &'static str)> {
    s.windows
        .iter()
        .filter_map(|window| match Shown::peek(&window.dialog) {
            Some(Dialog::ChooseModel(opened)) => {
                opened.over.as_ref()?;
                Some((opened.runs_on.computer.clone()?, opened.runs_on.harness))
            }
            _ => None,
        })
        .collect()
}

fn quick(s: &App, window: WindowId, id: OpenDraftId) -> Option<Held<'_>> {
    if showing(s, window) != Some(Showing::Form(id)) {
        return None;
    }
    let form = forms::form(s, id)?;
    let picks = form.picks();
    let (owner, harness) = (picks.owner.as_ref()?, picks.harness?);
    let lists = forms::lists(s);
    let list = match lists.models(owner, harness) {
        Some(models) => List::Read(models.offers_listed()),
        None if lists.models_failed(owner, harness) => List::Failed,
        None => List::Reading,
    };
    Some(Held {
        runs_on: RunsOn {
            computer: Some(owner.clone()),
            harness,
        },
        list,
        model: form.model_for_picker(),
    })
}

/// The computer that the form `of` names, as it stands inside a sentence.
fn computer(s: &App, window: WindowId, of: &Of, runs_on: &RunsOn) -> Option<String> {
    match of {
        Of::Quick(_) => runs_on
            .computer
            .as_ref()
            .map(|owner| crate::rail::quick_form::on(s, owner)),
        Of::Session(asked) => Some(models::computer(s, &asked.shown).1),
        Of::Hire(opening) => hire::model_computer(s, window, opening),
        Of::Import(_) | Of::ImportRetry(_) | Of::Order(_) => None,
    }
}

/// Opens the dialog over the form `of`, whose Model field is keyed `field`,
/// once the form has a list to choose from.
pub(crate) fn open(s: &mut App, of: Of, field: String, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(Held {
        runs_on,
        list,
        model,
    }) = held(s, window, &of)
    else {
        return;
    };
    let names = Shown::peek(&s.data.model_names);
    let picker = match list {
        List::Read(offers) if !offers.is_empty() => Picker::for_form(model, true, offers, names),
        List::Retry(choices) if !choices.models.is_empty() => {
            Picker::for_import_retry(model, Offers::Listed(&choices), names)
        }
        List::Joins(choices) if !choices.models.is_empty() => Picker::for_order(choices, names),
        _ => return,
    };
    let subtitle = match &of {
        Of::Order(task) => rules::add_subtitle(&settings::task_name(s, task)),
        _ => {
            let computer = computer(s, window, &of, &runs_on);
            rules::choose_subtitle(runs_on.harness, computer.as_deref())
        }
    };
    let over_dialog = matches!(of, Of::Hire(_) | Of::Import(_) | Of::ImportRetry(_));
    let opened = Dialog::ChooseModel(Box::new(Opened {
        subtitle,
        of,
        runs_on,
        return_focus: field.clone(),
        ready: true,
        over: None,
        panel: Panel::new(picker),
    }));
    if over_dialog {
        s.cover_with_reader(window, opened, Some(field));
    } else {
        s.open_dialog(window, opened);
    }
    crate::ui::focus_when_shown(tx, model::SEARCH);
    tx.instant();
}

/// Opens the dialog over the running session `asked` names, where its model
/// can be changed. The dialog stands at once, on the model the session has,
/// and its list comes when the session's computer has given it. The element
/// keyed `return_focus` has the keyboard once it closes.
pub(crate) fn open_session(s: &mut App, asked: &Asked, return_focus: String, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let shown = &asked.shown;
    if s.windows.get(window).dialog.is_some() || !models::offered(s, shown) {
        return;
    }
    let of = Of::Session(asked.clone());
    let (Some(Held { runs_on, model, .. }), Some(link)) =
        (held(s, window, &of), models::link(s, shown))
    else {
        return;
    };
    let Some(model) = model else {
        return;
    };
    let computer = computer(s, window, &of, &runs_on);
    s.open_dialog(
        window,
        Dialog::ChooseModel(Box::new(Opened {
            subtitle: rules::choose_subtitle(runs_on.harness, computer.as_deref()),
            of,
            runs_on,
            return_focus,
            ready: false,
            over: Some(Over {
                link,
                sent: None,
                waits: false,
                ended: None,
            }),
            panel: Panel::new(Picker::for_session(model)),
        })),
    );
    models::read_again(s, shown);
    poll(s, tx);
    tx.instant();
}

/// What the form's state now asks of the open dialog.
enum Next {
    Nothing,
    Close,
    /// The form's list is still to come, or came back as it was.
    Ready(bool),
    List(Choices),
    /// A running session's list couldn't be read.
    Unread(String),
    /// Whether a change of a running session's model is on its way, how the
    /// one pressed for here ended, and what the dialog says of that.
    Stands(bool, Option<ModelState>, Option<String>),
    /// A running session has this model now.
    Has(Selection),
}

fn next(s: &App, window: WindowId) -> Next {
    let Some(Dialog::ChooseModel(opened)) = Shown::peek(&s.windows.get(window).dialog) else {
        return Next::Nothing;
    };
    let Some(held) = held(s, window, &opened.of).filter(|held| held.runs_on == opened.runs_on)
    else {
        return Next::Close;
    };
    if let (Of::Session(asked), Some(over)) = (&opened.of, &opened.over)
        && let Some(next) = next_over(s, asked, over, &opened.panel.picker, &held)
    {
        return next;
    }
    match held.list {
        List::Failed => Next::Close,
        List::Read(offers) if offers.is_empty() && opened.over.is_none() => Next::Close,
        List::Read(offers) if !opened.panel.picker.holds(offers) => Next::List(offers.choices()),
        List::Joins(choices) | List::Retry(choices) if choices.models.is_empty() => Next::Close,
        List::Joins(choices) | List::Retry(choices)
            if !opened.panel.picker.holds(Offers::Listed(&choices)) =>
        {
            Next::List(choices)
        }
        List::Read(_) | List::Joins(_) | List::Retry(_) if !opened.ready => Next::Ready(true),
        List::Reading if opened.ready => Next::Ready(false),
        List::Read(_) | List::Joins(_) | List::Retry(_) | List::Reading => Next::Nothing,
    }
}

/// What only a dialog over a running session does.
fn next_over(
    s: &App,
    asked: &Asked,
    over: &Over,
    picker: &Picker,
    held: &Held<'_>,
) -> Option<Next> {
    let shown = &asked.shown;
    // Without a link the dialog waits: the same one may be back.
    if models::link(s, shown).is_some_and(|link| !link.same_route(&over.link)) {
        return Some(Next::Close);
    }
    let last = models::change(s, shown);
    let waits = last.is_some_and(|(_, state)| state.is_pending());
    let ended = last
        .filter(|(number, state)| Some(*number) == over.sent && !state.is_pending())
        .map(|(_, state)| state);
    if ended == Some(&ModelState::Changed) {
        return Some(Next::Close);
    }
    if waits != over.waits || ended != over.ended.as_ref() {
        let words = ended.and_then(|state| models::words(s, shown, state));
        return Some(Next::Stands(waits, ended.cloned(), words));
    }
    if let Some(model) = &held.model
        && !picker.uses(model)
    {
        return Some(Next::Has(model.clone()));
    }
    // The last list stays while there is one, as in a Fonso's picker.
    if matches!(held.list, List::Failed) {
        let words = format!(
            "Couldn\u{2019}t read the models on {}.",
            models::computer(s, shown).1
        );
        return Some(if picker.says_failed(&words) {
            Next::Nothing
        } else {
            Next::Unread(words)
        });
    }
    None
}

/// Follows the form under the dialog open in the window `tx` runs in: closes
/// the dialog once the form runs elsewhere, is gone or has no list, and takes
/// a new list with the pick kept while it holds it. Whether anything changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    // The page that hides the workspace hides its dialogs too; they stay as
    // they are until it goes.
    if crate::module_health::takes_window(s) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let mut changed = false;
    // Each step leaves nothing of its own kind to do, so there are few.
    loop {
        match next(s, window) {
            Next::Nothing => return changed,
            Next::Close => {
                super::close_now(s, tx);
                return true;
            }
            next => {
                let read = matches!(next, Next::List(_) | Next::Ready(true));
                apply(s, window, next, tx);
                if read {
                    hand_on(s, window);
                }
            }
        }
        changed = true;
    }
}

/// Hands on the list the picker over a session of this computer holds, which
/// was just read: the model under the message box is judged by it too.
fn hand_on(s: &mut App, window: WindowId) {
    let Some(Dialog::ChooseModel(opened)) = Shown::peek(&s.windows.get(window).dialog) else {
        return;
    };
    let (Some(chat), Some((_, choices))) = (opened.session(), opened.panel.picker.in_question())
    else {
        return;
    };
    if quick_place(&s.data, chat) == Some(Place::Here) {
        let (runner, harness) = (chat.runner().to_owned(), chat.harness().to_owned());
        let choices = choices.clone();
        model_lists::learned(&mut s.data, &runner, Some(&harness), &choices);
    }
}

fn apply(s: &mut App, window: WindowId, next: Next, tx: &mut Tx) {
    let names = Shown::peek(&s.data.model_names).clone();
    let Some(Dialog::ChooseModel(opened)) = &mut *s.windows.get_mut(window).dialog else {
        return;
    };
    match next {
        Next::Nothing | Next::Close => return,
        Next::Ready(ready) => {
            opened.ready = ready;
            if ready {
                opened.panel.listed();
            }
        }
        Next::List(choices) => {
            opened.ready = true;
            opened.panel.listed();
            // There was no search to type in before a session's first list.
            let first = opened.panel.picker.notice().is_some();
            opened
                .panel
                .edit_picks(|picker, _| picker.refresh_choices(choices, &names));
            tx.scroll_to_instant(model::PROVIDERS, 0., 0.);
            if first && opened.panel.picker.notice().is_none() {
                crate::ui::focus_when_shown(tx, model::SEARCH);
            }
        }
        Next::Unread(words) => {
            opened
                .panel
                .edit_picks(|picker, _| picker.read_failed(&words));
        }
        Next::Stands(waits, ended, words) => {
            opened
                .panel
                .edit_picks(|picker, _| picker.stands(waits, words));
            if let Some(over) = &mut opened.over {
                (over.waits, over.ended) = (waits, ended);
            }
        }
        Next::Has(model) => {
            opened.panel.edit_picks(|picker, _| picker.has_now(&model));
        }
    }
    tx.instant();
}

/// "Use this model" or "Add model": puts the pick `shown` stands for into the
/// form or the order and closes, or sends it to a running session's computer
/// and waits. The model
/// that is held already only closes. A pick the form can't take now leaves
/// the dialog as it is.
pub(super) fn take(s: &mut App, tx: &mut Tx, shown: &Painted<Selection>) {
    let window = s.windows.id_of(tx.window_key());
    let Some(Dialog::ChooseModel(opened)) = s.windows.get(window).dialog.as_ref() else {
        return;
    };
    if !opened.panel.shows(shown) {
        return;
    }
    let of = opened.of.clone();
    let Some(held) = held(s, window, &of).filter(|held| held.runs_on == opened.runs_on) else {
        super::close_now(s, tx);
        return;
    };
    let to = &shown.action;
    if let Of::Session(asked) = &of {
        if held.model.is_some_and(|now| now.same_as(to)) {
            super::close_now(s, tx);
        } else {
            change(s, window, asked, to, tx);
        }
        return;
    }
    if held.model.as_ref() != Some(to) {
        let taken = match &of {
            Of::Quick(id) => forms::pick_model(s, *id, to),
            Of::Hire(opening) => hire::take_model(s, window, opening, to),
            Of::Import(chat) => import049::take_model(s, window, chat, to),
            Of::ImportRetry(target) => import049::retry_model::take(s, window, target, to),
            Of::Order(task) => settings::add_to_order(s, window, task, to),
            Of::Session(_) => false,
        };
        if !taken {
            return;
        }
    }
    super::close_now(s, tx);
}

/// Sends the running session `asked` names the model `to`, if the input gate
/// lets the press through.
fn change(s: &mut App, window: WindowId, asked: &Asked, to: &Selection, tx: &mut Tx) {
    let link = match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::ChooseModel(opened)) if opened.ready => opened.over.as_ref(),
        _ => None,
    };
    let Some(link) = link.map(|over| over.link.clone()) else {
        return;
    };
    use super::model_moment::{self, For};
    let pays = match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::ChooseModel(opened)) => {
            model_moment::pays(opened.panel.picker.picked_row().map(|row| row.billing))
        }
        _ => return,
    };
    let target = For::Quick {
        asked: asked.clone(),
        link: link.clone(),
    };
    if model_moment::pick(s, target, to.clone(), pays, USE, None, tx) {
        return;
    }
    let Some(number) = models::press(s, (asked, &link), to, USE, tx) else {
        return;
    };
    note_sent(s, window, number, tx);
}

pub(super) fn note_sent(s: &mut App, window: WindowId, number: u64, tx: &mut Tx) {
    if let Some(Dialog::ChooseModel(opened)) = &mut *s.windows.get_mut(window).dialog
        && let Some(over) = &mut opened.over
    {
        over.sent = Some(number);
    }
    // The button takes no press until the answer comes, so the list holds
    // the keyboard meanwhile; Return there presses the button again.
    if tx.focused() == Some(USE) {
        crate::ui::focus(tx, model::LIST);
    }
    poll(s, tx);
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    if let Some(frame) = super::model_moment::draw(s, None) {
        return frame;
    }
    let session = opened.over.is_some();
    let empty = || {
        let computer = opened.runs_on.computer.as_ref();
        let named = computer.and_then(|owner| forms::model_computer(s, owner));
        let picker = &opened.panel.picker;
        picker.empty_models(opened.runs_on.harness, named.as_deref())
    };
    model::frame(
        s,
        &opened.panel,
        Around {
            tile: None,
            title: match &opened.of {
                Of::Order(_) => rules::ADD_TITLE,
                _ => rules::CHOOSE_TITLE,
            }
            .into(),
            subtitle: opened.subtitle.clone(),
            main: USE,
            cancel: super::close,
            ready: opened.ready,
            above_foot: session.then_some(rules::SESSION_COUNTS),
            empty_models: session.then(empty).flatten(),
        },
    )
}

/// For a picture: what the open dialog says after a change that didn't go
/// through.
pub(crate) fn scene_note(s: &mut App, words: String) {
    if let Some(panel) = model::panel_mut(s, s.windows.first_id()) {
        panel.edit_picks(|picker, _| picker.stands(false, Some(words)));
    }
}

/// The model picked in the dialog open in the window `which`, as it reads.
#[cfg(test)]
pub(crate) fn picked(s: &App, which: impl crate::state::Which) -> Option<String> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::ChooseModel(opened) => opened
            .panel
            .picker
            .picked_row()
            .map(|row| row.model.to_owned()),
        _ => None,
    }
}
