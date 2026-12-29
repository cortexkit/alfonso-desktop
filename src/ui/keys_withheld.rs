//! The one shared element for keys that the Credential Vault keeps from AI
//! Model Routing: the button that asks to allow them, or that opens the
//! request while it waits, with what stands beside it. Every place that says
//! so draws this element under its sentence, so they look and act alike.

use alfonso_core::panes::keys_withheld::{Act, Face, Line};
use alfonso_core::panes::setup::operator_prompt;
use rune::{Cursor, El, Tx, col, row, text};

use super::action::{self, Size, Weight};
use super::scale::{CONTROL_SMALL, S8, TEXT};
use super::setup_offer::{self, OfferedLine};
use crate::source::vault_access;
use crate::state::App;

/// The least width that words beside the button keep before they go under it.
const WORDS_MIN: f32 = 160.;

/// How the element is drawn in one place.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    /// The button's key.
    pub key: &'a str,
    pub size: Size,
    /// The button's place in the order of the Tab key, where it has one.
    pub tab: Option<i32>,
}

/// The pieces of the element, for a place that has a layout of its own.
#[derive(Default)]
pub(crate) struct Parts {
    pub button: Option<El>,
    /// Why nothing waits for the person, in the vault's or the app's words.
    pub line: Option<El>,
    /// The way to let this computer ask the person, where it can't yet.
    pub set_up: Option<El>,
}

/// What the vault's rules say about `groups`, and whether to offer to set up
/// this computer's check.
fn facts(s: &App, groups: &[String]) -> (Face, bool) {
    let mut face = vault_access::face(s, groups);
    // The person answers the card on this computer only where it can check
    // that it's them.
    let set_up = face.act.is_some() && setup_offer::can_offer(s);
    face.line = face.line.filter(|line| !(set_up && line.cannot_ask));
    (face, set_up)
}

/// What the button of [`parts`] says, and how high everything else of it
/// stands over `width`, with the gap over each part.
pub(crate) fn measured(s: &App, groups: &[String], width: f32) -> (Option<&'static str>, f32) {
    let (Face { act, line, .. }, set_up) = facts(s, groups);
    let high = |words: &str| S8 + rune::text::measure(words, &[], TEXT, Some(width)).1;
    let mut under = line.map_or(0., |line| high(&line.words));
    if set_up {
        under += high(operator_prompt::CANT_CHECK_YET) + S8 + CONTROL_SMALL;
    }
    (act.map(|act| act.label()), under)
}

/// What stands with the sentence about `groups` of this computer's keys.
pub(crate) fn parts(s: &App, place: Place<'_>, groups: &[String]) -> Parts {
    let (Face { act, live, line }, set_up) = facts(s, groups);
    let small = |words: String, ink| text(words).font(TEXT).color(ink).min_w(0.).wrap();
    Parts {
        button: act.map(|act| button(s, place, groups, act, live)),
        line: line.map(|Line { words, .. }| small(words, s.palette.page_warning).role("status")),
        set_up: set_up.then(|| {
            let line = OfferedLine {
                words: operator_prompt::CANT_CHECK_YET.into(),
                button: true,
            };
            let key = format!("{}-setup-operator-prompt", place.key);
            setup_offer::element(s, &key, &line, |words| {
                small(words.to_owned(), s.palette.ink_2)
            })
        }),
    }
}

/// The same as one element, to stand under the sentence. None where the app
/// can offer and say nothing.
pub(crate) fn element(s: &App, place: Place<'_>, groups: &[String]) -> Option<El> {
    let Parts {
        button,
        line,
        set_up,
    } = parts(s, place, groups);
    if button.is_none() && line.is_none() {
        return None;
    }
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .center_y()
                    .gap(S8)
                    .children(button)
                    .children(line.map(|line| line.grow(1.).min_w(WORDS_MIN).shrink())),
            )
            .children(set_up),
    )
}

fn button(s: &App, place: Place<'_>, groups: &[String], act: Act, live: bool) -> El {
    // Keep the focus key, but never let a press held across a refresh land
    // on a different group, or on a request that replaced the first one.
    let target = match &act {
        Act::Allow(permission) => format!("allow-{}", permission.group()),
        Act::Open(_, card) => format!("open-{card}"),
    };
    let parent = row().key(format!("{}-{target}-{live}", place.key));
    let face = action::button(&s.palette, act.label(), Weight::Plain, place.size, live)
        .key(place.key.to_owned());
    let face = match place.tab {
        Some(at) => face.tab_index(at),
        None => face,
    };
    if !live {
        // It keeps the keyboard while the request is on its way: a disabled
        // button would hand it on to the next control.
        return parent.child(
            face.disabled(false)
                .focusable(true)
                .aria_disabled(true)
                .cursor(Cursor::Default),
        );
    }
    let control = place.key.to_owned();
    let groups = groups.to_vec();
    parent.child(face.focus_on_press().press_on_return().on_press(
        move |s: &mut App, tx: &mut Tx| {
            vault_access::press(s, &control, &groups, &act, tx);
        },
    ))
}
