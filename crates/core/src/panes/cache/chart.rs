use super::{
    Fared, Step, ago_phrase, approx_words, fared, hit_short, percent, plural, reduction_at, tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheRep {
    /// One line: caption, hit rate and busts, then up to three rows of squares.
    Strip,
    /// The totals on one line, then rows of squares filling the rest.
    Card,
    /// A compact chart, totals and an expandable table of turns.
    Full,
}

const CARD_ROWS: usize = 4;
const SQUARE_MAX: f32 = 12.;

impl CacheRep {
    /// The pane's header, figures and padding use `card_around` points.
    pub fn for_size(_w: f32, h: f32, card_around: f32, square_gap: f32) -> Self {
        if h < 92. {
            Self::Strip
        } else if h <= card_height(card_around, square_gap) {
            Self::Card
        } else {
            Self::Full
        }
    }
}

/// The height at which the card fits four full-size rows and their gaps.
fn card_height(card_around: f32, gap: f32) -> f32 {
    card_around + CARD_ROWS as f32 * SQUARE_MAX + (CARD_ROWS - 1) as f32 * gap
}

/// A grid of squares: the first step shown, the rows drawn, the squares in
/// a full row, and each square's side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub first: usize,
    pub rows: usize,
    pub cols: usize,
    pub side: f32,
}

impl Grid {
    pub fn strip(count: usize, width: f32, height: f32, gap: f32) -> Self {
        Self::fit(count, width, height, gap, 3)
    }

    pub fn card(count: usize, width: f32, height: f32, gap: f32) -> Self {
        Self::fit(count, width, height, gap, CARD_ROWS)
    }

    fn fit(count: usize, width: f32, height: f32, gap: f32, rows: usize) -> Self {
        let (fit, cols, side) =
            square_fit(width.max(0.), height.max(0.), gap, (7., SQUARE_MAX), rows);
        let (first, rows) = grid_window(count, fit, cols);
        Self {
            first,
            rows,
            cols,
            side,
        }
    }

    pub fn ranges(self, count: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
        (0..self.rows).map(move |row| {
            let from = self.first + row * self.cols;
            from..(from + self.cols).min(count)
        })
    }
}

/// How many rows and columns fit, and each square's whole-point side.
fn square_fit(
    width: f32,
    height: f32,
    gap: f32,
    (min, max): (f32, f32),
    rows: usize,
) -> (usize, usize, f32) {
    let fit = (((height + gap) / (min + gap)).floor() as usize).clamp(1, rows.max(1));
    let side = ((height + gap) / fit as f32 - gap).floor().clamp(min, max);
    let cols = (((width + gap) / (side + gap)).floor() as usize).max(1);
    (fit, cols, side)
}

/// Shows the newest steps in reading order, so the newest step always ends
/// the last row. Fewer steps take only the rows they need, the last one partly
/// filled.
fn grid_window(count: usize, rows: usize, cols: usize) -> (usize, usize) {
    let cols = cols.max(1);
    let shown = count.min(rows.max(1) * cols);
    (count - shown, shown.div_ceil(cols))
}

#[derive(Clone, Copy)]
pub struct Zoom(pub u8);

impl Default for Zoom {
    fn default() -> Self {
        Self(3)
    }
}

impl Zoom {
    pub fn change(&mut self, inward: bool) {
        self.0 = if inward {
            self.0.saturating_add(1).min(10)
        } else {
            self.0.saturating_sub(1).max(1)
        };
    }

    /// The first visible step, each bar's width, and the gap between bars.
    pub fn fit(self, count: usize, width: f32, bar_gap: f32) -> (usize, f32, f32) {
        let min = self.0 as f32;
        let gap = (min - 1.).min(bar_gap);
        let (shown, each) = bar_fit(count, width.max(0.), gap, min, 10.);
        (count - shown, each, gap)
    }

    /// How many bars `width` has room for.
    pub fn room(self, width: f32, bar_gap: f32) -> usize {
        let min = self.0 as f32;
        let gap = (min - 1.).min(bar_gap);
        bar_fit(usize::MAX, width.max(0.), gap, min, 10.).0
    }
}

/// How many bars of at least `min` points fit in `width`, and how wide each
/// is, capped at `max` so a few steps don't become slabs.
pub fn bar_fit(count: usize, width: f32, gap: f32, min: f32, max: f32) -> (usize, f32) {
    let fit = (((width + gap) / (min + gap)).floor() as usize).clamp(1, count.max(1));
    let shown = count.min(fit);
    let each = ((width + gap) / shown as f32 - gap).floor().clamp(min, max);
    (shown, each)
}

/// Totals over the steps drawn. Steps whose health cannot be judged count
/// toward new tokens but not toward the hit rate.
pub struct Totals {
    hit: Option<f64>,
    cached: f64,
    written: f64,
    busts: usize,
    /// Each total above that is built on an estimated count.
    hit_estimated: bool,
    cached_estimated: bool,
    written_estimated: bool,
}

/// Adds up `counts` from a positive zero. An empty `f64` sum is -0, which
/// reads "-0 tokens".
fn sum(counts: impl Iterator<Item = u64>) -> f64 {
    counts.fold(0., |sum, n| sum + n as f64)
}

pub fn totals(recent: &[Step]) -> Totals {
    let judged = recent.iter().filter(|s| s.share().is_some());
    let prompt = sum(judged.clone().map(|s| s.prompt));
    let cached = sum(judged.clone().map(|s| s.cached.unwrap_or(0)));
    Totals {
        hit: (prompt > 0.).then(|| cached / prompt),
        cached,
        written: sum(recent.iter().map(Step::new_tokens)),
        busts: recent.iter().filter(|s| s.bust).count(),
        hit_estimated: judged.clone().any(Step::share_estimated),
        cached_estimated: judged.clone().any(|s| s.cached_estimated),
        written_estimated: recent.iter().any(Step::new_estimated),
    }
}

pub struct Figures {
    pub hit: String,
    pub hit_label: &'static str,
    pub busts: String,
    pub bust_label: &'static str,
    pub warn: bool,
    /// Which steps the figures are about.
    pub range: String,
    pub detail: String,
}

impl Figures {
    /// Measure with the longer bust label when reserving room for the line.
    pub const MEASURE_LABELS: &'static str = "from cache busts";
}

impl Totals {
    pub fn strip(&self) -> (String, Option<String>) {
        (
            hit_short(self.hit, self.hit_estimated),
            (self.busts > 0).then(|| plural(self.busts, "bust")),
        )
    }

    /// The figures of the steps `range` names.
    pub fn figures(&self, range: String) -> Figures {
        // Keep the line short; its tooltip carries the token counts.
        let detail = format!(
            "{range}: {} tokens from cache, {} new",
            approx_words(self.cached_estimated, tokens(self.cached)),
            approx_words(self.written_estimated, tokens(self.written)),
        );
        Figures {
            hit: hit_short(self.hit, self.hit_estimated),
            hit_label: "from cache",
            busts: self.busts.to_string(),
            bust_label: if self.busts == 1 { "bust" } else { "busts" },
            warn: self.busts > 0,
            range,
            detail,
        }
    }
}

/// How bars measure a step's prompt: against the context window when known,
/// or else against the largest prompt shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    Window(u64),
    Largest(u64),
}

impl Scale {
    pub fn of(visible: &[Step], window: Option<u64>) -> Self {
        match window {
            Some(window) => Self::Window(window),
            None => Self::Largest(visible.iter().map(|s| s.prompt).max().unwrap_or(1)),
        }
    }
}

fn bar_height(prompt: u64, room: f32, scale: Scale) -> f32 {
    match scale {
        // At least a sliver, so a small prompt's bar can still be picked. A
        // prompt over the window reaches the top, including steps on a larger model.
        Scale::Window(window) => (room * (prompt as f32 / window.max(1) as f32).min(1.)).max(2.),
        Scale::Largest(largest) => (room * prompt as f32 / largest.max(1) as f32).max(2.),
    }
}

pub struct BarMark {
    pub height: f32,
    pub cached_height: f32,
    pub fare: Fared,
    pub reduced: Option<u64>,
}

pub fn bar_mark(steps: &[Step], at: usize, room: f32, scale: Scale) -> BarMark {
    let step = &steps[at];
    let height = bar_height(step.prompt, room, scale);
    BarMark {
        height,
        cached_height: height * step.share().unwrap_or(0.) as f32,
        fare: fared(step),
        reduced: reduction_at(steps, at),
    }
}

/// Where Magic Context's threshold sits, as a share of the bars' room: only
/// when bars measure the window and the threshold lies inside it.
pub fn threshold_at(scale: Scale, threshold: Option<(f64, u64)>) -> Option<f32> {
    let (Scale::Window(window), Some((_, tokens))) = (scale, threshold) else {
        return None;
    };
    (tokens > 0 && tokens < window).then(|| tokens as f32 / window as f32)
}

/// The three values the axis names, bottom to top: none, half and all.
fn axis_values(scale: Scale) -> [(u64, f32); 3] {
    let top = match scale {
        Scale::Window(window) | Scale::Largest(window) => window,
    };
    [(0, 0.), (top / 2, 0.5), (top, 1.)]
}

pub fn axis_labels(scale: Scale) -> [(String, f32); 3] {
    axis_values(scale).map(|(value, share)| {
        let words = if value == 0 {
            "0".into()
        } else {
            tokens(value as f64)
        };
        (words, share)
    })
}

pub fn time_range(shown: &[Step], now: i64) -> [String; 2] {
    [shown[0].at_ms, shown[shown.len() - 1].at_ms].map(|at| ago_phrase(now, at))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegendMark {
    Cached,
    Uncached,
    Part,
    Bust,
    Reduced,
    Threshold,
}

/// Every label the legend may show, for keeping room for them all: the
/// steps in sight decide which it does show, and what stands below the chart
/// must not move as they change.
pub fn legend_reserve(scale: Scale, threshold: Option<(f64, u64)>) -> Vec<String> {
    let mut labels: Vec<String> = [
        "Cached",
        "Uncached",
        "Partly cached",
        "Bust",
        "Context reduced",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    labels.extend(threshold_label(scale, threshold));
    labels
}

fn threshold_label(scale: Scale, threshold: Option<(f64, u64)>) -> Option<String> {
    let (share, _) = threshold.filter(|_| threshold_at(scale, threshold).is_some())?;
    Some(format!("Reduces at {}", percent(share / 100.)))
}

pub fn legend_labels(
    steps: &[Step],
    first: usize,
    scale: Scale,
    threshold: Option<(f64, u64)>,
) -> Vec<(LegendMark, String)> {
    use LegendMark::*;
    let mut labels = vec![(Cached, "Cached".into()), (Uncached, "Uncached".into())];
    if steps[first..].iter().any(|s| fared(s) == Fared::Part) {
        labels.push((Part, "Partly cached".into()));
    }
    labels.push((Bust, "Bust".into()));
    if (first..steps.len()).any(|at| reduction_at(steps, at).is_some()) {
        labels.push((Reduced, "Context reduced".into()));
    }
    labels.extend(threshold_label(scale, threshold).map(|words| (Threshold, words)));
    labels
}

/// Where the legend goes: beside the figures when both fit, otherwise
/// beneath them. `widths` includes the marker and text width per legend item.
pub struct FooterPlan {
    pub beside: bool,
    pub height: f32,
}

pub fn footer_plan(
    width: f32,
    widths: &[f32],
    figures_width: f32,
    indent: f32,
    gap: f32,
    figures_height: f32,
    line_height: f32,
) -> FooterPlan {
    let legend_width = widths.iter().sum::<f32>() + widths.len().saturating_sub(1) as f32 * gap;
    let beside = figures_width + legend_width + gap <= width;
    // Under the figures the legend shares their indent.
    let room = width - indent;
    let mut rows = 1;
    let mut used = 0.;
    for &item in widths {
        if used > 0. && used + gap + item > room {
            rows += 1;
            used = 0.;
        }
        used += if used == 0. { item } else { gap + item };
    }
    FooterPlan {
        beside,
        height: figures_height
            + if beside {
                0.
            } else {
                rows as f32 * line_height
            },
    }
}

/// The tallest the plot grows before giving spare height to the turns.
const MAX_PLOT: f32 = 180.;

/// How the full pane's body divides between the plot and its optional parts.
pub struct ChartLayout {
    pub plot: f32,
    pub block: f32,
    pub table: bool,
    pub legend: bool,
    pub time: bool,
    pub footer: f32,
}

impl ChartLayout {
    pub fn new(
        body: f32,
        footer: f32,
        figures: f32,
        time_height: f32,
        plot_padding: f32,
        table_min: f32,
    ) -> Self {
        let body = body.max(0.);
        // On the smallest full pane omit the legend first, then the time
        // range, rather than clipping the figures or shrinking the plot away.
        let legend = body >= 40. + time_height + plot_padding + footer;
        let footer = if legend { footer } else { figures };
        let time = body >= 40. + time_height + plot_padding + footer;
        let labels = if time { time_height } else { 0. } + plot_padding + footer;
        // At most half the body; keep an 80 pt plot when possible, then shrink
        // it only as far as 40 pt before hiding the turns.
        let plot = (body / 2. - labels)
            .clamp(80., MAX_PLOT)
            .min((body - labels).max(40.));
        let table = body - plot - labels >= table_min;
        // If the table doesn't fit, let the chart use its space.
        let plot = if table {
            plot
        } else {
            (body - labels).max(40.)
        };
        Self {
            plot,
            block: plot + labels,
            table,
            legend,
            time,
            footer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::cache::{Ledger, hit_words, tests::step};

    /// The recorded feed's every session read as one Alfonso's steps: its
    /// hit rate counts only the steps whose cache health was judged, so a
    /// session's first step and a step with no cache read stay out of it.
    #[test]
    fn cold_starts_and_unknowns_stay_out_of_the_hit_rate() {
        use crate::panes::cache::{agent_steps, tests::turns_of};
        use crate::wire::steps::{Event, Steps};

        let mut reply: cortexkit_usage_steps::ReadReply =
            serde_json::from_str(fixture!("usage-steps-v1/reply-page.json")).unwrap();
        reply.next = None;
        let mut feed = Steps::default();
        let summary = feed.apply(Event::Reply(reply)).unwrap();
        let steps: Vec<Step> = summary
            .sessions
            .iter()
            .flat_map(|session| agent_steps(&turns_of(session), &Default::default()))
            .collect();
        assert_eq!(steps.len(), 7, "the step sent twice counts once");
        // Judged steps: the runner's stable and bust steps, the opencode
        // stable step, the codex warning and the gemini full bust.
        let judged: [(u64, u64); 5] = [
            (52_300, 50_000),
            (183_000, 181_000),
            (34_000, 30_000),
            (23_200, 16_000),
            (41_000, 0),
        ];
        let expected = judged.iter().map(|j| j.1).sum::<u64>() as f64
            / judged.iter().map(|j| j.0).sum::<u64>() as f64;
        let totals = totals(&steps);
        assert!((totals.hit.unwrap() - expected).abs() < 1e-9);
        assert_eq!(totals.busts, 2, "the bust and the full bust");
    }

    #[test]
    fn cache_zoom_changes_step_and_turn_coverage_within_its_bounds() {
        let steps: Vec<_> = (1..=500).map(|n| step(n, None, 100, 90)).collect();
        let mut zoom = Zoom::default();
        assert_eq!(zoom.fit(100, 83., 2.), (83, 3., 2.));
        let turns = |steps: &[Step]| Ledger::sample(steps.to_vec()).turns();
        let (first, _, _) = zoom.fit(steps.len(), 200., 2.);
        zoom.change(true);
        let (closer, _, _) = zoom.fit(steps.len(), 200., 2.);
        assert!(closer > first);
        assert!(turns(&steps[closer..]) < turns(&steps[first..]));
        zoom.change(false);
        zoom.change(false);
        let (farther, _, _) = zoom.fit(steps.len(), 200., 2.);
        assert!(farther < first);
        for _ in 0..30 {
            zoom.change(false);
        }
        assert_eq!(zoom.0, 1);
        let (widest, each, gap) = zoom.fit(steps.len(), 200., 2.);
        assert_eq!((steps.len() - widest, each, gap), (200, 1., 0.));
        assert_eq!(turns(&steps[widest..]), 200);
        assert_eq!(zoom.fit(100, 83., 2.), (17, 1., 0.));
        for _ in 0..30 {
            zoom.change(true);
        }
        assert_eq!(zoom.0, 10);
        assert_eq!(zoom.fit(steps.len(), 200., 2.).1, 10.);
        assert_eq!(zoom.fit(2, 200., 2.).0, 0);
        assert_eq!(zoom.fit(0, 200., 2.).0, 0);
        assert_eq!(zoom.fit(100, 83., 2.), (93, 10., 2.));
    }

    #[test]
    fn cache_chart_labels_figures_and_legend_share_at_most_half_a_tall_body() {
        let layout =
            |height, footer| ChartLayout::new(height - 32. - 14., footer, 22., 18., 22., 72.);
        for footer in [26., 46., 86.] {
            for height in [700., 1800., 3000.] {
                let plan = layout(height, footer);
                assert!(plan.block <= (height - 32. - 14.) / 2.);
                assert_eq!(plan.block, plan.plot + 18. + 10. + 12. + footer);
                assert!(plan.plot <= MAX_PLOT);
                assert!(plan.plot >= 80.);
                assert!(plan.table && plan.legend && plan.time);
            }
            let cramped = layout(130., footer);
            assert!(!cramped.table);
            // Without the turns the chart fills the pane: nothing is left empty.
            assert_eq!(cramped.block, 84.);
            let body = 80. + 18. + 10. + 12. + footer + 72.;
            assert!(layout(body + 32. + 14., footer).table);
            let short = layout(body - 10. + 32. + 14., footer);
            assert!(!short.table);
            assert_eq!(short.block, body - 10.);
            assert!(cramped.plot >= 40.);
            assert!(!cramped.legend);
            assert!(cramped.block <= 84.);
        }
        assert!(layout(500., 46.).plot < MAX_PLOT);
        assert_eq!(layout(1800., 46.).plot, MAX_PLOT);
        assert_eq!(layout(1800., 46.).block, layout(3000., 46.).block);
        let tall = layout(818., 42.);
        assert_eq!((tall.plot, tall.block), (180., 262.));
        assert!(tall.legend && tall.time && tall.table);
        let short = layout(130., 102.);
        assert_eq!(short.plot, 40.);
        assert!(!short.table && !short.legend && !short.time);
    }

    #[test]
    fn the_cache_picks_its_representation_from_its_own_size() {
        let rep = |w, h| CacheRep::for_size(w, h, 72., 3.);
        assert_eq!(rep(1200., 52.), CacheRep::Strip);
        assert_eq!(rep(100., 91.9), CacheRep::Strip);
        assert_eq!(rep(760., 92.), CacheRep::Card);
        assert_eq!(rep(900., 129.), CacheRep::Card);
        assert_eq!(rep(900., 129.1), CacheRep::Full);
        assert_eq!(rep(900., 130.), CacheRep::Full);
        assert_eq!(rep(180., 400.), CacheRep::Full);
        assert_eq!(rep(900., 400.), CacheRep::Full);
        assert_eq!(Grid::card(1000, 500. - 28., 129. - 72., 3.).rows, 4);
        // The fallback size while the pane has not been measured.
        assert_eq!(rep(520., 520.), CacheRep::Full);
    }

    #[test]
    fn each_row_of_squares_is_a_stretch_of_time_ending_at_the_newest() {
        assert_eq!(grid_window(10, 3, 4), (0, 3));
        assert_eq!(grid_window(12, 3, 4), (0, 3));
        assert_eq!(grid_window(13, 3, 4), (1, 3));
        assert_eq!(grid_window(15, 3, 4), (3, 3));
        assert_eq!(grid_window(3, 3, 4), (0, 1));
        assert_eq!(grid_window(0, 3, 4), (0, 0));
        let grid = Grid::strip(10, 42., 28., 3.);
        assert_eq!(grid.ranges(10).collect::<Vec<_>>(), [0..4, 4..8, 8..10]);
    }

    #[test]
    fn the_figures_count_the_busts_drawn_and_only_those() {
        let step = |n, cached, bust| Step {
            bust,
            ..step(n, None, 100, cached)
        };
        let steps = [step(1, 10, true), step(2, 95, false), step(3, 47, true)];
        let (first, _) = grid_window(steps.len(), 1, 2);
        assert_eq!(first, 1);
        let sums = totals(&steps[first..]);
        assert_eq!(sums.busts, 1);
        assert_eq!(sums.strip(), ("71.0%".into(), Some("1 bust".into())));
        let figures = sums.figures("Last 2 turns".into());
        assert!(figures.warn);
        assert_eq!(
            (
                figures.hit_label,
                figures.busts.as_str(),
                figures.bust_label
            ),
            ("from cache", "1", "bust")
        );
        assert_eq!(
            figures.detail,
            "Last 2 turns: 142 tokens from cache, 58 new"
        );
        assert!(totals(&steps[1..2]).strip().1.is_none());
    }

    #[test]
    fn unknown_health_counts_toward_new_tokens_but_not_hit_rate() {
        let steps = [
            step(1, None, 40_000, 36_000),
            step(2, None, 25_000, 25_000),
            step(3, None, 100, 89),
            Step {
                cached: None,
                ..step(4, None, 10_001, 0)
            },
        ];
        assert_eq!(
            steps.each_ref().map(fared),
            [Fared::Hit, Fared::Bust, Fared::Part, Fared::Unjudged]
        );
        let sums = totals(&steps[1..]);
        assert_eq!(
            (sums.cached, sums.written, sums.busts),
            (25_089., 10_012., 1)
        );
        assert_eq!(hit_words(sums.hit), "99.9%");
        assert_eq!(hit_words(totals(&steps[3..]).hit), "–");
        // With nothing judged the tokens from cache add up to a plain zero,
        // never the -0 an empty floating-point sum gives.
        assert_eq!(
            totals(&steps[3..]).figures("Last 1 step".into()).detail,
            "Last 1 step: 0 tokens from cache, 10k new"
        );
    }

    #[test]
    fn squares_take_up_to_their_rows_and_fill_the_width() {
        assert_eq!(square_fit(300., 28., 3., (7., 12.), 3), (3, 30, 7.));
        let (rows, _, side) = square_fit(300., 100., 3., (7., 12.), 4);
        assert_eq!(rows, 4);
        assert!(rows as f32 * side + (rows - 1) as f32 * 3. <= 100.);
        assert_eq!(square_fit(300., 2., 3., (7., 12.), 3).0, 1);
        assert_eq!(
            Grid::strip(100, 42., 28., 3.),
            Grid {
                first: 88,
                rows: 3,
                cols: 4,
                side: 7.
            }
        );
        assert_eq!(
            Grid::strip(100, 42., 42., 3.),
            Grid {
                first: 91,
                rows: 3,
                cols: 3,
                side: 12.
            }
        );
        assert_eq!(
            Grid::strip(100, 0., 0., 3.),
            Grid {
                first: 99,
                rows: 1,
                cols: 1,
                side: 7.
            }
        );
    }

    #[test]
    fn a_bar_is_as_tall_as_the_context_is_full() {
        let window = Scale::Window(872_000);
        assert_eq!(bar_height(436_000, 100., window), 50.);
        assert_eq!(bar_height(2_000_000, 100., window), 100.);
        assert_eq!(bar_height(10, 100., window), 2.);
        let largest = Scale::Largest(436_000);
        assert_eq!(bar_height(436_000, 100., largest), 100.);
        assert_eq!(bar_height(218_000, 100., largest), 50.);
        assert_eq!(bar_height(0, 100., largest), 2.);
        assert_eq!(bar_height(100, 80., Scale::Largest(200)), 40.);
        assert_eq!(bar_height(0, 80., Scale::Largest(200)), 2.);
        let steps = [step(1, None, 100, 90), step(2, None, 50, 25)];
        let mark = bar_mark(&steps, 1, 100., Scale::of(&steps, None));
        assert_eq!(
            (mark.height, mark.cached_height, mark.fare),
            (50., 25., Fared::Bust)
        );
        assert_eq!(Scale::of(&steps[1..], None), Scale::Largest(50));
    }

    #[test]
    fn the_axis_names_none_half_and_all_of_the_window() {
        assert_eq!(
            axis_values(Scale::Window(872_000)),
            [(0, 0.), (436_000, 0.5), (872_000, 1.)]
        );
        assert_eq!(
            axis_values(Scale::Largest(400)),
            [(0, 0.), (200, 0.5), (400, 1.)]
        );
        assert_eq!(
            axis_values(Scale::Largest(200)),
            [(0, 0.), (100, 0.5), (200, 1.)]
        );
        assert_eq!(
            axis_labels(Scale::Largest(2000)),
            [("0".into(), 0.), ("1k".into(), 0.5), ("2k".into(), 1.)]
        );
    }

    #[test]
    fn the_threshold_line_sits_at_its_share_of_the_window() {
        let window = Scale::Window(131_072);
        let at = threshold_at(window, Some((65., 85_196))).unwrap();
        assert!((at - 0.65).abs() < 0.001, "{at}");
        assert_eq!(threshold_at(window, None), None);
        assert_eq!(
            threshold_at(Scale::Largest(131_072), Some((65., 85_196))),
            None
        );
        assert_eq!(threshold_at(window, Some((100., 131_072))), None);
        assert_eq!(threshold_at(window, Some((0., 0))), None);
    }

    #[test]
    fn bars_fill_the_width_without_going_under_their_minimum() {
        assert_eq!(bar_fit(86, 1000., 2., 3., 8.), (86, 9_f32.min(8.)));
        let (shown, each) = bar_fit(86, 100., 2., 3., 8.);
        assert_eq!(shown, 20);
        assert!(each >= 3.);
        assert_eq!(bar_fit(0, 100., 2., 3., 8.).0, 0);
    }

    #[test]
    fn the_legend_sits_beside_or_wraps_below_the_figures() {
        let widths = [57., 72., 45., 118.];
        let footer = |w| footer_plan(w, &widths, 52. + 172., 52., 16., 22., 20.);
        assert!(footer(590.).beside);
        assert!(!footer(223.).beside);
        assert_eq!(footer(223.).height, 82.);
    }

    #[test]
    fn the_legend_counts_a_reduction_at_the_visible_edge() {
        let steps = [
            step(1, None, 40_000, 39_000),
            step(2, None, 25_000, 1000),
            step(3, None, 24_000, 1400),
        ];
        let marks = legend_labels(&steps, 1, Scale::Window(50_000), Some((80., 40_000)));
        assert_eq!(
            marks,
            [
                (LegendMark::Cached, "Cached".into()),
                (LegendMark::Uncached, "Uncached".into()),
                (LegendMark::Part, "Partly cached".into()),
                (LegendMark::Bust, "Bust".into()),
                (LegendMark::Reduced, "Context reduced".into()),
                (LegendMark::Threshold, "Reduces at 80%".into()),
            ]
        );
        let now = 8000;
        assert_eq!(
            time_range(&steps[1..], now),
            [ago_phrase(now, 2000), ago_phrase(now, 3000)]
        );
    }
}
