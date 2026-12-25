//! "Choose a model": the Fonso's model picker ([`super::model`]) opened from
//! the Model field of a form that starts or makes a chat: New quick session,
//! New Fonso, and the import from Magic Context 0.49.
//!
//! The dialog belongs to exactly the form it was opened from, on the
//! computer and the runner the form had then. Once any of the three is
//! another, or the form is gone, it closes and changes nothing. "Use this
//! model" puts the pick into the form; nothing is sent from here.
//!
//! What a form can take differs. A quick session's request names an effort
//! and a level beside the model; a hire's and an import's name the model
//! alone, so there the dialog offers neither.

use alfonso_core::panes::import049::ChatRef;
use alfonso_core::panes::model_dialog::{self as rules, Offers, Picker};
use alfonso_core::panes::quick_sessions::{OpenDraftId, OwnerKey};
use alfonso_core::wire::harness_switch::ModelRef;
use alfonso_core::wire::head_model::Selection;
use rune::{El, HasPopup, Tx};

use super::model::{self, Around, Panel};
use super::{Dialog, Frame, hire, import049};
use crate::shown::Shown;
use crate::source::quick_sessions::area::{Showing, showing};
use crate::source::quick_sessions::forms;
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
}

/// Where the chat will run, as the form says now.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RunsOn {
    /// Tells a quick session's computers apart. A New Fonso's form that goes
    /// to another computer is a new opening, and an import is always made on
    /// this computer.
    pub(super) computer: Option<OwnerKey>,
    pub(super) harness: &'static str,
}

/// A form's list of models.
pub(super) enum List<'a> {
    Read(Offers<'a>),
    /// Still to come, as after a new connection to the same computer.
    Reading,
    /// It couldn't be read. The form says so under the dialog.
    Failed,
}

/// What a form holds now, for the dialog over it.
pub(super) struct Held<'a> {
    pub(super) runs_on: RunsOn,
    pub(super) list: List<'a>,
    /// The model the form holds, with no effort or level where its request
    /// can't name them.
    pub(super) model: Option<Selection>,
}

pub struct Opened {
    of: Of,
    runs_on: RunsOn,
    subtitle: String,
    /// The Model field, which has the keyboard again once the dialog closes.
    pub(super) return_focus: String,
    /// Whether the form has its list, so it can take a pick.
    ready: bool,
    pub(super) panel: Panel,
}

/// `model` with no effort or level, for a form whose request names neither.
pub(super) fn plain(model: &ModelRef) -> Selection {
    Selection {
        provider: model.provider.clone(),
        model: model.model.clone(),
        variant: None,
        service_tier: None,
    }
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
    }
}

fn quick(s: &App, window: WindowId, id: OpenDraftId) -> Option<Held<'_>> {
    if showing(s, window) != Some(Showing::Form(id)) {
        return None;
    }
    let picks = forms::form(s, id)?.picks();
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
        model: picks.model.clone(),
    })
}

/// The computer that the form `of` names, as it stands inside a sentence.
fn computer(s: &App, window: WindowId, of: &Of, runs_on: &RunsOn) -> Option<String> {
    match of {
        Of::Quick(_) => runs_on
            .computer
            .as_ref()
            .map(|owner| crate::rail::quick_form::on(s, owner)),
        Of::Hire(opening) => hire::model_computer(s, window, opening),
        Of::Import(_) => None,
    }
}

/// Opens the dialog over the form `of`, whose Model field is keyed `field`,
/// once the form has a list to choose from.
pub(crate) fn open(s: &mut App, of: Of, field: String, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(Held {
        runs_on,
        list: List::Read(offers),
        model,
    }) = held(s, window, &of)
    else {
        return;
    };
    if offers.is_empty() {
        return;
    }
    let options = !matches!(of, Of::Import(_));
    let picker = Picker::for_form(model, options, offers, Shown::peek(&s.data.model_names));
    let computer = computer(s, window, &of, &runs_on);
    let over_dialog = !matches!(of, Of::Quick(_));
    let opened = Dialog::ChooseModel(Box::new(Opened {
        subtitle: rules::choose_subtitle(runs_on.harness, computer.as_deref()),
        of,
        runs_on,
        return_focus: field.clone(),
        ready: true,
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

/// What the form's state now asks of the open dialog.
enum Next {
    Nothing,
    Close,
    /// The form's list is still to come, or came back as it was.
    Ready(bool),
    List(alfonso_core::wire::head_model::Choices),
}

fn next(s: &App, window: WindowId) -> Next {
    let Some(Dialog::ChooseModel(opened)) = Shown::peek(&s.windows.get(window).dialog) else {
        return Next::Nothing;
    };
    let Some(held) = held(s, window, &opened.of).filter(|held| held.runs_on == opened.runs_on)
    else {
        return Next::Close;
    };
    match held.list {
        List::Failed => Next::Close,
        List::Read(offers) if offers.is_empty() => Next::Close,
        List::Read(offers) if !opened.panel.picker.holds(offers) => Next::List(offers.choices()),
        List::Read(_) if !opened.ready => Next::Ready(true),
        List::Reading if opened.ready => Next::Ready(false),
        List::Read(_) | List::Reading => Next::Nothing,
    }
}

/// Follows the form under the dialog open in the window `tx` runs in: closes
/// the dialog once the form runs elsewhere, is gone or has no list, and takes
/// a new list with the pick kept while it holds it. Whether anything changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    // The page that hides the workspace hides its dialogs too; they stay as
    // they are until it goes.
    if crate::module_health::recovery::shows(s).is_some() {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let next = next(s, window);
    match next {
        Next::Nothing => return false,
        Next::Close => {
            super::close(s, tx);
            return true;
        }
        Next::Ready(_) | Next::List(_) => {}
    }
    let names = Shown::peek(&s.data.model_names).clone();
    let Some(Dialog::ChooseModel(opened)) = &mut *s.windows.get_mut(window).dialog else {
        return false;
    };
    if let Next::List(choices) = next {
        opened.ready = true;
        opened
            .panel
            .edit_picks(|picker, _| picker.refresh_choices(choices, &names));
        tx.scroll_to_instant(model::PROVIDERS, 0., 0.);
    } else {
        opened.ready = matches!(next, Next::Ready(true));
    }
    tx.instant();
    true
}

/// "Use this model": puts the pick `shown` stands for into the form and
/// closes. The model the form already holds only closes. A pick the form
/// can't take now leaves the dialog as it is.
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
        super::close(s, tx);
        return;
    };
    let to = &shown.action;
    if held.model.as_ref() != Some(to) {
        let named = || ModelRef {
            provider: to.provider.clone(),
            model: to.model.clone(),
        };
        let taken = match &of {
            Of::Quick(id) => forms::pick_model(s, *id, to),
            Of::Hire(opening) => hire::take_model(s, window, opening, to),
            Of::Import(chat) => import049::take_model(s, window, chat, &named()),
        };
        if !taken {
            return;
        }
    }
    super::close(s, tx);
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    model::frame(
        s,
        &opened.panel,
        Around {
            tile: None,
            title: rules::CHOOSE_TITLE.into(),
            subtitle: opened.subtitle.clone(),
            main: USE,
            cancel: super::close,
            ready: opened.ready,
        },
    )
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
