//! What the person writes in the room and sends from it: posts, agreements,
//! Try again on a post that may not have arrived, Join, and the read
//! position. Each send is one press that passes the input gate with the
//! operation core names for it ([`posting`]); nothing here sends again by
//! itself. The connection's calls run in `crate::source`.

use alfonso_core::drafts::Shared;
use alfonso_core::gate::Press;
use alfonso_core::panes::chat_files::removals::Item;
use alfonso_core::panes::room::posting;
use alfonso_core::panes::room::quote_box::{self as quotes, Remove};
use alfonso_core::wire::Op;
use alfonso_core::wire::rooms::{Room, post_params};
use rune::{KeyEvent, TextEdit, Tx};

pub(super) use crate::quote_box::Draft;
use crate::quote_box::{KeyUse, Keys};

mod checked;

use checked::agree_pressed;
pub(super) use checked::{Again, Agreement, Retry, agree, retry};

use super::{View, host_room, viewport};
mod post_check;
use crate::shown::{Shown, ShownBy};
use crate::state::{App, Which, WindowId};

pub(super) mod screenshot;

/// The key of a Room pane's message box, including its quote fields and controls.
pub(crate) fn box_key(pane: u64) -> String {
    format!("room-box-{pane}")
}

/// The text field after the last quote, or the entire box with no quotes.
pub(crate) fn words_key(pane: u64, room: &str) -> String {
    format!("room-words-{pane}-{room}")
}

pub(super) fn quote_keys(pane: u64, room: &str) -> Keys {
    Keys::new("room", pane, words_key(pane, room))
}

/// Records whether the person types in the message box of `room` in pane
/// `pane`, as one of its fields gains or loses the keyboard: its last field,
/// or one above a quote.
pub(super) fn box_focus(s: &mut App, pane: u64, room: &str, focused: bool, tx: &Tx) {
    let quotes = s
        .panes
        .room_posts
        .drafts
        .draft(room)
        .map_or(0, |draft| draft.quotes.len());
    let keys = quote_keys(pane, room);
    let typing = focused
        || tx.focus_within(&keys.after)
        || (0..quotes).any(|at| tx.focus_within(&keys.before(at)));
    crate::chat::shortcuts::record_typing(s, pane, typing, tx);
}

#[cfg(test)]
pub(super) fn before_key(pane: u64, at: usize) -> String {
    quote_keys(pane, "").before(at)
}

/// What the person has written and not posted, for each room by its id,
/// which every window shows. Each window edits a room's draft through its
/// own editors (`state::window::boxes`).
#[derive(Default)]
pub(super) struct Drafts {
    by_room: std::collections::HashMap<String, Shared>,
}

/// Makes a room's shared draft from the drafts file once, when the room
/// has none. Returns whether it made one.
pub(super) fn restore_draft(s: &mut App, room: &str) -> bool {
    // Looked at through a shared borrow first: a mutable borrow of the
    // room's state is a write, and builds every room pane again.
    if s.panes.room_posts.drafts.by_room.contains_key(room) {
        return false;
    }
    let Some(held) = s.drafts.get(room) else {
        return false;
    };
    let draft = Shared::new(held.clone());
    s.panes
        .room_posts
        .drafts
        .by_room
        .insert(room.to_string(), draft);
    true
}

/// Passes the window `which`'s edit of a room's draft on to the shared
/// draft and every other window, and keeps it for the drafts file.
pub(crate) fn keep_draft(s: &mut App, which: impl Which, room: &str) {
    publish(s, which, room);
    save_draft(s, room);
}

/// Puts a voice message's words into a room's draft with `put`, through
/// the window `which`'s editor, and keeps the draft as typing does.
pub(crate) fn voice_words(
    s: &mut App,
    which: impl Which,
    room: &str,
    put: impl FnOnce(&mut TextEdit),
) {
    put(&mut editor(s, which, room).after);
    keep_draft(s, which, room);
}

/// Keeps a room's shared draft for the drafts file.
fn save_draft(s: &mut App, room: &str) {
    if let Some(draft) = s.panes.room_posts.drafts.draft(room) {
        s.drafts.set(room, draft.clone());
    }
}

/// The window `which`'s editors over a room's draft, made from the shared
/// draft, or caught up with it, first. A room never written in gets an
/// empty shared draft here.
pub(super) fn editor<'a>(s: &'a mut App, which: impl Which, room: &str) -> &'a mut Draft {
    if !Shown::peek(&s.panes.room_posts)
        .drafts
        .by_room
        .contains_key(room)
    {
        s.panes
            .room_posts
            .drafts
            .by_room
            .insert(room.to_owned(), Shared::default());
    }
    let shared = &Shown::peek(&s.panes.room_posts).drafts.by_room[room];
    let model = ShownBy::peek(&s.model);
    &mut s
        .windows
        .get_mut(which)
        .boxes
        .room_mut(room, shared, model)
        .draft
}

/// Sets a room's shared draft to what the window `which`'s editors hold,
/// and brings every other window's editors along. Returns whether the
/// words changed.
pub(crate) fn publish(s: &mut App, which: impl Which, room: &str) -> bool {
    let Some(shared) = Shown::quiet(&mut s.panes.room_posts)
        .drafts
        .by_room
        .get_mut(room)
    else {
        return false;
    };
    let Some(window) = s.windows.live_mut(which) else {
        return false;
    };
    let Some(editor) = Shown::quiet(&mut window.boxes.rooms).get_mut(room) else {
        return false;
    };
    if !editor.publish(shared) {
        return false;
    }
    Shown::apply(&mut s.panes.room_posts, |_| true);
    follow(s, room);
    true
}

/// Catches every window's editors over a room's draft up with it.
fn follow(s: &mut App, room: &str) {
    let Some(shared) = Shown::peek(&s.panes.room_posts).drafts.by_room.get(room) else {
        return;
    };
    let model = ShownBy::peek(&s.model);
    for window in s.windows.iter_mut() {
        window.boxes.follow_room(room, shared, model);
    }
}

/// Whether the window `which` last showed its person the room's draft as
/// it stands now, so a post from there posts what they saw. When another
/// window changed it since, this window catches up and draws the new words.
fn showed_draft(s: &mut App, which: impl Which, room: &str) -> bool {
    let Some(shared) = Shown::peek(&s.panes.room_posts).drafts.by_room.get(room) else {
        return false;
    };
    let showed = s
        .windows
        .find(which)
        .and_then(|window| window.boxes.room(room))
        .is_some_and(|own| own.showed(shared));
    if !showed && s.windows.has(which) {
        sync_boxes(s, which);
        s.windows.get_mut(which).boxes.redraw_rooms();
    }
    showed
}

/// Empties a room's draft after a post took it at revision `sent`, unless
/// it changed since, and brings every window's editors along.
fn consume_draft(s: &mut App, room: &str, sent: u64) -> bool {
    let Some(shared) = Shown::quiet(&mut s.panes.room_posts)
        .drafts
        .by_room
        .get_mut(room)
    else {
        return false;
    };
    if !shared.consume(sent) {
        return false;
    }
    Shown::apply(&mut s.panes.room_posts, |_| true);
    follow(s, room);
    true
}

/// The window's own editors over the rooms' shared drafts, made for those
/// it has none for and caught up with the others, before it draws.
pub(crate) fn sync_boxes(s: &mut App, which: impl Which) -> bool {
    let shared = &Shown::peek(&s.panes.room_posts).drafts.by_room;
    let model = ShownBy::peek(&s.model);
    let window = s.windows.get_mut(which);
    let mut changed = false;
    Shown::apply(&mut window.boxes.rooms, |held| {
        changed = !crate::state::window::boxes::sync(held, shared, |draft| draft, model).is_empty();
        changed
    });
    changed
}

/// Stages a draft's words and passages for a screenshot scene, through the
/// scene's window, without posting.
pub(super) fn scene(s: &mut App, room: &str, parts: &[(&str, &str)], after: &str) {
    let which = s.windows.first_id();
    let draft = editor(s, which, room);
    for (before, passage) in parts {
        draft.after.insert(before);
        draft.add(passage);
    }
    draft.after.insert(after);
    publish(s, which, room);
}

impl Drafts {
    /// What is written for `room`, as every window shows it; nothing yet
    /// for a room never written in.
    pub(super) fn draft(&self, room: &str) -> Option<&alfonso_core::drafts::Draft> {
        self.by_room.get(room).map(Shared::draft)
    }

    pub(super) fn revision(&self, room: &str) -> Option<u64> {
        self.by_room.get(room).map(Shared::revision)
    }

    /// What is written for `room` after its last quote, as every window
    /// shows it.
    #[cfg(test)]
    pub(super) fn of(&self, room: &str) -> Option<&alfonso_core::drafts::Draft> {
        self.draft(room)
    }
}

/// The last field of a room's message box as the first window shows it.
#[cfg(test)]
pub(super) fn shown<'a>(s: &'a App, room: &str) -> Option<&'a TextEdit> {
    Some(&s.windows.first().boxes.room(room)?.draft.after)
}

/// Changes the last field of a room's message box in the first window, as
/// typing in it would, and passes the change on to the shared draft.
#[cfg(test)]
pub(super) fn edit(s: &mut App, room: &str, change: impl FnOnce(&mut TextEdit)) {
    change(&mut editor(s, crate::state::FIRST, room).after);
    publish(s, crate::state::FIRST, room);
}

/// The room picked, if the person may post in it now.
pub(super) fn writable(s: &App, which: impl Which, pane: u64) -> Option<Room> {
    host_room(s, which, pane)
        .filter(|room| room.can_post && !super::shared::blocked(s, room))
        .cloned()
}

/// A room post carries words, not attachments. When a file manager also
/// supplies a preview or a short name, keep the original image's path.
/// Rune runs the field's change and selection handlers after this edit.
pub(super) fn paste(
    s: &mut App,
    pane: u64,
    room: &str,
    before: Option<usize>,
    content: &rune::ClipboardContent,
    tx: &mut Tx,
) -> bool {
    let paths = content.files();
    if paths.is_empty() {
        // A rich text selection can also supply a bitmap preview.
        if content.text().is_empty()
            && let Some(image) = content.image()
        {
            screenshot::start(s, pane, room, before, image.clone(), tx);
            return true;
        }
        return false;
    }
    if !paths.iter().all(|path| {
        path.is_absolute()
            && path
                .to_str()
                .is_some_and(|name| alfonso_core::attachments::mime_of(name).starts_with("image/"))
    }) {
        return false;
    }
    if !writable(s, tx.window_key(), pane).is_some_and(|shown| shown.id == room) {
        return true;
    }
    if let Some(edit) = paste_field(editor(s, tx.window_key(), room), before) {
        insert_paths(edit, paths);
    }
    true
}

fn paste_field(draft: &mut Draft, before: Option<usize>) -> Option<&mut TextEdit> {
    match before {
        Some(index) => Some(&mut draft.quotes.get_mut(index)?.before),
        None => Some(&mut draft.after),
    }
}

fn insert_paths(edit: &mut TextEdit, paths: &[std::path::PathBuf]) {
    crate::chat::files::insert_paths(edit, true, |left, right| {
        alfonso_core::panes::chat_files::path_words(
            paths.iter().map(|path| path.display().to_string()),
            left,
            right,
        )
    });
}

/// Edits the words before quote `at` in the window `which`; if the room
/// changed, its last field still gives an arriving edit somewhere to land.
pub(super) fn before<'a>(
    s: &'a mut App,
    which: impl Which,
    room: &str,
    at: usize,
) -> &'a mut TextEdit {
    editor(s, which, room).field(at)
}

/// Remembers whether an otherwise hidden opening field has the keyboard.
pub(super) fn first_focus(s: &mut App, which: impl Which, room: &str, pane: u64, focused: bool) {
    if s.windows.has(which) {
        editor(s, which, room).first_focus(pane, focused);
    }
}

/// Puts a quote over the room's message box. A right-click menu passes
/// `clicked`: the room clicked in and the words to quote, which are taken
/// only if that room is the one shown. The `q` key passes none, and core's
/// rule picks the words from the selection and the room's posts.
pub(super) fn quote(s: &mut App, pane: u64, clicked: Option<(&str, &str)>, tx: &mut Tx) -> bool {
    let Some(room) = writable(s, tx.window_key(), pane) else {
        return false;
    };
    let state = &s.panes.room_posts;
    let text = match clicked {
        Some((id, text)) if id == room.id => text.to_owned(),
        Some(_) => return false,
        None => {
            let selected = s
                .windows
                .get(tx.window_key())
                .panes
                .room_posts
                .views
                .borrow()
                .get(&pane)
                .filter(|view| view.room == room.id)
                .map(|view| view.selected.clone())
                .unwrap_or_default();
            let history = state.history(s, &room.id, s.data.room_feed(&room.id));
            let rows = history.iter().flat_map(|history| history.rows.iter());
            quotes::room_source(&selected, rows).to_owned()
        }
    };
    if editor(s, tx.window_key(), &room.id).add(&text) {
        keep_draft(s, tx.window_key(), &room.id);
        crate::ui::focus(tx, words_key(pane, &room.id));
    }
    true
}

/// Removes one quote, joins the words it separated, and keeps the draft.
pub(super) fn unquote(s: &mut App, pane: u64, room: &str, at: usize, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let draft = editor(s, which, room);
    draft.break_typing();
    if let Some(removed) = draft.remove(at, &quote_keys(pane, room), tx) {
        let words = draft.saved();
        if let Some(shared) = Shown::quiet(&mut s.panes.room_posts)
            .drafts
            .by_room
            .get_mut(room)
        {
            shared.removals.record(words, Item::Quote(removed));
        }
        keep_draft(s, which, room);
    }
}

pub(super) fn quote_key(s: &mut App, pane: u64, room: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.panes.room_posts.drafts.draft(room).is_none() {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    let layout = s.windows.get(which).layout.on;
    let keys = quote_keys(pane, room);
    let draft = editor(s, which, room);
    if let Some((step, can_type)) = draft.history_key(&keys, event, tx) {
        if layout {
            return false;
        }
        let words = draft.saved();
        let next = s
            .panes
            .room_posts
            .drafts
            .by_room
            .get(room)
            .and_then(|shared| shared.removals.next(step, &words, can_type));
        let Some((id, Item::Quote(quote))) = next else {
            return false;
        };
        let quote = quote.clone();
        let draft = editor(s, which, room);
        if let Some(item) = draft.quote_history(step, quote, &keys, tx) {
            draft.break_typing();
            let words = draft.saved();
            if let Some(shared) = Shown::quiet(&mut s.panes.room_posts)
                .drafts
                .by_room
                .get_mut(room)
            {
                shared.removals.did(step, id, words, item);
            }
            keep_draft(s, which, room);
        }
        return true;
    }
    match draft.key(&keys, event, tx, 0) {
        KeyUse::Remove(Remove::Quote(index)) => {
            unquote(s, pane, room, index, tx);
            true
        }
        KeyUse::Moved => true,
        KeyUse::Pass | KeyUse::Remove(Remove::File(_)) => false,
    }
}

/// The names a draft in the room shown can address members by.
pub(super) fn handles(s: &App, room: &str) -> Vec<String> {
    let read = s
        .data
        .room_feed(room)
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok());
    read.map(|read| posting::handles(read, &|id| s.agent(id).map(|agent| agent.name.clone())))
        .unwrap_or_default()
}

/// Posts what pane `pane`'s message box holds, trimmed, on Return or the
/// send button (`control`), if the press passes the input gate: a post
/// speaks for the person to everyone in the room. Then the box is empty and
/// keeps the keyboard, and the room shows its newest posts, where the post
/// appears, and follows them.
pub(super) fn post_composed(s: &mut App, pane: u64, control: &str, tx: &mut Tx) {
    let Some(room) = writable(s, tx.window_key(), pane) else {
        return;
    };
    if screenshot::saving(s, &room.id) {
        crate::pages::notify(s, screenshot::SAVING.into(), tx);
        return;
    }
    let text = s
        .panes
        .room_posts
        .drafts
        .draft(&room.id)
        .map(alfonso_core::drafts::Draft::message)
        .unwrap_or_default();
    if text.is_empty() {
        return;
    }
    // Words go only as this window showed them: words another window wrote
    // since are drawn here first, and this press posts nothing.
    if !showed_draft(s, tx.window_key(), &room.id) {
        tx.instant();
        return;
    }
    let sent = s.panes.room_posts.drafts.by_room[&room.id].revision();
    let Some((switch, revision)) = s
        .windows
        .get(tx.window_key())
        .panes
        .room_posts
        .views
        .borrow()
        .get(&pane)
        .filter(|view| view.room == room.id)
        .map(|view| (view.urgent, view.urgency_revision))
    else {
        return;
    };
    let urgent = posting::goes_urgent(switch, &room, &text, &handles(s, &room.id));
    let post = post_check::Post {
        room: super::JoinOffer::of(&room),
        pane,
        text,
        sent,
        switch,
        revision,
        urgent,
    };
    #[cfg(test)]
    if let Some(calls) = &mut s.room_calls {
        calls
            .post_authorizations
            .push(posting::post(&room.id, &post.text));
    }
    post_check::submit(s, control, post, tx);
}

fn post(s: &mut App, post: &post_check::Post, tx: &mut Tx) {
    let room = &post.room;
    let (pane, sent, urgent) = (post.pane, post.sent, post.urgent);
    let (now, send_id) = alfonso_core::wire::attempt();
    s.room_send(
        Op::CoreRoomPost,
        post_params(&room.id, &post.text, &send_id, now, urgent),
    );
    // The words leave the box by the revision this press posted. The post
    // they made shows among the room's posts until the module takes it,
    // and the drafts file keeps it until then (`waiting::keep`).
    consume_draft(s, &room.id, sent);
    let own = &mut s.windows.get_mut(tx.window_key()).panes.room_posts;
    if let Some(view) = own.views.get_mut().get_mut(&pane) {
        view.urgent = false;
        view.scrolled_up = false;
    }
    save_draft(s, &room.id);
    crate::composer_mentions::blurred(
        s,
        tx.window_key(),
        &crate::composer_mentions::BoxAt::Room {
            pane,
            room: room.id.clone(),
        },
    );
    crate::ui::focus(tx, words_key(pane, &room.id));
    super::moved(s, tx.window_key(), pane);
    tx.scroll_to_bottom_instant(viewport(pane, &room.id));
}

/// The post the first press of the Agree key named, waiting for the second.
pub(super) struct Named {
    /// The post as the window showed it at that press.
    offer: Agreement,
    /// When it stops waiting, on the window's clock.
    until: f64,
}

impl Named {
    /// Post `seq` of the room pane `pane` shows, named for good, for a
    /// picture.
    pub(super) fn for_scene(s: &App, window: WindowId, pane: u64, seq: u64) -> Option<Self> {
        Some(Self {
            offer: Agreement::of(s, window, pane, seq)?,
            until: f64::INFINITY,
        })
    }

    /// The post's number.
    pub(super) fn seq(&self) -> u64 {
        self.offer.seq()
    }

    /// Whether it has waited its time at `clock`.
    pub(super) fn over(&self, clock: f64) -> bool {
        self.until <= clock
    }
}

/// `a` on the pane: the first press names the post core's rule picks, the
/// one under the pointer first ([`posting::agree_target`]), and the second
/// agrees with the post named, as Agree on that post does. Prefrontal has no
/// way to take an agreement back, so a post the person already agreed with
/// is not named, and one that is gone or changed since is let go.
pub(super) fn agree_key(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(room) = writable(s, tx.window_key(), pane) else {
        return;
    };
    let window = s.windows.id_of(tx.window_key());
    let (pointed, opened, reached, named) = {
        let views = s.windows.get(window).panes.room_posts.views.borrow();
        let Some(view) = views.get(&pane).filter(|view| view.room == room.id) else {
            return;
        };
        // The post a room dialog opened at, until the reader moved.
        let ring = (pane == crate::dialog::room::PANE)
            .then(|| crate::dialog::room::opened(s, window))
            .flatten()
            .and_then(|open| open.request.ring(view.moved.get()));
        let named = view
            .named
            .as_ref()
            .filter(|named| !named.over(tx.clock()))
            .map(|named| named.offer.clone());
        (
            view.pointed(),
            ring.or(view.mark.map(|(seq, _)| seq)),
            view.reached.as_ref().map(|(stop, _)| stop.post.clone()),
            named,
        )
    };
    if let Some(offer) = named
        .filter(|offer| posting::agrees_with_named(offer.seq(), pointed))
        .filter(|offer| offer.current(s, window).is_some())
    {
        let press = s.press_kind(AGREE_KEY, tx);
        if press != Press::Refused {
            name(s, window, pane, None);
            agree_pressed(s, tx, press, offer);
        }
        return;
    }
    let feed = s.data.room_feed(&room.id);
    let Some(history) = s.panes.room_posts.history(s, &room.id, feed) else {
        return;
    };
    let target = posting::agree_target(&history.rows, pointed, opened, reached.as_deref());
    let offer = target
        .and_then(|post| Agreement::of(s, window, pane, post.seq))
        .filter(|offer| offer.current(s, window).is_some());
    let Some(offer) = offer else {
        name(s, window, pane, None);
        return;
    };
    if s.press_kind(AGREE_KEY, tx) == Press::Refused {
        return;
    }
    tx.announce(posting::agree_again(offer.seq()), rune::LiveRegion::Polite);
    tx.wake_after(posting::AGREE_ARMED_FOR);
    let until = tx.clock() + posting::AGREE_ARMED_FOR.as_secs_f64();
    name(s, window, pane, Some(Named { offer, until }));
}

/// The name the Agree key's presses are counted and logged under.
const AGREE_KEY: &str = "agree key";

/// Keeps `named` as the post pane `pane` of the window `which` waits to agree
/// with. Written only where it changes something, as a write builds the pane.
pub(super) fn name(s: &mut App, which: WindowId, pane: u64, named: Option<Named>) {
    let held = {
        let views = s.windows.get(which).panes.room_posts.views.borrow();
        views.get(&pane).is_some_and(|view| view.named.is_some())
    };
    if (held || named.is_some())
        && let Some(view) = s
            .windows
            .get_mut(which)
            .panes
            .room_posts
            .views
            .get_mut()
            .get_mut(&pane)
    {
        view.named = named;
    }
}

/// Discard on kept post or agreement `id`: it stops showing, and nothing is
/// sent.
pub(super) fn discard(s: &mut App, room: &str, id: &str) {
    s.data.room_writes.discard(room, id);
    *s.data.room_rows_version += 1;
}

/// Join under the posts of pane `pane`, drawn for the room `offered`: it
/// joins that room as the person, while the pane still offers Join for it
/// ([`super::actions::command`]). `control` names the button whose run of
/// clicks the press counts in.
pub(super) fn join(s: &mut App, pane: u64, offered: &super::JoinOffer, control: &str, tx: &mut Tx) {
    let offer = super::actions::Offer {
        pane,
        place: super::actions::Place::Footer,
        op: Op::CoreRoomJoin,
        room: offered.clone(),
    };
    super::actions::command(s, tx, control, offer);
}

/// Flips pane `pane`'s Urgent switch, by a press on it or its key while the
/// draft offers it. It sends nothing.
pub(super) fn flip_urgent(s: &mut App, which: impl Which, pane: u64) {
    let offered = writable(s, which, pane).is_some_and(|room| {
        let draft = s.panes.room_posts.drafts.draft(&room.id);
        let text = draft
            .map(alfonso_core::drafts::Draft::message)
            .unwrap_or_default();
        posting::urgency(&room, &text, &handles(s, &room.id)).is_some()
    });
    if offered
        && let Some(view) = s
            .windows
            .get_mut(which)
            .panes
            .room_posts
            .views
            .get_mut()
            .get_mut(&pane)
    {
        view.urgent = !view.urgent;
        view.urgency_revision += 1;
    }
}

/// At each frame: moves the person's read position where core's rule says
/// the person can see the newest event.
pub(super) fn poll(s: &mut App, which: impl Which, shown: &[u64], room: &Room) {
    // A picture of a room is not the person reading it: while a script
    // drives the window, the rule never moves the read position.
    let scripted = s.windows.get(which).gate.looks_only();
    let active = *s.windows.get(which).window_active;
    let reads = {
        // A shared look: `get_mut` would borrow the room's state mutably.
        let views = s.windows.get(which).panes.room_posts.views.borrow();
        shown.iter().any(|pane| {
            views.get(pane).is_some_and(|view: &View| {
                view.room == room.id
                    && !view.opening
                    && (*pane != crate::dialog::room::PANE || !view.visible.is_empty())
                    && posting::reads_through(room, active, view.scrolled_up, scripted)
            })
        })
    };
    if reads {
        s.room_mark_read(&room.id, room.head_seq);
    }
}

/// What the room's tests put in place of the connection, so they see every
/// request that would go out and choose its answer: taken, refused, or
/// lost. A test never sends to a real module.
#[cfg(test)]
pub(crate) struct Calls {
    /// Each request, in order, as the bytes the connection would send.
    pub sent: Vec<(Op, Vec<u8>)>,
    /// What each press asked to post. Only the gate records whether the
    /// press was allowed to send it.
    pub post_authorizations: Vec<alfonso_core::gate::Operation>,
    /// The answer each request gets.
    pub reply: Box<dyn FnMut(Op) -> Result<Vec<u8>, subc_client_rs::CallError>>,
}

#[cfg(test)]
impl Calls {
    /// Records `op` with `params` and gives its answer.
    pub(crate) fn call(
        &mut self,
        op: Op,
        params: &serde_json::Value,
    ) -> Result<Vec<u8>, subc_client_rs::CallError> {
        self.sent
            .push((op, alfonso_core::wire::request(op, params).2));
        (self.reply)(op)
    }
}
