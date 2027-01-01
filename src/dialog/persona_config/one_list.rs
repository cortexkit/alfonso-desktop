//! The services and this computer's own abilities as one list, on the
//! Abilities page of an Alfonso's details: a person doesn't know the two
//! apart. Each row has its picture, its name over one line, its switch and
//! the arrow that opens it in place, where it says the rest.
//!
//! Nothing here moves by itself. The rows keep the order they had when the
//! page opened, whatever is switched; a closed row has one height, and the
//! line under its name says in turn what it does, what still has to be chosen
//! and what has been; and a row opens only when the person opens it, or when Save
//! finds something missing or refused in it. One that is switched off stays
//! open, with its lists quiet.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::window as words_of;
use alfonso_core::panes::lasting::TRY_AGAIN;
use alfonso_core::panes::persona_config::abilities::{
    self as ability_rules, AbilityRow, Body as AbilityBody, Entry,
};
use alfonso_core::panes::persona_config::plugins::{self as plugin_rules, Body, PluginRow};
use alfonso_core::panes::persona_config::{Check, Tab};
use alfonso_core::wire::{ability_access, plugin_access};
use rune::{Color, Cursor, El, GrowthSpec, Icon, Key, KeyEvent, Mods, TextEdit, Tx, col, el, row};

use super::ability_draw::Look;
use super::draw::{heading, words};
use super::flows::Place;
use super::{
    AccessAt, Opened, ability_draw, ability_key_at, ability_list_at, ability_place, ability_read,
    leave_for_catalog, list_key, open_plugin, opened, opened_mut, page_in_mut, pages, plugin_draw,
    plugin_key_at, plugin_place, plugin_read, plugin_sign, showing, toggle_ability, toggle_plugin,
    typed,
};
use crate::dialog::BODY_TAB;
use crate::dialog::details::window::cards::{ART, card, glyph, line, marked, title};
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::REGULAR;
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    DETAILS_LIST_ROW, DETAILS_ROW_GAP, DETAILS_SWITCH, RADIUS_CHIP, RADIUS_PANEL, S2, S4, S6, S8,
    S12, S16, S24, TEXT,
};

/// The search over both kinds of rows, and what empties it.
pub(crate) const SEARCH: &str = "details-abilities-search";
const CLEAR: &str = "details-abilities-search-clear";
/// Add an ability… beside the page's title.
pub(crate) const ADD: &str = "details-abilities-add";
/// The arrow at a row's end, and the room it is pressed in.
const ARROW: f32 = 16.;
const ARROW_ROOM: f32 = 24.;
/// How far a row's own words stand in when it is open: under its name.
const INDENT: f32 = S16 + ART + DETAILS_ROW_GAP;

/// Which of the two a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    /// A service from the Catalog, behind a plugin.
    Service,
    /// An ability of the computer the Alfonso works on.
    Own,
}

/// A row by its kind and its package.
pub(super) type Id = (Kind, String);

/// What the list holds beside the page's changes.
#[derive(Default)]
pub(super) struct View {
    /// The order of the services and of the computer's own since the page
    /// opened. No draw writes it; the page's poll does, once a list is there.
    order: RefCell<[Vec<String>; 2]>,
    open: BTreeSet<Id>,
    /// In a cell of its own: typing changes nothing on the page, and counted
    /// as a change of it would leave Save's button drawn for an earlier page.
    search: Shown<TextEdit>,
}

impl View {
    /// The page opened: those that are on come first again.
    pub(super) fn starts(&mut self) {
        self.order.replace(Default::default());
    }
}

enum Row {
    Service(PluginRow),
    Own(Box<AbilityRow>),
}

impl Row {
    fn id(&self) -> Id {
        match self {
            Self::Service(row) => (Kind::Service, row.package.clone()),
            Self::Own(row) => (Kind::Own, row.ability.clone()),
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::Service(row) => &row.title,
            Self::Own(row) => &row.title,
        }
    }

    fn check(&self) -> (Check, bool) {
        match self {
            Self::Service(row) => (row.check, row.checkable),
            Self::Own(row) => (row.check, row.checkable),
        }
    }

    fn changed(&self) -> bool {
        match self {
            Self::Service(row) => row.changed,
            Self::Own(row) => row.changed,
        }
    }

    /// Why its last call was refused, for the row or for a field in it.
    fn refused(&self) -> Option<&str> {
        match self {
            Self::Service(row) => row.refused.as_deref(),
            Self::Own(row) => row.refused.as_deref().or_else(|| {
                row.lists
                    .iter()
                    .flatten()
                    .find_map(|list| match &list.entry {
                        Some(Entry::Field(field)) => field.refused.as_deref(),
                        _ => None,
                    })
            }),
        }
    }
}

/// One heading with what stands under it.
struct Group {
    kind: Kind,
    heading: String,
    count: Option<String>,
    rows: Vec<Row>,
    at: AccessAt,
    /// The one line in place of the rows, and its key.
    instead: Option<(&'static str, String)>,
}

fn key_of(at: &AccessAt, id: &Id, part: &str) -> String {
    match id.0 {
        Kind::Service => plugin_key_at(at, &id.1, part),
        Kind::Own => ability_key_at(at, &id.1, part),
    }
}

/// What the lists last read name, with whether each is on there.
fn listed(s: &App, page: &Opened) -> [Option<Vec<(String, bool)>>; 2] {
    let held = page
        .agent
        .as_deref()
        .and_then(|agent| s.data.configurations.of(agent));
    let place = plugin_place(s, page);
    let services = plugin_read(held, place.as_ref()).0.list.map(|list| {
        let on = |one: &plugin_access::Access| {
            one.state == plugin_access::State::Granted
                && super::mail_limit::for_row(s, page, &one.package).is_none()
        };
        list.iter()
            .map(|one| (one.package.clone(), on(one)))
            .collect()
    });
    let place = ability_place(s, page);
    let own = ability_read(s, page, place.as_ref()).0.list.map(|list| {
        let on = |one: &ability_access::Ability| {
            one.state == ability_access::State::Granted
                && super::mail_limit::for_row(s, page, &one.ability).is_none()
        };
        list.iter()
            .map(|one| (one.ability.clone(), on(one)))
            .collect()
    });
    [services, own]
}

/// Each kind's order now: what the page holds, and what a list named since.
fn order(s: &App, page: &Opened) -> [Vec<String>; 2] {
    let held = page.list.order.borrow();
    let mut next = held.clone();
    for (at, listed) in listed(s, page).into_iter().enumerate() {
        if let Some(listed) = listed {
            let listed: Vec<(&str, bool)> =
                listed.iter().map(|(id, on)| (id.as_str(), *on)).collect();
            next[at] = words_of::in_order(&held[at], &listed);
        }
    }
    next
}

/// Keeps the order once a list is there, and has the lists of every open row
/// that is on show what they hold, also after a Save, which ends their
/// editing. Says whether anything drawn changed.
pub(super) fn poll(s: &mut App, here: WindowId) -> bool {
    let Some(page) = opened(s, here).filter(|page| page.inside() && page.shows(Tab::Abilities))
    else {
        return false;
    };
    let next = order(s, page);
    if *page.list.order.borrow() != next {
        page.list.order.replace(next);
    }
    let Some((at, list)) = super::ability_list(s, page).filter(|(at, _)| *at == page.abilities_at)
    else {
        return false;
    };
    let hidden = |id: &str| !page.abilities.lists_shown(id);
    let open: Vec<String> = page
        .list
        .open
        .iter()
        .filter(|(kind, id)| *kind == Kind::Own && hidden(id))
        .map(|(_, id)| id.clone())
        .collect();
    if open.is_empty() {
        return false;
    }
    // Looks before it writes: a write counts as a change of the page.
    let mut abilities = page.abilities.clone();
    let shown = open
        .iter()
        .fold(false, |any, id| abilities.show_lists(list, id) | any);
    if shown && let Some(page) = opened_mut(s, here) {
        debug_assert!(page.abilities_at == at);
        page.abilities = abilities;
    }
    shown
}

fn groups(s: &App, page: &Opened) -> [Group; 2] {
    let [services_order, own_order] = order(s, page);
    let place = |order: &[String], id: &str| order.iter().position(|held| held == id);
    let mut services = Group {
        kind: Kind::Service,
        heading: words_of::SERVICES.to_owned(),
        count: None,
        rows: Vec::new(),
        at: AccessAt::Here,
        instead: None,
    };
    if let Some((shown, at)) = plugin_draw::listed(s, page) {
        services.count = shown.count;
        match (shown.body, at) {
            (Body::Rows(mut rows), Some(at)) => {
                rows.sort_by_key(|row| place(&services_order, &row.package));
                services.rows = rows.into_iter().map(Row::Service).collect();
                services.at = at;
            }
            (Body::Unread(line), _) => {
                services.instead = Some(("persona-config-plugins-unread", line));
            }
            (Body::Rows(_), None) => {
                let line = plugin_rules::NOT_READ_YET.to_owned();
                services.instead = Some(("persona-config-plugins-unread", line));
            }
            (Body::NoneInstalled, _) => {
                let line = words_of::no_services(None);
                services.instead = Some(("persona-config-plugins-none", line));
            }
            (Body::NoneThere, _) => {
                let place = plugin_place(s, page);
                let computer = place.as_ref().and_then(|place| place.name.as_deref());
                let line = words_of::no_services(Some(computer));
                services.instead = Some(("persona-config-plugins-none-there", line));
            }
        }
    }
    let place_now = ability_place(s, page);
    let (mut read, at) = ability_read(s, page, place_now.as_ref());
    let visible = if s.data.mail.available() {
        read.list.map(|rows| {
            rows.iter()
                .filter(|row| row.ability != super::LEGACY_MAIL)
                .cloned()
                .collect::<Vec<_>>()
        })
    } else {
        None
    };
    if let Some(visible) = &visible {
        read.list = Some(visible);
    }
    let draft = page.abilities_over(place_now.as_ref().map(|place| &place.at));
    let apple = alfonso_core::wire::mail::APPLE_MAIL;
    let off = super::mail_limit::for_row(s, page, apple).map(|_| apple);
    let shown = ability_rules::section_with_off(&read, draft, off);
    let mut own = Group {
        kind: Kind::Own,
        heading: shown.heading,
        count: shown.count,
        rows: Vec::new(),
        at: AccessAt::Here,
        instead: None,
    };
    match (shown.body, at) {
        (AbilityBody::Rows(mut rows), Some(at)) => {
            rows.sort_by_key(|row| place(&own_order, &row.ability));
            if off.is_some()
                && let Some(mail) = rows.iter_mut().find(|row| row.ability == apple)
            {
                mail.title = "Apple Mail".into();
            }
            own.rows = rows
                .into_iter()
                .map(|row| Row::Own(Box::new(row)))
                .collect();
            own.at = at.clone();
        }
        (AbilityBody::Unread(line), _) => {
            own.instead = Some(("persona-config-abilities-unread", line));
        }
        (AbilityBody::Rows(_), None) => {
            let line = ability_rules::NOT_READ_YET.to_owned();
            own.instead = Some(("persona-config-abilities-unread", line));
        }
        (AbilityBody::NoneInstalled, _) => {
            let line = ability_rules::NONE_INSTALLED.to_owned();
            own.instead = Some(("persona-config-abilities-none", line));
        }
        (AbilityBody::NoneOn(line), _) => {
            own.instead = Some(("persona-config-abilities-none-there", line));
        }
    }
    [services, own]
}

/// What a row does, in one line: a service as the Catalog describes it, an
/// ability likewise where the Catalog knows it, and otherwise what its
/// package says it may do.
fn does(s: &App, row: &Row, at: &AccessAt) -> Option<String> {
    match row {
        Row::Service(row) => row.summary.clone().or_else(|| row.line.clone()),
        Row::Own(row) => {
            let listed = s
                .data
                .cloud_catalog
                .packages
                .iter()
                .flatten()
                .filter(|_| *at == AccessAt::Here)
                .find(|package| package.name == row.ability)
                .map(|package| package.summary.trim())
                .filter(|summary| !summary.is_empty());
            Some(listed.map_or_else(|| row.may.clone(), str::to_owned))
        }
    }
}

/// The search over the list, while there are rows enough for one. It stands
/// over what scrolls.
pub(super) fn search_field(s: &InWindow, page: &Opened) -> Option<El> {
    let count: usize = groups(s, page).iter().map(|group| group.rows.len()).sum();
    if !words_of::searches(count) {
        return None;
    }
    let window = s.id();
    let list = list_key(Tab::Abilities);
    Some(
        row()
            .w_full()
            .min_w(0.)
            .shrink_by(0.)
            .px(S24)
            .pb(S12)
            .child(ability_draw::search_box(
                s,
                (&page.list.search, words_of::SEARCH),
                [SEARCH.to_owned(), CLEAR.to_owned()],
                list,
                move |s| {
                    let dialog = Shown::quiet(&mut s.windows.get_mut(window).dialog);
                    Some(&mut *page_in_mut(dialog.as_mut()?)?.list.search)
                },
                clear_search,
            )),
    )
}

fn clear_search(s: &mut App, tx: &mut Tx) {
    let typed = opened(s, tx.window_key()).is_some_and(|page| !page.list.search.text.is_empty());
    if typed {
        let dialog = Shown::quiet(&mut s.windows.get_mut(tx.window_key()).dialog);
        if let Some(page) = dialog.as_mut().and_then(page_in_mut) {
            *page.list.search = TextEdit::default();
        }
        crate::ui::focus(tx, SEARCH);
        tx.instant();
    }
}

/// The two headings with their rows, and under them when a change counts.
pub(super) fn sections(s: &InWindow, page: &Opened) -> Vec<El> {
    let typed = page.list.search.text.trim();
    let mut groups = groups(s, page);
    let all: usize = groups.iter().map(|group| group.rows.len()).sum();
    let narrowed = words_of::searches(all) && !typed.is_empty();
    if narrowed {
        for group in &mut groups {
            let at = group.at.clone();
            group.rows.retain(|row| {
                let does = does(s, row, &at).unwrap_or_default();
                words_of::matches(typed, &[row.title(), &does])
            });
        }
        if groups.iter().all(|group| group.rows.is_empty()) {
            return vec![card(s).child(ability_draw::quiet(
                s,
                "details-abilities-nothing",
                words_of::NOTHING_FOUND,
            ))];
        }
    }
    let ink = s.palette.ink_3;
    let counts = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S4)
        .items_start()
        .child(
            el().pt(S2)
                .child(icon(&icons::INFO, S12, ink))
                .a11y_hidden(),
        )
        .child(
            words(
                words_of::ABILITIES_COUNT,
                TEXT.size,
                TEXT.line_height,
                REGULAR,
                ink,
            )
            .grow(1.)
            .shrink(),
        );
    groups
        .into_iter()
        .filter(|group| !narrowed || !group.rows.is_empty())
        .map(|group| section(s, page, group))
        .chain([counts])
        .collect()
}

fn section(s: &InWindow, page: &Opened, group: Group) -> El {
    let key = match group.kind {
        Kind::Service => "persona-config-plugins",
        Kind::Own => "persona-config-abilities",
    };
    let body = match group.instead {
        Some((key, line)) => card(s).child(ability_draw::quiet(s, key, &line)),
        None => rows(s, page, group.rows, group.at),
    };
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(heading(s, &group.heading, group.count.as_deref(), None))
        .child(body)
}

/// One card's rows, each built only as it nears sight. Tab can only land on a
/// row that has been built, so more are than can be seen.
fn rows(s: &InWindow, page: &Opened, rows: Vec<Row>, at: AccessAt) -> El {
    let (window, opening) = (s.id(), page.opening.clone());
    let count = rows.len();
    let rows = Rc::new((rows, at));
    let keys = rows.clone();
    let list = col()
        .key("nearby-rows")
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            DETAILS_LIST_ROW,
            move |_: &App, i| key_of(&keys.1, &keys.0[i].id(), "slice").into(),
            move |s: &App, i| {
                let place = Place {
                    first: i == 0,
                    last: i + 1 == count,
                    end: false,
                    rule: false,
                };
                // The page may lie under a question, which leaves it in sight.
                let page = pages(s, window).find(|page| page.opening == opening);
                let drawn = page.map(|page| {
                    let s = &InWindow::new(s, window);
                    col()
                        .w_full()
                        .min_w(0.)
                        .children((i > 0).then(|| line(s)))
                        .child(draw_row(s, page, &rows.0[i], &rows.1))
                });
                super::draw::card_slice(s, place, 0., None, col().w_full().children(drawn))
            },
        )
        .virtual_overscan(1., 0.75);
    col()
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .radius(RADIUS_PANEL)
        .clip_rounded(RADIUS_PANEL)
        .child(list)
}

/// The words under a row's name, in their ink, and whether they are the way
/// to what is chosen.
struct Under {
    words: Option<String>,
    ink: Color,
    leads: bool,
    outcome: bool,
}

/// A description stays on one line; what happened to the ability can take
/// more room. While the row is open, what went wrong stands below in full.
fn under(s: &App, row: &Row, at: &AccessAt, open: bool) -> Under {
    let p = &s.palette;
    let plain = |words: Option<String>, ink, outcome| Under {
        words,
        ink,
        leads: false,
        outcome,
    };
    if !open && let Some(why) = row.refused() {
        return plain(Some(why.to_owned()), p.danger, true);
    }
    match row {
        Row::Service(service) => {
            if let Some(note) = service.confirm.clone().filter(|_| !open) {
                return plain(Some(note), p.ink_2, true);
            }
        }
        Row::Own(own) => {
            if !open {
                let said = own
                    .unusable
                    .as_ref()
                    .map(|unusable| (unusable.why.to_string(), p.ink_2))
                    .or_else(|| Some((own.unconfirmed.clone()?, p.ink_2)))
                    .or_else(|| Some((own.source.clone()?, p.page_warning)));
                if let Some((words, ink)) = said {
                    return plain(Some(words), ink, true);
                }
            }
            let next = (own.asks.clone().map(|words| (words, p.page_warning)))
                .or_else(|| Some((own.chosen.clone()?, p.ink_2)))
                .or_else(|| Some((own.note.clone()?, p.ink_3)));
            if let Some((words, ink)) = next {
                return Under {
                    words: Some(words),
                    ink,
                    leads: true,
                    outcome: false,
                };
            }
        }
    }
    plain(does(s, row, at), p.ink_3, false)
}

/// The picture a row starts with: a package's own logo where the Catalog has
/// one, and otherwise the sign of what it is.
fn art(s: &InWindow, row: &Row) -> El {
    let (package, sign) = match row {
        Row::Service(row) => (&row.package, &icons::PLUG),
        Row::Own(row) => (&row.ability, sign(&row.ability)),
    };
    crate::panes::catalog::mark::package(s, package, ART).unwrap_or_else(|| glyph(s, sign))
}

/// The sign of one of the computer's own abilities, by the package it comes
/// in; one this app doesn't know stands for the computer.
fn sign(package: &str) -> &'static Icon {
    let name = package.rsplit('/').next().unwrap_or(package);
    let name = name.strip_prefix("ability-").unwrap_or(name);
    [
        ("calendar", &icons::CALENDAR),
        ("mail", &icons::MAIL),
        ("browser", &icons::GLOBE),
        ("contacts", &icons::USERS),
        ("messages", &icons::MESSAGE_SQUARE),
        ("reminders", &icons::CIRCLE_CHECK),
        ("notes", &icons::BOOK_OPEN),
        ("photos", &icons::IMAGE),
        ("files", &icons::FOLDER),
    ]
    .into_iter()
    .find_map(|(known, sign)| name.starts_with(known).then_some(sign))
    .unwrap_or(&icons::MONITOR)
}

fn draw_row(s: &InWindow, page: &Opened, row_of: &Row, at: &AccessAt) -> El {
    let p = &s.palette;
    let id = row_of.id();
    let held = page
        .plugin_retry_face
        .as_ref()
        .filter(|held| id.0 == Kind::Service && id.1 == held.row.package && *at == held.at);
    let old;
    let row_of = if let Some(held) = held {
        old = Row::Service(held.row.clone());
        &old
    } else {
        row_of
    };
    let key = |part: &str| key_of(at, &id, part);
    let limit = super::mail_limit::for_row(s, page, &id.1);
    let (check, checkable) = limit
        .as_ref()
        .map_or_else(|| row_of.check(), |limit| (Check::Off, limit.opens));
    let title_of_row = row_of.title();
    let open = page.list.open.contains(&id);
    let fill = if limit.is_some() {
        p.sheet
    } else if row_of.refused().is_some() {
        p.danger.alpha(0.08)
    } else if row_of.changed() {
        p.picked_wash
    } else {
        p.sheet
    };
    let switch = {
        let (id, drawn) = (id.clone(), at.clone());
        let back = key("check");
        let mail = limit.is_some();
        let description = limit.as_ref().map(|limit| limit.words.clone());
        let switch = crate::ui::kit::switch(
            s,
            title_of_row,
            check == Check::On,
            checkable && held.is_none(),
            move |s, tx| {
                if mail {
                    super::mail_limit::open(s, &id.1, &back, tx);
                } else {
                    match id.0 {
                        Kind::Service => toggle_plugin(s, &id.1, &drawn, tx),
                        Kind::Own => toggle_ability(s, &id.1, &drawn, tx),
                    }
                }
            },
        );
        match description {
            Some(words) => switch.description(words),
            None => switch,
        }
        .key(key("check"))
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .focus_on_press()
        .press_on_return()
    };
    let under = limit.as_ref().map_or_else(
        || under(s, row_of, at, open),
        |limit| Under {
            words: Some(limit.words.clone()),
            ink: p.ink_3,
            outcome: !limit.opens,
            leads: false,
        },
    );
    let repeats_access =
        matches!(row_of, Row::Own(own) if under.words.as_deref() == Some(own.may.as_str()));
    let said = under.words.clone().map(|words| {
        let line = rune::text(words.clone())
            .font(TEXT)
            .color(under.ink)
            .min_w(0.)
            .help(words);
        if under.outcome {
            line.wrap_anywhere().max_lines(3)
        } else {
            line.truncate()
        }
    });
    let text_side = col()
        .key(key(if under.leads { "reads" } else { "words" }))
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(1.)
        .child(if check == Check::Greyed {
            title(s, title_of_row).color(p.ink_3)
        } else {
            title(s, title_of_row)
        })
        .children(said);
    let pressed = {
        let (id, drawn) = (id.clone(), at.clone());
        move |s: &mut App, tx: &mut Tx| turn(s, &id, &drawn, tx)
    };
    let leads = {
        let (id, drawn) = (id.clone(), at.clone());
        move |s: &mut App, tx: &mut Tx| {
            turn(s, &id, &drawn, tx);
            // What is chosen by typing it is typed at once.
            if has_field(s, s.windows.id_of(tx.window_key()), &id) {
                crate::ui::focus_when_shown(tx, typed::first_field_key(&drawn, &id.1));
            }
        }
    };
    let text_side = if under.leads {
        crate::ui::pressable(
            text_side
                .radius(RADIUS_CHIP)
                .role("button")
                .label(ability_rules::change_label(row_of.title()))
                .description(under.words.unwrap_or_default())
                .expanded(open)
                .focusable(true)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer),
            leads,
        )
    } else {
        text_side
    };
    let arrow = crate::ui::pressable(
        row()
            .key(key("more"))
            .size(ARROW_ROOM, ARROW_ROOM)
            .shrink_by(0.)
            .center()
            .radius(RADIUS_CHIP)
            .role("button")
            .label(words_of::more_about(title_of_row))
            .expanded(open)
            .focusable(true)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(
                icon(
                    if open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    ARROW,
                    p.ink_4,
                )
                .a11y_hidden(),
            ),
        pressed,
    );
    // The switch stands at the row's end and before the words in Tab's order,
    // so that Tab goes on from it to what still has to be chosen.
    let head = row()
        .w_full()
        .min_w(0.)
        .min_h(DETAILS_LIST_ROW)
        .shrink_by(0.)
        .px(S16)
        .gap(DETAILS_ROW_GAP)
        .center_y()
        .child(art(s, row_of))
        .child(
            row()
                .w(DETAILS_SWITCH)
                .justify_end()
                .center_y()
                .child(switch)
                .pin(None, Some(0.), Some(S16 + ARROW_ROOM + S6), Some(0.)),
        )
        .child(text_side)
        .child(el().w(DETAILS_SWITCH - S6).shrink_by(0.).a11y_hidden())
        .child(arrow);
    let head = if under.outcome {
        head
    } else {
        head.h(DETAILS_LIST_ROW)
    };
    let head = if limit.is_none() && row_of.changed() {
        marked(s, head, DETAILS_LIST_ROW / 2.)
    } else {
        head
    };
    let help = match row_of {
        Row::Own(own) if limit.is_none() && own.refused.is_some() && *at == AccessAt::Here => {
            super::mail_access::buttons(s, page, &own.ability)
        }
        _ => None,
    };
    let body = open.then(|| {
        col()
            .key(key("opened"))
            .w_full()
            .min_w(0.)
            .pl(INDENT)
            .pr(S16)
            .pb(S16)
            .gap(S4)
            .children(match row_of {
                Row::Service(service) => about_service(
                    s,
                    service,
                    at,
                    held.map(|held| held.wait).unwrap_or_default(),
                ),
                Row::Own(own) if limit.is_none() => about_own(s, page, own, at, repeats_access),
                Row::Own(_) => vec![],
            })
    });
    col()
        .key(key("row"))
        .w_full()
        .min_w(0.)
        .fill(fill)
        .child(head)
        .children(body)
        .children(help.map(|buttons| col().w_full().pl(INDENT).pr(S16).pb(S12).child(buttons)))
}

fn note(line: &str, ink: Color) -> El {
    words(line, TEXT.size, TEXT.line_height, REGULAR, ink).wrap_anywhere()
}

/// What a service does in as many letters has room in its closed row in the
/// narrowest window; an open row repeats only what is longer.
const READ_WHOLE: usize = 60;

/// What the Catalog says of a service that its closed row doesn't show whole.
fn rest(service: &PluginRow) -> Option<&str> {
    let line = service.line.as_deref()?;
    let read = (service.summary.as_deref())
        .filter(|summary| summary.chars().count() <= READ_WHOLE)
        .and_then(|summary| line.strip_prefix(summary));
    Some(read.map_or(line, str::trim)).filter(|rest| !rest.is_empty())
}

/// What an open service says: the rest of what the Catalog says of it, what
/// Save asks for it, why its last call was refused, and the way to it there.
fn about_service(
    s: &InWindow,
    service: &PluginRow,
    at: &AccessAt,
    wait: action::Waiting,
) -> Vec<El> {
    let p = &s.palette;
    let package = service.package.clone();
    let way = service.opens.then(|| {
        crate::ui::pressable(
            action::button(p, words_of::IN_CATALOG, Weight::Plain, Size::Compact, true)
                .key(super::plugin_key(&service.package, "open"))
                .label(plugin_rules::open_label(&service.title))
                .tab_index(BODY_TAB),
            move |s, tx| open_plugin(s, &package, tx),
        )
    });
    // The way to send what was signed once more stands before the way out.
    let again = (service.again).then(|| again_button(s, service, at, wait).tab_index(BODY_TAB));
    let ways = (way.is_some() || again.is_some())
        .then(|| row().pt(S4).gap(S8).children(again).children(way));
    let rest = rest(service);
    let nothing = rest.is_none() && service.confirm.is_none() && service.refused.is_none();
    (rest.map(|line| note(line, p.ink_2)))
        .into_iter()
        .chain(service.confirm.as_deref().map(|line| note(line, p.ink_2)))
        .chain((service.refused.as_deref()).map(|why| {
            ability_draw::refusal(s, plugin_key_at(at, &service.package, "refused"), why)
                .opacity(if wait.busy() { 0.55 } else { 1. })
        }))
        .chain((nothing && ways.is_none()).then(|| note(words_of::NOTHING_MORE, p.ink_3)))
        .chain(ways)
        .collect()
}

/// Try again under why a signed permission wasn't taken, which sends the same
/// one.
fn again_button(s: &App, service: &PluginRow, at: &AccessAt, wait: action::Waiting) -> El {
    let (package, drawn) = (service.package.clone(), at.clone());
    let next = "Sending…";
    let words = wait.words(TRY_AGAIN, next);
    let reserve = action::longer_label(TRY_AGAIN, next, Weight::Plain, Size::Compact);
    let button = if wait.busy() {
        action::waiting_face(
            &s.palette,
            reserve,
            words,
            Weight::Plain,
            Size::Compact,
            240.,
        )
        .0
    } else {
        action::reserved_face(
            &s.palette,
            words,
            reserve,
            Weight::Plain,
            Size::Compact,
            240.,
            true,
        )
        .0
        .focusable(true)
        .keyboard_focus_only()
    };
    let button = button
        .key(plugin_key_at(at, &service.package, plugin_sign::AGAIN))
        .label(format!("{words}, {}", service.title))
        .focus_on_press()
        .press_on_return();
    if wait.busy() {
        return button;
    }
    crate::ui::pressable(button, move |s, tx| {
        plugin_sign::try_again(s, &package, &drawn, tx)
    })
}

pub(super) fn retry_face(
    s: &App,
    page: &Opened,
    package: &str,
    at: &AccessAt,
) -> Option<PluginRow> {
    groups(s, page)
        .into_iter()
        .filter(|group| &group.at == at)
        .flat_map(|group| group.rows)
        .find_map(|row| match row {
            Row::Service(row) if row.package == package && row.again => Some(row),
            _ => None,
        })
}

/// What an open ability says. Switched off, it
/// keeps what it would reach in sight, quiet and out of reach, so that
/// nothing under it moves.
fn about_own(
    s: &InWindow,
    page: &Opened,
    own: &AbilityRow,
    at: &AccessAt,
    repeats_access: bool,
) -> Vec<El> {
    if own.check == Check::Off && own.lists.is_none() {
        let place = ability_place(s, page);
        let (read, _) = ability_read(s, page, place.as_ref());
        let draft = page.abilities_over(place.as_ref().map(|place| &place.at));
        let quiet = ability_rules::quiet(&read, draft, &own.ability);
        if let Some(quiet) = quiet.filter(|quiet| quiet.lists.is_some()) {
            let as_on = AbilityRow {
                lists: quiet.lists,
                changes: quiet.changes,
                ..own.clone()
            };
            return ability_draw::details(s, page, &as_on, at, Look::Quiet, repeats_access);
        }
    }
    ability_draw::details(s, page, own, at, Look::Plain, repeats_access)
}

/// A press on a row's arrow, or on the line that says what is chosen or
/// missing: opens the row in place, or folds it. What is picked in it stays.
fn turn(s: &mut App, id: &Id, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let Some(page) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if !page.list.open.remove(id) {
        page.list.open.insert(id.clone());
        shows_lists(s, id, drawn, tx);
        if id.0 == Kind::Own
            && let Some((agent, list)) = ability_list_at(s, drawn, tx)
            && list
                .iter()
                .any(|a| a.ability == id.1 && a.state == ability_access::State::Granted)
            && s.data.configurations.of(&agent).is_some_and(|held| {
                matches!(
                    held.choices.get(&id.1),
                    None | Some(ability_rules::ChoicesRead::SetupNotAsked)
                )
            })
        {
            super::source::read_choices(&mut s.data, &agent, &id.1);
        }
    }
    tx.instant();
}

/// Has the lists of an ability that is on and open take picks.
pub(super) fn shows_lists(s: &mut App, id: &Id, drawn: &AccessAt, tx: &mut Tx) {
    let open = opened(s, tx.window_key()).is_some_and(|page| page.list.open.contains(id));
    if id.0 == Kind::Own
        && open
        && let Some((_, list)) = ability_list_at(s, drawn, tx)
        && let Some(page) = opened_mut(s, tx.window_key())
    {
        page.abilities.show_lists(&list, &id.1);
    }
}

/// Opens the row `id` and brings it into sight, because Save found something
/// missing or refused there.
pub(super) fn reveal(s: &mut App, here: WindowId, id: &Id, tx: &mut Tx) {
    let Some(page) = opened(s, here) else {
        return;
    };
    let at = match id.0 {
        Kind::Service => plugin_place(s, page).map(|place| place.at),
        Kind::Own => ability_place(s, page).map(|place| place.at),
    };
    let Some(at) = at else {
        return;
    };
    let hidden = !page.list.search.text.is_empty();
    if let Some(page) = opened_mut(s, here) {
        if hidden {
            *page.list.search = TextEdit::default();
        }
        page.list.open.insert(id.clone());
    }
    shows_lists(s, id, &at, tx);
    tx.scroll_key_to(key_of(&at, id, "slice"), S8);
    let focus = if has_field(s, here, id) {
        typed::first_field_key(&at, &id.1)
    } else {
        key_of(&at, id, "more")
    };
    crate::ui::focus_when_shown(tx, focus);
    tx.instant();
}

/// The first row that says why the last Save isn't over with it, services
/// first, as they stand: its call was refused, or an ability that was
/// switched off isn't confirmed to be.
pub(super) fn first_unsettled(s: &App, page: &Opened) -> Option<Id> {
    let unconfirmed = |row: &Row| matches!(row, Row::Own(row) if row.unconfirmed.is_some());
    groups(s, page)
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.refused().is_some() || unconfirmed(row))
        .map(Row::id)
}

/// Whether the open row `id` has a field to type in.
fn has_field(s: &App, here: WindowId, id: &Id) -> bool {
    let Some(page) = opened(s, here) else {
        return false;
    };
    groups(s, page)
        .iter()
        .flat_map(|group| &group.rows)
        .filter(|row| row.id() == *id && page.list.open.contains(id))
        .any(|row| match row {
            Row::Service(_) => false,
            Row::Own(row) => {
                (row.lists.iter().flatten()).any(|list| matches!(list.entry, Some(Entry::Field(_))))
            }
        })
}

/// Escape in the search empties it, and in an open row folds that row, before
/// it means the window.
pub(in crate::dialog) fn escape(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    let Some(page) =
        opened(s, tx.window_key()).filter(|page| page.inside() && page.shows(Tab::Abilities))
    else {
        return false;
    };
    if tx.focused() == Some(SEARCH) && !page.list.search.text.is_empty() {
        clear_search(s, tx);
        return true;
    }
    let ats = [
        plugin_place(s, page).map(|place| place.at),
        ability_place(s, page).map(|place| place.at),
    ];
    let within = page.list.open.iter().find_map(|id| {
        let at = ats[id.0 as usize].as_ref()?;
        tx.focus_within(&key_of(at, id, "row"))
            .then(|| (id.clone(), at.clone()))
    });
    let Some((id, at)) = within else {
        return false;
    };
    turn(s, &id, &at, tx);
    crate::ui::focus(tx, key_of(&at, &id, "more"));
    true
}

/// Add an ability… beside the page's title: abilities come from the Catalog.
/// This computer's installs nothing on another one, so a Fonso there has no
/// such button.
pub(in crate::dialog) fn add_button(s: &App, page: &Opened) -> Option<El> {
    let here = plugin_place(s, page).is_some_and(|place| place.at == AccessAt::Here);
    here.then(|| {
        crate::ui::pressable(
            action::button(
                &s.palette,
                words_of::ADD_ABILITY,
                Weight::Plain,
                Size::Form,
                true,
            )
            .key(ADD)
            .tab_index(BODY_TAB),
            |s, tx| {
                if showing(s, Tab::Abilities, tx) {
                    leave_for_catalog(s, tx);
                }
            },
        )
    })
}

/// Whether the row of the ability `id` is open, for a test.
#[cfg(test)]
pub(super) fn is_open(page: &Opened, id: &str) -> bool {
    page.list.open.contains(&(Kind::Own, id.to_owned()))
}

/// For a picture: the row `id` open, as after a press on its arrow.
pub(super) fn open_for_picture(s: &mut App, window: WindowId, id: Id) {
    if let Some(page) = opened_mut(s, window) {
        page.list.open.insert(id);
    }
}

/// For a picture: `typed` in the search.
pub(super) fn type_for_picture(s: &mut App, window: WindowId, typed: &str) {
    if let Some(page) = opened_mut(s, window) {
        *page.list.search = TextEdit::new(typed);
    }
}
