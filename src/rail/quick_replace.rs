//! The list Replace… opens in the sheet that changes a computer's three
//! personas: what can stand in place of one of them, each with Choose, and
//! under them the two ways to make another persona in the app's persona
//! editor.
//!
//! Choose puts a persona in the draft and goes back to the three, as Back and
//! Escape do without choosing. The cross closes the whole sheet, as it does
//! over the three. What is listed, and whether a persona can be made here, is
//! [`crate::source::quick_sessions::saves::replace`]'s to say.
//!
//! Fork an existing persona… opens a menu of the personas it can copy, so
//! nothing opens in the editor before the person said which.

use std::borrow::Cow;

use rune::{El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::ScrollBar as _;

use super::quick_form::on;
use super::quick_personas::{BODY_X, BODY_Y, Entry, WIDTH, button, foot_row, head, line};
use crate::dialog::{Chrome, Ground, Surface};
use crate::icons;
use crate::menu::{self, Item};
use crate::palette::Palette;
use crate::source::quick_sessions::saves::replace::{self, Making};
use crate::source::quick_sessions::saves::{Row, Sheet};
use crate::state::{App, InWindow};
use crate::ui::action::Weight;
use crate::ui::scale::{BODY, CONTROL_LARGE, RADIUS_CONTROL, S2, TEXT};
use crate::ui::{SEMIBOLD, hand_if, icon};

/// The keys of the list's parts.
pub(crate) const FORK: &str = "quick-replace-fork";
pub(crate) const CREATE: &str = "quick-replace-create";
pub(crate) const BACK: &str = "quick-replace-back";
pub(crate) const NOTE: &str = "quick-replace-note";
pub(crate) const NONE: &str = "quick-replace-none";
const SCROLL: &str = "quick-replace-scroll";

/// The keys of the persona with exactly the selector `selector`, of what it
/// is for and of its Choose. A press begun on one persona never ends on
/// another, also where the list changes in between.
pub(crate) fn offer_key(selector: &str) -> String {
    format!("quick-replace-offer-{selector}")
}
pub(crate) fn offer_about_key(selector: &str) -> String {
    format!("quick-replace-about-{selector}")
}
pub(crate) fn choose_key(selector: &str) -> String {
    format!("quick-replace-choose-{selector}")
}

/// What the list says.
pub(crate) const YOURS: &str = "Your session personas";
pub(crate) const MAKE: &str = "Make a session persona in Catalog";
pub(crate) const FORK_WORDS: &str = "Fork an existing persona\u{2026}";
pub(crate) const CREATE_WORDS: &str = "Create from scratch\u{2026}";
pub(crate) const CHOOSE_WORDS: &str = "Choose";
pub(crate) const BACK_WORDS: &str = "Back";
/// What a screen reader calls the menu of personas to copy.
const FORK_MENU: &str = "Fork an existing persona";

/// The list's measures.
const HEADING: TextStyle = TextStyle::new(HEADING_SIZE, SEMIBOLD).lh(HEADING_LINE);
const HEADING_SIZE: f32 = 12.;
const HEADING_LINE: f32 = 17.3;
const HEADING_BELOW: f32 = 9.;
/// The room above and below the rule between the personas and the ways to
/// make one.
const RULE_ROOM: f32 = 11.;
/// A persona whose lines are one each. The list measures the others as it
/// draws them.
const OFFER_HEIGHT: f32 = 63.7;
const CHOOSE_WIDTH: f32 = 67.1;
const BACK_WIDTH: f32 = 51.8;
const WAY_GAP: f32 = 9.;
const WAY_ICON: f32 = 15.;

pub(crate) fn title(replaced: &str) -> String {
    format!("Replace {replaced}")
}

/// What stands in the list's place where the computer a sentence names
/// `place` has nothing else to choose.
pub(crate) fn none_words(place: &str) -> String {
    format!("No other persona on {place} can be used in a quick session.")
}

/// Where personas are made for another computer, which a sentence names
/// `place`.
pub(crate) fn elsewhere_words(place: &str) -> String {
    format!("To fork or create a persona, open Catalog in Alfonso on {place}.")
}

/// The list of what can stand at position `at` of `sheet`.
pub(super) fn draw(s: &InWindow, sheet: &Sheet, at: usize) -> Surface {
    let p = &s.palette;
    let place = on(s, &sheet.owner);
    let title = title(&sheet.rows()[at].title);
    // The head and the foot stay in sight where the personas are many.
    let personas = col()
        .key(SCROLL)
        .w_full()
        .min_w(0.)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(BODY_X)
                .py(BODY_Y)
                .child(heading(p, YOURS))
                .child(offers(s, sheet, &place))
                .children(make(p, sheet, &place)),
        )
        .scroll_bar(&s.kit);
    let back = button(p, BACK_WORDS, Weight::Plain, BACK_WIDTH)
        .key(BACK)
        .on_press(replace::back);
    let foot = foot_row(p).child(el().grow(1.).min_w(S2)).child(back);
    Surface {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.raised),
        chrome: Chrome {
            padding: 0.,
            scroll: false,
            focus_surface: true,
        },
        body: col()
            .w_full()
            .shrink()
            .min_h(0.)
            .child(head(s, &title))
            .child(personas)
            .child(foot),
    }
}

fn heading(p: &Palette, words: &'static str) -> El {
    text(words)
        .font(HEADING)
        .color(p.ink_3)
        .role("heading")
        .label(words)
        .mb(HEADING_BELOW)
}

/// The personas to choose from, or in their place why there are none: they
/// are being read, couldn't be, or there is no other.
fn offers(s: &InWindow, sheet: &Sheet, place: &str) -> El {
    let p = &s.palette;
    let holder = col().w_full().min_w(0.);
    let Some(offers) = sheet.offers() else {
        return holder.children(line(s, sheet, place));
    };
    if offers.is_empty() {
        return holder.child(
            text(none_words(place))
                .key(NONE)
                .font(BODY)
                .color(p.ink_2)
                .role("status")
                .wrap()
                .w_full()
                .min_w(0.),
        );
    }
    let (keys, rows) = (offers.clone(), offers.clone());
    holder.growth(GrowthSpec::default()).virtual_rows(
        offers.len(),
        OFFER_HEIGHT,
        move |_: &App, at| match keys.get(at) {
            Some(row) => Cow::Owned(offer_key(&row.selector)),
            None => Cow::Borrowed(""),
        },
        move |s: &App, at| match rows.get(at) {
            Some(row) => offer(&s.palette, row),
            None => el(),
        },
    )
}

fn offer(p: &Palette, shown: &Row) -> El {
    let selector = shown.selector.clone();
    let choose = button(p, CHOOSE_WORDS, Weight::Plain, CHOOSE_WIDTH)
        .key(choose_key(&selector))
        .label(format!("{CHOOSE_WORDS} {}", shown.title))
        .on_press(move |s: &mut App, tx: &mut Tx| replace::choose(s, &selector, tx));
    Entry {
        key: offer_key(&shown.selector),
        about_key: offer_about_key(&shown.selector),
        title: &shown.title,
        beside: None,
        about: shown.about.clone(),
        ink: p.ink_3,
        button: choose,
    }
    .draw(p)
}

/// The two ways to make a persona, under a rule. For another computer they
/// take no press, and a line says where to go.
fn make(p: &Palette, sheet: &Sheet, place: &str) -> Option<El> {
    let (forks, creates) = match sheet.making() {
        Making::Nowhere => return None,
        Making::Elsewhere => (false, false),
        Making::Here { forks } => (forks, true),
    };
    let fork = way(
        p,
        FORK,
        icons::module_icon(Some("git-fork")),
        FORK_WORDS,
        forks,
    );
    let fork = if forks {
        fork.on_press(open_forks)
    } else {
        fork
    };
    let create = way(p, CREATE, &icons::PLUS, CREATE_WORDS, creates);
    let create = if creates {
        create.on_press(replace::create)
    } else {
        create
    };
    let elsewhere = (!creates).then(|| {
        text(elsewhere_words(place))
            .key(NOTE)
            .font(TEXT)
            .color(p.ink_3)
            .wrap()
            .w_full()
            .min_w(0.)
            .mt(HEADING_BELOW)
    });
    Some(
        col()
            .w_full()
            .min_w(0.)
            .child(el().w_full().h(1.).fill(p.rule).my(RULE_ROOM))
            .child(heading(p, MAKE))
            .child(fork)
            .child(create)
            .children(elsewhere),
    )
}

/// One way to make a persona: its icon and words on a line of its own.
fn way(p: &Palette, key: &'static str, glyph: &'static rune::Icon, words: &str, on: bool) -> El {
    let ink = if on { p.ink } else { p.faint_words() };
    row()
        .key(key)
        .role("button")
        .label(words)
        .w_full()
        .min_w(0.)
        .min_h(CONTROL_LARGE)
        .gap(WAY_GAP)
        .center_y()
        .radius(RADIUS_CONTROL)
        .focusable(on)
        .keyboard_focus_only()
        .disabled(!on)
        .cursor(hand_if(on))
        .press_on_return()
        .child(icon(glyph, WAY_ICON, ink).a11y_hidden())
        .child(
            text(words)
                .font(BODY)
                .color(ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

/// Shows the personas that can be copied, under Fork an existing persona….
/// Two of one title each say which they are.
fn open_forks(s: &mut App, tx: &mut Tx) {
    let found = replace::forkable(s, tx.window_key());
    let ends = found
        .iter()
        .enumerate()
        .filter_map(|(at, one)| Some((at, one.apart.clone()?)))
        .collect();
    let items: Vec<Item> = found
        .into_iter()
        .map(|one| Item::action(one.title, move |s, tx| replace::fork(s, &one.selector, tx)))
        .collect();
    if !items.is_empty() {
        menu::Opened::new(FORK.to_owned(), FORK_MENU, items)
            .ends(ends)
            .highlight_first()
            .align_start()
            .show(s, tx);
    }
}

/// Escape in the list goes back to the three. Over the three it is left to
/// the dialog, which closes.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let listing = crate::shown::Shown::peek(&s.windows.get(tx.window_key()).dialog)
        .as_ref()
        .and_then(crate::source::quick_sessions::saves::opened)
        .is_some_and(|sheet| sheet.replacing().is_some());
    if !listing || ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    replace::back(s, tx);
    true
}
