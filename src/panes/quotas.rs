//! Draws the fleet's provider quotas and the rows that open account details.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use alfonso_core::panes::quotas::{
    self as rules, Account, AccountId, Bar, Card, Cards, Credit, Limit, LimitForm,
    ResetConfirmation, StripItem, Tile, Tone, Unmetered, View,
};
use alfonso_core::wire::saved_reset::Target;
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{Drawn, EDGE, GUTTER, HEAD, LINE_HEIGHT, STRIP_GAP, notice, room};
use crate::shared_clock::Now;
use crate::state::{App, InWindow};
use crate::ui::scale::{META, S4, S8, S10, S12, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, icon, label};
use crate::views::Component;
use crate::{dialog::usage_account, icons, palette::Palette};

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

const END: f32 = 14.;
const FADE: f32 = 18.;
const TILE_HEIGHT: f32 = 104.;
// The room a card keeps clear on its left and right, inside its border.
const CARD_X: f32 = 14.;

/// The reset control a screen reader has activated once and may activate
/// again to spend it. Which account each pane points to is the window's
/// own ([`Views`]).
#[derive(Default)]
pub struct State {
    pub(crate) preview: Option<(Target, f32)>,
    pub(crate) confirmation: ResetConfirmation,
    // When the waiting control stops waiting, twice: on the clock all
    // windows share, by which any of them is woken for it, and as the
    // instant `ResetConfirmation` compares with.
    pub(crate) confirmation_due: Option<(f64, Instant)>,
}

/// Which account each pane's arrow keys point to in one window, and which
/// panes drew rows there. Kept in the window's `PaneViews`.
#[derive(Default)]
pub struct Views {
    selected: HashMap<u64, AccountId>,
    // The short strip draws no rows and has no account navigation.
    rows_drawn: RefCell<HashSet<u64>>,
}

impl State {
    /// No control waits for a second activation any more. A completed hold
    /// calls this, so a reset spent by holding leaves nothing ready behind.
    pub(crate) fn clear_confirmation(&mut self) {
        self.confirmation.clear();
        self.confirmation_due = None;
    }

    /// Whether a readied control's time is up, so `expire_confirmation` has
    /// something to let go; while it is not, asks for a frame at its time.
    /// Looked at through a shared borrow: the poll borrows this pane's state
    /// mutably only when its time is up.
    pub(crate) fn confirmation_due(&self, now: Now, tx: &mut Tx) -> bool {
        let Some((wake, _)) = self.confirmation_due else {
            return false;
        };
        if now.seconds() < wake {
            tx.wake_at(now.wake(wake));
            return false;
        }
        true
    }

    /// Called on every poll. Ends the wait once its time has run out, with
    /// no input needed, and says whether it did, so the control is drawn
    /// again under its usual name.
    pub(crate) fn expire_confirmation(&mut self, now: Now, tx: &mut Tx) -> bool {
        let Some((wake, until)) = self.confirmation_due else {
            return false;
        };
        if now.seconds() < wake {
            tx.wake_at(now.wake(wake));
            return false;
        }
        self.confirmation.expire(until);
        self.confirmation_due = None;
        true
    }
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [w, h] = room(pane)?;
    let own = &s.window().panes.quotas;
    let view = rules::view(
        &s.data.quotas,
        s.fleet_model().now,
        [w, h],
        GUTTER,
        s.zone(),
    );
    let shown = match view {
        View::Notice(words) => {
            own.rows_drawn.borrow_mut().remove(&pane);
            return Some(notice(s, pane, Component::Quotas, words.text()));
        }
        View::Strip(items) => {
            own.rows_drawn.borrow_mut().remove(&pane);
            return Some(Drawn {
                recessed: false,
                column: None,
                body: strip(items, &s.palette),
                bare: true,
                count: None,
                trailing: None,
            });
        }
        View::Cards(shown) => shown,
    };
    own.rows_drawn.borrow_mut().insert(pane);
    let rows = rules::account_rows(&s.data.quotas);
    let picked = rules::picked(&rows, own.selected.get(&pane));
    // The picked account shows its wash only while the pane holds the
    // keyboard.
    let ring = picked.is_some() && super::shows_ring(s, pane);
    let form = limit_form(w, &shown);
    Some(Drawn {
        // The cards sit on the recessed sheet, and the header keeps to the
        // centred column they are laid in.
        recessed: true,
        column: Some(shown.width),
        body: cards(shown, pane, h, &s.palette, form, (picked, ring)),
        bare: false,
        count: None,
        trailing: None,
    })
}

fn words(line: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(line.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(ink)
}

pub(crate) fn tone_ink(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Plenty | Tone::Tight => p.ink_2,
        Tone::UsedUp => p.danger,
    }
}

pub(crate) fn bar(shown: Bar, p: &Palette) -> El {
    let fill = match shown.tone {
        Tone::Plenty => p.bar_ok,
        Tone::Tight => p.bar_part,
        Tone::UsedUp => p.bar_bad,
    };
    el().w_full().h(5.).radius(2.5).fill(p.sheet_3).child(
        el().w_frac(shown.fraction as f32)
            .h_full()
            .radius(2.5)
            .fill(fill),
    )
}

fn strip(items: Vec<StripItem>, p: &Palette) -> El {
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center_y()
        .gap(STRIP_GAP)
        .px(GUTTER)
        .child(label(
            rules::CAPTION.to_uppercase(),
            10.5,
            SEMIBOLD,
            p.ink_3,
        ))
        .children(items.into_iter().map(|item| {
            label(
                item.text,
                12.5,
                REGULAR,
                item.tone.map_or(p.ink_3, |tone| tone_ink(tone, p)),
            )
        }))
}

/// The one form every limit takes in a pane `width` points wide, from the
/// width of an account's rows there and the longest name among its limits.
fn limit_form(width: f32, shown: &Cards) -> LimitForm {
    let columns = shown.columns.len() as f32;
    let content = (width - 2. * EDGE).min(shown.width) - 2. * GUTTER;
    let card = (content - (columns - 1.) * rules::CARD_GAP) / columns;
    let row = card - 2. * (1. + CARD_X);
    let longest = shown
        .columns
        .iter()
        .flatten()
        .flat_map(|card| &card.accounts)
        .flat_map(|account| &account.limits)
        .map(|limit| rune::text::measure(&limit.name, &[], META, None).0)
        .fold(0., f32::max);
    rules::limit_form(row, longest)
}

fn scroll_key(pane: u64) -> String {
    format!("quota-scroll-{pane}")
}

/// The account picked in the pane, if any, and whether its wash shows.
type Picked<'a> = (Option<&'a AccountId>, bool);

fn cards(
    shown: Cards,
    pane: u64,
    height: f32,
    p: &Palette,
    form: LimitForm,
    picked: Picked<'_>,
) -> El {
    let tiles = col()
        .w_full()
        .equal_columns(usize::from(shown.tiles_per_row))
        .gap(rules::TILE_GAP)
        .children(shown.tiles.into_iter().map(|shown| tile(shown, p)));
    let stacks = row()
        .w_full()
        .equal_columns(shown.columns.len())
        .items_start()
        .gap(rules::CARD_GAP)
        .children(shown.columns.into_iter().map(|stack| {
            col().min_w(0.).gap(rules::CARD_GAP).children(
                stack
                    .into_iter()
                    .map(|shown| card(shown, pane, p, form, picked)),
            )
        }));
    let content = col()
        .w_full()
        .px(GUTTER)
        .pb(END)
        .gap(rules::CARD_GAP)
        .child(tiles)
        .child(stacks)
        // Money charged per use has its limits in Analytics' Budgets, which
        // points back here for subscriptions.
        .child(
            rune::text(alfonso_core::panes::spending::FROM_USAGE)
                .font(TEXT)
                .color(p.ink_3)
                .key("quota-spending-line")
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        // The last line, so that nothing moves when it comes or goes.
        .children(
            shown
                .behind
                .map(|line| words(line, 11.5, REGULAR, p.ink_3).wrap()),
        );
    let fade = FADE.min((height - HEAD).max(0.) / 2.);
    col().w_full().grow(1.).min_h(0.).items_center().child(
        crate::ui::scroll_fade(
            col()
                .key(scroll_key(pane))
                .w_full()
                .max_w(shown.width)
                .grow(1.)
                .shrink()
                .min_h(0.)
                .scroll(ScrollSpec::default()),
            fade,
        )
        .child(content),
    )
}

fn tile(shown: Tile, p: &Palette) -> El {
    let ink = if shown
        .bar
        .as_ref()
        .is_some_and(|bar| bar.tone == Tone::UsedUp)
    {
        p.danger
    } else {
        p.ink
    };
    col()
        .min_w(0.)
        .h(TILE_HEIGHT)
        .gap(S4)
        .px(S12)
        .py(S10)
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(words(shown.name, 12., SEMIBOLD, p.ink).truncate())
        .children(
            shown
                .figure
                .map(|figure| words(figure, 18., SEMIBOLD, ink).nowrap()),
        )
        .child(words(shown.line, 11., REGULAR, p.ink_3).truncate())
        .children(shown.bar.map(|shown| bar(shown, p)))
}

fn card(shown: Card, pane: u64, p: &Palette, form: LimitForm, (picked, ring): Picked<'_>) -> El {
    col()
        .key(format!("quota-card-{pane}-{}", shown.provider))
        .w_full()
        .min_w(0.)
        .gap(rules::CARD_GAP)
        .px(CARD_X)
        .py(S12)
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            row()
                .center_y()
                .gap(S8)
                .child(words(shown.name, 13.5, SEMIBOLD, p.ink).nowrap())
                .child(words(shown.count, 11.5, REGULAR, p.ink_3).nowrap()),
        )
        .children(shown.shared.into_iter().map(|pool| {
            col()
                .gap(S4)
                .child(words(pool.line, 11.5, REGULAR, tone_ink(pool.tone, p)).nowrap())
                .child(
                    row()
                        .w_full()
                        .equal_columns(pool.segments.len())
                        .gap(3.)
                        .children(pool.segments.into_iter().map(|segment| bar(segment, p))),
                )
        }))
        .child(
            col()
                .w_full()
                .children(shown.accounts.into_iter().map(|shown| {
                    let selected = picked == Some(&shown.id);
                    account(shown, pane, p, form, selected, selected && ring)
                })),
        )
}

/// The name of a limit or a credit pool, in the column of names `width`
/// points wide.
fn line_name(name: impl Into<String>, width: f32, p: &Palette) -> El {
    words(name, 11.5, REGULAR, p.ink_2).w(width).truncate()
}

/// A name that has its line to itself, or shares it with a short figure. One
/// too long for the line goes on to the next, so it is always whole.
fn stacked_name(name: impl Into<String>, p: &Palette) -> El {
    text(name.into())
        .font(META)
        .color(p.ink_2)
        .min_w(0.)
        .wrap_anywhere()
}

/// A limit in the pane's form: its name, bar and words side by side, or its
/// name and share over the bar and its reset under it.
fn limit_row(limit: Limit, form: LimitForm, p: &Palette) -> El {
    let ink = tone_ink(limit.bar.tone, p);
    let LimitForm::Line { name } = form else {
        // A used-up limit's words are all red; the reset of any other is the
        // least of what the row says.
        let resets_ink = match limit.bar.tone {
            Tone::UsedUp => ink,
            Tone::Plenty | Tone::Tight => p.ink_3,
        };
        return col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .items_start()
                    .gap(S10)
                    .child(stacked_name(limit.name, p).grow(1.).shrink())
                    // A screen reader hears the share and the reset as the
                    // one line they are where they stand side by side.
                    .child(
                        text(limit.share)
                            .font(META)
                            .color(ink)
                            .nowrap()
                            .label(limit.line),
                    ),
            )
            .child(bar(limit.bar, p))
            .children(limit.resets.map(|line| {
                text(line)
                    .font(META)
                    .color(resets_ink)
                    .min_w(0.)
                    .wrap()
                    .a11y_hidden()
            }));
    };
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(rules::LIMIT_GAP)
        .child(line_name(limit.name, name, p))
        // In the middle of the first line, also where the words take two.
        .child(
            row()
                .h(11.5 * LINE_HEIGHT)
                .grow(1.)
                .min_w(0.)
                .center_y()
                .child(bar(limit.bar, p)),
        )
        .child(
            words(limit.line, 11.5, REGULAR, ink)
                .w(rules::LIMIT_WORDS)
                .wrap(),
        )
}

/// A pool the provider doesn't measure has words where a limit's bar goes,
/// and no bar: nothing says how much of it is used. With no bar to line up
/// with, a long name may take more than the limits' name column before it
/// gives way. Where the limits stack, its words stand under its name.
fn unmetered_row(pool: Unmetered, form: LimitForm, p: &Palette) -> El {
    let line = text(pool.line).font(META).color(p.ink_2);
    let LimitForm::Line { name } = form else {
        return stacked_words(pool.name, line, p);
    };
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .child(
            text(pool.name)
                .font(META)
                .color(p.ink_2)
                .min_w(name)
                .shrink()
                .truncate(),
        )
        .child(line.nowrap())
}

fn credit_row(credit: Credit, form: LimitForm, p: &Palette) -> El {
    let line = words(credit.line, 11.5, REGULAR, p.ink_2);
    let LimitForm::Line { name } = form else {
        return stacked_words(credit.name, line, p);
    };
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .child(line_name(credit.name, name, p))
        .child(line.grow(1.).min_w(0.).wrap())
}

/// A name over its words, each the whole width of the card.
fn stacked_words(name: impl Into<String>, line: El, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .child(stacked_name(name, p))
        .child(line.min_w(0.).wrap())
}

pub(crate) fn row_key(pane: u64, id: &AccountId) -> String {
    format!("quota-account-{pane}-{}", id.key())
}

fn account(
    shown: Account,
    pane: u64,
    p: &Palette,
    form: LimitForm,
    selected: bool,
    ring: bool,
) -> El {
    let spoken = [&Some(shown.name.clone()), &shown.plan, &shown.reset_mark]
        .into_iter()
        .filter_map(|words| words.as_deref())
        .collect::<Vec<_>>()
        .join(", ");
    let id = shown.id;
    let pools: Vec<El> = shown
        .limits
        .into_iter()
        .map(|limit| limit_row(limit, form, p))
        .chain(
            shown
                .unmetered
                .into_iter()
                .map(|pool| unmetered_row(pool, form, p)),
        )
        .chain(
            shown
                .credit
                .into_iter()
                .map(|credit| credit_row(credit, form, p)),
        )
        .collect();
    let control = col()
        .key(row_key(pane, &id))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .padding(S8)
        .radius(8.)
        .role("button")
        .label(spoken)
        .focusable(true)
        .tab_index(if selected { 0 } else { -1 })
        .focus_selected(selected)
        .no_focus_ring()
        .cursor(Cursor::Pointer)
        .hover(p.sheet_3)
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, &id, tx))
        .child(
            row()
                .center_y()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .child(
                    words(shown.name, 12.5, SEMIBOLD, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(shown.plan.map(|plan| {
                    words(plan, 11.5, REGULAR, p.ink_3)
                        .max_w(82.)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                }))
                .child(el().grow(1.))
                .children(shown.reset_mark.map(|mark| {
                    row()
                        .center_y()
                        .gap(S4)
                        .child(icon(&icons::REFRESH_CCW, 14., p.ink_3).a11y_hidden())
                        .child(words(mark, 11.5, REGULAR, p.ink_2).nowrap())
                }))
                .child(icon(&icons::CHEVRON_RIGHT, 16., p.ink_4).a11y_hidden()),
        )
        .children(
            shown
                .notes
                .into_iter()
                .map(|line| words(line, 11.5, REGULAR, p.page_warning).wrap()),
        )
        .children(match form {
            LimitForm::Line { .. } => pools,
            // Limits that take three lines each stand as far apart as the
            // card's shared limits do, so a bar's lines read as one limit.
            LimitForm::Stacked if pools.is_empty() => Vec::new(),
            LimitForm::Stacked => vec![
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(rules::CARD_GAP)
                    .children(pools),
            ],
        });
    let control = if ring {
        control.fill(p.sheet_3)
    } else {
        control
    };
    col()
        .w_full()
        .min_w(0.)
        .py(3.)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        // The row's own room, which its wash fills, hangs over on both sides,
        // so its words start and end where the card's other lines do.
        .child(col().mx(-S8).child(control))
}

/// The Usage page over insula's sample of two Antigravity accounts, without
/// connecting: one whose pools Google doesn't measure, beside one that
/// reports a weekly window.
pub(crate) fn unmetered_scene(s: &mut App) {
    use alfonso_core::wire::quota::{Event, reply};

    s.data.quotas.apply(Event::Read(
        reply(include_bytes!(
            "../../fixtures/insula-unmetered-v1-pretag/usage-get-unmetered.json"
        ))
        .expect("the pinned readings"),
    ));
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = chrono::DateTime::parse_from_rfc3339("2026-12-19T16:05:00Z")
        .expect("a clock shortly after the pinned readings")
        .timestamp_millis();
    s.show_view_keyed("Usage");
}

fn open(s: &mut App, pane: u64, id: &AccountId, tx: &mut Tx) {
    if s.windows
        .get(tx.window_key())
        .panes
        .quotas
        .selected
        .get(&pane)
        != Some(id)
    {
        let own = &mut s.windows.get_mut(tx.window_key()).panes.quotas;
        own.selected.insert(pane, id.clone());
    }
    usage_account::open(s, pane, id, tx);
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let own = &s.windows.get(tx.window_key()).panes.quotas;
    if ev.mods != Mods::default() || !own.rows_drawn.borrow().contains(&pane) {
        return false;
    }
    let rows = rules::account_rows(&s.data.quotas);
    let selected = own.selected.get(&pane).cloned();
    let selected = selected.as_ref();
    let by = match ev.key {
        Key::Up => -1,
        Key::Down => 1,
        Key::Enter => {
            if !tx.key_repeat()
                && let Some(id) = rules::picked(&rows, selected)
            {
                open(s, pane, id, tx);
            }
            return true;
        }
        _ => return false,
    };
    if let Some(next) = rules::step(&rows, selected, by) {
        if selected != Some(next) {
            let own = &mut s.windows.get_mut(tx.window_key()).panes.quotas;
            own.selected.insert(pane, next.clone());
        }
        let key = row_key(pane, next);
        tx.scroll_into_view_in(scroll_key(pane), &key);
        crate::ui::focus_when_shown(tx, key);
    }
    true
}
