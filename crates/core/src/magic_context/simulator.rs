//! The Simulator tab of a project's Memories page: which of the project's
//! memories one of its Alfonsos gets with its memory limit, or any Alfonso of
//! the project gets at a limit the person picks. Magic Context does the
//! choosing (`memories.fit`); this module holds its pages, says in words what
//! they show, and decides which rows a folded list keeps in sight. Nothing
//! here changes a setting: the screen only shows.

use std::collections::BTreeMap;

use crate::phrases::capitalized;
use crate::{
    clock::Zone,
    model::{clock, number},
    wire::{
        context::SessionRef,
        context_head::Head,
        memories::{
            Memory, Paging, Read, Reply,
            fit::{
                self, Candidate, Fit, FitFailure, HIGHEST, LOWEST, LimitSource, Mural, State,
                Switch, TokenizerKind,
            },
        },
    },
};

pub const SEEN_BY: &str = "Seen by";
pub const LIMIT: &str = "Limit";
pub const TOKENS: &str = "tokens";
pub const SETTING: &str = "Setting";
pub const NO_ALFONSO: &str = "No Fonso, only a limit";
pub const CHANGE_IN_SETTINGS: &str = "Change the limit in Settings\u{2026}";
pub const IN_CONTEXT: &str = "Fits into its context";
pub const LEFT_OUT: &str = "Left out";
pub const LEFT_OUT_WHY: &str = "Each one didn\u{2019}t fit in what was left.";
pub const NOT_SET: &str = "Not set";
pub const READING: &str = "Reading\u{2026}";

/// Under the limit's field when the words it was left with aren't a limit
/// Magic Context takes, from [`LOWEST`] to [`HIGHEST`].
pub const OUT_OF_RANGE: &str = "Enter a whole number from 500 to 4,294,967,295.";

/// The memory setting's pointer in Magic Context's settings, which "Change
/// the limit in Settings…" opens.
pub const BUDGET_SETTING: &str = "/memory/injection_budget_tokens";

/// How many candidates one page asks for. Magic Context keeps the ranking
/// for a minute, so further pages cost little.
pub const PAGE: u32 = 100;

/// Who the list is for: one of the project's Alfonsos, by its id, or no
/// Alfonso and only a limit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Who {
    Alfonso(String),
    #[default]
    LimitOnly,
}

/// One ranking Magic Context is asked for: the project, the session whose
/// model counts (none for an estimate) and the limit (none for the one that
/// applies now).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Query {
    pub project: String,
    pub session: Option<SessionRef>,
    pub budget: Option<u32>,
}

impl Query {
    pub fn read(&self, cursor: Option<String>) -> Read<Fit> {
        fit::fit(
            &self.project,
            self.budget,
            self.session.as_ref(),
            Paging {
                limit: Some(PAGE),
                cursor,
            },
        )
    }
}

/// What Magic Context answered for one [`Query`]: the first page's header
/// and every candidate read so far, in rank order.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranking {
    pub fit: Fit,
    pub as_of_ms: i64,
}

impl Ranking {
    pub fn first(reply: Reply<Fit>) -> Self {
        Self {
            fit: reply.data,
            as_of_ms: reply.as_of_ms,
        }
    }

    /// Adds the page read with `cursor`. A page for a cursor this ranking
    /// no longer waits on is an old answer and changes nothing.
    pub fn append(&mut self, cursor: &str, reply: Reply<Fit>) -> bool {
        if self.fit.next.as_deref() != Some(cursor) {
            return false;
        }
        let ids: std::collections::HashSet<u64> =
            self.fit.candidates.iter().map(|row| row.id).collect();
        let page = reply.data;
        self.fit.candidates.extend(
            page.candidates
                .into_iter()
                .filter(|row| !ids.contains(&row.id)),
        );
        self.fit.next = page.next.filter(|next| next != cursor);
        self.fit.counts = page.counts;
        true
    }

    pub fn rows(&self, section: Section) -> impl Iterator<Item = &Candidate> {
        self.fit
            .candidates
            .iter()
            .filter(move |row| Section::of(&row.state) == Some(section))
    }

    /// How many memories the section holds across every page, or how many
    /// are read so far when Magic Context leaves a count out and the list
    /// has no further page.
    pub fn count(&self, section: Section) -> Option<u64> {
        let counts = &self.fit.counts;
        let counted = match section {
            Section::In => counts.shown,
            Section::Out => counts.left_out.zip(counts.on_mural).map(|(a, b)| a + b),
        };
        counted.or_else(|| {
            self.fit
                .next
                .is_none()
                .then(|| self.rows(section).count() as u64)
        })
    }

    /// Every candidate listed: in the context or left out.
    pub fn total(&self) -> Option<u64> {
        Some(self.count(Section::In)? + self.count(Section::Out)?)
    }

    /// Whether the rows read so far end before the section does.
    pub fn more_to_read(&self, section: Section, wanted: usize) -> bool {
        self.fit.next.is_some()
            && self.rows(section).count() < wanted
            && self
                .count(section)
                .is_none_or(|count| (self.rows(section).count() as u64) < count)
    }
}

/// What Magic Context answered for one [`Query`].
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Boxed: a ranking holds a page of candidates and is far larger than
    /// a refusal.
    Ranked(Box<Ranking>),
    /// A refusal with words for the person (an unknown project, a limit or
    /// a session Magic Context won't take) or a read that failed.
    Refused(FitFailure),
}

/// How many memories' words the Simulator keeps once no window shows them.
const WORDS_KEPT: usize = 400;

/// The Simulator's answers, kept once for every window that shows the tab.
#[derive(Debug, Default)]
pub struct Held {
    answers: Vec<(Query, Answer)>,
    /// How many memories each picked Alfonso's context holds now, by its
    /// session.
    has_now: Vec<(SessionRef, HasNow)>,
    /// The memories' words and marks, read with `memories.get`, by id;
    /// `None` for a memory that is gone.
    pub words: BTreeMap<u64, Option<Memory>>,
}

impl Held {
    pub fn answer(&self, query: &Query) -> Option<&Answer> {
        self.answers
            .iter()
            .find(|(asked, _)| asked == query)
            .map(|(_, answer)| answer)
    }

    pub fn ranking(&self, query: &Query) -> Option<&Ranking> {
        match self.answer(query)? {
            Answer::Ranked(ranking) => Some(ranking.as_ref()),
            Answer::Refused(_) => None,
        }
    }

    pub fn ranking_mut(&mut self, query: &Query) -> Option<&mut Ranking> {
        self.answers
            .iter_mut()
            .find(|(asked, _)| asked == query)
            .and_then(|(_, answer)| match answer {
                Answer::Ranked(ranking) => Some(ranking.as_mut()),
                Answer::Refused(_) => None,
            })
    }

    /// Holds `answer` for `query`; whether it differs from the one held.
    pub fn set(&mut self, query: Query, answer: Answer) -> bool {
        match self.answers.iter_mut().find(|(asked, _)| *asked == query) {
            Some((_, held)) if *held == answer => false,
            Some((_, held)) => {
                *held = answer;
                true
            }
            None => {
                self.answers.push((query, answer));
                true
            }
        }
    }

    /// Drops the answer to `query`, so its list is read again from the
    /// first page.
    pub fn forget(&mut self, query: &Query) -> bool {
        let before = self.answers.len();
        self.answers.retain(|(asked, _)| asked != query);
        before != self.answers.len()
    }

    /// Keeps only the answers to the queries in `kept`, and what the contexts
    /// of their sessions hold. That is read by itself and can be here first,
    /// while Magic Context still ranks.
    pub fn keep(&mut self, kept: &[Query]) -> bool {
        let before = self.answers.len();
        self.answers.retain(|(query, _)| kept.contains(query));
        let sessions = self.has_now.len();
        self.has_now.retain(|(session, _)| {
            kept.iter()
                .any(|query| query.session.as_ref() == Some(session))
        });
        before != self.answers.len() || sessions != self.has_now.len()
    }

    pub fn has_now(&self, session: &SessionRef) -> HasNow {
        self.has_now
            .iter()
            .find(|(held, _)| held == session)
            .map(|(_, now)| *now)
            .unwrap_or_default()
    }

    pub fn set_has_now(&mut self, session: SessionRef, now: HasNow) -> bool {
        match self.has_now.iter_mut().find(|(held, _)| *held == session) {
            Some((_, held)) if *held == now => false,
            Some((_, held)) => {
                *held = now;
                true
            }
            None => {
                self.has_now.push((session, now));
                true
            }
        }
    }

    /// Keeps the words of the memories in `wanted`, and of others only up
    /// to [`WORDS_KEPT`], so a long look at a large project doesn't grow
    /// without end.
    pub fn keep_words(&mut self, wanted: &std::collections::BTreeSet<u64>) -> bool {
        let extra = self.words.len().saturating_sub(WORDS_KEPT);
        if extra == 0 {
            return false;
        }
        let drop: Vec<u64> = self
            .words
            .keys()
            .filter(|id| !wanted.contains(id))
            .take(extra)
            .copied()
            .collect();
        for id in &drop {
            self.words.remove(id);
        }
        !drop.is_empty()
    }
}

/// The list's two parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// The memories that fit, in rank order.
    In,
    /// The memories that didn't, those shown as cues on the memory picture
    /// among them.
    Out,
}

impl Section {
    pub const ALL: [Self; 2] = [Self::In, Self::Out];

    /// The section a candidate's state puts it in. A state this app doesn't
    /// know puts it in neither, since either would be a claim.
    pub fn of(state: &State) -> Option<Self> {
        match state {
            State::Shown => Some(Self::In),
            State::LeftOut | State::OnMural => Some(Self::Out),
            State::Other(_) => None,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::In => IN_CONTEXT,
            Self::Out => LEFT_OUT,
        }
    }
}

/// How many of the memories a picked Alfonso's context holds now, from
/// `context.head`: its memory sections, and the short list of memories
/// added or changed since they were chosen. `None` is not known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HasNow {
    pub memories: Option<u64>,
    pub updates: Option<u64>,
}

impl HasNow {
    pub fn of(head: &Head) -> Self {
        if head.messages.is_empty() {
            return Self::default();
        }
        let sections = || head.messages.iter().flat_map(|message| &message.sections);
        // A section whose pieces are left out (too large, or not
        // attributable) says nothing of how many it holds, so the count
        // is unknown rather than short.
        let memories = sections()
            .filter(|section| section.kind == "memory")
            .try_fold(0u64, |sum, section| {
                Some(sum + section.items.as_ref()?.len() as u64)
            });
        let updates = sections()
            .filter(|section| section.kind == "memory_updates")
            .try_fold(0u64, |sum, section| {
                let items = section.items.as_ref()?;
                // The line saying more changes were left out means the
                // lines listed are not all of them.
                if items
                    .iter()
                    .any(|item| item.form.as_deref() == Some("overflow"))
                {
                    return None;
                }
                Some(sum + items.len() as u64)
            });
        Self { memories, updates }
    }
}

/// What the screen is showing: one Alfonso's list or a limit with none,
/// at the limit that applies now or at another one.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    /// The picked Alfonso's name; `None` with no Alfonso.
    pub name: Option<&'a str>,
    /// The ranking shown.
    pub shown: &'a Ranking,
    /// The ranking at the limit that applies now, when another limit is
    /// shown; `None` at that limit.
    pub setting: Option<&'a Ranking>,
    pub has_now: HasNow,
}

impl<'a> Seen<'a> {
    fn at_setting(&self) -> bool {
        self.setting.is_none()
    }

    fn estimate(&self) -> bool {
        self.shown.fit.tokenizer.kind == TokenizerKind::Estimate
    }

    /// A memory that fits at the shown limit but not at the one that
    /// applies now. Only a picked Alfonso's list marks memories new (with
    /// no Alfonso nothing is marked), and only once the setting's page with
    /// that memory is read.
    pub fn is_new(&self, id: u64) -> bool {
        self.newness(id) == Some(true)
    }

    /// Whether the memory is new at the shown limit; `None` while the
    /// setting's ranking hasn't been read as far as that memory.
    fn newness(&self, id: u64) -> Option<bool> {
        if self.name.is_none() {
            return Some(false);
        }
        let Some(setting) = self.setting else {
            return Some(false);
        };
        match setting.fit.candidates.iter().find(|row| row.id == id) {
            Some(row) => Some(row.state != State::Shown),
            None if setting.fit.next.is_some() => None,
            // Both rankings list every candidate in the same order, so a
            // finished one without the memory has nothing to compare.
            None => Some(false),
        }
    }
}

/// A number with thousands separators, or a dash when it isn't known.
pub fn amount(n: Option<u64>) -> String {
    n.map_or_else(|| "\u{2014}".into(), |n| number(n as f64))
}

/// The band's words and bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub head: String,
    pub pool: String,
    pub bar: [Share; 4],
    pub lines: Vec<String>,
    /// Whether the band offers to change the limit in Settings: it does at
    /// a limit other than the one that applies now.
    pub to_settings: bool,
}

/// One part of the pool's bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub part: Part,
    pub tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    AboutYou,
    Workspace,
    Project,
    Unused,
}

impl Part {
    pub fn words(self) -> &'static str {
        match self {
            Self::AboutYou => "About you",
            Self::Workspace => "Workspace",
            Self::Project => "This project",
            Self::Unused => "Unused",
        }
    }
}

pub fn band(seen: Seen, zone: Zone) -> Band {
    let fit = &seen.shown.fit;
    let limit = number(fit.limit.tokens as f64);
    let about = if seen.estimate() { "about " } else { "" };
    // A count Magic Context leaves out drops its clause; a sentence never
    // stands with a dash for a number.
    let gets = match (seen.shown.count(Section::In), seen.shown.total()) {
        (Some(shown), Some(total)) => format!(
            "{about}{} of {{whose}} {} memories.",
            number(shown as f64),
            number(total as f64)
        ),
        (Some(shown), None) => format!("{about}{} of {{whose}} memories.", number(shown as f64)),
        (None, _) => "the memories below.".into(),
    };
    if fit.memory == Switch::Off {
        return Band {
            head: "Memory is off for this project, so its Fonsos get none of its memories.".into(),
            pool: String::new(),
            bar: bar(fit),
            lines: Vec::new(),
            to_settings: !seen.at_setting(),
        };
    }
    let project = gets.replace("{whose}", "this project\u{2019}s");
    let its = gets.replace("{whose}", "its");
    let head = match (seen.name, seen.at_setting()) {
        // Only a context that was built holds anything.
        // What the chat has now can differ, and each memory's words in it can be
        // older, so this is said of the next rebuild.
        (Some(name), true) if seen.has_now.memories.is_some() => {
            format!("At its next rebuild, {name} gets {project}")
        }
        (Some(name), true) => format!("{name} would get {project}"),
        (Some(name), false) => format!("At {limit} tokens, {name} would get {project}"),
        (None, true) => format!("A Fonso of this project would get {its}"),
        (None, false) => format!("At {limit} tokens, a Fonso of this project would get {its}"),
    };
    let pool = number(fit.pool.total_tokens as f64);
    let profile = number(fit.pool.profile_fixed_tokens as f64);
    let knows = if seen.name.is_some() {
        "it knows"
    } else {
        "a Fonso knows"
    };
    let pool = match seen.setting {
        None => format!(
            "Memories share one pool of {pool} tokens: this limit, {limit}, plus {profile} for what {knows} about you. This project\u{2019}s memories take {} of it.",
            number(fit.used_tokens.project as f64)
        ),
        Some(setting) if seen.name.is_some() => {
            let mut line = format!(
                "Memories would share one pool of {pool} tokens: {limit} plus {profile} for what {knows} about you."
            );
            if let Some(gets) = setting.count(Section::In) {
                line.push_str(&format!(
                    " At the project\u{2019}s setting, {}, it gets {}.",
                    number(setting.fit.limit.tokens as f64),
                    number(gets as f64)
                ));
            }
            line
        }
        Some(_) => format!(
            "Memories would share one pool of {pool} tokens: {limit} plus {profile} for what {knows} about you."
        ),
    };
    let mut lines = Vec::new();
    let source = seen.setting.unwrap_or(seen.shown);
    // Magic Context learns a project's folder when one of its chats starts
    // and forgets it on a restart, so until then a limit set for the
    // project alone can't apply.
    if source.fit.limit.source == LimitSource::SettingWithoutProjectFolder {
        lines.push(
            "This uses the wider limit. A limit set for this project alone counts once one of its chats is open again."
                .into(),
        );
    }
    if seen.name.is_some() && seen.at_setting() {
        lines.push(chosen_line(seen, zone));
        if let Some(updates) = seen.has_now.updates.filter(|&n| n > 0) {
            lines.push(updates_line(fit, updates));
        }
    } else if seen.name.is_some() {
        lines.push("A new limit reaches every Fonso of this project at its next rebuild.".into());
    }
    if seen.estimate() {
        lines.push(
            "Sizes are estimates. Each model counts tokens a little differently, so the last few can differ for a real Fonso."
                .into(),
        );
    }
    if let Some(line) = mural_line(seen) {
        lines.push(line);
    }
    Band {
        head,
        pool,
        bar: bar(fit),
        lines,
        to_settings: !seen.at_setting(),
    }
}

fn bar(fit: &Fit) -> [Share; 4] {
    let used = &fit.used_tokens;
    [
        (Part::AboutYou, used.global),
        (Part::Workspace, used.workspace),
        (Part::Project, used.project),
        (
            Part::Unused,
            fit.pool.total_tokens.saturating_sub(used.total),
        ),
    ]
    .map(|(part, tokens)| Share { part, tokens })
}

fn chosen_line(seen: Seen, zone: Zone) -> String {
    let chosen = seen
        .shown
        .fit
        .current
        .clone()
        .flatten()
        .and_then(|current| current.chosen_at());
    let mut line = match chosen {
        Some(at) => format!(
            "Chosen at {}, when its context was last rebuilt.",
            clock(at, zone)
        ),
        None => "When its context was last rebuilt isn\u{2019}t known yet.".into(),
    };
    if let Some(now) = seen.has_now.memories {
        let shown = seen.shown.count(Section::In);
        match shown {
            Some(shown) if now < shown => line.push_str(&format!(
                " It has {} of these now; the other {} reach it at its next rebuild.",
                number(now as f64),
                number((shown - now) as f64)
            )),
            _ => line.push_str(&format!(" It has {} of these now.", number(now as f64))),
        }
        // The count alone doesn't tell a corrected text from the one the
        // context still holds.
        line.push_str(" One corrected since then keeps its older words until the next rebuild.");
    }
    line
}

fn updates_line(fit: &Fit, updates: u64) -> String {
    let allowance = fit.pool.updates_allowance_tokens;
    let share = if allowance * 4 == fit.pool.total_tokens {
        ", a quarter of the pool"
    } else {
        ""
    };
    let memories = if updates == 1 {
        "1 memory".to_owned()
    } else {
        format!("{} memories", number(updates as f64))
    };
    format!(
        "Since then it has also had {memories} added or changed, as their own short list with room of its own (up to {} tokens{share}).",
        number(allowance as f64)
    )
}

/// The line counting the memories left out that show as cues on the memory
/// picture: for a picked Alfonso whose picture is drawn, at the limit that
/// applies now; with no Alfonso, for a model that takes pictures.
fn mural_line(seen: Seen) -> Option<String> {
    let fit = &seen.shown.fit;
    let cues = fit.counts.on_mural.filter(|&n| n > 0)?;
    let (cues, verb, cue) = if cues == 1 {
        ("1".to_owned(), "shows", "a cue")
    } else {
        (number(cues as f64), "show", "cues")
    };
    match (&fit.mural, seen.name) {
        (Mural::Drawn, Some(_)) if seen.at_setting() => Some(format!(
            "{cues} of the memories left out {verb} as {cue} on its memory picture."
        )),
        (Mural::ModelUnknown, None) => Some(format!(
            "{cues} of the memories left out would show as {cue} on the memory picture, for a model that takes pictures."
        )),
        _ => None,
    }
}

/// A sentence for a read that gave no list. Not ready isn't one: the screen
/// shows [`READING`] and asks again.
pub fn refused_words(failure: &FitFailure) -> Option<&'static str> {
    Some(match failure {
        FitFailure::NotReady { .. } | FitFailure::StaleCursor => return None,
        FitFailure::UnknownProject { .. } => {
            "Magic Context has no chat in this project here yet, so it can\u{2019}t choose from its memories."
        }
        FitFailure::InvalidBudget { .. } => {
            "Magic Context takes a limit from 500 to 4,294,967,295 tokens."
        }
        // The screen only ever asks with an Alfonso's own home chat, never a
        // worker's (a chat an Alfonso hands a task to, which has no
        // memories of its own), so a session refused is one of another
        // project.
        FitFailure::InvalidSession { .. } => "This Fonso belongs to another project.",
        FitFailure::Other(_) => super::READ_FAILED,
    })
}

// How many rows a folded section keeps in sight: the first five memories
// in the context (four with no
// Alfonso, where nothing is marked new), or, at another limit, the three
// before the first new one through the third new one; and the first two
// left out.
const FOLDED_IN: usize = 5;
const FOLDED_IN_WITHOUT_ALFONSO: usize = 4;
const BEFORE_NEW: usize = 3;
const NEW_SHOWN: usize = 3;
const FOLDED_OUT: usize = 2;

/// Rows read beyond the last one in sight of an unfolded section, so the
/// next page is there before the person scrolls to it.
pub const READ_AHEAD: usize = 20;

/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// A section's heading and its count.
    Heading(Section),
    /// How many rows of a folded section come before the ones it shows.
    /// Pressing it unfolds the section.
    Above(Section, u64),
    /// A memory: its section, its index among that section's rows, and its
    /// place in the whole list.
    Memory {
        section: Section,
        at: usize,
        place: u64,
    },
    /// A row of an unfolded section whose page isn't read yet.
    Pending {
        section: Section,
        at: usize,
        place: u64,
    },
    /// How many rows of a folded section come after the ones it shows and,
    /// for the memories in the context, the lowest importance among them.
    /// Pressing it unfolds the section.
    More(Section, u64, Option<i64>),
}

impl Line {
    /// The line's key, the same from one answer to the next.
    pub fn key(&self) -> String {
        let name = |section: Section| match section {
            Section::In => "in",
            Section::Out => "out",
        };
        match *self {
            Self::Heading(section) => format!("mc-sim-{}", name(section)),
            Self::Above(section, _) => format!("mc-sim-above-{}", name(section)),
            Self::More(section, ..) => format!("mc-sim-more-{}", name(section)),
            Self::Memory { place, .. } | Self::Pending { place, .. } => {
                format!("mc-sim-row-{place}")
            }
        }
    }
}

/// Where the section's rows start in the whole list's numbering.
fn base(seen: Seen, section: Section) -> u64 {
    match section {
        Section::In => 0,
        Section::Out => seen
            .shown
            .count(Section::In)
            .unwrap_or_else(|| seen.shown.rows(Section::In).count() as u64),
    }
}

/// The section rows a folded section shows, as indexes, and whether it is
/// still waiting for pages to decide.
fn folded(seen: Seen, section: Section) -> (std::ops::Range<usize>, bool) {
    let rows: Vec<&Candidate> = seen.shown.rows(section).collect();
    let first = |n: usize| {
        let waiting = seen.shown.more_to_read(section, n);
        (0..n.min(rows.len()), waiting)
    };
    match section {
        Section::Out => first(FOLDED_OUT),
        Section::In if seen.name.is_none() => first(FOLDED_IN_WITHOUT_ALFONSO),
        Section::In if seen.setting.is_none() => first(FOLDED_IN),
        Section::In => {
            let mut found = Vec::new();
            for (at, row) in rows.iter().enumerate() {
                match seen.newness(row.id) {
                    Some(true) => found.push(at),
                    Some(false) => {}
                    // The setting's page with this memory isn't read yet.
                    None => return (first(FOLDED_IN).0, true),
                }
                if found.len() == NEW_SHOWN {
                    break;
                }
            }
            match found.first() {
                Some(&start) => {
                    let end = found[found.len() - 1] + 1;
                    let waiting =
                        found.len() < NEW_SHOWN && seen.shown.more_to_read(section, usize::MAX);
                    (start.saturating_sub(BEFORE_NEW)..end, waiting)
                }
                None => {
                    let (range, _) = first(FOLDED_IN);
                    (range, seen.shown.more_to_read(section, usize::MAX))
                }
            }
        }
    }
}

/// The list's lines, each section folded unless `unfolded` says otherwise.
pub fn lines(seen: Seen, unfolded: impl Fn(Section) -> bool) -> Vec<Line> {
    let mut lines = Vec::new();
    if seen.shown.fit.memory == Switch::Off {
        return lines;
    }
    for section in Section::ALL {
        lines.push(Line::Heading(section));
        let base = base(seen, section);
        let rows: Vec<&Candidate> = seen.shown.rows(section).collect();
        let count = seen.shown.count(section);
        let memory = |at: usize| Line::Memory {
            section,
            at,
            place: base + at as u64 + 1,
        };
        if unfolded(section) {
            let all = count.map_or(rows.len(), |count| count as usize);
            lines.extend((0..all).map(|at| {
                if at < rows.len() {
                    memory(at)
                } else {
                    Line::Pending {
                        section,
                        at,
                        place: base + at as u64 + 1,
                    }
                }
            }));
            continue;
        }
        let (range, _) = folded(seen, section);
        if range.start > 0 {
            lines.push(Line::Above(section, range.start as u64));
        }
        let end = range.end;
        lines.extend(range.map(memory));
        if let Some(after) = count
            .map(|count| count.saturating_sub(end as u64))
            .filter(|&after| after > 0)
        {
            lines.push(Line::More(
                section,
                after,
                lowest(seen, section, &rows, end),
            ));
        }
    }
    lines
}

/// The lowest importance among the memories in the context after the first
/// `from`. The fold line says it only for a picked Alfonso at the limit that
/// applies now, and only when every one of those memories is read and
/// scored.
fn lowest(seen: Seen, section: Section, rows: &[&Candidate], from: usize) -> Option<i64> {
    if section != Section::In || seen.name.is_none() || seen.setting.is_some() {
        return None;
    }
    if (rows.len() as u64) < seen.shown.count(section)? {
        return None;
    }
    let mut low: Option<i64> = None;
    for row in rows.get(from..)? {
        let importance = row.importance.flatten()?;
        low = Some(low.map_or(importance, |low| low.min(importance)));
    }
    low
}

/// How many rows of each section the list needs read, given the lines in
/// sight: a folded section's own rows (and, at another limit, as far as
/// its third new memory), an unfolded one's rows in sight and some beyond.
pub fn wanted(seen: Seen, unfolded: impl Fn(Section) -> bool, in_sight: &[Line]) -> [usize; 2] {
    Section::ALL.map(|section| {
        if unfolded(section) {
            in_sight
                .iter()
                .filter_map(|line| match *line {
                    Line::Memory { section: s, at, .. } | Line::Pending { section: s, at, .. }
                        if s == section =>
                    {
                        Some(at + 1 + READ_AHEAD)
                    }
                    _ => None,
                })
                .max()
                .unwrap_or(0)
        } else {
            let (range, waiting) = folded(seen, section);
            if waiting {
                seen.shown.rows(section).count() + 1
            } else {
                range.end
            }
        }
    })
}

/// Whether the shown ranking needs its next page for the rows wanted.
pub fn needs_page(seen: Seen, wanted: [usize; 2]) -> bool {
    Section::ALL
        .into_iter()
        .zip(wanted)
        .any(|(section, wanted)| seen.shown.more_to_read(section, wanted))
}

/// Whether the setting's ranking, beside another limit's, needs its next
/// page so that every row read of the shown one can be marked new or not.
pub fn setting_needs_page(seen: Seen) -> bool {
    seen.name.is_some()
        && seen.setting.is_some_and(|setting| {
            setting.fit.next.is_some()
                && setting.fit.candidates.len() < seen.shown.fit.candidates.len()
        })
}

/// A memory's kind as the list names it, such as "Project rules" for
/// `PROJECT_RULES`.
pub fn kind_words(category: &str) -> String {
    let words = category
        .rsplit(':')
        .next()
        .unwrap_or(category)
        .replace(['_', '-'], " ")
        .to_lowercase();
    capitalized(&words)
}

pub fn tokens_words(tokens: u64) -> String {
    if tokens == 1 {
        "1 token".into()
    } else {
        format!("{} tokens", number(tokens as f64))
    }
}

pub fn new_at_words(limit: u64) -> String {
    format!("New at {}", number(limit as f64))
}

pub fn above_words(count: u64) -> String {
    format!("{} above", number(count as f64))
}

pub fn more_words(count: u64, lowest: Option<i64>) -> String {
    match lowest {
        Some(importance) => format!(
            "{} more, down to importance {importance}",
            number(count as f64)
        ),
        None => format!("{} more", number(count as f64)),
    }
}

/// What the screen reader says of the project's saved limit, which stands
/// beside the field.
pub fn setting_words(tokens: u64) -> String {
    format!("{SETTING}: {}", tokens_words(tokens))
}

/// What the words in the limit's field read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Nothing, or only spaces.
    Empty,
    /// A limit Magic Context takes.
    Limit(u32),
    /// Anything else: not a whole number, digits grouped wrongly, or a
    /// number outside what Magic Context takes. It is never asked for, and
    /// never moved to the nearest limit that is.
    Invalid,
}

/// Reads the words typed in the limit's field: a whole number from
/// [`LOWEST`] to [`HIGHEST`], its digits written together or grouped in
/// threes by one separator throughout ("20,000", "20.000" or "20 000").
/// A separator anywhere else, such as the point in "1.5", makes the words
/// no limit at all rather than being dropped.
pub fn typed_limit(text: &str) -> Typed {
    let text = text.trim();
    if text.is_empty() {
        return Typed::Empty;
    }
    let plain = if text.contains(',') {
        crate::typed_number::normalize(text)
    } else {
        ungrouped(text).map(std::borrow::Cow::Owned)
    };
    plain
        .filter(|text| text.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|digits| digits.parse::<u64>().ok())
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| (LOWEST..=HIGHEST).contains(value))
        .map_or(Typed::Invalid, Typed::Limit)
}

/// `text`'s digits with their group separators taken out; `None` unless it
/// is digits alone, or a first group of one to three digits and then groups
/// of exactly three, all parted by the same separator.
fn ungrouped(text: &str) -> Option<String> {
    let digits = |group: &str| group.bytes().all(|b| b.is_ascii_digit());
    if digits(text) {
        return Some(text.to_owned());
    }
    let separator = text.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(separator, '.' | ' ' | '\u{a0}' | '\u{202f}') {
        return None;
    }
    let groups: Vec<&str> = text.split(separator).collect();
    let (first, rest) = groups.split_first()?;
    let grouped = (1..=3).contains(&first.len())
        && digits(first)
        && rest.iter().all(|group| group.len() == 3 && digits(group));
    grouped.then(|| groups.concat())
}

#[cfg(test)]
mod tests;
