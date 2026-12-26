//! Send in the notes margin and in the Artifacts reader, when the press
//! may not be the person's own. Both send the person's drafts on one
//! document as one round ([`super::send_round`]).
//!
//! A press is held as the window showed it: the document's opening in the
//! margin, or the review picked in one reader pane for one Alfonso; and
//! what the round would go by ([`Facts`]): the drafts by their edit
//! revision, the reviews shown and replied to by their read revision, whom
//! the file's chat session belongs to, and the computer and link the round
//! would go over. The press goes through [`screen_reader::perform`], which
//! passes the input gate once and first asks the computer to confirm a
//! screen reader's press or a key with no physical key behind it. The round
//! is frozen, looked up and sent only after the press passed the gate, and
//! only while the window still offers exactly what was pressed. A Send
//! drawn for other facts takes no pointer press ([`DrawnSend`]).

use std::cell::Cell;
use std::hash::{Hash as _, Hasher as _};
use std::rc::Rc;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::live_context::agent_of_session;
use alfonso_core::panes::document::notes::{self as rules, sending};
use alfonso_core::panes::review_send;
use alfonso_core::wire::notes::Notes;
use alfonso_core::wire::reviews::Subject;
use rune::Tx;

use super::{SEND, go, shown};
use crate::panes::reader;
use crate::shown::{Shown, ShownBy};
use crate::source::Data;
use crate::source::reach::WritePlace;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, WindowId};
use crate::views::{Component, NodeView as _};

/// What the computer check asks about a Send. It names neither the
/// document nor anything the person wrote: it reaches places outside the
/// window.
const SUMMARY: &str = "Send the review notes and replies";

/// Where a Send was pressed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Origin {
    /// The notes margin of the document the window's reader opened as
    /// `serial`. A document closed and opened again is a new opening, with
    /// a new serial.
    Margin { serial: u64 },
    /// Reader pane `pane`, in the group of Alfonso `agent` or in no group,
    /// showing the row picked in that Alfonso's list of artifacts (the
    /// place's list with none) while that row is review `review`.
    Reader {
        pane: u64,
        agent: Option<String>,
        review: String,
    },
}

/// The document a Send is about, as the window shows it now.
struct Shows {
    key: String,
    subject: Subject,
    /// The chat session a file came from, which names whom its notes go to.
    from: Option<(String, String)>,
    /// The review whose notes the window shows with the drafts.
    review: Option<String>,
}

/// What the window `which` shows for `origin` now, or none once it no
/// longer shows it. A reader's picked row is checked apart from this
/// ([`picks`]): working it out joins the artifact lists.
fn showing(s: &App, which: WindowId, origin: &Origin) -> Option<Shows> {
    match origin {
        Origin::Margin { serial } => {
            super::super::active(s, which).filter(|opened| opened.serial == *serial)?;
            let (view, _) = shown(s, which)?;
            Some(Shows {
                key: view.key.clone(),
                subject: view.subject.clone(),
                from: view.from.clone(),
                review: s
                    .documents
                    .notes
                    .activity
                    .review(&view.key)
                    .map(str::to_owned),
            })
        }
        Origin::Reader {
            pane,
            agent,
            review,
        } => {
            let follows = s.view_of(which).root.pane_subject(*pane).map(|(_, a)| a);
            if follows != agent.as_deref()
                || !s.shown_panes(which).contains(&(*pane, Component::Reader))
            {
                return None;
            }
            let detail = s.data.reviews.by_id.get(review)?.detail.as_ref()?;
            let on = reader::on_review(s, detail)?;
            Some(Shows {
                key: on.key,
                subject: on.subject,
                from: None,
                review: Some(review.clone()),
            })
        }
    }
}

/// Whether a reader at `origin` still has its review picked in the window
/// `which`; a margin has no pick.
fn picks(s: &App, which: WindowId, origin: &Origin) -> bool {
    match origin {
        Origin::Margin { .. } => true,
        Origin::Reader { agent, review, .. } => {
            reader::picked_review(s, which, agent.as_deref()).as_ref() == Some(review)
        }
    }
}

/// The versions of everything a reader's picked row in the window `which`
/// is worked out from: the lists each computer holds and how they are
/// joined, the links, the fleet and projects, and the window's own picks
/// and filters. The pick is worked out again only once one of them moved.
fn pick_versions(s: &App, which: WindowId) -> [u64; 9] {
    let window = s.windows.get(which);
    [
        Shown::version(&s.data.artifacts),
        Shown::version(&s.data.remote_artifacts),
        Shown::version(&s.data.seen_reviews),
        Shown::version(&s.data.computer_bindings),
        Shown::version(&s.data.projects),
        ShownBy::version(&s.data.residences),
        ShownBy::version(&s.model),
        Shown::version(&window.panes.artifacts),
        Shown::version(&window.rail_list),
    ]
}

/// A batch of review notes kept for retry can change destinations before the
/// lists update. A confirmation in progress must still name the same computer.
fn route_versions(data: &Data) -> [u64; 6] {
    [
        Shown::version(&data.artifacts),
        Shown::version(&data.remote_artifacts),
        Shown::version(&data.asks),
        Shown::version(&data.computer_bindings),
        Shown::version(&data.review_moves),
        ShownBy::version(&data.bindings),
    ]
}

/// Whether the control at `origin`, which shows review `review`, offers Send
/// for the drafts `notes`, by its own rule: the margin's footer, or the
/// reader's bar.
fn offered(
    s: &App,
    origin: &Origin,
    notes: Option<&Notes>,
    review: Option<&str>,
    sending: bool,
) -> bool {
    match origin {
        Origin::Margin { .. } => {
            sending::footer(notes, review, false, sending, None, "", s.zone()).enabled
        }
        Origin::Reader { review, .. } => {
            review_send::bar(notes, review, sending, None, "", s.zone())
                .and_then(|bar| bar.send)
                .is_some_and(|send| send.enabled)
        }
    }
}

/// Whom the notes on a file from chat session `from` go to, as the data
/// layer names that session's Fonso now.
fn routed(data: &Data, from: Option<&(String, String)>) -> Option<String> {
    let (harness, session) = from?;
    agent_of_session(harness, session, &data.residences, &data.owners)
}

/// What a round of the drafts under one key would go by, as the window
/// holds it now. A drawn Send and a press waiting for its check both hold
/// to these; any of them moving, even if it moves back, is another round.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Facts {
    /// The drafts' edit revision ([`crate::drafts::DraftsFile::notes_revision`]).
    revision: Option<u64>,
    /// The document's newest review as found, which new notes alone join.
    newest: Option<String>,
    /// The review shown with the drafts and the one a kept round goes to,
    /// each with the revision of its read: a changed note, a removed
    /// one included, moves it, and an unchanged read again does not.
    reviews: Vec<(String, Option<u64>)>,
    /// The Fonso the file's chat session belongs to now.
    routed: Option<String>,
    /// The computer the round would go to, and over which of its links: a
    /// link replaced since is another place. None without drafts.
    place: Option<WritePlace>,
}

impl Facts {
    fn of(s: &App, key: &str, from: Option<&(String, String)>, review: Option<&str>) -> Self {
        let notes = s.drafts.notes(key);
        let newest = s.documents.notes.activity.review(key);
        let mut ids: Vec<&str> = review.into_iter().collect();
        if let Some(on) = notes.and_then(|notes| notes.round.as_ref()?.review())
            && !ids.contains(&on)
        {
            ids.push(on);
        }
        Self {
            revision: s.drafts.notes_revision(key),
            reviews: ids
                .into_iter()
                .map(|id| (id.to_owned(), s.data.reviews.detail_revision(id)))
                .collect(),
            routed: routed(&s.data, from),
            place: notes.map(|notes| {
                let joins = notes.joins(review, newest);
                s.data.draft_round_place(notes, joins)
            }),
            newest: newest.map(str::to_owned),
        }
    }
}

/// One press on Send, as the window showed what it would send.
struct Pressed {
    origin: Origin,
    key: String,
    subject: Subject,
    from: Option<(String, String)>,
    /// The review the window showed the drafts with.
    review: Option<String>,
    /// The Fonso the round goes to, as the model names it.
    recipient: Option<String>,
    facts: Facts,
    /// The drafts as pressed, kept to work out the round's place again when
    /// the connection's data changes, which it changes before the drafts
    /// could.
    notes: Option<Notes>,
    /// The versions [`route_versions`] gave when the round's place was last
    /// found as pressed, and [`pick_versions`] gave when the reader's pick
    /// was.
    route_seen: Cell<Option<[u64; 6]>>,
    pick_seen: Cell<Option<[u64; 9]>>,
}

impl Pressed {
    fn of(s: &App, which: WindowId, origin: Origin) -> Option<Self> {
        let shows = showing(s, which, &origin)?;
        if !picks(s, which, &origin) {
            return None;
        }
        Some(Self {
            recipient: rules::agent_of(&shows.subject, &s.model),
            facts: Facts::of(s, &shows.key, shows.from.as_ref(), shows.review.as_deref()),
            notes: s.drafts.notes(&shows.key).cloned(),
            route_seen: Cell::new(Some(route_versions(&s.data))),
            pick_seen: Cell::new(Some(pick_versions(s, which))),
            key: shows.key,
            subject: shows.subject,
            from: shows.from,
            review: shows.review,
            origin,
        })
    }

    /// The operation the window `which` offers for the press now: none
    /// once it no longer shows the same document, or the same review for
    /// the same Fonso, once anything the round would go by changed, or
    /// once Send is no longer offered.
    fn current(&self, s: &App, which: WindowId) -> Option<Operation> {
        let shows = showing(s, which, &self.origin)?;
        if shows.key != self.key
            || shows.subject != self.subject
            || shows.from != self.from
            || shows.review != self.review
            || s.drafts.notes_revision(&self.key) != self.facts.revision
            || s.documents.notes.activity.review(&self.key) != self.facts.newest.as_deref()
            || rules::agent_of(&self.subject, &s.model) != self.recipient
            || !self.unchanged(&s.data)
            || !self.still_picked(s, which)
        {
            return None;
        }
        let notes = s.drafts.notes(&self.key);
        let sending = s.documents.notes.activity.sending(&self.key);
        let review = self.review.as_deref();
        if !offered(s, &self.origin, notes, review, sending) {
            return None;
        }
        sending::operation(&self.key, notes, review, sending)
    }

    /// Whether the reader still has the review picked, worked out again
    /// only once what the pick is worked out from moved.
    fn still_picked(&self, s: &App, which: WindowId) -> bool {
        let versions = pick_versions(s, which);
        if self.pick_seen.get() == Some(versions) {
            return true;
        }
        let picked = picks(s, which, &self.origin);
        if picked {
            self.pick_seen.set(Some(versions));
        }
        picked
    }

    /// Whether the data layer still names the same Fonso for the file's
    /// session, holds each review at the revision pressed, and would take
    /// the round to the same computer over the same link.
    fn unchanged(&self, data: &Data) -> bool {
        if routed(data, self.from.as_ref()) != self.facts.routed
            || self
                .facts
                .reviews
                .iter()
                .any(|(id, revision)| data.reviews.detail_revision(id) != *revision)
        {
            return false;
        }
        let versions = route_versions(data);
        if self.route_seen.get() == Some(versions) {
            return true;
        }
        let place = self.notes.as_ref().map(|notes| {
            let joins = notes.joins(self.review.as_deref(), self.facts.newest.as_deref());
            data.draft_round_place(notes, joins)
        });
        let same = place == self.facts.place;
        if same {
            self.route_seen.set(Some(versions));
        }
        same
    }
}

/// Sends the round `origin` shows on `press`, which the control or key
/// that took it counted once. The person's own pointer or physical key
/// sends at once; any other press asks the computer check first and sends
/// once that is confirmed. Asking, waiting for or ending a check freezes,
/// saves, looks up and sends nothing.
pub(super) fn send(s: &mut App, tx: &mut Tx, origin: Origin, press: Press) {
    let which = s.windows.id_of(tx.window_key());
    let Some(pressed) = Pressed::of(s, which, origin) else {
        return;
    };
    let Some(operation) = pressed.current(s, which) else {
        return;
    };
    let pressed = Rc::new(pressed);
    let (current, arrival) = (pressed.clone(), pressed.clone());
    screen_reader::perform(
        s,
        tx,
        SEND,
        SUMMARY.into(),
        press,
        Target::new(
            move |s: &App, owner| current.current(s, owner),
            move |data: &Data, _| arrival.unchanged(data),
        ),
        move |s, tx| {
            let (key, on) = (pressed.key.clone(), pressed.review.clone());
            go(s, tx.window_key(), key, on, operation);
        },
    );
}

/// A Send as shown: where, for which drafts and review, and what their round
/// would go by then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DrawnSend {
    origin: Origin,
    key: String,
    from: Option<(String, String)>,
    review: Option<String>,
    facts: Facts,
}

impl DrawnSend {
    /// Send at `origin`, for the drafts under `key` on the document that
    /// file chat session `from` names the recipient of, shown with review
    /// `review`, as they are now.
    pub(crate) fn of(
        s: &App,
        origin: Origin,
        key: &str,
        from: Option<&(String, String)>,
        review: Option<&str>,
    ) -> Self {
        Self {
            facts: Facts::of(s, key, from, review),
            key: key.to_owned(),
            from: from.cloned(),
            review: review.map(str::to_owned),
            origin,
        }
    }

    /// Keep the Send button's own key stable for keyboard focus. The UI
    /// delivers a pointer release to the current handler at the path where
    /// the press began. Changing the parent row's key when the draft or
    /// destination changes prevents that release from sending a new round.
    pub(crate) fn key(&self, control: &str) -> String {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (self, control).hash(&mut hasher);
        format!("{control}-for-{:x}", hasher.finish())
    }

    /// A press on Send `control` as drawn. What the round would go by may
    /// change before the window draws again; a press on Send drawn for
    /// another round then does nothing.
    pub(crate) fn press(&self, s: &mut App, tx: &mut Tx, control: &str) {
        let now = Facts::of(s, &self.key, self.from.as_ref(), self.review.as_deref());
        if now != self.facts {
            return;
        }
        let press = s.press_kind(control, tx);
        send(s, tx, self.origin.clone(), press);
    }
}
