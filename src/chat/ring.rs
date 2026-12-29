//! Where the chat's keyboard stops stand and how their presses reach the controls.

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use alfonso_chat::list::thing::entry_of;
use alfonso_core::{
    panes::call_dialog::CallRef,
    panes::chat_ring::{self, Arrival, Kind, Status, Stop},
    wire::ask_calls::AskCalls,
};
use rune::{Color, El, Tx};

use super::{
    draw,
    items::{Does, Entry, Item},
    levels::{Kind as WorkKind, View},
    rows::{Held, List, Row, What},
};
use crate::state::Which;
use crate::{
    shown::{Change, Shown, ShownBy},
    state::App,
};

#[derive(Clone, Copy)]
pub(super) enum Press {
    None,
    Stretch,
    Entry,
    Arrival(usize),
    Ask,
    AskReply,
    CallCard,
    Changes,
    ChangesLink(bool),
    File(usize),
    Media(usize),
    Status(Does),
    Report,
}

pub(super) struct Target {
    pub row: usize,
    pub press: Press,
}

/// The stop with the ring, with what the rows and the key hints draw of it,
/// so that neither needs the list of all stops.
#[derive(Clone)]
pub(super) struct Picked {
    pub id: String,
    /// The key of the row it stands in.
    pub row: Arc<str>,
    pub kind: Kind<String>,
}

/// What a row's stops depend on beside the row itself.
#[derive(Clone, Copy)]
pub(super) struct Offers<'a> {
    pub view: &'a View,
    /// The pieces of thinking the person opened whole.
    pub unfolded: &'a HashSet<String>,
    pub reports: &'a HashSet<String>,
    pub controls: &'a Controls,
}

#[derive(Default)]
pub(super) struct Stops {
    pub rules: Vec<Stop<String>>,
    targets: Vec<Target>,
    by_id: HashMap<String, usize>,
}

/// Whose chat the stops stand in.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Whose {
    /// A read-only transcript's, which has no stops.
    #[default]
    Reader,
    Alfonso,
    /// A quick session's. Its rows are stops like any chat's, except those
    /// that open something of an Alfonso's: it has none.
    Quick,
}

/// The inputs that can change which held cards are buttons without changing their rows.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Controls {
    whose: Whose,
    /// The answers to asks that open their ask, by their rows.
    ask_replies: HashSet<String>,
    /// In a chat that is one list every answer names its ask, and all open it
    /// but for these asks, which Prefrontal no longer keeps.
    pruned: Option<HashSet<String>>,
}

impl Controls {
    pub fn from_chat(items: &[Item], has_alfonso: bool, calls: &AskCalls) -> Self {
        let ask_replies = items
            .iter()
            .filter_map(|item| match item {
                Item::AskReply(reply) => {
                    super::reply_target::reply_target(reply, has_alfonso, calls)
                        .map(|_| reply.id.clone())
                }
                _ => None,
            })
            .collect();
        Self {
            whose: if has_alfonso {
                Whose::Alfonso
            } else {
                Whose::Reader
            },
            ask_replies,
            pruned: None,
        }
    }

    /// The controls of a chat that is one list.
    pub(crate) fn of_list(has_alfonso: bool, calls: &AskCalls) -> Self {
        Self {
            whose: match has_alfonso {
                true => Whose::Alfonso,
                false => Whose::Reader,
            },
            ask_replies: HashSet::new(),
            pruned: Some(calls.pruned().map(str::to_owned).collect()),
        }
    }

    fn opens(&self, reply: &super::items::AskReplyCard) -> bool {
        match &self.pruned {
            Some(pruned) => reply.ask.as_ref().is_some_and(|ask| !pruned.contains(ask)),
            None => self.ask_replies.contains(&reply.id),
        }
    }

    /// The controls of a quick session's chat.
    pub fn quick() -> Self {
        Self {
            whose: Whose::Quick,
            ..Self::default()
        }
    }
}

/// What the call of this row is opened with: the row is named after its entry in
/// the chat's list.
pub(super) fn call_ref(call: &super::items::Call) -> CallRef {
    CallRef::Entry(entry_of(&call.id).to_owned())
}

pub(super) fn file_id(message: &str, at: usize) -> String {
    format!("user-{message}/message-files/message-file-{at}")
}

pub(super) fn media_id(row: &str, index: usize) -> String {
    format!("say-media-{row}-{index}")
}

pub(super) fn status_id(row: &str, does: Does) -> String {
    format!("sent-{}-{}", does.key(), entry_of(row))
}

impl Offers<'_> {
    /// The stop `id` as `row` offers it, if it does.
    pub fn stop(&self, row: &Row, id: &str) -> Option<Picked> {
        let mut found = None;
        self.stops_of(row, &mut |stop, kind, _| {
            if stop == id {
                found = Some(Picked {
                    id: stop,
                    row: row.key.clone(),
                    kind,
                });
            }
        });
        found
    }

    fn stops_of(&self, row: &Row, add: &mut dyn FnMut(String, Kind<String>, Press)) {
        if self.controls.whose == Whose::Reader {
            return;
        }
        let (view, unfolded) = (self.view, self.unfolded);
        match &row.what {
            What::Line { open, .. } => add(
                row.key.to_string(),
                Kind::Stretch { open: *open },
                Press::Stretch,
            ),
            What::Entry(entry) => {
                let parent = || row.stretch.as_deref().map(str::to_owned);
                let (id, kind) = match &**entry {
                    Entry::Call(call) => {
                        (format!("row-{}", call.id), Kind::Call { parent: parent() })
                    }
                    Entry::Reasoning(piece) if view.kind(WorkKind::Thinking).collapse => (
                        format!("reasoning-{}", piece.id),
                        Kind::Thinking {
                            parent: parent(),
                            whole: unfolded.contains(&piece.id),
                        },
                    ),
                    Entry::Notice(notice) if !view.kind(WorkKind::Rides).collapse => (
                        format!("notice-{}", notice.id),
                        Kind::Arrival(Arrival::Notice),
                    ),
                    _ => return,
                };
                add(id, kind, Press::Entry);
            }
            What::Item(item) => self.stops_of_item(row, item, add),
            What::Now(_) => add("now".into(), Kind::Working, Press::None),
            What::End => {}
        }
    }

    fn stops_of_item(
        &self,
        row: &Row,
        item: &Item,
        add: &mut dyn FnMut(String, Kind<String>, Press),
    ) {
        let controls = self.controls;
        let alfonso = controls.whose == Whose::Alfonso;
        match item {
            Item::User(user) => {
                for (index, file) in user.files.iter().enumerate() {
                    if super::files::message_document(file).is_some() {
                        add(
                            file_id(&user.id, index),
                            if file
                                .mime
                                .as_deref()
                                .is_some_and(|mime| mime.starts_with("image/"))
                            {
                                Kind::Picture
                            } else {
                                Kind::File
                            },
                            Press::File(index),
                        );
                    }
                }
                add(format!("user-{}", user.id), Kind::Message, Press::None);
                if alfonso
                    && row.show_standing
                    && let Some(sending) = &user.sending
                {
                    for does in sending.actions.iter().filter_map(|action| action.does) {
                        let status = match does {
                            Does::TryAgain => Status::TryAgain,
                            Does::SendNow => Status::SendNow,
                            Does::CallDoctor => Status::CallDoctor,
                            Does::InstallProgram => Status::InstallProgram,
                            Does::ProgramSettings => Status::ProgramSettings,
                            Does::ChooseModel => Status::ChooseModel,
                            Does::Edit | Does::EditWaiting => Status::Edit,
                            Does::Delete | Does::DeleteWaiting => Status::Delete,
                            Does::Discard => Status::Discard,
                        };
                        add(
                            status_id(&user.id, does),
                            Kind::Status(status),
                            Press::Status(does),
                        );
                    }
                }
            }
            Item::Said(said) | Item::Reply(said) => {
                add(format!("said-{}", said.id), Kind::Message, Press::None);
            }
            Item::Media { id, items } => {
                use alfonso_core::panes::say_media::{self as rules, Kind as Media};
                for (index, item) in items.iter().enumerate() {
                    if rules::opens(&item.media).is_some() {
                        let kind = match Media::of(&item.media) {
                            Media::Picture => Kind::Picture,
                            Media::Video | Media::File => Kind::File,
                            Media::Link => Kind::Link,
                        };
                        add(media_id(id, index), kind, Press::Media(index));
                    }
                }
            }
            Item::Arrivals(arrivals) => {
                for (index, arrival) in arrivals.rows.iter().enumerate() {
                    add(
                        format!("message-{}", arrival.id),
                        Kind::Arrival(Arrival::from(&arrival.reading.opens)),
                        Press::Arrival(index),
                    );
                }
            }
            Item::Message(arrival) => {
                add(
                    format!("message-{}", arrival.id),
                    Kind::Arrival(Arrival::from(&arrival.reading.opens)),
                    Press::Arrival(0),
                );
            }
            Item::Ask(ask) if alfonso && !ask.stub && ask.opens.is_some() => {
                add(format!("ask-{}", ask.id), Kind::Ask, Press::Ask);
            }
            Item::AskReply(reply) if controls.opens(reply) => {
                add(
                    format!("ask-reply-{}", reply.id),
                    Kind::AskReply,
                    Press::AskReply,
                );
            }
            Item::CallCard(call) if call.opens() => {
                add(draw::call_card::key(call), Kind::VoiceCall, Press::CallCard);
            }
            Item::Changes(changes) => {
                use alfonso_core::changes as rules;
                if let Some(media) = &changes.media {
                    add(
                        format!("changes-{}", changes.id),
                        Kind::Changes,
                        Press::Changes,
                    );
                    if rules::repo_label(media).is_some() && rules::repo_url(media).is_some() {
                        add(
                            format!("changes-repo-{}", changes.id),
                            Kind::Link,
                            Press::ChangesLink(false),
                        );
                    }
                    if rules::change_label(media).is_some() && rules::change_url(media).is_some() {
                        add(
                            format!("changes-revision-{}", changes.id),
                            Kind::Link,
                            Press::ChangesLink(true),
                        );
                    }
                }
            }
            Item::Line(line) if let Some(said) = &line.said => {
                add(
                    format!("what-said-{}", line.id),
                    Kind::Report {
                        whole: said.open ^ self.reports.contains(&line.id),
                    },
                    Press::Report,
                );
            }
            _ => {}
        }
    }
}

impl Stops {
    /// Every stop of a chat's rows, top to bottom.
    pub fn list(rows: &[Held], of: Offers) -> Self {
        let mut stops = Self::default();
        for (row, held) in rows.iter().enumerate() {
            of.stops_of(&held.row, &mut |id, kind, press| {
                stops.by_id.insert(id.clone(), stops.rules.len());
                stops.rules.push(Stop { id, kind });
                stops.targets.push(Target { row, press });
            });
        }
        stops
    }

    /// The stop that takes the ring from `id`, which stood among `before`.
    pub fn replacement(&self, before: &Stops, id: &str) -> Option<&str> {
        let id = id.to_owned();
        chat_ring::replacement(&before.rules, &self.rules, &id).map(String::as_str)
    }

    /// The stop `id` as the ring keeps it. `rows` are the ones these stops
    /// were made from.
    pub fn picked(&self, rows: &List, id: &str) -> Option<Picked> {
        Some(Picked {
            id: id.to_owned(),
            row: rows.get(self.target(id)?.row)?.row.key.clone(),
            kind: self.kind(id)?.clone(),
        })
    }

    pub fn target(&self, id: &str) -> Option<&Target> {
        self.by_id.get(id).map(|&at| &self.targets[at])
    }

    pub fn kind(&self, id: &str) -> Option<&Kind<String>> {
        self.by_id.get(id).map(|&at| &self.rules[at].kind)
    }
}

type Rect = [f32; 4];

#[derive(Default)]
pub(super) struct Ring {
    picked: Shown<Option<Picked>>,
    rows: ShownBy<String, ()>,
    /// Every stop of the chat, once somebody asked for them. Making them
    /// goes over all rows, so a chat the keyboard isn't in never does.
    stops: OnceCell<Stops>,
    #[cfg(test)]
    made: std::cell::Cell<usize>,
    geometry: RefCell<HashMap<String, Rc<RefCell<Geometry>>>>,
}

#[derive(Default)]
pub(crate) struct Positions(RefCell<HashMap<String, Rc<RefCell<Geometry>>>>);

impl Positions {
    /// Rune reports a crossing of the bottom edge, not a change of reader.
    /// Keep the last report with the window's viewport even when a new chat
    /// or the first keyboard selection replaces the reader inside it.
    pub(crate) fn at_end(&self, key: &str) -> crate::panes::newest::AtEnd {
        self.viewport(key).borrow().at_end.clone()
    }

    fn viewport(&self, key: &str) -> Rc<RefCell<Geometry>> {
        self.0
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone()
    }
}

#[derive(Default)]
struct Geometry {
    at_end: crate::panes::newest::AtEnd,
    viewport: Option<Rect>,
    stops: HashMap<String, Rect>,
    reveal: Option<String>,
}

impl Ring {
    fn geometry(&self, viewport: &str) -> Rc<RefCell<Geometry>> {
        let mut all = self.geometry.borrow_mut();
        all.entry(viewport.to_owned()).or_default().clone()
    }

    pub fn remember_viewport(&self, positions: &Positions, viewport: &str) {
        self.geometry
            .borrow_mut()
            .entry(viewport.to_owned())
            .or_insert_with(|| positions.viewport(viewport));
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked_stop().map(|picked| picked.id.as_str())
    }

    /// The stop with the ring, for whoever draws it or acts on it.
    pub fn picked_stop(&self) -> Option<&Picked> {
        self.picked.as_ref()
    }

    /// Every stop, made by `make` unless they are at hand.
    pub fn stops(&self, make: impl FnOnce() -> Stops) -> &Stops {
        self.stops.get_or_init(|| {
            #[cfg(test)]
            self.made.set(self.made.get() + 1);
            make()
        })
    }

    /// Lets go of the stops, which something changed.
    pub fn take_stops(&mut self) -> Option<Stops> {
        self.stops.take()
    }

    /// Keeps stops that were made of the rows as they are now.
    pub fn keep_stops(&mut self, stops: Stops) {
        self.stops = OnceCell::from(stops);
    }

    /// How often the stops were made.
    #[cfg(test)]
    pub fn made(&self) -> usize {
        self.made.get()
    }

    pub fn reveal_when_laid_out(&self, positions: &Positions, viewport: &str) {
        self.remember_viewport(positions, viewport);
        for geometry in self.geometry.borrow().values() {
            geometry.borrow_mut().reveal = self.picked().map(str::to_owned);
        }
    }

    /// Puts the ring on a stop, or takes it away, for the person.
    pub fn pick(&mut self, stop: Option<Picked>) -> bool {
        if self.picked() == stop.as_ref().map(|stop| stop.id.as_str()) {
            return false;
        }
        self.set(stop);
        for geometry in self.geometry.get_mut().values() {
            geometry.borrow_mut().reveal = None;
        }
        true
    }

    /// Takes what the ring's stop is now, where it stays on it.
    pub fn stays(&mut self, stop: Picked) {
        // Whoever draws the kind reads the chat, which changed for it to.
        *Shown::quiet(&mut self.picked) = Some(stop);
    }

    /// Puts the ring on the stop that takes it from one that is gone.
    pub fn goes_to(&mut self, stop: Option<Picked>) {
        let id = stop.as_ref().map(|stop| stop.id.clone());
        self.set(stop);
        for geometry in self.geometry.get_mut().values() {
            geometry.borrow_mut().reveal.clone_from(&id);
        }
    }

    fn set(&mut self, stop: Option<Picked>) {
        let rows = Shown::peek(&self.picked).iter().chain(&stop);
        let changed = rows.map(|picked| picked.row.to_string()).collect();
        *self.picked = stop;
        ShownBy::apply(&mut self.rows, |_| Change::Keys(changed));
    }

    pub fn row<'a>(&'a self, row: &Row, viewport: String) -> RingRow<'a> {
        ShownBy::of(&self.rows, &*row.key);
        let picked = Shown::peek(&self.picked).as_ref();
        let picked = picked
            .filter(|picked| picked.row == row.key)
            .map(|picked| picked.id.as_str());
        RingRow {
            picked,
            ringed: picked,
            geometry: self.geometry(&viewport),
            viewport,
        }
    }

    pub fn watch(&self, element: El, viewport: &str) -> El {
        let geometry = self.geometry(viewport);
        element.on_layout_any(move |rect, tx| {
            let mut geometry = geometry.borrow_mut();
            if geometry.viewport != Some(rect) {
                geometry.viewport = Some(rect);
            }
            tx.live_only();
        })
    }

    /// Whether the stop `id`, in the row `row`, is in sight.
    pub fn in_sight(
        &self,
        (id, row): (&str, usize),
        rows: &std::ops::Range<usize>,
        viewport: &str,
    ) -> bool {
        let geometry = self.geometry(viewport);
        let g = geometry.borrow();
        rows.contains(&row)
            && g.stops
                .get(id)
                .zip(g.viewport)
                .is_some_and(|(stop, viewport)| {
                    stop[1] < viewport[1] + viewport[3]
                        && stop[1] + stop[3] > viewport[1]
                        && stop[0] < viewport[0] + viewport[2]
                        && stop[0] + stop[2] > viewport[0]
                })
    }

    /// Brings the stop `id`, in the row `row`, into sight.
    pub fn reveal(
        &self,
        id: &str,
        (row, held): (usize, &Held),
        mounted: &std::ops::Range<usize>,
        viewport: String,
        tx: &mut Tx,
    ) {
        let geometry = self.geometry(&viewport);
        let mut g = geometry.borrow_mut();
        if mounted.contains(&row)
            && let Some((stop, view)) = g.stops.get(id).copied().zip(g.viewport)
        {
            scroll(stop, view, &viewport, tx);
        } else {
            g.reveal = Some(id.to_owned());
            tx.scroll_into_view_in(viewport, held.name.to_string());
        }
    }
}

pub(super) struct RingRow<'a> {
    /// The row's picked stop, reported selected to accessibility.
    picked: Option<&'a str>,
    /// The stop drawn with the ring: the picked one, unless the ring hides.
    ringed: Option<&'a str>,
    geometry: Rc<RefCell<Geometry>>,
    viewport: String,
}

impl RingRow<'_> {
    /// Keeps this row's picked stop reported selected only while pane
    /// `pane`, the chat's, holds the keyboard, and draws the ring on it only
    /// while keys led there too (see `panes::selected` and `panes::ringed`).
    /// The stop stays picked, so both come back on it with the keyboard.
    pub fn in_pane(mut self, s: &crate::state::InWindow, pane: u64) -> Self {
        self.ringed = crate::panes::ringed(s, pane, self.picked);
        self.picked = crate::panes::selected(s, pane, self.picked);
        self
    }

    pub fn shows(&self, id: &str) -> bool {
        self.ringed == Some(id)
    }

    pub fn mark(&self, el: El, id: String, ink: Color) -> El {
        let el = if self.shows(&id) {
            el.outline(2., 2., ink)
        } else {
            el
        };
        let el = if self.picked == Some(id.as_str()) {
            el.focus_selected(true)
        } else {
            el
        };
        let geometry = self.geometry.clone();
        let viewport = self.viewport.clone();
        el.on_layout_any(move |rect, tx| {
            let mut g = geometry.borrow_mut();
            if g.stops.get(&id) != Some(&rect) {
                g.stops.insert(id.clone(), rect);
            }
            if g.reveal.as_deref() == Some(&id)
                && let Some(view) = g.viewport
            {
                g.reveal = None;
                scroll(rect, view, &viewport, tx);
            }
            tx.live_only();
        })
    }
}

fn scroll(rect: Rect, viewport: Rect, key: &str, tx: &mut Tx) {
    let top = rect[1] - viewport[1];
    let bottom = top + rect[3] - viewport[3];
    let dy = if rect[3] > viewport[3] || top < 0. {
        top
    } else {
        bottom.max(0.)
    };
    if dy.abs() > 0.01 {
        tx.scroll_by(key, 0., dy);
    }
}

pub(super) type Activate = Box<dyn FnOnce(&mut App, &mut Tx)>;

/// What Return on the stop `id` does in the chat `key` names, an Alfonso's
/// by the Alfonso's id or a quick session's by its subject's key.
pub(super) fn activation(
    s: &App,
    which: impl Which,
    pane: u64,
    key: &str,
    row: &Row,
    id: &str,
    target: &Target,
) -> Option<Activate> {
    // Closures keep the window's id, which outlives the key it came from.
    let which = s.windows.id_of(which);
    let subject = key.to_owned();
    let agent = s.agent(key).map(|agent| agent.id.as_str());
    let item = match &row.what {
        What::Item(item) => &**item,
        What::Line { .. } => {
            let id = id.to_owned();
            return Some(Box::new(move |s, tx| {
                s.chat_toggle_stretch(tx.window_key(), pane, &subject, &id)
            }));
        }
        What::Entry(entry) => {
            return Some(match &**entry {
                Entry::Call(call) => {
                    let author = agent
                        .and_then(|agent| s.agent(agent))
                        .map_or(super::subject::QUICK_SPEAKER, |agent| agent.name.as_str())
                        .to_owned();
                    let call = call.clone();
                    Box::new(move |s, tx| {
                        let entry = call_ref(&call);
                        crate::dialog::call::open_row(s, &subject, &author, entry, &call, tx);
                    })
                }
                Entry::Reasoning(piece) => {
                    let id = piece.id.clone();
                    Box::new(move |s, _| s.chat_toggle_thinking(which, pane, &subject, &id))
                }
                Entry::Notice(notice) => Box::new(draw::notice_press(notice, key)),
            });
        }
        What::Now(_) | What::End => return None,
    };
    let action: Activate = match (item, target.press) {
        (Item::Arrivals(arrivals), Press::Arrival(at)) => Box::new(super::arrival::press(
            arrivals.rows.get(at)?,
            (key, agent),
            s,
        )),
        (Item::Message(arrival), Press::Arrival(_)) => {
            Box::new(super::arrival::press(arrival, (key, agent), s))
        }
        (Item::Ask(ask), Press::Ask) => Box::new(draw::ask_press(ask, agent?)?),
        (Item::AskReply(reply), Press::AskReply) => Box::new(draw::reply_press(s, reply, agent?)?),
        (Item::CallCard(call), Press::CallCard) => {
            Box::new(draw::call_card::press(call, pane, agent))
        }
        (Item::Changes(changes), Press::Changes) => {
            let media = changes.media.clone()?;
            Box::new(move |s, tx| crate::panes::document::open_changes(s, &media, Some(pane), tx))
        }
        (Item::Changes(changes), Press::ChangesLink(revision)) => {
            let media = changes.media.as_ref()?;
            let url = if revision {
                alfonso_core::changes::change_url(media)
            } else {
                alfonso_core::changes::repo_url(media)
            }?;
            Box::new(move |s, tx| crate::panes::document::web(s, url, tx))
        }
        (Item::User(user), Press::File(at)) => {
            let doc = super::files::message_document(user.files.get(at)?)?;
            Box::new(move |s, tx| crate::panes::document::open(s, doc, Some(tx)))
        }
        (Item::Media { items, .. }, Press::Media(at)) => {
            let media = items.get(at)?.media.clone();
            Box::new(move |s, tx| super::say_media::open(s, &media, tx))
        }
        (Item::User(user), Press::Status(does)) => {
            let message = user.id.clone();
            let control = id.to_owned();
            let wake_shown = s.person_sleeping(&subject);
            let shown = s.data.chat_at(&subject);
            Box::new(move |s, tx| {
                s.sent_act(
                    pane,
                    &subject,
                    &message,
                    (does, wake_shown, &shown),
                    &control,
                    tx,
                )
            })
        }
        (Item::Line(line), Press::Report) => {
            let id = line.id.clone();
            Box::new(move |s, _| {
                s.edit_chat_reader(which, pane, &subject, |chat, parts| {
                    chat.toggle_said(&id, parts)
                })
            })
        }
        _ => return None,
    };
    Some(action)
}
