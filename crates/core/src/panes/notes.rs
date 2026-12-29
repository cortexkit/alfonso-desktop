//! The open notes of one Alfonso's home chat.

use std::{borrow::Cow, cmp::Reverse, sync::Arc};

use crate::phrases::capitalized;
use crate::{
    clock::Zone,
    magic_context::{
        READ_FAILED,
        dispatch::{MountedRead, Target},
        place::Destination,
    },
    model::{ago, written_at},
    panes::{asks::header_count, empty::Empty},
    wire::{
        commands::{AppPreviewRequest, Commands},
        context::SessionRef,
        memories::{self, Failure, Note, NoteFilter, NotePage, Paging, Read},
    },
};

pub const EMPTY: &str = "No notes.";
pub const DISMISS: &str = "Dismiss";
pub const DELETE: &str = "Hold to delete";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Home {
    pub project: String,
    pub session: SessionRef,
    /// The paired computer the notes are read from, named by the app with
    /// the link they are read over, or none for this computer. The notes of
    /// one chat read over two links are two lists, so a late answer over an
    /// old link never lands in the list read over the new one. While there
    /// is no link, the name is the computer's alone.
    pub place: Option<String>,
    /// That computer, whatever link it is read over.
    pub computer: Option<String>,
}

impl Home {
    /// Whether the notes are the same ones, read over another link: what is
    /// held for `other` can be shown until this home's own read answers.
    pub fn same_notes(&self, other: &Self) -> bool {
        self.project == other.project
            && self.session == other.session
            && self.computer == other.computer
    }

    /// Whether the paired computer that holds the notes has no link now.
    pub fn waits(&self) -> bool {
        self.computer.is_some() && self.place == self.computer
    }

    pub fn read(&self, cursor: Option<String>) -> Read<NotePage> {
        memories::notes_for_home(
            &self.project,
            &self.session,
            Paging {
                limit: None,
                cursor,
            },
        )
    }

    pub fn mounted(&self) -> MountedRead {
        MountedRead {
            place: self.place.clone(),
            ..MountedRead::from_read(
                &self.read(None),
                Destination::Project(self.project.clone()).owner(),
                Some(self.session.clone()),
            )
        }
    }

    pub fn actions(&self, id: u64) -> Option<(Target, [AppPreviewRequest; 2])> {
        Some((
            Target::Chat {
                project: self.project.clone(),
                session: self.session.clone(),
                place: self.place.clone(),
            },
            [
                Commands::note_dismiss(&self.project, id).ok()?,
                Commands::note_delete(&self.project, id).ok()?,
            ],
        ))
    }
}

/// Every note of a project, of each kind and status. This is for a removed
/// project, which has no Fonso whose own notes a pane could show.
pub fn project_read(project: &str, cursor: Option<String>) -> Read<NotePage> {
    let paging = Paging {
        limit: None,
        cursor,
    };
    memories::notes(project, NoteFilter::default(), paging)
}

/// What can be done with one of those. A dismissed note is listed, too, and
/// can only be deleted.
pub fn project_actions(project: &str, note: &Note) -> Option<(Target, Vec<AppPreviewRequest>)> {
    let dismiss = (note.status != "dismissed").then(|| Commands::note_dismiss(project, note.id));
    let previews = dismiss
        .into_iter()
        .chain([Commands::note_delete(project, note.id)])
        .collect::<Result<_, _>>()
        .ok()?;
    let target = Target::Note {
        project: project.to_owned(),
        id: note.id,
    };
    Some((target, previews))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    rows: Option<Arc<Vec<Note>>>,
    /// How many of the rows, from the first, the latest reading has given so
    /// far. Those after them come from the reading before it, and stand until
    /// the page that names them is read again.
    fresh: usize,
    next: Option<String>,
    /// The reading before this one gave every note, and this one's first page
    /// gave the same notes again, so the rows held still are all there are.
    all_held: bool,
    refused: bool,
}

impl List {
    pub fn rows(&self) -> &[Note] {
        self.rows.as_deref().map_or(&[], Vec::as_slice)
    }

    /// The bare number of notes held, for the pane's head beside its title as
    /// the Asks pane shows its count, with a plus while more follow; none
    /// before a read has answered, and none for an empty list, whose body
    /// says so.
    pub fn count(&self) -> Option<String> {
        let more = if self.next.is_some() && !self.all_held {
            "+"
        } else {
            ""
        };
        header_count(self.rows().len()).map(|count| count + more)
    }

    /// Whether every note is read, so that one it doesn't name is gone.
    pub fn whole(&self) -> bool {
        self.rows.is_some() && self.next.is_none() && !self.refused
    }

    pub fn words(&self) -> Option<&'static str> {
        if self.refused {
            Some(READ_FAILED)
        } else if self.rows.is_some() && self.rows().is_empty() && self.next.is_none() {
            Some(EMPTY)
        } else {
            None
        }
    }

    /// What the pane says when `name` keeps no notes, with [`EMPTY`] as its
    /// one line; none whenever [`Self::words`] says anything else.
    pub fn empty(&self, name: &str) -> Option<Empty> {
        (self.words() == Some(EMPTY)).then(|| {
            Empty::new(
                "No notes yet",
                format!("Notes {name} keeps for later show here."),
                EMPTY,
            )
        })
    }

    /// Whether the last read failed. What was read before still stands.
    pub fn refused(&self) -> bool {
        self.refused
    }

    pub fn cursor_near(&self, visible_end: usize) -> Option<&str> {
        const NEAR: usize = 3;
        (!self.refused && visible_end.saturating_add(NEAR) >= self.fresh)
            .then_some(self.next.as_deref())
            .flatten()
    }

    pub fn answer(&mut self, cursor: Option<&str>, answer: Result<NotePage, Failure>) {
        let (page, cursor) = match answer {
            Ok(page) => (page, cursor),
            // A project unknown to the service that stores notes has none, even if a
            // previous answer gave us a cursor for it.
            Err(failure) if failure.project_unknown() => (
                NotePage {
                    notes: Vec::new(),
                    next: None,
                },
                None,
            ),
            Err(_) => {
                self.refused = true;
                return;
            }
        };
        let had_all = self.all_held || (self.rows.is_some() && self.next.is_none());
        self.all_held = match cursor {
            None => had_all && self.rows().starts_with(&page.notes),
            Some(_) => self.all_held,
        };
        let rows = Arc::make_mut(self.rows.get_or_insert_with(Arc::default));
        let before = rows.split_off(match cursor {
            None => 0,
            Some(_) => self.fresh.min(rows.len()),
        });
        for note in page.notes {
            if let Some(previous) = rows.iter_mut().find(|row| row.id == note.id) {
                if note.updated_at > previous.updated_at {
                    *previous = note;
                }
            } else {
                rows.push(note);
            }
        }
        let place = |note: &Note| Reverse((note.updated_at, note.id));
        rows.sort_by_key(place);
        self.fresh = rows.len();
        self.next = page.next.filter(|next| Some(next.as_str()) != cursor);
        // A person who scrolled past this page keeps the notes under it.
        if self.next.is_some()
            && let Some(last) = rows.last().map(place)
        {
            let after = before.into_iter().filter(|note| place(note) > last);
            let after: Vec<_> = after
                .filter(|note| rows.iter().all(|row| row.id != note.id))
                .collect();
            rows.extend(after);
        }
        self.refused = false;
    }

    pub fn step(&self, picked: Option<u64>, by: isize) -> Option<(usize, u64)> {
        let rows = self.rows();
        let at = picked
            .and_then(|id| rows.iter().position(|row| row.id == id))
            .map_or_else(
                || {
                    if by < 0 {
                        rows.len().saturating_sub(1)
                    } else {
                        0
                    }
                },
                |at| {
                    at.saturating_add_signed(by)
                        .min(rows.len().saturating_sub(1))
                },
            );
        Some((at, rows.get(at)?.id))
    }

    /// Where the note `id` stood in `before` when this list, a later answer
    /// to the same read, shows the note is gone: it isn't among the rows,
    /// though they reach as far as where it stood or there is no page after
    /// them. A refresh that holds only the first page says nothing of a note
    /// further down.
    pub fn gone(&self, before: &List, id: u64) -> Option<usize> {
        if self.rows.is_none() || self.rows().iter().any(|note| note.id == id) {
            return None;
        }
        let at = before.rows().iter().position(|note| note.id == id)?;
        (at < self.fresh || self.next.is_none()).then_some(at)
    }
}

/// The row the keyboard has reached. A note opens in a dialog, not in its row.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    pub picked: Option<u64>,
}

pub fn first_line(note: &Note) -> &str {
    note.content.lines().next().unwrap_or_default()
}

/// The note's title: its first line's words without the Markdown marks the
/// dialog's drawing would turn into formatting. Empty when the first line
/// has no words, as when it opens a code block.
pub fn title(note: &Note) -> String {
    plain_lines(first_line(note)).join(" ")
}

/// The note's text for a reading under a head that shows its title. When
/// the head shows the title whole, the text goes on after it, so the first
/// line shows once. When the head must cut it, the first line stays, ending
/// in a hard line break so Markdown doesn't run it into the next line.
pub fn reading(note: &Note, title_whole: bool) -> Cow<'_, str> {
    if title(note).is_empty() {
        return Cow::Borrowed(&note.content);
    }
    let (first, rest) = note.content.split_once('\n').unwrap_or((&note.content, ""));
    if title_whole {
        Cow::Borrowed(rest)
    } else if rest.is_empty() {
        Cow::Borrowed(first)
    } else {
        Cow::Owned(format!("{first}  \n{rest}"))
    }
}

/// The plain lines a preview shows under a head that shows the note's title:
/// what follows the title, with the title on a line of its own first when
/// the head must cut it.
pub fn preview_lines(note: &Note, title_whole: bool) -> Vec<String> {
    let title = title(note);
    if title.is_empty() {
        return plain_lines(&note.content);
    }
    let rest = note.content.split_once('\n').map_or("", |(_, rest)| rest);
    let mut lines = if title_whole { Vec::new() } else { vec![title] };
    lines.extend(plain_lines(rest));
    lines
}

/// The lines of Markdown `source` as plain words, for a preview drawn as
/// plain text: a heading as its words, a list item after "•" (or its
/// number), and the marks of code, emphasis and links left out.
pub fn plain_lines(source: &str) -> Vec<String> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    fn end(line: &mut String, lines: &mut Vec<String>) {
        let words = line.trim_end();
        if !words.trim().is_empty() {
            lines.push(words.to_owned());
        }
        line.clear();
    }
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut lines = Vec::new();
    let mut line = String::new();
    // Each open list, with the number of its next item when it counts them.
    let mut lists: Vec<Option<u64>> = Vec::new();
    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(Tag::List(first)) => {
                end(&mut line, &mut lines);
                lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                end(&mut line, &mut lines);
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                end(&mut line, &mut lines);
                line.push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                match lists.last_mut() {
                    Some(Some(number)) => {
                        line.push_str(&format!("{number}. "));
                        *number += 1;
                    }
                    _ => line.push_str("• "),
                }
            }
            Event::Text(text) | Event::Code(text) => {
                // A code block's text keeps its own lines.
                let mut parts = text.split('\n');
                line.push_str(parts.next().unwrap_or_default());
                for part in parts {
                    end(&mut line, &mut lines);
                    line.push_str(part);
                }
            }
            Event::SoftBreak => line.push(' '),
            Event::HardBreak => end(&mut line, &mut lines),
            Event::End(TagEnd::TableCell) => line.push(' '),
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::BlockQuote(_)
                | TagEnd::TableHead
                | TagEnd::TableRow,
            ) => end(&mut line, &mut lines),
            _ => {}
        }
    }
    end(&mut line, &mut lines);
    lines
}

/// What kind of note it is and where it stands, in plain words: "Session
/// note · Active". Magic Context names the kind and status in lower case.
pub fn kind(note: &Note) -> String {
    let kind = match note.kind.as_str() {
        "session" => "Session note",
        "smart" => "Smart note",
        _ => "Note",
    };
    match note.status.trim() {
        "" => kind.to_owned(),
        status => format!("{kind} · {}", capitalized(status)),
    }
}

/// The quiet line under an open note's title: its kind and status, when it
/// was written, and when it last changed if that reads as a later time.
pub fn about(note: &Note, now: i64, zone: Zone) -> String {
    let written = written_at(note.created_at, now, zone);
    let changed = written_at(note.updated_at, now, zone);
    let mut line = format!("{} · Written {written}", kind(note));
    if note.updated_at > note.created_at && changed != written {
        line.push_str(&format!(" · Changed {changed}"));
    }
    line
}

/// The note a dialog shows once the one it showed has gone from the list:
/// the note that took its place, or the new last one when it was the last.
/// `None` when no note is left. `at` is where the gone note stood.
pub fn after_gone(rows: &[Note], at: usize) -> Option<u64> {
    rows.get(at).or_else(|| rows.last()).map(|note| note.id)
}

pub fn age(now: i64, note: &Note) -> String {
    let mut words = ago(now, note.updated_at.min(now));
    if words != "now" {
        words.insert(words.len() - 1, ' ');
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Op;
    use serde_json::{Value, json};

    fn home() -> Home {
        Home {
            project: "pj-sample".into(),
            session: SessionRef {
                harness: "opencode2".into(),
                runner: "thalamus-harness".into(),
                session: "s".into(),
            },
            place: None,
            computer: None,
        }
    }

    #[test]
    fn notes_reads_the_home_chat_active_session_notes_and_decodes_the_sample() {
        let query = home().read(None);
        assert_eq!(query.op(), Op::McNotesPage);
        // Magic Context's own recording of this read, the chat named with its
        // runner; without it Magic Context refuses the read.
        let fixture: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v31/notes-page-session.json"))
                .unwrap();
        assert_eq!(fixture["request"]["method"], "notes.page");
        assert_eq!(query.params(), &fixture["request"]["params"]);
        let page = query
            .decode(&serde_json::to_vec(&fixture["response"]).unwrap())
            .unwrap()
            .data;
        assert_eq!(
            page.notes[0].content,
            "Check the migration on a copy first."
        );
        assert_eq!(
            (page.notes[0].kind.as_str(), page.notes[0].status.as_str()),
            ("session", "active")
        );
    }

    #[test]
    fn notes_sort_all_loaded_pages_by_update_and_use_the_same_filters_for_the_cursor() {
        let query = home().read(None);
        let page: NotePage = serde_json::from_value(json!({"notes":[
            {"id":1,"content":"Older","type":"session","status":"active","created_at":20,"updated_at":20},
            {"id":2,"content":"Newer\nBody","type":"session","status":"active","created_at":10,"updated_at":30},
        ],"next":"older"})).unwrap();
        let mut list = List::default();
        list.answer(None, Ok(page));
        assert_eq!(
            list.rows().iter().map(|note| note.id).collect::<Vec<_>>(),
            [2, 1]
        );
        assert_eq!(first_line(&list.rows()[0]), "Newer");
        assert_eq!(age(14 * 3_600_000 + 30, &list.rows()[0]), "14 h");
        assert_eq!(list.count().as_deref(), Some("2+"), "more follow");
        assert!(!list.whole());
        let cursor = list.cursor_near(2).unwrap();
        let mut more = query.params().clone();
        more["cursor"] = "older".into();
        assert_eq!(home().read(Some(cursor.into())).params(), &more);
        let mut newer = list.rows()[1].clone();
        newer.updated_at = 40;
        list.answer(
            Some("older"),
            Ok(NotePage {
                notes: vec![newer],
                next: None,
            }),
        );
        assert_eq!(
            list.rows().iter().map(|note| note.id).collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(list.cursor_near(2).is_none());
        assert_eq!(list.count().as_deref(), Some("2"));
        assert!(list.whole());
    }

    #[test]
    fn notes_distinguish_unread_empty_and_refused_without_losing_good_rows() {
        let mut list = List::default();
        assert!(list.count().is_none());
        assert!(list.words().is_none());
        assert!(list.empty("Fonso").is_none(), "unread is not empty");
        list.answer(
            None,
            Ok(NotePage {
                notes: vec![],
                next: None,
            }),
        );
        assert_eq!(list.words(), Some("No notes."));
        assert_eq!(
            list.empty("Fonso"),
            Some(Empty::new(
                "No notes yet",
                "Notes Fonso keeps for later show here.",
                "No notes.",
            ))
        );
        assert!(list.count().is_none(), "an empty list's body says so");
        let page: NotePage = serde_json::from_value(json!({"notes":[
            {"id":1,"content":"Keep this","type":"session","status":"active","created_at":20,"updated_at":20},
        ], "next":"older"})).unwrap();
        list.answer(None, Ok(page));
        list.answer(
            Some("older"),
            Err(Failure::refusal("store_unavailable", "not for the user")),
        );
        assert_eq!(list.words(), Some(READ_FAILED));
        assert!(list.empty("Fonso").is_none(), "a refusal is not empty");
        assert_eq!(list.count().as_deref(), Some("1+"), "older ones remain");
        assert_eq!(list.rows()[0].content, "Keep this");
        assert!(
            list.cursor_near(1).is_none(),
            "do not retry a refusal just because the row stays in sight"
        );
    }

    fn page_of(ids: std::ops::Range<i64>, next: Option<&str>) -> NotePage {
        serde_json::from_value(json!({
            "notes": ids.map(|id| json!({"id":id,"content":"N","type":"session",
                "status":"active","created_at":1,"updated_at":100 - id})).collect::<Vec<_>>(),
            "next": next,
        }))
        .unwrap()
    }

    fn ids(list: &List) -> Vec<u64> {
        list.rows().iter().map(|note| note.id).collect()
    }

    /// The pane is read again from its first page. A person further down
    /// keeps the notes in sight until the page that names them is read too.
    #[test]
    fn a_first_page_read_again_keeps_the_notes_under_it() {
        let mut list = List::default();
        list.answer(None, Ok(page_of(1..4, Some("more"))));
        list.answer(Some("more"), Ok(page_of(4..7, None)));
        assert_eq!(ids(&list), [1, 2, 3, 4, 5, 6]);
        list.answer(None, Ok(page_of(1..4, Some("more"))));
        assert_eq!(ids(&list), [1, 2, 3, 4, 5, 6]);
        assert_eq!(list.count().as_deref(), Some("6"), "nothing changed");
        assert!(!list.whole(), "the rest isn't confirmed yet");
        assert_eq!(list.cursor_near(0), Some("more"), "the rest is confirmed");
        // The fifth was dismissed meanwhile.
        let mut second = page_of(4..7, None);
        second.notes.retain(|note| note.id != 5);
        let before = list.clone();
        list.answer(Some("more"), Ok(second));
        assert_eq!(ids(&list), [1, 2, 3, 4, 6]);
        assert_eq!(list.gone(&before, 5), Some(4));
        assert!(list.cursor_near(5).is_none());
        assert_eq!(list.count().as_deref(), Some("5"));
        // A first page that differs says nothing of how many follow it.
        list.answer(None, Ok(page_of(0..3, Some("more"))));
        assert_eq!(list.count().as_deref(), Some("6+"));
    }

    #[test]
    fn another_link_to_the_same_computer_reads_the_same_notes() {
        let over = |place: Option<&str>, computer: Option<&str>| Home {
            place: place.map(str::to_owned),
            computer: computer.map(str::to_owned),
            ..home()
        };
        let first = over(Some("workshop over link 1"), Some("workshop"));
        let second = over(Some("workshop over link 2"), Some("workshop"));
        let without = over(Some("workshop"), Some("workshop"));
        assert!(first.same_notes(&second) && first.same_notes(&without));
        assert!(without.waits() && !first.waits() && !home().waits());
        assert!(!first.same_notes(&over(Some("shed over link 1"), Some("shed"))));
        assert!(!first.same_notes(&home()));
    }

    fn note(kind: &str, status: &str, created_at: i64, updated_at: i64) -> Note {
        serde_json::from_value(json!({"id":7,"content":"Title\nBody","type":kind,
            "status":status,"created_at":created_at,"updated_at":updated_at}))
        .unwrap()
    }

    #[test]
    fn an_open_note_shows_its_title_once_unless_the_title_is_cut() {
        let mut titled = note("session", "active", 0, 0);
        titled.content = "## Plan for `main`\nBody\n\nMore".into();
        assert_eq!(title(&titled), "Plan for main");
        assert_eq!(reading(&titled, true), "Body\n\nMore");
        assert_eq!(
            reading(&titled, false),
            "## Plan for `main`  \nBody\n\nMore",
            "a cut title stays, on a line of its own"
        );
        assert_eq!(preview_lines(&titled, true), ["Body", "More"]);
        assert_eq!(
            preview_lines(&titled, false),
            ["Plan for main", "Body", "More"]
        );
        titled.content = "One line".into();
        assert_eq!(reading(&titled, true), "");
        assert_eq!(reading(&titled, false), "One line");
        titled.content = "```\ncode\n```".into();
        assert_eq!(title(&titled), "", "a code block's opening has no words");
        assert_eq!(reading(&titled, true), titled.content);
    }

    #[test]
    fn a_preview_reads_markdown_as_plain_lines() {
        let source = "## What to check\n\n- Whether the **list row** or `the file`\n  - nested [link](x)\n\n1. First\n2. Second\n\n> Quoted *words*\n\n```\nlet a = 1;\nlet b = 2;\n```\nA soft\nbreak";
        assert_eq!(
            plain_lines(source),
            [
                "What to check",
                "• Whether the list row or the file",
                "  • nested link",
                "1. First",
                "2. Second",
                "Quoted words",
                "let a = 1;",
                "let b = 2;",
                "A soft break",
            ]
        );
    }

    #[test]
    fn notes_name_their_kind_and_status_in_plain_words() {
        assert_eq!(
            kind(&note("session", "active", 0, 0)),
            "Session note · Active"
        );
        assert_eq!(kind(&note("smart", "ready", 0, 0)), "Smart note · Ready");
        assert_eq!(kind(&note("later", "", 0, 0)), "Note");
    }

    #[test]
    fn an_open_note_says_when_it_was_written_and_changed_only_when_that_reads_later() {
        let zone = crate::clock::Zone::Utc;
        let now = 1_700_000_000_000;
        let hour = 3_600_000;
        let written = written_at(now - 2 * hour, now, zone);
        assert_eq!(
            about(
                &note("session", "active", now - 2 * hour, now - 2 * hour + 5),
                now,
                zone
            ),
            format!("Session note · Active · Written {written}")
        );
        let changed = written_at(now - hour, now, zone);
        assert_eq!(
            about(
                &note("session", "active", now - 2 * hour, now - hour),
                now,
                zone
            ),
            format!("Session note · Active · Written {written} · Changed {changed}")
        );
    }

    #[test]
    fn a_gone_note_gives_way_to_the_next_then_the_last_then_none() {
        let rows = |ids: &[u64]| -> Vec<Note> {
            ids.iter()
                .map(|id| Note {
                    id: *id,
                    ..note("session", "active", 0, 0)
                })
                .collect()
        };
        assert_eq!(after_gone(&rows(&[3, 1]), 0), Some(3));
        assert_eq!(after_gone(&rows(&[3, 1]), 2), Some(1));
        assert_eq!(after_gone(&rows(&[]), 0), None);
    }

    #[test]
    fn a_note_is_gone_only_where_the_new_answer_reaches() {
        let page = |ids: &[u64], next: Option<&str>| -> NotePage {
            serde_json::from_value(json!({
                "notes": ids.iter().map(|id| json!({"id":id,"content":"N","type":"session",
                    "status":"active","created_at":1,"updated_at":100 - id})).collect::<Vec<_>>(),
                "next": next,
            }))
            .unwrap()
        };
        let mut before = List::default();
        before.answer(None, Ok(page(&[1, 2, 3], Some("more"))));
        before.answer(Some("more"), Ok(page(&[4, 5], None)));
        let mut after = List::default();
        after.answer(None, Ok(page(&[1, 3], Some("more"))));
        assert_eq!(after.gone(&before, 2), Some(1), "dismissed within the page");
        assert_eq!(after.gone(&before, 3), None, "still there");
        assert_eq!(
            after.gone(&before, 5),
            None,
            "further down than the refreshed first page"
        );
        let mut last = List::default();
        last.answer(None, Ok(page(&[], None)));
        assert_eq!(last.gone(&before, 5), Some(4), "no page is left to hold it");
        let mut refused = before.clone();
        refused.answer(None, Err(Failure::refusal("store_unavailable", "busy")));
        assert_eq!(refused.gone(&before, 2), None);
    }
}
