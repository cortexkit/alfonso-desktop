//! The page's one draft, which every window shares, and how a change
//! travels: the page as saved, the last good reply, one request at a time
//! and the presses that wait behind it. Answers in codes; the sentences are
//! in [`super::words`].
//!
//! Everything that happens is told to [`PageDraft`], which sends nothing
//! itself: after each event, and once a minute while a window shows the
//! page, the app calls [`PageDraft::poll`], sends the one request it gives,
//! and hands the reply to [`PageDraft::answered`]. A request the page stops
//! waiting for is forgotten here, so its reply changes nothing and the app
//! may drop the call.
//!
//! The draft is the `base` and `edits` of the last good reply. They are
//! kept as they came and never made, changed or merged here.
//!
//! AI Model Routing's settings can also be changed on the Advanced tab,
//! which has a draft of its own. This page's controls are off while that
//! one holds a change. The caller checks that before it passes on a press,
//! and [`PageDraft::holds_change`] is the same question the other way
//! round.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::wire::routing_page::{
    AskedChange, Base, Draft, Failure, InvalidReason, Number, Page, PageQuery, PaidChoice,
};

mod checks;
mod control;
#[cfg(test)]
mod tests;

pub use control::{Control, Slider};

/// How long after the last request a page in sight is read again.
const REFRESH: Duration = Duration::from_secs(60);

/// One request the draft waits for. Its number is never used again, so a
/// reply names the request it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId(u64);

/// A press held down and not released yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldId(u64);

/// One drag of a slider, from the press to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragId(u64);

/// One connection to this computer's daemon. A connection that comes back
/// is another one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkId(u64);

/// A `route.settings_page` request to send now.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: RequestId,
    pub query: PageQuery,
}

/// What [`PageDraft::poll`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub request: Option<Request>,
    /// Whether anything a window shows may have changed.
    pub changed: bool,
}

/// Why every control of the page is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    Saving,
    /// Routing can't serve this page now. The draft is kept, and can only
    /// be discarded until routing serves the page again.
    NotEligible,
    /// The settings changed since the draft was started. It can only be
    /// discarded.
    Stale,
    /// A change couldn't be worked out. It can be tried again, by this
    /// number, or everything can be discarded.
    Failed(RequestId),
    /// The page is being read as saved.
    Reading,
    /// That read failed. It can be tried again, by this number.
    ReadFailed(RequestId),
    /// The page is being read again with the draft, to see that it still
    /// holds.
    AskingAgain,
}

/// Why one control takes no press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shut {
    Off(Off),
    /// An earlier press on the same setting has no reply yet.
    Waiting,
    /// What the change is about is no longer on the page, or isn't what it
    /// was when the person pressed.
    Gone,
    /// The setting is locked, or its model can't run here. The page says
    /// why.
    Locked,
    /// The page doesn't offer this value.
    NotAllowed,
}

/// Why a press the person made was dropped without being used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unused {
    SettingsChanged,
    LinkChanged,
}

/// A change routing refused, said under its control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub control: Control,
    pub reason: Option<InvalidReason>,
}

/// How a press came. It matters only for a slider, where a value set by key
/// takes the place of one before it that is still waiting to be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Press,
    /// A key on a slider, or a value a screen reader sets.
    Keys,
}

/// What a save starts from: exactly what the person sees.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveStart {
    pub draft: Draft,
    pub page: Arc<Page>,
    pub link: LinkId,
}

/// What a save leaves of the draft.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveEnd {
    /// The settings are saved. The page is read again as they are now.
    Applied,
    /// Nothing was saved, and the draft stays.
    Kept,
    /// Nothing was saved, and the draft is asked for again before a control
    /// works.
    AskAgain,
    /// Nothing was saved, and routing answered the draft with this page.
    Shown(Box<Page>),
    /// The settings changed since the draft was started, or it can't be
    /// told what was saved.
    Stale,
}

/// A change the person asked for, and what it was asked on.
#[derive(Clone, Debug, PartialEq)]
struct Ask {
    change: AskedChange,
    control: Control,
    base: Base,
    /// The entries of the order it replaces, as they stood.
    entries: Option<Vec<String>>,
}

/// Where a change in the queue comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Press,
    Keys,
    Drag(DragId),
}

/// One thing waiting to be sent, or sent and waiting for its reply.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    /// Its place in the queue, which is sorted by this. A drag's values all
    /// stand where the drag began.
    place: u64,
    work: Work,
}

#[derive(Clone, Debug, PartialEq)]
enum Work {
    Change { ask: Ask, origin: Origin },
    Undo(Undo),
}

/// The page before a drag, asked for when the person gives the drag up.
#[derive(Clone, Debug, PartialEq)]
struct Undo {
    before: Draft,
    control: Control,
    /// The value the slider had, as the change that would set it. It is
    /// shown while the page comes and never sent.
    value: AskedChange,
}

impl Entry {
    fn control(&self) -> &Control {
        match &self.work {
            Work::Change { ask, .. } => &ask.control,
            Work::Undo(undo) => &undo.control,
        }
    }

    fn value(&self) -> &AskedChange {
        match &self.work {
            Work::Change { ask, .. } => &ask.change,
            Work::Undo(undo) => &undo.value,
        }
    }

    fn comes_from(&self, from: Origin) -> bool {
        matches!(&self.work, Work::Change { origin, .. } if *origin == from)
    }
}

#[derive(Clone, Debug)]
struct Sent {
    id: RequestId,
    query: PageQuery,
    purpose: Purpose,
}

#[derive(Clone, Debug)]
enum Purpose {
    /// A change or an undone drag, taken out of the queue to be sent.
    Entry(Box<Entry>),
    /// The page as saved, which every control waits for.
    Read,
    /// The draft, asked for again before a control works.
    Again,
    /// The same page once more, with the controls live.
    Refresh,
}

#[derive(Clone, Debug)]
struct Held {
    id: HeldId,
    ask: Ask,
}

#[derive(Clone, Debug)]
struct Drag {
    id: DragId,
    slider: Slider,
    /// Whether it takes no more values, because something came between.
    /// Presses made since it began still wait for its end, and giving it up
    /// still takes back what it set.
    frozen: bool,
    /// The last value it asked for.
    last: Option<AskedChange>,
    /// What giving it up goes back to, once a value of it was sent.
    undo: Option<Undo>,
}

/// The page's state between requests, one for the whole app.
#[derive(Clone, Debug, Default)]
pub struct PageDraft {
    /// The last number given to a request, a press or a drag.
    serial: u64,
    link: LinkId,
    eligible: bool,
    /// Whether a page that was read stands although `eligible` is false,
    /// because it isn't known yet whether routing serves it on the next
    /// connection.
    unsettled: bool,
    /// How many windows show the page.
    windows: usize,
    /// The last good reply.
    page: Option<Arc<Page>>,
    /// The last reply without edits, and the connection it came over.
    saved: Option<(LinkId, Arc<Page>)>,
    /// Whether `page` no longer says what is saved or drafted, after a
    /// discard or a save, so that the page has to be read as saved first.
    outdated: bool,
    /// The failed read of the page as saved, while nothing better came.
    read_failed: Option<RequestId>,
    /// Whether the draft has to be asked for again before a control works.
    again: bool,
    /// Whether the page is read at once because its settings are old.
    reread: bool,
    /// Whether a refresh waits for its moment.
    due: bool,
    /// When the last request was sent.
    asked_at: Option<Instant>,
    out: Option<Sent>,
    /// The request whose reply failed or was lost, for Try again.
    failed: Option<Sent>,
    /// The failed request, to be sent once more.
    retry: Option<Sent>,
    queue: VecDeque<Entry>,
    drag: Option<Drag>,
    held: Vec<Held>,
    stale: bool,
    saving: bool,
    unused: Option<Unused>,
    refusals: Vec<Refusal>,
}

/// What the page shows.
impl PageDraft {
    /// The last good reply, to show on every tab. While [`Self::off`] says
    /// that the page is being read, it can be older than the settings.
    pub fn page(&self) -> Option<&Arc<Page>> {
        self.page.as_ref()
    }

    /// Whether the page stands in place of the module's list of settings:
    /// while routing serves it, and as long as its draft holds a change.
    /// A page that was read also stands while the connection is gone.
    pub fn stands(&self) -> bool {
        self.eligible || self.unsettled || self.holds_change()
    }

    /// Whether the draft holds a change: from the first press it accepts
    /// until no edit is left and nothing is out, waiting, failed or being
    /// saved.
    pub fn holds_change(&self) -> bool {
        let out = self.out.as_ref();
        self.saving
            || self.has_edits()
            || !self.queue.is_empty()
            || self.failed.is_some()
            || self.retry.is_some()
            || out.is_some_and(|sent| matches!(sent.purpose, Purpose::Entry(_) | Purpose::Again))
    }

    /// Why every control is off, if they are.
    pub fn off(&self) -> Option<Off> {
        if self.saving {
            Some(Off::Saving)
        } else if !self.eligible {
            Some(Off::NotEligible)
        } else if self.stale {
            Some(Off::Stale)
        } else if let Some(sent) = &self.failed {
            Some(Off::Failed(sent.id))
        } else if self.unread() {
            Some(self.read_failed.map_or(Off::Reading, Off::ReadFailed))
        } else if self.again {
            Some(Off::AskingAgain)
        } else {
            None
        }
    }

    /// [`Self::off`] as the controls are drawn. While the connection is gone
    /// for a moment they look as they did, and a press on one does nothing.
    /// A page that holds a change says that it can't be taken now.
    pub fn drawn_off(&self) -> Option<Off> {
        self.off().filter(|off| {
            let away = self.unsettled && !self.holds_change();
            !(away && *off == Off::NotEligible)
        })
    }

    /// Whether the control that asks for `change` is drawn as one that takes
    /// it now.
    pub fn takes(&self, change: &AskedChange) -> Result<(), Shut> {
        self.asking_unless(self.drawn_off(), change).map(drop)
    }

    /// The value last asked for on `control`, while it has no reply yet:
    /// the control shows it at once, marked as pending. A drag given up
    /// shows the value from before it. The value is given as the change
    /// that sets it.
    pub fn pending(&self, control: &Control) -> Option<&AskedChange> {
        self.entries()
            .filter(|entry| entry.control() == control)
            .last()
            .map(Entry::value)
    }

    /// The last change routing refused on `control`.
    pub fn refusal(&self, control: &Control) -> Option<&Refusal> {
        self.refusals.iter().find(|r| r.control == *control)
    }

    /// Whether tasks may use a paid key by themselves, while nobody has
    /// decided it in the saved settings. A draft that answers it leaves the
    /// question open here until it is saved.
    pub fn open_question(&self) -> Option<&PaidChoice> {
        let page = self.page.as_ref().filter(|_| !self.outdated)?;
        let saved = self.saved.as_ref().map(|(_, saved)| saved);
        saved
            .filter(|saved| saved.base == page.base)
            .unwrap_or(page)
            .paid_choice
            .as_ref()
    }

    /// Why a press was dropped, until the next press or a discard.
    pub fn unused(&self) -> Option<Unused> {
        self.unused
    }

    /// The settings a simulation is asked about. None while the page has to
    /// be read first.
    pub fn draft(&self) -> Option<Draft> {
        let page = self.page.as_ref().filter(|_| !self.outdated)?;
        Some(page.draft())
    }

    /// The connection the page is on. A reply asked for over another one
    /// doesn't count.
    pub fn link(&self) -> LinkId {
        self.link
    }

    /// Whether routing serves this page on the connection there is now.
    pub fn eligible(&self) -> bool {
        self.eligible
    }

    fn has_edits(&self) -> bool {
        !self.outdated && self.page.as_ref().is_some_and(|p| !p.edits.is_empty())
    }

    fn unread(&self) -> bool {
        self.outdated || self.page.is_none()
    }

    /// Everything asked for without a reply yet, the earliest first.
    fn entries(&self) -> impl Iterator<Item = &Entry> {
        [&self.out, &self.failed, &self.retry]
            .into_iter()
            .flatten()
            .filter_map(|sent| match &sent.purpose {
                Purpose::Entry(entry) => Some(entry.as_ref()),
                _ => None,
            })
            .chain(&self.queue)
    }

    /// `change` as a press made now, if the page takes it.
    fn asking(&self, change: &AskedChange) -> Result<Ask, Shut> {
        self.asking_unless(self.off(), change)
    }

    fn asking_unless(&self, off: Option<Off>, change: &AskedChange) -> Result<Ask, Shut> {
        let page = match (off, &self.page) {
            (Some(off), _) => return Err(Shut::Off(off)),
            (None, None) => return Err(Shut::Off(Off::Reading)),
            (None, Some(page)) => page,
        };
        let control = Control::of(change);
        if !control.is_slider() && self.entries().any(|entry| *entry.control() == control) {
            return Err(Shut::Waiting);
        }
        checks::takes(page, change)?;
        Ok(Ask {
            base: page.base.clone(),
            entries: checks::entries_of(page, change),
            change: change.clone(),
            control,
        })
    }
}

/// What the person does.
impl PageDraft {
    /// Takes a press: one that needs no release, such as a key's or a
    /// screen reader's. It is sent at its turn.
    pub fn press(&mut self, change: &AskedChange, by: By) -> Result<(), Shut> {
        let ask = self.asking(change)?;
        let origin = match by {
            By::Press => Origin::Press,
            By::Keys => Origin::Keys,
        };
        self.accept(ask, origin);
        Ok(())
    }

    /// Notes that the pointer went down on a control that asks for
    /// `change`. Nothing is sent before [`Self::release`], and no refresh
    /// runs until the press has ended, so every held press must end in
    /// `release` or [`Self::let_go`].
    pub fn hold(&mut self, change: &AskedChange) -> Result<HeldId, Shut> {
        let ask = self.asking(change)?;
        let id = HeldId(self.number());
        self.held.push(Held { id, ask });
        Ok(id)
    }

    /// Takes a held press now that the pointer went up on its control,
    /// which asks for `now` at this moment. Sends nothing when the control
    /// means something else than at the press, or when anything came
    /// between that ends a held press. Returns whether it was taken.
    pub fn release(&mut self, held: HeldId, now: &AskedChange) -> bool {
        let Some(at) = self.held.iter().position(|each| each.id == held) else {
            return false;
        };
        let held = self.held.remove(at);
        held.ask.change == *now && self.press(now, By::Press).is_ok()
    }

    /// Ends a held press without sending anything, because the pointer left
    /// the control or was lost.
    pub fn let_go(&mut self, held: HeldId) -> bool {
        let before = self.held.len();
        self.held.retain(|each| each.id != held);
        self.held.len() != before
    }

    /// Starts a drag of `slider`. None while the slider is off or another
    /// drag is under way. Presses made during a drag wait for its end, so
    /// every drag must end in [`Self::end_drag`] or [`Self::undo_drag`],
    /// also when its window closes.
    pub fn start_drag(&mut self, slider: Slider) -> Option<DragId> {
        let page = self.page.as_ref()?;
        if self.off().is_some() || self.drag.is_some() || !is_live(page, &slider) {
            return None;
        }
        let id = DragId(self.number());
        self.drag = Some(Drag {
            id,
            slider,
            frozen: false,
            last: None,
            undo: None,
        });
        Some(id)
    }

    /// Takes the value under the pointer. It replaces a value of the same
    /// drag that hasn't been sent yet.
    pub fn drag_to(&mut self, drag: DragId, value: Number) -> bool {
        let Some(active) = self.drag.as_ref().filter(|d| d.id == drag && !d.frozen) else {
            return false;
        };
        let change = active.slider.change(value);
        let shown = || self.page.as_ref().and_then(|page| active.slider.on(page));
        let same = match (&active.last, self.pending(&Control::of(&change))) {
            (Some(last), _) => *last == change,
            (None, Some(pending)) => *pending == change,
            (None, None) => shown().as_ref() == Some(&change),
        };
        if same {
            return false;
        }
        let Ok(ask) = self.asking(&change) else {
            return false;
        };
        if let Some(active) = &mut self.drag {
            active.last = Some(change);
        }
        self.accept(ask, Origin::Drag(drag));
        true
    }

    /// Ends a drag at `value`, which stays.
    pub fn end_drag(&mut self, drag: DragId, value: Number) -> bool {
        self.drag_to(drag, value);
        self.drag.take_if(|active| active.id == drag).is_some()
    }

    /// Gives a drag up, because of Escape or a lost pointer. A value of it
    /// that wasn't sent is dropped. If one was, the page from before the
    /// drag is asked for, which takes back exactly what the drag did.
    pub fn undo_drag(&mut self, drag: DragId) -> bool {
        let Some(ended) = self.drag.take_if(|active| active.id == drag) else {
            return false;
        };
        self.queue
            .retain(|entry| !entry.comes_from(Origin::Drag(drag)));
        if let Some(undo) = ended.undo {
            self.put(Entry {
                place: drag.0,
                work: Work::Undo(undo),
            });
        }
        true
    }

    /// Sends the request with this number once more. It does nothing when
    /// that request is no longer the one that failed.
    pub fn try_again(&mut self, failed: RequestId) -> bool {
        if let Some(sent) = self.failed.take_if(|sent| sent.id == failed) {
            self.retry = Some(sent);
            return true;
        }
        if self.read_failed != Some(failed) {
            return false;
        }
        self.read_failed = None;
        // A refresh sent since the failure is the same read.
        if let Some(sent) = &mut self.out {
            sent.purpose = Purpose::Read;
        }
        true
    }

    /// Whether there is a change to discard.
    pub fn can_discard(&self) -> bool {
        !self.saving && self.holds_change()
    }

    /// Empties the draft and everything asked for, in every window. The
    /// saved page is shown again if it is known to be still right, and read
    /// otherwise.
    pub fn discard(&mut self) -> bool {
        if !self.can_discard() {
            return false;
        }
        self.unused = None;
        if !self.eligible {
            self.close();
            return true;
        }
        let saved = self.still_saved().cloned();
        self.drop_presses();
        self.refusals.clear();
        self.stale = false;
        self.again = false;
        self.outdated = saved.is_none();
        self.page = saved.or(self.page.take());
        true
    }

    /// The saved page held, if the last good reply rests on the same
    /// settings and the same list of models, and it came over the
    /// connection there is now.
    fn still_saved(&self) -> Option<&Arc<Page>> {
        let last = self.page.as_ref().filter(|_| !self.stale)?;
        let (link, saved) = self.saved.as_ref()?;
        (*link == self.link && saved.base == last.base && saved.catalog == last.catalog)
            .then_some(saved)
    }

    fn accept(&mut self, ask: Ask, origin: Origin) {
        self.unused = None;
        self.refusals.retain(|r| r.control != ask.control);
        // Only a value of the same drag, or a key's value right after
        // another key's, gives way. Any other one before it was settled by
        // the person and is still sent. A key pressed during a drag comes
        // after it, so it leaves the values from before the drag alone.
        let began = self.drag.as_ref().map_or(0, |drag| drag.id.0);
        let earlier = self
            .queue
            .iter_mut()
            .rfind(|entry| *entry.control() == ask.control);
        let place = match (origin, earlier) {
            (Origin::Keys, Some(entry))
                if entry.comes_from(Origin::Keys) && entry.place > began =>
            {
                entry.work = Work::Change { ask, origin };
                return;
            }
            (Origin::Drag(drag), _) => {
                self.queue.retain(|entry| !entry.comes_from(origin));
                drag.0
            }
            _ => self.number(),
        };
        self.put(Entry {
            place,
            work: Work::Change { ask, origin },
        });
    }

    /// Puts `entry` in the queue at its place, after those of the same one.
    fn put(&mut self, entry: Entry) {
        let at = self.queue.partition_point(|each| each.place <= entry.place);
        self.queue.insert(at, entry);
    }

    fn number(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

/// What travels.
impl PageDraft {
    /// The request to send now, if there is one. `now` is the time of the
    /// call, for the read once a minute.
    pub fn poll(&mut self, now: Instant) -> Step {
        let shut = self.saving || !self.eligible || self.stale || self.failed.is_some();
        if shut || self.out.is_some() {
            return Step::default();
        }
        let waiting = self.queue.len();
        let Some((query, purpose)) = self.next(now) else {
            return Step {
                request: None,
                changed: self.queue.len() != waiting,
            };
        };
        let id = RequestId(self.number());
        self.asked_at = Some(now);
        self.out = Some(Sent {
            id,
            query: query.clone(),
            purpose,
        });
        Step {
            request: Some(Request { id, query }),
            changed: true,
        }
    }

    fn next(&mut self, now: Instant) -> Option<(PageQuery, Purpose)> {
        if let Some(sent) = self.retry.take() {
            return Some((sent.query, sent.purpose));
        }
        let purpose = if self.unread() && self.read_failed.is_none() {
            if self.page.is_none() && self.windows == 0 {
                return None;
            }
            Purpose::Read
        } else if self.again {
            Purpose::Again
        } else if self.reread {
            Purpose::Refresh
        } else {
            if let Some(next) = self.next_entry() {
                return Some(next);
            }
            if !self.refresh_starts(now) {
                return None;
            }
            Purpose::Refresh
        };
        self.reread = false;
        self.due = false;
        Some((self.query(), purpose))
    }

    /// Takes the first entry of the queue whose turn it is, dropping those
    /// before it that no longer fit the page.
    fn next_entry(&mut self) -> Option<(PageQuery, Purpose)> {
        let page = self.page.clone()?;
        loop {
            // What was asked for after a drag began waits for its end.
            let first = self.queue.front()?.place;
            if self.drag.as_ref().is_some_and(|drag| first > drag.id.0) {
                return None;
            }
            let entry = self.queue.pop_front()?;
            let query = match &entry.work {
                Work::Change { ask, origin } => {
                    if checks::still_stands(&page, ask).is_err() {
                        self.unused = Some(Unused::SettingsChanged);
                        continue;
                    }
                    self.note_undo(&page, ask, *origin);
                    PageQuery::Change {
                        draft: page.draft(),
                        change: ask.change.clone(),
                    }
                }
                // Other settings are saved now, and the drag's values never
                // became edits on them.
                Work::Undo(undo) if undo.before.base != page.base => continue,
                Work::Undo(undo) => PageQuery::Draft(undo.before.clone()),
            };
            return Some((query, Purpose::Entry(Box::new(entry))));
        }
    }

    /// Keeps the draft from before a drag when its first value is sent.
    fn note_undo(&mut self, page: &Page, ask: &Ask, origin: Origin) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        if origin == Origin::Drag(drag.id) && drag.undo.is_none() {
            drag.undo = drag.slider.on(page).map(|value| Undo {
                before: page.draft(),
                control: ask.control.clone(),
                value,
            });
        }
    }

    /// The page as it stands: with the draft's edits, or as saved.
    fn query(&self) -> PageQuery {
        match &self.page {
            Some(page) if self.has_edits() => PageQuery::Draft(page.draft()),
            _ => PageQuery::Saved {},
        }
    }

    /// A refresh waits until nothing is asked for and no press is held.
    fn refresh_starts(&self, now: Instant) -> bool {
        let minute = |at| now.saturating_duration_since(at) >= REFRESH;
        self.windows > 0
            && self.queue.is_empty()
            && self.held.is_empty()
            && self.drag.is_none()
            && (self.due || self.asked_at.is_none_or(minute))
    }

    /// Takes the reply to a request. One to an older request, or to one
    /// that was dropped since, changes nothing. Returns whether it counted.
    pub fn answered(&mut self, id: RequestId, reply: Result<Page, Failure>) -> bool {
        let Some(sent) = self.out.as_ref().filter(|sent| sent.id == id) else {
            return false;
        };
        let asked_on = match &sent.query {
            PageQuery::Saved {} => None,
            PageQuery::Draft(draft) | PageQuery::Change { draft, .. } => Some(&draft.base),
        };
        let failure = match reply {
            // Routing never answers from other settings than the ones it is
            // asked about, so such a page is no answer to this request.
            Ok(page) if asked_on.is_none_or(|base| page.base == *base) => {
                let refresh = matches!(sent.purpose, Purpose::Refresh);
                self.out = None;
                self.show(page, refresh);
                return true;
            }
            Ok(_) => None,
            Err(failure) => Some(failure),
        };
        if asked_on.is_some() && matches!(failure, Some(Failure::SettingsChanged(_))) {
            self.settings_changed();
            return true;
        }
        let Some(sent) = self.out.take() else {
            return true;
        };
        match &sent.purpose {
            Purpose::Refresh => return true,
            Purpose::Read => {
                self.read_failed = Some(id);
                return true;
            }
            Purpose::Entry(entry) => {
                if let (Work::Change { ask, .. }, Some(Failure::InvalidChange(reason))) =
                    (&entry.work, failure)
                {
                    let control = ask.control.clone();
                    self.refusals.retain(|r| r.control != control);
                    self.refusals.push(Refusal { control, reason });
                    return true;
                }
            }
            Purpose::Again => {}
        }
        self.failed = Some(sent);
        self.interrupt();
        true
    }

    /// Shows a good reply. `refresh` says that nobody asked for it, so a
    /// press held or a drag under way ends with it.
    fn show(&mut self, page: Page, refresh: bool) {
        let page = Arc::new(page);
        if self.page.as_ref().is_none_or(|old| old.base != page.base) {
            self.refusals.clear();
        }
        if page.edits.is_empty() {
            self.saved = Some((self.link, page.clone()));
        }
        self.outdated = false;
        self.read_failed = None;
        self.again = false;
        if refresh {
            self.interrupt();
        }
        self.held
            .retain(|held| checks::still_stands(&page, &held.ask).is_ok());
        if let Some(drag) = &mut self.drag {
            drag.frozen |= !is_live(&page, &drag.slider);
        }
        self.page = Some(page);
    }

    /// Ends the presses held, which send nothing any more. A drag takes no
    /// more values, but can still be given up.
    fn interrupt(&mut self) {
        self.held.clear();
        if let Some(drag) = &mut self.drag {
            drag.frozen = true;
        }
    }

    /// Routing refused a request because other settings are saved now. A
    /// draft with edits is kept to be discarded, and asks nothing more.
    /// Without one the page is read again.
    fn settings_changed(&mut self) {
        let dropped = self.drop_presses();
        self.refusals.clear();
        self.again = false;
        self.stale = self.has_edits();
        self.reread = !self.stale;
        if self.stale {
            self.unused = None;
        } else if dropped {
            self.unused = Some(Unused::SettingsChanged);
        }
    }

    /// Drops everything asked for: the request out, the one that failed,
    /// the queue, the presses held and the drag. Returns whether a change
    /// of the person's was among them.
    fn drop_presses(&mut self) -> bool {
        let dragged = self.drag.take().is_some_and(|drag| drag.last.is_some());
        let dropped = dragged || self.entries().next().is_some();
        // A refresh that was on its way is still wanted.
        self.due |= matches!(
            self.out.take(),
            Some(Sent {
                purpose: Purpose::Refresh,
                ..
            })
        );
        self.failed = None;
        self.retry = None;
        self.queue.clear();
        self.held.clear();
        dropped
    }
}

/// What happens around the page.
impl PageDraft {
    /// How many windows show the page now. It is read again when one more
    /// does.
    pub fn shown_in(&mut self, windows: usize) -> bool {
        let entered = windows > self.windows;
        self.windows = windows;
        self.due |= entered;
        entered
    }

    /// Reads the page again as soon as nothing stands in the way, because
    /// its settings or its list of models may have changed.
    pub fn read_again(&mut self) {
        self.due = true;
    }

    /// Takes a simulation's refusal, which was asked on the settings
    /// `base`, because other settings are saved now. It means the same for
    /// the draft as when one of its own requests is refused. Returns whether
    /// it still concerned the page.
    pub fn simulation_refused(&mut self, base: &Base) -> bool {
        let concerns = self.page.as_ref().is_some_and(|page| page.base == *base);
        if !concerns || self.stale || self.saving || !self.eligible || self.unread() {
            return false;
        }
        self.settings_changed();
        true
    }

    /// The connection to this computer's daemon ended or came back, and
    /// routing serves the page on it now, or doesn't. The request out and
    /// the queue belong to the old one and are dropped. A save under way
    /// goes on: it notices the new [`Self::link`] itself.
    pub fn link_changed(&mut self, eligible: bool) {
        self.unsettled = false;
        self.relink(eligible);
    }

    /// As [`Self::link_changed`], while it isn't known yet whether routing
    /// serves the page on the next connection. A page that was read stays in
    /// sight until [`Self::set_eligible`] says.
    pub fn link_unsettled(&mut self) {
        self.unsettled = self.page.is_some() && self.stands();
        self.relink(false);
    }

    fn relink(&mut self, eligible: bool) {
        self.link.0 += 1;
        self.eligible = eligible;
        if self.saving {
            self.again = true;
            return;
        }
        if self.drop_presses() {
            self.unused = Some(Unused::LinkChanged);
        }
        self.refusals.clear();
        self.read_failed = None;
        self.reread = false;
        self.again = self.has_edits() && !self.stale;
        self.due = true;
        self.close_unless_wanted();
    }

    /// Whether routing serves this page on the connection there is, and
    /// Settings lists its module. While it doesn't, a draft that holds a
    /// change is kept, with what the person asked for since.
    pub fn set_eligible(&mut self, eligible: bool) -> bool {
        let unsettled = std::mem::take(&mut self.unsettled);
        if self.eligible == eligible {
            self.close_unless_wanted();
            return unsettled;
        }
        self.turn_eligible(eligible)
    }

    /// The connection is gone, and nothing can be asked before the next one.
    pub fn out_of_reach(&mut self) -> bool {
        self.unsettled = self.page.is_some() && self.stands();
        self.eligible && self.turn_eligible(false)
    }

    fn turn_eligible(&mut self, eligible: bool) -> bool {
        self.eligible = eligible;
        if eligible {
            return true;
        }
        if self.saving {
            self.again = true;
            return true;
        }
        if self.holds_change() {
            self.interrupt();
            let sent = [self.out.take(), self.failed.take(), self.retry.take()];
            for sent in sent.into_iter().flatten() {
                if let Purpose::Entry(entry) = sent.purpose {
                    self.queue.push_front(*entry);
                }
            }
            self.reread = false;
            self.again = !self.stale;
        }
        self.close_unless_wanted();
        true
    }

    /// Whether the draft can be saved, as far as its travel goes: it has
    /// edits, every one is in the page shown, and nothing is on its way.
    pub fn settled(&self) -> bool {
        self.has_edits()
            && self.off().is_none()
            && self.entries().next().is_none()
            && self.out.is_none()
            && self.drag.is_none()
    }

    /// Starts a save of the draft as shown. Until [`Self::end_save`] every
    /// control is off and nothing is asked for.
    pub fn begin_save(&mut self) -> Option<SaveStart> {
        if !self.settled() {
            return None;
        }
        let page = self.page.clone()?;
        self.saving = true;
        self.held.clear();
        self.unused = None;
        self.refusals.clear();
        Some(SaveStart {
            draft: page.draft(),
            page,
            link: self.link,
        })
    }

    /// Ends the save under way.
    pub fn end_save(&mut self, end: SaveEnd) -> bool {
        if !std::mem::take(&mut self.saving) {
            return false;
        }
        match end {
            SaveEnd::Applied => {
                self.saved = None;
                self.outdated = true;
                self.again = false;
            }
            SaveEnd::Kept => {}
            SaveEnd::AskAgain => self.again = true,
            SaveEnd::Shown(page) => {
                // A reply from before a connection change is asked for again.
                let again = self.again;
                self.show(*page, false);
                self.again = again;
            }
            SaveEnd::Stale => {
                self.stale = true;
                self.again = false;
            }
        }
        self.close_unless_wanted();
        true
    }

    /// Ends the page when routing doesn't serve it and no change is kept.
    fn close_unless_wanted(&mut self) {
        if !self.stands() {
            self.close();
        }
    }

    /// Forgets the page. The module's list of settings takes its place, and
    /// the next time routing serves the page it is read from the start. Why
    /// a press was dropped is still said then.
    fn close(&mut self) {
        *self = Self {
            serial: self.serial,
            link: self.link,
            eligible: self.eligible,
            windows: self.windows,
            unused: self.unused,
            ..Self::default()
        };
    }
}

/// Whether `slider` stands on `page` and isn't locked.
fn is_live(page: &Page, slider: &Slider) -> bool {
    slider
        .on(page)
        .is_some_and(|value| checks::takes(page, &value) != Err(Shut::Locked))
}
