//! The rows, captions and controls of an artifacts list, without a window.

use crate::clock::Zone;
use std::borrow::Borrow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::model::{Agent, Model, last_activity};
use crate::panes::empty::{Empty, Quiet};
use crate::wire::artifacts::{Kind, Picked, Review, Row};
use crate::wire::reviews::Note;

pub mod join;
pub mod plan;

pub use join::Joined;
pub use plan::{Facts, Plan, compatible, is_place, plan_of_key, view_key};

/// What the window says when a jump from an Alfonso's own list would show
/// that Alfonso's artifacts in the Artifacts place, and the window's rail
/// filter leaves that Alfonso out.
pub const OUTSIDE_FILTERS: &str = "That Fonso is outside this window\u{2019}s filters.";

/// When this computer last marked each review's replies seen, in milliseconds
/// since the epoch. A later agent reply, or a reply on a review with no record,
/// is new, as on the phone. The reader marks reviews seen when it shows them.
#[derive(Default)]
pub struct SeenReviews {
    opened: HashMap<String, i64>,
    /// Where the record is kept; none without a configuration folder.
    file: Option<PathBuf>,
}

impl SeenReviews {
    /// Loads the existing record from the app's configuration folder.
    pub fn load(dir: Option<&Path>) -> Self {
        let file = dir.map(|dir| dir.join("reviews-seen.json"));
        let opened = file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { opened, file }
    }

    /// Whether `review` has a reply from the agent this computer has not shown.
    pub fn new_replies(&self, review: &Review) -> bool {
        (review.last_agent_reply_at).is_some_and(|reply| self.is_new(&review.id, reply))
    }

    /// Whether this computer hasn't shown the replies on review `id` since `at`.
    pub fn is_new(&self, id: &str, at: i64) -> bool {
        self.opened.get(id).is_none_or(|&opened| at > opened)
    }

    /// Records that this computer showed the review `id` at `now`. The app
    /// writes what [`Self::to_save`] gives.
    pub fn open(&mut self, id: &str, now: i64) {
        self.opened.insert(id.to_owned(), now);
    }

    /// The file of the record and what it holds now; none without a
    /// configuration folder.
    pub fn to_save(&self) -> Option<(&Path, Vec<u8>)> {
        let bytes = serde_json::to_vec_pretty(&self.opened).expect("the times serialize");
        Some((self.file.as_deref()?, bytes))
    }
}

/// What the Artifacts place's list is narrowed to, within the window's rail
/// filter. Each window holds its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PlaceFilter {
    #[default]
    Everything,
    /// One project's, by id.
    Project(String),
    /// One Alfonso's, by agent id.
    Alfonso(String),
}

const EVERY_ARTIFACT: &str = "Every artifact";

/// An entry and the filter it sets. The current filter is marked "Showing".
pub struct FilterChoice {
    pub filter: PlaceFilter,
    pub title: String,
    pub detail: &'static str,
}

/// The three groups of choices in the filter picker, in display order.
pub struct FilterChoices<'a> {
    pub everything: FilterChoice,
    pub projects: Vec<FilterChoice>,
    pub alfonsos: Vec<(&'a Agent, FilterChoice)>,
}

/// What the place can show: all artifacts, each distinct project by name,
/// and each Alfonso. The caller supplies the Alfonsos of the rail's scope
/// in the rail's order, which the picker shares.
pub fn filter_choices<'a>(alfonsos: &[&'a Agent], showing: &PlaceFilter) -> FilterChoices<'a> {
    let choice = |filter, title| FilterChoice {
        detail: if showing == &filter { "Showing" } else { "" },
        filter,
        title,
    };
    let mut projects = Vec::new();
    for agent in alfonsos {
        if let Some(id) = &agent.project_id
            && !projects.iter().any(|(known, _)| known == id)
        {
            projects.push((id.clone(), agent.project.clone()));
        }
    }
    projects.sort_by_key(|(_, name)| name.to_lowercase());
    FilterChoices {
        everything: choice(PlaceFilter::Everything, EVERY_ARTIFACT.into()),
        projects: projects
            .into_iter()
            .map(|(id, name)| choice(PlaceFilter::Project(id), name))
            .collect(),
        alfonsos: alfonsos
            .iter()
            .map(|&agent| {
                (
                    agent,
                    choice(PlaceFilter::Alfonso(agent.id.clone()), agent.name.clone()),
                )
            })
            .collect(),
    }
}

/// The fleet's name for a project, else the last folder of its root.
fn project_name(project: Option<&str>, root: Option<&str>, model: &Model) -> String {
    let named = project.and_then(|id| {
        model
            .agents
            .iter()
            .find(|a| a.project_id.as_deref() == Some(id))
    });
    match (
        named,
        root.map(|root| crate::paths::name(root.trim_end_matches(['/', '\\'])))
            .filter(|folder| !folder.is_empty()),
    ) {
        (Some(agent), _) => agent.project.clone(),
        (None, Some(folder)) => folder.to_string(),
        (None, None) => "No project".into(),
    }
}

/// What the place's filter shows, in words.
fn filter_words(filter: &PlaceFilter, model: &Model) -> String {
    match filter {
        PlaceFilter::Everything => EVERY_ARTIFACT.into(),
        PlaceFilter::Project(project) => project_name(Some(project), None, model),
        PlaceFilter::Alfonso(agent) => model
            .agent(agent)
            .map_or_else(|| agent.clone(), |a| a.name.clone()),
    }
}

/// The project a scope's row is kept under, by id.
fn project_of(row: &Row) -> Option<&str> {
    row.owner
        .as_ref()
        .and_then(|owner| owner.project.as_deref())
}

fn is_new(row: &Row, seen: &SeenReviews) -> bool {
    row.review
        .as_ref()
        .is_some_and(|review| seen.new_replies(review))
}

/// Reviews with new replies first, then the rest, preserving the read's
/// newest-first order in each. In a list of the place's, the rest are kept
/// together by project, with projects in the order of their newest row.
pub fn rows<'a, R: Borrow<Row>>(key: &str, read: &'a [R], seen: &SeenReviews) -> Vec<&'a R> {
    let (new, rest): (Vec<_>, Vec<_>) = read.iter().partition(|&row| is_new(row.borrow(), seen));
    if !is_place(key) {
        return new.into_iter().chain(rest).collect();
    }
    let mut projects: Vec<(Option<&str>, Vec<&R>)> = Vec::new();
    for row in rest {
        let project = project_of(row.borrow());
        match projects.iter_mut().find(|(p, _)| *p == project) {
            Some((_, rows)) => rows.push(row),
            None => projects.push((project, vec![row])),
        }
    }
    new.into_iter()
        .chain(projects.into_iter().flat_map(|(_, rows)| rows))
        .collect()
}

/// The held row while it is still listed, else the first row.
pub fn picked<'a, R: Borrow<Row>>(rows: &[&'a R], held: Option<&str>) -> Option<&'a R> {
    held.and_then(|id| rows.iter().copied().find(|&r| r.borrow().id == id))
        .or_else(|| rows.first().copied())
}

/// Keeps the chosen row under this list's key, apart from other lists.
pub fn pick(held: &mut Picked, key: &str, id: &str) {
    held.by_agent.insert(key.to_string(), id.to_string());
}

/// The row `by` places from the picked one, or the first or last for
/// `isize::MIN` and `isize::MAX`. An empty list has no row to pick.
pub fn step<'a, R: Borrow<Row>>(rows: &[&'a R], held: Option<&str>, by: isize) -> Option<&'a R> {
    let current = &picked(rows, held)?.borrow().id;
    let at = rows.iter().position(|&r| r.borrow().id == *current);
    let at = at.unwrap_or(0);
    let last = rows.len() as isize - 1;
    let next = match by {
        isize::MIN => 0,
        isize::MAX => last,
        by => (at as isize + by).clamp(0, last),
    };
    Some(rows[next as usize])
}

/// What the reading dialog shows for `row`: the artifact a row is, or the
/// artifact or file a review is of. A review of a code change, or of
/// something this app doesn't know, has nothing the dialog can read; the
/// reader beside the Artifacts place's list draws that review.
pub fn reading(row: &Row) -> Option<crate::history::Document> {
    use crate::history::Document;
    use crate::wire::artifacts::Subject;

    match (&row.artifact, &row.review) {
        (_, Some(review)) => match &review.subject {
            Subject::Artifact { artifact, .. } => Some(Document::Artifact {
                id: artifact.clone(),
            }),
            Subject::File { path } => Some(Document::File {
                path: path.clone(),
                line: None,
                last_line: None,
                from: None,
            }),
            Subject::Diff | Subject::Other(_) => None,
        },
        (Some(record), None) => Some(Document::Artifact {
            id: record.artifact_id.clone(),
        }),
        (None, None) => None,
    }
}

/// Where the row a reading dialog shows stands among the rows of its list
/// the dialog can show ([`reading`]), in the list's order, with the rows on
/// either side. At an end there is none on that side: the list doesn't
/// wrap.
pub struct Steps<'a> {
    at: usize,
    of: usize,
    /// The row before, absent at the start.
    pub previous: Option<&'a Row>,
    /// The row after, absent at the end.
    pub next: Option<&'a Row>,
}

impl Steps<'_> {
    /// Where the row stands, as the dialog's head says it: "3 of 50".
    pub fn label(&self) -> String {
        format!("{} of {}", self.at + 1, self.of)
    }
}

/// The steps around row `shown` of `rows`, the list as [`rows`] orders it.
/// Absent when the list no longer holds the row, or holds no other row the
/// dialog can show.
pub fn steps<'a, R: Borrow<Row>>(rows: &[&'a R], shown: &str) -> Option<Steps<'a>> {
    let readable: Vec<&Row> = rows
        .iter()
        .map(|&row| row.borrow())
        .filter(|row| reading(row).is_some())
        .collect();
    let at = readable.iter().position(|row| row.id == shown)?;
    (readable.len() > 1).then(|| Steps {
        at,
        of: readable.len(),
        previous: at.checked_sub(1).map(|i| readable[i]),
        next: readable.get(at + 1).copied(),
    })
}

/// The filter chip's visible and screen-reader words.
pub struct FilterChip {
    pub title: String,
    pub label: String,
}

/// A control can show the chosen filter before its list is ready to draw.
pub fn filter_chip(filter: &PlaceFilter, model: &Model) -> FilterChip {
    let title = filter_words(filter, model);
    let label = format!("Showing {title}. Show another project or Fonso");
    FilterChip { title, label }
}

/// The older-page control's visible and screen-reader words.
pub struct More {
    pub title: &'static str,
    pub label: &'static str,
}

/// What an answered list shows, even if a later read failed.
pub struct List {
    pub filter: Option<FilterChip>,
    pub rows: Vec<ListRow>,
    pub empty: Option<Quiet>,
    pub more: Option<More>,
    pub failed: Option<&'static str>,
}

/// One row to draw, with the caption that stands immediately before it. The
/// text on its card is made only when [`Self::card`] is called, since only
/// the rows near sight are drawn.
pub struct ListRow {
    row: Arc<Row>,
    pub caption: Option<String>,
    picked: bool,
    new_replies: bool,
}

impl ListRow {
    pub fn id(&self) -> &str {
        &self.row.id
    }

    /// The card in the list `key`, with its age as of `now`.
    pub fn card(&self, key: &str, now: i64, zone: Zone) -> Card<'_> {
        let (picked, new_replies) = (self.picked, self.new_replies);
        card(&self.row, picked, new_replies, is_place(key), now, zone)
    }
}

/// A card's icon kind, words and highlights. The kind is already known
/// when the artifact and review records are joined, as is their detail line.
pub struct Card<'a> {
    pub icon: Kind,
    pub title: &'a str,
    pub label: &'a str,
    pub detail: String,
    pub picked: bool,
    pub new_replies: bool,
}

/// The ready-to-draw list, or what to say until it has rows to show. A list
/// of the place's offers its next pages while a list behind it continues,
/// and says it is empty only once everything behind it answered in full.
pub fn list(
    key: &str,
    joined: Option<&Joined<'_>>,
    seen: &SeenReviews,
    held: Option<&str>,
    filter: &PlaceFilter,
    model: &Model,
) -> Result<List, String> {
    const READING: &str = "Reading artifacts\u{2026}";
    let Some(joined) = joined.filter(|joined| joined.read) else {
        return Err(joined
            .and_then(|joined| joined.failed.clone())
            .unwrap_or_else(|| READING.into()));
    };
    let rows = rows(key, &joined.rows, seen);
    // Nothing to show yet, and nothing failed or left for later: the rest
    // is still being read.
    if rows.is_empty() && joined.pending && !joined.partial && !joined.continues {
        return Err(READING.into());
    }
    let picked = picked(&rows, held).map(|row| row.id.as_str());
    let fresh = rows.iter().take_while(|row| is_new(row, seen)).count();
    let scoped = is_place(key);
    let shown = rows
        .iter()
        .enumerate()
        .map(|(i, &row)| ListRow {
            row: row.clone(),
            caption: heading(&rows, i, fresh, scoped, model),
            picked: picked == Some(row.id.as_str()),
            new_replies: i < fresh,
        })
        .collect();
    Ok(List {
        filter: scoped.then(|| filter_chip(filter, model)),
        rows: shown,
        empty: (rows.is_empty() && joined.whole).then(|| no_artifacts(key, scoped, filter, model)),
        more: (scoped && joined.continues).then_some(More {
            title: "Show more",
            label: "Show more artifacts",
        }),
        // A list read before stays when a later read fails, and says so.
        failed: joined
            .partial
            .then_some("Showing the last artifacts read. The latest read failed."),
    })
}

const NO_ARTIFACTS: &str = "No artifacts yet.";

/// What a list read with no rows says: the list of the Alfonso whose id is
/// `key`, or the Artifacts place's when `scoped`. A place narrowed to one
/// project or Alfonso keeps one line, as its other choices may hold some.
fn no_artifacts(key: &str, scoped: bool, filter: &PlaceFilter, model: &Model) -> Quiet {
    let whose = match (scoped, model.agent(key)) {
        (true, _) if *filter != PlaceFilter::Everything => return Quiet::Line(NO_ARTIFACTS),
        (false, Some(agent)) => format!("{} makes", agent.name),
        _ => "your Fonsos make".to_owned(),
    };
    Quiet::Empty(Empty::new(
        "No artifacts yet",
        format!("Documents, pages and pictures {whose} for you show here."),
        NO_ARTIFACTS,
    ))
}

fn heading(
    rows: &[&Arc<Row>],
    i: usize,
    fresh: usize,
    scoped: bool,
    model: &Model,
) -> Option<String> {
    if i == 0 && fresh > 0 {
        // In one Alfonso's list captions separate new replies from recent
        // rows, as on the phone. A scope's list names each project instead.
        Some("New replies".into())
    } else if scoped && i >= fresh && (i == fresh || project_of(rows[i - 1]) != project_of(rows[i]))
    {
        Some(rows[i].owner.as_ref().map_or_else(
            || "No project".into(),
            |o| project_name(o.project.as_deref(), o.root.as_deref(), model),
        ))
    } else if !scoped && fresh > 0 && i == fresh {
        Some("Recent".into())
    } else {
        None
    }
}

fn card(
    row: &Row,
    picked: bool,
    new_replies: bool,
    scoped: bool,
    now: i64,
    zone: Zone,
) -> Card<'_> {
    let whose = row
        .owner
        .as_ref()
        .filter(|_| scoped)
        .map(|owner| format!("{} \u{b7} ", owner.name))
        .unwrap_or_default();
    let questions = row
        .artifact
        .as_ref()
        .map_or(0, crate::wire::artifacts::Record::questions);
    Card {
        icon: row.kind,
        title: &row.title,
        label: &row.title,
        detail: format!(
            "{whose}{} \u{b7} {}{}",
            row.detail,
            last_activity(now, row.at, zone),
            on_questions(questions)
        ),
        picked,
        new_replies,
    }
}

/// The end of a row's detail line when Prefrontal folded copies of one file
/// attached to several questions into it: the row opens the newest copy,
/// and this says the file was asked about more than once.
fn on_questions(questions: usize) -> String {
    if questions >= 2 {
        format!(" \u{b7} On {questions} questions")
    } else {
        String::new()
    }
}

/// Whether an artifact of this kind or type is shown as text, once its
/// bytes prove to be UTF-8. An HTML page counts by its kind, whatever type it
/// was stored as: a page saved from disk often arrives as
/// `application/octet-stream`, and its source is still text.
pub fn textual(kind: Kind, mime: &str) -> bool {
    matches!(
        kind,
        Kind::Markdown | Kind::Text | Kind::Code | Kind::Diff | Kind::Page
    ) || mime.starts_with("text/")
}

/// What the note quotes, says and suggests, joined for a dialog about it.
pub fn sum_up(note: &Note) -> String {
    let mut words = Vec::new();
    if let Some(exact) = note.anchor.as_ref().and_then(|a| a.exact.clone()) {
        words.push(format!("\u{201c}{exact}\u{201d}"));
    }
    if !note.text.is_empty() {
        words.push(note.text.clone());
    }
    if let Some(replacement) = &note.replacement {
        words.push(format!("Suggests: {replacement}"));
    }
    words.join(" \u{b7} ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::artifacts::{Listing, Owner, Scope, Subject};

    fn row(id: &str) -> Row {
        Row {
            id: id.into(),
            title: id.into(),
            kind: Kind::Text,
            detail: String::new(),
            at: 0,
            artifact: None,
            review: None,
            owner: None,
        }
    }

    fn reviewed(id: &str, reply: Option<i64>) -> Row {
        let review = Review {
            id: id.into(),
            title: id.into(),
            subject: Subject::Diff,
            ask: None,
            notes: 1,
            open_notes: 1,
            updated_at: 0,
            last_agent_reply_at: reply,
            owner: None,
        };
        Row {
            review: Some(review),
            ..row(id)
        }
    }

    fn order<'a>(key: &str, read: &'a [Row], seen: &SeenReviews) -> Vec<&'a str> {
        rows(key, read, seen)
            .into_iter()
            .map(|r| r.id.as_str())
            .collect()
    }

    /// A stored file's row, its artifact named `art_` and the row's id.
    fn stored(id: &str) -> Row {
        let record: crate::wire::artifacts::Record = serde_json::from_value(serde_json::json!({
            "artifact_id": format!("art_{id}"), "title": id, "mime": "text/markdown",
            "byte_count": 3, "kind": "file", "created_at": 0, "url": null,
        }))
        .unwrap();
        Row {
            artifact: Some(record),
            ..row(id)
        }
    }

    fn review_of(id: &str, subject: Subject) -> Row {
        let mut row = reviewed(id, None);
        if let Some(review) = &mut row.review {
            review.subject = subject;
        }
        row
    }

    #[test]
    fn the_dialog_reads_an_artifact_and_what_a_review_is_of_but_not_a_code_change() {
        use crate::history::Document;

        assert_eq!(
            reading(&stored("a")),
            Some(Document::Artifact { id: "art_a".into() })
        );
        let artifact = Subject::Artifact {
            artifact: "art_reviewed".into(),
            mime: None,
            byte_count: None,
        };
        assert_eq!(
            reading(&review_of("r", artifact)),
            Some(Document::Artifact {
                id: "art_reviewed".into()
            })
        );
        let file = Subject::File {
            path: "/plans/plan.md".into(),
        };
        assert_eq!(
            reading(&review_of("f", file)),
            Some(Document::File {
                path: "/plans/plan.md".into(),
                line: None,
                last_line: None,
                from: None,
            })
        );
        assert_eq!(reading(&reviewed("diff", None)), None, "a code change");
        assert_eq!(
            reading(&review_of("o", Subject::Other("poll".into()))),
            None
        );
        assert_eq!(reading(&row("bare")), None);
    }

    #[test]
    fn steps_go_through_the_readable_rows_in_the_lists_order_and_stop_at_its_ends() {
        let read = vec![
            stored("a"),
            reviewed("diff", None),
            stored("b"),
            stored("c"),
        ];
        let seen = SeenReviews::default();
        let ordered = rows("alf", &read, &seen);
        let at = |shown| {
            steps(&ordered, shown).map(|steps| {
                (
                    steps.label(),
                    steps.previous.map(|row| row.id.as_str()),
                    steps.next.map(|row| row.id.as_str()),
                )
            })
        };
        assert_eq!(at("a"), Some(("1 of 3".into(), None, Some("b"))));
        assert_eq!(
            at("b"),
            Some(("2 of 3".into(), Some("a"), Some("c"))),
            "the code change between is stepped over"
        );
        assert_eq!(at("c"), Some(("3 of 3".into(), Some("b"), None)));
        assert!(at("diff").is_none());
        assert!(at("gone").is_none(), "a row that left the list");
        let one = vec![stored("a"), reviewed("diff", None)];
        assert!(
            steps(&rows("alf", &one, &seen), "a").is_none(),
            "one readable row has nowhere to step"
        );
    }

    #[test]
    fn arrows_move_the_pick_and_a_row_that_left_falls_back_to_the_first() {
        let mut read = vec![row("a"), row("b"), row("c")];
        let seen = SeenReviews::default();
        let mut held = Picked::default();
        let selected = |read: &[Row], held: &Picked| {
            picked(
                &rows("alf", read, &seen),
                held.by_agent.get("alf").map(String::as_str),
            )
            .map(|r| r.id.clone())
        };
        let advance = |held: &mut Picked, by| {
            let ordered = rows("alf", &read, &seen);
            let next = step(&ordered, held.by_agent.get("alf").map(String::as_str), by).unwrap();
            pick(held, "alf", &next.id);
        };
        assert_eq!(
            selected(&read, &held).as_deref(),
            Some("a"),
            "the first row is picked until the person picks one"
        );
        advance(&mut held, 1);
        assert_eq!(selected(&read, &held).as_deref(), Some("b"));
        advance(&mut held, isize::MAX);
        assert_eq!(selected(&read, &held).as_deref(), Some("c"));
        advance(&mut held, 5);
        assert_eq!(
            selected(&read, &held).as_deref(),
            Some("c"),
            "the pick stops at the last row"
        );
        // The row picked left the list.
        read.pop();
        assert_eq!(selected(&read, &held).as_deref(), Some("a"));
    }

    #[test]
    fn a_scopes_list_keeps_each_projects_rows_together_the_newest_project_first() {
        let owned = |id: &str, project: &str, at: i64| Row {
            at,
            owner: Some(Owner {
                agent: "a".into(),
                name: "A".into(),
                project: Some(project.into()),
                root: Some(format!("/work/{project}")),
            }),
            ..row(id)
        };
        let key = Scope::default().key();
        let seen = SeenReviews::default();
        // The sample's fleet names no project ids, so names come from roots.
        let model = Model::sample(0);
        // Newest first, as Prefrontal sends them; p2 interleaves with p1.
        let read = [
            owned("p1-new", "p1", 300),
            owned("p2-only", "p2", 250),
            owned("p1-old", "p1", 200),
        ];
        assert_eq!(order(&key, &read, &seen), ["p1-new", "p1-old", "p2-only"]);
        // A project the fleet does not name is named by its root's last folder.
        assert_eq!(project_name(Some("p2"), Some("/work/p2"), &model), "p2");
        assert_eq!(project_name(None, None, &model), "No project");
        // One Alfonso's list keeps the order its rows arrive in.
        let read = [
            owned("x", "p1", 3),
            owned("y", "p2", 2),
            owned("z", "p1", 1),
        ];
        assert_eq!(order("alf", &read, &seen), ["x", "y", "z"]);
    }

    #[test]
    fn a_review_with_a_reply_not_yet_shown_comes_first_until_it_is_read() {
        let mut seen = SeenReviews::load(None);
        let mut read = [
            row("plain"),
            reviewed("quiet", None),
            reviewed("replied", Some(500)),
        ];
        assert_eq!(
            order("alf", &read, &seen),
            ["replied", "plain", "quiet"],
            "a reply never shown is new"
        );
        seen.open(&read[2].review.as_ref().unwrap().id, 600);
        assert_eq!(
            order("alf", &read, &seen),
            ["plain", "quiet", "replied"],
            "a review shown after its reply is no longer new"
        );
        // The agent replies again.
        read[2] = reviewed("replied", Some(700));
        assert_eq!(
            order("alf", &read, &seen)[0],
            "replied",
            "a later reply is new again"
        );
    }

    #[test]
    fn seen_reviews_keeps_the_existing_file_and_requires_a_later_reply() {
        let dir = std::env::temp_dir().join(format!("alfonso-seen-reviews-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("reviews-seen.json");
        std::fs::write(&file, b"{\n  \"replied\": 600\n}").unwrap();
        let mut seen = SeenReviews::load(Some(&dir));
        let review = reviewed("replied", Some(600)).review.unwrap();
        let same_time_is_new = seen.new_replies(&review);
        seen.open(&review.id, 700);
        let (to, written) = seen.to_save().unwrap();
        assert_eq!(to, file);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            !same_time_is_new,
            "a reply at the recorded millisecond was already shown"
        );
        assert_eq!(written, b"{\n  \"replied\": 700\n}");
    }

    #[test]
    fn list_cards_keep_their_words_captions_and_read_state() {
        let mut refused = Listing::default();
        refused.failed = Some("Couldn't read them.".into());
        let mut empty = Listing::default();
        empty.read = true;
        empty.failed.clone_from(&refused.failed);
        let mut filled = Listing::default();
        filled.read = true;
        filled.failed.clone_from(&refused.failed);
        let filled_rows = [
            Row {
                kind: Kind::Link,
                detail: "example.org".into(),
                owner: Some(Owner {
                    agent: "a".into(),
                    name: "A".into(),
                    project: Some("p".into()),
                    root: Some("/work/widgets/".into()),
                }),
                ..row("link")
            },
            reviewed("review", Some(100)),
        ];
        filled.rows = filled_rows.map(Arc::new).into();
        let seen = SeenReviews::default();
        let model = Model::sample(600_000);
        let filter = PlaceFilter::Everything;
        let key = view_key(&[], &filter);
        // Each as one computer holds it, with a page still to read.
        let joined = |listing| Joined {
            continues: true,
            ..Joined::one(listing)
        };
        let (refused, empty, filled) = (joined(&refused), joined(&empty), joined(&filled));
        let show = |key, joined| list(key, joined, &seen, Some("link"), &filter, &model);
        assert_eq!(
            show(&key, None).err().as_deref(),
            Some("Reading artifacts…")
        );
        assert_eq!(
            show(&key, Some(&refused)).err().as_deref(),
            Some("Couldn't read them.")
        );
        let empty_list = show(&key, Some(&empty)).unwrap();
        assert_eq!(
            empty_list.empty,
            Some(Quiet::Empty(Empty::new(
                "No artifacts yet",
                "Documents, pages and pictures your Fonsos make for you show here.",
                "No artifacts yet.",
            )))
        );
        let agent = &model.agents[0];
        assert_eq!(
            show(&agent.id, Some(&empty)).unwrap().empty,
            Some(Quiet::Empty(Empty::new(
                "No artifacts yet",
                format!(
                    "Documents, pages and pictures {} makes for you show here.",
                    agent.name
                ),
                "No artifacts yet.",
            )))
        );
        // A place narrowed to one project keeps one line: another choice
        // may hold artifacts.
        let narrowed = PlaceFilter::Project("p".into());
        let narrowed = list(
            &view_key(&[], &narrowed),
            Some(&empty),
            &seen,
            None,
            &narrowed,
            &model,
        );
        assert_eq!(
            narrowed.unwrap().empty,
            Some(Quiet::Line("No artifacts yet."))
        );
        let empty = empty_list;
        assert_eq!(
            empty.failed,
            Some("Showing the last artifacts read. The latest read failed.")
        );
        assert_eq!(
            empty.filter.unwrap().label,
            "Showing Every artifact. Show another project or Fonso"
        );
        assert_eq!(empty.more.unwrap().label, "Show more artifacts");

        let scoped = show(&key, Some(&filled)).unwrap();
        let [new, link] = scoped.rows.as_slice() else {
            panic!("expected two cards");
        };
        assert_eq!(new.caption.as_deref(), Some("New replies"));
        assert!(new.card(&key, model.now, Zone::Local).new_replies);
        assert_eq!(link.caption.as_deref(), Some("widgets"));
        let card = link.card(&key, model.now, Zone::Local);
        assert_eq!(card.icon, Kind::Link);
        assert_eq!(card.title, "link");
        assert_eq!(card.label, "link");
        assert_eq!(card.detail, "A · example.org · 10 min ago");
        assert!(card.picked);
        assert_eq!(scoped.empty, None);

        let alfonso = show("alf", Some(&filled)).unwrap();
        assert!(alfonso.filter.is_none());
        assert!(alfonso.more.is_none());
        assert_eq!(alfonso.rows[1].caption.as_deref(), Some("Recent"));
        let recent = alfonso.rows[1].card("alf", model.now, Zone::Local);
        assert_eq!(recent.detail, "example.org · 10 min ago");
    }

    /// A file attached to two questions is one row; its detail line ends
    /// by saying so. A file on one question, or on none, says nothing more.
    #[test]
    fn a_row_folding_copies_on_two_questions_says_so() {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("artifacts-list-v1/list-default.json")).unwrap();
        let records = sample["reply"]["result"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| serde_json::from_value(item.clone()).unwrap())
            .collect();
        let mut listing = Listing::default();
        listing.read = true;
        listing.rows = crate::wire::artifacts::rows(records, Vec::new(), &[]);
        let seen = SeenReviews::default();
        let model = Model::sample(600_000);
        let filter = PlaceFilter::Everything;
        let key = view_key(&[], &filter);
        let joined = Joined::one(&listing);
        let shown = list(&key, Some(&joined), &seen, None, &filter, &model).unwrap();
        let details: Vec<String> = shown
            .rows
            .iter()
            .map(|row| row.card(&key, model.now, Zone::Local).detail)
            .collect();
        assert_eq!(shown.rows[0].id(), "art_00000000000000a3");
        assert!(
            details[0].starts_with("Caller · HTML page · 10 B · ")
                && details[0].ends_with(" · On 2 questions"),
            "{details:?}"
        );
        assert!(!details[1].contains("question"), "{details:?}");

        // Two copies on the same question are still one question.
        let mut once = Row::clone(&listing.rows[0]);
        let record = once.artifact.as_mut().unwrap();
        record.copies[1].ask = record.copies[0].ask.clone();
        assert_eq!(record.questions(), 1);
        assert_eq!(on_questions(record.questions()), "");
        assert_eq!(on_questions(3), " · On 3 questions");
    }
}
