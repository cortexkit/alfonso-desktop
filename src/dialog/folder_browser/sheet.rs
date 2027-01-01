//! A folder browser as a dialog of its own: the title naming the computer,
//! what the folder is for under it, the browser, and Cancel and Choose this
//! folder. Its holder says what each button does.

use alfonso_core::panes::details_dialog as rules;
use alfonso_core::panes::details_dialog::folder_browser::{Browser, Load, Reading, View};
use alfonso_core::panes::projects::paired::{CHOOSE_THIS, browse_title};
use rune::{El, Tx, col, el, row};

use super::{HINTS, Host, Move, Seen, Status, folder_lines, list, trail};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{S12, S16};

const WIDTH: f32 = 600.;

/// How far the browser's content stands in from the dialog's sides.
const INSET: f32 = 20.;
/// The side of the computer in the head.
const TILE_ICON: f32 = 23.;

/// What a dialog with a folder browser shows.
pub(crate) struct Sheet<'a> {
    pub(crate) browser: &'a Browser,
    /// The computer's label, as the title names it.
    pub(crate) computer: &'a str,
    /// What the folder is for.
    pub(crate) purpose: String,
    /// Whether what the browser shows still stands.
    pub(crate) current: bool,
    /// Why the open folder must not be used, even after it was listed.
    pub(crate) refusal: Option<&'static str>,
}

/// The dialog's buttons: their keys, and what each does.
pub(crate) struct Buttons {
    pub(crate) cancel: (&'static str, fn(&mut App, &mut Tx)),
    pub(crate) choose: (&'static str, fn(&mut App, &mut Tx)),
    /// Try again, under a read that failed.
    pub(crate) again: (&'static str, fn(&mut App, &mut Tx)),
}

/// Takes `step` in a browser whose holder adds no row of its own, as
/// [`Host::act`] says.
pub(crate) fn take(browser: &mut Browser, step: Move<'_>) -> bool {
    match step {
        Move::Step(by) => browser.step(None, by).is_some(),
        Move::Type(text, now) => browser.typed(None, text, now),
        Move::OpenHighlighted => browser.open_highlighted(None),
        Move::OpenRow(index) => {
            let row = browser.row_at(None, index);
            row.is_some_and(|row| browser.open(None, &row.path))
        }
        Move::Press(path) => {
            browser.highlight_row(path);
            browser.open(None, path)
        }
        Move::Up => browser.up(),
        Move::Crumb(index) => browser.open_crumb(index),
    }
}

fn action(
    s: &App,
    (key, press): (&'static str, fn(&mut App, &mut Tx)),
    label: &str,
    weight: Weight,
    enabled: bool,
) -> FootAction {
    foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    )
    .bind(|el| {
        el.focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(crate::ui::hand_if(enabled))
            .on_press(press)
    })
}

fn rule(s: &App) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

/// The dialog for `sheet`, held by `H`.
pub(crate) fn frame<H: Host>(s: &InWindow, sheet: Sheet<'_>, buttons: Buttons) -> Frame {
    let p = &s.palette;
    let Sheet {
        browser,
        computer,
        purpose,
        current,
        refusal,
    } = sheet;
    let title = browse_title(computer);
    let mut head = Head::new(s, title.clone());
    head.tile = Some(icon(&icons::MONITOR, TILE_ICON, p.ink_2).a11y_hidden());
    head.subtitle = Some(purpose);
    head.close_last = true;
    let mut foot = Foot::new(HINTS);
    foot.escape_action(rules::CANCEL);
    foot.actions.push(action(
        s,
        buttons.cancel,
        rules::CANCEL,
        Weight::Plain,
        true,
    ));
    foot.actions.push(action(
        s,
        buttons.choose,
        if refusal.is_some() {
            "Choose another…"
        } else {
            CHOOSE_THIS
        },
        Weight::Primary,
        current && browser.complete().is_some(),
    ));
    let status = Status {
        current,
        cleared: !current,
        held: false,
        ended: None,
    };
    let failed = match browser.view() {
        View::Places(Load::Failed(_)) => true,
        View::Folder(open) => matches!(open.reading, Reading::Failed(_)),
        View::Places(_) => false,
    };
    let again = move || {
        row().child(
            action(
                s,
                buttons.again,
                rules::TRY_AGAIN,
                Weight::Plain,
                failed && current,
            )
            .into_control(),
        )
    };
    let seen = Seen {
        browser,
        lead: None,
        roots: &[],
    };
    let body = col()
        .key(H::KEY)
        .min_w(0.)
        .w_full()
        .px(INSET)
        .py(S16)
        .gap(S12)
        .child(trail::<H>(s, browser, computer, &status))
        .child(rule(s))
        .child(list::<H>(s, &seen, computer, &status, &again))
        .child(rule(s))
        .children(folder_lines::<H>(s, browser, computer, &status, &again))
        .children(refusal.map(|words| {
            rune::text(words)
                .color(p.danger)
                .wrap_anywhere()
                .role("status")
        }));
    Frame {
        width: WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}
