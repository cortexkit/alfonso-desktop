//! Settings' Updates page: what is known about updates to this computer's
//! own software and to the catalog's packages, in two sections that each
//! stand on their own facts, and the button at the end of the page's title
//! that checks again. Under This computer's updates, the software the check
//! left as it is has a list of its own, with nothing to press. The page is
//! listed only while the app has somewhere to read updates from
//! ([`Source`]). Only the current software report can open release notes,
//! and Restart Alfonso… only opens the question that comes first
//! (`dialog/restart.rs`).

mod automatic;

#[cfg(test)]
pub(crate) use automatic::press_as_drawn;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use alfonso_core::panes::settings::updates::{
    self as rules, Action, PackageUpdate, Row, Section, Shown, Updates,
};
use alfonso_core::spoken;
use rune::{Cursor, El, Tx, col, row};

use super::Edge;
use super::toolbar::styled;
use crate::panes::catalog::review;
use crate::source::catalog_reads::{discovered_updates, drawn_updates};
use crate::state::{App, InWindow};
use crate::ui::scale::{
    RADIUS_CONTROL, S2, S4, S8, S10, S12, S16, S24, SETTINGS_ROW_TITLE, TITLE, UPDATES_CATALOG_ROW,
    UPDATES_DETAIL, UPDATES_REFRESH, UPDATES_REFRESH_ICON, UPDATES_ROW, UPDATES_ROW_ALONE,
    UPDATES_ROW_END, UPDATES_ROW_START, UPDATES_SECTION,
};
use crate::ui::{
    action::{self, Size, Weight},
    icon,
};

/// What carries out one press on the Updates page, in the window `Tx`
/// names.
pub(crate) type Act = Rc<dyn Fn(&mut App, Action, &mut Tx)>;

/// Where the Updates page and the title bar's Updates entry read updates
/// from, and what carries out a press on either. While the app holds one,
/// Settings lists Updates after Setup.
#[derive(Clone)]
pub(crate) struct Source {
    /// What is known now, replaced whole when anything new is known.
    pub(crate) facts: Updates,
    /// Only demonstration pages have a recorder in place of real actions.
    pub(crate) record: Option<Act>,
    /// Whether the page offers to update this computer
    /// ([`rules::UPDATE_FROM_APP`]).
    pub(crate) installs: bool,
}

impl Source {
    /// Install one shared report before the first live poll. A scripted or
    /// picture run must never start background update checks.
    pub(crate) fn desktop(run: crate::instance::Run) -> Option<Self> {
        if run.draws_pictures() {
            return None;
        }
        run.desktop(|| Self {
            facts: Updates {
                checked_at: None,
                computer: Section::Checking,
                catalog: Section::Checking,
            },
            record: None,
            installs: rules::UPDATE_FROM_APP,
        })
    }

    /// What section `part` shows. While an update of this computer runs,
    /// its row stands in place of what a check found. One that ended badly
    /// while nobody looked has a row above that.
    fn shown(&self, s: &App, part: Part) -> Shown {
        if part != Part::Catalog
            && let Some(line) = &s.data.update_outside.line
        {
            return match part {
                Part::Computer => rules::running(line),
                _ => Shown {
                    rows: Vec::new(),
                    ..part.shown(&self.facts)
                },
            };
        }
        let mut shown = if part == Part::Computer && self.record.is_none() {
            self.facts.computer_report(self.installs)
        } else {
            part.shown(&self.facts)
        };
        if part == Part::Computer
            && let Some(ended) = &s.data.update_outside.ended
        {
            shown.rows.insert(0, ended.clone());
        }
        shown
    }
}

/// Whether the app has somewhere to read updates from, so Settings lists
/// the Updates page.
pub(crate) fn listed(s: &App) -> bool {
    s.data.updates.is_some()
}

/// Hands `action` to the source of updates, if there still is one. Read
/// without marking anything drawn, since a press draws nothing itself.
fn act(s: &mut App, action: Action, tx: &mut Tx) {
    let Some(source) = crate::shown::Shown::peek(&s.data.updates).as_ref() else {
        return;
    };
    if let Some(record) = source.record.clone() {
        record(s, action, tx);
        return;
    }
    match action {
        Action::Check => crate::source::software_updates::check_again(s),
        Action::ReleaseNotes { .. } => {
            if let alfonso_core::wire::updates::Report::Snapshot(status) =
                &crate::shown::Shown::peek(&s.data.software).0
            {
                let status = status.clone();
                open_notes(s, &action, &status, tx);
            }
        }
        Action::RestartAlfonso => crate::dialog::restart::open(s, tx),
        // The dialog shows the plan first, or the run while one is on. These
        // presses start neither.
        Action::UpdateThisComputer => crate::dialog::update::open_plan(s, tx),
        Action::ShowUpdate => crate::dialog::update::open(s, tx),
        // A live row opens its package review in card_row, and Update all…
        // its own in all_button: both tie the press to the offer read that
        // drew them.
        Action::ReviewUpdate { .. } | Action::UpdateAll(_) => {}
    }
}

/// A report may have changed before its row was redrawn. Only the exact
/// link to the same update is still the one the person pressed.
pub(super) fn open_notes(
    s: &mut App,
    action: &Action,
    status: &subc_client_rs::UpdatesStatus,
    tx: &mut Tx,
) {
    use alfonso_core::wire::updates::Reading;
    if let Action::ReleaseNotes {
        id,
        from,
        to,
        notes,
    } = action
        && let Reading::Checked(report) = Reading::from(status)
        && report.updates.iter().any(|row| {
            &row.id == id
                && &row.from == from
                && &row.to == to
                && row.notes_url.as_deref() == Some(notes.url())
        })
    {
        crate::panes::document::web(s, notes.url().to_owned(), tx);
    }
}

/// The key of the button that checks for updates again.
pub(super) fn refresh_key(pane: u64) -> String {
    format!("settings-updates-check-{pane}")
}

/// One of the page's two sections, or the list under This computer's
/// updates of the software the check left as it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Computer,
    Skipped,
    Catalog,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Computer => "computer",
            Self::Skipped => "skipped",
            Self::Catalog => "catalog",
        }
    }

    /// What the section shows from `facts`. The list of skipped software
    /// has no rows while there is none.
    pub(super) fn shown(self, facts: &Updates) -> Shown {
        match self {
            Self::Computer => facts.computer(),
            Self::Skipped => facts.skipped().unwrap_or(Shown {
                heading: alfonso_core::panes::settings::updates::SKIPPED,
                all: None,
                caption: None,
                rows: Vec::new(),
                foot: None,
            }),
            Self::Catalog => facts.catalog(),
        }
    }

    /// The least height of each of `count` rows on the section's card,
    /// its edges and the lines between rows included.
    pub(super) fn least(self, count: usize) -> f32 {
        match self {
            Self::Computer if count == 1 => UPDATES_ROW_ALONE,
            Self::Computer => UPDATES_ROW,
            Self::Skipped => UPDATES_ROW_ALONE,
            Self::Catalog => UPDATES_CATALOG_ROW,
        }
    }

    /// Keep adjacent rows aligned when some have a button and others only
    /// explain why a program needs a restart or cannot update.
    pub(super) fn row_least(self, facts: &Updates) -> f32 {
        match self {
            Self::Computer if report_layout(facts) => UPDATES_ROW_ALONE,
            Self::Computer => self.least(self.shown(facts).rows.len()),
            Self::Catalog => UPDATES_CATALOG_ROW,
            Self::Skipped => UPDATES_ROW_ALONE,
        }
    }

    /// Top inset, including the card's edge, for each row's text.
    fn text_top(self, facts: &Updates) -> f32 {
        match self {
            Self::Computer | Self::Skipped if report_layout(facts) => S12 + S2,
            Self::Computer | Self::Skipped => S12 + 1.,
            Self::Catalog => S16 + 1.,
        }
    }
}

/// A mixed report puts several outcomes side by side. Keep a plain list
/// of updates or a restart on its own in the compact layout.
fn report_layout(facts: &Updates) -> bool {
    matches!(
        &facts.computer,
        Section::Known(found)
            if ((found.restart.is_some() || found.failed.is_some())
                && !found.pending.is_empty())
                || !found.skipped.is_empty()
    )
}

/// A number that stands for everything `value` holds, so a key made from
/// it changes whenever what a control acts on changes.
fn identity(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The key of the button at the end of `line` on section `part`'s card.
/// It is made from everything the row shows, so a row that comes to name
/// another package, version or action has another button: a pointer held
/// on the old one never presses its replacement.
pub(super) fn row_key(pane: u64, part: Part, line: &Row) -> String {
    // The running update's row says something new every few seconds, and its
    // button always shows the same run, also once it has ended, so the
    // keyboard stays on it.
    if shows_run(line) {
        return format!("settings-updates-running-{pane}");
    }
    format!(
        "settings-updates-{}-{:016x}-{pane}",
        part.name(),
        identity(line)
    )
}

/// Whether `line` is the row of an update that runs now, or that ended while
/// nobody looked.
fn shows_run(line: &Row) -> bool {
    matches!(line.action, Some((_, Action::ShowUpdate)))
}

/// The key of the button under This computer's updates, made from every
/// row it was drawn beside, the update waiting for a restart and the
/// updates it would install (`rows`) and the software it would leave as it
/// is (`skipped`), as [`row_key`] is. A change to either list gives it
/// another key.
pub(super) fn foot_key(pane: u64, rows: &[Row], skipped: &[Row]) -> String {
    format!(
        "settings-updates-foot-{:016x}-{pane}",
        identity(&(rows, skipped))
    )
}

/// The key of the button that reviews every listed package together. It
/// stays the same while the list changes, so the keyboard finds it again; the
/// press itself checks that the list is the one drawn.
pub(crate) fn all_key(pane: u64) -> String {
    format!("settings-updates-all-{pane}")
}

/// The key of row `i` on section `part`'s card, and of the line under it.
pub(super) fn piece_key(pane: u64, part: Part, i: usize) -> String {
    format!("settings-updates-{}-row-{i}-{pane}", part.name())
}
pub(super) fn divider_key(pane: u64, part: Part, i: usize) -> String {
    format!("settings-updates-{}-line-{i}-{pane}", part.name())
}

/// What a button was drawn for: one row of a section, or, under This
/// computer, the rows on its card and the list of skipped software under
/// it, which together say what Update this computer… would do.
#[derive(Clone)]
enum Drawn {
    Row(Part, Row),
    /// Update all…, by the action it was drawn with, which names every
    /// package.
    All(Action),
    Foot {
        rows: Vec<Row>,
        skipped: Vec<Row>,
    },
}

/// Whether the facts as they are now still offer what a button was drawn
/// for. A press that arrives after they changed, from a handler kept from
/// before or a key held across the change, hands nothing on.
fn still_offered(s: &App, drawn: &Drawn) -> bool {
    let Some(source) = crate::shown::Shown::peek(&s.data.updates).as_ref() else {
        return false;
    };
    match drawn {
        Drawn::Row(part, line) => {
            let rows = source.shown(s, *part).rows;
            rows.contains(line) || (shows_run(line) && rows.iter().any(shows_run))
        }
        Drawn::All(action) => source
            .shown(s, Part::Catalog)
            .all
            .is_some_and(|(_, now)| now == *action),
        Drawn::Foot { rows, skipped } => {
            let shown = source.shown(s, Part::Computer);
            shown.foot.is_some()
                && shown.rows == *rows
                && Part::Skipped.shown(&source.facts).rows == *skipped
        }
    }
}

/// The square button at the end of the page's title: a press, or Return
/// or Space while it holds the keyboard, checks for updates again. Its
/// icon says what it does to the eye; its tooltip and spoken label say it
/// in words.
pub(super) fn refresh(s: &App, pane: u64) -> El {
    let p = &s.palette;
    let words = alfonso_core::panes::settings::updates::CHECK_AGAIN;
    crate::ui::pressable(
        row()
            .key(refresh_key(pane))
            .role("button")
            .label(words)
            .help(words)
            .focusable(true)
            .cursor(Cursor::Pointer)
            .size(UPDATES_REFRESH, UPDATES_REFRESH)
            .center()
            .radius(RADIUS_CONTROL)
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .hover_fill(p.sheet_2)
            .child(icon(&crate::icons::REFRESH_CCW, UPDATES_REFRESH_ICON, p.ink_2).a11y_hidden()),
        |s: &mut App, tx: &mut Tx| act(s, Action::Check, tx),
    )
}

/// The line under the page's title: when updates were last checked. None
/// while that isn't known.
pub(super) fn checked(s: &App) -> Option<El> {
    let facts = &s.data.updates.as_ref()?.facts;
    let words = facts.checked_line(s.fleet_model().now, s.zone())?;
    Some(
        styled(words, UPDATES_DETAIL, s.palette.ink_3)
            .min_w(0.)
            .wrap(),
    )
}

/// The page under its title: This computer, the software its check left
/// as it is while there is any, then Catalog.
pub(super) fn page(s: &InWindow, pane: u64, width: f32) -> El {
    let Some(source) = s.data.updates.as_ref() else {
        return col();
    };
    let facts = &source.facts;
    let computer = source.shown(s, Part::Computer);
    let footed = computer.foot.is_some();
    let listed = !source.shown(s, Part::Skipped).rows.is_empty();
    // Keep the heading clear of the last control or card above it. A check
    // can find skipped software without finding anything to install.
    let skipped_room = if computer.rows.is_empty() {
        // This computer's heading, with no card under it.
        S12 + S2
    } else if footed {
        // Update this computer…, in the report layout.
        S16
    } else {
        // This computer's card.
        S16 + S2
    };
    let catalog_room = if listed {
        // The card of skipped software.
        S24 + S2
    } else if footed && report_layout(facts) {
        // Update this computer… under a card that also holds an update
        // waiting for a restart.
        S24 + S12 + 1.
    } else if footed {
        // Update this computer… under a card of updates alone.
        S24 + S10
    } else {
        // This computer's card.
        S24 + S12
    };
    col()
        .w_full()
        .min_w(0.)
        // The first heading keeps clear of the line under the page's
        // title.
        .child(section(s, pane, width, Part::Computer, source).pt(S8))
        .children(listed.then(|| section(s, pane, width, Part::Skipped, source).pt(skipped_room)))
        .child(section(s, pane, width, Part::Catalog, source).pt(catalog_room))
}

/// A report leaves two extra points around the updates card, one on
/// either side. The button below the card stays centred in the same gap.
const FOOT_ROOM: f32 = S16;
const FOOT_ROOM_REPORT: f32 = S16 + 1.;

/// One section: its heading, the line under it while it has one, its card
/// of rows while it has any, and the button under the card while it has
/// one. The list of skipped software takes a row title's heading, smaller
/// than a section's, as it stands under This computer.
fn section(s: &InWindow, pane: u64, width: f32, part: Part, source: &Source) -> El {
    let p = &s.palette;
    let facts = &source.facts;
    let shown = source.shown(s, part);
    let count = shown.rows.len();
    let foot = shown.foot.clone().map(|(words, action)| {
        let skipped = Part::Skipped.shown(facts).rows;
        let key = foot_key(pane, &shown.rows, &skipped);
        let drawn = Drawn::Foot {
            rows: shown.rows.clone(),
            skipped,
        };
        row()
            .w_full()
            .min_w(0.)
            .justify_end()
            .pt(if report_layout(facts) {
                FOOT_ROOM_REPORT
            } else {
                FOOT_ROOM
            })
            .child(button(s, words, action, key, drawn))
    });
    let mut reasons = (part == Part::Catalog).then(|| automatic::reasons(s));
    let rows: Vec<_> = shown
        .rows
        .into_iter()
        .enumerate()
        .map(|(i, line)| {
            let edge = Edge::at(i, count);
            let reason = match &line.action {
                Some((_, Action::ReviewUpdate { package, from, to })) => reasons
                    .as_mut()
                    .and_then(|map| map.remove(package.as_str()))
                    .filter(|(offer, _)| offer.from == *from && offer.to == *to)
                    .map(|(_, words)| words),
                _ => None,
            };
            let content = card_row(s, width, part, edge, facts, (line, reason), pane);
            super::frame_with_divider(content, edge, p, || {
                row().w_full().px(UPDATES_ROW_START).child(
                    rune::el()
                        .key(divider_key(pane, part, i))
                        .w_full()
                        .h(1.)
                        .fill(p.rule),
                )
            })
            .key(piece_key(pane, part, i))
        })
        .collect();
    let switch = (part == Part::Catalog && (s.live.is_some() || drawn_updates(s).is_some()))
        .then(|| automatic::card(s, pane));
    let caption = shown.caption.filter(|_| switch.is_none());
    let captioned = caption.is_some();
    let heading = if part == Part::Skipped {
        TITLE
    } else {
        UPDATES_SECTION
    };
    let card = (!rows.is_empty()).then(|| {
        col()
            .w_full()
            .min_w(0.)
            .pt(if switch.is_some() {
                S16
            } else if captioned {
                S12
            } else if part == Part::Computer && report_layout(facts) && foot.is_some() {
                S8 + 1.
            } else {
                S8
            })
            .children(rows)
    });
    let title = styled(shown.heading, heading, p.ink)
        .role("heading")
        .label(shown.heading)
        .min_w(0.)
        .wrap_anywhere();
    let title = match shown.all {
        Some((words, action)) => row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S16)
            .child(title.grow(1.).shrink())
            .child(all_button(s, pane, words, action)),
        None => title,
    };
    col()
        .w_full()
        .min_w(0.)
        .child(title)
        .children(switch)
        .children(caption.map(|caption| {
            styled(caption, UPDATES_DETAIL, p.ink_3)
                .pt(S4)
                .min_w(0.)
                .wrap()
        }))
        .children(card)
        .children(foot)
}

/// One row on a section's card: its title over its line, and its button
/// at the end, held at least as tall as the page gives the section's rows
/// ([`Part::row_least`]), the card's edges and the lines between rows
/// included. The words keep to the row's top and the button to its
/// middle; words that wrap make the row taller. A narrow page puts the
/// button under the words.
fn card_row(
    s: &App,
    width: f32,
    part: Part,
    edge: Edge,
    facts: &Updates,
    (line, reason): (Row, Option<String>),
    pane: u64,
) -> El {
    let p = &s.palette;
    // The row's own room: its least height less the card's top edge on the
    // first row, and the card's bottom edge or the line between rows,
    // which are each one point, under every row.
    let top_edge = if edge.first { 1. } else { 0. };
    let least = if shows_run(&line) {
        UPDATES_ROW_ALONE
    } else {
        part.row_least(facts)
    } - top_edge
        - 1.;
    let key = row_key(pane, part, &line);
    let drawn = Drawn::Row(part, line.clone());
    // The rows of a part have the same button, so each says what it is for.
    let about = line.title.clone().unwrap_or_else(|| line.detail.clone());
    let mut detail = line.detail;
    if let Some(reason) = reason {
        detail.push_str("  ·  ");
        detail.push_str(&reason);
    }
    let words = col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .children(line.title.map(|title| {
            styled(title, SETTINGS_ROW_TITLE, p.ink)
                .min_w(0.)
                .wrap_anywhere()
        }))
        .children((!detail.is_empty()).then(|| {
            styled(detail, UPDATES_DETAIL, p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
        }));
    let control = line.action.map(|(label, action)| {
        if let Action::ReviewUpdate { package, from, to } = &action
            && (s.live.is_some() || drawn_updates(s).is_some())
        {
            // A live review must name one whole offer from the read that
            // drew this row. The same words can survive a reconnection. The
            // button stands as it did while the offers are read again, and
            // a press then opens nothing.
            let Some(stamp) = drawn_updates(s).map(|offers| offers.stamp().clone()) else {
                return action::button(p, label, Weight::Plain, Size::Compact, false)
                    .key(key)
                    .label(spoken::about_text(label, &about));
            };
            let container = review::offer_row(&stamp, package);
            let (package, from, to) = (package.clone(), from.clone(), to.clone());
            let control = action::button(p, label, Weight::Plain, Size::Compact, true)
                .key(key.clone())
                .label(spoken::about_text(label, &about));
            return container.child(crate::ui::pressable(
                control,
                move |s: &mut App, tx: &mut Tx| {
                    if still_offered(s, &drawn)
                        && let Some(offers) = discovered_updates(s)
                        && offers.stamp() == &stamp
                        && let Some(choice) = offers
                            .rows()
                            .iter()
                            .filter_map(|row| row.choice())
                            .find(|choice| {
                                choice.package == package && choice.from == from && choice.to == to
                            })
                            .cloned()
                    {
                        review::open_update(s, pane, key.clone(), &choice, tx);
                    }
                },
            ));
        }
        button(s, label, action, key, drawn).label(spoken::about_text(label, &about))
    });
    let top = part.text_top(facts) - top_edge;
    let content = if width < NARROW {
        col()
            .gap(S10)
            .pt(top)
            .pb(S16)
            .min_h(least)
            .child(words)
            .children(control)
    } else {
        // The words' column is as tall as the row, so the row centres the
        // button and the words stay at its top.
        row()
            .center_y()
            .gap(S16)
            .child(words.pt(top).pb(S16).min_h(least))
            .children(control)
    };
    content
        .w_full()
        .min_w(0.)
        .pl(UPDATES_ROW_START)
        .pr(UPDATES_ROW_END)
}

/// Update all…, at the end of the Catalog heading's line: opens one review
/// of every package listed, in the list's order.
fn all_button(s: &App, pane: u64, words: &'static str, action: Action) -> El {
    let p = &s.palette;
    let key = all_key(pane);
    let drawn = Drawn::All(action.clone());
    let live = s.live.is_some() || drawn_updates(s).is_some();
    let packages: Option<Vec<PackageUpdate>> = match &action {
        Action::UpdateAll(packages) if live => Some(packages.clone()),
        _ => None,
    };
    let Some(packages) = packages else {
        return button(s, words, action, key, drawn);
    };
    let Some(stamp) = drawn_updates(s).map(|offers| offers.stamp().clone()) else {
        return action::button(p, words, Weight::Plain, Size::Compact, false).key(key);
    };
    // As beside each row, a press begun before a new read never lands on
    // what replaced it.
    let container = review::offer_row(&stamp, "all");
    let control = action::button(p, words, Weight::Plain, Size::Compact, true).key(key.clone());
    container.child(crate::ui::pressable(
        control,
        move |s: &mut App, tx: &mut Tx| {
            if still_offered(s, &drawn)
                && discovered_updates(s).is_some_and(|offers| offers.stamp() == &stamp)
            {
                review::update_all::open(s, pane, key.clone(), &packages, tx);
            }
        },
    ))
}

/// A row's or the page's button, keyed `key`: a press, Space or Return
/// while it holds the keyboard hands `action` on once, while the facts
/// still offer what it was drawn for.
fn button(s: &App, words: &str, action: Action, key: String, drawn: Drawn) -> El {
    let press = move |s: &mut App, tx: &mut Tx| {
        if still_offered(s, &drawn) {
            act(s, action.clone(), tx);
        }
    };
    let control = action::button(&s.palette, words, Weight::Plain, Size::Compact, true).key(key);
    crate::ui::pressable(control, press)
}

/// The page's width under which a row's button goes under its words, as
/// on Settings' Setup page.
const NARROW: f32 = 500.;
