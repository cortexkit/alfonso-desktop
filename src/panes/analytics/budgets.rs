//! Budgets, Analytics' fifth tab: what was spent toward each spending
//! limit today and this month, as this computer's Spending Tracker
//! reports it, and what each computer it counts reported. The tab reads
//! the tracker's status, its events and its watch while it is in sight
//! (`source::spending_reads`), and this computer's accepted settings for
//! the limits (`source::settings_reads`), which say what an unsaved change
//! would start from. It reads none of the history the other tabs chart,
//! and it changes nothing: limits are still set on Settings' Spending page.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use alfonso_core::analytics::Frame;
use alfonso_core::clock::Zone;
use alfonso_core::model::Source;
use alfonso_core::panes::settings::levels::Status as ReadStatus;
use alfonso_core::panes::spending::named_maps::Category;
use alfonso_core::panes::spending::{
    self as rules, Bar, BudgetInputs, Cell, Crossing, GapPlace, Mark, Page, Row, Scope, Section,
    Spent, Tone,
    base::Base,
    computers::{self, Amount, Machine},
    editors::Ticket,
    money, settings as limits,
};
use rune::{Color, Cursor, El, GrowthSpec, Key, Mods, TextStyle, Tx, col, el, row};

use super::super::{Drawn, GUTTER, flows::viewport, room};
use super::budget_edit::{self, Buffer};
use super::{budget_draw, budget_shared};
use crate::icons;
use crate::palette::Palette;
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    BODY, BUDGETS_ACTION, BUDGETS_ACTION_COMPACT, BUDGETS_AMOUNT, BUDGETS_AMOUNT_COMPACT,
    BUDGETS_BODY, BUDGETS_COMPACT_MIN, BUDGETS_REGULAR_MIN, CONTROL_CHIP, HEADING, LABEL, META,
    RADIUS_CARD, RADIUS_PANEL, S2, S4, S6, S8, S10, S12, S16, S24, TEXT, TITLE, pill,
};
use crate::ui::{avatar, icon};
use crate::views::Component;

/// The place a link under the sign-ins opens: subscriptions' own limits
/// are on its Usage page.
const USAGE_PLACE: &str = "Usage";

/// Space at the start of a row for an icon, avatar or provider's mark.
pub(super) const LEAD: f32 = 26.;

/// What Budgets keeps of its own in one window: the computers whose
/// Details are open, by pane and computer id, and what the window has
/// typed into the fields of the rows it has open. Another window showing
/// Budgets keeps its own.
#[derive(Default)]
pub(crate) struct Views {
    open: BTreeSet<(u64, String)>,
    /// Each open row's fields, by the row.
    pub(crate) buffers: BTreeMap<Scope, Buffer>,
    /// The text and undo history of each field of an open row, by the row,
    /// the field and the editor it was typed into, with the text it was
    /// drawn with.
    pub(crate) inputs: BTreeMap<(Scope, usize, Ticket), (String, rune::TextEdit)>,
    /// Initial position for a sample scene. Empty in live windows.
    pub(crate) landing: Landing,
    pub(super) shared: budget_shared::View,
}

impl Views {
    /// Start a sample scene with this computer's Details expanded.
    pub(crate) fn open_details(&mut self, pane: u64, id: &str) {
        self.open.insert((pane, id.to_owned()));
    }
}

/// A sample scene is set up before the window has a frame. The first
/// poll that can scroll the page and focus a field consumes this request.
#[derive(Default)]
pub(crate) struct Landing {
    /// The section, by the part of its heading's key, whose heading is
    /// brought to the top of the list.
    pub(crate) section: Option<&'static str>,
    /// The key of a field that gets the keyboard.
    pub(crate) field: Option<String>,
}

impl Landing {
    pub(crate) fn is_empty(&self) -> bool {
        self.section.is_none() && self.field.is_none()
    }
}

/// The keys of the lines the list holds for the page as it stands, in
/// order.
#[cfg(test)]
pub(super) fn line_keys(s: &App) -> Vec<String> {
    let lines = Lines::of(
        page(s),
        Some(super::budget_media::shown(s)),
        super::budget_uncounted::shown(s),
        &super::budget_named::marked(s),
        &budget_shared::DayStarts::default(),
        s.model.now,
        s.zone(),
        None,
    );
    (0..lines.lines.len()).map(|at| lines.key(at)).collect()
}

/// The key of section `part`'s heading line in `pane`'s list.
pub(super) fn heading_key(pane: u64, part: &str) -> String {
    format!("{}-head-{part}", list_key(pane))
}

#[cfg(test)]
tests_in! { analytics:
    #[path = "budgets_tests.rs"]
    mod tests;
}

/// Whether window `which` shows Budgets: an Analytics pane in sight on
/// the Budgets tab, which is the person's own and shared by every window.
pub(crate) fn shown_in(s: &App, which: impl Which) -> bool {
    s.data.analytics.tab == alfonso_core::analytics::Tab::Budgets
        && s.shown_panes(which)
            .iter()
            .any(|(_, component)| *component == Component::Analytics)
}

/// Whether Budgets is in sight in any open window, which keeps the
/// Spending Tracker's reads and its watch going.
pub(crate) fn in_sight(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| shown_in(s, window))
}

/// This computer's accepted settings for the limits, which an edit would
/// start from: the shared read of the Spending Tracker's user level.
pub(super) fn base(s: &App) -> Base<'_> {
    let key = limits::key();
    let state = &s.data.settings;
    let reads = Driver::level_reads(&s.data);
    let schema = state
        .schemas
        .get(limits::MODULE)
        .and_then(|schema| schema.as_ref().ok());
    let read = |show| Base::Read { show, schema };
    if let Some(pair) = reads.pair(state, &key) {
        return read(&pair.shown);
    }
    match reads.status(&key) {
        ReadStatus::Failed | ReadStatus::WorkspaceMismatch => Base::Unread,
        // A read on its way keeps the settings accepted before it.
        _ => state
            .show_pairs
            .get(&key)
            .map_or(Base::Reading, |pair| read(&pair.shown)),
    }
}

/// The page, from what the Spending Tracker said, the things it names and
/// the accepted settings, at the model's clock.
pub(crate) fn page(s: &App) -> Page {
    let viewer_zone = alfonso_core::analytics::spend::zone();
    let called = s.data.machines();
    let budget = BudgetInputs {
        base: base(s),
        viewer_zone: &viewer_zone,
        computers: &called,
    };
    crate::panes::settings::with_spending_inputs(s, |inputs| rules::budgets(inputs, &budget))
}

pub(super) fn opening_ready(s: &App) -> bool {
    !matches!(page(s), Page::Reading)
}

/// The key of row `scope`'s line in `pane`'s list, which its editor's
/// controls are named from.
pub(crate) fn row_key(pane: u64, scope: &Scope) -> String {
    format!("{}-row-{}", list_key(pane), scope_key(scope))
}

/// The bar's Review… in `pane`.
pub(crate) fn review_key(pane: u64) -> String {
    budget_draw::review_key(pane)
}

/// Row `scope`'s name, as the page shows it.
pub(crate) fn row_name(s: &App, scope: &Scope) -> String {
    match page(s) {
        Page::Shown(shown) => shown
            .rows()
            .find(|row| row.scope == *scope)
            .map(|row| row.name.clone())
            .unwrap_or_default(),
        Page::Reading | Page::Unread(_) => String::new(),
    }
}

/// Whether another computer shares the limits, which the sync rule is for.
pub(crate) fn second_computer(s: &App) -> bool {
    match page(s) {
        Page::Shown(shown) => shown
            .budget
            .as_ref()
            .is_some_and(|budget| budget.computers.second),
        Page::Reading | Page::Unread(_) => false,
    }
}

/// The next time the page's words change with the clock alone, at the
/// model's clock: a period's reset, or the minute after the last sync
/// running out. None before the Spending Tracker has answered.
fn changes_at(s: &App) -> Option<i64> {
    let Some(Ok(read)) = s.data.spending.read.as_ref() else {
        return None;
    };
    let now = s.model.now;
    // A reset a media check shows ends that check, through the same wake.
    [
        rules::changes_at(&read.status, base(s), now),
        crate::dialog::budget::check::next_reset(s, now),
    ]
    .into_iter()
    .flatten()
    .min()
}

/// For the poll of the window whose frame this is: while that window is
/// on screen and shows Budgets, a wake at the next time the page's words
/// change with the clock alone, and once that time has come, the present
/// time for the model's clock to move to. The model's clock otherwise
/// moves once a minute, which would show an ended day's total as today's,
/// or the sync notice, up to a minute late. A hidden page wakes nothing.
pub(crate) fn clock_due(s: &App, tx: &mut Tx) -> Option<i64> {
    let running = s.live.is_some();
    #[cfg(test)]
    let running = running || s.test_clock.is_some();
    if !running
        || s.model.source != Source::Live
        || !tx.window_visible()
        || !shown_in(s, tx.window_key())
    {
        return None;
    }
    let at = changes_at(s)?;
    let now = s.app_clock_ms();
    if at <= now {
        return Some(now);
    }
    // Rune's clock counts seconds.
    tx.wake_at(tx.clock() + (at - now) as f64 / 1000.);
    None
}

/// How a row's columns sit at the pane's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub(super) amount: f32,
    pub(super) action: f32,
    /// Between the columns, and the row's padding at each side.
    pub(super) gap: f32,
    pub(super) pad: f32,
    /// Narrower than the columns fit: a row's amounts and actions go
    /// under its name.
    pub(super) wrapped: bool,
}

/// The regular layout from [`BUDGETS_REGULAR_MIN`]; the compact one below
/// it, which wraps a row's amounts and actions under its name below
/// [`BUDGETS_COMPACT_MIN`].
pub(super) fn layout(width: f32) -> Layout {
    if width >= BUDGETS_REGULAR_MIN {
        Layout {
            amount: BUDGETS_AMOUNT,
            action: BUDGETS_ACTION,
            gap: S24,
            pad: S16,
            wrapped: false,
        }
    } else {
        Layout {
            amount: BUDGETS_AMOUNT_COMPACT,
            action: BUDGETS_ACTION_COMPACT,
            gap: S12,
            pad: S12,
            wrapped: width < BUDGETS_COMPACT_MIN,
        }
    }
}

/// The tab: the title and tabs pinned above one scrolling list, kept to
/// [`BUDGETS_BODY`] and centred in a wider pane. The list builds only the
/// lines near sight, however many limits and computers there are.
pub(super) fn pane(s: &InWindow, pane: u64, frame: Frame) -> Drawn {
    let p = &s.palette;
    if let Some(waiting) = crate::panes::first_picture::analytics_body(s, pane) {
        return Drawn {
            body: col()
                .w_full()
                .h_full()
                .min_w(0.)
                .min_h(0.)
                .child(
                    col()
                        .key("analytics-heading")
                        .w_full()
                        .min_w(0.)
                        .px(GUTTER)
                        .child(header(None, p))
                        .child(super::tabs(s, pane, frame, None)),
                )
                .child(waiting),
            count: None,
            bare: true,
            trailing: None,
            recessed: true,
            column: None,
        };
    }
    let window = s.id();
    let shared = budget_shared::selected(s, window, pane);
    let width = room(pane).map_or(BUDGETS_REGULAR_MIN, |[w, _]| w);
    let lay = layout(width);
    // Why this window can't change the limits, said once over the rows. The
    // window whose review is open says nothing: its review covers the page.
    let blocked = (!shared)
        .then(|| budget_edit::edit_blocked(s, window))
        .flatten()
        .filter(|_| budget_edit::reviewing(s).is_none_or(|(reviewer, _)| reviewer != window));
    let lines = Lines::of(
        page(s),
        (!shared).then(|| super::budget_media::shown(s)),
        super::budget_uncounted::shown(s),
        &super::budget_named::marked(s),
        &budget_shared::DayStarts::of(s, window),
        s.model.now,
        s.zone(),
        blocked,
    );
    // Don't repeat the reset time when the day-start line already shows it.
    let reset = lines
        .shown()
        .and_then(|shown| shown.budget.as_ref())
        .and_then(|budget| budget.reset.clone())
        .filter(|_| !budget_shared::day_start_said(s, window, pane));
    let titled = reset.is_some();
    let head = col()
        .key("analytics-heading")
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .child(header(reset, p))
        .child(super::tabs(
            s,
            pane,
            frame,
            (!shared).then(|| budget_draw::rules_button(s, window, pane)),
        ));
    // The choice of whose limits the page shows sits under the tabs, in the
    // list's own column.
    let pick = budget_shared::scope_pick(s, window, pane, titled).map(centred);
    let count = lines.lines.len();
    let estimate = (0..count).map(|at| lines.estimate(at)).sum::<f32>() / count.max(1) as f32;
    // Layout builds the lines after the pane returns, from this draw's page.
    let lines = Rc::new(lines);
    let keys = lines.clone();
    let list = col()
        .key(list_key(pane))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            estimate,
            move |_: &App, at| format!("{}-{}", list_key(pane), keys.key(at)).into(),
            move |s: &App, at| {
                el().w_full()
                    .min_w(0.)
                    .child(lines.build(s, window, pane, lay, at))
            },
        );
    let damage = s.data.spending.damage().map(|damage| {
        super::super::damaged_notice(
            s,
            pane,
            "Budgets",
            damage,
            matches!(s.data.spending.read, Some(Ok(_))),
        )
    });
    let first_damage = damage.is_some() && !matches!(s.data.spending.read, Some(Ok(_)));
    let scroller = viewport(pane, super::scroll_key(pane)).child(centred(
        col()
            .pb(S24)
            .children(damage)
            .children((!first_damage).then_some(list)),
    ));
    // The bar for the draft's changes stays in sight under the list. The
    // shared limits' bar keeps to the list's column.
    let foot = if shared {
        budget_shared::foot(s, window, pane).map(centred)
    } else {
        budget_draw::foot(s, window, pane, lay)
            .map(|foot| row().w_full().min_w(0.).px(GUTTER).child(foot))
    };
    Drawn {
        body: col()
            .w_full()
            .h_full()
            .min_w(0.)
            .min_h(0.)
            .child(head)
            .children(pick)
            .child(scroller)
            .children(foot),
        count: None,
        // Analytics is its own header on the recessed sheet even while reading.
        bare: true,
        trailing: None,
        recessed: true,
        column: None,
    }
}

/// `column` kept to [`BUDGETS_BODY`] within the pane's gutter, and centred
/// in a wider pane, as the list under the tabs is.
fn centred(column: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .justify_center()
        .child(column.w_full().min_w(0.).max_w(BUDGETS_BODY).px(GUTTER))
}

/// The title, and at the line's end when it is known the time the
/// Spending Tracker's day resets, in its own time zone. Where the pane is
/// too narrow for both, the reset goes under the title.
fn header(reset: Option<String>, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gaps(S4, S12)
        .pt(super::HEADER_TOP)
        .pb(S10)
        .child(
            super::title(p)
                .role("heading")
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.).min_w(0.))
        .children(reset.map(|words| styled(words, META, p.page_note).min_w(0.).wrap()))
}

/// `words` set in `style`, one of the scale's type styles, in `ink`.
pub(super) fn styled(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    rune::text(words.into()).font(style).color(ink)
}

pub(super) fn caption(words: impl Into<String>, p: &Palette) -> El {
    styled(words, TEXT, p.page_note).min_w(0.).wrap()
}

/// A line that warns of a data gap or a fact to check, with its icon.
pub(super) fn alert(words: impl Into<String>, p: &Palette) -> El {
    warning(words, p).w_full().pt(S8)
}

/// A warning's icon and words, only as wide as they need, for a line that
/// holds more after them.
pub(crate) fn warning(words: impl Into<String>, p: &Palette) -> El {
    row()
        .min_w(0.)
        .gap(S6)
        .child(
            icon(&icons::TRIANGLE_ALERT, 13., p.page_warning)
                .mt(S2)
                .a11y_hidden(),
        )
        .child(
            styled(words, TEXT, p.page_warning)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

/// The key of the list that holds every line under the tabs.
pub(super) fn list_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets")
}

/// Which rows of the page a line shows one of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rows {
    Overall,
    Alfonsos,
    Projects,
    SignIns,
}

/// Where a line sits in a card: its first row has the card's top, its
/// last the card's foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    first: bool,
    last: bool,
}

impl Edge {
    pub(super) fn at(at: usize, count: usize) -> Self {
        Self {
            first: at == 0,
            last: at + 1 == count,
        }
    }
}

/// One line of the list under the tabs, in its order on the page: the page
/// is one scrolling list, so a long one builds only the lines near sight.
enum Line {
    Intro,
    WaitingTotals,
    /// The API keys that no limit counts.
    Uncounted,
    /// The Spending Tracker's notice in place of every row.
    Notice(String),
    Sync(rules::sync::Sync),
    NoneSet,
    /// A section's title, with the periods over their columns when the
    /// rows under it have amounts. A list the settings mark as shared says
    /// under its title how this computer holds it.
    Head {
        part: &'static str,
        title: &'static str,
        columns: bool,
        list: Option<Category>,
    },
    /// A warning: a data gap, or a fact about one computer's report.
    Alert {
        part: String,
        words: String,
    },
    /// A quiet line about the money or the computers.
    Caption {
        part: String,
        words: String,
    },
    /// The same about a computer whose day starts at another hour, with the
    /// way to one midnight.
    DayStart {
        part: String,
        words: String,
    },
    Limit {
        rows: Rows,
        at: usize,
        edge: Edge,
    },
    Computer {
        at: usize,
        edge: Edge,
    },
    Crossing {
        at: usize,
        edge: Edge,
    },
    Usage,
    /// A line of the Generated media section.
    Media(super::budget_media::Line),
}

/// One draw's lines and the page they show. The list builds a line only
/// when it comes near sight, after the pane has returned, so the page is
/// kept here for those builds.
struct Lines {
    page: Page,
    /// The Generated media section, drawn on a page with a budget.
    media: Option<super::budget_media::Shown>,
    /// The API keys that no limit counts, drawn on a page with a budget.
    uncounted: Option<super::budget_uncounted::Shown>,
    lines: Vec<Line>,
}

/// The id a row of limits is keyed by, the same in every draw.
fn scope_key(scope: &Scope) -> String {
    match scope {
        Scope::Overall => "overall".into(),
        Scope::EveryAlfonso => "every-alfonso".into(),
        Scope::Alfonso(id) => format!("alfonso-{id}"),
        Scope::Project(id) => format!("project-{id}"),
        Scope::SignIn(id) => format!("sign-in-{id}"),
    }
}

impl Lines {
    /// The page's lines: the intro, then the Spending Tracker's notice in
    /// place of every row until it can show them, and otherwise the API keys
    /// that no limit counts, why this window can't change the limits when it
    /// can't (`blocked`), the rows and what the page says about them, at
    /// `now` in the viewer's `zone`.
    /// `lists` are the sections that say how this computer holds them, and
    /// `days` what is known of the hour at which the other computers' days
    /// start.
    #[expect(clippy::too_many_arguments, reason = "each is a read of its own")]
    fn of(
        page: Page,
        media: Option<super::budget_media::Shown>,
        uncounted: Option<super::budget_uncounted::Shown>,
        lists: &[Category],
        days: &budget_shared::DayStarts,
        now: i64,
        zone: Zone,
        blocked: Option<String>,
    ) -> Self {
        let mut lines = Vec::new();
        match &page {
            // No row is shown before the Spending Tracker has answered: an
            // amount then would be a guess.
            Page::Reading => lines.push(Line::Notice(
                alfonso_core::analytics::Notice::Unread("")
                    .words()
                    .to_owned(),
            )),
            Page::Unread(_) => lines.push(Line::Notice(page.notice().unwrap_or_default().into())),
            Page::Shown(shown) => {
                if let Some(budget) = &shown.budget {
                    lines.extend(shown.waiting_for_totals().then_some(Line::WaitingTotals));
                    lines.extend(uncounted.as_ref().map(|_| Line::Uncounted));
                    lines.extend(blocked.map(|words| Line::Caption {
                        part: "editing".into(),
                        words,
                    }));
                    let computers = computer_lines(budget, days, now, zone);
                    shown_lines(shown, budget, media.as_ref(), lists, computers, &mut lines);
                }
            }
        }
        lines.push(Line::Intro);
        Self {
            page,
            media,
            uncounted,
            lines,
        }
    }

    fn shown(&self) -> Option<&rules::Shown> {
        match &self.page {
            Page::Shown(shown) => Some(shown),
            Page::Reading | Page::Unread(_) => None,
        }
    }

    fn rows(&self, rows: Rows) -> &[Row] {
        let Some(shown) = self.shown() else {
            return &[];
        };
        match rows {
            Rows::Overall => &shown.overall,
            Rows::Alfonsos => &shown.alfonsos,
            Rows::Projects => &shown.projects,
            Rows::SignIns => &shown.sign_ins,
        }
    }

    fn machine(&self, at: usize) -> Option<&Machine> {
        self.shown()?.budget.as_ref()?.computers.rows.get(at)
    }

    /// Line `index`'s key in the list, the same in every draw while it
    /// shows the same thing, so the list keeps its measured height and
    /// Details stay open.
    fn key(&self, index: usize) -> String {
        match &self.lines[index] {
            Line::Intro => "intro".into(),
            Line::WaitingTotals => "waiting-totals".into(),
            Line::Uncounted => "uncounted".into(),
            Line::Notice(_) => "notice".into(),
            Line::Sync(_) => "sync".into(),
            Line::NoneSet => "none-set".into(),
            Line::Head { part, .. } => format!("head-{part}"),
            Line::Alert { part, .. } | Line::Caption { part, .. } | Line::DayStart { part, .. } => {
                part.clone()
            }
            Line::Limit { rows, at, .. } => self.rows(*rows).get(*at).map_or_else(
                || format!("row-{at}"),
                |row| format!("row-{}", scope_key(&row.scope)),
            ),
            Line::Computer { at, .. } => match self.machine(*at).and_then(|m| m.id.as_deref()) {
                Some(id) => format!("computer-{id}"),
                // An entry with no id that can be read is keyed by its place.
                None => format!("computer-entry-{at}"),
            },
            // Newest first: counted from the oldest, a crossing keeps its
            // key when a newer one comes.
            Line::Crossing { at, .. } => {
                let count = self.shown().map_or(0, |shown| shown.reached.len());
                format!("crossing-{}", count.saturating_sub(*at + 1))
            }
            Line::Usage => "usage".into(),
            Line::Media(line) => self
                .media
                .as_ref()
                .map_or_else(String::new, |media| super::budget_media::key(media, line)),
        }
    }

    /// About how tall line `index` is before it has been measured.
    fn estimate(&self, index: usize) -> f32 {
        match &self.lines[index] {
            Line::Intro
            | Line::WaitingTotals
            | Line::Usage
            | Line::Alert { .. }
            | Line::Caption { .. }
            | Line::DayStart { .. } => S24,
            Line::Sync(_) | Line::NoneSet | Line::Head { list: None, .. } => 2. * S24,
            Line::Head { .. } => 4. * S24,
            Line::Limit { .. } | Line::Computer { .. } | Line::Crossing { .. } => 2. * S24 + S10,
            Line::Notice(_) | Line::Uncounted => 5. * S24,
            Line::Media(line) => super::budget_media::estimate(line),
        }
    }

    /// Line `index`, as window `window` shows it in `pane`.
    fn build(&self, s: &App, window: WindowId, pane: u64, lay: Layout, index: usize) -> El {
        let p = &s.palette;
        let key = format!("{}-{}", list_key(pane), self.key(index));
        match &self.lines[index] {
            Line::Intro => super::figure_note(rules::BUDGETS_INTRO, p.ink_3).pt(S12),
            Line::WaitingTotals => caption(rules::WAITING_TOTALS, p),
            Line::Uncounted => match &self.uncounted {
                Some(shown) => super::budget_uncounted::build(s, pane, shown, lay),
                None => el(),
            },
            Line::Notice(words) => {
                super::read_notice(s, pane, &alfonso_core::analytics::Notice::Failed(words))
            }
            Line::Sync(sync) => sync_notice(*sync, p),
            Line::NoneSet => none_set(p),
            Line::Head {
                title,
                columns,
                list: Some(list),
                ..
            } if !budget_shared::selected(s, window, pane) => {
                super::budget_named::head(s, window, pane, *list, title, *columns, lay)
            }
            Line::Head { title, columns, .. } if *columns => self::columns(title, lay, p),
            Line::Head { title, .. } => heading(title, p),
            Line::Alert { words, .. } => alert(words, p),
            Line::Caption { words, .. } => col().w_full().pt(S8).child(caption(words, p)),
            Line::DayStart { words, .. } => budget_shared::elsewhere(s, window, pane, words, &key),
            Line::Limit { rows, at, edge } => match self.rows(*rows).get(*at) {
                Some(data) => card_piece(limited(s, window, pane, data, lay, &key), *edge, p),
                None => el(),
            },
            Line::Computer { at, edge } => match self.machine(*at) {
                Some(machine) => card_piece(computer(s, window, pane, machine, lay), *edge, p),
                None => el(),
            },
            Line::Crossing { at, edge } => {
                match self.shown().and_then(|shown| shown.reached.get(*at)) {
                    Some(crossing) => card_piece(reached(s, pane, crossing, *at), *edge, p),
                    None => el(),
                }
            }
            Line::Usage => usage_link(pane, p),
            Line::Media(line) => match &self.media {
                Some(media) => super::budget_media::build(s, window, pane, media, line, lay, &key),
                None => el(),
            },
        }
    }
}

/// The lines of a page the Spending Tracker has answered for, in their
/// order on the page: the sync notice and the no-limits line, Overall with
/// what is said by its totals and of its money, By computer, the named
/// sections, the link to Usage, then the limits reached.
fn shown_lines(
    shown: &rules::Shown,
    budget: &rules::Budget,
    media: Option<&super::budget_media::Shown>,
    lists: &[Category],
    computers: Vec<Line>,
    lines: &mut Vec<Line>,
) {
    lines.extend(budget.sync.map(Line::Sync));
    if shown.none_set {
        lines.push(Line::NoneSet);
    }
    let limits = |lines: &mut Vec<Line>, rows: Rows, count: usize| {
        lines.extend((0..count).map(|at| Line::Limit {
            rows,
            at,
            edge: Edge::at(at, count),
        }));
    };
    lines.push(Line::Head {
        part: "overall",
        title: rules::OVERALL,
        columns: true,
        list: None,
    });
    limits(lines, Rows::Overall, shown.overall.len());
    lines.extend(
        budget
            .notices(GapPlace::Totals)
            .into_iter()
            .enumerate()
            .map(|(i, words)| Line::Alert {
                part: format!("gap-totals-{i}"),
                words,
            }),
    );
    for (part, words) in [("held", &shown.held), ("unpriced", &shown.unpriced)] {
        if let Some(words) = words {
            lines.push(Line::Caption {
                part: part.into(),
                words: words.clone(),
            });
        }
    }
    // Generated media follows Overall, before the rows by computer.
    if let Some(media) = media {
        lines.extend(
            super::budget_media::lines(media)
                .into_iter()
                .map(Line::Media),
        );
    }
    lines.extend(computers);
    for (section, part, title, rows, count, category) in [
        (
            Section::Alfonsos,
            "alfonsos",
            rules::ALFONSOS,
            Rows::Alfonsos,
            shown.alfonsos.len(),
            Category::Alfonso,
        ),
        (
            Section::Projects,
            "projects",
            rules::PROJECTS,
            Rows::Projects,
            shown.projects.len(),
            Category::Project,
        ),
        (
            Section::SignIns,
            "sign-ins",
            rules::SIGN_INS,
            Rows::SignIns,
            shown.sign_ins.len(),
            Category::SignIn,
        ),
    ] {
        let notices = budget.notices(GapPlace::Section(section));
        // No empty section: one with no rows shows only to say why.
        if count == 0 && notices.is_empty() {
            continue;
        }
        lines.push(Line::Head {
            part,
            title,
            columns: count > 0,
            list: lists.contains(&category).then_some(category),
        });
        lines.extend(
            notices
                .into_iter()
                .enumerate()
                .map(|(i, words)| Line::Alert {
                    part: format!("gap-{part}-{i}"),
                    words,
                }),
        );
        limits(lines, rows, count);
    }
    lines.push(Line::Usage);
    let count = shown.reached.len();
    if count > 0 {
        lines.push(Line::Head {
            part: "reached",
            title: rules::LIMITS_REACHED,
            columns: false,
            list: None,
        });
        lines.extend((0..count).map(|at| Line::Crossing {
            at,
            edge: Edge::at(at, count),
        }));
    }
}

/// The By computer section's lines: a note at its head when this computer
/// can't be told apart, a row for each computer with its Details, then
/// the facts each computer's report gives, in the viewer's calendar. None
/// where the section doesn't show.
fn computer_lines(
    budget: &rules::Budget,
    days: &budget_shared::DayStarts,
    now: i64,
    zone: Zone,
) -> Vec<Line> {
    let mut lines = Vec::new();
    if !budget.computers.section {
        return lines;
    }
    lines.push(Line::Head {
        part: "computers",
        title: computers::BY_COMPUTER,
        columns: true,
        list: None,
    });
    lines.extend(
        budget
            .notices(GapPlace::Computers)
            .into_iter()
            .map(|words| Line::Alert {
                part: "unclassified".into(),
                words,
            }),
    );
    let rows = &budget.computers.rows;
    lines.extend((0..rows.len()).map(|at| Line::Computer {
        at,
        edge: Edge::at(at, rows.len()),
    }));
    for (at, machine) in rows.iter().enumerate() {
        lines.extend(machine.limits_differ_words().map(|words| Line::Alert {
            part: format!("differ-{at}"),
            words,
        }));
        let own = machine.id.as_ref().is_some_and(|id| days.own.contains(id));
        let facts = machine.set_differently(own).into_iter().enumerate();
        lines.extend(facts.map(|(fact, (words, day))| {
            let part = format!("set-differently-{at}-{fact}");
            // One with a zone of its own goes on in it, whatever all share.
            if day && !own && days.offered {
                Line::DayStart { part, words }
            } else if day
                && machine
                    .id
                    .as_ref()
                    .is_some_and(|id| days.pending.contains(id))
            {
                Line::Caption {
                    part,
                    words: format!("{words} {}", rules::day_start::WAITING),
                }
            } else {
                Line::Caption { part, words }
            }
        }));
        for (fact, words) in [
            ("month-only", machine.month_only_words(now, zone)),
            ("excluded", machine.excluded_words()),
        ] {
            lines.extend(words.map(|words| Line::Caption {
                part: format!("{fact}-{at}"),
                words,
            }));
        }
    }
    lines
}

/// The notice while paid work under a limit waits for this computer to
/// sync: its lead strong, then what it means.
fn sync_notice(sync: rules::sync::Sync, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .mt(S10)
        .gap(S8)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .child(
            icon(&icons::TRIANGLE_ALERT, 14., p.warn)
                .mt(S2)
                .a11y_hidden(),
        )
        .child(
            rune::text(sync.words())
                .font(TEXT)
                .color(p.ink)
                .spans(vec![
                    rune::Span::new(0, sync.lead().len()).weight(crate::ui::SEMIBOLD),
                ])
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

/// The quiet line before any limit is set.
fn none_set(p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .mt(S12)
        .gap(S10)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(icon(&icons::INFO, 14., p.ink_3).mt(S2).a11y_hidden())
        .child(
            styled(rules::BUDGETS_NONE_SET, TEXT, p.ink_2)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

/// A section's title over its card.
fn heading(words: &str, p: &Palette) -> El {
    row().w_full().min_w(0.).pt(S24).pb(S8).child(
        styled(words, HEADING, p.ink)
            .role("heading")
            .min_w(0.)
            .shrink()
            .wrap(),
    )
}

/// A section's title, with the two periods named over their columns where
/// a row's amounts sit beside its name.
fn columns(words: &str, lay: Layout, p: &Palette) -> El {
    if lay.wrapped {
        return heading(words, p);
    }
    let label = |words: &str| {
        row()
            .w(lay.amount)
            .justify_end()
            .child(styled(words, LABEL, p.page_note).nowrap())
    };
    row()
        .w_full()
        .min_w(0.)
        .pt(S24)
        .pb(S8)
        .px(lay.pad)
        .gap(lay.gap)
        .items_baseline()
        .child(
            el().grow(1.)
                .min_w(0.)
                .shrink()
                .ml(-lay.pad)
                .child(styled(words, HEADING, p.ink).role("heading").wrap()),
        )
        .child(label(rules::TODAY))
        .child(label(rules::THIS_MONTH))
        .child(el().w(lay.action))
}

/// One row's piece of the white card its section draws: the card's
/// rounded top on its first row and foot on its last, with a hairline over
/// every other row. The rows of a section are lines of the one list, so
/// each draws its own piece.
pub(super) fn card_piece(child: El, edge: Edge, p: &Palette) -> El {
    let top = if edge.first { RADIUS_PANEL } else { 0. };
    let foot = if edge.last { RADIUS_PANEL } else { 0. };
    let corners = [top, top, foot, foot];
    col()
        .w_full()
        .min_w(0.)
        .fill(p.raised)
        .border_sides(
            [
                if edge.first { 1. } else { 0. },
                1.,
                if edge.last { 1. } else { 0. },
                1.,
            ],
            p.rule,
        )
        .border_layout()
        .corners(corners)
        .clip_corners(corners)
        .children((!edge.first).then(|| el().w_full().h(1.).fill(p.rule)))
        .child(child)
}

/// A row: its name and what is under it, then its two amounts and its
/// action column, side by side, or where the pane is narrow, the amounts
/// and action under the name, each amount with its period's name.
fn line_up(lay: Layout, names: El, cells: [El; 2], action: El) -> El {
    if lay.wrapped {
        return col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .px(lay.pad)
            .py(S10)
            .child(names)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .gaps(S8, lay.gap)
                    .pl(LEAD + S10)
                    .children(cells)
                    .child(action),
            );
    }
    row()
        .w_full()
        .min_w(0.)
        .gap(lay.gap)
        .px(lay.pad)
        .py(S10)
        .center_y()
        .child(names.grow(1.).shrink())
        .child(
            row()
                .gap(lay.gap)
                .items_baseline()
                .children(cells)
                .child(action),
        )
}

/// An amount's column: the amount at its right edge, over a bar when it
/// has one; in the narrow layout led by the period's name. `key` names
/// the column's bar.
fn amount_column(
    lay: Layout,
    label: &str,
    words: El,
    bar: Option<(Bar, String)>,
    p: &Palette,
) -> El {
    col()
        .w(lay.amount)
        .gap(S6)
        .items_end()
        .a11y_hidden()
        .children(lay.wrapped.then(|| styled(label, META, p.ink_3)))
        .child(words)
        .children(bar.map(|(bar, key)| meter(bar, key, p)))
}

/// How full a limit is: green, amber from four fifths, red once reached.
/// The fill is the share spent, so nothing spent leaves the track empty.
pub(super) fn meter(bar: Bar, key: String, p: &Palette) -> El {
    let tint = match bar.tone {
        Tone::Room => p.bar_ok,
        Tone::Near => p.bar_part,
        Tone::Reached => p.bar_bad,
    };
    let part = bar.part.min(1.);
    el().key(format!("{key}-bar"))
        .w_full()
        .h(S4)
        .radius(pill(S4))
        .fill(p.sheet_3)
        .children((part > 0.).then(|| {
            el().key(format!("{key}-fill"))
                .w_frac(part)
                .h_full()
                .radius(pill(S4))
                .fill(tint)
        }))
}

/// One period of a limited row: what was spent and its limit. `key` names
/// the period's bar.
fn cell(at: &Cell, label: &str, key: String, lay: Layout, p: &Palette) -> El {
    let words = if at.waiting {
        waiting_amount(p)
    } else {
        match at.spent {
            Spent::Unavailable => styled("\u{2014}", BODY, p.page_note),
            // Quiet, as the limit beside an amount spent is: the strong
            // figure in this column is always money spent.
            Spent::LimitOnly => styled(at.words(), TEXT, p.ink_3).nowrap(),
            Spent::Cents(spent) => {
                let of = match at.limit {
                    Some(limit) => format!("of {}", money::dollars(limit)),
                    None => "no limit".into(),
                };
                // Keep the figures together when they fit. Otherwise put
                // the limit below the amount, clear of the next period.
                row()
                    .w_full()
                    .flex_wrap()
                    .justify_end()
                    .gaps(S2, S4)
                    .items_baseline()
                    .child(
                        styled(
                            money::dollars(spent),
                            TITLE,
                            if at.reached { p.danger } else { p.ink },
                        )
                        .nowrap(),
                    )
                    .child(styled(of, TEXT, p.ink_3).nowrap())
            }
        }
    };
    amount_column(
        lay,
        label,
        words,
        at.bar.filter(|_| !at.waiting).map(|bar| (bar, key)),
        p,
    )
}

fn waiting_amount(p: &Palette) -> El {
    styled("\u{2026}", TEXT, p.ink_3).nowrap()
}

pub(super) fn tag(words: &str, ink: Color, fill: Color, rule: Color) -> El {
    row()
        .h(CONTROL_CHIP)
        .px(S6)
        .center_y()
        .radius(pill(CONTROL_CHIP))
        .fill(fill)
        .border(1., rule)
        .border_layout()
        .child(styled(words, LABEL, ink).nowrap())
}

/// A row's lead: an Alfonso's avatar, a provider's mark, or an icon.
fn lead(s: &App, data: &Row) -> El {
    let p = &s.palette;
    let face = match &data.scope {
        Scope::Alfonso(id) => {
            if let Some(agent) = s.model.agent(id) {
                return el().size(LEAD, LEAD).center().child(avatar(s, agent, LEAD));
            }
            icon(&icons::USER, 15., p.ink_3)
        }
        Scope::Overall => icon(&icons::WALLET, 15., p.ink_3),
        Scope::EveryAlfonso => icon(&icons::USERS, 15., p.ink_3),
        Scope::Project(_) => icon(&icons::FOLDER, 15., p.ink_3),
        Scope::SignIn(_) => match data
            .provider
            .as_deref()
            .and_then(crate::provider_marks::mark)
        {
            Some(glyph) => icon(glyph, 17., p.ink),
            None => icon(&icons::KEY_ROUND, 15., p.ink_3),
        },
    };
    el().size(LEAD, LEAD).center().a11y_hidden().child(face)
}

/// A row's mark and spoken amounts must come from the same two periods
/// as its visible amounts, including when a local override changes scope.
pub(super) struct Column {
    pub(super) view: El,
    pub(super) words: String,
    pub(super) reached: bool,
}

impl Column {
    pub(super) fn new(at: &Cell, label: &str, key: String, lay: Layout, p: &Palette) -> Self {
        Self {
            view: cell(at, label, key, lay, p),
            words: at.words(),
            reached: at.reached,
        }
    }
}

fn spoken(data: &Row, mark: Option<Mark>, about: Option<&str>, day: &str, month: &str) -> String {
    let mut words = data.name.clone();
    match mark {
        Some(Mark::AtItsLimit) => words.push_str(&format!(", {}", rules::AT_ITS_LIMIT)),
        Some(Mark::AsksFirst) => words.push_str(&format!(", {}", rules::ASKS_FIRST)),
        None => {}
    }
    if let Some(about) = about {
        words.push_str(&format!(", {about}"));
    }
    words.push_str(&format!(
        ". {}: {day}. {}: {month}.",
        rules::TODAY,
        rules::THIS_MONTH
    ));
    if let Some(without) = &data.without {
        words.push_str(&format!(" {without}"));
    }
    words
}

/// A limit's row: its name with At its limit or Asks you first beside it,
/// its description, its two periods and Edit budget. Open in window
/// `window`, its fields follow under it. `key` is the row's line, which
/// names its bars.
fn limited(s: &App, window: WindowId, pane: u64, data: &Row, lay: Layout, key: &str) -> El {
    let p = &s.palette;
    let shared = budget_shared::selected(s, window, pane);
    let [day, month] = if shared && budget_shared::supports_scope(&data.scope) {
        budget_shared::columns(s, data, lay, key)
    } else {
        [
            Column::new(&data.day, rules::TODAY, format!("{key}-day"), lay, p),
            Column::new(
                &data.month,
                rules::THIS_MONTH,
                format!("{key}-month"),
                lay,
                p,
            ),
        ]
    };
    let mark = data.mark.filter(|_| day.reached || month.reached);
    // An entry of this computer's own list says what the shared one holds
    // where they differ.
    let detail = super::budget_named::about_detail(s, data);
    let with_detail = |about: Option<&str>| match (about, detail.as_deref()) {
        (Some(about), Some(detail)) => Some(format!("{about} \u{b7} {detail}")),
        (about, detail) => about.or(detail).map(str::to_owned),
    };
    let names = row()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(lead(s, data))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    row()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(
                            styled(&data.name, TITLE, p.ink)
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .children(mark.map(|mark| {
                            match mark {
                                Mark::AsksFirst => {
                                    tag(rules::ASKS_FIRST, p.ask_ink, p.ask_wash, p.ask_rule)
                                }
                                Mark::AtItsLimit => {
                                    tag(rules::AT_ITS_LIMIT, p.danger, p.raised, p.danger)
                                }
                            }
                            .key(format!("{key}-mark"))
                        })),
                )
                .children(
                    with_detail(data.visible_about())
                        .map(|about| styled(about, TEXT, p.ink_3).min_w(0.).shrink().truncate()),
                )
                .children(
                    data.without
                        .as_deref()
                        .map(|words| styled(words, TEXT, p.ink_3).min_w(0.).wrap()),
                )
                .children(
                    (!shared)
                        .then(|| budget_draw::open_elsewhere(s, window, data))
                        .flatten()
                        .map(|why| why.key(format!("{key}-elsewhere"))),
                )
                .children(budget_shared::exception(
                    s,
                    window,
                    pane,
                    &data.scope,
                    shared,
                )),
        );
    let held = (!shared)
        .then(|| budget_edit::buffer(s, window, &data.scope))
        .flatten();
    // The action column keeps its place while the row is open: only Edit
    // budget comes and goes.
    let action = row().w(lay.action).justify_end().children(if shared {
        budget_shared::edit_button(s, window, pane, &data.scope)
    } else {
        held.is_none()
            .then(|| budget_draw::edit_button(s, window, pane, data))
    });
    let summary = line_up(lay, names, [day.view, month.view], action)
        .role("text")
        .focusable(!shared && budget_shared::has_override(s, &data.scope))
        .tab_index(-1)
        .label(spoken(
            data,
            mark,
            with_detail(data.about.as_deref()).as_deref(),
            &day.words,
            &month.words,
        ))
        .key(format!("{key}-summary"));
    // The row keeps one shape, open or not, so its parts keep who they are
    // as the editor comes and goes.
    let fields = if shared {
        budget_shared::fields(s, window, pane, &data.scope, lay)
    } else {
        held.map(|held| {
            budget_draw::fields(s, window, pane, data, &held, lay).key(format!("{key}-fields"))
        })
    };
    let open = fields.is_some();
    let credit =
        alfonso_core::analytics::credit::periods(data.day.paid_extras, data.month.paid_extras);
    let body = col()
        .w_full()
        .min_w(0.)
        .child(summary)
        .children(credit.map(|words| {
            col()
                .w_full()
                .min_w(0.)
                .pl(lay.pad + LEAD + S10)
                .pr(lay.pad)
                .pb(S10)
                .child(
                    styled(words.clone(), META, p.ink_3)
                        .wrap()
                        .min_w(0.)
                        .role("label")
                        .label(words),
                )
        }))
        .children(fields);
    if open { body.fill(p.picked_wash) } else { body }
}

/// One computer's amount for a period: its report's three parts added up,
/// or a dash, which is not a zero.
fn computer_cell(amount: &Amount, label: &str, lay: Layout, p: &Palette) -> El {
    let words = match (amount, amount.report()) {
        (Amount::Waiting, _) => waiting_amount(p),
        (_, Some(report)) => styled(money::of_nanos(report.counted_nanos()), TITLE, p.ink).nowrap(),
        (_, None) => styled("\u{2014}", BODY, p.page_note),
    };
    amount_column(lay, label, words, None, p)
}

/// What a screen reader says for one computer's period.
fn computer_words(amount: &Amount) -> String {
    match (amount, amount.report()) {
        (Amount::Waiting, _) => rules::WAITING.into(),
        (_, Some(report)) => money::of_nanos(report.counted_nanos()),
        (_, None) => "no amount".into(),
    }
}

/// A computer's row in window `window`: its name, its report's time and
/// any data-gap note under it, its two amounts, and Details where a period
/// has a report. Whether its Details are open is the window's own, kept
/// by the computer's id, so it holds while the line is built again.
fn computer(s: &App, window: WindowId, pane: u64, machine: &Machine, lay: Layout) -> El {
    let p = &s.palette;
    let report = machine.report_words(s.model.now, s.zone());
    let notes = machine.notes();
    let id = machine.id.clone();
    let open = id.as_ref().is_some_and(|id| {
        s.windows
            .get(window)
            .panes
            .budgets
            .open
            .contains(&(pane, id.clone()))
    }) && machine.details();
    let names = col()
        .min_w(0.)
        .gap(S2)
        .child(
            styled(&machine.name, TITLE, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(
            report
                .clone()
                .map(|words| styled(words, TEXT, p.ink_3).min_w(0.).wrap()),
        )
        .children(
            notes
                .iter()
                .map(|words| styled(*words, TEXT, p.page_warning).min_w(0.).wrap()),
        );
    let action = match id.clone().filter(|_| machine.details()) {
        Some(id) => {
            let label = format!("{} {}", computers::DETAILS, machine.name);
            let glyph = if open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            };
            let ink = p.link_ink;
            row().w(lay.action).justify_end().child(
                rune_kit::Button::new(computers::DETAILS)
                    .variant(rune_kit::ButtonVariant::Ghost)
                    .control_size(rune_kit::ControlSize::Small)
                    .label_with(move |_, _| {
                        row()
                            .gap(S4)
                            .center_y()
                            .child(styled(computers::DETAILS, LABEL, ink))
                            .child(icon(glyph, 14., ink))
                    })
                    .on_press({
                        let id = id.clone();
                        move |s: &mut App, tx: &mut Tx| {
                            let views = &mut s.windows.get_mut(tx.window_key()).panes.budgets;
                            let key = (pane, id.clone());
                            if !views.open.remove(&key) {
                                views.open.insert(key);
                            }
                        }
                    })
                    .build(&s.kit)
                    .key(details_key(pane, &id))
                    .label(label)
                    .expanded(open),
            )
        }
        None => el().w(lay.action),
    };
    let mut spoken = format!(
        "{}. {}: {}. {}: {}.",
        machine.name,
        rules::TODAY,
        computer_words(&machine.day),
        rules::THIS_MONTH,
        computer_words(&machine.month)
    );
    for words in report
        .iter()
        .map(String::as_str)
        .chain(notes.iter().copied())
    {
        spoken.push(' ');
        spoken.push_str(words);
    }
    let head = line_up(
        lay,
        names,
        [
            computer_cell(&machine.day, rules::TODAY, lay, p),
            computer_cell(&machine.month, rules::THIS_MONTH, lay, p),
        ],
        action,
    );
    let summary = row()
        .key("summary")
        .w_full()
        .min_w(0.)
        .role("text")
        .label(spoken)
        .child(head);
    // The row and its Details are one column, open or closed, so the row
    // keeps its elements, and the Details control its focus, when they open.
    let details = open.then(|| {
        col()
            .key("details")
            .w_full()
            .min_w(0.)
            .children(
                [
                    (computers::CHARGED, part(machine, |r| r.priced_nanos)),
                    (computers::HELD, part(machine, |r| r.held_nanos)),
                    (computers::ESTIMATED, part(machine, |r| r.estimated_nanos)),
                ]
                .map(|(title, [day, month])| detail_line(title, [day, month], lay, p)),
            )
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .px(lay.pad)
                    .pt(S6)
                    .pb(S12)
                    .child(caption(computers::DETAILS_NOTE, p)),
            )
    });
    let whole = col().w_full().min_w(0.).child(summary).children(details);
    if open { whole.fill(p.sheet_2) } else { whole }
}

/// The key of a computer's Details control in `pane`.
pub(super) fn details_key(pane: u64, id: &str) -> String {
    format!("analytics-{pane}-details-{id}")
}

/// One part of a computer's report in each period, none where the period
/// has no report.
fn part(
    machine: &Machine,
    of: impl Fn(&alfonso_core::wire::spend_limits::Report) -> u64,
) -> [Option<u64>; 2] {
    [&machine.day, &machine.month].map(|amount| amount.report().map(&of))
}

/// One line of a computer's Details: a part's name and its amounts.
fn detail_line(title: &str, amounts: [Option<u64>; 2], lay: Layout, p: &Palette) -> El {
    let spoken = |at: Option<u64>| at.map_or_else(|| "no amount".into(), money::of_nanos);
    let value = |at: Option<u64>, label: &str| {
        let words = match at {
            Some(nanos) => styled(money::of_nanos(nanos), TEXT, p.ink).nowrap(),
            None => styled("\u{2014}", TEXT, p.page_note),
        };
        amount_column(lay, label, words, None, p)
    };
    line_up(
        lay,
        row()
            .min_w(0.)
            .pl(S12)
            .child(styled(title, TEXT, p.ink_3).min_w(0.).shrink().truncate()),
        [
            value(amounts[0], rules::TODAY),
            value(amounts[1], rules::THIS_MONTH),
        ],
        el().w(lay.action),
    )
    .role("text")
    .label(format!(
        "{title}. {}: {}. {}: {}.",
        rules::TODAY,
        spoken(amounts[0]),
        rules::THIS_MONTH,
        spoken(amounts[1])
    ))
}

/// A press that a pointer or Return makes alike, on a control the keyboard
/// reaches.
pub(super) fn pressable(face: El, key: String, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let press = std::rc::Rc::new(press);
    let pointer = press.clone();
    face.key(key.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| pointer(s, tx))
        .on_key(move |s: &mut App, event, tx| {
            if tx.focused() != Some(&key)
                || event.key != Key::Enter
                || event.mods != Mods::default()
            {
                return false;
            }
            if !tx.key_repeat() {
                press(s, tx);
            }
            true
        })
}

/// The key of the link to the Usage page in `pane`.
pub(super) fn usage_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets-usage-link")
}

/// The pointer to the Usage page, where subscriptions' limits are.
fn usage_link(pane: u64, p: &Palette) -> El {
    let [before, link, after] = rules::SUBSCRIPTIONS_SEE;
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .pt(S12)
        .child(styled(before, TEXT, p.ink_3))
        .child(
            pressable(
                styled(link, LABEL, p.link_ink).role("link").label(link),
                usage_key(pane),
                |s, tx| s.press_view(USAGE_PLACE, tx),
            )
            .radius(RADIUS_CARD),
        )
        .child(styled(after, TEXT, p.ink_3))
}

/// A time a limit turned work away, with the card still waiting on the
/// person when there is one. `at` counts from the newest.
fn reached(s: &App, pane: u64, crossing: &Crossing, at: usize) -> El {
    let p = &s.palette;
    let open = crossing.card.clone().map(|id| {
        action::button(
            &s.palette,
            rules::OPEN_CARD,
            Weight::Plain,
            Size::Compact,
            true,
        )
        .on_press(move |s: &mut App, tx: &mut Tx| crate::panes::settings::open_card(s, &id, tx))
        .key(format!("{}-open-card-{at}", list_key(pane)))
    });
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S16)
        .py(S10)
        .center_y()
        .child(icon(&icons::CIRCLE_PAUSE, 15., p.ink_3).a11y_hidden())
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .role("text")
                .label(format!("{} {}", crossing.what, crossing.when))
                .child(styled(&crossing.what, BODY, p.ink).min_w(0.).wrap())
                .child(caption(&crossing.when, p)),
        )
        .children(open)
}
