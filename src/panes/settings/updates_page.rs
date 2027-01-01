//! Settings' Updates page: what is known about updates to this computer's
//! own software and to the catalog's packages, in two sections that each
//! stand on their own facts, and the button at the end of the page's title
//! that checks again. Under This computer's updates, the software the check
//! left as it is has a list of its own, with nothing to press. The page is
//! listed only while the app has somewhere to read updates from
//! ([`Source`]). Only the current software report can open release notes,
//! and Restart Alfonso… only opens the question that comes first
//! (`dialog/restart.rs`).

pub(super) mod automatic;
mod changes;
mod compact;
mod note_prose;
#[cfg(test)]
tests_in! { settings: mod opening_tests; }

pub(crate) use changes::retain_changes;

#[cfg(test)]
pub(crate) use automatic::press_as_drawn;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alfonso_core::panes::settings::updates::{
    self as rules, Action, PackageUpdate, Pending, Row, Section, Shown, Updates,
};
use alfonso_core::spoken;
use rune::{El, Key, Mods, Tx, col, row};

use super::toolbar::styled;
use super::{Edge, fields};
use crate::panes::catalog::review;
use crate::panes::first_picture::{FirstPicture, Picture};
use crate::source::catalog_reads::{discovered_updates, drawn_updates};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    CONTROL_SMALL, S4, S10, S12, S16, SETTINGS_ROW_TITLE, UPDATES_DETAIL, UPDATES_DIVIDER,
    UPDATES_NARROW, UPDATES_ROW_END, UPDATES_ROW_START, UPDATES_SECTION, UPDATES_SECTION_GAP,
    UPDATES_STATUS_ROW,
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
    pub(crate) opening: Option<Opening>,
}

/// A catalog inventory answers both the offer list and its automatic update
/// setting. The service reporting this computer's software answers independently.
#[derive(Clone, Default)]
pub(crate) struct Opening {
    first: FirstPicture,
    computer: bool,
    catalog: bool,
    catalog_after: Option<Instant>,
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
                own: Default::default(),
                computer: Section::Checking,
                catalog: Section::Checking,
            },
            record: None,
            installs: rules::UPDATE_FROM_APP,
            opening: Some(Opening::default()),
        })
    }

    pub(crate) fn software_answered(&mut self) -> bool {
        if let Some(first) = &mut self.opening {
            !std::mem::replace(&mut first.computer, true)
        } else {
            false
        }
    }

    fn opening_empty(&self) -> bool {
        self.opening
            .as_ref()
            .is_some_and(|first| first.first.picture() == Picture::Empty)
    }

    /// What section `part` shows. While an update of this computer runs,
    /// its row stands in place of what a check found. One that ended badly
    /// while nobody looked has a row above that.
    fn shown(&self, s: &App, part: Part) -> Shown {
        let outside = &*s.data.update_outside;
        if part != Part::Catalog
            && let Some(line) = &outside.line
        {
            return match part {
                Part::Computer => rules::running(line),
                _ => Shown {
                    rows: Vec::new(),
                    pending: Vec::new(),
                    ..part.shown(&self.facts)
                },
            };
        }
        if self.opening.as_ref().is_some_and(|first| match part {
            Part::Computer | Part::Skipped | Part::StillToDo => !first.computer,
            Part::Catalog => !first.catalog || first.catalog_after.is_some(),
        }) {
            return part.shown(&Updates {
                checked_at: None,
                own: Default::default(),
                computer: Section::Checking,
                catalog: Section::Checking,
            });
        }
        let mut shown = if part == Part::Computer && self.record.is_none() {
            self.facts.computer_report(self.installs)
        } else {
            part.shown(&self.facts)
        };
        if part != Part::Computer {
            return shown;
        }
        // The check knows only that the last update isn't finished. Where this
        // app knows what it left, that is said in the same place, and stays
        // after the person has looked at it.
        if let Some(left) = &outside.left {
            let seen = outside.ended.as_ref() != Some(left);
            shown.pending.clear();
            shown.rows = vec![Row {
                action: left.action.clone().filter(|_| !seen),
                ..left.clone()
            }];
        }
        if let Some(ended) = &outside.ended
            && outside.left.as_ref() != Some(ended)
        {
            shown.rows.insert(0, ended.clone());
        }
        shown
    }
}

fn detail(line: &Row) -> String {
    let words = rules::without_command(&line.detail);
    if words.is_empty()
        && !line.detail.is_empty()
        && let Some(name) = &line.title
    {
        return rules::unfinished_words(name);
    }
    words
}

/// Settle the opening picture after the sources have taken their replies.
/// If neither section answered in time, keep the lower one's offers back
/// briefly so the upper one's first rows won't push them after they appear.
pub(crate) fn poll_opening(s: &mut App, now: Instant) -> (bool, Option<Duration>) {
    use crate::shown::Shown;

    #[cfg(test)]
    let now = s.settings_reads.now.unwrap_or(now);

    if Shown::peek(&s.data.updates)
        .as_ref()
        .is_none_or(|source| source.opening.is_none())
    {
        return (false, None);
    }
    let shown = s.windows.ids().into_iter().any(|id| {
        super::views(s, id).page == super::Page::Updates
            && super::query(s, id).is_none()
            && super::shows_settings(s, id)
    });
    use crate::source::catalog_reads::CheckState;
    let catalog = matches!(
        s.data.cloud_catalog.installed_check.state,
        CheckState::Checked | CheckState::Incomplete | CheckState::Failed
    );
    let mut due = None;
    let mut changed = false;
    Shown::apply(&mut s.data.updates, |source| {
        let first = source.as_mut().unwrap().opening.as_mut().unwrap();
        let before = (first.first.picture(), first.catalog, first.catalog_after);
        first.catalog |= catalog;
        due = first
            .first
            .poll(now, shown, first.computer && first.catalog);
        if before.0 == Picture::Empty
            && first.first.picture() == Picture::Waiting
            && !first.computer
            && !first.catalog
        {
            first.catalog_after = Some(now + Duration::from_secs(3));
        }
        if first.computer || first.catalog_after.is_some_and(|at| at <= now) {
            first.catalog_after = None;
        }
        if shown && let Some(at) = first.catalog_after {
            due = due.into_iter().chain(Some(at - now)).min();
        }
        changed = before != (first.first.picture(), first.catalog, first.catalog_after);
        changed
    });
    (changed, due)
}

/// Whether the last check says that the last update isn't finished.
pub(crate) fn says_unfinished(s: &App) -> bool {
    crate::shown::Shown::peek(&s.data.updates)
        .as_ref()
        .is_some_and(|source| matches!(source.facts.computer, Section::CutOff(_)))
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
        // These use the key of the exact row that was pressed at the gate.
        Action::OpenSetup(_) => {}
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

/// One of the page's two sections, or one of the lists under This computer's
/// updates: the software the check left as it is, and what the last update
/// couldn't finish by itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Computer,
    Skipped,
    StillToDo,
    Catalog,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Computer => "computer",
            Self::Skipped => "skipped",
            Self::StillToDo => "still-to-do",
            Self::Catalog => "catalog",
        }
    }

    /// What the section shows from `facts`. The two lists have no rows while
    /// there is nothing in them.
    pub(super) fn shown(self, facts: &Updates) -> Shown {
        let empty = |heading| Shown {
            heading,
            all: None,
            caption: None,
            rows: Vec::new(),
            pending: Vec::new(),
        };
        match self {
            Self::Computer => facts.computer(),
            Self::Skipped => facts.skipped().unwrap_or_else(|| empty(rules::SKIPPED)),
            Self::StillToDo => facts
                .still_to_do()
                .unwrap_or_else(|| empty(rules::STILL_TO_DO)),
            Self::Catalog => facts.catalog(),
        }
    }
}

pub(super) fn heading_key(pane: u64, part: Part) -> String {
    format!("settings-updates-{}-head-{pane}", part.name())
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

/// The key of the button at the end of This computer's heading, made from
/// every row it was drawn over, the update waiting for a restart and the
/// updates it would install (`rows`) and the software it would leave as it
/// is (`skipped`), as [`row_key`] is. A change to either list gives it
/// another key.
pub(super) fn update_key(pane: u64, shown: &Shown, skipped: &[Row]) -> String {
    format!(
        "settings-updates-computer-{:016x}-{pane}",
        identity(&(&shown.rows, &shown.pending, skipped))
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
/// that, which together say what Update this computer… would do.
#[derive(Clone)]
enum Drawn {
    Row(Part, Row),
    Earlier(Pending),
    /// Update all…, by the action it was drawn with, which names every
    /// package.
    All(Action),
    Computer {
        rows: Vec<Row>,
        skipped: Vec<Row>,
        pending: Vec<Pending>,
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
        Drawn::Earlier(update) => source.shown(s, Part::Computer).pending.contains(update),
        Drawn::All(action) => source
            .shown(s, Part::Catalog)
            .all
            .is_some_and(|(_, now)| now == *action),
        Drawn::Computer {
            rows,
            skipped,
            pending,
        } => {
            let shown = source.shown(s, Part::Computer);
            shown.all.is_some()
                && shown.rows == *rows
                && shown.pending == *pending
                && Part::Skipped.shown(&source.facts).rows == *skipped
        }
    }
}

/// Check again, at the end of the page's title.
pub(super) fn check_again(s: &App, pane: u64) -> El {
    if s.data.updates.as_ref().is_none_or(Source::opening_empty) {
        return row().h(CONTROL_SMALL);
    }
    let face = fields::command(
        &s.palette,
        rules::CHECK_AGAIN,
        Weight::Plain,
        Size::Compact,
        true,
    )
    .key(refresh_key(pane));
    let checked = s
        .data
        .updates
        .as_ref()
        .and_then(|source| source.facts.checked_line(s.fleet_model().now, s.zone()));
    let face = match checked {
        Some(words) => face.help(&words).description(words),
        None => face,
    };
    if crate::source::catalog_reads::update_check_waiting(s)
        || matches!(
            s.data.software.1,
            alfonso_core::wire::updates::Check::Requesting
        )
    {
        crate::ui::action::dim_waiting(face)
    } else {
        crate::ui::pressable(face, |s: &mut App, tx: &mut Tx| act(s, Action::Check, tx))
    }
}

/// The page under its title: This computer, the software its check left
/// as it is and what is still to do while there is any, then Catalog.
pub(super) fn page(s: &InWindow, pane: u64, width: f32) -> El {
    let source = s.data.updates.as_ref();
    let shown = source.filter(|source| !source.opening_empty());
    let computer = shown.filter(|source| {
        let computer = source.shown(s, Part::Computer);
        !computer.rows.is_empty()
            || computer.all.is_some()
            || source.shown(s, Part::Skipped).rows.is_empty()
    });
    let checked = shown.and_then(|source| source.facts.checked_line(s.fleet_model().now, s.zone()));
    let checked_line = row()
        .key(format!("settings-updates-last-checked-{pane}"))
        .w_full()
        .h(crate::ui::scale::S24)
        .min_w(0.)
        .children(checked.map(|words| styled(words, UPDATES_DETAIL, s.palette.ink_3)));
    col()
        .w_full()
        .min_w(0.)
        // The check time occupies the same line before it is known.
        .pt(S12)
        .gap(UPDATES_SECTION_GAP)
        .child(checked_line)
        .children(computer.map(|source| section(s, pane, width, Part::Computer, source)))
        .children(
            [Part::Skipped, Part::StillToDo]
                .into_iter()
                .filter_map(|part| {
                    shown
                        .filter(|source| !source.shown(s, part).rows.is_empty())
                        .map(|source| section(s, pane, width, part, source))
                }),
        )
        .children(shown.map(|source| section(s, pane, width, Part::Catalog, source)))
}

/// One section: its heading, with the button for the whole section at its
/// end, and its card of rows while it has any.
fn section(s: &InWindow, pane: u64, width: f32, part: Part, source: &Source) -> El {
    let p = &s.palette;
    let shown = source.shown(s, part);
    let count = shown.rows.len();
    let all = shown.all.clone().map(|(words, action)| {
        if part == Part::Catalog {
            return all_button(s, pane, words, action);
        }
        let skipped = Part::Skipped.shown(&source.facts).rows;
        let key = update_key(pane, &shown, &skipped);
        let drawn = Drawn::Computer {
            rows: shown.rows.clone(),
            skipped,
            pending: shown.pending.clone(),
        };
        button(s, words, action, key, drawn)
    });
    let mut reasons = (part == Part::Catalog).then(|| automatic::reasons(s));
    let captions = if part == Part::StillToDo {
        source.facts.leftover_captions()
    } else {
        Vec::new()
    };
    let control_key = |i, line: &Row| match shown.pending_at(i) {
        Some(update) if update.changes.is_some() => changes::row_key(pane, update),
        _ if part == Part::StillToDo => leftover_key(pane, i, line),
        _ => row_key(pane, part, line),
    };
    let stops: Rc<[String]> = shown
        .rows
        .iter()
        .enumerate()
        .filter(|(i, line)| {
            line.action.is_some() || shown.pending_at(*i).is_some_and(|p| p.changes.is_some())
        })
        .map(|(i, line)| control_key(i, line))
        .collect();
    let rows: Vec<_> = shown
        .rows
        .iter()
        .cloned()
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
            let key = control_key(i, &line);
            let content = if let Some(pending) = shown.pending_at(i) {
                compact::computer(s, width, edge, (line, pending), key.clone())
            } else if matches!(line.action, Some((_, Action::ReviewUpdate { .. }))) {
                compact::catalog(s, pane, width, edge, (line, reason), key.clone())
            } else if matches!(part, Part::Skipped | Part::StillToDo) && line.action.is_none() {
                let note = captions.get(i).copied().flatten();
                compact::skipped(s, width, edge, line, note)
            } else {
                card_row(s, width, part, edge, line, key.clone())
            };
            let stops = stops.clone();
            super::frame_with_divider(content, edge, p, || {
                row().w_full().px(UPDATES_ROW_START).child(
                    rune::el()
                        .key(divider_key(pane, part, i))
                        .w_full()
                        .h(UPDATES_DIVIDER)
                        .fill(p.rule),
                )
            })
            .key(piece_key(pane, part, i))
            .on_key(move |_: &mut App, ev, tx| row_arrow(&key, &stops, pane, ev, tx))
        })
        .collect();
    let switch = (part == Part::Catalog
        && (source.opening.is_some() || s.live.is_some() || drawn_updates(s).is_some()))
    .then(|| {
        automatic::card(
            s,
            pane,
            width,
            source.opening.as_ref().is_some_and(|first| !first.catalog),
        )
    });
    let caption = shown
        .caption
        .filter(|_| switch.is_none() && part != Part::Catalog);
    let card = (!rows.is_empty()).then(|| col().w_full().min_w(0.).children(rows));
    let title = styled(shown.heading, UPDATES_SECTION, p.ink)
        .role("heading")
        .label(shown.heading)
        .min_w(0.)
        .wrap_anywhere();
    let head = col()
        .w_full()
        .min_w(0.)
        .child(
            row()
                .key(heading_key(pane, part))
                .w_full()
                .min_w(0.)
                // The line is as high as its button also while it has none, so
                // the rows under it stay where they are when the button comes.
                .min_h(CONTROL_SMALL)
                .center_y()
                .gap(S16)
                .child(title.grow(1.).shrink())
                .children(all),
        )
        .children(caption.map(|caption| {
            styled(caption, UPDATES_DETAIL, p.ink_3)
                .pt(S4)
                .min_w(0.)
                .wrap()
        }));
    col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .child(head)
        .children(switch)
        .children(card)
}

/// One row on a section's card: its title over its line, and its button at the
/// end, both in the middle of the row, which is as tall as every other row of
/// the page while its words fit. A narrow page puts the button under the words.
fn card_row(s: &App, width: f32, part: Part, edge: Edge, line: Row, key: String) -> El {
    let p = &s.palette;
    // The row's own room: its least height less the card's top edge on the
    // first row, and the card's bottom edge or the line between rows,
    // which are each one point, under every row.
    let least =
        UPDATES_STATUS_ROW - if edge.first { UPDATES_DIVIDER } else { 0. } - UPDATES_DIVIDER;
    let drawn = Drawn::Row(part, line.clone());
    // The rows of a part have the same button, so each says what it is for.
    let detail = detail(&line);
    let about = line.title.clone().unwrap_or_else(|| detail.clone());
    let words = col()
        .min_w(0.)
        .shrink()
        .grow(if width < UPDATES_NARROW { 0. } else { 1. })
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
        if part == Part::StillToDo {
            return leftover_button(s, label, action, &about, key, drawn);
        }
        button(s, label, action, key, drawn).label(spoken::about_text(
            label,
            &about,
            sentences::Language::English,
        ))
    });
    let content = if width < UPDATES_NARROW {
        col().justify_center().gap(S10)
    } else {
        row().center_y().gap(S16)
    };
    content
        .child(words)
        .children(control)
        .w_full()
        .min_w(0.)
        .min_h(least)
        .py(S12)
        .pl(UPDATES_ROW_START)
        .pr(UPDATES_ROW_END)
}

fn leftover_key(pane: u64, index: usize, line: &Row) -> String {
    format!("{}-{index}", row_key(pane, Part::StillToDo, line))
}

fn leftover_button(
    s: &App,
    label: &str,
    offer: Action,
    about: &str,
    key: String,
    drawn: Drawn,
) -> El {
    let control = action::button(&s.palette, label, Weight::Plain, Size::Compact, true)
        .key(key.clone())
        .label(spoken::about_text(
            label,
            about,
            sentences::Language::English,
        ));
    crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
        if !still_offered(s, &drawn) || crate::source::update::Driver::running(&s.data) {
            return;
        }
        if crate::shown::Shown::peek(&s.data.updates)
            .as_ref()
            .is_some_and(|source| source.record.is_some())
        {
            act(s, offer.clone(), tx);
            return;
        }
        if matches!(offer, Action::OpenSetup(_)) {
            crate::dialog::update::open_setup(s, &key, tx);
        }
    })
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

/// Move between actionable rows of the same card without taking arrows from
/// controls outside the list. At either end, leave the arrow to the page.
fn row_arrow(key: &str, stops: &[String], pane: u64, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    let Some(at) = stops.iter().position(|stop| stop == key) else {
        return false;
    };
    let next = match event.key {
        Key::Up => at.checked_sub(1).and_then(|at| stops.get(at)),
        Key::Down => stops.get(at + 1),
        _ => return false,
    };
    let Some(next) = next else { return false };
    crate::ui::focus(tx, next.clone());
    tx.scroll_into_view_in(super::scroll(pane, "page"), next.clone());
    true
}
