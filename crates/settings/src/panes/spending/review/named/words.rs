//! The words Budgets uses for a whole budget list switching between this
//! computer's own copy and the shared list: the nouns of each category, the
//! amounts as the settings hold them, the rows of a comparison, and the
//! sentences of its review. Amounts are the settings' exact numbers, never
//! rounded to the cent, and a period a list leaves out is never shown as a
//! zero.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::super::super::draft::Changes;
use super::super::super::named_maps::{Category, Intent, Kind};
use super::super::super::{ALFONSOS, Named, PROJECTS, SIGN_INS, Span, money};
use super::super::{BACK, CANCEL, CURRENT, NEW, NO_LIMIT, USE_DEFAULT};
use super::{Comparison, Period, Row};

/// The review's primary control that keeps a local copy.
pub const USE_LOCAL: &str = "Use local budgets";
/// The review's primary control that goes back to the shared list.
pub const USE_SHARED: &str = "Use shared budgets";
/// The stale review's control that asks for a new review.
pub const REVIEW_AGAIN: &str = "Review again";
/// The column of what the shared list holds now.
pub const SHARED_NOW: &str = "Shared now";
/// The column of what this computer holds, or would hold.
pub const ON_THIS_COMPUTER: &str = "On this computer";
/// The headline of a stale review whose fresh read isn't matched yet.
pub const COULD_NOT_CHECK: &str = "Couldn\u{2019}t check the shared budgets.";
/// The headline of a copy whose amounts all equal the shared ones.
pub const AMOUNTS_MATCH: &str = "The amounts match. This computer will keep its own copy.";
/// The headline of a switch back whose amounts all equal the local ones.
pub const ALREADY_MATCH: &str = "The amounts here already match the shared budgets.";
/// The sentence a standalone switch back ends with.
pub const OTHERS_STAY: &str = "Other budget categories won\u{2019}t change.";
/// The bold lead of the line under an open row of a shared category.
pub const THIS_COMPUTER: &str = "This computer";
/// Where the draft's changes go, after the count in the bar under the list.
pub const HERE: &str = "This computer";
/// Why a list can't go back to the shared one while other work is open.
pub const FINISH_FIRST: &str = "Save or discard your other changes first.";

/// The title of a review of one list alone.
pub fn title(category: Category, kind: Kind) -> String {
    let nouns = nouns(category);
    match kind {
        Kind::SharedCopy => format!("Use local {} budgets?", nouns.one),
        Kind::Restore => format!("Use shared {} budgets?", nouns.one),
        Kind::LocalEdit => nouns.section.to_owned(),
    }
}

/// The words a category's things go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nouns {
    /// One of them, as a sentence says it: "project".
    pub one: &'static str,
    /// Several, as a sentence says them: "projects".
    pub many: &'static str,
    /// The head of a comparison's first column: "Project".
    pub label: &'static str,
    /// The page's title of the section: "Projects".
    pub section: &'static str,
}

pub fn nouns(category: Category) -> Nouns {
    match category {
        Category::Project => Nouns {
            one: "project",
            many: "projects",
            label: "Project",
            section: PROJECTS,
        },
        Category::Alfonso => Nouns {
            one: "Fonso",
            many: "Fonsos",
            label: "Fonso",
            section: ALFONSOS,
        },
        Category::SignIn => Nouns {
            one: "sign-in",
            many: "sign-ins",
            label: "Sign-in",
            section: SIGN_INS,
        },
    }
}

/// A count as a sentence says it: one to nine in words, then figures.
pub fn count_words(count: usize) -> String {
    const WORDS: [&str; 10] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    WORDS
        .get(count)
        .map_or_else(|| count.to_string(), |word| (*word).to_owned())
}

fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        count_words(count),
        if count == 1 { one } else { many }
    )
}

/// The names a comparison gives its entries: the page's name for each id,
/// told apart by the line under it where two share a name, then by number,
/// and a numbered stand-in for an id the page can't name. The numbers
/// follow the ids' order, so one review keeps them as long as it lists the
/// same entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    names: BTreeMap<String, String>,
    head: String,
}

impl Labels {
    /// `named` is what the page names this category's things by; `ids` is
    /// every entry the review mentions, from both lists.
    pub fn new<'a>(
        category: Category,
        named: &[Named],
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let nouns = nouns(category);
        let ids: BTreeSet<&str> = ids.into_iter().collect();
        let found: BTreeMap<&str, &Named> = ids
            .iter()
            .filter_map(|id| Some((*id, named.iter().find(|named| named.id == *id)?)))
            .collect();
        let shared_name = |name: &str| found.values().filter(|n| n.name == name).count() > 1;
        let mut names = BTreeMap::new();
        let mut taken: BTreeMap<String, usize> = BTreeMap::new();
        let mut unnamed = 0;
        for id in &ids {
            let label = match found.get(id) {
                Some(named) => match &named.about {
                    Some(about) if shared_name(&named.name) => format!("{} ({about})", named.name),
                    _ => named.name.clone(),
                },
                None => {
                    unnamed += 1;
                    format!("Unnamed {} {unnamed}", nouns.one)
                }
            };
            let seen = taken.entry(label.clone()).or_default();
            *seen += 1;
            let label = if *seen > 1 {
                format!("{label} ({seen})")
            } else {
                label
            };
            names.insert((*id).to_owned(), label);
        }
        // A project's workspace heads the column when every entry is in it.
        let places: BTreeSet<Option<&str>> = ids
            .iter()
            .map(|id| found.get(id).and_then(|named| named.about.as_deref()))
            .collect();
        let head = match (category, places.iter().next()) {
            (Category::Project, Some(Some(place))) if places.len() == 1 => {
                format!("{} \u{b7} {place}", nouns.label)
            }
            _ => nouns.label.to_owned(),
        };
        Self { names, head }
    }

    /// The name of entry `id`.
    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.names.get(id).map_or(id, String::as_str)
    }

    /// The head of the comparison's first column.
    pub fn head(&self) -> &str {
        &self.head
    }
}

/// The default daily and monthly limits that apply to every Alfonso (an
/// agent the person runs) without its own. An Alfonso's period with no
/// amount of its own takes these, on each side of a comparison: none where
/// they aren't known, so that side says only that it uses the default.
pub type Defaults = Option<(Option<u64>, Option<u64>)>;

/// One side of a comparison's amounts, and how a missing period reads.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    category: Category,
    default: Defaults,
}

impl Side {
    pub fn new(category: Category, default: Defaults) -> Self {
        Self { category, default }
    }

    fn default_of(self, span: Span) -> Option<Option<u64>> {
        self.default.map(|(day, month)| match span {
            Span::Day => day,
            Span::Month => month,
        })
    }

    /// A period's amount in a table: to the cent, or the exact number.
    fn full(self, span: Span, value: Option<&Value>) -> String {
        match value {
            Some(value) => dollars(value, false),
            None => self.missing(span),
        }
    }

    /// A period's amount where whole dollars drop their cents.
    fn short(self, span: Span, value: Option<&Value>) -> String {
        match value {
            Some(value) => dollars(value, true),
            None => self.missing(span),
        }
    }

    /// An entry with no amount in either period.
    fn nothing(self) -> String {
        match self.category {
            Category::Alfonso => USE_DEFAULT.into(),
            _ => NO_LIMIT.into(),
        }
    }

    fn missing(self, span: Span) -> String {
        match self.category {
            Category::Alfonso => match self.default_of(span) {
                Some(Some(cents)) => format!("{USE_DEFAULT} \u{b7} {}", money::dollars(cents)),
                Some(None) => format!("{USE_DEFAULT} \u{b7} {NO_LIMIT}"),
                None => USE_DEFAULT.into(),
            },
            _ => NO_LIMIT.into(),
        }
    }

    /// A period's amount inside a sentence.
    fn said(self, value: Option<&Value>) -> String {
        match (value, self.category) {
            (Some(value), _) => dollars(value, true),
            (None, Category::Alfonso) => "the default".into(),
            (None, _) => "no limit".into(),
        }
    }
}

/// A settings amount in dollars as written, keeping every digit it has:
/// "$1,234.50", or with `short` "$10" for a whole number of dollars. A
/// part of a cent is shown, never rounded away.
pub fn dollars(value: &Value, short: bool) -> String {
    let text = match value {
        Value::Number(number) => number.to_string(),
        other => return other.to_string(),
    };
    if text.contains(['e', 'E', '-']) {
        // No plain decimal spelling: say the number exactly as it is held.
        return format!("${text}");
    }
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let part = part.trim_end_matches('0');
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    match part.len() {
        0 if short => format!("${grouped}"),
        0..=2 => format!("${grouped}.{part:0<2}"),
        _ => format!("${grouped}.{part}"),
    }
}

/// The settings' dollars for an amount in cents.
fn cents_value(cents: u64) -> Value {
    money::usd(cents)
}

fn period_word(span: Span) -> &'static str {
    match span {
        Span::Day => "daily",
        Span::Month => "monthly",
    }
}

fn period_noun(span: Span) -> &'static str {
    match span {
        Span::Day => "day",
        Span::Month => "month",
    }
}

/// One value that differs between the two sides: a period, or an entry
/// added or removed with no amounts of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed<'a> {
    pub id: &'a str,
    pub span: Option<Span>,
    pub before: Option<&'a Value>,
    pub after: Option<&'a Value>,
}

/// Every value the comparison changes, in its order. A period edited to the
/// amount it already had changes nothing and isn't counted.
pub fn changed(comparison: &Comparison) -> Vec<Changed<'_>> {
    let mut out = Vec::new();
    for row in &comparison.rows {
        let before = out.len();
        out.extend(row.periods.iter().filter(|p| p.changed).map(|p| Changed {
            id: &row.id,
            span: Some(p.span),
            before: p.before.as_ref(),
            after: p.after.as_ref(),
        }));
        if out.len() == before && row.had_entry != row.has_entry {
            out.push(Changed {
                id: &row.id,
                span: None,
                before: None,
                after: None,
            });
        }
    }
    out
}

/// The span every change is in, if they share one.
fn one_span(changes: &[Changed<'_>]) -> Option<Span> {
    let first = changes.first()?.span?;
    changes
        .iter()
        .all(|change| change.span == Some(first))
        .then_some(first)
}

/// One line of a comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: String,
    /// The left column's amount, then the right's.
    pub cells: [String; 2],
    /// Whether the right column's amount is one the person changed or that
    /// changes.
    pub strong: bool,
}

/// A comparison as the review lays it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// The first column's head, then the two amounts' columns.
    pub head: [String; 3],
    pub lines: Vec<Line>,
}

impl Table {
    /// What a screen reader says for line `at`.
    pub fn spoken(&self, at: usize) -> String {
        self.lines.get(at).map_or_else(String::new, |line| {
            format!(
                "{}. {}: {}. {}: {}.",
                line.label, self.head[1], line.cells[0], self.head[2], line.cells[1]
            )
        })
    }
}

/// The comparison's lines: an entry with a period edited or changed takes a
/// line for each period, amounts to the cent; any other entry one line with
/// both periods, whole dollars short. An entry with no amounts on either
/// side still has its line.
pub fn table(
    labels: &Labels,
    comparison: &Comparison,
    heads: [&str; 2],
    sides: [Side; 2],
) -> Table {
    let mut lines = Vec::new();
    for row in &comparison.rows {
        let name = labels.name(&row.id);
        let marked = row.periods.iter().any(|p| p.edited || p.changed);
        if marked {
            lines.extend(row.periods.iter().map(|p| Line {
                label: format!("{name} \u{b7} {}", period_word(p.span)),
                cells: [
                    sides[0].full(p.span, p.before.as_ref()),
                    sides[1].full(p.span, p.after.as_ref()),
                ],
                strong: p.edited || p.changed,
            }));
            continue;
        }
        lines.push(joined(name, row, sides));
    }
    Table {
        head: [labels.head().to_owned(), heads[0].into(), heads[1].into()],
        lines,
    }
}

fn joined(name: &str, row: &Row, sides: [Side; 2]) -> Line {
    let periods: Vec<&Period> = row.periods.iter().collect();
    let label = match periods.as_slice() {
        [] => name.to_owned(),
        [one] => format!("{name} \u{b7} {}", period_word(one.span)),
        _ => format!(
            "{name} \u{b7} {}",
            periods
                .iter()
                .map(|p| period_word(p.span))
                .collect::<Vec<_>>()
                .join(" / ")
        ),
    };
    let cell = |side: Side, before: bool| -> String {
        if periods.is_empty() {
            return side.nothing();
        }
        periods
            .iter()
            .map(|p| {
                side.short(
                    p.span,
                    if before {
                        p.before.as_ref()
                    } else {
                        p.after.as_ref()
                    },
                )
            })
            .collect::<Vec<_>>()
            .join(" / ")
    };
    Line {
        label,
        cells: [cell(sides[0], true), cell(sides[1], false)],
        strong: false,
    }
}

/// The amber note beside a review: its bold lead, then the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub lead: String,
    pub rest: String,
}

impl Note {
    pub fn words(&self) -> String {
        format!("{} {}", self.lead, self.rest)
    }
}

/// What making a local copy means for the category.
pub fn copy_note(category: Category) -> Note {
    let nouns = nouns(category);
    Note {
        lead: format!("All {} will use local limits.", nouns.many),
        rest: format!(
            "This computer won\u{2019}t follow new or updated shared {} budgets until you \
             switch back.",
            nouns.one
        ),
    }
}

/// A review of one list: what the dialog or the list's part of a longer
/// review says over and under its comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub title: String,
    pub headline: String,
    pub about: String,
    pub table: Table,
    pub note: Option<Note>,
    pub footnote: Option<String>,
}

/// The sentence that sums up what changes: one period from and to, or how
/// many limits change.
fn sum_up(labels: &Labels, changes: &[Changed<'_>], sides: [Side; 2], none: &str) -> String {
    match changes {
        [] => none.to_owned(),
        [
            Changed {
                id,
                span: Some(span),
                before,
                after,
            },
        ] => format!(
            "{} goes from {} to {} a {}.",
            labels.name(id),
            sides[0].said(*before),
            sides[1].said(*after),
            period_noun(*span)
        ),
        _ => {
            let span =
                one_span(changes).map_or(String::new(), |span| format!("{} ", period_word(span)));
            format!(
                "{} {span}{} will change here.",
                capital(&count_words(changes.len())),
                if changes.len() == 1 {
                    "limit"
                } else {
                    "limits"
                }
            )
        }
    }
}

/// What the copy changes after copying, as its sentence ends.
fn copy_target(labels: &Labels, changes: &[Changed<'_>]) -> Option<String> {
    let first = changes.first()?;
    let name = labels.name(first.id);
    let same_entry = changes.iter().all(|change| change.id == first.id);
    Some(match (changes.len(), first.span) {
        (1, Some(span)) => format!("{name}\u{2019}s {} limit", period_word(span)),
        (1, None) => format!("{name}\u{2019}s budget"),
        (2, _) if same_entry => format!("{name}\u{2019}s daily and monthly limits"),
        (count, _) => plural(count, "limit", "limits"),
    })
}

/// What the shared list changed since an earlier review, as the next
/// copy's sentence names it.
fn since_words(labels: &Labels, since: &Comparison, sides: [Side; 2]) -> Option<String> {
    let changes = changed(since);
    Some(match changes.as_slice() {
        [] => return None,
        [
            Changed {
                id,
                span: Some(span),
                after: Some(after),
                ..
            },
        ] => format!(
            "the new {} {} limit for {}",
            sides[1].said(Some(after)),
            period_word(*span),
            labels.name(id)
        ),
        [
            Changed {
                id,
                span: Some(span),
                after: None,
                ..
            },
        ] => format!(
            "the removal of {}\u{2019}s shared {} limit",
            labels.name(id),
            period_word(*span)
        ),
        [Changed { id, span: None, .. }] => {
            format!("the change to {}\u{2019}s shared budget", labels.name(id))
        }
        _ => format!("{} updated shared limits", count_words(changes.len())),
    })
}

/// How many entries the shared list holds, as the copy's sentence counts
/// them.
fn shared_entries(comparison: &Comparison) -> usize {
    comparison.rows.iter().filter(|row| row.had_entry).count()
}

/// A local copy of the shared list with the person's changes: the
/// comparison holds every entry and period of both lists. `since` is what
/// the shared list changed since the review this one replaces.
pub fn copy(
    category: Category,
    labels: &Labels,
    comparison: &Comparison,
    sides: [Side; 2],
    since: Option<&Comparison>,
) -> Said {
    let nouns = nouns(category);
    let changes = changed(comparison);
    let headline = sum_up(labels, &changes, sides, AMOUNTS_MATCH);
    let lead = match shared_entries(comparison) {
        0 => format!("This computer will start its own {} budgets", nouns.one),
        1 => format!(
            "This computer will copy the one shared {} budget",
            nouns.one
        ),
        count => format!(
            "This computer will copy all {} shared {} budgets",
            count_words(count),
            nouns.one
        ),
    };
    let copied = match copy_target(labels, &changes) {
        Some(target) => format!("{lead}, then change {target}."),
        None => format!("{lead}."),
    };
    let about = match since.and_then(|since| since_words(labels, since, sides)) {
        Some(since) => format!("This copy includes {since}. No other computer will change."),
        None => format!("{copied} No other computer will change."),
    };
    Said {
        title: title(category, Kind::SharedCopy),
        headline,
        about,
        table: table(labels, comparison, [SHARED_NOW, ON_THIS_COMPUTER], sides),
        note: Some(copy_note(category)),
        footnote: None,
    }
}

/// A change to a list this computer already keeps: every entry and period
/// of the list before and after.
pub fn local(
    category: Category,
    labels: &Labels,
    comparison: &Comparison,
    sides: [Side; 2],
) -> Said {
    let changes = changed(comparison);
    Said {
        title: title(category, Kind::LocalEdit),
        headline: sum_up(labels, &changes, sides, AMOUNTS_MATCH),
        about: String::new(),
        table: table(labels, comparison, [CURRENT, NEW], sides),
        note: None,
        footnote: None,
    }
}

/// Going back to the shared list: `comparison` holds the entries that
/// change, and `whole` every entry of both lists, for what stays the same.
/// `alone` when nothing else changes in the same review.
pub fn restore(
    category: Category,
    labels: &Labels,
    comparison: &Comparison,
    whole: Option<&Comparison>,
    sides: [Side; 2],
    alone: bool,
) -> Said {
    let nouns = nouns(category);
    let changes = changed(comparison);
    let headline = match changes.len() {
        0 => ALREADY_MATCH.to_owned(),
        count => {
            let span =
                one_span(&changes).map_or(String::new(), |span| format!("{} ", period_word(span)));
            format!(
                "{} {span}{} will change here.",
                capital(&count_words(count)),
                if count == 1 { "limit" } else { "limits" }
            )
        }
    };
    let same = whole.and_then(|whole| unchanged(labels, whole, category));
    let footnote = match (same, alone) {
        (Some(same), true) => Some(format!("{same} {OTHERS_STAY}")),
        (Some(same), false) => Some(same),
        (None, true) => Some(OTHERS_STAY.to_owned()),
        (None, false) => None,
    };
    Said {
        title: title(category, Kind::Restore),
        headline,
        about: format!(
            "This computer will discard its local {} budgets and follow current and future \
             shared limits for every {}.",
            nouns.one, nouns.one
        ),
        table: table(labels, comparison, [ON_THIS_COMPUTER, SHARED_NOW], sides),
        note: None,
        footnote,
    }
}

/// What a switch back leaves with the same amounts: the entries no period
/// of which changes, named while there are few, and the other periods of
/// the entries that change.
fn unchanged(labels: &Labels, whole: &Comparison, category: Category) -> Option<String> {
    let entry_changes =
        |row: &Row| row.had_entry != row.has_entry || row.periods.iter().any(|p| p.changed);
    let same: Vec<&Row> = whole
        .rows
        .iter()
        .filter(|row| !entry_changes(row))
        .collect();
    let moving: Vec<&Row> = whole.rows.iter().filter(|row| entry_changes(row)).collect();
    let mut parts: Vec<(String, bool)> = Vec::new();
    match same.as_slice() {
        [] => {}
        rows if rows.len() <= 3 => {
            let names: Vec<&str> = rows.iter().map(|row| labels.name(&row.id)).collect();
            parts.push((join(&names), names.len() > 1));
        }
        rows => parts.push((
            format!("{} other {}", count_words(rows.len()), nouns(category).many),
            true,
        )),
    }
    let kept = |span: Span| {
        moving
            .iter()
            .flat_map(|row| &row.periods)
            .filter(move |p| p.span == span)
    };
    let whole_span = [Span::Day, Span::Month].into_iter().find(|span| {
        kept(*span).next().is_some()
            && kept(*span).all(|p| !p.changed)
            && whole
                .rows
                .iter()
                .flat_map(|row| &row.periods)
                .filter(|p| p.span == *span)
                .all(|p| !p.changed)
    });
    match whole_span {
        Some(span) => parts.push((format!("all {} limits", period_word(span)), true)),
        None => {
            let count = moving
                .iter()
                .flat_map(|row| &row.periods)
                .filter(|p| !p.changed && p.before.is_some())
                .count();
            if count > 0 {
                parts.push((
                    format!(
                        "{} other {}",
                        count_words(count),
                        if count == 1 { "limit" } else { "limits" }
                    ),
                    count > 1,
                ));
            }
        }
    }
    let many = parts.len() > 1 || parts.first().is_some_and(|(_, many)| *many);
    let names: Vec<&str> = parts.iter().map(|(words, _)| words.as_str()).collect();
    (!names.is_empty()).then(|| {
        format!(
            "{} {} the same amounts.",
            capital(&join(&names)),
            if many { "have" } else { "has" }
        )
    })
}

/// Names in a sentence: "A", "A and B", "A, B and C".
fn join(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What a stale review says: the shared list changed after it was shown,
/// so nothing it showed can be approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaleSaid {
    pub title: String,
    pub headline: String,
    pub about: String,
    /// False when the kept changes can't be reviewed again.
    pub again: bool,
}

/// `shared` is what the shared list changed between the review and the
/// current read, none when no current read matches; `intent` is the change
/// the draft still holds.
pub fn stale(
    category: Category,
    labels: &Labels,
    shared: Option<&Comparison>,
    intent: &Intent,
    sides: [Side; 2],
) -> StaleSaid {
    let nouns = nouns(category);
    let headline = match shared {
        None => COULD_NOT_CHECK.to_owned(),
        Some(shared) => {
            let changes = changed(shared);
            match changes.as_slice() {
                [] => "The shared amounts match what you reviewed.".to_owned(),
                [
                    Changed {
                        id,
                        span: Some(span),
                        before,
                        after,
                    },
                ] => format!(
                    "{}\u{2019}s {} limit changed from {} to {}.",
                    labels.name(id),
                    period_word(*span),
                    sides[0].said(*before),
                    sides[1].said(*after)
                ),
                [Changed { id, span: None, .. }] => {
                    format!("{}\u{2019}s shared budget changed.", labels.name(id))
                }
                _ => format!(
                    "{} shared limits changed.",
                    capital(&count_words(changes.len()))
                ),
            }
        }
    };
    let (kept, many) = kept(category, labels, intent);
    let about = if intent.is_stale() {
        format!(
            "Nothing was saved. {kept} can\u{2019}t be reviewed again because this \
             computer\u{2019}s {} budgets changed.",
            nouns.one
        )
    } else {
        let ending = match intent.kind() {
            Kind::SharedCopy => "making a local copy",
            Kind::LocalEdit => "saving your local budgets",
            Kind::Restore => "switching back",
        };
        format!(
            "Nothing was saved. {kept} {} still in the draft. Review again to see the updated \
             budgets before {ending}.",
            if many { "are" } else { "is" }
        )
    };
    StaleSaid {
        title: format!("Shared {} budgets changed", nouns.one),
        headline,
        about,
        again: !intent.is_stale(),
    }
}

/// The change the draft keeps, named: one period's amount, or how many.
fn kept(category: Category, labels: &Labels, intent: &Intent) -> (String, bool) {
    if intent.kind() == Kind::Restore {
        return ("Your switch to shared budgets".into(), false);
    }
    let periods: Vec<(&str, Span, Option<u64>)> = intent
        .rows()
        .iter()
        .flat_map(|(id, changes): &(String, Changes)| {
            [(Span::Day, changes.day), (Span::Month, changes.month)]
                .into_iter()
                .filter_map(move |(span, change)| Some((id.as_str(), span, change?)))
        })
        .collect();
    match periods.as_slice() {
        [(id, span, Some(cents))] => (
            format!(
                "Your {} {} limit for {}",
                dollars(&cents_value(*cents), true),
                period_word(*span),
                labels.name(id)
            ),
            false,
        ),
        [(id, span, None)] if category == Category::Alfonso => (
            format!(
                "Your change of {}\u{2019}s {} limit to the default",
                labels.name(id),
                period_word(*span)
            ),
            false,
        ),
        [(id, span, None)] => (
            format!(
                "Your removal of {}\u{2019}s {} limit",
                labels.name(id),
                period_word(*span)
            ),
            false,
        ),
        many => (
            format!("Your {} changes", count_words(many.len())),
            many.len() != 1,
        ),
    }
}

/// The bar's line for a draft whose one change is one period of a list:
/// the entry, the period, and from and to.
pub fn foot_line(labels: &Labels, comparison: &Comparison, sides: [Side; 2]) -> Option<String> {
    match changed(comparison).as_slice() {
        [
            Changed {
                id,
                span: Some(span),
                before,
                after,
            },
        ] => Some(format!(
            "{} \u{b7} {}: {} \u{2192} {}",
            labels.name(id),
            super::super::Field::Period(*span).label(),
            sides[0].full(*span, *before),
            sides[1].full(*span, *after)
        )),
        _ => None,
    }
}

/// The two controls of a review of one list alone, in the foot's order.
pub fn controls(kind: Kind) -> [&'static str; 2] {
    match kind {
        Kind::Restore => [CANCEL, USE_SHARED],
        Kind::SharedCopy | Kind::LocalEdit => [BACK, USE_LOCAL],
    }
}

/// The section's line under its title: its bold lead, then the rest.
pub fn explanation(category: Category, local: bool, editing: bool) -> Note {
    let one = nouns(category).one;
    match (local, editing) {
        (true, _) => Note {
            lead: "Set here.".into(),
            rest: format!("Shared changes to {one} budgets don\u{2019}t apply on this computer."),
        },
        (false, true) => Note {
            lead: "Shared.".into(),
            rest: format!("Editing one {one} here makes all {one} budgets local."),
        },
        (false, false) => Note {
            lead: "Shared.".into(),
            rest: format!("This computer follows changes to {one} budgets."),
        },
    }
}

/// The section's control that switches the list back to the shared one.
pub fn restore_control(category: Category) -> String {
    format!("Use shared {} budgets\u{2026}", nouns(category).one)
}

/// The line under an open row's name while its list is the shared one.
pub fn copy_lead(category: Category) -> String {
    format!(
        "Other {} limits will be copied as they are.",
        nouns(category).one
    )
}

/// What the shared list holds for an entry whose local amounts differ, as
/// the line under its name ends: "Shared: $10/day".
pub fn shared_detail(
    category: Category,
    local: Option<&Value>,
    shared: Option<&Value>,
) -> Option<String> {
    let parts: Vec<String> = [
        (Span::Day, super::super::super::settings::DAY),
        (Span::Month, super::super::super::settings::MONTH),
    ]
    .into_iter()
    .filter_map(|(span, key)| {
        let mine = local.and_then(|row| row.get(key));
        let theirs = shared.and_then(|row| row.get(key));
        if super::same_amount(mine, theirs) {
            return None;
        }
        Some(match (theirs, category) {
            (Some(value), _) => format!("{}/{}", dollars(value, true), period_noun(span)),
            (None, Category::Alfonso) => format!("default {} limit", period_word(span)),
            (None, _) => format!("no {} limit", period_word(span)),
        })
    })
    .collect();
    (!parts.is_empty()).then(|| format!("Shared: {}", parts.join(", ")))
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
