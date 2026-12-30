//! The fleet's Alfonso cards, and the need order they share with the rails.

use crate::model::{Agent, AskKind, Entry, LaneCount, Model, Piece, Source, Turn, tokens};
use crate::wire::{Link, fleet::Fleet};

use super::alfonso::{self, StateChip};
use super::cache::{self, Fared, Step};

/// The inset and gap used by the grid and its fit calculation, in points.
pub const GRID_PAD: f32 = 14.;
pub const GRID_GAP: f32 = 10.;
/// The smallest card that still shows the board, the work and the cache.
const CARD_MIN: f32 = 236.;

/// How the grid lays out `n` cards in a `w` by `h` box: the fewest rows whose
/// cards are all at least [`CARD_MIN`] square, or, if none fit, as many
/// columns as fit at that size, scrolling.
pub fn grid_fit(w: f32, h: f32, n: usize) -> (usize, f32, f32) {
    let n = n.max(1);
    for rows in 1..=n {
        let cols = n.div_ceil(rows);
        let cw = (w - GRID_PAD * 2. - GRID_GAP * (cols - 1) as f32) / cols as f32;
        let ch = (h - GRID_PAD * 2. - GRID_GAP * (rows - 1) as f32) / rows as f32;
        if cw >= CARD_MIN && ch >= CARD_MIN {
            return (cols, cw, ch.floor());
        }
    }
    let cols = (((w - GRID_PAD * 2. + GRID_GAP) / (CARD_MIN + GRID_GAP)).floor() as usize).max(1);
    let cw = (w - GRID_PAD * 2. - GRID_GAP * (cols - 1) as f32) / cols as f32;
    (cols, cw, CARD_MIN)
}

/// A card's representations, smallest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardRep {
    /// The Alfonso's creature (the small drawn figure that is its picture),
    /// its name and how many asks wait on the person.
    Tile,
    /// Adds the board, the running work and the cache under the status.
    Compact,
    /// The status in full.
    Card,
    /// Adds the last reply.
    Rich,
}

impl CardRep {
    pub fn for_size(w: f32, h: f32) -> Self {
        if w < CARD_MIN || h < 160. {
            CardRep::Tile
        } else if h < 250. {
            CardRep::Compact
        } else if h < 360. {
            CardRep::Card
        } else {
            CardRep::Rich
        }
    }
}

/// Fleet shares the rail's filter, but its cards stay in flat need order.
pub fn shown<'a>(model: &'a Model, list: &super::rail::RailList) -> Vec<&'a Agent> {
    model
        .by_need()
        .into_iter()
        .filter(|agent| {
            list.admits(agent)
                && !agent
                    .place
                    .as_ref()
                    .is_some_and(|place| place.is_archived())
        })
        .collect()
}

/// The caption of an empty live pane, if its identity list has not answered.
/// Anything already held stays on screen, including during a later failure.
pub fn notice<'a>(
    source: Source,
    shown: usize,
    fleet: &'a Fleet,
    link: &'a Link,
) -> Option<&'a str> {
    if source == Source::Sample || shown != 0 {
        return None;
    }
    match link.no_link_reason() {
        Some(reason) => Some(reason),
        None if fleet.failed.is_some() => fleet.failed.as_deref(),
        None if fleet.read => None,
        None => Some("Reading…"),
    }
}

/// Left and right move one card, up and down move a row. Home and End reach
/// the ends regardless of the grid's size.
pub fn step(
    cursor: Option<usize>,
    count: usize,
    columns: usize,
    by: isize,
    vertical: bool,
) -> Option<usize> {
    let by = if vertical {
        by.saturating_mul(columns.max(1) as isize)
    } else {
        by
    };
    super::work::step(cursor, by, count)
}

/// The card reached by the cursor, which Enter opens.
pub fn picked<'a>(shown: &[&'a Agent], cursor: Option<usize>) -> Option<&'a str> {
    shown.get(cursor?).map(|agent| agent.id.as_str())
}

/// What one Alfonso's card shows, top to bottom.
pub struct Card<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// The name a screen reader says for the card.
    pub spoken: &'a str,
    /// The line under the name: where the Alfonso works.
    pub place: String,
    /// How many asks and approvals wait, on a tile, which has no room for
    /// the row that names them.
    pub badge: Option<usize>,
    pub state: Option<StateChip>,
    pub status: &'a str,
    /// The rows under the status, in order. A tile has none.
    pub parts: Vec<CardPart<'a>>,
}

/// One row of a card under its status.
pub enum CardPart<'a> {
    /// What waits on the person, one pill each: "2 asks", "1 approval".
    Needs(Vec<String>),
    /// The row's caption, then one bar for each lane: its items by state,
    /// in the order of a lane's progress.
    Board(&'static str, Vec<Vec<(Segment, u32)>>),
    /// The row's caption, then the delegated work that is running, by kind,
    /// each with its words: "2 masons".
    Running(&'static str, Vec<Running>),
    /// Why the figures above may be out of date.
    Unreadable(String),
    /// The row's caption and the Alfonso's last reply as plain text.
    LastReply(&'static str, String),
    Cache(Cache<'a>),
}

/// A band that stands at the same height on all cards in a grid row.
#[derive(Clone, Copy)]
pub enum Band {
    Needs,
    Board,
    Running,
    Unreadable,
}

impl Band {
    pub const ORDER: [Self; 4] = [Self::Needs, Self::Board, Self::Running, Self::Unreadable];
}

impl CardPart<'_> {
    pub fn band(&self) -> Option<Band> {
        Some(match self {
            Self::Needs(_) => Band::Needs,
            Self::Board(..) => Band::Board,
            Self::Running(..) => Band::Running,
            Self::Unreadable(_) => Band::Unreadable,
            Self::LastReply(..) | Self::Cache(_) => return None,
        })
    }
}

/// Available height below the identity and the sizes of the elements there,
/// in points. The caller supplies sizes from the typography it draws with.
pub struct CardSpace {
    pub below_head: f32,
    pub gap: f32,
    pub foot_gap: f32,
    pub status_line: f32,
    pub reply_line: f32,
    pub reply_head: f32,
    pub bands: [f32; Band::ORDER.len()],
}

/// Heights shared by the cards of one visible row, even where an individual
/// card has no content for a band.
pub struct CardRow {
    pub status_lines: usize,
    pub reply_lines: usize,
    bands: [f32; Band::ORDER.len()],
}

impl CardRow {
    pub fn band(&self, band: Band) -> f32 {
        self.bands[band as usize]
    }
}

/// Fit a grid row from its measured status text and the union of its bands.
/// Reply prose only gets the lines left after reserving the status and the
/// figures. Changing the figures without adding a band cannot move a neighbor.
pub fn fit_row(
    cards: &[Card<'_>],
    rep: CardRep,
    space: CardSpace,
    status_lines: impl Fn(&str) -> usize,
) -> CardRow {
    let mut bands = [0.; Band::ORDER.len()];
    let (mut reply, mut cache) = (false, false);
    let mut status = 0;
    for card in cards {
        status = status.max(status_lines(card.status));
        for part in &card.parts {
            match part {
                CardPart::LastReply(..) => reply = true,
                CardPart::Cache(_) => cache = true,
                part => {
                    if let Some(band) = part.band() {
                        bands[band as usize] = space.bands[band as usize];
                    }
                }
            }
        }
    }
    let mut room = space.below_head;
    if cache {
        room -= FOOT + space.foot_gap;
    }
    for height in bands.into_iter().filter(|h| *h > 0.) {
        room -= height + space.gap;
    }
    let cap = if rep == CardRep::Tile { 1 } else { 3 };
    let lines = |room: f32, leading: f32| (room / leading).floor().max(0.) as usize;
    let status_lines = status
        .min(cap)
        .min(lines(room - space.gap, space.status_line));
    if status_lines > 0 {
        room -= space.gap + status_lines as f32 * space.status_line;
    }
    let reply_lines = if reply {
        lines(room - space.gap - space.reply_head, space.reply_line)
    } else {
        0
    };
    CardRow {
        status_lines,
        reply_lines,
        bands,
    }
}

/// The delegated work of one kind that is running, with its words:
/// "2 masons".
pub struct Running {
    pub kind: WorkKind,
    pub count: u32,
    pub words: String,
}

/// What a Running row says to a screen reader: all the running work, also
/// what the card has no room to draw. "1 mason, 2 sidekicks, 1 consult".
pub fn running_spoken(kinds: &[Running]) -> String {
    kinds
        .iter()
        .map(|kind| kind.words.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// How many of `kinds` a Running row `room` points wide draws, from the
/// first, and what stands after them for the running work it leaves out:
/// "+3" for one consult and two campaigns. Every kind drawn is whole, `gap`
/// points from the next. `width` is the width of a kind as drawn, and `more`
/// that of the words for the rest.
pub fn running_fit(
    kinds: &[Running],
    room: f32,
    gap: f32,
    width: impl Fn(&Running) -> f32,
    more: impl Fn(&str) -> f32,
) -> (usize, Option<String>) {
    // Where each kind ends when all before it are drawn.
    let ends: Vec<f32> = kinds
        .iter()
        .scan(0., |start, kind| {
            let end = *start + width(kind);
            *start = end + gap;
            Some(end)
        })
        .collect();
    if ends.last().is_none_or(|end| *end <= room) {
        return (kinds.len(), None);
    }
    let rest = |drawn: usize| {
        let left: u32 = kinds[drawn..].iter().map(|kind| kind.count).sum();
        format!("+{left}")
    };
    let drawn = (1..kinds.len())
        .rev()
        .find(|&drawn| ends[drawn - 1] + gap + more(&rest(drawn)) <= room)
        .unwrap_or(0);
    (drawn, Some(rest(drawn)))
}

/// A kind of delegated work, which a front end gives its icon.
#[derive(Clone, Copy)]
pub enum WorkKind {
    Mason,
    Sidekick,
    Consult,
    Campaign,
}

/// A card's foot: the prompt cache's newest turns as small bars, the share
/// read from cache, and how full the context is where that is known.
pub struct Cache<'a> {
    pub turns: &'a [Turn],
    /// The room the bars get, in points.
    pub bars_width: f32,
    pub hit: String,
    pub context: Option<Context>,
}

/// How full an Alfonso's context is: its two figures in words, and the
/// share used, from 0 to 1.
pub struct Context {
    pub used: String,
    pub window: String,
    pub fill: f32,
}

/// The head, status and ordered parts of a card at its measured size.
pub fn card<'a>(model: &'a Model, agent: &'a Agent, rep: CardRep, w: f32) -> Card<'a> {
    let asks = model.open_asks(Some(&agent.id));
    let approvals = asks.iter().filter(|q| q.kind == AskKind::Approval).count();
    let tile = rep == CardRep::Tile;
    let parts = if tile {
        Vec::new()
    } else {
        card_parts(model, agent, rep, w, asks.len() - approvals, approvals)
    };
    Card {
        id: &agent.id,
        name: &agent.name,
        spoken: &agent.name,
        place: alfonso::place_words(agent),
        badge: (tile && !asks.is_empty()).then_some(asks.len()),
        // Below this width the chip's age would squeeze the name.
        state: (!tile)
            .then(|| alfonso::state_chip(agent, model.now, w < 280.))
            .flatten(),
        status: &agent.status,
        parts,
    }
}

/// The card of an Alfonso whose chat didn't start, with `reason` in the place
/// of its status. It has done no work, so a board, a cache or a context on it
/// would only look as if it had.
pub fn card_not_started<'a>(agent: &'a Agent, reason: &'a str) -> Card<'a> {
    Card {
        id: &agent.id,
        name: &agent.name,
        spoken: &agent.name,
        place: alfonso::place_words(agent),
        badge: None,
        state: None,
        status: reason,
        parts: Vec::new(),
    }
}

fn card_parts<'a>(
    model: &'a Model,
    agent: &Agent,
    rep: CardRep,
    w: f32,
    asks: usize,
    approvals: usize,
) -> Vec<CardPart<'a>> {
    let mut parts = Vec::new();
    let needs = [(asks, "ask"), (approvals, "approval")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, one)| plural(count, one))
        .collect::<Vec<_>>();
    if !needs.is_empty() {
        parts.push(CardPart::Needs(needs));
    }
    let lanes = model.lane_counts(agent);
    if !lanes.is_empty() {
        parts.push(CardPart::Board("Board", count_segments(&lanes)));
    }
    if let Some(running) = model.running(agent) {
        let kinds: Vec<_> = [
            (running.masons, "mason", WorkKind::Mason),
            (running.sidekicks, "sidekick", WorkKind::Sidekick),
            (running.consults, "consult", WorkKind::Consult),
            (running.campaigns, "campaign", WorkKind::Campaign),
        ]
        .into_iter()
        .filter(|(count, ..)| *count > 0)
        .map(|(count, one, kind)| Running {
            kind,
            count,
            words: plural(count as usize, one),
        })
        .collect();
        if !kinds.is_empty() {
            parts.push(CardPart::Running("Running", kinds));
        }
    }
    // An unreadable part of a row keeps its last figures. Say why they may
    // be out of date instead of presenting them as current.
    if let Some(note) = agent.unreadable_note() {
        parts.push(CardPart::Unreadable(note));
    }
    if rep == CardRep::Rich {
        // An entry of tool calls alone says nothing, so it is no reply. With
        // no reply there is no row: its caption would stand over nothing.
        let last = model
            .transcript(&agent.id)
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Agent { parts, .. } => {
                    Some(plain_text(parts)).filter(|reply| !reply.is_empty())
                }
                _ => None,
            });
        if let Some(last) = last {
            parts.push(CardPart::LastReply("Last reply", last));
        }
    }
    if let Some(cache) = cache_part(model, agent, w) {
        parts.push(CardPart::Cache(cache));
    }
    parts
}

fn cache_part<'a>(model: &'a Model, agent: &Agent, w: f32) -> Option<Cache<'a>> {
    let turns = model.turns(&agent.id);
    let context = model.context.get(&agent.id).map(|c| Context {
        used: tokens(c.used),
        window: format!("/ {}", tokens(c.window)),
        fill: (c.used / c.window).clamp(0., 1.) as f32,
    });
    if turns.is_empty() && context.is_none() {
        return None;
    }
    let context_width = if context.is_some() { 92. } else { 0. };
    let bars_width = (w - 28. - context_width - 44.).max(40.);
    Some(Cache {
        turns,
        bars_width,
        hit: recent_hit(turns),
        context,
    })
}

/// The share read from cache over the newest fifty turns, marked when a
/// turn it counts has an estimated prompt or cached count.
pub(crate) fn recent_hit(turns: &[Turn]) -> String {
    let recent = &turns[turns.len().saturating_sub(50)..];
    cache::hit_short(
        crate::model::hit_rate(recent),
        crate::model::hit_rate_estimated(recent),
    )
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// What one segment of a lane's bar stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    Done,
    Active,
    OnYou,
    Blocked,
    Pending,
}

/// How many items of a lane summed up are in each state, in the order of a
/// lane's progress: done, active, waiting on the person, otherwise blocked,
/// then pending, leaving out states with none. Waits on the person are
/// counted among the blocked items, never beyond them.
fn lane_states(lane: &LaneCount) -> Vec<(Segment, u32)> {
    let on_you = lane.on_user.min(lane.blocked);
    [
        (Segment::Done, lane.done),
        (Segment::Active, lane.active),
        (Segment::OnYou, on_you),
        (Segment::Blocked, lane.blocked - on_you),
        (Segment::Pending, lane.pending),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .collect()
}

/// Up to four lanes, one segment per nonempty state so the bars stay legible.
fn count_segments(lanes: &[LaneCount]) -> Vec<Vec<(Segment, u32)>> {
    lanes.iter().take(4).map(lane_states).collect()
}

/// Height of the card's cache chart, in points.
pub const FOOT: f32 = 26.;

/// A reply's text without Markdown, on one line.
fn plain_text(parts: &[Piece]) -> String {
    let text: Vec<&str> = parts
        .iter()
        .filter_map(|p| match p {
            Piece::Text { text } | Piece::Said { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    text.join(" ")
        .replace(['*', '`'], "")
        .replace("- ", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the bar above its cached share stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarTop {
    New,
    Partial,
    Bust,
}

/// One small bar: the prompt's size in tokens, the share of it read from
/// cache, and what the rest stands for.
pub struct TurnBar {
    pub size: u64,
    pub share: f32,
    pub top: BarTop,
}

/// The small bar of one model turn.
pub fn spec_of_turn(turn: &Turn) -> TurnBar {
    let top = match cache::fared(&Step::of_turn(turn)) {
        Fared::Hit | Fared::Unjudged => BarTop::New,
        Fared::Part => BarTop::Partial,
        Fared::Bust => BarTop::Bust,
    };
    TurnBar {
        size: turn.input,
        // A turn that cannot be judged draws as all new tokens.
        share: turn.share().unwrap_or(0.) as f32,
        top,
    }
}

/// The gap between two small bars, in points.
pub const MINI_GAP: f32 = 1.5;

/// Select only the newest cache bars that fit, kept narrow when the history
/// is short. Return their width and heights scaled against the largest prompt.
pub fn mini_bars<T, B>(
    items: &[T],
    width: f32,
    height: f32,
    spec: impl Fn(&T) -> B,
    size: impl Fn(&B) -> u64,
) -> (f32, Vec<(B, f32)>) {
    let (shown, each) = cache::bar_fit(items.len(), width, MINI_GAP, 2., 3.);
    let visible: Vec<_> = items[items.len() - shown..].iter().map(spec).collect();
    let largest = visible.iter().map(&size).max().unwrap_or(1).max(1) as f32;
    let bars = visible
        .into_iter()
        .map(|bar| {
            let tall = height * (0.24 + 0.76 * size(&bar) as f32 / largest);
            (bar, tall)
        })
        .collect();
    (each, bars)
}

#[cfg(test)]
mod tests {
    use super::{CardRep, Running, WorkKind, grid_fit, running_fit, running_spoken};

    use crate::model::{Agent, AgentState, Model, Source, Workspace};
    use crate::wire::{Link, fleet::Fleet};

    fn agent(id: &str, workspace: Option<&str>, project: Option<&str>, since: i64) -> Agent {
        Agent {
            id: id.into(),
            name: id.into(),
            tint: String::new(),
            ground: None,
            project: project.unwrap_or("none").into(),
            harness: String::new(),
            project_id: project.map(str::to_string),
            reference_project: None,
            workspace: workspace.map(|w| Workspace {
                id: w.into(),
                name: format!("{w} space"),
            }),
            reporting: Default::default(),
            project_supervisor: None,
            status: String::new(),
            accent: String::new(),
            model: String::new(),
            mc: false,
            state: AgentState::Idle,
            paused: None,
            since,
            pending: None,
            creature: None,
            lanes: None,
            running: None,
            unreadable: Vec::new(),
            dnd: Vec::new(),
            place: None,
            plan: None,
        }
    }

    /// Two workspaces: ACME's most recent Alfonso comes before CK's, and CK
    /// has a project with two Alfonsos apart in need order.
    fn fleet() -> Model {
        Model::live(
            0,
            vec![
                agent("a1", Some("acme"), Some("site"), 900),
                agent("c1", Some("ck"), Some("app"), 800),
                agent("c2", Some("ck"), Some("core"), 700),
                agent("c3", Some("ck"), Some("app"), 600),
                agent("a2", Some("acme"), Some("shop"), 500),
                agent("lone", None, None, 400),
            ],
            Default::default(),
        )
    }

    /// Every kind is whole or not drawn, and what isn't drawn is counted as
    /// work, not as kinds.
    #[test]
    fn a_running_row_draws_whole_kinds_and_counts_the_work_it_leaves_out() {
        let kinds: Vec<Running> = [
            (WorkKind::Mason, 1, "1 mason"),
            (WorkKind::Sidekick, 2, "2 sidekicks"),
            (WorkKind::Consult, 1, "1 consult"),
            (WorkKind::Campaign, 2, "2 campaigns"),
        ]
        .into_iter()
        .map(|(kind, count, words)| Running {
            kind,
            count,
            words: words.into(),
        })
        .collect();
        // Each kind is 50 wide, 10 from the next, and "+N" 20: the four end
        // at 50, 110, 170 and 230.
        let fit = |kinds: &[Running], room| {
            let (drawn, more) = running_fit(kinds, room, 10., |_| 50., |_| 20.);
            (drawn, more.unwrap_or_default())
        };
        for (room, drawn, more) in [
            (230., 4, ""),
            (229., 3, "+2"),
            (200., 3, "+2"),
            (199., 2, "+3"),
            (140., 2, "+3"),
            (139., 1, "+5"),
            (80., 1, "+5"),
            (79., 0, "+6"),
        ] {
            assert_eq!(fit(&kinds, room), (drawn, more.into()), "{room} points");
        }
        assert_eq!(fit(&kinds[..1], 50.), (1, String::new()));
        assert_eq!(fit(&[], 0.), (0, String::new()));
        assert_eq!(
            running_spoken(&kinds),
            "1 mason, 2 sidekicks, 1 consult, 2 campaigns"
        );
    }

    fn ids(agents: &[&Agent]) -> Vec<String> {
        agents.iter().map(|a| a.id.clone()).collect()
    }

    #[test]
    fn rail_ties_ignore_activity_and_keep_equal_names_in_id_order() {
        use crate::panes::rail::{self, RailList};
        let mut model = fleet();
        for a in &mut model.agents {
            a.pending = Some(6);
            a.workspace = None;
            a.project_id = None;
            a.name = match a.id.as_str() {
                "c1" => "Cloud".into(),
                "c2" => "Clark".into(),
                "c3" => "cloud".into(),
                _ => a.name.clone(),
            };
        }
        // The badge, not a busy state or the latest activity, gives a row priority.
        model.agents.last_mut().unwrap().pending = Some(7);
        let expected = ["lone", "a1", "a2", "c2", "c1", "c3"];
        assert_eq!(ids(&rail::order(&model, &RailList::default())), expected);
        model.agents.reverse();
        for (i, a) in model.agents.iter_mut().enumerate() {
            a.since = 10_000 - i as i64;
            a.state = if i % 2 == 0 {
                AgentState::Working
            } else {
                AgentState::Idle
            };
        }
        assert_eq!(ids(&rail::order(&model, &RailList::default())), expected);
    }

    #[test]
    fn changing_work_status_cannot_move_a_whole_workspace() {
        use crate::panes::rail::{self, RailList};
        let mut model = fleet();
        for a in &mut model.agents {
            a.pending = Some(4);
            a.state = if a.id == "c2" {
                AgentState::Working
            } else {
                AgentState::Idle
            };
        }
        assert_eq!(rail::order(&model, &RailList::default())[0].id, "a1");
        model
            .agents
            .iter_mut()
            .for_each(|a| a.state = AgentState::Waiting);
        assert_eq!(rail::order(&model, &RailList::default())[0].id, "a1");
    }

    #[test]
    fn only_project_order_groups_project_mates() {
        use crate::panes::rail::{Choice, RailList, Sort, order};
        let model = fleet();
        let mut list = RailList::default();
        assert_eq!(
            ids(&order(&model, &list)),
            ["a1", "a2", "c1", "c2", "c3", "lone"]
        );
        list.sort = Sort::Project;
        assert_eq!(
            ids(&order(&model, &list)),
            ["a2", "a1", "c1", "c3", "c2", "lone"]
        );
        list.choices.push(Choice::Workspace("ck".into()));
        assert_eq!(ids(&order(&model, &list)), ["c1", "c3", "c2"]);
        assert!(
            !order(&model, &list).iter().any(|a| a.id == "a2"),
            "an outside Fonso takes no number key"
        );
    }

    #[test]
    fn cards_keep_flat_need_order() {
        use super::{picked, shown, step};
        use crate::panes::rail::{Choice, RailList, Sort};
        let model = fleet();
        let cards = shown(&model, &RailList::default());
        assert_eq!(ids(&cards), ["a1", "c1", "c2", "c3", "a2", "lone"]);
        let list = RailList {
            sort: Sort::Project,
            choices: vec![Choice::Workspace("ck".into())],
        };
        assert_eq!(ids(&shown(&model, &list)), ["c1", "c2", "c3"]);
        assert_eq!(
            picked(&cards, step(None, cards.len(), 3, -1, true)),
            Some("lone")
        );
        assert_eq!(
            picked(&cards, step(Some(1), cards.len(), 3, 1, true)),
            Some("a2")
        );
        assert_eq!(
            picked(&cards, step(Some(1), cards.len(), 3, 1, false)),
            Some("c2")
        );
        assert_eq!(
            picked(&cards, step(Some(1), cards.len(), 3, isize::MIN, false)),
            Some("a1")
        );
        assert_eq!(
            picked(&cards, step(Some(1), cards.len(), 3, isize::MAX, false)),
            Some("lone")
        );
        assert_eq!(picked(&cards, Some(cards.len())), None);
        assert_eq!(step(None, 0, 3, 1, true), None);
    }

    #[test]
    fn a_single_workspace_breaks_ties_by_name_not_recency() {
        use crate::panes::rail::{RailList, order};
        let model = Model::live(
            0,
            vec![
                agent("x", Some("ck"), None, 1),
                agent("y", Some("ck"), None, 2),
                agent("z", Some("ck"), None, 3),
            ],
            Default::default(),
        );
        assert_eq!(ids(&order(&model, &RailList::default())), ["x", "y", "z"]);
    }

    #[test]
    fn an_empty_live_grid_tells_unread_from_answered_and_failed() {
        let mut fleet = Fleet::default();
        let link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        assert_eq!(
            super::notice(Source::Live, 0, &fleet, &link),
            Some("Reading…")
        );
        assert_eq!(super::notice(Source::Sample, 0, &fleet, &link), None);
        let failure = "Fonsos and Projects didn’t answer in time.";
        fleet.failed = Some(failure.into());
        assert_eq!(super::notice(Source::Live, 0, &fleet, &link), Some(failure));
        assert_eq!(super::notice(Source::Live, 1, &fleet, &link), None);
        let unavailable = Link::Unavailable("No link.".into());
        assert_eq!(
            super::notice(Source::Live, 0, &fleet, &unavailable),
            Some("No link.")
        );
        // Subconscious doesn't recognise this copy, whatever a list read said.
        let unrecognised = Link::Recovery(crate::wire::recognition::Recovery::Installed);
        assert_eq!(
            super::notice(Source::Live, 0, &fleet, &unrecognised),
            Some("No link to CortexKit")
        );
        fleet.replace(Vec::new());
        assert_eq!(super::notice(Source::Live, 0, &fleet, &link), None);
    }

    #[test]
    fn a_lane_summed_up_draws_in_progress_order_with_waits_on_you_apart() {
        use super::Segment::*;
        use crate::model::LaneCount;
        let lane = LaneCount {
            title: "Ship Fleet".into(),
            pending: 1,
            active: 1,
            blocked: 3,
            done: 1,
            on_user: 2,
        };
        // The lane's nonzero state counts, in progress order.
        assert_eq!(
            super::lane_states(&lane),
            [
                (Done, 1),
                (Active, 1),
                (OnYou, 2),
                (Blocked, 1),
                (Pending, 1)
            ]
        );
        // Waits on the person never outnumber the blocked items they are
        // counted among.
        let odd = LaneCount {
            blocked: 1,
            on_user: 4,
            ..LaneCount::default()
        };
        assert_eq!(super::lane_states(&odd), [(OnYou, 1)]);
    }

    /// The words of the last reply on `agent`'s largest card, if it has the
    /// row for them.
    fn last_reply(model: &Model, agent: &Agent) -> Option<String> {
        super::card(model, agent, CardRep::Rich, 400.)
            .parts
            .into_iter()
            .find_map(|part| match part {
                super::CardPart::LastReply(_, words) => Some(words),
                _ => None,
            })
    }

    #[test]
    fn a_card_has_a_last_reply_only_when_there_is_one_in_words() {
        use crate::model::{Entry, Piece};

        let mut model = fleet();
        let agent = agent("c1", None, None, 0);
        assert_eq!(last_reply(&model, &agent), None, "no chat at all");
        let entry = |parts| Entry::Agent {
            turns: None,
            parts,
            working: false,
        };
        let wordless = || entry(Vec::new());
        model.transcripts.insert("c1".into(), vec![wordless()]);
        assert_eq!(last_reply(&model, &agent), None, "a reply with no words");
        let said = entry(vec![Piece::Text {
            text: "The seeds are **in**.".into(),
        }]);
        model
            .transcripts
            .insert("c1".into(), vec![said, wordless()]);
        assert_eq!(
            last_reply(&model, &agent).as_deref(),
            Some("The seeds are in."),
            "the last reply that says something"
        );
    }

    #[test]
    fn a_grid_row_gives_up_reply_lines_before_shortening_the_shared_status() {
        use super::{Band, CardPart, CardSpace, fit_row};

        let model = fleet();
        let mut long = agent("long", None, None, 0);
        let mut short = agent("short", None, None, 0);
        long.status = "First\nSecond\nThird\nFourth".into();
        short.status = "First".into();
        let rep = CardRep::Rich;
        let mut cards = [
            super::card(&model, &long, rep, 300.),
            super::card(&model, &short, rep, 300.),
        ];
        cards[0].parts = vec![CardPart::Needs(vec!["2 asks".into()])];
        cards[1].parts = vec![
            CardPart::Board("Board", Vec::new()),
            CardPart::LastReply("Last reply", "A reply.".into()),
        ];
        let fit = |below_head| {
            fit_row(
                &cards,
                rep,
                CardSpace {
                    below_head,
                    gap: 10.,
                    foot_gap: 8.,
                    status_line: 20.,
                    reply_line: 20.,
                    reply_head: 20.,
                    bands: [24., 17., 20., 16.],
                },
                |words| words.lines().count(),
            )
        };

        let full = fit(201.);
        assert_eq!((full.status_lines, full.reply_lines), (3, 2));
        assert_eq!(full.band(Band::Needs), 24.);
        assert_eq!(full.band(Band::Board), 17.);
        assert_eq!(full.band(Band::Running), 0.);
        assert_eq!(full.band(Band::Unreadable), 0.);
        let shallower = fit(141.);
        assert_eq!((shallower.status_lines, shallower.reply_lines), (3, 0));
        let short = fit(111.);
        assert_eq!((short.status_lines, short.reply_lines), (2, 0));
    }

    #[test]
    fn ten_alfonsos_fill_a_wide_view_in_two_rows() {
        let (cols, cw, ch) = grid_fit(1400., 600., 10);
        assert_eq!(cols, 5);
        assert!(cw >= 236. && ch >= 236.);
        assert_eq!(CardRep::for_size(cw, ch), CardRep::Card);
    }

    #[test]
    fn a_small_view_scrolls_at_the_smallest_full_card() {
        let (cols, _, ch) = grid_fit(800., 300., 10);
        assert_eq!(cols, 3);
        assert_eq!(ch, 236.);
        assert_eq!(CardRep::for_size(150., 236.), CardRep::Tile);
    }
}
