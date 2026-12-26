//! A window's quick-session area: what the window's main area shows in
//! place of its page while the person starts a quick session or reads one.
//!
//! The area belongs to one window and is never saved. It stands over the
//! page the window showed when it opened, and only while the window still
//! shows that page. The page itself, its history and every saved record
//! stay as they were, so leaving the area shows that page again exactly as
//! it was: Back past the area's first step, or a press that shows any page
//! or place ([`leave`]).
//!
//! Inside the area, Back steps through what it showed before: a first
//! message's form, known by its draft's id, or a visit to a session
//! ([`visit`]). A step keeps the visit itself, so Back finds the session's
//! panes as they were left. It never copies a draft, a chat's messages or
//! anything pressed for: those stay with the session ([`super::chats`]).
//! Every form with words that a window opened stays open for that window
//! until the window closes, whatever the area shows meanwhile, so an attempt
//! waiting for its answer keeps its identity ([`super::window_closed`]); only
//! one whose message made its session is done sooner ([`forget_form`]). Back
//! out of the area leaves a form with nothing that shows it. New opens the
//! last one that was never sent, and one whose Send was pressed is on that
//! form's Back steps ([`open_new`]), where the person finds its words again
//! and what became of them.
//!
//! A session's panes are taken from the page under it ([`select`]). When
//! that page changes, from this window or another, the panes follow it
//! ([`follow_pages`]).
//!
//! Nothing here is offered unless the window's New entry is ready
//! ([`super::readiness::entry_ready`]), which no real link ever is yet.

use alfonso_core::panes::quick_sessions::{OpenDraftId, OwnerKey, RowKey};
use alfonso_core::views::session::Availability;
use alfonso_core::views::{Component, PageInfo as _, focus as default_page};

use super::chats::ShownChat;
use super::readiness::{entry_ready, ready_for};
use super::{App, Shown, Which};
use crate::rail::sessions::{Shows, shows};
use crate::shown::ShownBy;

pub(crate) mod visit;

use visit::{At, CachePanes, KeptRow, Projection, Source, Visit};

/// The panes a quick session can have beside its chat: those that read one,
/// and Cache where the session `may_have_cache`.
fn available(may_have_cache: bool) -> Availability {
    Availability {
        context: true,
        breakdown: true,
        context_map: true,
        step_log: true,
        cache: may_have_cache,
    }
}

/// A window's quick-session area.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Area {
    /// The page or place the window showed when the area opened; the area
    /// stands over it only while the window still shows it.
    over: String,
    /// The first message's form the area shows, while it shows no chat.
    form: Option<OpenDraftId>,
    /// What Back returns to, the latest last. Back with nothing here
    /// leaves the area.
    back: Vec<Step>,
}

/// Something the area showed before, which Back returns to.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Form(OpenDraftId),
    Chat(Box<Visit>),
}

/// What a standing area shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Showing {
    /// The window's visit to a session (`WindowState::quick_visit`), whose
    /// panes `crate::holder` draws.
    Chat,
    /// The form of draft `OpenDraftId`.
    Form(OpenDraftId),
    /// Neither a form nor a chat.
    Nothing,
}

/// Whether window `which` shows its quick-session area in place of its
/// page. The reads are tracked, so whatever draws from this is built again
/// when the area opens or closes, or the window shows another page.
pub(crate) fn stands(s: &App, which: impl Which) -> bool {
    let window = s.windows.get(which);
    window
        .quick_sessions
        .area
        .as_ref()
        .is_some_and(|area| area.over == window.pages.shown)
}

/// What window `which`'s area shows, when it stands.
pub(crate) fn showing(s: &App, which: impl Which) -> Option<Showing> {
    if !stands(s, which) {
        return None;
    }
    let window = s.windows.get(which);
    Some(match (&*window.quick_visit, &window.quick_sessions.area) {
        (Some(_), _) => Showing::Chat,
        (None, Some(Area { form: Some(id), .. })) => Showing::Form(*id),
        _ => Showing::Nothing,
    })
}

/// The visit window `which`'s area shows, while it stands and shows a
/// session.
pub(crate) fn visit(s: &App, which: impl Which) -> Option<&Visit> {
    stands(s, which)
        .then(|| s.windows.get(which).quick_visit.as_ref())
        .flatten()
}

/// Whether window `which` shows the panel that says it has no quick
/// sessions: its area stands with neither a form nor a chat in it, the
/// window offers the Sessions list and shows it, a computer was ready for
/// new quick sessions when the pass last looked, and every computer the
/// list holds was read in full and has none. A list still loading, one
/// that failed or answered in part, or one missing a computer is not
/// empty. Every read here is tracked, so a status bar or panel kept from
/// an earlier frame is built again when the answer changes.
pub(crate) fn empty(s: &App, which: impl Which) -> bool {
    if showing(s, which) != Some(Showing::Nothing) {
        return false;
    }
    let choice = &*s.windows.get(which).quick_sessions;
    if !choice.offered || !choice.sessions {
        return false;
    }
    let number = s.windows.number(which);
    let rail = ShownBy::of(&s.data.quick_session_rails, &number).get(&number);
    rail.is_some_and(|rail| rail.ready) && shows(rail, &s.data.link) == Shows::Empty
}

/// The panes a quick session in window `which` is drawn in, of those
/// `available`. They come from the group of the window's page that counts
/// as focused, as this window shows it: with the tabs it picked, which
/// another window need not have picked. A place, a page with no group and a
/// group with no chat have none to give, so the app's default page does.
///
/// `now` is the visit the panes are worked out again for, none for a new
/// one. Its panes stay with the group they came from while that group has a
/// chat. A new visit puts its Chat in the pane the person was in, if that
/// pane has a chat; one already standing keeps it where it is.
pub(crate) fn select(
    s: &App,
    which: impl Which,
    now: Option<&Visit>,
    available: Availability,
) -> Projection {
    let window = s.windows.get(which);
    let page = Shown::peek(&window.view);
    let kept = now.and_then(|visit| match visit.source() {
        Source::Group(group) => Some(group),
        Source::Default => None,
    });
    let body = page
        .is_page()
        .then(|| {
            kept.filter(|group| page.root.find(*group).is_some())
                .or_else(|| s.focused_group_of(which))
        })
        .flatten()
        .and_then(|group| Some((group, page.root.find(group)?.group_root()?)))
        .filter(|(_, body)| visit::has_chat(body));
    let Some((group, body)) = body else {
        let page = default_page();
        let body = page.group_root().expect("the default page is one group");
        // The default page never changes, so its first Chat is always the
        // one a visit already has.
        return Projection::of(Source::Default, body, None, available);
    };
    let source = Source::Group(group);
    let entered_from = match now {
        Some(visit) => visit.entered_from(),
        None => *Shown::peek(&window.focused_pane),
    };
    let hint = match now {
        // The panes of another source have nothing to do with these.
        Some(visit) if visit.source() != source => None,
        Some(visit) if visit::holds_chat(body, visit.winner()) => Some(visit.winner()),
        _ => entered_from.filter(|pane| body.find(*pane).is_some()),
    };
    Projection::of(source, body, hint, available)
}

/// The computer a new form starts on: this computer, when it is ready for
/// quick sessions. None leaves the form with no computer until the person
/// chooses one; no other computer is ever put in its place.
fn default_owner(s: &App) -> Option<OwnerKey> {
    let here = OwnerKey::new(Shown::peek(&s.data.project_computers).this_computer()?);
    ready_for(s, &here).is_some().then_some(here)
}

/// Opens a form for a first message in window `which`'s area, opening the
/// area over the page the window shows if it isn't standing: the message
/// written last there and never sent ([`super::forms::unsent`]), as it was
/// left, or else a blank form with a draft id none had before. What the area
/// showed goes on its Back steps, and under those each form of the window
/// whose Send was pressed and led to no chat ([`super::forms::unsettled`]) and
/// that no step returns to yet: Back reaches the one opened last first.
/// Nothing happens unless the window's New entry is ready. Returns the form's
/// id.
pub(crate) fn open_new(s: &mut App, which: impl Which) -> Option<OpenDraftId> {
    if !entry_ready(s, which) {
        return None;
    }
    let shown = match showing(s, which) {
        Some(Showing::Form(id)) => Some(id),
        _ => None,
    };
    let id = super::forms::unsent(s, which, shown).unwrap_or_else(|| {
        let owner = default_owner(s);
        super::forms::create(s, which, owner)
    });

    let mut area = step_aside(s, which);
    area.back.retain(|step| !is_form(step, id));
    let mut unreached = super::forms::unsettled(s, which);
    unreached.retain(|form| !area.back.iter().any(|step| is_form(step, *form)));
    area.back
        .splice(0..0, unreached.into_iter().map(Step::Form));
    area.form = Some(id);
    s.windows.get_mut(which).quick_sessions.area = Some(area);
    // What the form chooses from is read once it is in sight.
    s.wake_for_poll();
    Some(id)
}

/// Shows the chat of `row`, the session the message of form `id` made, in
/// that form's place in window `which`: only while the window still shows
/// that form. The form is not a step Back returns to. Returns whether the
/// chat shows.
pub(super) fn open_made(s: &mut App, which: impl Which, id: OpenDraftId, row: &RowKey) -> bool {
    if showing(s, which) != Some(Showing::Form(id)) {
        return false;
    }
    let Some(shown) = super::chats::shown_from(s, row) else {
        return false;
    };
    if let Some(area) = &mut s.windows.get_mut(which).quick_sessions.area {
        area.form = None;
    }
    enter(s, which, shown);
    // Only the pass reads this, so nothing is drawn again for it.
    change(s, which, |visit| {
        visit.made_here = true;
        false
    });
    // The chat is read once it is in sight.
    s.wake_for_poll();
    true
}

fn is_form(step: &Step, id: OpenDraftId) -> bool {
    matches!(step, Step::Form(form) if *form == id)
}

/// Form `id` is done: no window's Back returns to it.
pub(super) fn forget_form(s: &mut App, id: OpenDraftId) {
    for (_, window) in s.windows.numbered_mut() {
        let holds = Shown::peek(&window.quick_sessions)
            .area
            .as_ref()
            .is_some_and(|area| {
                area.form == Some(id) || area.back.iter().any(|step| is_form(step, id))
            });
        if holds && let Some(area) = &mut window.quick_sessions.area {
            area.back.retain(|step| !is_form(step, id));
            area.form = area.form.filter(|form| *form != id);
        }
    }
}

/// Shows the chat of session row `row` in window `which`'s area, opening
/// the area over the page the window shows if it isn't standing. What the
/// area showed goes on its Back steps; the window's form, and the page
/// under the area, stay as they are. The session shown already keeps its
/// visit. Nothing happens unless the row's computer is ready for
/// quick-session interactions, or once the list no longer holds the row.
/// Returns whether the chat shows.
pub(crate) fn open_chat(s: &mut App, which: impl Which, row: &RowKey) -> bool {
    if ready_for(s, &row.owner).is_none() {
        return false;
    }
    let Some(shown) = super::chats::shown_from(s, row) else {
        return false;
    };
    enter(s, which, shown);
    true
}

/// Starts a visit to `shown` in window `which`, unless it is the session
/// the window shows already.
pub(crate) fn enter(s: &mut App, which: impl Which, shown: ShownChat) {
    if visit(s, which).is_some_and(|visit| visit.shown == shown) {
        return;
    }
    let mut area = step_aside(s, which);
    area.form = None;
    let may_have_cache = super::cache::stored_as(&shown.chat).is_some();
    let projection = select(s, which, None, available(may_have_cache));
    let window = s.windows.get(which);
    let entered_from = *Shown::peek(&window.focused_pane);
    let page = Shown::version(&window.view);
    let host = &mut s.data.quick_sessions;
    host.last_visit += 1;
    let entered = Visit::new(
        host.last_visit,
        shown,
        entered_from,
        page,
        projection,
        &mut host.pane_numbers,
    );
    let window = s.windows.get_mut(which);
    *window.quick_visit = Some(entered);
    window.quick_sessions.area = Some(area);
    shows_now(s, which);
}

/// Takes what window `which`'s area shows off it, onto its Back steps, and
/// gives the area to show something else in. An area that isn't standing is
/// a new one, over the page the window shows.
fn step_aside(s: &mut App, which: impl Which) -> Area {
    let standing = stands(s, which);
    let left = depart(s, which);
    let window = s.windows.get(which);
    let mut area = match &Shown::peek(&window.quick_sessions).area {
        Some(area) if standing => area.clone(),
        _ => {
            return Area {
                over: window.pages.shown.clone(),
                form: None,
                back: Vec::new(),
            };
        }
    };
    if let Some(left) = left {
        area.back.push(Step::Chat(Box::new(left)));
    } else if let Some(form) = area.form {
        area.back.push(Step::Form(form));
    }
    area
}

/// Ends window `which`'s showing of its visit, and gives the visit as Back
/// would show it again. Nothing pressed for in it and not yet handed off is
/// ever sent after this: a hold on Stop ends, and a message's next step
/// doesn't go, whether or not the window comes back to the session.
fn depart(s: &mut App, which: impl Which) -> Option<Visit> {
    let mut left = Shown::peek(&s.windows.get(which).quick_visit).clone()?;
    let pane = left.chat_pane();
    let in_box = *Shown::peek(&s.windows.get(which).chat_typing) == Some(pane);
    left.keep(pane, |kept| kept.in_box = in_box);
    left.blur();
    let number = s.windows.number(which);
    // A field of the box still marked as having the keyboard would take it
    // whenever the box is drawn again, in a fresh visit too.
    if s.data
        .quick_sessions
        .chats
        .draft(number, &left.shown.chat)
        .is_some()
    {
        let draft = s
            .data
            .quick_sessions
            .chats
            .draft_mut(number, &left.shown.chat);
        draft.words.after.focused = false;
        for part in &mut draft.words.quotes {
            part.before.focused = false;
        }
    }
    super::chats::stop::release(s, which, None);
    s.data.quick_sessions.chats.departed(number, left.serial());
    *s.windows.get_mut(which).quick_visit = None;
    close_left(s, which);
    Some(left)
}

/// Closes everything window `which` has open over panes its visit no longer
/// has: the dialogs a pane opened, the menus and the Chat's detail panel. A
/// divider's grip goes too, since the divider under the pointer may be
/// another one.
fn close_left(s: &mut App, which: impl Which) {
    s.close_visit_dialogs(which);
    let window = s.windows.get_mut(which);
    close_pane_things(window);
    if window.gap_hover.is_some() {
        *window.gap_hover = None;
    }
}

/// Lets go of what the windows keep for the panes of visits no window shows
/// or goes back to: their cursors, picks and where they were drawn. No pane
/// is drawn under those numbers again.
fn forget_panes(s: &mut App) {
    for window in s.windows.ids() {
        let mut here = std::collections::HashSet::new();
        for visit in visits(s, window) {
            here.extend(visit.panes());
        }
        let shown = Shown::peek(&s.windows.get(window).quick_visit)
            .as_ref()
            .map(Visit::space);
        let own = s.windows.get_mut(window);
        Shown::quiet(&mut own.split_rects)
            .retain(|(space, _), _| space.is_none() || *space == shown);
        let left = |pane: u64| visit::is_numbered(pane) && !here.contains(&pane);
        Shown::quiet(&mut own.panes.breakdown).forget(left);
        Shown::quiet(&mut own.panes.step_log).forget(left);
        Shown::quiet(&mut own.panes.cache).forget(left);
        Shown::quiet(&mut own.panes.context_map).forget(left);
    }
}

/// Closes what window `which` has open over its visit's chat, the session's
/// actions or the chat's detail panel, with nothing picked. Returns whether
/// it closed any.
pub(super) fn close_controls(s: &mut App, which: impl Which) -> bool {
    let Some(pane) = visit(s, which).map(Visit::chat_pane) else {
        return false;
    };
    let window = s.windows.get_mut(which);
    let actions = Shown::peek(&window.rail_panel).actions_at().is_some();
    let detail = Shown::peek(&window.chat_detail_open)
        .as_ref()
        .is_some_and(|open| open.pane == pane);
    if actions {
        window.rail_panel.close();
    }
    if detail {
        *window.chat_detail_open = None;
    }
    actions || detail
}

/// Closes what a window has open over the panes of a visit it no longer
/// shows, or that changed: their menus and the Chat's detail panel.
fn close_pane_things(window: &mut crate::state::window::WindowState) {
    let at = Shown::peek(&window.quick_visit).as_ref().map(Visit::at);
    let menu = Shown::peek(&window.menu)
        .as_ref()
        .and_then(|menu| menu.quick);
    if menu.is_some() && menu != at {
        *window.menu = None;
    }
    if Shown::peek(&window.rail_panel)
        .actions_at()
        .is_some_and(|opened| Some(opened) != at)
    {
        window.rail_panel.close();
    }
    let holds = |pane: u64| {
        Shown::peek(&window.quick_visit)
            .as_ref()
            .is_some_and(|visit| visit.holds(pane))
    };
    let gone = |pane: u64| visit::is_numbered(pane) && !holds(pane);
    let detail = Shown::peek(&window.chat_detail_open)
        .as_ref()
        .is_some_and(|open| gone(open.pane));
    let typing = Shown::peek(&window.chat_typing).is_some_and(gone);
    let selected = Shown::peek(&window.chat_selected).is_some_and(gone);
    let timed = Shown::peek(&window.chat_time_by_key).is_some_and(gone);
    if detail {
        *window.chat_detail_open = None;
    }
    if typing {
        *window.chat_typing = None;
    }
    if selected {
        *window.chat_selected = None;
    }
    if timed {
        *window.chat_time_by_key = None;
    }
}

/// Window `which` shows a visit now that it didn't before: works out what
/// it draws of the session, and has the poll read it.
fn shows_now(s: &mut App, which: impl Which) {
    super::proof::learn(s, which);
    // The rows it still holds are there from the first frame, so Back can
    // scroll to the one it left.
    s.sync_chat_panes(which);
    super::look::refresh_window(s, which);
    s.wake_for_poll();
}

/// Back in window `which`'s area: what it showed before, or, with nothing
/// before, the page under it. A session comes back as it was left, in the
/// panes the page under it gives now.
pub(crate) fn back(s: &mut App, which: impl Which) {
    if !stands(s, which) {
        return;
    }
    let Some(mut area) = Shown::peek(&s.windows.get(which).quick_sessions)
        .area
        .clone()
    else {
        return;
    };
    depart(s, which);
    let step = area.back.pop();
    match step {
        Some(Step::Form(form)) => {
            area.form = Some(form);
            s.windows.get_mut(which).quick_sessions.area = Some(area);
        }
        Some(Step::Chat(mut back)) => {
            back.show_again();
            area.form = None;
            let window = s.windows.get_mut(which);
            *window.quick_visit = Some(*back);
            window.quick_sessions.area = Some(area);
            follow_page(s, which);
            shows_now(s, which);
        }
        None => close(s, which),
    }
    // The visit it left is on no step now.
    forget_panes(s);
}

/// Session `row` is gone: no window's Back returns to its chat, except where
/// the window still keeps words it wrote there.
pub(super) fn forget(s: &mut App, row: &RowKey) {
    for (number, window) in s.windows.numbered_mut() {
        let chats = &s.data.quick_sessions.chats;
        let gone = |step: &Step| {
            matches!(step, Step::Chat(visit)
                if &visit.shown.row == row && !chats.holds_message(number, &visit.shown.chat))
        };
        let holds = Shown::peek(&window.quick_sessions)
            .area
            .as_ref()
            .is_some_and(|area| area.back.iter().any(gone));
        if holds && let Some(area) = &mut window.quick_sessions.area {
            area.back.retain(|step| !gone(step));
        }
    }
}

/// Closes window `which`'s area, and lets go of the window's forms that say
/// nothing: no Back step returns to one, and New opens only one with words.
fn close(s: &mut App, which: impl Which) {
    s.windows.get_mut(which).quick_sessions.area = None;
    super::forms::drop_blank(s, which);
}

/// Window `which` shows a page or place a press chose: its area closes,
/// taking the visit it shows and its Back steps with it. The forms it
/// opened that hold words stay the window's.
pub(crate) fn leave(s: &mut App, which: impl Which) {
    if Shown::peek(&s.windows.get(which).quick_sessions)
        .area
        .is_none()
    {
        return;
    }
    depart(s, which);
    close(s, which);
    forget_panes(s);
}

/// After the pages changed: each window that shows a session draws it in
/// the panes its page gives now, and one whose page went away from under
/// its area leaves the area.
pub(crate) fn follow_pages(s: &mut App) {
    for window in s.windows.ids() {
        if Shown::peek(&s.windows.get(window).quick_sessions)
            .area
            .is_none()
        {
            continue;
        }
        if stands(s, window) {
            follow_page(s, window);
        } else {
            leave(s, window);
        }
    }
}

/// Works window `which`'s panes out again from the page under them, if that
/// page changed since they were last worked out.
fn follow_page(s: &mut App, which: impl Which) {
    let window = s.windows.get_mut(which);
    let page = Shown::version(&window.view);
    let seen = |visit: &mut Visit| visit.saw_page(page);
    if Shown::quiet(&mut window.quick_visit)
        .as_mut()
        .is_none_or(seen)
    {
        return;
    }
    let Some(now) = Shown::peek(&s.windows.get(which).quick_visit).as_ref() else {
        return;
    };
    let has_cache = now.cache() != CachePanes::LeftOut;
    let projection = select(s, which, Some(now), available(has_cache));
    let window = s.windows.get_mut(which);
    let numbers = &mut s.data.quick_sessions.pane_numbers;
    let mut changed = false;
    Shown::apply(&mut window.quick_visit, |visit| {
        changed = visit
            .as_mut()
            .is_some_and(|visit| visit.follow(projection, numbers));
        changed
    });
    if changed {
        changed_panes(s, which);
    }
}

/// The panes of the visit window `which` shows are other ones now: closes
/// what stood open over those that went, and has the poll read for the rest.
fn changed_panes(s: &mut App, which: impl Which) {
    close_left(s, which);
    forget_panes(s);
    // The Chat may be in another pane now, or in sight again.
    s.sync_chat_panes(which);
    s.wake_for_poll();
}

/// Settles whether the visit numbered `serial`, which a window shows or goes
/// back to, keeps its Cache panes. One that doesn't closes up over them now,
/// also on a Back step, and never has one again. Returns whether a window may
/// draw something else.
pub(super) fn settle_cache(s: &mut App, serial: u64, keeps: bool) -> bool {
    let held = s.windows.ids().into_iter().find_map(|window| {
        let visit = visits(s, window).find(|visit| visit.serial() == serial)?;
        Some((window, visit))
    });
    let Some((window, visit)) = held else {
        return false;
    };
    let projection = (!keeps).then(|| select(s, window, Some(visit), available(false)));
    let numbers = &mut s.data.quick_sessions.pane_numbers;
    let own = s.windows.get_mut(window);
    let mut moved = false;
    let settle = |visit: &mut Visit| match projection {
        None => visit.keep_cache(),
        Some(projection) => moved = visit.drop_cache(projection, numbers),
    };
    let is_it = |visit: &Visit| visit.serial() == serial;
    let shown = Shown::peek(&own.quick_visit).as_ref().is_some_and(is_it);
    if shown {
        if let Some(visit) = &mut *own.quick_visit {
            settle(visit);
        }
    } else if let Some(area) = &mut Shown::quiet(&mut own.quick_sessions).area {
        // No draw reads a Back step.
        let step = area.back.iter_mut().find_map(|step| match step {
            Step::Chat(visit) if is_it(visit) => Some(visit),
            _ => None,
        });
        if let Some(visit) = step {
            settle(visit);
        }
    }
    if shown && moved {
        changed_panes(s, window);
    } else if moved {
        forget_panes(s);
    }
    shown
}

/// Gives the keyboard to the pane of the visit window `tx` shows that takes
/// it from one that went with the Cache ([`Visit::drop_cache`]). Each window
/// does this in its own frame, since a frame moves the keyboard of its own
/// window alone. Returns whether it did.
pub(super) fn refocus(s: &mut App, tx: &mut rune::Tx) -> bool {
    let window = tx.window_key();
    if !s.windows.has(window)
        || Shown::peek(&s.windows.get(window).quick_visit)
            .as_ref()
            .is_none_or(|visit| !visit.refocuses())
    {
        return false;
    }
    let mut pane = None;
    change(s, window, |visit| {
        pane = visit.take_refocus();
        false
    });
    if let Some(pane) = pane {
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
    pane.is_some()
}

/// Pane `pane` of window `which`'s visit took or lost the keyboard. The page
/// under it is told nothing: its own focused pane, group and Fonso stay.
pub(crate) fn pane_focus(s: &mut App, which: impl Which, pane: u64, on: bool) {
    let window = s.windows.get_mut(which);
    Shown::apply(&mut window.quick_visit, |visit| {
        let Some(visit) = visit else {
            return false;
        };
        let before = visit.focused();
        visit.focus(pane, on);
        visit.focused() != before
    });
}

/// Pane `pane` of window `which`'s visit, and no control inside it, took or
/// lost the keyboard.
pub(crate) fn root_focus(s: &mut App, which: impl Which, pane: u64, on: bool) {
    change(s, which, |visit| visit.root(pane, on));
}

/// Zooms window `which`'s visit to `pane`, or back out of it, for a menu or
/// key made at `at`. Returns whether anything changed.
pub(crate) fn toggle_zoom(s: &mut App, which: impl Which, at: At, pane: u64) -> bool {
    shows_others(s, which, |visit| visit.toggle_zoom(at, pane))
}

/// Shows `tab` in `pane` of window `which`'s visit, for a tab drawn at `at`.
/// Returns whether anything changed.
pub(crate) fn pick_tab(s: &mut App, which: impl Which, at: At, pane: u64, tab: Component) -> bool {
    shows_others(s, which, |visit| visit.pick(at, pane, tab))
}

/// Shows the next tab in the pane of window `which`'s visit that has the
/// keyboard itself, as the same key does on a page. Returns whether the pane
/// has one.
pub(crate) fn next_tab(s: &mut App, which: impl Which) -> bool {
    let next = visit(s, which).and_then(|visit| {
        let pane = visit.rooted()?;
        Some((visit.at(), pane, visit.next_tab(pane)?))
    });
    next.is_some_and(|(at, pane, tab)| pick_tab(s, which, at, pane, tab))
}

/// Brings the Chat of window `which`'s visit into sight, for a control made
/// at `at` in `pane`. Returns the pane it is in, or none where the control
/// was made for other panes than the ones shown now.
pub(crate) fn bring_chat(s: &mut App, which: impl Which, at: At, pane: u64) -> Option<u64> {
    let mut chat = None;
    shows_others(s, which, |visit| {
        chat = visit.bring_chat(at, pane);
        chat.is_some()
    });
    chat
}

/// [`change`] of which panes are in sight: the poll then reads what the ones
/// that came into it draw, and drops what only the ones that left it did.
fn shows_others(s: &mut App, which: impl Which, edit: impl FnOnce(&mut Visit) -> bool) -> bool {
    let changed = change(s, which, edit);
    if changed {
        s.wake_for_poll();
    }
    changed
}

/// Changes window `which`'s visit, marking it changed only if `edit` says
/// so.
pub(crate) fn change(
    s: &mut App,
    which: impl Which,
    edit: impl FnOnce(&mut Visit) -> bool,
) -> bool {
    let window = s.windows.get_mut(which);
    let mut changed = false;
    Shown::apply(&mut window.quick_visit, |visit| {
        changed = visit.as_mut().is_some_and(edit);
        changed
    });
    changed
}

/// Notes the row Back scrolls `pane` of the visit numbered `serial` to
/// again. The answer comes once the press that left the session is done, so
/// the visit is on a Back step by then.
pub(crate) fn keep_row(s: &mut App, which: impl Which, serial: u64, pane: u64, row: KeptRow) {
    let Some(window) = s.windows.live_mut(which) else {
        return;
    };
    let Some(area) = &mut Shown::quiet(&mut window.quick_sessions).area else {
        return;
    };
    let left = area.back.iter_mut().find_map(|step| match step {
        Step::Chat(visit) if visit.serial() == serial => Some(visit),
        _ => None,
    });
    if let Some(left) = left {
        left.keep(pane, |kept| kept.row = Some(row));
    }
}

/// Every visit window `which` shows or goes back to.
pub(crate) fn visits(s: &App, which: impl Which) -> impl Iterator<Item = &Visit> {
    let window = s.windows.get(which);
    let steps = Shown::peek(&window.quick_sessions)
        .area
        .iter()
        .flat_map(|area| &area.back)
        .filter_map(|step| match step {
            Step::Chat(visit) => Some(&**visit),
            Step::Form(_) => None,
        });
    Shown::peek(&window.quick_visit).iter().chain(steps)
}

/// Closes every form window `number` opened, as the window closes, and lets
/// go of its visits' panes.
pub(super) fn window_closed(s: &mut App, number: u64) {
    forget_panes(s);
    let host = &mut s.data.quick_sessions;
    for id in host.forms.take_window(number) {
        host.engine.close_open_draft(id);
    }
}

#[cfg(test)]
impl Area {
    /// An area over page `over` showing nothing, as one is left once it has
    /// neither a form nor a chat. No press opens one so yet.
    pub(crate) fn over(over: &str) -> Self {
        Self {
            over: over.to_owned(),
            form: None,
            back: Vec::new(),
        }
    }

    /// How many steps Back has before it leaves the area.
    pub(crate) fn steps(&self) -> usize {
        self.back.len()
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
