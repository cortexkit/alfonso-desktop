//! The context pane: how full an Alfonso's context is, and what Magic Context keeps about it.
//!
//! Chooses the form for the measured pane and supplies the usage, meter,
//! and figures from either the design sample or the session's live reads.

pub mod summarizer;

use crate::live::no_session;
use crate::live_context::{Runners, home_session};
use crate::model::{Context, ago_phrase, left_phrase, number, percent, tokens};
use crate::wire::context::{Breakdown, Count, Meta, SessionRead, SessionRef, ttl_ms};
use crate::wire::residence::Residences;

pub(super) const DASH: &str = "–";
const READING: &str = "Reading…";
pub const UNMANAGED: &str = "Magic Context doesn’t manage this session.";

/// The narrowest strip that shows the prompt cache's time to live after the
/// caption, usage and meter. A narrower strip would cut it off at the edge.
const CACHE_IN_STRIP: f32 = 380.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ink,
    Quiet,
    Muted,
    Warn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FigureStyle {
    Value,
    Clock,
    CacheText,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Figure {
    pub name: &'static str,
    pub words: String,
    pub tone: Tone,
    pub style: FigureStyle,
}

impl Figure {
    pub(super) fn new(name: &'static str, words: String) -> Self {
        Self {
            name,
            words,
            tone: Tone::Ink,
            style: FigureStyle::Value,
        }
    }
}

pub struct Section {
    pub title: &'static str,
    pub figures: Vec<Figure>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Usage {
    pub used: String,
    pub window: Option<String>,
}

pub struct Meter {
    pub fill: f32,
    pub drops_at: Option<f32>,
}

pub struct StripCache {
    pub label: Option<&'static str>,
    pub value: Figure,
}

pub enum Body {
    Strip {
        caption: Option<&'static str>,
        cache: Option<StripCache>,
    },
    Card {
        figures: Vec<Figure>,
    },
    Full {
        sections: Vec<Section>,
    },
    Live {
        figures: Vec<Figure>,
        error: Option<String>,
    },
}

pub struct Status {
    pub usage: Usage,
    pub meter: Option<Meter>,
    pub share: Option<String>,
    pub body: Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Strip {
        caption: Option<&'static str>,
        cache: bool,
    },
    Card,
    Full,
}

fn form(room: Option<[f32; 2]>) -> Form {
    match room {
        Some([w, h]) if h < 84. => Form::Strip {
            caption: (w > 300.).then_some("Context"),
            cache: w >= CACHE_IN_STRIP,
        },
        Some([_, h]) if h < 250. => Form::Card,
        // Before the first measurement there is no reason to hide figures.
        _ => Form::Full,
    }
}

/// "313k / 1m": a dash for tokens not known, and no window when its size is
/// not known.
fn usage(used: Option<f64>, window: Option<f64>) -> Usage {
    Usage {
        used: used.map_or_else(|| DASH.into(), tokens),
        window: window.map(|window| format!("/ {}", tokens(window))),
    }
}

fn share_words(share: f64, version: Option<&str>) -> String {
    let used = percent(share);
    match version {
        Some(version) => format!("{used} · v{version}"),
        None => used,
    }
}

/// Only the meter's fill clamps, not the percentage the pane reports.
fn meter(share: f64, drops_at: Option<f64>) -> Meter {
    Meter {
        fill: share.clamp(0., 1.) as f32,
        drops_at: drops_at.map(|at| at as f32),
    }
}

/// A response restarts the prompt cache's clock.
fn ttl(name: &'static str, last: i64, ttl: i64, now: i64) -> Figure {
    let until = last + ttl;
    let left = until - now;
    let (words, tone) = if left <= 0 {
        ("expired".into(), Tone::Muted)
    } else {
        let tone = if (left as f64) < ttl as f64 * 0.25 {
            Tone::Warn
        } else {
            Tone::Quiet
        };
        (left_phrase(until, now), tone)
    };
    Figure {
        name,
        words,
        tone,
        style: FigureStyle::Clock,
    }
}

pub(super) fn pending(context: &Context) -> Figure {
    let mut figure = Figure::new("Pending drops", number(context.pending as f64));
    if context.pending > 120 {
        figure.tone = Tone::Warn;
    }
    figure
}

fn part_count(context: &Context, kind: &str) -> String {
    let count = context
        .parts
        .iter()
        .find(|p| p.kind == kind)
        .and_then(|p| p.count);
    number(count.unwrap_or(0) as f64)
}

pub fn status(context: &Context, now: i64, room: Option<[f32; 2]>) -> Status {
    let share = context.used / context.window;
    let drops_at = || Figure::new("Drops execute at", percent(context.threshold));
    let cache = || ttl("Cache TTL", context.last, context.ttl, now);
    let historian = || Figure::new("Historian runs", number(context.historian as f64));
    let form = form(room);
    let body = match form {
        Form::Strip {
            caption,
            cache: shows_cache,
        } => Body::Strip {
            caption,
            cache: shows_cache.then(|| StripCache {
                label: None,
                value: cache(),
            }),
        },
        Form::Card => Body::Card {
            figures: vec![drops_at(), cache(), pending(context), historian()],
        },
        Form::Full => Body::Full {
            sections: vec![
                Section {
                    title: "Tags",
                    figures: vec![
                        Figure::new("Active", number(context.tags_active as f64)),
                        Figure::new("Dropped", number(context.tags_dropped as f64)),
                        Figure::new("Protected", number(context.protected_tags as f64)),
                    ],
                },
                Section {
                    title: "Reductions",
                    figures: vec![
                        drops_at(),
                        Figure::new("Last reduction at", tokens(context.reduce_at)),
                        pending(context),
                        cache(),
                    ],
                },
                Section {
                    title: "History compression",
                    figures: vec![
                        historian(),
                        Figure::new("Compartments", part_count(context, "compart")),
                        Figure::new("Memories", part_count(context, "memory")),
                        Figure::new("Hygiene", percent(context.hygiene)),
                    ],
                },
            ],
        },
    };
    Status {
        usage: usage(Some(context.used), Some(context.window)),
        meter: Some(meter(share, Some(context.threshold))),
        share: match form {
            Form::Strip { .. } => None,
            Form::Card => Some(share_words(share, None)),
            Form::Full => Some(share_words(share, Some(&context.version))),
        },
        body,
    }
}

/// The section is filed under the home's current runner name. A home may
/// already be known while its runner or the section's answer is still due.
pub fn live_session(
    agent: &str,
    residences: &Residences,
    runners: &Runners,
) -> Result<SessionRef, String> {
    session_for_home(
        home_session(agent, residences).ok_or_else(|| no_session(residences)),
        runners,
    )
}

pub fn session_for_home(
    home: Result<crate::wire::transcript::Key, String>,
    runners: &Runners,
) -> Result<SessionRef, String> {
    let home = home?;
    runners.context_ref(home).ok_or_else(|| READING.into())
}

pub fn live_read<'a, T>(
    session: &Result<SessionRef, String>,
    reads: &'a SessionRead<T>,
) -> Result<&'a T, String> {
    live_answer(session, |session| reads.of(session))
}

pub fn live_answer<'a, T>(
    session: &Result<SessionRef, String>,
    read: impl FnOnce(&SessionRef) -> Option<&'a Result<T, String>>,
) -> Result<&'a T, String> {
    read(session.as_ref().map_err(Clone::clone)?)
        .ok_or_else(|| READING.to_owned())?
        .as_ref()
        .map_err(Clone::clone)
}

pub(super) fn count(count: &Option<Count>) -> Option<f64> {
    count.as_ref().and_then(|c| c.tokens).map(|t| t as f64)
}

/// The breakdown may not have answered yet, or may not know the window.
fn live_usage(breakdown: Option<&Breakdown>) -> (Option<f64>, Option<f64>, Option<f64>) {
    let (used, window) = breakdown.map_or((None, None), |b| (count(&b.total), count(&b.window)));
    let share = used
        .zip(window)
        .filter(|&(_, window)| window > 0.)
        .map(|(used, window)| used / window);
    (used, window, share)
}

/// Missing is not expired: an absent duration or last response cannot give
/// a time left. A duration of "never" needs no last response.
fn live_ttl(meta: &Meta, now: i64) -> Figure {
    let spelled = meta.cache_ttl.as_deref();
    let last = known(meta.last_response_time_ms);
    let (words, tone) = match (spelled.and_then(ttl_ms), last) {
        (Some(ms), Some(last)) => return ttl("Cache", last, ms, now),
        _ if spelled.is_some_and(|t| t.trim().eq_ignore_ascii_case("never")) => {
            ("never expires", Tone::Quiet)
        }
        _ => (DASH, Tone::Muted),
    };
    Figure {
        name: "Cache",
        words: words.into(),
        tone,
        style: FigureStyle::CacheText,
    }
}

/// A time a service sends as 0 where it has none, which would otherwise read
/// as decades ago.
fn known(at: Option<i64>) -> Option<i64> {
    at.filter(|at| *at > 0)
}

fn compartments(meta: &Meta, now: i64) -> String {
    match (meta.compartment_count, known(meta.newest_compartment_at_ms)) {
        (0, _) => "None".into(),
        (n, Some(at)) => format!("{} · newest {}", number(n as f64), ago_phrase(now, at)),
        (n, None) => number(n as f64),
    }
}

fn historian(meta: &Meta, now: i64) -> (Figure, Option<String>) {
    let (words, tone) = match (
        meta.compartment_in_progress,
        meta.historian_failures_since_success,
    ) {
        (true, _) => ("Writing a compartment".into(), Tone::Ink),
        (false, Some(0)) => ("Idle".into(), Tone::Ink),
        (false, Some(1)) => ("1 failure".into(), Tone::Warn),
        (false, Some(n)) => (format!("{n} failures"), Tone::Warn),
        (false, None) => (DASH.into(), Tone::Muted),
    };
    let error = meta
        .historian_last_error
        .as_ref()
        .filter(|_| tone == Tone::Warn)
        .map(|error| match known(meta.historian_last_error_at_ms) {
            Some(at) => format!("{error} · {}", ago_phrase(now, at)),
            None => error.clone(),
        });
    (
        Figure {
            tone,
            ..Figure::new("Historian", words)
        },
        error,
    )
}

/// A live pane needs its meta row, but can draw before the breakdown answers.
/// Neither reading says how full the window must be before queued content
/// is dropped, so the live meter has no threshold mark.
pub fn live_status(
    breakdown: Option<&Breakdown>,
    meta: Result<&Meta, String>,
    now: i64,
    room: Option<[f32; 2]>,
) -> Result<Status, String> {
    if breakdown.is_some_and(|b| !b.managed) {
        return Err(UNMANAGED.into());
    }
    let meta = meta?;
    let (used, window, share) = live_usage(breakdown);
    let form = form(room);
    let body = match form {
        Form::Strip { caption, cache } => Body::Strip {
            caption,
            cache: cache.then(|| StripCache {
                label: Some("Cache"),
                value: live_ttl(meta, now),
            }),
        },
        Form::Card | Form::Full => {
            let (history, error) = historian(meta, now);
            Body::Live {
                figures: vec![
                    Figure::new("Compartments", compartments(meta, now)),
                    Figure::new("Queued stamps", number(meta.queued_stamp_count as f64)),
                    history,
                    Figure::new("Memories", number(meta.memory_block_count as f64)),
                    live_ttl(meta, now),
                ],
                error,
            }
        }
    };
    Ok(Status {
        usage: usage(used, window),
        meter: share.map(|share| meter(share, None)),
        share: match form {
            Form::Strip { .. } => None,
            _ => share.map(percent),
        },
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_context::LookUp;
    use crate::model::Model;
    use std::time::Instant;

    #[test]
    fn only_a_short_strip_changes_its_contents_by_width() {
        let at = |w, h| form(Some([w, h]));
        let strip = |caption, cache| Form::Strip { caption, cache };
        assert_eq!(at(300., 83.9), strip(None, false));
        for w in [300.1, 379.9] {
            assert_eq!(at(w, 83.9), strip(Some("Context"), false));
        }
        assert_eq!(at(380., 83.9), strip(Some("Context"), true));
        assert_eq!(at(140., 84.), Form::Card);
        assert_eq!(at(680., 249.9), Form::Card);
        assert_eq!(at(140., 250.), Form::Full);
        assert_eq!(form(None), Form::Full);
    }

    #[test]
    fn usage_and_percentage_keep_their_units_and_only_the_bar_clamps() {
        assert_eq!(
            usage(Some(313_210.), Some(1_000_000.)),
            Usage {
                used: "313k".into(),
                window: Some("/ 1m".into())
            }
        );
        assert_eq!(
            usage(None, None),
            Usage {
                used: "–".into(),
                window: None
            }
        );
        assert_eq!(share_words(0.313, None), "31%");
        assert_eq!(share_words(0.313, Some("0.49.2")), "31% · v0.49.2");
        assert_eq!(share_words(1.15, None), "115%");
        assert_eq!(meter(1.15, Some(0.5)).fill, 1.);
        assert_eq!(meter(-0.1, None).fill, 0.);
        assert_eq!(meter(1.15, Some(0.5)).drops_at, Some(0.5));
    }

    #[test]
    fn cache_warns_below_a_quarter_and_reports_expiry_at_zero() {
        for (now, words, tone) in [
            (226_000, "1m left", Tone::Quiet),
            (226_001, "1m left", Tone::Warn),
            (300_999, "under 1m left", Tone::Warn),
            (301_000, "expired", Tone::Muted),
        ] {
            assert_eq!(
                ttl("Cache TTL", 1_000, 300_000, now),
                Figure {
                    name: "Cache TTL",
                    words: words.into(),
                    tone,
                    style: FigureStyle::Clock,
                }
            );
        }
    }

    #[test]
    fn the_card_picks_four_figures_and_the_full_form_groups_all_of_them() {
        fn shown<const N: usize>(figures: Vec<Figure>, expected: [(&str, &str); N]) {
            let actual: Vec<_> = figures.iter().map(|f| (f.name, f.words.as_str())).collect();
            assert_eq!(actual, expected);
        }
        let sample = Model::sample(0);
        let c = &sample.context["Clio"];
        let card = status(c, sample.now, Some([400., 200.]));
        assert_eq!(card.share.as_deref(), Some("33%"));
        let Body::Card { figures } = card.body else {
            panic!("expected a card");
        };
        shown(
            figures,
            [
                ("Drops execute at", "48%"),
                ("Cache TTL", "4m left"),
                ("Pending drops", "164"),
                ("Historian runs", "127"),
            ],
        );
        let full = status(c, sample.now, None);
        assert_eq!(full.share.as_deref(), Some("33% · v0.49.2"));
        let Body::Full { sections } = full.body else {
            panic!("expected the full pane");
        };
        let [tags, reductions, history]: [Section; 3] =
            sections.try_into().ok().expect("three sections");
        assert_eq!(
            [tags.title, reductions.title, history.title],
            ["Tags", "Reductions", "History compression"]
        );
        shown(
            tags.figures,
            [
                ("Active", "1,218"),
                ("Dropped", "9,640"),
                ("Protected", "110"),
            ],
        );
        shown(
            reductions.figures,
            [
                ("Drops execute at", "48%"),
                ("Last reduction at", "300k"),
                ("Pending drops", "164"),
                ("Cache TTL", "4m left"),
            ],
        );
        shown(
            history.figures,
            [
                ("Historian runs", "127"),
                ("Compartments", "131"),
                ("Memories", "38"),
                ("Hygiene", "44%"),
            ],
        );
        let Body::Strip {
            caption,
            cache: Some(cache),
        } = status(c, sample.now, Some([400., 80.])).body
        else {
            panic!("expected a strip with time left");
        };
        assert_eq!(caption, Some("Context"));
        assert_eq!(cache.label, None);
        assert_eq!(cache.value.words, "4m left");
    }

    #[test]
    fn pending_drops_warn_above_120_and_the_sample_defaults_missing_counts_to_zero() {
        let mut c = Model::sample(0).context.remove("Clio").unwrap();
        c.pending = 120;
        assert_eq!(pending(&c).tone, Tone::Ink);
        c.pending = 121;
        assert_eq!(pending(&c).tone, Tone::Warn);
        let memory = c.parts.iter_mut().find(|p| p.kind == "memory").unwrap();
        memory.count = None;
        assert_eq!(part_count(&c, "memory"), "0");
        c.parts
            .iter_mut()
            .find(|p| p.kind == "memory")
            .unwrap()
            .count = Some(0);
        assert_eq!(part_count(&c, "memory"), "0");
        c.parts.clear();
        assert_eq!(part_count(&c, "memory"), "0");
    }

    fn sample_meta() -> Meta {
        crate::wire::context::meta(
            br#"{"row":{
            "compartment_count":0,"queued_stamp_count":0,"compartment_in_progress":false,
            "historian_failure_count":0,"memory_block_count":0
        }}"#,
        )
        .unwrap()
    }

    fn breakdown() -> Breakdown {
        Breakdown {
            managed: true,
            total: Some(Count {
                tokens: Some(120),
                source: None,
            }),
            window: Some(Count {
                tokens: None,
                source: None,
            }),
            parts: Vec::new(),
            unattributed: None,
            items: None,
        }
    }

    #[test]
    fn live_usage_needs_both_counts_and_a_positive_window_for_the_meter() {
        assert_eq!(live_usage(None), (None, None, None));
        let mut b = breakdown();
        assert_eq!(live_usage(Some(&b)), (Some(120.), None, None));
        b.window.as_mut().unwrap().tokens = Some(0);
        assert_eq!(live_usage(Some(&b)).2, None);
        b.window.as_mut().unwrap().tokens = Some(100);
        assert_eq!(live_usage(Some(&b)).2, Some(1.2));
        b.total = None;
        assert_eq!(live_usage(Some(&b)), (None, Some(100.), None));
    }

    #[test]
    fn compartments_only_word_an_age_when_a_compartment_has_one() {
        let mut meta = sample_meta();
        meta.newest_compartment_at_ms = Some(10);
        assert_eq!(compartments(&meta, 10), "None");
        meta.compartment_count = 1_234;
        assert_eq!(compartments(&meta, 10), "1,234 · newest just now");
        assert_eq!(compartments(&meta, 180_010), "1,234 · newest 3m ago");
        meta.newest_compartment_at_ms = None;
        assert_eq!(compartments(&meta, 10), "1,234");
    }

    #[test]
    fn the_historian_shows_its_error_only_while_failing() {
        let mut meta = sample_meta();
        meta.historian_last_error = Some("no reply".into());
        let check = |meta: &Meta, words, tone, expected_error| {
            let (figure, error) = historian(meta, 0);
            assert_eq!(
                (
                    figure.name,
                    figure.words.as_str(),
                    figure.tone,
                    error.as_deref()
                ),
                ("Historian", words, tone, expected_error)
            );
        };
        check(&meta, DASH, Tone::Muted, None);
        meta.historian_failures_since_success = Some(0);
        check(&meta, "Idle", Tone::Ink, None);
        meta.historian_failures_since_success = Some(1);
        check(&meta, "1 failure", Tone::Warn, Some("no reply"));
        meta.historian_failures_since_success = Some(3);
        check(&meta, "3 failures", Tone::Warn, Some("no reply"));
        meta.compartment_in_progress = true;
        check(&meta, "Writing a compartment", Tone::Ink, None);
    }

    #[test]
    fn the_historian_shows_only_failures_since_its_last_stored_summary() {
        use crate::wire::context::{meta, result_of};
        let read = |sample: &str| {
            let sample: serde_json::Value = serde_json::from_str(sample).unwrap();
            meta(&result_of(sample["response"].to_string().as_bytes()).unwrap()).unwrap()
        };
        let now = 1_700_000_130_000;
        let recovered = read(fixture!(
            "mc-app-read-samples-v26/meta-historian-recovered.json"
        ));
        let (row, error) = historian(&recovered, now);
        assert_eq!(
            row.words, "Idle",
            "old failures must not mark a recovered historian"
        );
        assert_eq!(row.tone, Tone::Ink);
        assert_eq!(error, None);

        let failing = read(fixture!(
            "mc-app-read-samples-v26/meta-historian-failing.json"
        ));
        let (row, error) = historian(&failing, now);
        assert_eq!(row.words, "2 failures");
        assert_eq!(row.tone, Tone::Warn);
        assert_eq!(error.as_deref(), Some("summary timed out · 3m ago"));
    }

    #[test]
    fn a_cache_with_no_clock_is_not_the_same_as_never_or_expired() {
        use FigureStyle::{CacheText, Clock};
        let mut meta = sample_meta();
        let check = |meta: &Meta, now, words, tone, style| {
            assert_eq!(
                live_ttl(meta, now),
                Figure {
                    name: "Cache",
                    words: String::from(words),
                    tone,
                    style
                }
            );
        };
        check(&meta, 0, "–", Tone::Muted, CacheText);
        meta.cache_ttl = Some(" Never ".into());
        check(&meta, 0, "never expires", Tone::Quiet, CacheText);
        meta.cache_ttl = Some("300s".into());
        check(&meta, 0, "–", Tone::Muted, CacheText);
        meta.last_response_time_ms = Some(1_000);
        check(&meta, 226_000, "1m left", Tone::Quiet, Clock);
        check(&meta, 226_001, "1m left", Tone::Warn, Clock);
        check(&meta, 301_000, "expired", Tone::Muted, Clock);
        meta.cache_ttl = Some("unknown".into());
        check(&meta, 0, "–", Tone::Muted, CacheText);
    }

    #[test]
    fn live_status_prefers_unmanaged_to_the_meta_error_and_does_not_need_a_breakdown() {
        let mut b = breakdown();
        b.managed = false;
        assert_eq!(
            live_status(Some(&b), Err("no meta".into()), 0, None)
                .err()
                .as_deref(),
            Some(UNMANAGED)
        );
        b.managed = true;
        assert_eq!(
            live_status(Some(&b), Err("no meta".into()), 0, None)
                .err()
                .as_deref(),
            Some("no meta")
        );
        let meta = sample_meta();
        let status = live_status(None, Ok(&meta), 0, None).unwrap();
        assert_eq!(status.usage.used, "–");
        assert!(status.meter.is_none());
        assert!(status.share.is_none());
        let Body::Live {
            figures,
            error: None,
        } = status.body
        else {
            panic!("expected live figures");
        };
        assert_eq!(
            figures.iter().map(|f| f.name).collect::<Vec<_>>(),
            [
                "Compartments",
                "Queued stamps",
                "Historian",
                "Memories",
                "Cache"
            ]
        );
        b.window.as_mut().unwrap().tokens = Some(100);
        let status = live_status(Some(&b), Ok(&meta), 0, Some([500., 83.])).unwrap();
        assert_eq!(status.meter.unwrap().drops_at, None);
        assert_eq!(status.share, None);
        let Body::Strip {
            caption: Some("Context"),
            cache: Some(cache),
        } = status.body
        else {
            panic!("expected a live strip");
        };
        assert_eq!(cache.label, Some("Cache"));
        assert_eq!(cache.value.words, "–");
    }

    #[test]
    fn live_read_uses_the_current_runner_and_distinguishes_an_unanswered_read() {
        let mut residences = Residences::default();
        let mut runners = Runners::default();
        let mut reads = SessionRead::default();
        assert_eq!(
            live_read(&live_session("a", &residences, &runners), &reads),
            Err("Reading…".into())
        );
        residences.read = true;
        assert_eq!(
            live_read(&live_session("a", &residences, &runners), &reads),
            Err("This Fonso has no session to read.".into())
        );
        residences.rows.insert(
            "a".into(),
            serde_json::from_value(serde_json::json!({
                "agentId": "a", "activity": "idle",
                "residence": {"harness": "opencode2", "state": "active", "session": "ses_a"}
            }))
            .unwrap(),
        );
        assert_eq!(
            live_read(&live_session("a", &residences, &runners), &reads),
            Err("Reading…".into())
        );
        let home = home_session("a", &residences).unwrap();
        let now = Instant::now();
        runners.apply_lookup(&home, LookUp::Watched(Some("thalamus-harness".into())), now);
        let session = live_session("a", &residences, &runners).unwrap();
        assert_eq!(
            live_read(&Ok(session.clone()), &reads),
            Err("Reading…".into())
        );
        reads.set_asked(&session);
        reads.apply(&session, Err("no reply".into()));
        assert_eq!(
            live_read(&Ok(session.clone()), &reads),
            Err("no reply".into())
        );
        reads.apply(&session, Ok(42));
        assert_eq!(live_read(&Ok(session), &reads), Ok(&42));
        runners.apply_lookup(&home, LookUp::Watched(None), now);
        assert_eq!(
            live_read(&live_session("a", &residences, &runners), &reads),
            Err("Reading…".into())
        );
    }
}
