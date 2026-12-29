//! The context breakdown pane: what an Alfonso's context is made of, part by part.
//!
//! Chooses the bar, legend and figures for a pane's size, and which parts
//! can be opened in the reader.

use super::context::{DASH, Figure, UNMANAGED, count, pending};
use crate::context_parts::Row;
use crate::model::{Context, number, percent, tokens};
use crate::phrases::and_list;
use crate::wire::context::{Breakdown, SessionRef};
use crate::wire::transcript::hosted_by_runner;

/// One kind of context as the breakdown draws it.
pub struct Kind {
    pub name: String,
    /// The sample's key or Magic Context's name, which also picks the swatch.
    pub colour: String,
    /// Absent when its size is not known, which is not the same as none.
    tokens: Option<f64>,
}

impl Kind {
    /// A new step can alternate between estimated and counted tokens. Use
    /// the same compact label so the legend doesn't change width each time.
    pub fn size(&self) -> String {
        self.tokens.map_or_else(|| DASH.into(), tokens)
    }

    pub fn open_label(&self) -> String {
        format!("{}, open as the model saw it", self.name)
    }

    /// The name of a legend button, including the figures shown on its row.
    pub fn legend_label(&self, share: Option<&str>) -> String {
        let mut label = format!("{}, {} tokens", self.name, self.size());
        if let Some(share) = share.filter(|share| !share.is_empty()) {
            label.push_str(", ");
            label.push_str(share);
        }
        label
    }

    pub fn side_open_label(&self) -> String {
        format!("Open {}", self.name)
    }
}

/// What the breakdown shows, from the sample or from Magic Context.
pub struct Shown {
    /// Counts stay with the Context pane: a bare number after a name, as
    /// "Memories 1", reads as part of it.
    pub kinds: Vec<Kind>,
    /// Tokens in the context and the window's size, when known.
    total: Option<f64>,
    window: Option<f64>,
    parts_exceed_total: bool,
    /// The sample's figures under the total.
    more: Vec<Figure>,
    /// Magic Context's names without a size. They are listed in one line
    /// rather than as rows of dashes; their tokens are in Other.
    no_size: Vec<String>,
    live: bool,
}

impl Shown {
    /// One weight per kind with a positive size. The bar divides its width
    /// among these weights, independently of the reported total.
    pub fn segments(&self) -> impl Iterator<Item = (&str, f32)> {
        self.kinds.iter().filter_map(|kind| {
            let tokens = kind.tokens.filter(|&t| t > 0.)?;
            Some((kind.colour.as_str(), tokens as f32))
        })
    }

    pub fn share(&self, kind: &Kind) -> String {
        // A reported total smaller than the parts can't describe their shares.
        if self.parts_exceed_total {
            return String::new();
        }
        kind.tokens
            .zip(self.total)
            .filter(|&(_, total)| total > 0.)
            .map_or_else(String::new, |(t, total)| percent(t / total))
    }

    pub fn strip_total(&self) -> String {
        self.total.map_or_else(|| DASH.into(), tokens)
    }

    pub fn side_total(&self) -> Figure {
        let value = match (self.total, self.window) {
            (Some(used), Some(window)) => format!("{} of {}", tokens(used), tokens(window)),
            (Some(used), None) => tokens(used),
            (None, _) => DASH.into(),
        };
        Figure::new("Total", value)
    }

    fn total_line(&self) -> String {
        match (self.total, self.window) {
            (Some(used), Some(window)) => format!("{} of {} tokens", number(used), number(window)),
            (Some(used), None) => format!("{} tokens", number(used)),
            (None, _) => DASH.into(),
        }
    }

    pub fn figures(&self) -> impl Iterator<Item = Figure> {
        std::iter::once(self.total_figure()).chain(self.more.iter().cloned())
    }

    fn total_figure(&self) -> Figure {
        Figure::new("Total", self.total_line())
    }

    pub fn no_size_line(&self) -> Option<String> {
        (!self.no_size.is_empty()).then(|| {
            format!(
                "Magic Context gives no size for {}.",
                and_list(&self.no_size)
            )
        })
    }

    /// Magic Context's parts open for any managed session, but Occipital
    /// only reads the system prompt and tools for chats on a runner it serves.
    /// The design sample has no session to read from.
    pub fn opens(&self, kind: &Kind, hosted: bool) -> bool {
        self.live && Row::of_part(&kind.colour).is_some_and(|row| hosted || !row.from_runner())
    }

    /// The parts the keys can reach, in the same order as the legend.
    pub fn openable(&self, hosted: bool) -> impl Iterator<Item = &str> {
        self.kinds
            .iter()
            .filter(move |kind| self.opens(kind, hosted))
            .map(|kind| kind.colour.as_str())
    }

    pub fn picked(&self, cursor: Option<usize>, hosted: bool) -> Option<&str> {
        self.openable(hosted).nth(cursor?)
    }
}

/// `kinds` largest first, so a pane too short for the whole legend shows
/// what fills the context most. What is not broken down stays last, as the
/// rest after the parts named.
fn by_size(mut kinds: Vec<Kind>) -> Vec<Kind> {
    kinds.sort_by(|a, b| {
        let rest = |kind: &Kind| kind.colour == "unattributed";
        rest(a).cmp(&rest(b)).then(
            b.tokens
                .partial_cmp(&a.tokens)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    kinds
}

pub fn sample_shown(context: &Context) -> Shown {
    Shown {
        kinds: by_size(
            context
                .parts
                .iter()
                .map(|part| Kind {
                    name: part.name.clone(),
                    colour: part.kind.clone(),
                    tokens: Some(part.tokens),
                })
                .collect(),
        ),
        total: Some(context.used),
        window: Some(context.window),
        parts_exceed_total: context.parts.iter().map(|part| part.tokens).sum::<f64>()
            > context.used,
        more: vec![
            Figure::new("Hygiene", percent(context.hygiene)),
            pending(context),
        ],
        no_size: Vec::new(),
        live: false,
    }
}

/// The person's word for one of Magic Context's kinds of context. A kind
/// this app does not know is shown by its own name.
fn kind_name(part: &str) -> String {
    match part {
        "system_prompt" => "System prompt".into(),
        "tool_definitions" => "Tool definitions".into(),
        "memory" => "Memories".into(),
        "project_docs" => "Project docs".into(),
        "user_profile" => "User profile".into(),
        "notes" => "Runner notes".into(),
        "history_summaries" => "Compartments".into(),
        "history_raw" => "Conversation".into(),
        "tool_calls_results" => "Tool calls".into(),
        "reasoning" => "Reasoning".into(),
        "last_user_message" => "Last message".into(),
        "user_messages" => "Your messages".into(),
        "notices" => "Notices".into(),
        other => other.replace('_', " "),
    }
}

pub fn live_shown(breakdown: &Breakdown) -> Shown {
    let parts_total: u128 = breakdown
        .parts
        .iter()
        .filter_map(|part| part.tokens)
        .chain(breakdown.unattributed)
        .map(u128::from)
        .sum();
    let (sized, no_size): (Vec<_>, Vec<_>) = breakdown
        .parts
        .iter()
        .partition(|part| part.tokens.is_some());
    // A kind sized at nothing, such as the last message of an idle session,
    // is left out: its row would read "0" beside a bar with no segment.
    let mut kinds: Vec<_> = sized
        .into_iter()
        .filter(|part| part.tokens != Some(0))
        .map(|part| Kind {
            name: kind_name(&part.part),
            colour: part.part.clone(),
            tokens: part.tokens.map(|t| t as f64),
        })
        .collect();
    if let Some(rest) = breakdown.unattributed.filter(|&rest| rest > 0) {
        kinds.push(Kind {
            name: "Other".into(),
            colour: "unattributed".into(),
            tokens: Some(rest as f64),
        });
    }
    Shown {
        kinds: by_size(kinds),
        total: count(&breakdown.total),
        window: count(&breakdown.window),
        parts_exceed_total: breakdown
            .total
            .as_ref()
            .and_then(|total| total.tokens)
            .is_some_and(|total| parts_total > u128::from(total)),
        more: Vec::new(),
        no_size: no_size
            .into_iter()
            .map(|part| kind_name(&part.part).to_lowercase())
            .collect(),
        live: true,
    }
}

/// A managed session's breakdown, or why there is none to show.
pub fn live_breakdown(read: Result<&Breakdown, String>) -> Result<Shown, String> {
    let breakdown = read?;
    if !breakdown.managed {
        return Err(UNMANAGED.into());
    }
    Ok(live_shown(breakdown))
}

pub fn hosted(session: &SessionRef) -> bool {
    hosted_by_runner(&session.runner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Strip { caption: &'static str },
    Card { columns: u16, share: bool },
    Full,
}

pub struct LegendSpacing {
    pub gutter: f32,
    pub column_gap: f32,
    pub swatch: f32,
    pub part_gap: f32,
    pub share_width: f32,
}

/// Each column must hold the widest name and the widest size in full.
fn two_columns_fit(w: f32, name: f32, size: f32, share: bool, s: &LegendSpacing) -> bool {
    let column = s.swatch
        + s.part_gap
        + name
        + s.part_gap
        + size
        + if share {
            s.part_gap + s.share_width
        } else {
            0.
        };
    (w - 2. * s.gutter - s.column_gap) / 2. >= column
}

/// Two columns keep every kind visible in a short pane, but only when the
/// names and sizes fit in the font they draw in. The shares go first as
/// those columns get narrow. Before measurement, use the full form.
pub fn form(
    room: Option<[f32; 2]>,
    spacing: &LegendSpacing,
    measure: impl FnOnce() -> (f32, f32),
) -> Form {
    match room {
        Some([_, h]) if h < 76. => Form::Strip {
            caption: "Breakdown",
        },
        Some([w, h]) if h < 330. => {
            let (name, size) = measure();
            let wide = w > 440.;
            let columns = if two_columns_fit(w, name, size, wide, spacing) {
                2
            } else {
                1
            };
            Form::Card {
                columns,
                share: columns == 1 || wide,
            }
        }
        _ => Form::Full,
    }
}

/// Moves the cursor by places, or to an end with the Home and End sentinels.
/// With no cursor yet, forward starts at the first item and back at the last.
pub fn next_cursor(cursor: Option<usize>, by: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (by, cursor) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) => last,
        (by, Some(at)) => at.saturating_add_signed(by).min(last),
        (by, None) if by > 0 => 0,
        (_, None) => last,
    })
}

/// A pane can be reassigned to an Alfonso with a different legend.
pub fn cursor(agent: &str, picked_agent: &str, at: usize) -> Option<usize> {
    (picked_agent == agent).then_some(at)
}

pub enum CursorKey<'a> {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Text(&'a str),
}

pub fn cursor_step(key: CursorKey<'_>, modified: bool) -> Option<isize> {
    if modified {
        return None;
    }
    Some(match key {
        CursorKey::Up | CursorKey::Left | CursorKey::Text("h" | "k") => -1,
        CursorKey::Down | CursorKey::Right | CursorKey::Text("j" | "l") => 1,
        CursorKey::Home => isize::MIN,
        CursorKey::End => isize::MAX,
        CursorKey::Text(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use crate::panes::context::Tone;
    use crate::wire::context::{Count, Part};

    fn part(part: &str, tokens: Option<u64>, estimate: bool) -> Part {
        Part {
            part: part.into(),
            tokens,
            estimate,
            count: None,
        }
    }

    fn breakdown(parts: Vec<Part>, unattributed: Option<u64>) -> Breakdown {
        Breakdown {
            managed: true,
            parts,
            unattributed,
            total: None,
            window: None,
            items: None,
        }
    }

    #[test]
    fn the_legend_button_names_the_part_and_its_visible_figures() {
        let shown = live_shown(&breakdown(
            vec![part("tool_definitions", Some(12_000), true)],
            None,
        ));
        let kind = &shown.kinds[0];
        assert_eq!(kind.legend_label(None), "Tool definitions, 12k tokens");
        assert_eq!(kind.legend_label(Some("")), kind.legend_label(None));
        assert_eq!(
            kind.legend_label(Some("25%")),
            "Tool definitions, 12k tokens, 25%"
        );
    }

    #[test]
    fn estimates_and_counts_have_the_same_size_and_spoken_label_across_steps() {
        for estimate in [true, false, true] {
            let read = breakdown(
                vec![
                    part("tool_definitions", Some(25_000), estimate),
                    part("system_prompt", Some(7_000), !estimate),
                    part("user_messages", Some(63), estimate),
                ],
                None,
            );
            let shown = live_shown(&read);
            assert_eq!(
                shown.kinds.iter().map(Kind::size).collect::<Vec<_>>(),
                ["25k", "7k", "63"]
            );
            assert_eq!(
                shown.kinds[0].legend_label(Some("23%")),
                "Tool definitions, 25k tokens, 23%"
            );
            assert_eq!(read.parts[0].estimate, estimate);
        }
    }

    #[test]
    fn the_legend_lists_the_largest_kinds_first_and_what_is_not_broken_down_last() {
        let p = |name, tokens| part(name, Some(tokens), true);
        let shown = live_shown(&breakdown(
            vec![
                p("system_prompt", 11_000),
                p("history_raw", 132_000),
                p("memory", 11_500),
                p("tool_calls_results", 136_000),
            ],
            Some(200_000),
        ));
        assert_eq!(
            shown
                .kinds
                .iter()
                .map(|kind| kind.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Tool calls",
                "Conversation",
                "Memories",
                "System prompt",
                "Other"
            ]
        );
        assert_eq!(
            shown.kinds.iter().map(Kind::size).collect::<Vec<_>>(),
            ["136k", "132k", "12k", "11k", "200k"]
        );
        assert_eq!(
            shown.segments().collect::<Vec<_>>(),
            [
                ("tool_calls_results", 136_000.),
                ("history_raw", 132_000.),
                ("memory", 11_500.),
                ("system_prompt", 11_000.),
                ("unattributed", 200_000.)
            ]
        );
    }

    #[test]
    fn inconsistent_totals_hide_all_shares_but_keep_the_counts_and_bar_weights() {
        let mut read = breakdown(vec![part("system_prompt", Some(2_938), true)], Some(62));
        for (total, shares) in [(100, ["", ""]), (2_950, ["", ""]), (3_000, ["98%", "2%"])] {
            read.total = Some(Count {
                tokens: Some(total),
                source: Some("provider".into()),
            });
            let shown = live_breakdown(Ok(&read)).ok().unwrap();
            assert_eq!(
                shown
                    .kinds
                    .iter()
                    .map(|kind| shown.share(kind))
                    .collect::<Vec<_>>(),
                shares
            );
            assert_eq!(
                shown.kinds.iter().map(Kind::size).collect::<Vec<_>>(),
                ["3k", "62"]
            );
            assert_eq!(
                shown.segments().collect::<Vec<_>>(),
                [("system_prompt", 2_938.), ("unattributed", 62.)]
            );
            assert_eq!(
                shown.total_line(),
                format!("{} tokens", number(total as f64))
            );
        }
    }

    #[test]
    fn a_kind_sized_at_nothing_is_left_out_of_the_legend() {
        let p = |name, tokens| part(name, tokens, true);
        let base = breakdown(
            vec![
                p("system_prompt", Some(11_000)),
                p("last_user_message", Some(0)),
                p("project_docs", None),
            ],
            None,
        );
        let shown = live_shown(&base);
        assert_eq!(
            shown
                .kinds
                .iter()
                .map(|kind| kind.name.as_str())
                .collect::<Vec<_>>(),
            ["System prompt"]
        );
        // A kind with no size is still named in the line under the legend.
        assert_eq!(shown.no_size, ["project docs"]);
        assert_eq!(
            shown.no_size_line().as_deref(),
            Some("Magic Context gives no size for project docs.")
        );
        let mut all = base;
        all.parts.extend([p("notes", None), p("future_part", None)]);
        all.unattributed = Some(0);
        all.total = Some(Count {
            tokens: Some(22_000),
            source: Some("provider".into()),
        });
        all.window = Some(Count {
            tokens: None,
            source: None,
        });
        let mut shown = live_shown(&all);
        assert_eq!(shown.kinds.len(), 1);
        assert_eq!(shown.kinds[0].name, "System prompt");
        assert_eq!(
            shown.no_size,
            ["project docs", "runner notes", "future part"]
        );
        assert_eq!(
            shown.no_size_line().as_deref(),
            Some("Magic Context gives no size for project docs, runner notes and future part.")
        );
        assert_eq!(
            shown.segments().collect::<Vec<_>>(),
            [("system_prompt", 11_000.)]
        );
        assert_eq!((shown.total, shown.window), (Some(22_000.), None));
        assert!(shown.more.is_empty());
        assert_eq!(shown.share(&shown.kinds[0]), "50%");
        assert_eq!(shown.strip_total(), "22k");
        assert_eq!(shown.side_total().words, "22k");
        assert_eq!(shown.total_line(), "22,000 tokens");
        shown.total = Some(0.);
        assert_eq!(shown.share(&shown.kinds[0]), "");
        shown.total = None;
        shown.window = Some(1_000_000.);
        assert_eq!(shown.share(&shown.kinds[0]), "");
        assert_eq!(shown.total_line(), "–");
        assert_eq!(shown.strip_total(), "–");
        assert_eq!(shown.side_total().words, "–");
        shown.no_size.clear();
        assert_eq!(shown.no_size_line(), None);
        shown.no_size.push("runner notes".into());
        assert_eq!(
            shown.no_size_line().as_deref(),
            Some("Magic Context gives no size for runner notes.")
        );
    }

    /// The runner's notes have a name and a swatch key of their own.
    #[test]
    fn runner_notes_have_their_own_name_and_colour() {
        let sample: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/mc-app-read-samples-v18/token-breakdown.json"
        ))
        .unwrap();
        let body = serde_json::to_vec(&sample["response"]["result"]).unwrap();
        let breakdown = crate::wire::context::breakdown(&body).unwrap();
        let shown = live_shown(&breakdown);
        let notes = shown
            .kinds
            .iter()
            .find(|kind| kind.colour == "notes")
            .expect("the notes are shown");
        assert_eq!(notes.name, "Runner notes");
    }

    #[test]
    fn user_messages_and_notices_have_labels_and_keep_size_order() {
        let p = |name, tokens| part(name, Some(tokens), false);
        let mut b = breakdown(
            vec![
                p("history_raw", 3),
                p("user_messages", 30),
                p("notices", 41_000),
            ],
            None,
        );
        let pairs = |shown: Shown| {
            shown
                .kinds
                .into_iter()
                .map(|kind| {
                    assert!(!kind.size().starts_with('~'));
                    (kind.colour, kind.name)
                })
                .collect::<Vec<_>>()
        };
        let expected = [
            ("notices", "Notices"),
            ("user_messages", "Your messages"),
            ("history_raw", "Conversation"),
        ];
        assert_eq!(
            pairs(live_shown(&b)),
            expected.map(|(key, name)| (key.to_owned(), name.to_owned()))
        );
        b.parts.push(p("notes", 10));
        assert_eq!(
            pairs(live_shown(&b)),
            [
                expected[0],
                expected[1],
                ("notes", "Runner notes"),
                expected[2]
            ]
            .map(|(key, name)| (key.to_owned(), name.to_owned()))
        );
    }

    #[test]
    fn the_sample_keeps_its_figures_and_only_warns_above_120_drops() {
        let mut ctx = Model::sample(0).context.remove("Clio").unwrap();
        let figures = |c: &Context| {
            sample_shown(c)
                .figures()
                .map(|f| (f.name, f.words, f.tone))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            figures(&ctx),
            [
                ("Total", "326,000 of 1,000,000 tokens".into(), Tone::Ink),
                ("Hygiene", "44%".into(), Tone::Ink),
                ("Pending drops", "164".into(), Tone::Warn)
            ]
        );
        assert_eq!(sample_shown(&ctx).side_total().words, "326k of 1m");
        ctx.pending = 120;
        assert_eq!(figures(&ctx)[2], ("Pending drops", "120".into(), Tone::Ink));
        ctx.pending = 121;
        assert_eq!(
            figures(&ctx)[2],
            ("Pending drops", "121".into(), Tone::Warn)
        );
        ctx.parts[0].tokens = 0.;
        let shown = sample_shown(&ctx);
        assert!(
            shown
                .kinds
                .iter()
                .any(|k| k.colour == "system" && k.size() == "0")
        );
        assert!(!shown.segments().any(|(key, _)| key == "system"));
    }

    #[test]
    fn the_legend_takes_two_columns_only_when_its_widest_name_and_size_fit() {
        let spacing = LegendSpacing {
            gutter: 14.,
            column_gap: 24.,
            swatch: 8.,
            part_gap: 8.,
            share_width: 42.,
        };
        // "Tool definitions" (about 90 points) and "121k" (about 28), in the
        // Focus view's default breakdown pane, about 359 points wide.
        assert!(two_columns_fit(359., 90., 28., false, &spacing));
        assert!(!two_columns_fit(318., 90., 28., false, &spacing));
        // The shares need 50 more points in each column.
        assert!(!two_columns_fit(420., 90., 28., true, &spacing));
        assert!(two_columns_fit(460., 90., 28., true, &spacing));
        let at = |w, h| form(Some([w, h]), &spacing, || (90., 28.));
        assert_eq!(
            at(460., 75.9),
            Form::Strip {
                caption: "Breakdown"
            }
        );
        assert_eq!(
            at(460., 76.),
            Form::Card {
                columns: 2,
                share: true
            }
        );
        assert_eq!(
            at(318., 329.9),
            Form::Card {
                columns: 1,
                share: true
            }
        );
        assert_eq!(
            at(440., 329.9),
            Form::Card {
                columns: 2,
                share: false
            }
        );
        assert_eq!(
            at(440.1, 329.9),
            Form::Card {
                columns: 2,
                share: true
            }
        );
        assert_eq!(at(460., 330.), Form::Full);
        assert_eq!(
            form(None, &spacing, || panic!(
                "a full legend needs no measurement"
            )),
            Form::Full
        );
    }

    /// Runner-hosted chats can open the system prompt and tool definitions;
    /// Magic Context serves Memories for any session it manages.
    #[test]
    fn the_runners_parts_open_only_for_a_chat_a_runner_hosts() {
        let p = |name, tokens| part(name, Some(tokens), false);
        let b = breakdown(
            vec![
                p("system_prompt", 30),
                p("history_raw", 20),
                p("tool_definitions", 10),
                p("memory", 5),
            ],
            None,
        );
        let shown = live_breakdown(Ok(&b)).ok().unwrap();
        let all = ["system_prompt", "tool_definitions", "memory"];
        for (harness, runner, expected) in [
            ("opencode2", "thalamus-harness", &all[..]),
            ("broca", "broca", &all[..]),
            ("opencode", "opencode", &["memory"][..]),
        ] {
            let session = SessionRef {
                harness: harness.into(),
                runner: runner.into(),
                session: "ses_a".into(),
            };
            assert_eq!(
                shown.openable(hosted(&session)).collect::<Vec<_>>(),
                expected
            );
        }
        assert!(
            sample_shown(&Model::sample(0).context["Clio"])
                .openable(true)
                .next()
                .is_none()
        );
        assert_eq!(
            shown.kinds[0].open_label(),
            "System prompt, open as the model saw it"
        );
        assert_eq!(shown.kinds[0].side_open_label(), "Open System prompt");
        assert_eq!(shown.picked(Some(1), true), Some("tool_definitions"));
        assert_eq!(shown.picked(Some(2), false), None);
    }

    #[test]
    fn the_live_breakdown_keeps_read_errors_and_rejects_unmanaged_sessions() {
        assert_eq!(
            live_breakdown(Err("no reply".into())).err().as_deref(),
            Some("no reply")
        );
        let mut b = breakdown(vec![], None);
        b.managed = false;
        assert_eq!(live_breakdown(Ok(&b)).err().as_deref(), Some(UNMANAGED));
    }

    #[test]
    fn the_cursor_moves_only_in_the_openable_rows_of_its_alfonso() {
        assert_eq!(cursor("a", "a", 2), Some(2));
        assert_eq!(cursor("a", "b", 2), None);
        assert_eq!(next_cursor(None, 1, 3), Some(0));
        assert_eq!(next_cursor(None, -1, 3), Some(2));
        assert_eq!(next_cursor(Some(1), isize::MIN, 3), Some(0));
        assert_eq!(next_cursor(Some(1), isize::MAX, 3), Some(2));
        assert_eq!(next_cursor(Some(2), 1, 3), Some(2));
        assert_eq!(next_cursor(Some(0), -1, 3), Some(0));
        assert_eq!(next_cursor(None, 1, 0), None);
        use CursorKey::*;
        for key in [Up, Left, Text("h"), Text("k")] {
            assert_eq!(cursor_step(key, false), Some(-1));
        }
        for key in [Down, Right, Text("j"), Text("l")] {
            assert_eq!(cursor_step(key, false), Some(1));
        }
        assert_eq!(cursor_step(Home, false), Some(isize::MIN));
        assert_eq!(cursor_step(End, false), Some(isize::MAX));
        assert_eq!(cursor_step(Down, true), None);
        assert_eq!(cursor_step(Text("other"), false), None);
    }
}
