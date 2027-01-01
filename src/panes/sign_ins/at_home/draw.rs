//! The open row of a login that another computer keeps: whose it is, its
//! buttons, which change it there, and why none can be pressed now.

use alfonso_core::sign_ins::at_home::words;
use alfonso_core::sign_ins::rows::{self, CopyFacts, RowAction, RowButton};
use alfonso_core::sign_ins::state::{CopyFace, RowKey, home_buttons};
use alfonso_core::sign_ins::{plans, uses};
use alfonso_core::wire::connectors::{Connector, Kind, State as Status};
use rune::{El, col, row};

use super::super::detail::{
    self, Detail, RemoveQuestion, fact, plan_fact, plan_panel, remove_panel, row_button_on,
};
use super::super::{list, note, row_key};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{CONTROL_SMALL, S8};

/// The key of the button that asks the computer once more.
pub(in super::super) const TRY_AGAIN: &str = "sign-ins-home-try-again";

/// The open copy `d`, after what its listing says of other sections.
pub(in super::super) fn draw(
    s: &App,
    pane: u64,
    d: &Detail<'_>,
    copy: &CopyFacts,
    content: El,
    shared: Option<El>,
) -> El {
    let r = d.connector;
    let vault = &s.panes.sign_ins.vault;
    let home = list::home_name(s, r);
    let home = home.as_deref();
    let changes = match vault.copy_face(r) {
        CopyFace::Changes(changes) => changes,
        CopyFace::Read { away } => {
            let message = if away && !rows::shows_suspension(r) {
                words::away(home)
            } else {
                copy.opened_note.to_string()
            };
            return content
                .children(shared)
                .children(
                    d.plan
                        .map(|plan| fact(s, "Plan", &plan_fact(r, plan), None)),
                )
                .child(note(s, &message))
                .children(super::super::moving::copy_note(s, r))
                .children(copy.home_step.filter(|_| !away).map(|step| note(s, step)))
                .children(said(s, r, home));
        }
        CopyFace::Removed => {
            return content.children(shared).children(said(s, r, home));
        }
    };
    let login = changes.login.as_ref();
    if let Some(key) = &changes.key
        && let Some(question) = question(s, pane, d, key, login, home)
    {
        return content.child(question);
    }
    let mut buttons = home_buttons(login, r, d.listing.section, d.provider_name);
    let set_plan = buttons
        .iter()
        .position(|button| button.action == RowAction::SetPlan)
        .map(|at| buttons.remove(at));
    let plan = plans::plan_label(login).filter(|_| uses::shows_plan(r, d.listing.section));
    // The header already names the computer and the problem. Add a line
    // only when the remedy isn't one of the buttons on this row.
    let status = if rows::shows_suspension(login) {
        rows::row_status(login, d.provider_name)
            .opened_note
            .map(String::from)
    } else if login.status.state == Status::NeedsSignIn && rows::shown_condition(login).is_none() {
        Some(words::sign_in_again(home))
    } else {
        None
    };
    let place = |button: RowButton, hint| {
        row_button_on(s, pane, d.listing, button, hint, changes.key.clone())
    };
    // The words that the person is asked are wider than the button they pressed:
    // they take the place of the whole row of buttons, so that none is pushed
    // aside, and keep its height.
    let waits = |plan: bool| {
        let waiting = changes.waiting.as_ref()?;
        ((*waiting == RowAction::SetPlan) == plan).then(|| {
            row()
                .min_w(0.)
                .min_h(CONTROL_SMALL)
                .center_y()
                .child(note(s, alfonso_core::panes::computer_check::WAITING).shrink())
        })
    };
    let choices = waits(false).unwrap_or_else(|| {
        let choices = if d.narrow {
            col().items_start()
        } else {
            row().center_y()
        };
        detail::button_row(choices).children(buttons.into_iter().map(|button| place(button, true)))
    });
    content
        .children(shared)
        .children((plan.is_some() || set_plan.is_some()).then(|| {
            let control = waits(true).or_else(|| {
                let mut button = set_plan?;
                if plan.is_some() {
                    button.label = detail::CHANGE_PLAN.into();
                }
                Some(place(button, false))
            });
            match plan {
                Some(plan) => fact(s, "Plan", &plan_fact(login, plan), control),
                None => row().min_w(0.).justify_end().children(control),
            }
        }))
        .children(detail::condition_since(s, login).map(|time| fact(s, "Since", &time, None)))
        .children(status.map(|message| note(s, &message)))
        .children(super::super::moving::copy_note(s, r))
        .child(choices.key(format!("{}-home", row_key(pane, d.listing))))
        .children(detail::armed_out(s, &r.id).then(|| note(s, words::SIGN_OUT)))
        // Under the buttons, which stay where they were pressed.
        .children(said(s, r, home))
        .children(changes.failed.then(|| no_answer(s, &r.id, home)))
}

/// What became of the last press on the open copy `r`.
fn said(s: &App, r: &Connector, home: Option<&str>) -> Option<El> {
    let vault = &s.panes.sign_ins.vault;
    let said = vault.home_notice(&r.id, false, home)?;
    Some(note(s, &said))
}

/// What an open copy asks in place of its details: which plan the login is
/// on, or whether to remove it from its own computer.
fn question(
    s: &App,
    pane: u64,
    d: &Detail<'_>,
    key: &RowKey,
    login: &Connector,
    home: Option<&str>,
) -> Option<El> {
    let view = &s.panes.sign_ins;
    let vault = &view.vault;
    let r = d.connector;
    if vault.plan_picker_row() == Some(&r.id)
        && uses::shows_plan(r, d.listing.section)
        && let Some(provider) = login.fusiform_provider_id.as_deref()
        && let Some(picker) = plans::plan_picker(login, vault.price_read(provider))
    {
        let plan = plans::plan_label(login);
        return Some(plan_panel(
            s,
            pane,
            key.clone(),
            login,
            plan,
            picker,
            d.narrow,
        ));
    }
    (view.remove.as_ref() == Some(key)).then(|| {
        let who = detail::told_apart(s, r);
        let question = RemoveQuestion {
            title: words::remove(vault.names().name(r), who, home),
            explanation: words::remove_note(login.kind == Kind::ApiKey, home).into(),
        };
        remove_panel(s, pane, d.listing, key.clone(), r, question, d.narrow)
    })
}

/// The computer didn't answer, with the button that asks it once more.
fn no_answer(s: &App, id: &str, home: Option<&str>) -> El {
    let id = id.to_owned();
    let again = list::command(
        s,
        words::TRY_AGAIN,
        Weight::Plain,
        Size::Compact,
        true,
        move |s: &mut App| s.panes.sign_ins.vault.read_home_again(&id),
    );
    row()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .child(note(s, &words::no_answer(home)))
        .child(again.key(TRY_AGAIN))
}
