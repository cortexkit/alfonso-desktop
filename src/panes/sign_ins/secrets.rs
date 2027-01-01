use alfonso_core::sign_ins::secrets as rules;
use alfonso_core::wire::secrets::{DeleteStatement, Entry, Grant};
use rune::{TextEdit, Tx};

use crate::state::Which;
use crate::{shown::Shown, state::App};

mod detail;
mod draw;
mod driver;
mod edit;
mod edit_scenes;
pub(super) mod fleet;
mod fleet_scenes;
mod form;
mod reported;
mod reported_scenes;
mod scenes;
mod there;
mod there_delete;
mod there_scenes;
#[cfg(test)]
tests_in! { sign_ins: mod tests; }

pub(super) use draw::{draw as view, tabs};
pub(super) use driver::poll;
pub(crate) use scenes::SCENES;
pub(super) use scenes::{refused_in_scene, show_marked, show_with_conflict};

pub(crate) fn wants_home_name(s: &App, which: impl Which) -> bool {
    let page = &Shown::peek(&s.panes.sign_ins).secrets;
    page.selected
        && s.view_of(which).template_name() == super::TITLE
        && matches!(page.book.home, rules::HomeState::Elsewhere(Some(_)))
}

#[derive(Default)]
pub(super) struct Page {
    pub(super) selected: bool,
    /// The vault's secrets as this page last read them, and the chooser of a
    /// secret's value that the version dialog shows.
    pub(super) book: rules::State,
    driver: driver::Driver,
    search: TextEdit,
    /// The open secret: this computer's by its name, another computer's by
    /// [`there::id`].
    opened: Option<String>,
    add: Option<form::Form>,
    edit: Option<edit::Form>,
    question: Option<Question>,
    delete_face: Option<detail::DeleteFace>,
    notice: Option<String>,
    /// The secret whose change to being kept on this computer alone the
    /// vault refused, and the sentence under its row.
    mark_refused: Option<(String, std::borrow::Cow<'static, str>)>,
    /// A write is on its way.
    busy: bool,
    /// The vault may ask the person about that write before it answers.
    asks_person: bool,
    preview: Option<scenes::Preview>,
}

impl Page {
    /// The page is drawn for a picture, not read from the vault.
    pub(super) fn pictured(&self) -> bool {
        self.preview.is_some()
    }

    /// Whether a new or saved secret has a form open.
    pub(super) fn fills_in(&self) -> bool {
        self.add.is_some() || self.edit.is_some()
    }

    pub(super) fn is_passive(&self) -> bool {
        !self.fills_in() && self.question.is_none() && !self.busy
    }

    /// Whether the page's controls wait: for a read, or for the connection the
    /// list shown came over, which has gone. They don't wait for a read that
    /// only looks again at what the page shows.
    fn waits(&self) -> bool {
        self.driver.is_reading() || (self.preview.is_none() && !self.driver.listed)
    }
}

enum Question {
    Store(alfonso_core::wire::secrets::Put),
    Revoke {
        entry: Entry,
        grant: Grant,
    },
    /// A fleet-mode grant, this computer's or another computer's copy.
    RevokeFleet(rules::fleet::Revoke),
    RevokeReport(Box<reported::Review>),
    DeleteThere {
        review: Box<rules::there::Review>,
        window: crate::state::WindowId,
    },
    Delete {
        entry: Entry,
        statement: DeleteStatement,
    },
}

/// The page goes out of sight: its forms, questions and the answers still to
/// come are let go. What the vault's list said stays, so that the page shows
/// it at once when the person comes back, and is read again then.
pub(super) fn leave(s: &mut App) {
    let page = &Shown::peek(&s.panes.sign_ins).secrets;
    if page.driver.shown
        || page.fills_in()
        || page.question.is_some()
        || page.notice.is_some()
        || page.delete_face.is_some()
    {
        let page = &mut s.panes.sign_ins.secrets;
        page.driver.leave();
        page.add = None;
        page.edit = None;
        page.question = None;
        page.delete_face = None;
        page.busy = false;
        page.book.leave();
        page.notice = None;
        page.mark_refused = None;
    }
}

/// A draft belongs to the window where it was typed, even when another
/// window keeps the shared list in sight.
pub(super) fn leave_edit(s: &mut App, window: crate::state::WindowId) {
    let page = &Shown::peek(&s.panes.sign_ins).secrets;
    if page.edit.as_ref().is_some_and(|form| form.window == window) {
        s.panes.sign_ins.secrets.edit = None;
    }
}

pub(super) fn select(s: &mut App, selected: bool, tx: &mut Tx) {
    if s.panes.sign_ins.secrets.selected == selected {
        return;
    }
    if selected {
        // Leaving the other tab only closes its UI. Opening a tab is not
        // authorization to send a cancellation to the vault.
        super::route::leave_unpressed(s, tx);
    } else {
        leave(s);
    }
    s.panes.sign_ins.secrets.selected = selected;
    crate::ui::focus(tx, draw::TAB_KEY);
    s.wake_for_poll();
}

/// Opens a named secret after a person follows a reference to it from another page.
pub(crate) fn open_named(s: &mut App, name: &str, tx: &mut Tx) {
    s.press_view(super::TITLE, tx);
    select(s, true, tx);
    let page = &mut s.panes.sign_ins.secrets;
    if page.edit.is_none() && page.book.entry(name).is_some() {
        page.opened = Some(name.into());
        page.search = TextEdit::default();
        if let Some((pane, _)) = s
            .shown_panes(tx.window_key())
            .into_iter()
            .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
        {
            let key = format!("secrets-{pane}-disclose-{name}");
            tx.scroll_into_view_in(draw::viewport_key(pane), key.clone());
            crate::ui::focus_when_shown(tx, key);
        }
    }
}

/// Keep's press in the version dialog of a secret: the one `sync.resolve`
/// core allows for it, sent through this page's driver.
pub(super) fn keep_version(
    s: &mut App,
    control: &str,
    names: &dyn Fn(&str) -> Option<String>,
    zone: alfonso_core::clock::Zone,
    drawn: &alfonso_core::sign_ins::versions::Face,
    tx: &mut Tx,
) {
    let request = driver::control(s, control, tx, |page, input| {
        page.book.keep_version(names, zone, drawn, input)
    })
    .flatten();
    if let Some(request) = request {
        driver::send(
            s,
            driver::Call::Plain(request),
            driver::Purpose::Resolve,
            tx,
        );
    }
}

fn cancel(s: &mut App, tx: &mut Tx) {
    let page = &mut s.panes.sign_ins.secrets;
    if page.question.take().is_some() {
        crate::ui::focus(
            tx,
            if page.add.is_some() {
                form::STORE
            } else {
                draw::TAB_KEY
            },
        );
    } else if page.add.take().is_some() {
        page.driver.forget_doubt();
        crate::ui::focus(tx, draw::ADD_KEY);
    }
}

pub(super) fn key(s: &mut App, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != rune::Mods::default() || event.key != rune::Key::Escape {
        return false;
    }
    let page = &s.panes.sign_ins.secrets;
    if !page.fills_in() && page.question.is_none() {
        return false;
    }
    if !tx.key_repeat() && !page.busy {
        if page.edit.is_some() {
            edit::cancel(s, tx);
        } else {
            cancel(s, tx);
        }
    }
    true
}
