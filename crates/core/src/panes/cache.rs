//! The cache pane: how an Alfonso's prompt cache held, step by step.
//!
//! Chooses the visible steps, chart, figures, turns and selection. Front ends
//! supply the measured space, text widths and feed answers, and draw the plan.

mod chart;
mod ledger;
mod reads;
mod sight;
mod table;

pub use chart::*;
pub use ledger::{Folds, Ledger, Row, Rows};
pub use reads::{ReadDemand, ReadPlan};
pub use sight::{EdgeLine, Sight};
pub use table::*;

use std::collections::HashMap;

use crate::clock::Zone;
use crate::model::{Turn, ViewRef, ago_phrase, cache_percent, number, percent, tokens};
use crate::panes::empty::Empty;
use crate::wire::{
    Link,
    steps::{Bar, FeedState, approx_short, approx_words, history},
};

pub use crate::wire::steps::Fared;

/// Quick enough to read a bar's figures without flashing a card for every bar a sweep crosses.
pub const CHART_HELP_DELAY: f64 = 0.120;

const DASH: &str = "–";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Sample,
    Alfonso,
    /// A quick session: a chat with no Alfonso behind it.
    Session,
}

impl Subject {
    pub fn noun(self) -> &'static str {
        match self {
            Self::Sample => "Turn",
            Self::Alfonso | Self::Session => "Step",
        }
    }

    pub fn caption(self) -> &'static str {
        "Cache"
    }

    pub fn empty(self) -> &'static str {
        match self {
            Self::Sample => "No turns recorded yet.",
            Self::Alfonso => "No model steps recorded for this Fonso yet.",
            Self::Session => "No model steps recorded for this session yet.",
        }
    }

    /// What the pane says while it has no steps, with [`Self::empty`] as its
    /// one line. One Alfonso's words name it, as `name`; the design
    /// sample's pane stands for an Alfonso's and says the same. A quick
    /// session's say "this session".
    pub fn empty_look(self, name: &str) -> Empty {
        Empty::new(
            "No model steps yet",
            format!(
                "Each step {name}’s model takes shows here, with how much of its prompt came from the cache."
            ),
            self.empty(),
        )
    }
}

/// Why the cache has nothing to draw yet, if it has nothing.
pub fn not_yet(link: &Link, state: &FeedState) -> String {
    if let Some(reason) = link.no_link_reason() {
        return reason.to_owned();
    }
    match (link, state) {
        (Link::Connecting, _) => "Connecting to CortexKit.".into(),
        (_, FeedState::Refused(reason) | FeedState::Retrying(reason)) => reason.clone(),
        (_, FeedState::Reading) => "Reading the cache feed.".into(),
        (_, FeedState::Live) => {
            "No session on this computer made a model request in the last 24 hours.".into()
        }
    }
}

/// What an Alfonso's pane says with no steps where Astrocyte stores none of
/// its chat: only the feed's one-day window could have had some.
const ONLY_THE_LAST_DAY: &str = "No model steps in the last day.";

/// A live home with no visible bars is only empty once both reads answer.
/// `None` lets the pane draw its usual empty illustration.
pub fn alfonso_empty_notice(
    link: &Link,
    feed: &FeedState,
    has_history: bool,
    history: Option<&history::State>,
) -> Option<String> {
    if !link.is_connected() {
        return Some(not_yet(link, feed));
    }
    if matches!(history, Some(history::State::Reading)) {
        return Some(not_yet(link, &FeedState::Reading));
    }
    if *feed != FeedState::Live {
        return Some(not_yet(link, feed));
    }
    if !has_history {
        return Some(ONLY_THE_LAST_DAY.into());
    }
    match history {
        // This Spending Tracker keeps no history of Model Runner's chats.
        Some(history::State::Unsupported) => Some(ONLY_THE_LAST_DAY.into()),
        Some(history::State::Read(_)) => None,
        Some(history::State::Failed(reason)) => Some(reason.clone()),
        None | Some(history::State::Reading) => Some(not_yet(link, &FeedState::Reading)),
    }
}

/// What a quick session's pane says while the session itself can be read but
/// its cache can't be shown: which steps are its own isn't settled.
pub const UNAVAILABLE: &str = "Cache unavailable";

/// One step as the cache panes draw it, from either source.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// What picks it: a sample turn's number, or a live step's own number
    /// ([`Bar::id`](crate::wire::steps::Step::id)), which stays the same
    /// when older steps are read before it.
    pub number: u64,
    /// Its place in its chat, from 1, as a person reads it. None while how
    /// many steps came before the ones held isn't known.
    pub place: Option<u64>,
    pub run_id: Option<String>,
    pub at_ms: i64,
    pub prompt: u64,
    /// Tokens read from cache, or none when its cache health cannot be
    /// judged, such as a session's first step.
    pub cached: Option<u64>,
    /// It lost most or all of its cached prefix.
    pub bust: bool,
    /// What happened to its prefix, in words.
    pub prefix: String,
    /// The prompt includes a count the producer estimated, for a step that
    /// stopped before its provider reported its usage.
    pub prompt_estimated: bool,
    /// The tokens read from cache are the producer's estimate.
    pub cached_estimated: bool,
    pub service_tiers: crate::wire::steps::ServiceTiers,
}

impl Step {
    pub fn of_turn(turn: &Turn) -> Self {
        Self {
            number: turn.turn,
            place: None,
            run_id: turn.run_id.clone(),
            at_ms: turn.t,
            prompt: turn.input,
            cached: turn.cached,
            bust: turn.bust.is_some(),
            prefix: turn
                .bust
                .as_ref()
                .map_or_else(|| "Intact".to_string(), |b| b.cause.clone()),
            prompt_estimated: turn.prompt_estimated,
            cached_estimated: turn.cached_estimated,
            service_tiers: turn.service_tiers.clone(),
        }
    }

    pub fn of_bar(bar: &Bar) -> Self {
        Self::of_turn(&bar_turn(bar))
    }

    pub fn with_reason(mut self, reason: Option<&String>) -> Self {
        if let Some(reason) = reason {
            self.prefix.push_str(" · ");
            self.prefix.push_str(reason);
        }
        self
    }

    pub fn share(&self) -> Option<f64> {
        self.cached
            .filter(|_| self.prompt > 0)
            .map(|cached| cached as f64 / self.prompt as f64)
    }

    pub fn new_tokens(&self) -> u64 {
        self.prompt.saturating_sub(self.cached.unwrap_or(0))
    }

    /// The share read from cache is built on an estimated prompt or cache
    /// read.
    pub fn share_estimated(&self) -> bool {
        self.share().is_some() && (self.prompt_estimated || self.cached_estimated)
    }

    /// The new tokens, the prompt less its cache read, are built on an
    /// estimate.
    pub fn new_estimated(&self) -> bool {
        self.prompt_estimated || self.cached_estimated
    }
}

fn bar_turn(bar: &Bar) -> Turn {
    crate::live::cache_turn(bar, bar.harness(), bar.session())
}

/// The view whose rebuilding lost the step's prefix.
fn bar_view(bar: &Bar) -> Option<ViewRef> {
    bar.changed_view().map(|version| ViewRef {
        harness: bar.harness().to_owned(),
        session: bar.session().to_owned(),
        version,
    })
}

fn turn_view(turn: &Turn) -> Option<&ViewRef> {
    turn.bust.as_ref()?.view.as_ref()
}

pub fn turn_views(turns: &[Turn]) -> impl Iterator<Item = ViewRef> + '_ {
    turns.iter().filter_map(|turn| turn_view(turn).cloned())
}

pub fn agent_steps(turns: &[Turn], reasons: &HashMap<ViewRef, String>) -> Vec<Step> {
    turns
        .iter()
        .map(|turn| Step::of_turn(turn).with_reason(turn_view(turn).and_then(|v| reasons.get(v))))
        .collect()
}

/// The steps of a session read from its stored history alone, in time order.
/// A lost prefix is explained only as far as the history says: Magic Context
/// isn't asked why it rebuilt a view.
pub fn stored_steps(bars: &[Bar]) -> Vec<Step> {
    let mut steps: Vec<Step> = bars.iter().map(Step::of_bar).collect();
    steps.sort_by_key(|step| step.at_ms);
    steps
}

/// Groups the views whose rebuilds the pane shows by session, so that Magic
/// Context is asked why it rebuilt them in one read per session: each entry
/// is a session and the view versions to ask about. Whether a version was
/// already answered, and so needn't be asked again, is decided by the state
/// that keeps those answers (`wire::cache_why`), not here.
fn view_batches<'a>(
    views: impl IntoIterator<Item = &'a ViewRef>,
) -> HashMap<(&'a str, &'a str), Vec<u64>> {
    let mut by_session: HashMap<_, Vec<u64>> = HashMap::new();
    for view in views {
        by_session
            .entry((view.harness.as_str(), view.session.as_str()))
            .or_default()
            .push(view.version);
    }
    by_session
}

/// The context window a cache chart measures its bars against, and where in
/// it Magic Context starts reducing the context.
#[derive(Default)]
pub struct ChartWindow {
    pub tokens: Option<u64>,
    pub threshold: Option<(f64, u64)>,
}

impl ChartWindow {
    /// The window Magic Context reports for an Alfonso's session, with its
    /// threshold. With none reported, the chart measures its bars against
    /// the tallest prompt in sight and draws neither line.
    pub fn alfonso(managed: Option<u64>, threshold: Option<(f64, u64)>) -> Self {
        match managed.filter(|n| *n > 0) {
            Some(window) => Self {
                tokens: Some(window),
                threshold,
            },
            None => Self::default(),
        }
    }
}

/// A fall of at least this many tokens from the previous step marks a
/// context reduction, as on Magic Context's own dashboard.
const REDUCED: u64 = 15_000;

fn reduced_by(before: u64, prompt: u64) -> Option<u64> {
    before.checked_sub(prompt).filter(|fell| *fell >= REDUCED)
}

/// Compare with the previous step even at the edge of the visible window.
/// An estimated prompt can be far from what was sent, so a fall to or from
/// one shows no reduction.
pub fn reduction_at(steps: &[Step], at: usize) -> Option<u64> {
    let before = &steps[at.checked_sub(1)?];
    let step = &steps[at];
    if before.prompt_estimated || step.prompt_estimated {
        return None;
    }
    reduced_by(before.prompt, step.prompt)
}

pub fn fared(step: &Step) -> Fared {
    Fared::of(step.bust, step.share())
}

/// Moves the picked step, or goes to an end for `isize::MIN` and
/// `isize::MAX`. With nothing picked, starts at the newest step. Returns the
/// place of the step to pick.
pub fn next_pick(ledger: &Ledger, current: Option<u64>, by: isize) -> Option<usize> {
    let last = ledger.len().checked_sub(1)?;
    let current = current.and_then(|number| ledger.at(number));
    Some(match (by, current) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) | (_, None) => last,
        (by, Some(at)) => at.saturating_add_signed(by).min(last),
    })
}

fn date_words(ms: i64, zone: Zone) -> String {
    zone.at(ms)
        .map_or_else(|| DASH.into(), |at| at.format("%b %-d %H:%M").to_string())
}

/// How a step is named aloud: by its place in the chat, or by its date and
/// time while its place isn't known.
pub fn step_label(noun: &str, step: &Step, zone: Zone) -> String {
    match step.place {
        Some(place) => format!("{noun} {place}"),
        None => format!("{noun}, {}", date_words(step.at_ms, zone)),
    }
}

/// Which steps the chart shows, in words: "Last 268 steps" at the newest
/// end, and their dates once the chart moved back.
pub fn range_words(shown: &[Step], moved_back: bool, noun: &str, zone: Zone) -> String {
    let steps = plural(shown.len(), &noun.to_lowercase());
    match (shown.first(), shown.last()) {
        (Some(first), Some(last)) if moved_back => format!(
            "{steps}, {} to {}",
            date_words(first.at_ms, zone),
            date_words(last.at_ms, zone)
        ),
        _ => format!("Last {steps}"),
    }
}

/// The widest words [`range_words`] gives for `count` steps, to keep room
/// for: what stands around them must not move as the chart does.
pub fn widest_range(count: usize, noun: &str) -> String {
    format!(
        "{}, Nov 30 00:00 to Nov 30 00:00",
        plural(count, &noun.to_lowercase())
    )
}

pub fn hit_words(hit: Option<f64>) -> String {
    hit.map_or_else(|| DASH.into(), cache_percent)
}

/// [`hit_words`] for a cell or figure, marked when the rate is built on an
/// estimate. An unknown rate's dash is never marked.
pub fn hit_short(hit: Option<f64>, estimated: bool) -> String {
    approx_short(estimated && hit.is_some(), hit_words(hit))
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}

pub fn tip(step: &Step, noun: &str, now: i64, window: Option<u64>, reduced: Option<u64>) -> String {
    let cached = step.share().map_or_else(
        || "cannot be judged".to_string(),
        |share| approx_words(step.share_estimated(), cache_percent(share)),
    );
    let full = window.map_or_else(String::new, |window| {
        format!(
            " · {} of the {} window",
            approx_words(
                step.prompt_estimated,
                percent(step.prompt as f64 / window.max(1) as f64)
            ),
            tokens(window as f64)
        )
    });
    let place = step
        .place
        .map_or_else(String::new, |place| format!(" {}", number(place as f64)));
    let mut text = format!(
        "{noun}{place} · {}\nContext {}{full}\nFrom cache {cached}\nNew tokens {}",
        ago_phrase(now, step.at_ms),
        approx_words(step.prompt_estimated, number(step.prompt as f64)),
        approx_words(step.new_estimated(), number(step.new_tokens() as f64)),
    );
    if let Some(fell) = reduced {
        text.push_str(&format!(
            "\nContext reduced by {} tokens since the {} before",
            tokens(fell as f64),
            noun.to_lowercase()
        ));
    }
    if step.bust || step.share().is_none() {
        text.push('\n');
        text.push_str(&step.prefix);
    }
    text
}

/// Older steps as read from Spending Tracker, made up: one a second, counted
/// from 1, each with the run `run` gives its place in the list.
#[cfg(test)]
fn tests_older<'a>(
    numbers: std::ops::Range<i64>,
    run: impl Fn(usize) -> Option<&'a str>,
) -> std::sync::Arc<Vec<Bar>> {
    use history::{Loaded, Session};
    let session = Session::for_chat("pi", "ses_made_up").unwrap();
    let page = |numbers: std::ops::Range<i64>, earlier: bool| {
        let steps: Vec<_> = numbers
            .enumerate()
            .map(|(at, n)| {
                serde_json::json!({
                    "cursor": n, "step_ref": format!("older-{n}"), "run_id": run(at),
                    "occurred_at_ms": n * 1000, "prompt": 100, "cache_read": 90,
                    "verdict": "stable", "prompt_dropped": false, "retention": null
                })
            })
            .collect();
        let reply = serde_json::json!({
            "harness": "pi", "session": "ses_made_up",
            "earlier_steps": earlier, "undated_steps": 0, "steps": steps
        });
        history::decode(reply.to_string().as_bytes())
    };
    let newest = page(numbers.end..numbers.end + 1, true).unwrap();
    let mut loaded = Loaded::new(&session, newest).unwrap();
    loaded.add_older(&session, page(numbers, false));
    loaded.older().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Bust;

    pub(super) fn step(number: u64, run: Option<&str>, prompt: u64, cached: u64) -> Step {
        Step {
            number,
            place: Some(number),
            run_id: run.map(str::to_string),
            at_ms: number as i64 * 1000,
            prompt,
            cached: Some(cached),
            bust: number == 2,
            prefix: "Most of the prefix lost".into(),
            prompt_estimated: false,
            cached_estimated: false,
            service_tiers: Default::default(),
        }
    }

    /// The table's rows with the turns of the steps `opened` open, wide
    /// enough for every column.
    pub(super) fn tests_rows(
        ledger: &Ledger,
        opened: &[u64],
        selection: TableSelection,
    ) -> Vec<TableRow> {
        let rows = Rows::new(ledger, &opened.iter().copied().collect());
        let writing = Writing {
            columns: Columns::for_width(900., 80., (999_999, 60.), 12.),
            now: 0,
            zone: Zone::Local,
            noun: "Step",
            window: None,
        };
        (0..rows.len())
            .map(|row| writing.row(ledger, rows.get(row), selection, |_| None))
            .collect()
    }

    #[test]
    fn a_prompt_that_fell_by_fifteen_thousand_tokens_marks_a_reduced_context() {
        assert_eq!(reduced_by(400_000, 352_000), Some(48_000));
        assert_eq!(reduced_by(400_000, 385_000), Some(15_000));
        assert_eq!(reduced_by(400_000, 386_000), None, "a small fall");
        assert_eq!(reduced_by(400_000, 420_000), None, "a prompt that grew");
        let steps = [
            step(1, None, 40_000, 36_000),
            step(2, None, 25_000, 25_000),
            step(3, None, 100, 89),
        ];
        assert_eq!(reduction_at(&steps, 1), Some(15_000));
        assert_eq!(reduction_at(&steps, 2), Some(24_900));
    }

    #[test]
    fn cache_picks_start_at_the_newest_and_clamp_at_the_ends() {
        let ledger = Ledger::sample([4, 5, 6].map(|n| step(n, None, 100, 90)).to_vec());
        let next = |picked, by| next_pick(&ledger, picked, by).map(|at| ledger.number(at));
        assert_eq!(next(None, -1), Some(6));
        assert_eq!(next(Some(6), -1), Some(5));
        assert_eq!(next(Some(6), isize::MIN), Some(4));
        assert_eq!(next(Some(4), isize::MAX), Some(6));
        assert_eq!(next(Some(4), -1), Some(4));
        assert_eq!(next(Some(6), 1), Some(6));
        assert_eq!(next(Some(10), 1), Some(6), "a step held no more");
        assert_eq!(next_pick(&Ledger::sample(Vec::new()), None, 1), None);
    }

    /// A step's place is said only when it is known, and the range of the
    /// chart's steps names their dates once they aren't the newest.
    #[test]
    fn steps_without_a_known_place_go_by_their_time() {
        let zone = Zone::Utc;
        let at = |number, at_ms| Step {
            at_ms,
            place: None,
            ..step(number, None, 100, 90)
        };
        // November 20 and 21, 2026.
        let steps = [at(1, 1_795_183_320_000), at(2, 1_795_254_000_000)];
        assert_eq!(step_label("Step", &steps[0], zone), "Step, Nov 20 14:02");
        assert!(tip(&steps[0], "Step", 0, None, None).starts_with("Step · "));
        assert_eq!(range_words(&steps, false, "Step", zone), "Last 2 steps");
        assert_eq!(
            range_words(&steps, true, "Step", zone),
            "2 steps, Nov 20 14:02 to Nov 21 09:40"
        );
        assert_eq!(range_words(&steps[1..], false, "Step", zone), "Last 1 step");
    }

    #[test]
    fn a_cache_view_adds_only_its_answered_reason_without_replacing_the_cause() {
        let view = |version| ViewRef {
            harness: "h".into(),
            session: "s".into(),
            version,
        };
        let turns = [1, 8].map(|version| Turn {
            turn: version,
            run_id: None,
            t: 1000,
            input: 19_000,
            cached: Some(200),
            bust: Some(Bust {
                cause: "Most of the prefix lost".into(),
                view: Some(view(version)),
            }),
            prompt_estimated: false,
            cached_estimated: false,
            service_tiers: Default::default(),
        });
        assert_eq!(
            view_batches(&turn_views(&turns).collect::<Vec<_>>()),
            HashMap::from([(("h", "s"), vec![1, 8])])
        );
        let steps = agent_steps(
            &turns,
            &HashMap::from([(view(1), "The view was rebuilt".into())]),
        );
        assert_eq!(
            steps[0].prefix,
            "Most of the prefix lost · The view was rebuilt"
        );
        assert_eq!(steps[1].prefix, "Most of the prefix lost");
        let numbered = step(1200, None, 100, 90);
        assert_eq!(
            step_label(Subject::Sample.noun(), &numbered, Zone::Utc),
            "Turn 1200"
        );
        let help = tip(
            &steps[0],
            Subject::Alfonso.noun(),
            1000,
            Some(38_000),
            Some(18_000),
        );
        assert!(
            help.contains("\nContext 19,000 · 50% of the 38k window\n"),
            "{help}"
        );
        assert!(help.ends_with("Context reduced by 18k tokens since the step before\nMost of the prefix lost · The view was rebuilt"), "{help}");
    }

    #[test]
    fn cache_chart_uses_only_a_window_magic_context_reports() {
        let threshold = Some((75., 750));
        let managed = ChartWindow::alfonso(Some(1000), threshold);
        assert_eq!((managed.tokens, managed.threshold), (Some(1000), threshold));
        // No window, or an empty one, leaves the chart without either line.
        for none in [Some(0), None] {
            let unknown = ChartWindow::alfonso(none, threshold);
            assert_eq!((unknown.tokens, unknown.threshold), (None, None));
        }
    }

    #[test]
    fn cache_subjects_name_what_an_empty_pane_shows() {
        assert_eq!(Subject::Sample.empty(), "No turns recorded yet.");
        assert_eq!(
            Subject::Alfonso.empty(),
            "No model steps recorded for this Fonso yet."
        );
        let alfonso = Empty::new(
            "No model steps yet",
            "Each step Fonso’s model takes shows here, with how much of its prompt came from the cache.",
            "No model steps recorded for this Fonso yet.",
        );
        assert_eq!(Subject::Alfonso.empty_look("Fonso"), alfonso);
        assert_eq!(
            Subject::Session.empty_look("this session"),
            Empty::new(
                "No model steps yet",
                "Each step this session’s model takes shows here, with how much of its prompt came from the cache.",
                "No model steps recorded for this session yet.",
            )
        );
        assert_eq!(
            Subject::Sample.empty_look("Fonso"),
            Empty {
                short: "No turns recorded yet.".into(),
                ..alfonso
            }
        );
    }

    #[test]
    fn an_unread_or_failed_feed_is_not_an_answered_empty_feed() {
        const CONNECTED: Link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        assert_eq!(
            not_yet(&CONNECTED, &FeedState::Reading),
            "Reading the cache feed."
        );
        assert_eq!(
            not_yet(
                &CONNECTED,
                &FeedState::Refused("Cache is unavailable.".into())
            ),
            "Cache is unavailable."
        );
        assert_eq!(
            not_yet(
                &CONNECTED,
                &FeedState::Retrying("Waiting for cache.".into())
            ),
            "Waiting for cache."
        );
        assert_eq!(
            not_yet(&CONNECTED, &FeedState::Live),
            "No session on this computer made a model request in the last 24 hours."
        );
        assert_eq!(
            not_yet(&Link::Connecting, &FeedState::Live),
            "Connecting to CortexKit."
        );
        assert_eq!(
            not_yet(
                &Link::Unavailable("No connection.".into()),
                &FeedState::Live
            ),
            "No connection."
        );
        // Subconscious doesn't recognise this copy, whatever the feed said.
        let unrecognised = Link::Recovery(crate::wire::recognition::Recovery::Installed);
        for feed in [
            FeedState::Live,
            FeedState::Reading,
            FeedState::Refused("Cache is unavailable.".into()),
        ] {
            assert_eq!(not_yet(&unrecognised, &feed), "No link to CortexKit");
            assert_eq!(
                alfonso_empty_notice(&unrecognised, &feed, true, None).as_deref(),
                Some("No link to CortexKit")
            );
        }
    }

    /// `session`'s steps as the live model turns an Alfonso's home session
    /// into its Cache pane's turns, numbered from 1 in time order.
    pub(super) fn turns_of(session: &crate::wire::steps::Session) -> Vec<Turn> {
        session
            .bars
            .iter()
            .zip(1..)
            .map(|(bar, number)| Turn {
                turn: number,
                ..crate::live::cache_turn(bar, &session.harness, &session.session)
            })
            .collect()
    }

    /// Spending Tracker's pinned stopped steps as an Alfonso's cache, read
    /// from its home session as the live model reads it. A figure built on
    /// an estimated count reads "about" in a tip or label and "≈" in a cell
    /// or figure, and a fall to or from an estimated prompt marks no context
    /// reduction.
    #[test]
    fn estimated_prompts_read_as_approximate_and_mark_no_reduction() {
        use crate::wire::steps::{Event, Steps};
        use cortexkit_usage_steps::Verdict;

        let steps_of = |estimated: bool| {
            let mut read = crate::wire::steps::estimated_sample();
            read.next = None;
            let rows = &mut read.rows;
            // Prompts large enough that each fall between them would mark
            // a reduction, were they all reported.
            rows[0].input = Some(60_000);
            rows[0].prompt = 60_000;
            // The stopped step's cache read was estimated, and its verdict
            // is known, so its share of the prompt can be judged.
            rows[1].input = Some(4_000);
            rows[1].cache_read = Some(36_000);
            rows[1].prompt = 40_000;
            rows[1].verdict = Verdict::Stable;
            rows[1].estimated.push("cache_read".into());
            rows[2].input = Some(20_000);
            rows[2].prompt = 20_000;
            if !estimated {
                rows.iter_mut().for_each(|row| row.estimated.clear());
            }
            let mut feed = Steps::default();
            let summary = feed.apply(Event::Reply(read)).unwrap();
            agent_steps(&turns_of(&summary.sessions[0]), &HashMap::new())
        };
        let reported = steps_of(false);
        assert_eq!(reduction_at(&reported, 1), Some(20_000));
        assert_eq!(reduction_at(&reported, 2), Some(20_000));
        let steps = steps_of(true);
        assert_eq!(
            steps
                .iter()
                .map(|s| (s.prompt_estimated, s.cached_estimated))
                .collect::<Vec<_>>(),
            [(false, false), (true, true), (true, false)]
        );
        assert_eq!(reduction_at(&steps, 1), None, "a fall to an estimate");
        assert_eq!(reduction_at(&steps, 2), None, "a fall from an estimate");
        assert!(
            !legend_labels(&steps, 0, Scale::Largest(60_000), None)
                .iter()
                .any(|(mark, _)| *mark == LegendMark::Reduced)
        );

        let help = tip(&steps[1], "Step", 0, Some(100_000), None);
        assert!(
            help.contains(
                "\nContext about 40,000 · about 40% of the 100k window\nFrom cache about 90.0%\nNew tokens about 4,000"
            ),
            "{help}"
        );
        let help = tip(&steps[2], "Step", 0, None, None);
        assert!(
            help.contains(
                "\nContext about 20,000\nFrom cache cannot be judged\nNew tokens about 20,000"
            ),
            "{help}"
        );
        let help = tip(&steps[0], "Step", 0, None, None);
        assert!(
            help.contains("\nContext 60,000\nFrom cache cannot be judged\nNew tokens 60,000"),
            "{help}"
        );

        let last = || "Last 3 steps".to_owned();
        let figures = totals(&steps).figures(last());
        assert_eq!(figures.hit, "≈90.0%");
        assert_eq!(
            figures.detail,
            "Last 3 steps: about 36k tokens from cache, about 84k new"
        );
        assert_eq!(totals(&steps).strip().0, "≈90.0%");
        let plain = totals(&reported).figures(last());
        assert_eq!(
            (plain.hit.as_str(), plain.detail.as_str()),
            ("90.0%", "Last 3 steps: 36k tokens from cache, 84k new")
        );

        let ledger = Ledger::sample(steps);
        let rows = tests_rows(&ledger, &[ledger.number(0)], TableSelection::default());
        let cells = |at: usize| {
            let cells = &rows[at].cells;
            [
                cells.hit.clone(),
                cells.context.as_ref().unwrap().words.clone(),
                cells.cached.clone().unwrap(),
                cells.new.clone().unwrap(),
            ]
        };
        // Newest turn first: the crash alone, then the opened turn of the
        // reported and stopped steps, and the two steps under it.
        assert_eq!(
            rows.iter().map(|r| r.number).collect::<Vec<_>>(),
            [3, 1, 2, 1]
        );
        assert_eq!(cells(0), ["–", "≈20,000", "–", "≈20,000"]);
        assert_eq!(cells(1), ["–", "≈40,000", "≈36,000", "≈64,000"]);
        assert_eq!(cells(3), ["–", "60,000", "–", "60,000"]);
        assert_eq!(cells(2), ["≈90.0%", "≈40,000", "≈36,000", "≈4,000"]);
        assert!(
            rows[0].label.ends_with(
                "hit unknown; Context about 20,000 tokens; Cached unknown; New about 20,000 tokens"
            ),
            "{}",
            rows[0].label
        );
        assert!(
            rows[2].label.ends_with(
                "hit about 90.0%; Context about 40,000 tokens; Cached about 36,000 tokens; New about 4,000 tokens"
            ),
            "{}",
            rows[2].label
        );
        assert_eq!(
            rows[1].cells.context.as_ref().unwrap().label,
            "Context about 40,000 tokens"
        );
        assert!(!rows[3].label.contains("about"), "{}", rows[3].label);
        assert!(rows.iter().all(|row| row.reason.is_none()));
    }

    /// An Alfonso's steps read from its home session in the feed keep the
    /// feed's figures and its words for a lost prefix, and add Magic
    /// Context's reason for rebuilding a view only once that reason is known.
    #[test]
    fn alfonso_cache_steps_keep_feed_values_and_add_only_known_view_reasons() {
        use crate::wire::steps::{Event, Steps};
        use cortexkit_usage_steps::{Cause, ReadReply};

        let mut reply: ReadReply = serde_json::from_str(include_str!(
            "../../../../fixtures/usage-steps-v1/reply-page.json"
        ))
        .unwrap();
        reply.next = None;
        let bust = reply
            .rows
            .iter_mut()
            .find(|row| row.occurred_at_ms == 1_792_880_015_000)
            .unwrap();
        bust.cause = Some(Cause::ViewChanged);
        bust.view_version = Some(19);
        let mut feed = Steps::default();
        let summary = feed.apply(Event::Reply(reply)).unwrap();
        let session = summary
            .sessions
            .iter()
            .find(|s| s.session == "ses_ex_b")
            .unwrap();
        let turns = turns_of(session);
        let view = ViewRef {
            harness: "example-runner".into(),
            session: "ses_ex_b".into(),
            version: 19,
        };
        assert_eq!(
            turn_views(&turns).collect::<Vec<_>>(),
            std::slice::from_ref(&view)
        );
        let plain = agent_steps(&turns, &HashMap::new());
        assert_eq!(
            (plain[0].number, plain[0].prompt, plain[0].cached),
            (1, 52_300, Some(50_000))
        );
        assert_eq!(plain[0].prefix, "Intact");
        assert_eq!(
            (plain[1].number, plain[1].at_ms, plain[1].bust),
            (2, 1_792_880_015_000, true)
        );
        assert_eq!(
            plain[1].prefix,
            "Most of the prefix lost: Magic Context changed what the model sees"
        );
        let explained = agent_steps(
            &turns,
            &HashMap::from([(view, "It rebuilt the view".into())]),
        );
        assert_eq!(
            explained[1].prefix,
            format!("{} · It rebuilt the view", plain[1].prefix)
        );
    }
}
