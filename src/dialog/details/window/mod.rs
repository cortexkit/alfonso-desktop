//! The details as a window with pages at the left. This file holds which page
//! shows and how one leads to another; `draw` places the column, the shown
//! page and the foot, `about` and `parts` draw the pages the details have of
//! their own, `inner` the ones that open inside a page, and `save_bar` the bar
//! for the changes on the pages of what the Fonso is made of.
//!
//! The rules of a change are with the row it is made on, in the files beside
//! this folder. What the Fonso is made of is one page with one draft
//! (`dialog::persona_config`), whose tabs the list shows as pages.

use std::cell::Cell;

use alfonso_core::panes::details_dialog::window::{self as rules, Part};
use alfonso_core::panes::details_dialog::{Page, RetireResult};
use alfonso_core::panes::persona_config::Tab;
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Opened, archive, folders, opened, opened_mut, own_bot};
use crate::dialog::own_bot::Opened as OwnBot;
use crate::dialog::persona_config::{self, Opened as MadeOf};
use crate::dialog::{Confirmation, Dialog};
use crate::state::{App, WindowId};

mod about;
pub(in crate::dialog) mod cards;
mod closing;
mod draw;
mod inner;
mod mail;
mod parts;
pub(in crate::dialog) mod permissions;
mod save_bar;
pub(in crate::dialog::details) mod scenes;
#[cfg(test)]
tests_in! { details: pub(crate) mod tests; }

pub(in crate::dialog) use closing::{
    blocks_shared_save, holds, keep_open, leave, save_over, saving, settle_close_question,
};
pub(super) use draw::surface;
pub(in crate::dialog) use inner::Content;
pub(in crate::dialog::details) use mail::SCENES as MAIL_SCENES;
pub(super) use mail::back as back_mail;
pub(in crate::dialog) use mail::draw_help as mail_help;
pub(crate) use mail::{
    list_shown as mail_list_shown, poll as poll_mail, prepared as mail_prepared,
    result_agent as mail_result_agent,
};

/// The shown page, from its title to its foot. Going into it gives the
/// keyboard to its first control.
const PAGE: &str = "details-page";
/// What of the shown page scrolls.
pub(super) const SCROLL: &str = "details-page-scroll";
/// Back beside the title of a page inside another.
pub(super) const BACK: &str = "details-page-back";
/// Open beside the Fonso's project.
pub(super) const PROJECT: &str = "details-project-open";
pub(super) const MEMORIES: &str = "details-memories-open";
/// The left column's Archive… while an archive goes on.
const ARCHIVING: &str = "details-archiving";

pub(crate) struct Window {
    part: Part,
    /// What the Fonso is made of, with the person's changes on all its pages.
    made: Box<MadeOf>,
    /// The making of its own GitHub bot, while that page is open.
    bot: Option<Box<OwnBot>>,
    permissions: permissions::State,
    mail: mail::Page,
    entry: Entry,
    /// What waits for the person's word about the changes, or for their Save.
    closing: Option<closing::Closing>,
    /// Whether the column at the left was last drawn narrow, with Archive… and
    /// Retire… on About.
    narrow: Cell<bool>,
    /// Scene framing lets the picture show the narrow layout on the same canvas.
    scene_width: Option<f32>,
}

/// Which control of the shown page is its first: the one the keyboard went to
/// when it came from the list. Left on it goes back.
#[derive(Default)]
enum Entry {
    #[default]
    Unknown,
    /// The keyboard goes into the page with this key; the next one finds it
    /// on the first control.
    Going,
    First(String),
}

impl Window {
    pub(super) fn new(s: &App, agent: &str) -> Self {
        Self {
            part: Part::default(),
            made: Box::new(persona_config::for_details(s, agent)),
            bot: None,
            permissions: permissions::State::default(),
            mail: mail::Page::default(),
            entry: Entry::Unknown,
            closing: None,
            narrow: Cell::default(),
            scene_width: None,
        }
    }
}

impl Opened {
    pub(super) fn on_about(&self) -> bool {
        self.window.part == Part::About
    }

    pub(super) fn shows_about_rows(&self) -> bool {
        self.on_about() && !inside(self)
    }

    pub(super) fn shows_folders(&self) -> bool {
        self.window.part == Part::Folders && !inside(self)
    }

    pub(in crate::dialog) fn made_of(&self) -> &MadeOf {
        &self.window.made
    }

    pub(in crate::dialog) fn made_of_mut(&mut self) -> &mut MadeOf {
        &mut self.window.made
    }

    pub(in crate::dialog) fn own_bot(&self) -> Option<&OwnBot> {
        self.window.bot.as_deref()
    }

    pub(in crate::dialog) fn own_bot_mut(&mut self) -> Option<&mut OwnBot> {
        self.window.bot.as_deref_mut()
    }

    /// A page the details open belongs to one of the list: the list shows
    /// that one, whichever was shown before.
    pub(super) fn belongs(&mut self, page: &Page) {
        let part = match page {
            Page::Rows | Page::Retire(_) => return,
            Page::Browse(_) => Part::Folders,
            Page::Identity(_)
            | Page::Persona(_)
            | Page::Harness(_)
            | Page::Computer(_)
            | Page::Purpose(_) => Part::About,
        };
        if self.window.part != part {
            self.window.part = part;
            self.window.bot = None;
            self.window.made.out_of_sight();
        }
    }
}

/// The key of `part` in the list at the left.
pub(crate) fn list_key(part: Part) -> String {
    format!("details-pages-{}", part.words().to_lowercase())
}

/// Whether the Fonso has the page about GitHub.
fn github(s: &App, opened: &Opened) -> bool {
    own_bot::shown(s, opened).is_some()
}

/// Whether a page inside the shown one is open, with its own title, way back
/// and buttons.
fn inside(opened: &Opened) -> bool {
    opened.archive.is_some()
        || opened.own_bot().is_some()
        || opened.window.permissions.review.is_some()
        || opened.window.mail.editing()
        || matches!(
            opened.page,
            Page::Persona(_)
                | Page::Harness(_)
                | Page::Computer(_)
                | Page::Browse(_)
                | Page::Retire(_)
        )
}

/// Whether the window shows only how a retirement or an archive ended, or one
/// that was sent: there is no page left to go to.
fn over(s: &App, opened: &Opened) -> bool {
    opened.retirement_sent()
        || matches!(&opened.page, Page::Retire(retire) if matches!(retire.result(), RetireResult::Retired(_)))
        || opened.archive.is_some() && archive::done(s, opened.agent())
}

/// Whether going to another page would lose words the person typed. What is
/// asked about its own bot, the exact level and a picked folder are kept.
fn typed(s: &App, opened: &Opened) -> bool {
    opened.archive.as_ref().is_some_and(archive::Form::typed)
        || typed_row(s, opened).is_some()
        || opened.window.mail.dirty()
}

fn typed_row(s: &App, opened: &Opened) -> Option<&'static str> {
    let agent = opened.agent();
    match &opened.page {
        Page::Identity(change) => {
            let name = &s.agent(agent).unwrap_or(&opened.original).name;
            change
                .changed(&opened.edit.text, name)
                .then_some(rules::NAME_AND_AVATAR)
        }
        Page::Purpose(change) => (!change.sending()
            && opened.edit.text != super::purpose(s, agent).unwrap_or_default())
        .then_some(alfonso_core::panes::hire::PURPOSE),
        _ => None,
    }
}

/// About saves each row separately. Count only edits that closing would lose,
/// even if the person has gone to another page since making the edit.
fn about_changes(s: &App, opened: &Opened) -> impl Iterator<Item = &'static str> {
    let name = typed_row(s, opened);
    [
        name,
        opened.questions.unsent().then_some(rules::QUESTIONS),
        opened.window.mail.dirty().then_some(Part::Mail.words()),
    ]
    .into_iter()
    .flatten()
}

/// Whether closing the details would lose what the person typed or picked and
/// didn't send. What it is made of is asked about in its own bar
/// ([`closing`]).
pub(in crate::dialog) fn holds_changes(s: &App, opened: &Opened) -> bool {
    !opened.left(s)
        && !over(s, opened)
        && (about_changes(s, opened).next().is_some()
            || opened.archive.as_ref().is_some_and(archive::Form::typed)
            || opened.folders.picked().is_some())
}

/// Shows `part` and gives it the keyboard in the list. A page inside another
/// is left as its Cancel leaves it, and what already runs goes on; words that
/// would be lost are asked about first.
pub(in crate::dialog) fn show(s: &mut App, part: Part, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which) else {
        return;
    };
    if over(s, held)
        || (part == Part::GitHub && !github(s, held))
        || (part == Part::Mail && !s.data.mail.available())
    {
        return;
    }
    if held.window.part == part && !inside(held) && !row_open(held) {
        crate::ui::focus(tx, list_key(part));
        return;
    }
    if typed(s, held) {
        ask(s, which, part, tx);
        return;
    }
    go(s, which, part, tx);
    crate::ui::focus_when_shown(tx, list_key(part));
}

/// Whether a row of About is open in its place.
fn row_open(opened: &Opened) -> bool {
    matches!(opened.page, Page::Identity(_) | Page::Purpose(_))
        || opened.pending_persona.question.is_some()
}

fn go(s: &mut App, which: WindowId, part: Part, tx: &mut Tx) {
    s.cancel_stop_everything(which);
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    // A page visit's reads and pickers answer only that visit, so one with
    // nothing open in it is not ended.
    if opened.archive.is_some() || !matches!(opened.page, Page::Rows) || row_open(opened) {
        opened.change_page(Page::Rows);
    }
    if opened.window.part != part {
        opened.window.permissions.visit += 1;
    }
    opened.window.part = part;
    opened.window.bot = None;
    opened.window.mail = mail::Page::default();
    opened.window.permissions.review = None;
    opened.window.entry = Entry::Unknown;
    // Going to another page is an answer too: the person stays.
    opened.window.closing = None;
    persona_config::show_in_details(s, which, part.tab(), tx);
    tx.instant();
}

/// Asks before the typed words go with their page; the question covers the
/// window, so keeping them changes nothing under it.
fn ask(s: &mut App, which: WindowId, part: Part, tx: &mut Tx) {
    let Some(opening) = opened(s, which).map(|opened| opened.opening.clone()) else {
        return;
    };
    let focus = tx.focused().map(str::to_owned);
    let question = Confirmation {
        title: rules::LEAVE_TITLE.to_owned(),
        detail: rules::LEAVE_DETAIL.into(),
        cancel: rules::KEEP_EDITING,
        confirm: rules::THROW_AWAY,
        action: Box::new(move |s, tx| {
            let which = s.windows.id_of(tx.window_key());
            // The confirming press took the question away; this brings back
            // the details it covered.
            s.close_dialog(which);
            if opened(s, which).is_some_and(|opened| opened.opening == opening) {
                go(s, which, part, tx);
                crate::ui::focus_when_shown(tx, list_key(part));
            }
        }),
    };
    s.cover_with_reader(which, Dialog::Confirm(question), focus);
    tx.instant();
}

/// Brings the page of `tab` to the front, where a refused change shows why.
/// Somebody in the middle of another page isn't taken away from it.
pub(in crate::dialog) fn bring(s: &mut App, which: WindowId, tab: Tab, tx: &mut Tx) {
    let free = opened(s, which).is_some_and(|opened| {
        !inside(opened)
            && !row_open(opened)
            && !opened.questions.editing()
            && opened.window.part != Part::of(tab)
    });
    if free {
        go(s, which, Part::of(tab), tx);
    }
}

/// Opens the page that gives the Fonso its own bot.
pub(in crate::dialog) fn open_bot(s: &mut App, tx: &mut Tx) {
    let Some(agent) = opened(s, tx.window_key()).map(|opened| opened.agent().to_owned()) else {
        return;
    };
    let Some(bot) = crate::dialog::own_bot::opening(s, &agent) else {
        return;
    };
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.window.bot = Some(Box::new(bot));
        tx.instant();
    }
}

/// Back from that page. What was picked or typed there, and the steps under
/// way, are the app's and stay.
pub(super) fn close_bot(s: &mut App, tx: &mut Tx) -> bool {
    if opened(s, tx.window_key()).is_none_or(|opened| opened.own_bot().is_none()) {
        return false;
    }
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.window.bot = None;
    }
    crate::ui::focus_when_shown(tx, own_bot::BUTTON);
    tx.instant();
    true
}

/// Shows an archive that goes on again, from the left column.
fn follow_archive(s: &mut App, tx: &mut Tx) {
    let resumes = opened(s, tx.window_key())
        .is_some_and(|opened| opened.archive.is_none() && archive::can_resume(s, opened.agent()));
    if resumes && let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.change_page(Page::Rows);
        opened.archive = Some(archive::Form::default());
        crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
        tx.instant();
    }
}

/// The keys while the list has the keyboard: the arrows change the page at
/// once, a digit opens the page at that place, and Right, Return or Tab go
/// into the shown one.
pub(super) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && ev.mods == Mods::default() && closing::keep(s, tx) {
        return true;
    }
    if let Some(focused) = tx.focused()
        && tx.focus_within(PAGE)
        && let Some(entry) = entry(s, tx)
        && matches!(entry, Entry::Going)
    {
        *entry = Entry::First(focused.to_owned());
    }
    let Some(held) = opened(s, tx.window_key()) else {
        return false;
    };
    let part = held.window.part;
    let github = github(s, held);
    let mail = s.data.mail.available();
    let on_list =
        rules::parts(github, mail).any(|part| tx.focused() == Some(list_key(part).as_str()));
    if !on_list || ev.mods != Mods::default() {
        return false;
    }
    let to = match &ev.key {
        Key::Left => return true,
        Key::Up => rules::beside(part, false, github, mail),
        Key::Down => rules::beside(part, true, github, mail),
        Key::Right | Key::Enter | Key::Tab => {
            // A page with nothing to press leaves Tab to go on by itself.
            if !has_controls(s, held, part, s.windows.id_of(tx.window_key())) {
                return ev.key != Key::Tab;
            }
            if let Some(entry) = entry(s, tx) {
                *entry = Entry::Going;
            }
            if persona_config::enter(s, tx) {
                return true;
            }
            // Tab goes on to the page's first stop by itself. The first control
            // in the page may be one that only the arrows reach.
            if ev.key == Key::Tab {
                return false;
            }
            crate::ui::focus(tx, PAGE);
            return true;
        }
        Key::Text(digit) => match rules::by_digit(digit, github, mail) {
            Some(part) => part,
            None => return false,
        },
        _ => return false,
    };
    if to != part || inside(held) {
        show(s, to, tx);
    }
    true
}

/// Nothing draws which control is the first, so noting it marks nothing to be
/// drawn again.
fn entry<'a>(s: &'a mut App, tx: &Tx) -> Option<&'a mut Entry> {
    Some(&mut super::opened_quiet(s, tx.window_key())?.window.entry)
}

/// Whether the shown page has anything the keyboard can go to.
fn has_controls(s: &App, held: &Opened, part: Part, window: WindowId) -> bool {
    inside(held)
        || match part {
            Part::Workers => persona_config::can_check_again(s, held.made_of()),
            Part::Memory => parts::memories(held).is_some(),
            Part::GitHub => own_bot::button(s, held).is_some(),
            Part::Folders => !folders::keys(s, held).is_empty(),
            Part::Permissions => permissions::has_controls(s, held, window),
            Part::Mail => {
                mail::local(s, held)
                    && s.data
                        .mail
                        .inbox(held.agent())
                        .and_then(|inbox| inbox.overview.as_ref())
                        .is_some()
            }
            _ => true,
        }
}

/// Left on the page's first control goes back to the list; Return on the window itself is the bot's main button.
pub(super) fn after_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(held) = opened(s, tx.window_key()) else {
        return false;
    };
    let part = held.window.part;
    if held.own_bot().is_some() && crate::dialog::own_bot::key(s, ev, tx) {
        return true;
    }
    let held = opened(s, tx.window_key()).expect("the details are open");
    let first = matches!(
        &held.window.entry,
        Entry::First(first) if tx.focused() == Some(first.as_str())
    );
    if ev.key == Key::Left && first && !tx.text_focused() && !over(s, held) {
        crate::ui::focus(tx, list_key(part));
        return true;
    }
    false
}

/// The controls of the shown page that the arrows go through, top to bottom;
/// none on a page that has keys of its own.
pub(super) fn keys(s: &App, held: &Opened, which: WindowId) -> Vec<String> {
    match held.window.part {
        Part::About => about::keys(s, held, which),
        Part::Folders => {
            // Add a folder… stands beside the title, over the folders.
            let (mut keys, below): (Vec<_>, Vec<_>) = folders::keys(s, held)
                .into_iter()
                .partition(|key| folders::adds(key));
            keys.extend(below);
            keys
        }
        Part::GitHub => own_bot::button(s, held)
            .map(|_| own_bot::BUTTON.to_owned())
            .into_iter()
            .collect(),
        Part::Memory => parts::memories(held)
            .map(|_| MEMORIES.to_owned())
            .into_iter()
            .collect(),
        Part::Abilities
        | Part::Skills
        | Part::Mail
        | Part::Automations
        | Part::Permissions
        | Part::Tools
        | Part::Workers => Vec::new(),
    }
}

/// Where the keyboard waits once a page inside another closed by itself.
pub(super) fn list_focus(opened: &Opened) -> String {
    list_key(opened.window.part)
}
