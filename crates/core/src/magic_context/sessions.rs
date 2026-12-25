//! Project chats, their own notes and their read-only candidate facts.

use std::collections::HashMap;

use super::{
    dispatch::{MountedRead, Target},
    place::Destination,
};
use crate::wire::{
    commands::{AppPreviewRequest, Commands},
    context::SessionRef,
    memories::{
        self, Failure, Note, NoteFilter, NotePage, Pages, Paging, Read, SessionFilter, SessionPage,
    },
};

pub const NOTES: &str = "Notes";
pub const FACTS: &str = "Waiting for the summarizer";

pub fn sessions_read(project: &str, paging: Paging) -> Read<SessionPage> {
    memories::sessions(project, SessionFilter::default(), paging)
}

pub struct OpenChat {
    project: String,
    session: SessionRef,
    pages: Pages<NotePage>,
}

impl OpenChat {
    pub fn new(project: &str, session: SessionRef) -> Self {
        let pages = Pages::new(memories::notes(
            project,
            NoteFilter {
                session: Some(session.clone()),
                ..Default::default()
            },
            Paging::default(),
        ));
        Self {
            project: project.into(),
            session,
            pages,
        }
    }

    pub fn session(&self) -> &SessionRef {
        &self.session
    }

    pub fn next_read(&self) -> Option<(Read<NotePage>, MountedRead)> {
        let read = self.pages.next_read()?;
        let mounted = MountedRead::from_read(
            &read,
            Destination::Project(self.project.clone()).owner(),
            Some(self.session.clone()),
        );
        Some((read, mounted))
    }

    /// Apply only the current page's reply for the currently opened chat.
    pub fn accept(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.pages.accept(bytes)
    }

    pub fn notes(&self) -> Option<&[Note]> {
        self.pages.rows.as_deref()
    }

    pub fn note_count(&self) -> Option<usize> {
        // A loaded prefix is not the chat's total.
        if self.pages.next_read().is_some() {
            return None;
        }
        self.notes().map(<[_]>::len)
    }

    pub fn note_actions(&self, id: u64) -> Option<(Target, [AppPreviewRequest; 2])> {
        self.notes()?.iter().find(|note| note.id == id)?;
        Some((
            Target::Chat {
                project: self.project.clone(),
                session: self.session.clone(),
                // The Magic Context page lists this computer's chats.
                place: None,
            },
            [
                Commands::note_dismiss(&self.project, id).ok()?,
                Commands::note_delete(&self.project, id).ok()?,
            ],
        ))
    }

    pub fn pending_facts<'a>(
        &self,
        facts_by_chat: &'a HashMap<SessionRef, Vec<String>>,
    ) -> Option<&'a [String]> {
        facts_by_chat.get(&self.session).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{magic_context::test_support::response, wire::Op};
    use serde_json::{Value, json};

    fn page() -> SessionPage {
        sessions_read(
            "pj-sample",
            Paging {
                limit: Some(2),
                cursor: None,
            },
        )
        .decode(&response(fixture!(
            "mc-app-read-samples-v26/sessions-page.json"
        )))
        .unwrap()
        .data
    }

    #[test]
    fn opened_notes_get_a_count_only_after_the_last_page() {
        let page = page();
        let session = &page.sessions[0];
        let mut open = OpenChat::new("pj-sample", session.session.clone());
        let (asked, mounted) = open.next_read().unwrap();
        let filter = json!({"project":"pj-sample", "session":session.session});
        assert_eq!(asked.op(), Op::McNotesPage);
        assert_eq!(asked.params(), &filter);
        assert_eq!(mounted.session.as_ref(), Some(&session.session));
        assert_eq!((NOTES, FACTS), ("Notes", "Waiting for the summarizer"));
        assert!(open.notes().is_none());
        assert_eq!(open.note_count(), None);

        // The recorded project page includes notes that wait for a condition
        // and belong to no chat. Keep only the note for the requested session.
        let mut first: Value = serde_json::from_slice(&response(fixture!(
            "mc-app-read-samples-v26/notes-page.json"
        )))
        .unwrap();
        first["result"]["notes"] = json!([first["result"]["notes"][2]]);
        first["result"]["next"] = "next-chat-page".into();
        open.accept(&serde_json::to_vec(&first).unwrap()).unwrap();
        assert_eq!(open.notes().unwrap().len(), 1);
        assert_eq!(
            open.note_count(),
            None,
            "a partial page cannot give the header a count"
        );
        let mut more = filter;
        more["cursor"] = "next-chat-page".into();
        assert_eq!(open.next_read().unwrap().0.params(), &more);
        open.accept(&response(fixture!(
            "mc-app-read-samples-v26/notes-page-2.json"
        )))
        .unwrap();
        assert_eq!(open.note_count(), Some(2));
        assert_eq!(
            open.notes().unwrap()[1].content,
            "Check the migration on a copy first."
        );
        assert!(open.next_read().is_none());
        let (target, [dismiss, delete]) = open.note_actions(1).unwrap();
        assert_eq!(
            target,
            Target::Chat {
                project: "pj-sample".into(),
                session: session.session.clone(),
                place: None,
            }
        );
        assert_eq!(
            (dismiss.id.as_str(), delete.id.as_str()),
            ("note_dismiss", "note_delete")
        );
        assert_eq!(delete.args.len(), 1);
        assert_eq!(delete.args["ids"], "1");
        assert!(open.note_actions(9).is_none());
    }

    #[test]
    fn candidate_facts_are_read_only_and_come_from_the_open_chat() {
        let page = page();
        let open = OpenChat::new("pj-sample", page.sessions[0].session.clone());
        let mut facts = HashMap::from([(
            page.sessions[1].session.clone(),
            vec!["Unrelated chat fact".into()],
        )]);
        assert!(open.pending_facts(&facts).is_none());
        facts.insert(
            open.session().clone(),
            vec!["Ada approved the pickup page as drawn.".into()],
        );
        assert_eq!(
            open.pending_facts(&facts).unwrap(),
            ["Ada approved the pickup page as drawn."]
        );
    }
}
