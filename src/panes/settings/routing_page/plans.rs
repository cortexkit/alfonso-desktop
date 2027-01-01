//! The Sign-ins and quota tab: a card for each plan with what is used of its
//! sign-ins, how much of the week automatic work may use, and whether it may
//! use a plan that charges for every call. Under the plans, a card can set when a
//! key that charges for every call takes a job by itself, and one card sets
//! how every plan uses several sign-ins. It shows the order of sign-ins,
//! which is changed on the Advanced tab, as a plan's own way to use them is.
//!
//! What the cards say comes from core ([`rules::cards`], [`StrategyCard`],
//! [`FixedOrder`], [`PaidKeysCard`]). Here a control shows what was last asked of it, before
//! routing answers.

use alfonso_core::panes::settings::Page as SettingsPage;
use alfonso_core::panes::settings::routing_page::draft::{Control, Shut};
use alfonso_core::panes::settings::routing_page::plans::{
    self as rules, FixedOrder, Paid, PaidKeysCard, PlanCard, SignIn, StrategyCard,
};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{AskedChange, Change, Page, PaidKey, Strategy};
use rune::{El, LiveRegion, col, el, row, text};

use super::super::{Fit, fields, go, go_on, routing};
use super::{
    BASE, CARD_GAP, CARD_PAD_X, LINK_PAD_X, SMALL, STRONG, Tab, card, heading, link, link_face,
    link_look, part_key, sub, unpressable, wrapping,
};
use crate::palette::Palette;
use crate::source::routing_page::presses;
use crate::state::{App, InWindow};
use crate::ui::hand_if;
use crate::ui::scale::{S2, S4, S8, S10, S12, S16};

mod pictures;
mod slider;
#[cfg(test)]
tests_in! { settings: mod tests; }

/// The columns beside a usage bar: the sign-in's name before it, the words
/// about it after it, and the room between them.
/// The name's holds a mail address such as Apple's private ones on one line.
const NAME_WIDTH: f32 = 250.;
/// The words' holds where automatic work stops on one line.
const SAID_WIDTH: f32 = 236.;
const COLUMN_GAP: f32 = 18.;
/// A page's column narrower than this puts each bar under its words.
const STACK_BELOW: f32 = 690.;
/// A usage bar, and the dashes round one whose usage isn't known.
const BAR: f32 = 16.;
const BAR_RADIUS: f32 = 5.;
const DASH: f32 = 3.;
/// The line where the part kept for the person's own chats begins.
const KEPT_EDGE: f32 = 2.;
/// The least width the words before a switch keep beside it.
const WORDS_LEAST: f32 = 230.;
/// A tile that stands for one way to use several sign-ins: its least width,
/// its room inside, the room between two and its rounding.
const TILE_LEAST: f32 = 200.;
const TILE_PAD: f32 = 12.;
const TILE_GAP: f32 = 10.;
const TILE_RADIUS: f32 = 10.;
/// The outline of the chosen tile. The others have a hairline.
const CHOSEN_EDGE: f32 = 2.;
/// How strongly a control is drawn while its last press has no answer, and
/// while it takes no press at all.
const WAITS: f32 = 0.65;
const OFF: f32 = 0.45;

/// What one window keeps of this tab.
#[derive(Default)]
pub(super) struct View {
    /// The drag under way on one of the tab's sliders.
    drag: Option<slider::Dragged>,
}

impl View {
    /// The window leaves the tab. A drag under way ends as its slider goes,
    /// which takes it back ([`slider`]), so it is still needed here.
    pub(super) fn leave(&mut self) {}
}

pub(super) fn page(s: &InWindow, pane: u64, fit: Fit, names: &Names, page: &Page) -> El {
    let plans = rules::cards(page, names, s.fleet_model().now, s.zone());
    if plans.is_empty() {
        return super::no_plan(pane, words::NO_SIGN_INS, &s.palette);
    }
    let info = crate::ui::more_info::Info {
        id: format!("routing-{pane}-quota-about"),
        label: "About keeping part of the week",
        paragraphs: words::plans_details(names),
    };
    let line = row().min_w(0.).child(
        sub(words::PLANS_ABOUT, &s.palette)
            .shrink()
            .key(info.line_key()),
    );
    col()
        .w_full()
        .min_w(0.)
        .gap(CARD_GAP)
        .child(info.summary(s, line, 18.))
        .children(plans.iter().map(|plan| plan_card(s, pane, fit, plan)))
        .children(PaidKeysCard::of(page).map(|keys| paid_keys_card(s, pane, fit, &keys)))
        .children(StrategyCard::of(page, names).map(|shared| {
            let settings = super::key();
            let order = FixedOrder::of(page, names, |plan| {
                routing::saved_direction(s, &settings, plan)
            });
            strategy_card(s, pane, fit, &shared, order.as_ref())
        }))
}

/// The keys of a plan's card, of its switch and of its link to Spending,
/// after the pane's own part.
fn plan_part(plan: &str) -> String {
    format!("plan-{plan}")
}

fn paid_part(plan: &str) -> String {
    format!("paid-{plan}")
}

fn spending_part(plan: &str) -> String {
    format!("spending-{plan}")
}

/* ------------------------------------------------------------------ a plan */

fn plan_card(s: &InWindow, pane: u64, fit: Fit, plan: &PlanCard) -> El {
    let p = &s.palette;
    let stacked = fit.width < STACK_BELOW;
    let work = plan.automatic_work.as_ref();
    let asked = slider::asked(s, &plan.plan);
    let stops_at = work.map(|work| asked.unwrap_or(work.stops_at));
    let kept = stops_at.map(|at| 100. - at);
    let head = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .justify_between()
        .flex_wrap()
        .child(heading(&plan.name, p).shrink())
        .children(kept.map(|kept| wrapping(words::kept(kept), SMALL, p.ink_3)));
    let sign_ins = plan
        .sign_ins
        .iter()
        .map(|sign_in| sign_in_row(s, stacked, sign_in, kept.unwrap_or(0.)));
    card(p)
        .key(part_key(pane, &plan_part(&plan.plan)))
        .role("group")
        .label(&plan.name)
        .gap(S10)
        .child(head)
        .children(sign_ins)
        .children(work.zip(stops_at).map(|(work, at)| {
            let said = wrapping(words::automatic_work_stops(at), SMALL, p.ink_3)
                .opacity(if asked.is_some() { WAITS } else { 1. })
                .a11y_hidden();
            measured(
                wrapping(words::AUTOMATIC_WORK, SMALL, p.ink_3).a11y_hidden(),
                slider::draw(s, pane, &plan.plan, work, at),
                said,
                stacked,
            )
        }))
        .children(work.and_then(|work| {
            let control = Control::KeepFree(plan.plan.clone());
            under(s, work.locked, &control)
        }))
        .children(plan.paid.as_ref().map(|paid| paid_row(s, pane, plan, paid)))
}

/// A name, the bar or the slider it is about, and the words that go with it.
fn measured(name: El, bar: El, said: El, stacked: bool) -> El {
    if stacked {
        let line = row()
            .w_full()
            .min_w(0.)
            .gaps(S2, S12)
            .justify_between()
            .flex_wrap()
            .child(name.shrink())
            .child(said.shrink());
        return col().w_full().min_w(0.).gap(S4).child(line).child(bar);
    }
    row()
        .w_full()
        .min_w(0.)
        .gap(COLUMN_GAP)
        .center_y()
        .child(name.w(NAME_WIDTH))
        .child(row().w(0.).grow(1.).min_w(0.).child(bar))
        .child(said.w(SAID_WIDTH))
}

/// One sign-in: what is used of it, and hatched over that the part `kept`
/// for the person's own chats.
fn sign_in_row(s: &App, stacked: bool, sign_in: &SignIn, kept: f64) -> El {
    let p = &s.palette;
    let share = |percent: f64| (percent / 100.).clamp(0., 1.) as f32;
    let bar = row()
        .w_full()
        .h(BAR)
        .radius(BAR_RADIUS)
        .clip_rounded(BAR_RADIUS)
        .a11y_hidden();
    let bar = match sign_in.used {
        Some(used) => {
            bar.fill(p.sheet_3)
                .child(el().w_frac(share(used)).h_full().fill(if sign_in.full {
                    p.bar_bad
                } else {
                    p.bar_ok
                }))
        }
        // An empty bar would say that nothing is used.
        None => bar
            .border(1., p.rule_2)
            .border_dash(DASH, DASH)
            .border_layout(),
    };
    let blue = p.hues.blue.color();
    let bar = bar.children((kept > 0.).then(|| {
        el().pin(None, Some(0.), Some(0.), Some(0.))
            .w_frac(share(kept))
            .fill(p.raised)
            .border_sides([0., 0., 0., KEPT_EDGE], blue)
            .border_layout()
            .child(pictures::stripes(blue).w_full().h_full())
    }));
    // One line in any width: a name broken inside a word reads as two. A
    // longer one is cut in its middle, since the start and the end are what
    // tells two accounts apart.
    let name = text(sign_in.name.clone())
        .font(SMALL)
        .color(if sign_in.named { p.ink } else { p.ink_3 })
        .min_w(0.)
        .truncate_middle()
        .role("label")
        .label(sign_in.name.clone());
    let name = if sign_in.named {
        name.help(sign_in.name.clone())
    } else {
        name
    };
    measured(
        name,
        bar,
        wrapping(
            &sign_in.words,
            SMALL,
            if sign_in.trouble {
                p.page_warning
            } else {
                p.ink_3
            },
        ),
        stacked,
    )
}

/// The switch of a plan that charges for every call, what that means and
/// where the limits for it are.
fn paid_row(s: &InWindow, pane: u64, plan: &PlanCard, paid: &Paid) -> El {
    let p = &s.palette;
    let control = Control::PaidAutomatic(plan.plan.clone());
    let asked = match asked(s, &control) {
        Some(Change::PaidAutomatic { on, .. }) => Some(*on),
        _ => None,
    };
    let on = asked.unwrap_or(paid.on);
    let change = AskedChange::Own(paid.turn(!on));
    let part = paid_part(&plan.plan);
    let face = row()
        .role("switch")
        .checked(on)
        .label(words::USE_AUTOMATICALLY)
        .description(&plan.name)
        .busy(asked.is_some())
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .radius(BAR_RADIUS)
        .child(fields::switch(on, p).a11y_hidden())
        .child(
            wrapping(words::USE_AUTOMATICALLY, BASE, p.ink)
                .shrink()
                .a11y_hidden(),
        );
    let locked = paid.locked.is_some();
    let face = if !locked && takes(s, &change) {
        let face = live(face).opacity(if asked.is_some() { WAITS } else { 1. });
        super::asks::asks(pane, &part, face, change)
    } else {
        off(face, locked).key(part_key(pane, &part))
    };
    let spending = link(
        pane,
        &spending_part(&plan.plan),
        words::SPENDING_LIMITS,
        p,
        move |s, tx| go(s, pane, SettingsPage::Spending, tx),
    )
    .description(&plan.name);
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .center_y()
                .flex_wrap()
                .child(
                    col()
                        .w(0.)
                        .grow(1.)
                        .shrink()
                        .min_w(WORDS_LEAST)
                        .child(sub(words::COSTS_MONEY, p))
                        .child(row().min_w(0.).ml(-LINK_PAD_X).child(spending)),
                )
                .child(face),
        )
        .children(under(s, paid.locked, &control))
}

/* --------------------------------------------------------- several sign-ins */

/// The key of the tile for `way`, after the pane's own part.
fn way_part(way: &Strategy) -> &'static str {
    match way {
        Strategy::Sticky => "way-sticky",
        Strategy::Hybrid => "way-hybrid",
        Strategy::RoundRobin => "way-round-robin",
        Strategy::Ordered => "way-ordered",
        // Core offers only ways it has words for.
        Strategy::Unknown(_) => "way-other",
    }
}

/// The key of the card for all plans.
pub(super) const WAYS: &str = "ways";

/// The link in the tile of a fixed order.
const CHANGE_ORDER: &str = "change-order";

/// The one card that sets how every plan without a way of its own uses
/// several sign-ins. `order` is what the tile of a fixed order shows.
fn strategy_card(
    s: &InWindow,
    pane: u64,
    fit: Fit,
    shared: &StrategyCard,
    order: Option<&FixedOrder>,
) -> El {
    let p = &s.palette;
    let control = Control::Strategy(None);
    let asked = match asked(s, &control) {
        Some(Change::Strategy { strategy, .. }) => Some(strategy),
        _ => None,
    };
    // Where the plans have no way in common there is nothing to choose.
    let locked = shared
        .locked
        .or(shared.ways.is_empty().then_some(words::CANT_CHANGE));
    // The card's room inside its border.
    let room = fit.width - 2. * (CARD_PAD_X + 1.);
    card(p)
        .key(part_key(pane, WAYS))
        .gap(S12)
        .child(heading(words::SEVERAL_SIGN_INS, p))
        .child(
            col()
                .role("group")
                .label(words::SEVERAL_SIGN_INS)
                .focus_group()
                .w_full()
                .min_w(0.)
                .gap(TILE_GAP)
                .children(tile_rows(shared.ways.len(), room, |at| {
                    let way = &shared.ways[at];
                    let chosen = asked.map_or(way.chosen, |asked| *asked == way.strategy);
                    let order = order.filter(|_| way.strategy == Strategy::Ordered);
                    let mut faces = tile(
                        s,
                        pane,
                        Tile {
                            part: way_part(&way.strategy),
                            title: way.title,
                            about: way.about,
                            picture: Some(pictures::way(&way.strategy, p)),
                            order,
                            change: &way.change,
                        },
                        chosen,
                        locked.is_none(),
                        asked.is_some(),
                    );
                    faces.extend(order.and_then(|order| order_link(pane, order, p)));
                    faces
                })),
        )
        .children(under(s, locked, &control))
        .children(shared.own.iter().map(|own| sub(own, p)))
}

/* ----------------------------------------------------------- paid keys */

/// The key of a tile for when a paid key is used, after the pane's own part.
fn paid_key_part(value: &PaidKey) -> &'static str {
    match value {
        PaidKey::AfterPlans => "paid-key-after-plans",
        PaidKey::ByPrice => "paid-key-by-price",
        // Core offers only values it has words for.
        PaidKey::Unknown(_) => "paid-key-other",
    }
}

/// The key of the card for when a paid key is used.
pub(super) const PAID_KEYS: &str = "paid-keys";

/// The card that sets when a key with a price per use takes a job by itself.
fn paid_keys_card(s: &InWindow, pane: u64, fit: Fit, keys: &PaidKeysCard) -> El {
    let p = &s.palette;
    let control = Control::PaidKeys;
    let asked = match asked(s, &control) {
        Some(Change::PaidKeys { value }) => Some(value),
        _ => None,
    };
    let locked = keys.locked;
    let room = fit.width - 2. * (CARD_PAD_X + 1.);
    card(p)
        .key(part_key(pane, PAID_KEYS))
        .gap(S12)
        .child(heading(words::PAID_KEYS, p))
        .child(
            col()
                .role("group")
                .label(words::PAID_KEYS)
                .focus_group()
                .w_full()
                .min_w(0.)
                .gap(TILE_GAP)
                .children(tile_rows(keys.tiles.len(), room, |at| {
                    let key = &keys.tiles[at];
                    let chosen = asked.map_or(key.chosen, |asked| *asked == key.value);
                    tile(
                        s,
                        pane,
                        Tile {
                            part: paid_key_part(&key.value),
                            title: key.title,
                            about: key.about,
                            picture: None,
                            order: None,
                            change: &key.change,
                        },
                        chosen,
                        locked.is_none(),
                        asked.is_some(),
                    )
                })),
        )
        .children(under(s, locked, &control))
        .child(wrapping(words::PAID_KEYS_ABOUT, SMALL, p.ink_3))
}

/* ---------------------------------------------------------------- tiles */

/// How many tiles stand side by side in `room`: as few as give no more rows
/// than the room needs, so that four stand two by two and never three and
/// one.
fn columns(tiles: usize, room: f32) -> usize {
    let fit = ((room + TILE_GAP) / (TILE_LEAST + TILE_GAP)).max(1.) as usize;
    let rows = tiles.div_ceil(fit).max(1);
    tiles.div_ceil(rows).max(1)
}

/// `count` tiles in rows as long as `room` fits them side by side. `tile`
/// gives each with what lies over it.
fn tile_rows(count: usize, room: f32, tile: impl Fn(usize) -> Vec<El>) -> Vec<El> {
    // The tiles stand in cells without an edge or a padding of their own,
    // which would count before the room is shared out evenly.
    let cell = || col().w(0.).grow(1.).min_w(0.);
    let columns = columns(count, room);
    let at: Vec<usize> = (0..count).collect();
    at.chunks(columns)
        .map(|row_of| {
            let spare = columns - row_of.len();
            row()
                .w_full()
                .min_w(0.)
                .gap(TILE_GAP)
                .items_stretch()
                .children(row_of.iter().map(|&at| cell().children(tile(at))))
                .children((0..spare).map(|_| cell()))
        })
        .collect()
}

/// What one tile of a choice card shows and asks for.
struct Tile<'a> {
    part: &'static str,
    title: &'static str,
    about: &'static str,
    picture: Option<El>,
    /// The order the way goes by, for the one that has one.
    order: Option<&'a FixedOrder>,
    change: &'a Change,
}

/// One tile of a choice card, with its picture above the words where it has
/// one. A press on the chosen one changes nothing, so it asks for nothing.
fn tile_details(part: &str, about: &str) -> Option<(&'static str, &'static str)> {
    match part {
        "way-sticky" => Some((
            "About Keep conversations on their account",
            "New chats start where unused quota would expire first.",
        )),
        "way-round-robin" => Some((
            "About Spread every run",
            "Every run goes to the least busy sign-in.",
        )),
        "way-ordered" if about == words::FIXED_ORDER_KEEPS_ACCOUNT => Some((
            "About Fixed order",
            "A chat that’s already running keeps its sign-in while it’s available.",
        )),
        "paid-key-by-price" => Some((
            "About Whenever it’s cheaper",
            "A key you pay by use takes a job when it costs less than your plans.",
        )),
        _ => None,
    }
}

fn tile(
    s: &InWindow,
    pane: u64,
    tile: Tile<'_>,
    chosen: bool,
    unlocked: bool,
    waits: bool,
) -> Vec<El> {
    let p = &s.palette;
    let details = tile_details(tile.part, tile.about);
    let info = details.map(|(label, paragraph)| crate::ui::more_info::Info {
        id: format!("routing-{pane}-{}-about", tile.part),
        label,
        paragraphs: vec![paragraph.into()],
    });
    let picture = tile.picture.is_some();
    let (edge, ink) = if chosen {
        (CHOSEN_EDGE, p.ink)
    } else {
        (1., p.rule)
    };
    let shown = tile.order.filter(|order| order.known);
    let described = shown.map_or(tile.about.to_owned(), |order| order.spoken(tile.about));
    let face = col()
        .role("button")
        .label(tile.title)
        .description(described)
        .checked(chosen)
        .busy(chosen && waits)
        .focus_selected(chosen)
        .w_full()
        .grow(1.)
        .min_w(0.)
        // The words stay in place when the outline grows.
        .padding(TILE_PAD + 1. - edge)
        .radius(TILE_RADIUS)
        .fill(p.raised)
        .border(edge, ink)
        .border_layout();
    let title = wrapping(tile.title, STRONG, p.ink).a11y_hidden();
    let title = if let Some(info) = &info {
        title.key(info.title_key()).mr(24.)
    } else {
        title
    };
    let face = match tile.picture {
        Some(picture) => face.child(picture).child(title.mt(S8)),
        None => face.child(title),
    }
    .child({
        let line = wrapping(tile.about, SMALL, p.ink_3).a11y_hidden();
        if let Some(info) = &info {
            line.key(info.line_key())
        } else {
            line
        }
    })
    .children(tile.order.map(|order| order_lines(order, p)));
    let change = AskedChange::Own(tile.change.clone());
    let face = if !unlocked || !takes(s, &change) {
        off(face, !unlocked).key(part_key(pane, tile.part))
    } else {
        let face = live(face).opacity(if chosen && waits { WAITS } else { 1. });
        if chosen {
            face.key(part_key(pane, tile.part))
        } else {
            super::asks::asks(pane, tile.part, face.hover_fill(p.sheet_2), change)
        }
    };
    let sign = info.map(|info| {
        let top = TILE_PAD + 1. + if picture { 46. + S8 } else { 0. };
        row()
            .pin(None, Some(top), Some(TILE_PAD + 1.), None)
            .focus_group()
            .child(info.sign(s))
    });
    std::iter::once(face).chain(sign).collect()
}

/// The order under a tile's words, with room below it for the link that
/// [`order_link`] lays there. All of it is invisible but takes its room while
/// the order can't be shown, so that nothing moves when it can.
fn order_lines(order: &FixedOrder, p: &Palette) -> El {
    let lines = order
        .lines
        .iter()
        .map(|line| wrapping(line.as_str(), SMALL, p.ink_2));
    let link = order.change_at.as_ref();
    col()
        .w_full()
        .min_w(0.)
        .mt(S8)
        .a11y_hidden()
        .opacity(if order.known { 1. } else { 0. })
        .children(lines)
        .children(link.map(|_| link_look(words::CHANGE_ORDER, SMALL, p).opacity(0.)))
}

/// The link to the setting that holds a fixed order, over the room its tile
/// keeps for it. It stands beside the tile, not in it, so that a press on it
/// never chooses the tile. The arrow keys go from tile to tile, so it is a
/// group of its own, which Tab comes to. None while the order can't be shown.
fn order_link(pane: u64, order: &FixedOrder, p: &Palette) -> Option<El> {
    let path = order.change_at.clone().filter(|_| order.known)?;
    let link = fields::activate(
        link_face(words::CHANGE_ORDER, SMALL, p),
        part_key(pane, CHANGE_ORDER),
        move |s, tx| {
            let page = SettingsPage::Values(super::module().to_owned(), path.clone());
            go_on(s, pane, page, Tab::Advanced, tx);
        },
    );
    let edge = TILE_PAD + 1.;
    Some(
        row()
            .pin(Some(edge - LINK_PAD_X), None, Some(edge), Some(edge))
            .focus_group()
            .child(link),
    )
}

/* --------------------------------------------------------------- a control */

/// What was last asked of `control` and has no answer yet, which it shows.
fn asked<'a>(s: &'a App, control: &Control) -> Option<&'a Change> {
    match s.data.routing_page.draft().pending(control)? {
        AskedChange::Own(change) => Some(change),
        AskedChange::Suggested(_) => None,
    }
}

/// Whether a press for `change` counts now. While an earlier press on the
/// same control waits for its answer it doesn't, but the control stays as
/// it is, so that it keeps the keyboard.
fn takes(s: &App, change: &AskedChange) -> bool {
    let draft = s.data.routing_page.draft();
    !presses::advanced_in_use(&s.data) && matches!(draft.takes(change), Ok(()) | Err(Shut::Waiting))
}

fn live(face: El) -> El {
    face.focusable(true).focus_on_press().cursor(hand_if(true))
}

/// A control that takes no press.
fn off(face: El, locked: bool) -> El {
    unpressable(face, locked).opacity(OFF)
}

/// The line under a control: why it is locked, or that routing refused what
/// was last asked of it.
fn under(s: &App, locked: Option<&'static str>, control: &Control) -> Option<El> {
    let p = &s.palette;
    if let Some(why) = locked {
        return Some(wrapping(why, SMALL, p.ink_3));
    }
    let refused = s.data.routing_page.draft().refusal(control)?;
    let why = words::invalid(refused.reason.as_ref());
    Some(
        wrapping(why, SMALL, p.page_warning)
            .role("status")
            .label(why)
            .live_region(LiveRegion::Polite),
    )
}
