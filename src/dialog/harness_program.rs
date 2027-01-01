//! The dialog that installs a program some sign-ins and chats need, such as
//! Claude Code, or asks before CortexKit's own copy is removed. Its pages
//! and words are core's (`alfonso_core::panes::harness_install`), made from
//! how the program stands on this computer, so another window that opens it
//! for the same program shows the same state.
//!
//! Install and Remove are each one press through the input gate and send
//! one operation (`source/harness_programs.rs`). Closing the dialog ends
//! nothing: an installation goes on in the service.

use alfonso_core::panes::harness_install::{self as rules, Act, Button, Opening, Page};
use alfonso_core::wire::harness_programs::{MODULE_ID, State, Write};
use rune::{Color, El, Key, KeyEvent, Mods, Tx, col, row, text};

use super::{Dialog, Foot, FootAction, Frame, Ground, Head, SURFACE, Weight, foot_action};
use crate::source::harness_programs as source;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{BODY, S4, S8, S12, S16, TEXT};

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// As wide as Add on Sign-ins & keys, whose last page it is after a sign-in
/// that needs a program.
const WIDTH: f32 = 560.;

/// The button that closes the dialog, whatever it says: it keeps the
/// keyboard while the page changes around it.
pub(crate) const CLOSE: &str = "harness-program-close";
/// The button that installs or removes, tries it again, or opens the place
/// that can help.
pub(crate) const MAIN: &str = "harness-program-main";
/// The link to the maker's terms.
pub(crate) const TERMS: &str = "harness-program-terms";
/// The line that says how far the installation is.
pub(crate) const LINE: &str = "harness-program-line";
/// The way to set this computer up so that it can ask the person.
pub(crate) const SET_UP: &str = "harness-program-setup-operator-prompt";

pub struct Opened {
    /// The program, as the service names it.
    harness: String,
    write: Write,
    opening: Opening,
    /// The confirmation stays drawn until the removal has an answer.
    removing: Option<Page>,
    /// "Signed in as …", over the question at the end of a sign-in.
    signed_in: Option<String>,
    /// The control that opened it, for the keyboard once it closes.
    return_focus: Option<String>,
}

impl Opened {
    /// The control that takes the keyboard once the dialog closes.
    pub(super) fn return_focus(&self) -> Option<String> {
        self.return_focus.clone()
    }

    fn page(&self, s: &App) -> Option<Page> {
        let programs = &s.data.harness_programs.programs;
        match self.write {
            Write::Install => rules::install_page(&self.harness, programs, self.opening),
            Write::Remove => rules::remove_page(&self.harness, programs),
        }
    }
}

/// Opens the dialog over the window `tx` runs in, for a press on a control
/// keyed `from`. A form open there, such as New Fonso, stays under it.
/// `signed_in` says that the press stands beside a sign-in of the person's
/// that needs the program.
pub(crate) fn open(
    s: &mut App,
    harness: &str,
    write: Write,
    signed_in: bool,
    from: &str,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let dialog = Dialog::HarnessProgram(Box::new(Opened {
        harness: harness.to_owned(),
        write,
        opening: Opening {
            signed_in,
            fresh: false,
        },
        signed_in: None,
        removing: None,
        return_focus: Some(from.to_owned()),
    }));
    forget_trouble(s, harness);
    if s.windows.get(window).dialog.is_some() {
        s.cover_with_reader(window, dialog, Some(from.to_owned()));
    } else {
        s.open_dialog(window, dialog);
    }
    tx.instant();
}

/// Puts the dialog in the place of Add on Sign-ins & keys over `window`,
/// whose sign-in, kept for `name`, needs `harness`: Add's last page.
pub(crate) fn follow_sign_in(s: &mut App, window: WindowId, harness: &str, name: Option<&str>) {
    forget_trouble(s, harness);
    let signed_in = Some(rules::signed_in(name));
    // One that runs already is followed to its end, as in any dialog.
    let runs = s
        .data
        .harness_programs
        .programs
        .row(harness)
        .is_some_and(|row| row.state == State::Installing);
    s.open_dialog(
        window,
        Dialog::HarnessProgram(Box::new(Opened {
            harness: harness.to_owned(),
            write: Write::Install,
            opening: Opening {
                signed_in: true,
                fresh: !runs,
            },
            removing: None,
            signed_in,
            return_focus: None,
        })),
    );
}

/// An earlier press's refusal isn't the answer to a dialog opened now,
/// unless another window still shows it.
fn forget_trouble(s: &mut App, harness: &str) {
    let shown = s.windows.ids().into_iter().any(|window| {
        matches!(&*s.windows.get(window).dialog,
            Some(Dialog::HarnessProgram(opened)) if opened.harness == harness)
    });
    if !shown {
        crate::shown::Shown::apply(&mut s.data.harness_programs, |held| {
            held.programs.put_away(harness)
        });
    }
}

/// Whether the dialog is over: the copy it asked to remove is gone, or the
/// program a sign-in needed turned out to be ready before anything was
/// pressed.
pub(super) fn over(s: &App, opened: &Opened) -> bool {
    match opened.page(s) {
        None => true,
        Some(_) if opened.opening.fresh => {
            let programs = &s.data.harness_programs.programs;
            programs.row(&opened.harness).is_some_and(|row| row.ready())
        }
        Some(_) => false,
    }
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::HarnessProgram(opened)) => Some(opened),
        _ => None,
    }
}

/// A press on the button that does `act`, drawn on a page of the program
/// `harness`.
fn press(s: &mut App, harness: &str, act: Act, tx: &mut Tx) {
    // The page may have changed since it was drawn: a button does only what
    // the page still offers.
    let offered = opened(s, tx.window_key())
        .filter(|opened| opened.harness == harness)
        .and_then(|opened| opened.page(s))
        .is_some_and(|page| page.buttons.iter().any(|button| button.act == act));
    if !offered {
        return;
    }
    match act {
        Act::Close => super::close(s, tx),
        Act::Install => write(s, harness, Write::Install, tx),
        Act::Remove => write(s, harness, Write::Remove, tx),
        Act::Updates => leave_for(s, tx, |s, tx| {
            crate::panes::settings::open(s, alfonso_core::panes::settings::Page::Updates, tx);
        }),
        Act::Settings => leave_for(s, tx, open_settings),
        Act::Doctor => {
            s.press_doctor(
                alfonso_core::panes::doctor::CalledFrom::CommandList,
                None,
                None,
                tx,
            );
            tx.instant();
        }
    }
}

/// Third-Party Harnesses' settings page.
pub(crate) fn open_settings(s: &mut App, tx: &mut Tx) {
    crate::panes::settings::open(
        s,
        alfonso_core::panes::settings::Page::Module(MODULE_ID.into()),
        tx,
    );
    // Unlike the Settings shortcut, this link is for the computer's program.
    // A project cannot switch it on and would show an empty page.
    if matches!(crate::panes::settings::shown_page(s, tx.window_key()),
        alfonso_core::panes::settings::Page::Module(id) if id == MODULE_ID)
    {
        crate::panes::settings::opening_level(s, tx.window_key(), None);
    }
}

fn leave_for(s: &mut App, tx: &mut Tx, open: impl FnOnce(&mut App, &mut Tx)) {
    s.close_dialog(tx.window_key());
    open(s, tx);
}

fn write(s: &mut App, harness: &str, write: Write, tx: &mut Tx) {
    if s.data.harness_programs.programs.sending(harness).is_some()
        || !s.allows(MAIN, &write.operation(harness), tx)
    {
        return;
    }
    let showing = if write == Write::Remove {
        opened(s, tx.window_key()).and_then(|opened| opened.page(s))
    } else {
        None
    };
    source::send(s, write, harness);
    let holds_main =
        showing.is_some() && s.data.harness_programs.programs.sending(harness) == Some(write);
    if let Some(Dialog::HarnessProgram(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        // From here on the page says what became of this press.
        opened.opening.fresh = false;
        opened.signed_in = None;
        opened.removing = showing;
    }
    // Keep focus on Remove while it stays visible; otherwise the dialog takes it.
    crate::ui::focus(tx, if holds_main { MAIN } else { SURFACE });
    tx.instant();
}

/// Return while the dialog itself has the keyboard is Done once the program
/// is ready. On every other page it presses nothing.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Enter
        || ev.mods != Mods::default()
        || tx.key_repeat()
        || tx.focused() != Some(SURFACE)
    {
        return false;
    }
    let done = opened(s, tx.window_key())
        .and_then(|opened| opened.page(s))
        .is_some_and(|page| page.return_presses);
    if done {
        super::close(s, tx);
    }
    done
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let removing = opened.removing.as_ref().filter(|_| {
        s.data.harness_programs.programs.sending(&opened.harness) == Some(Write::Remove)
    });
    let page = removing
        .cloned()
        .or_else(|| opened.page(s))
        .unwrap_or_else(Page::gone);
    let covers = !s.window().covered_dialogs.is_empty();
    let mut foot = Foot::new(if page.return_presses {
        vec![(&["Return"][..], rules::DONE)]
    } else {
        Vec::new()
    });
    let buttons: Vec<Button> = page
        .buttons
        .iter()
        .copied()
        // Another place would open behind the form this dialog stands over.
        .filter(|button| {
            !covers || !matches!(button.act, Act::Updates | Act::Settings | Act::Doctor)
        })
        .collect();
    if page.return_presses {
        // Escape does what Return does here, which one hint says.
        foot.hide_escape_hint();
    } else if let Some(close) = buttons.iter().find(|button| button.act == Act::Close) {
        foot.escape_action(close.label);
    }
    let last = buttons.len().saturating_sub(1);
    foot.actions = buttons
        .iter()
        .enumerate()
        .map(|(at, button)| action(s, &opened.harness, *button, at == last, removing.is_some()))
        .collect();
    let line = |words: &str, ink: Color| {
        text(words.to_owned())
            .font(BODY)
            .color(ink)
            .w_full()
            .min_w(0.)
            .wrap_anywhere()
    };
    let count = page.lines.len();
    let lines = page.lines.iter().enumerate().map(|(at, words)| {
        let says = |words: &str| {
            let says = line(words, p.ink_2);
            if page.live && at == 0 {
                says.key(LINE).role("status")
            } else {
                says
            }
        };
        if page.cannot_ask && at == 0 {
            use alfonso_core::wire::projects::cannot_ask_words;
            let today = cannot_ask_words(words, s.data.operator_prompt());
            let offer = crate::ui::setup_offer::cannot_ask(s, words, &today);
            return crate::ui::setup_offer::element(s, SET_UP, &offer, says);
        }
        let says = says(words);
        match page.terms.filter(|_| at + 1 == count) {
            Some((terms, url)) => col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .child(says)
                .child(terms_line(s, terms, url)),
            None => says,
        }
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .children(
            opened
                .signed_in
                .as_deref()
                .map(|words| line(words, p.ink).role("status")),
        )
        .children(
            page.bar
                .map(|share| super::setup::draw::bar(p, share.unwrap_or(0.), 6.)),
        )
        .children(lines)
        .children(page.quiet.as_deref().map(|words| {
            text(words.to_owned())
                .font(TEXT)
                .color(p.ink_3)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
        }));
    Frame {
        width: WIDTH,
        label: page.title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, page.title.clone()),
        body,
        foot,
    }
}

/// "Anthropic’s terms apply.", its first words a link to them.
fn terms_line(s: &App, terms: &'static str, url: &'static str) -> El {
    let p = &s.palette;
    let link = row()
        .key(TERMS)
        .role("link")
        .label(terms)
        .focusable(true)
        // After the page's buttons: Tab goes to Not now first.
        .tab_index(super::BODY_TAB + 1)
        .cursor(rune::Cursor::Pointer)
        .child(
            text(terms)
                .font(BODY)
                .color(p.link_ink)
                .nowrap()
                .a11y_hidden(),
        );
    row()
        .min_w(0.)
        .flex_wrap()
        .gap(S4)
        .child(crate::ui::pressable(
            link,
            move |s: &mut App, tx: &mut Tx| crate::panes::document::web(s, url.to_owned(), tx),
        ))
        .child(text("apply.").font(BODY).color(p.ink_2).nowrap())
}

fn action(s: &App, harness: &str, button: Button, last: bool, removing: bool) -> FootAction {
    let (key, main) = match button.act {
        Act::Close => (CLOSE, last),
        _ => (MAIN, true),
    };
    let weight = if main { Weight::Primary } else { Weight::Plain };
    let harness = harness.to_owned();
    foot_action(s, key, button.label, weight).bind(move |control| {
        let control = control
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(super::BODY_TAB);
        if removing && button.act == Act::Remove {
            return crate::ui::action::dim_waiting(control);
        }
        crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
            press(s, &harness, button.act, tx)
        })
    })
}
