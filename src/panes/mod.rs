//! The window's pane modules and their shared headers, sizing and notes.
//! A pane can use its room to choose a strip, a card or a full layout.

use std::borrow::Cow;

use alfonso_core::model::Agent;
use alfonso_core::panes::empty::Empty;
use alfonso_core::wire::DamagedRead;
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::{El, Icon, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use crate::holder::pane_key;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::quick_sessions::area::{self, visit::At, visit::Visit};
use crate::source::quick_sessions::look::UNAVAILABLE;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S6, S10, S12, S16};
use crate::ui::{REGULAR, SEMIBOLD, label};
use crate::views::Component;

pub(crate) mod alfonso;
pub(crate) mod analytics;
pub(crate) mod artifacts;
pub(crate) mod ask_dialog;
pub(crate) mod asks;
pub(crate) mod board;
pub(crate) mod breakdown;
pub(crate) mod cache;
pub(crate) mod catalog;
pub(crate) mod commands;
pub(crate) mod computers;
pub(crate) mod context;
pub(crate) mod context_map;
pub(crate) mod detail_end;
pub(crate) mod device_approvals;
pub(crate) mod empty_scenes;
#[cfg(test)]
mod empty_tests;
pub(crate) mod first_picture;
pub(crate) mod fleet;
pub(crate) mod flow_details;
pub(crate) mod flows;
mod moved_away;
pub(crate) mod needs;
pub(crate) mod newest;
pub(crate) mod pdf;
pub(crate) mod permissions;
pub(crate) mod projects;
pub(crate) mod quotas;
pub(crate) mod reader;
pub(crate) mod room_list;
pub(crate) mod room_members;
pub(crate) mod room_posts;
pub(crate) mod run_chart;
pub(crate) mod settings;
pub(crate) mod shells;
pub(crate) mod sign_ins;
pub(crate) mod start;
pub(crate) mod stats;
pub(crate) mod status_page;
pub(crate) mod step_log;
pub mod stops;
pub(crate) mod timeline;
pub(crate) mod work;
pub(crate) mod work_side;

/// What these panes keep between frames that every window shares: what
/// they read, and the writes and choices that are the person's whichever
/// window made them. What a pane shows of its own in one window (its
/// cursor, scroll, folds and picks) is that window's, in its `PaneViews`.
/// Each pane's file says what it keeps.
#[derive(Default)]
pub struct States {
    pub analytics: Shown<analytics::State>,
    pub artifacts: Shown<artifacts::State>,
    pub ask_dialog: Shown<ask_dialog::State>,
    pub computers: Shown<computers::State>,
    pub flow_details: Shown<flow_details::State>,
    pub(crate) flow_scope: Shown<Option<flows::ScopeWait>>,
    pub needs: Shown<needs::State>,
    pub(crate) notes: Shown<crate::magic_context::notes::State>,
    pub(crate) projects: Shown<projects::State>,
    pub quotas: Shown<quotas::State>,
    pub reader: Shown<reader::State>,
    pub room_posts: Shown<room_posts::State>,
    pub settings: Shown<settings::State>,
    pub(crate) sign_ins: Shown<sign_ins::State>,
    pub step_log: Shown<step_log::State>,
}

#[cfg(test)]
impl States {
    pub(crate) fn cell_versions(
        &self,
        touch: bool,
    ) -> impl IntoIterator<Item = crate::shown_fields::CellVersion> {
        crate::shown_fields::snapshot!(
            States,
            self,
            touch,
            analytics,
            artifacts,
            ask_dialog,
            computers,
            flow_details,
            flow_scope,
            needs,
            notes,
            projects,
            quotas,
            reader,
            room_posts,
            settings,
            sign_ins,
            step_log,
        )
    }
}

/// Whose session a pane shows that shows one: an Alfonso's own, by the
/// Alfonso's id, or a quick session, by its whole key, in the visit that
/// draws the pane. A quick session is no Alfonso's, so nothing of it is ever
/// looked up by an id, or by the harness and session alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum About {
    Agent(String),
    Quick(QuickChatKey, At),
}

impl About {
    /// The quick session window `which` shows in `pane`.
    pub(crate) fn quick(visit: &Visit) -> Self {
        Self::Quick(visit.shown.chat.clone(), visit.at())
    }

    /// The name a pane keeps its cursor under, so one about another session
    /// starts without it.
    pub(crate) fn key(&self) -> Cow<'_, str> {
        match self {
            Self::Agent(id) => id.into(),
            Self::Quick(chat, _) => crate::chat::subject::Subject::quick(chat)
                .key()
                .to_owned()
                .into(),
        }
    }

    /// What a dialog opened from the pane calls the session. None once a
    /// quick session's pane is not the one it was drawn as.
    pub(crate) fn name(&self, s: &App, which: impl Which) -> Option<String> {
        match self {
            Self::Agent(id) => Some(s.agent(id).map_or_else(|| id.clone(), |a| a.name.clone())),
            Self::Quick(_, at) => {
                let visit = area::visit(s, which).filter(|visit| visit.at().same_source(*at))?;
                Some(
                    visit
                        .known
                        .as_ref()
                        .map_or_else(|| UNAVAILABLE.to_owned(), |known| known.title.clone()),
                )
            }
        }
    }
}

/// Why a quick session's pane that has nothing read to show will have
/// nothing: window `which` can't have it read, since its row isn't proved or
/// its computer can't be reached.
fn out_of_reach(s: &App, which: impl Which) -> Option<&'static str> {
    (!crate::chat::quick::reached(s, which)).then_some(UNAVAILABLE)
}

/// The least height a quick session's pane counts as while it names the
/// session. A pane shorter than this says all it has in one row under its
/// own caption, with no header to put the session's name and actions in.
const HEADED: f32 = 84.;

/// The size to fit pane `pane`'s content to: as last drawn, except that a
/// pane which must keep its header (`headed`) is never so short that it
/// draws without one.
fn fitted_room(pane: u64, headed: bool) -> Option<[f32; 2]> {
    room(pane).map(|[w, h]| [w, if headed { h.max(HEADED) } else { h }])
}

/// The element of pane `pane` that scrolls as a whole while it shows
/// `component`, for Back to put a quick session's pane where it was. A list
/// is put back at its own row instead.
pub(crate) fn scroller(pane: u64, component: Component) -> Option<String> {
    match component {
        Component::Context => Some(context::live::scroll_key(pane)),
        Component::Breakdown => Some(breakdown::scroll_key(pane)),
        Component::ContextMap => Some(context_map::scroll_key(pane)),
        Component::Cache => Some(cache::scroll_key(pane)),
        _ => None,
    }
}

/// Has `scroller` note where it is scrolled to while `about` is a quick
/// session, whose visit keeps it. A page keeps no such place.
fn noting_scroll(scroller: El, s: &InWindow, pane: u64, component: Component, about: &About) -> El {
    let at = match about {
        About::Agent(_) => None,
        About::Quick(..) => {
            area::visit(s, s.id()).and_then(|visit| visit.scroll_of(pane, component))
        }
    };
    match at {
        Some(at) => scroller.on_scroll_offset(move |now| at.set(now.offset[1])),
        None => scroller,
    }
}

/// What a pane draws.
pub struct Drawn {
    pub body: El,
    /// What the pane's header shows after its title, such as how many lanes
    /// a board has. None for a header with the title alone.
    pub count: Option<String>,
    /// The body carries its own caption, as a strip does, so the pane gets
    /// no header over it.
    pub bare: bool,
    /// A control of the pane's own at the header's far end, such as a
    /// switch between two lists. A pane too narrow for it cuts it off at
    /// its edge, and the title stays whole.
    pub trailing: Option<El>,
    /// The pane sits on the recessed sheet, header and all, so cards can
    /// sit on a lighter surface. A pane chooses this
    /// it for what it draws now, so a list with nothing read yet, or a pane
    /// too short for cards, keeps the ordinary sheet.
    pub recessed: bool,
    /// The width of the centred column the body keeps its content to, for
    /// a pane that has one. The header keeps to the same column, so the
    /// title stands over the content's edge and not at the pane's.
    pub column: Option<f32>,
}

/// Whether pane `pane` holds the keyboard: it is the window's focused pane,
/// with the keyboard on the pane itself or on a control inside it, however
/// it got there.
///
/// This decides what a pane tells accessibility: while it holds the
/// keyboard, the row its arrow keys or a press last reached reports itself
/// selected (see [`selected`]), so a screen reader names the row just
/// picked, by key or by a press (a screen reader's own press counts as
/// one). What the pane draws for that row follows [`shows_ring`] instead.
pub(crate) fn holds_keyboard(s: &InWindow, pane: u64) -> bool {
    // A dialog that draws a pane's rows, as the delegated work dialog draws
    // the Step log's, gives them this stand-in id, which names no pane of
    // the page. The dialog holds the keyboard while it is open.
    pane == crate::dialog::work::PANE
        || *s.window().focused_pane == Some(pane)
        || s.window()
            .quick_visit
            .as_ref()
            .is_some_and(|visit| visit.focused() == Some(pane))
}

/// Whether pane `pane` draws its keyboard ring, the outline or wash on the
/// row its arrow keys or a press last reached: only while the pane holds the
/// keyboard ([`holds_keyboard`]) and the keyboard, not the pointer, moved
/// focus last. This governs only what is drawn, never what accessibility is
/// told.
///
/// Every pane decides with this, so the ring stands only where the keyboard
/// is and never in two panes at once. A pane the keyboard leaves still
/// remembers its row and draws it plain; when the keyboard comes back the
/// ring shows on the same row. A click keeps the row it reached, where the
/// arrow keys go on from, but draws no ring, as a click draws no focus ring:
/// the ring comes back with the next key that moves within the pane, or
/// when a key gives the pane the keyboard. A row picked to show something
/// beside the list, as Artifacts picks what its reader shows, keeps its
/// picked look, which is not the ring.
pub(crate) fn shows_ring(s: &InWindow, pane: u64) -> bool {
    holds_keyboard(s, pane) && !*s.window().pointer_led
}

/// `reached`, the row pane `pane`'s keyboard ring is drawn on, while the
/// pane shows its ring (see [`shows_ring`]), and none while it doesn't. The
/// window's focus is read only when a row is reached, so the keyboard
/// moving between panes builds again only the panes that have a ring to
/// show or hide.
pub(crate) fn ringed<T>(s: &InWindow, pane: u64, reached: Option<T>) -> Option<T> {
    reached.filter(|_| shows_ring(s, pane))
}

/// `reached`, the row pane `pane` reports selected to accessibility, while
/// the pane holds the keyboard (see [`holds_keyboard`]), and none while it
/// doesn't. Unlike [`ringed`], a press keeps it.
pub(crate) fn selected<T>(s: &InWindow, pane: u64, reached: Option<T>) -> Option<T> {
    reached.filter(|_| holds_keyboard(s, pane))
}

/// The size pane `pane` was last drawn at, header included: width and
/// height in points. None before its first frame. Rune runs the view again
/// when it changes, so a pane that reads this is drawn again for its new
/// size.
pub fn room(pane: u64) -> Option<[f32; 2]> {
    rune::memo::layout_size(&pane_key(pane))
}

// Spacing for shared pane headers, notes and strips.
use alfonso_core::views::PANE_HEADER as HEAD;
// The border round a pane's sheet, on every side.
const EDGE: f32 = 1.;
const GUTTER: f32 = 14.;
const NOTE_Y: f32 = S10;
const STRIP_GAP: f32 = S12;
// The pane's line height as a multiple of the font size: the scale's.
pub(crate) use crate::ui::scale::LINE_HEIGHT;

// An empty pane's look. The space above its disc where the pane has room,
// and the least it shrinks to before the pane says its one line instead;
// the disc and the icon in it; the space from the disc to the title and
// from the title to the line; the space kept under the words and on either
// side of them; and the widest the words may run.
const EMPTY_TOP: f32 = 52.;
const EMPTY_TOP_LEAST: f32 = S12;
const EMPTY_DISC: f32 = 44.;
const EMPTY_ICON: f32 = 20.;
const EMPTY_TITLE_GAP: f32 = S12;
const EMPTY_LINE_GAP: f32 = S6;
const EMPTY_END: f32 = S12;
const EMPTY_X: f32 = S16;
const EMPTY_WIDTH: f32 = 300.;
const EMPTY_TITLE: TextStyle = TextStyle::new(13.5, SEMIBOLD).lh(18.);
const EMPTY_LINE: TextStyle = TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);

/// What a pane with nothing to show draws in place of its list: its icon
/// in a grey disc, a title, and a line under it saying what will show
/// there, centred across the pane.
///
/// `room` is the width and height the look may fill: the part of the pane
/// below its header and anything else it draws there, such as a row of
/// switches. The space above the disc shrinks from 52 points to 12 so the
/// whole look fits, with its words wrapped as they will be drawn. A pane
/// with less room says `line` instead, the one line given the words it says
/// when it is too short. Before the pane is first laid out its room isn't
/// known, and the look is drawn whole; the next frame fits it.
///
/// Every empty pane is grey alike, whatever it would show: the look tells
/// the person only that there is nothing yet. A screen reader reads the
/// title and line as one, and nothing of the icon.
pub(crate) fn empty(
    p: &Palette,
    glyph: &'static Icon,
    words: &Empty,
    room: Option<[f32; 2]>,
    line: impl FnOnce(&str) -> El,
) -> El {
    let top = match room {
        None => EMPTY_TOP,
        Some(room) => match empty_top(words, room) {
            Some(top) => top,
            None => return line(&words.short),
        },
    };
    let wide = room.map_or(EMPTY_WIDTH, empty_width);
    let words_in = |words: &str, style: TextStyle, color| {
        text(words)
            .font(style)
            .color(color)
            .wrap()
            .align(rune::Align::Center)
            .max_w(wide)
            .a11y_hidden()
    };
    col()
        .w_full()
        .min_w(0.)
        .items_center()
        .px(EMPTY_X)
        .pt(top)
        .pb(EMPTY_END)
        .role("label")
        .label(words.spoken())
        .child(
            el().size(EMPTY_DISC, EMPTY_DISC)
                .radius(EMPTY_DISC / 2.)
                .fill(p.sheet_3)
                .center()
                .a11y_hidden()
                .child(crate::ui::icon(glyph, EMPTY_ICON, p.ink_3)),
        )
        .child(words_in(&words.title, EMPTY_TITLE, p.ink_2).mt(EMPTY_TITLE_GAP))
        .child(words_in(&words.line, EMPTY_LINE, p.ink_3).mt(EMPTY_LINE_GAP))
}

/// The widest an empty pane's words may run in `room`.
fn empty_width([width, _]: [f32; 2]) -> f32 {
    (width - 2. * EMPTY_X).clamp(0., EMPTY_WIDTH)
}

/// The space above the disc of an empty pane's look in `room`, or none when
/// even the least space leaves the look too tall for it.
fn empty_top(words: &Empty, room: [f32; 2]) -> Option<f32> {
    let wide = Some(empty_width(room));
    let high = |words: &str, style| rune::text::measure(words, &[], style, wide).1;
    let look = EMPTY_DISC
        + EMPTY_TITLE_GAP
        + high(&words.title, EMPTY_TITLE)
        + EMPTY_LINE_GAP
        + high(&words.line, EMPTY_LINE)
        + EMPTY_END;
    let top = (room[1] - look).min(EMPTY_TOP);
    (top >= EMPTY_TOP_LEAST).then_some(top)
}

/// The room an empty pane's look may fill inside the element keyed `key`,
/// which keeps its size whatever it holds, such as a list's scrolling
/// viewport: its width and height less `[across, down]` points that other
/// things take, such as the list's own padding. Until that element is first
/// laid out, pane `pane`'s body stands in for it, so a pane that opens
/// empty draws the right form on its first frame. None before the pane's
/// own first frame. Reading it draws the pane again when either size
/// changes.
pub(crate) fn empty_room(pane: u64, key: &str, [across, down]: [f32; 2]) -> Option<[f32; 2]> {
    let [w, h] = rune::memo::layout_size(key).or_else(|| body_room(pane))?;
    Some([w - across, h - down])
}

/// The width and height of pane `pane`'s body, under its header and inside
/// the border round its sheet, as last laid out.
pub(super) fn body_room(pane: u64) -> Option<[f32; 2]> {
    room(pane).map(|[w, h]| [w - 2. * EDGE, h - HEAD - 2. * EDGE])
}

/// A quiet line in place of a list. Its caller supplies the side gutter.
pub(super) fn note(words: &str, p: &Palette) -> El {
    el().w_full()
        .min_w(0.)
        .py(NOTE_Y)
        .child(note_words(words, p).w_full().min_w(0.))
}

fn note_words(words: &str, p: &Palette) -> El {
    text(words)
        .font(TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT))
        .color(p.ink_3)
        .wrap()
}

/// A pane that has only something to say, such as why it has nothing to
/// show yet. The words go under its header when that fits, and otherwise in one row
/// beside its caption, as a strip draws its figures.
pub(super) fn notice(s: &App, pane: u64, component: Component, words: &str) -> Drawn {
    notice_titled(s, pane, component.title(), words)
}

pub(super) fn damaged_doctor_key(pane: u64) -> String {
    format!("damaged-doctor-{pane}")
}

/// Tab goes pane to pane unless a pane supplies a stop of its own. The
/// doctor's button is a stop in the pages that use that traversal.
pub(crate) fn damaged_tab(s: &App, component: Component, pane: u64, tx: &mut Tx) -> bool {
    let local = match component {
        Component::Analytics => {
            analytics::page_damage(s).is_some_and(|(damage, _)| damage.is_local())
        }
        Component::Catalog => catalog::local_damage(s, tx.window_key()),
        Component::Flows => flows::local_damage(s, tx.window_key(), pane),
        _ => false,
    };
    let key = damaged_doctor_key(pane);
    if local && tx.focused() != Some(&key) {
        tx.scroll_into_view(key.clone());
        crate::ui::focus_when_shown(tx, key);
        return true;
    }
    false
}

/// A read's damaged-data notice below the page's own header and tabs.
/// Put it in the page's scrolling body so long messages can still be read.
/// With older values below it, omit the space reserved for an empty body.
pub fn damaged_notice(
    s: &InWindow,
    pane: u64,
    page: &'static str,
    damage: &DamagedRead,
    has_values: bool,
) -> El {
    use crate::dialog::doctor::ReturnTo;
    use crate::ui::action::{self, Size, Weight};
    use crate::ui::scale::{
        DAMAGED_NOTICE_MAX_TOP, DAMAGED_NOTICE_TEXT, DAMAGED_NOTICE_TOP, DAMAGED_NOTICE_WIDTH,
    };
    use alfonso_core::panes::doctor::CalledFrom;

    let words = damage.words();
    let key = damaged_doctor_key(pane);
    let button = damage.is_local().then(|| {
        crate::ui::pressable(
            action::button(
                &s.palette,
                "Call the doctor",
                Weight::Plain,
                Size::Form,
                true,
            )
            .key(key.clone()),
            move |s, tx| {
                s.press_doctor(
                    CalledFrom::DamagedRead { page },
                    None,
                    Some(ReturnTo::PaneNotice(key.clone())),
                    tx,
                );
            },
        )
    });
    let top = if has_values {
        S12
    } else {
        room(pane).map_or(DAMAGED_NOTICE_TOP, |[_, h]| {
            (h / 7.).clamp(S12, DAMAGED_NOTICE_MAX_TOP)
        })
    };
    col()
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .items_center()
        .pt(top)
        .pb(S16)
        .px(S16)
        .gap(S16)
        .child(
            text(words)
                .w_full()
                .min_w(0.)
                .max_w(DAMAGED_NOTICE_WIDTH)
                .font(DAMAGED_NOTICE_TEXT)
                .color(s.palette.ink)
                .wrap()
                .align(rune::Align::Center),
        )
        .children(button)
}

/// [`notice`], always under the pane's header where the pane must keep it.
fn notice_headed(s: &App, pane: u64, component: Component, words: &str, headed: bool) -> Drawn {
    if headed {
        notice_in_form(s, component.title(), words, false)
    } else {
        notice(s, pane, component, words)
    }
}

/// What a read-only transcript a dialog draws says while it has no messages
/// to show, as [`notice`] says it for a pane: a delegated worker's session
/// or a chart step's, under the title the work dialog gives a transcript.
pub(crate) fn transcript_notice(s: &App, pane: u64, words: &str) -> Drawn {
    notice_titled(
        s,
        pane,
        alfonso_core::panes::work_side::WorkSession::CAPTION,
        words,
    )
}

fn notice_titled(s: &App, pane: u64, title: &str, words: &str) -> Drawn {
    // The header, the note's own padding and one line of text.
    let strip = room(pane).is_some_and(|[_, h]| h < HEAD + 2. * NOTE_Y + 18.);
    notice_in_form(s, title, words, strip)
}

fn notice_in_form(s: &App, title: &str, words: &str, strip: bool) -> Drawn {
    let p = &s.palette;
    let body = if strip {
        row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .center_y()
            .gap(STRIP_GAP)
            .px(GUTTER)
            .child(label(title.to_uppercase(), 10.5, SEMIBOLD, p.ink_3))
            // A strip has one line, so a long reason is cut there; resting
            // the pointer on it shows the whole of it.
            .child(
                label(words, 12.5, REGULAR, p.ink_3)
                    .shrink()
                    .truncate()
                    .help(words),
            )
    } else {
        // Give wrapped text the pane's available width instead of its natural line width.
        col()
            .w_full()
            .min_w(0.)
            .px(GUTTER)
            .py(NOTE_Y)
            .child(note_words(words, p).w_full().min_w(0.))
    };
    Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare: strip,
        trailing: None,
    }
}

/// What pane `pane` shows of `component`, or none for a component this app
/// does not draw yet, which shows as an empty pane under its name.
///
/// Most components are about one Alfonso: `agent`, the Alfonso of the group
/// the pane sits in, and they draw nothing outside a group. A few are about
/// the whole fleet, such as what waits on the person, and draw the same
/// wherever they sit.
pub fn draw(s: &InWindow, pane: u64, component: Component, agent: Option<&Agent>) -> Option<Drawn> {
    match component {
        Component::Needs => return needs::pane(s, pane),
        Component::Fleet => return fleet::pane(s, pane),
        Component::RoomList => return room_list::pane(s, pane),
        Component::RoomMembers => return room_members::pane(s, pane),
        Component::Quotas => return quotas::pane(s, pane),
        Component::Stats => return stats::pane(s, pane),
        // One Alfonso's flows in that Alfonso's group, and the place's list
        // in no group.
        Component::Flows => return flows::pane(s, pane, agent),
        Component::Settings => return Some(settings::pane(s, pane)),
        Component::FlowDetails => return flow_details::pane(s, pane),
        Component::Catalog => return catalog::pane(s, pane),
        Component::Package => return catalog::side::pane(s, pane),
        Component::Room => return room_posts::pane(s, pane),
        Component::Permissions => return permissions::pane(s, pane),
        Component::DeviceApprovals => return device_approvals::pane(s, pane),
        Component::Analytics => return analytics::pane(s, pane),
        Component::Computers => return computers::pane(s, pane),
        Component::SignIns => return Some(sign_ins::pane(s, pane)),
        Component::StatusPage => return status_page::pane(s, pane),
        Component::Projects => return projects::pane(s, pane),
        Component::MagicContext => return Some(crate::magic_context::pane(s)),
        Component::Memories | Component::Dreamer => {
            return Some(crate::magic_context::group_pane(s, pane, component, agent));
        }
        // One Alfonso's list in that Alfonso's group, and the place's list
        // in no group.
        Component::Artifacts => {
            let key = artifacts::list_key(s, s.id(), agent.map(|agent| agent.id.as_str()));
            return artifacts::pane(s, pane, &key);
        }
        // The row picked in the list of the reader's own view, read.
        Component::Reader => {
            return reader::pane(s, pane, agent.map(|agent| agent.id.as_str()));
        }
        _ => {
            if let Some(given) = crate::area::pane(component) {
                return (given.draw)(s, pane);
            }
        }
    }
    let agent = agent?;
    if let Some(notice) = moved_away::ended(s, pane, component, agent) {
        return Some(notice);
    }
    if let Some(words) = moved_away::words(s, component, agent) {
        return Some(notice(s, pane, component, &words));
    }
    let about = || About::Agent(agent.id.clone());
    match component {
        Component::Board => board::pane(s, pane, agent),
        Component::Asks => asks::pane(s, pane, agent),
        Component::Work => work::pane(s, pane, agent),
        Component::Shells => shells::pane(s, pane, agent),
        Component::Timeline => timeline::pane(s, pane, agent),
        Component::Cache => cache::pane(s, pane, agent),
        Component::Context => context::pane(s, pane, agent),
        Component::Notes => Some(crate::magic_context::notes::pane(s, pane, agent)),
        Component::Alfonso => alfonso::pane(s, pane, agent),
        Component::Breakdown => breakdown::pane(s, pane, &about(), false),
        Component::StepLog => step_log::pane(s, pane, &about(), false),
        Component::ContextMap => context_map::pane(s, pane, &about(), false),
        _ => None,
    }
}

/// What pane `pane` of `visit` shows of `component` beside its Chat, which
/// is drawn on its own. A pane that names the session keeps its header
/// however short it is.
pub(crate) fn draw_quick(
    s: &InWindow,
    pane: u64,
    component: Component,
    visit: &Visit,
) -> Option<Drawn> {
    let about = About::quick(visit);
    let headed = visit.named_in() == pane;
    match component {
        Component::Context => Some(context::quick(s, pane, &about, headed)),
        Component::Breakdown => breakdown::pane(s, pane, &about, headed),
        Component::StepLog => step_log::pane(s, pane, &about, headed),
        Component::ContextMap => context_map::pane(s, pane, &about, headed),
        Component::Cache => cache::quick(s, pane, &about, headed),
        _ => None,
    }
}

/// A key pressed while pane `pane` itself holds the keyboard, showing
/// `component`, for the Alfonso with id `agent` where the pane sits in a
/// group. Returns whether the pane took it. The window's own keys come
/// after: a key no pane takes goes on to them.
pub fn key(
    s: &mut App,
    pane: u64,
    component: Component,
    agent: Option<&str>,
    ev: &KeyEvent,
    tx: &mut Tx,
) -> bool {
    // The pane's list uses the same arrows as a choice group. When a radio
    // has focus, leave them to Rune's group navigation instead of the list.
    if ev.mods == Mods::default()
        && matches!(ev.key, Key::Left | Key::Right | Key::Up | Key::Down)
        && match component {
            Component::Asks => tx.focus_within(&format!("asks-switch-{pane}")),
            Component::Shells => tx.focus_within(&format!("shells-switch-{pane}")),
            Component::Stats => tx.focus_within(&stats::choice_key(pane)),
            Component::Needs => ["layout", "order"]
                .iter()
                .any(|key| tx.focus_within(&format!("needs-{key}-{pane}"))),
            _ => crate::area::pane(component).is_some_and(|given| (given.own_arrows)(pane, tx)),
        }
    {
        return false;
    }
    match component {
        Component::Needs => return needs::key(s, pane, ev, tx),
        Component::Fleet => return fleet::key(s, pane, ev, tx),
        Component::RoomList => return room_list::key(s, pane, ev, tx),
        Component::RoomMembers => return room_members::key(s, pane, ev, tx),
        Component::Quotas => return quotas::key(s, pane, ev, tx),
        Component::Stats => return stats::key(s, pane, ev, tx),
        Component::Flows => return flows::key(s, pane, agent, ev, tx),
        Component::Settings => return settings::key(s, pane, ev, tx),
        Component::FlowDetails => return flow_details::key(s, pane, ev, tx),
        Component::Catalog => return catalog::key(s, pane, ev, tx),
        Component::Package => return catalog::side_key(s, pane, ev, tx),
        Component::Room => return room_posts::key(s, pane, ev, tx),
        Component::Permissions => return permissions::key(s, pane, ev, tx),
        Component::DeviceApprovals => return device_approvals::key(s, pane, ev, tx),
        Component::Analytics => return analytics::key(s, pane, ev, tx),
        Component::Computers => return computers::key(s, pane, ev, tx),
        Component::SignIns => return sign_ins::key(s, pane, ev, tx),
        Component::StatusPage => return status_page::key(s, pane, ev, tx),
        Component::Projects => return projects::key(s, pane, ev, tx),
        Component::MagicContext => return crate::magic_context::key(s, ev, tx),
        Component::Memories => return crate::magic_context::group_key(s, pane, agent, ev, tx),
        Component::Artifacts => {
            let key = artifacts::list_key(s, tx.window_key(), agent);
            return artifacts::key(s, pane, &key, ev, tx);
        }
        Component::Reader => return reader::key(s, pane, agent, ev, tx),
        _ => {
            if let Some(given) = crate::area::pane(component) {
                return (given.key)(s, pane, ev, tx);
            }
        }
    }
    let Some(agent) = agent else {
        return false;
    };
    let about = || About::Agent(agent.to_owned());
    match component {
        Component::Chat => crate::chat::pane::key(s, pane, agent, ev, tx),
        Component::Board => board::key(s, pane, agent, ev, tx),
        Component::Asks => asks::key(s, pane, agent, ev, tx),
        Component::Work => work::key(s, pane, agent, ev, tx),
        Component::Shells => shells::key(s, pane, agent, ev, tx),
        Component::Timeline => timeline::key(s, pane, agent, ev, tx),
        Component::Cache => cache::key(s, pane, agent, ev, tx),
        Component::Context => context::key(s, pane, agent, ev, tx),
        Component::Notes => crate::magic_context::notes::key(s, pane, agent, ev, tx),
        Component::Alfonso => alfonso::key(s, pane, agent, ev, tx),
        Component::Breakdown => breakdown::key(s, pane, &about(), ev, tx),
        Component::StepLog => step_log::key(s, pane, &about(), ev, tx),
        Component::ContextMap => context_map::key(s, pane, &about(), ev, tx),
        _ => false,
    }
}

/// [`key`] in a quick session's pane, drawn at `at`, beside its Chat.
pub(crate) fn quick_key(
    s: &mut App,
    pane: u64,
    component: Component,
    (chat, at): (&QuickChatKey, At),
    ev: &KeyEvent,
    tx: &mut Tx,
) -> bool {
    let about = About::Quick(chat.clone(), at);
    match component {
        Component::Breakdown => breakdown::key(s, pane, &about, ev, tx),
        Component::StepLog => step_log::key(s, pane, &about, ev, tx),
        Component::ContextMap => context_map::key(s, pane, &about, ev, tx),
        Component::Cache => cache::quick_key(s, pane, &about, ev, tx),
        _ => false,
    }
}

pub(crate) fn release_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    sign_ins::release_key(s, ev, tx)
        || crate::chat::pane::release_key(s, ev, tx)
        || shells::stop::release_key(s, ev, tx)
}

#[cfg(test)]
mod tests {
    use alfonso_core::model::Source;
    use rune::Runtime;

    use crate::screen_tests::{rect_of, settle, top_of, window_of};
    use crate::state::App;
    use crate::views::Component;

    const READING: &str = "Reading\u{2026}";
    const READING_BOARD: &str = "Reading the board\u{2026}";
    const SLOW: &str = "Agent Coordination didn\u{2019}t answer in time.";

    /// A window on live data that has read nothing about its first Alfonso
    /// yet, showing `component` alone. Returns the window and that Alfonso.
    fn unread(size: (f32, f32), component: Component) -> (Runtime<App>, String) {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let shown = agent.clone();
        rt.update(move |s, _| {
            s.model.source = Source::Live;
            s.model.boards.remove(&shown);
            s.model.work.remove(&shown);
            s.model.timeline.remove(&shown);
            s.show_pane_alone(shown, component);
        });
        settle(&mut rt, 2);
        (rt, agent)
    }

    // A pane whose data has not been read is not an empty pane: it says
    // that it is reading, then what it read or why it could not.
    #[test]
    fn a_live_pane_with_nothing_read_says_why() {
        // A board is read by its Alfonso's id, with or without a session.
        let (mut rt, agent) = unread((520., 900.), Component::Board);
        assert!(
            top_of(&rt, READING_BOARD).is_some(),
            "the board says nothing"
        );
        rt.update(move |s, _| {
            s.data.boards.failed.insert(agent, SLOW.into());
        });
        settle(&mut rt, 2);
        assert!(top_of(&rt, SLOW).is_some(), "the board keeps its reason");

        for component in [Component::Work, Component::Timeline] {
            let (mut rt, agent) = unread((520., 900.), component);
            assert!(top_of(&rt, READING).is_some(), "{component:?} says nothing");
            rt.update(move |s, _| {
                s.data.details.failed.insert(agent, SLOW.into());
            });
            settle(&mut rt, 2);
            assert!(
                top_of(&rt, SLOW).is_some(),
                "{component:?} keeps its reason"
            );
        }
    }

    // In a pane too short for a header and a line under it, the words sit
    // in one row beside the pane's name.
    #[test]
    fn a_short_pane_says_why_in_one_row() {
        let (rt, _) = unread((760., 140.), Component::Board);
        let pane = rect_of(&rt, "pane-2").unwrap();
        assert!(pane[3] < 70., "the pane is {} high", pane[3]);
        let (name, words) = (
            top_of(&rt, "BOARD").unwrap(),
            top_of(&rt, READING_BOARD).unwrap(),
        );
        assert!(
            (name - words).abs() < 4.,
            "name at {name}, words at {words}"
        );
    }

    #[test]
    fn a_long_notice_wraps_inside_a_narrow_pane() {
        const LONG: &str = "Prefrontal on this computer doesn’t give the board yet.";
        let (mut rt, agent) = unread((250., 520.), Component::Board);
        rt.update(move |s, _| {
            s.data.boards.failed.insert(agent, LONG.into());
        });
        settle(&mut rt, 3);
        let pane = rect_of(&rt, "pane-2").unwrap();
        let words = rt
            .elements()
            .into_iter()
            .find(|el| el.text.as_deref() == Some(LONG) && !el.exiting)
            .expect("the notice is drawn")
            .rect;
        assert!(
            words[0] + words[2] <= pane[0] + pane[2],
            "the notice extends past the pane: {words:?} vs {pane:?}"
        );
        assert!(words[3] > 21., "the notice did not wrap: {words:?}");
    }
}
pub mod document;
