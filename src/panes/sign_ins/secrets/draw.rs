use std::rc::Rc;

use alfonso_core::sign_ins::secrets::{self as rules, HomeState, Kind};
use alfonso_core::wire::secrets::{Entry, SecretState};
use rune::{Color, El, GrowthSpec, Image, Key, Mods, Tx, col, el, row};

use super::{Page, Question, cancel, driver, form, select, there};
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT, GLOBE, INFO, KEY_ROUND, TERMINAL};
use crate::panes::flows::{line, viewport};
use crate::panes::sign_ins::{
    TITLE, add_button,
    list::command,
    note,
    session::{DISMISSES, ENDS, action, input},
};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::kit::{Choice, choice};
use crate::ui::scale::{GROUP_ABOVE, GROUP_BELOW, QUESTION, RADIUS_CONTROL, S2, S4, S8, S10, S12};
use crate::ui::{REGULAR, SEMIBOLD, hand_if, icon};
use crate::views::Component;

pub(super) const ADD_KEY: &str = "secrets-add";
pub(super) const CONFIRM: &str = "secrets-confirm";
/// The question open on the page: whether to store, take away or delete.
pub(super) const QUESTION_KEY: &str = "secrets-question";
pub(super) const TAB_KEY: &str = "sign-ins-tabs";
const SEARCH: &str = "secrets-search";
const ROW: f32 = 48.;
/// The room between the things that stand beside each other on a row.
const BESIDE: f32 = 9.;
/// A secret's tile, in points: half the side of a website's saved icon
/// ([`alfonso_core::site_icons::PIXELS`]), so the icon is drawn at twice
/// the screen's density.
const TILE: f32 = 27.;

pub(in super::super) fn tabs(s: &App, _: u64, secrets: bool) -> El {
    let items = [Choice::text(TITLE), Choice::text("Secrets")];
    row().min_w(0.).child(
        choice(
            s,
            TAB_KEY.into(),
            TITLE,
            &items,
            usize::from(secrets),
            |s, index, tx| {
                select(s, index == 1, tx);
            },
        )
        .on_key(move |s: &mut App, event, tx| {
            if event.mods != Mods::default() || !matches!(event.key, Key::Left | Key::Right) {
                return false;
            }
            if !tx.key_repeat() {
                select(s, !secrets, tx);
            }
            true
        }),
    )
}

pub(super) fn computer(s: &App) -> &str {
    if s.panes.sign_ins.secrets.preview.is_some()
        && s.panes.sign_ins.secrets.preview != Some(super::scenes::Preview::Reports)
    {
        return "Studio";
    }
    s.data.this_label().unwrap_or("this computer")
}

fn elsewhere<'a>(s: &'a App, member: Option<&str>) -> &'a str {
    if s.panes.sign_ins.secrets.preview.is_some() {
        return "Travel";
    }
    member
        .and_then(|member| super::fleet::computer_name(s, member))
        .unwrap_or("another computer")
}

pub(in super::super) fn draw(s: &crate::state::InWindow, pane: u64) -> El {
    let page = &s.panes.sign_ins.secrets;
    let p = &s.palette;
    let computer = computer(s);
    let held = page.driver.retry.as_ref();
    let deleting = page
        .delete_face
        .as_ref()
        .is_some_and(|face| face.confirmation.is_some());
    let home_retry = held.filter(|retry| retry.home_failed);
    let add = (held.is_none() && page.book.writable()).then(|| {
        add_button(
            s,
            rules::ADD,
            !(page.fills_in() || page.busy || page.waits()),
            form::start,
        )
        .key(ADD_KEY)
    });
    let mut body = super::super::page(s, pane, true, add);
    body = body.children(crate::panes::computers::removal::keys_lines(s));
    if page.preview == Some(super::scenes::Preview::FleetNarrow) {
        // The picture of a narrow pane, drawn in a wide window.
        body = body.max_w(560.);
    }
    if let Some(retry_face) = home_retry {
        return crate::ui::sight::scroller(viewport(pane, viewport_key(pane)))
            .items_center()
            .child(
                body.child(note(s, &retry_face.note).opacity(0.55))
                    .child(retry(s)),
            );
    }
    match &page.book.home {
        HomeState::Looking => {
            body = body.child(note(s, "Finding the computer that keeps the secrets…"))
        }
        HomeState::Elsewhere(member) => {
            let name = elsewhere(s, member.as_deref());
            let title = format!("Fonso secrets are kept on {name}");
            let text =
                format!("Open Secrets on {name}, or on your phone. Nothing here can change them.");
            body = body.child(
                row()
                    .min_w(0.)
                    .gap(S10)
                    .px(S12)
                    .py(11.)
                    .radius(8.)
                    .fill(p.info_wash)
                    .border(1., p.info_rule)
                    .border_layout()
                    .child(icon(&INFO, 15., p.ink_2).a11y_hidden())
                    .child(
                        col()
                            .min_w(0.)
                            .shrink()
                            .gap(S4)
                            .child(line(title, 14., SEMIBOLD, p.ink).wrap_anywhere())
                            .child(note(s, &text)),
                    ),
            );
        }
        HomeState::Failed(error) => {
            body = body.child(note(s, rules::refusal(error))).child(retry(s))
        }
        HomeState::Local(_) => {
            if page.add.is_none()
                && !deleting
                && !matches!(
                    page.question,
                    Some(Question::Delete { .. } | Question::DeleteThere { .. })
                )
                && page.preview != Some(super::scenes::Preview::Delete)
            {
                // A synced secret is not kept on this computer alone.
                let conflicted = page
                    .book
                    .rows
                    .as_ref()
                    .is_some_and(|rows| rows.iter().any(|row| row.sync_conflict.is_some()));
                body = body.child(note(
                    s,
                    &if conflicted {
                        rules::VERSIONS_HINT.to_owned()
                    } else {
                        rules::intro(
                            page.book.fleet().is_some(),
                            s.panes.sign_ins.sync.known(),
                            computer,
                        )
                    },
                ));
            }
            if let Some(face) = &page.delete_face {
                body = body.children(
                    face.previous_note
                        .as_deref()
                        .map(|words| note(s, words).opacity(0.55)),
                );
            } else if page.busy && page.asks_person && page.edit.is_none() {
                body = body.child(note(s, alfonso_core::panes::computer_check::WAITING));
            } else if let Some(notice) = &page.notice {
                body = body.child(note(s, notice));
            }
            if page.book.catching_up() {
                body = body.child(note(s, rules::fleet::CATCHING_UP));
            }
            if let Some(retry_face) = held {
                body = body
                    .child(note(s, &retry_face.note).opacity(0.55))
                    .child(retry(s));
            } else if page.book.list_error.is_some() {
                body = body.child(note(s, &list_refusal(s))).child(retry(s));
            }
            let elsewhere = page.book.lists_there()
                || page.book.has_reports()
                || !page.book.elsewhere("").is_empty();
            if page
                .book
                .rows
                .as_ref()
                .is_some_and(|rows| !rows.is_empty() || elsewhere)
            {
                body = body.child(search(s));
            }
            if let Some(add) = &page.add {
                body = body.child(form::draw(s, add, computer));
            }
            body = body.child(match page.book.rows.as_deref() {
                Some([]) if !elsewhere && !page.book.reports_incomplete() => note(s, rules::EMPTY),
                // There may still be rows or a note about other computers.
                Some([]) => col()
                    .w_full()
                    .min_w(0.)
                    .gap(S12)
                    .child(note(s, rules::EMPTY))
                    .child(inventory(s, pane, &[])),
                Some(rows) => inventory(s, pane, rows),
                None if page.book.list_error.is_none() && held.is_none() => {
                    note(s, &format!("Reading the secrets on {computer}…"))
                }
                None => el(),
            });
        }
    }
    crate::ui::sight::scroller(viewport(pane, viewport_key(pane)))
        .items_center()
        .child(body)
}

pub(super) fn viewport_key(pane: u64) -> String {
    format!("secrets-{pane}")
}

/// Brings the question that just opened into sight, in the window `tx` runs
/// in, and gives its first button the keyboard.
pub(super) fn show_question(s: &App, tx: &mut Tx) {
    let control = match &s.panes.sign_ins.secrets.question {
        Some(Question::DeleteThere { review, .. }) => review.control(),
        Some(Question::RevokeReport(review)) => review.control(),
        _ => CONFIRM.to_owned(),
    };
    crate::ui::focus(tx, &control);
    for (pane, component) in s.shown_panes(tx.window_key()) {
        if component == Component::SignIns {
            crate::ui::sight::show(tx, viewport_key(pane), QUESTION_KEY);
        }
    }
}

pub(super) fn list_refusal(s: &App) -> String {
    if s.panes.sign_ins.secrets.book.rows.is_some() {
        "Couldn’t refresh. Showing the last list.".into()
    } else {
        format!("Couldn’t reach {}.", computer(s))
    }
}

fn retry(s: &App) -> El {
    use crate::ui::action::{longer_label, waiting_face, width};
    let driver = &s.panes.sign_ins.secrets.driver;
    let (rest, waiting) = ("Try again", "Checking…");
    let (weight, size) = (Weight::Plain, Size::Compact);
    let reserve = longer_label(rest, waiting, weight, size);
    let face = if let Some(retry) = &driver.retry {
        waiting_face(
            &s.palette,
            reserve,
            retry.waiting.words(rest, waiting),
            weight,
            size,
            240.,
        )
        .0
        .label(rest)
    } else {
        command(s, rest, weight, size, !driver.is_reading(), driver::retry)
            .w(width(reserve, weight, size, false))
            .focus_on_press()
    };
    face.key("secrets-retry")
}

fn search(s: &App) -> El {
    let page = &s.panes.sign_ins.secrets;
    let field = input(s, &page.search, SEARCH, rules::SEARCH, rules::SEARCH)
        .on_edit(|s: &mut App| &mut s.panes.sign_ins.secrets.search);
    super::super::search::search_row(s, field, "secrets-search-box").children(
        (!page.search.text.is_empty()).then(|| {
            command(
                s,
                "Clear search",
                Weight::Plain,
                Size::Compact,
                true,
                |s: &mut App, tx: &mut Tx| {
                    s.panes.sign_ins.secrets.search = Default::default();
                    crate::ui::focus(tx, SEARCH);
                },
            )
            .key("secrets-clear-search")
        }),
    )
}

enum Row {
    ReportsIncomplete {
        standalone: bool,
    },
    ReportHeading {
        computer: String,
        heading: String,
        waiting: Option<String>,
    },
    Report {
        first: bool,
        row: Box<rules::fleet::ReportRow>,
        last: bool,
    },
    Group(Kind),
    Item {
        name: String,
        first: bool,
        last: bool,
    },
    /// The heading over the sudo passwords of the computer `computer`.
    Owner {
        computer: String,
        heading: String,
    },
    There {
        computer: String,
        name: String,
        owner: Rc<rules::there::Owner>,
        first: bool,
        last: bool,
    },
    /// The heading over the secrets only other computers hold.
    Elsewhere,
    Away {
        name: String,
        first: bool,
        last: bool,
    },
}

fn inventory(s: &crate::state::InWindow, pane: u64, entries: &[Entry]) -> El {
    let window = s.id();
    let page = &s.panes.sign_ins.secrets;
    let groups = rules::groups(entries, &page.search.text);
    let away = page.book.elsewhere(&page.search.text);
    let there = page
        .book
        .there(&page.search.text, &|computer| there::owner(s, computer));
    let reports = super::reported::groups(s);
    let incomplete = page.book.reports_incomplete();
    if groups.is_empty() && there.is_empty() && away.is_empty() && reports.is_empty() && !incomplete
    {
        return note(
            s,
            &format!("No secrets match “{}”", page.search.text.trim()),
        );
    }
    // Builders run during layout. Register what may change the opened row's words.
    let _ = (
        s.fleet_model().now,
        &*s.data.this_computer,
        &*s.data.computers,
        &*s.data.local_vault,
        &*s.data.module_names,
    );
    let away_rows = {
        let len = away.len();
        (len > 0)
            .then_some(Row::Elsewhere)
            .into_iter()
            .chain(
                away.into_iter()
                    .enumerate()
                    .map(move |(i, name)| Row::Away {
                        name,
                        first: i == 0,
                        last: i + 1 == len,
                    }),
            )
    };
    let there_rows = there.into_iter().flat_map(|group| {
        let len = group.passwords.len();
        let computer = group.computer.to_owned();
        let heading = Row::Owner {
            computer: computer.clone(),
            heading: group.owner.heading(),
        };
        let owner = Rc::new(group.owner);
        std::iter::once(heading).chain(group.passwords.into_iter().enumerate().map(
            move |(i, password)| Row::There {
                computer: computer.clone(),
                name: password.name.clone(),
                owner: Rc::clone(&owner),
                first: i == 0,
                last: i + 1 == len,
            },
        ))
    });
    let report_status = incomplete.then_some(Row::ReportsIncomplete {
        standalone: reports.is_empty(),
    });
    let report_rows = reports.into_iter().flat_map(|(computer, heading, group)| {
        let len = group.len();
        let title = Row::ReportHeading {
            computer,
            heading,
            waiting: rules::fleet::waiting_note(&group),
        };
        std::iter::once(title).chain(group.into_iter().enumerate().map(move |(index, row)| {
            Row::Report {
                first: index == 0,
                row: Box::new(row),
                last: index + 1 == len,
            }
        }))
    });
    let rows = Rc::new(
        groups
            .into_iter()
            .flat_map(|(kind, entries)| {
                let len = entries.len();
                std::iter::once(Row::Group(kind)).chain(entries.into_iter().enumerate().map(
                    move |(i, entry)| Row::Item {
                        name: entry.name.clone(),
                        first: i == 0,
                        last: i + 1 == len,
                    },
                ))
            })
            .chain(there_rows)
            .chain(away_rows)
            .chain(report_status)
            .chain(report_rows)
            .collect::<Vec<_>>(),
    );
    let keys = Rc::clone(&rows);
    col()
        .key(format!("secrets-{pane}-inventory"))
        .role("list")
        .label("Secrets")
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            ROW,
            move |_: &App, i| match &keys[i] {
                Row::Group(kind) => format!("secrets-{pane}-group-{kind:?}").into(),
                Row::Item { name, .. } => format!("secrets-{pane}-row-{name}").into(),
                Row::Owner { computer, .. } => format!("secrets-{pane}-group-{computer}").into(),
                Row::There { computer, name, .. } => {
                    format!("secrets-{pane}-there-{}", there::id(computer, name)).into()
                }
                Row::Elsewhere => format!("secrets-{pane}-group-elsewhere").into(),
                Row::ReportsIncomplete { .. } => {
                    format!("secrets-{pane}-reports-incomplete").into()
                }
                Row::ReportHeading { computer, .. } => {
                    format!("secrets-{pane}-reports-{computer}").into()
                }
                Row::Report { row, .. } => {
                    format!("secrets-{pane}-report-{}", row.report.reference()).into()
                }
                Row::Away { name, .. } => format!("secrets-{pane}-away-{name}").into(),
            },
            move |s: &App, i| match &rows[i] {
                Row::Group(kind) => group_heading(s, rules::group(*kind), i),
                Row::Owner { heading, .. } => group_heading(s, heading, i).wrap_anywhere(),
                Row::There {
                    computer,
                    name,
                    owner,
                    first,
                    last,
                } => there::card(s, window, pane, (computer, name), owner, [*first, *last]),
                Row::Elsewhere => group_heading(s, rules::fleet::ONLY_ELSEWHERE, i),
                Row::ReportsIncomplete { standalone } => col()
                    .min_w(0.)
                    .w_full()
                    .children(
                        standalone.then(|| group_heading(s, rules::fleet::REPORTS_HEADING, i)),
                    )
                    .child(note(s, rules::fleet::REPORTS_INCOMPLETE))
                    .pt(if !standalone && i > 0 {
                        GROUP_ABOVE
                    } else {
                        0.
                    }),
                Row::ReportHeading {
                    heading, waiting, ..
                } => col()
                    .min_w(0.)
                    .w_full()
                    .child(group_heading(s, heading, i).wrap_anywhere())
                    .child(note(s, rules::fleet::REPORT_NOTE))
                    .children(waiting.as_deref().map(|words| note(s, words)))
                    .pb(S8),
                Row::Report { first, row, last } => {
                    super::reported::row(s, window, pane, row, *first, *last)
                }
                Row::Away { name, first, last } => away_card(s, pane, name, *first, *last),
                Row::Item { name, first, last } => s
                    .panes
                    .sign_ins
                    .secrets
                    .book
                    .entry(name)
                    .map_or_else(el, |entry| card(s, window, pane, entry, *first, *last)),
            },
        )
        .virtual_overscan(0.5, 0.25)
}

/// A group's heading, row `i` of the list.
fn group_heading(s: &App, words: &str, i: usize) -> El {
    line(words, 11., SEMIBOLD, s.palette.ink_3)
        .role("heading")
        // Clear of the cards above and of the first card under it, whose
        // edge and fill would otherwise sit against its words.
        .pt(if i == 0 { 0. } else { GROUP_ABOVE })
        .pb(GROUP_BELOW)
}

/// A secret only other computers hold: its name alone, opening onto their
/// copies. It has no kind, no use and no Delete here.
fn away_card(s: &App, pane: u64, name: &str, first: bool, last: bool) -> El {
    let page = &s.panes.sign_ins.secrets;
    let opened = page.opened.as_deref() == Some(name);
    let disclose = disclose_row(s, pane, name, name.to_owned(), opened)
        .child(title(s, name).shrink())
        .on_press(toggle(name));
    list_item(s, name, first, last)
        .child(disclose)
        .children(opened.then(|| super::fleet::away(s, pane, name)))
}

/// A secret's card in the list, first and last of its group or not, with
/// the rule above it that parts it from the card before. `spoken` is its name for
/// a screen reader.
pub(super) fn list_item(s: &App, spoken: &str, first: bool, last: bool) -> El {
    let p = &s.palette;
    let corner = |yes| if yes { 10. } else { 0. };
    col()
        .role("listitem")
        .label(spoken)
        .min_w(0.)
        .w_full()
        .fill(p.sheet)
        .corners([corner(first), corner(first), corner(last), corner(last)])
        .children((!first).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
}

/// The button that opens or closes the secret `name`'s card, with its
/// arrow; the caller adds its words and its press.
pub(super) fn disclose_row(s: &App, pane: u64, name: &str, label: String, opened: bool) -> El {
    let enabled = can_disclose(&s.panes.sign_ins.secrets);
    row()
        .key(format!("secrets-{pane}-disclose-{name}"))
        .role("button")
        .label(label)
        .expanded(opened)
        .focusable(true)
        .disabled(!enabled)
        .cursor(hand_if(enabled))
        .min_w(0.)
        .gap(BESIDE)
        .center_y()
        .min_h(ROW - 1.)
        .px(S12)
        .py(S4)
        .radius(5.)
        .hover_fill(s.palette.sheet_2)
        .child(chevron(s, opened))
}

/// A secret's name on its card.
pub(super) fn title(s: &App, name: &str) -> El {
    line(name, 14., SEMIBOLD, s.palette.ink)
        .min_w(0.)
        .truncate()
}

fn chevron(s: &App, opened: bool) -> El {
    icon(
        if opened {
            &CHEVRON_DOWN
        } else {
            &CHEVRON_RIGHT
        },
        13.,
        s.palette.ink_3,
    )
    .a11y_hidden()
}

/// A secret row's press: it opens the row, or closes it when open.
pub(super) fn toggle(name: &str) -> impl Fn(&mut App, &mut Tx) + 'static {
    let name = name.to_owned();
    move |s: &mut App, _: &mut Tx| {
        let page = &mut s.panes.sign_ins.secrets;
        if !can_disclose(page) {
            return;
        }
        page.opened = (page.opened.as_deref() != Some(&name)).then(|| name.clone());
        page.question = None;
    }
}

/// A secret's tile: the website's own icon (`site`) filling it when one is
/// saved, otherwise the glyph of its kind. `mark` is the dot of its state.
pub(super) fn tile(s: &App, kind: Kind, mark: Option<Color>, site: Option<Image>) -> El {
    let glyph = match kind {
        Kind::AgentApiKey => &KEY_ROUND,
        Kind::SiteLogin => &GLOBE,
        Kind::LocalProgram => &TERMINAL,
        Kind::Unknown => &INFO,
    };
    let p = &s.palette;
    let face = match site {
        Some(site) => el()
            .size(TILE, TILE)
            .radius(RADIUS_CONTROL)
            .pixels(site.pixels()),
        None => icon(glyph, 16., p.ink_2),
    };
    el().size(TILE, TILE)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet_3)
        .center()
        .a11y_hidden()
        .child(face)
        .children(mark.map(|mark| {
            el().absolute(19., 19.)
                .size(10., 10.)
                .radius(5.)
                .fill(mark)
                .border(1., p.sheet)
                .border_layout()
        }))
}

fn can_disclose(page: &Page) -> bool {
    !page.busy && page.edit.is_none() && !matches!(page.question, Some(Question::Store(_)))
}

/// What stands under the secret's name on its row, if the vault says anything
/// of it that does.
fn state_line(s: &App, entry: &Entry) -> Option<rules::StateLine> {
    let old = rules::state_line(entry, &|member| {
        super::fleet::computer_name(s, member).map(str::to_owned)
    });
    if let Some(words) = super::edit::sync_line(s, entry) {
        Some(rules::StateLine {
            words,
            warns: entry.edit.awaits.is_some(),
        })
    } else {
        old
    }
}

/// Whether the row says itself why the secret can't be used.
pub(super) fn warned(s: &App, entry: &Entry) -> bool {
    state_line(s, entry).is_some_and(|line| line.warns)
}

fn card(
    s: &App,
    window: crate::state::WindowId,
    pane: u64,
    entry: &Entry,
    first: bool,
    last: bool,
) -> El {
    let p = &s.palette;
    let name = entry.name.clone();
    let page = &s.panes.sign_ins.secrets;
    let opened = page.opened.as_deref() == Some(&name);
    let destination = rules::destinations(entry);
    let who = page.book.summary(entry, s.fleet_model().now);
    let no_access = who
        .as_deref()
        .filter(|words| matches!(*words, rules::NONE_LISTED | rules::NONE_LISTED_HERE));
    let show_destination = !(opened && destination.starts_with("Used on "));
    let corrupt = entry.state == SecretState::Corrupt;
    // A narrow row stacks its words, so none of them gives way in height.
    let narrow = super::fleet::narrow(s, pane);
    let quiet_summary = opened
        && narrow
        && no_access == Some(rules::NONE_LISTED_HERE)
        && page
            .book
            .own_grants(entry)
            .is_some_and(|grants| !grants.is_empty());
    let summary = who
        .as_deref()
        .filter(|_| no_access.is_none() || quiet_summary)
        .map(|who| {
            let summary =
                line(who, 12.5, REGULAR, if corrupt { p.danger } else { p.ink_3 }).min_w(0.);
            let summary = if narrow { summary } else { summary.shrink() };
            if quiet_summary {
                summary.max_w(320.).truncate().opacity(0.).a11y_hidden()
            } else if corrupt {
                summary.max_w(430.).wrap_anywhere()
            } else {
                summary.max_w(320.).truncate()
            }
        });
    let state = state_line(s, entry);
    let mark = match entry.state {
        // Its row says in amber what to do.
        _ if state.as_ref().is_some_and(|state| state.warns) => p.ask_mark,
        SecretState::Active => p.ok,
        SecretState::Corrupt => p.danger,
        SecretState::Unknown => p.ink_4,
    };
    // A name whose computers saved different values says how many, with the
    // button that opens the choice, between its words and who may use it.
    let versions = entry.sync_conflict.as_ref().map(|conflict| {
        let key = versions_key(pane, &name);
        let name = name.clone();
        super::super::versions::row_controls(
            s,
            conflict.candidates.len(),
            &name.clone(),
            key.clone(),
            move |s: &mut App, tx: &mut Tx| {
                let name = name.clone();
                super::super::versions::open(
                    s,
                    super::super::versions::Book::Secrets,
                    key.clone(),
                    tx,
                    move |s| s.panes.sign_ins.secrets.book.open_versions(&name),
                );
            },
        )
    });
    let (summary, after) = if versions.is_some() {
        (None, summary)
    } else {
        (summary, None)
    };
    let label = [
        Some(name.as_str()),
        show_destination.then_some(destination.as_str()),
        who.as_deref().filter(|_| !opened || no_access.is_none()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let label = match &state {
        Some(state) => format!("{label}, {}", state.words),
        None => label,
    };
    // A password that only another computer can use isn't kept here by choice.
    let kept = entry.this_computer_only && rules::may_share(entry);
    let label = if kept {
        format!(
            "{label}, {}",
            alfonso_core::sign_ins::this_computer_only::MARK
        )
    } else {
        label
    };
    // A secret kept on this computer alone says so before who may use it.
    let kept = kept.then(|| crate::panes::sign_ins::this_computer_only::mark(s));
    let title = title(s, &name);
    let detail =
        opened.then(|| super::detail::draw(s, window, pane, entry, &destination, no_access));
    let destination = show_destination.then(|| {
        line(&destination, 12.5, REGULAR, p.ink_3)
            .min_w(0.)
            .truncate()
    });
    let wide_destination =
        |destination: Option<El>| destination.unwrap_or_else(row).grow(1.).shrink();
    // The website's own icon, once saved; asking for it names the website
    // for the poll to read or download.
    let site =
        rules::website(entry).and_then(|website| crate::source::site_icons::picture(s, &website));
    let site_key = site
        .is_some()
        .then(|| format!("secrets-{pane}-site-icon-{name}"));
    let tile = tile(s, entry.kind, Some(mark), site);
    let tile = match site_key {
        Some(key) => tile.key(key),
        None => tile,
    };
    let state = state.map(|state| {
        let ink = if state.warns { p.ask_ink } else { p.ink_3 };
        rune::text(state.words)
            .font(QUESTION)
            .color(ink)
            .min_w(0.)
            .wrap_anywhere()
    });
    let disclose = disclose_row(s, pane, &name, label.clone(), opened).child(tile);
    // A narrow row stacks its name, its use and who may use it.
    let disclose = if narrow {
        disclose.child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(title)
                .children(destination)
                .children(kept)
                .children(summary)
                .children(state),
        )
    } else if let Some(state) = state {
        disclose.child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(BESIDE)
                        .center_y()
                        .child(title.shrink())
                        .child(wide_destination(destination))
                        .children(kept)
                        .children(summary),
                )
                .child(state),
        )
    } else {
        disclose
            .child(title.shrink())
            .child(wide_destination(destination))
            .children(kept)
            .children(summary)
    }
    .on_press(toggle(&name));
    let head = match versions {
        // A narrow row puts the choice under its words.
        Some(versions) if narrow => col().min_w(0.).gap(S4).pb(S4).child(disclose).child(
            row()
                .min_w(0.)
                .center_y()
                .gap(S12)
                .px(S12)
                .child(versions)
                .children(after),
        ),
        // The choice stands beside the row's button, never inside it.
        Some(versions) => row()
            .min_w(0.)
            .center_y()
            .gap(S12)
            .pr(S12)
            .child(disclose.grow(1.).shrink())
            .child(versions)
            .children(after),
        None => disclose,
    };
    list_item(s, &label, first, last)
        .child(head)
        .children(
            page.mark_refused
                .as_ref()
                .filter(|(refused, _)| *refused == name)
                .map(|(_, words)| {
                    crate::panes::sign_ins::this_computer_only::refusal(s, words)
                        .key(format!("secrets-{pane}-refused-{name}"))
                }),
        )
        .children(detail)
}

/// The button that opens the choice of the secret `name`'s values.
pub(super) fn versions_key(pane: u64, name: &str) -> String {
    format!("secrets-{pane}-versions-{name}")
}

pub(super) fn confirm_panel(
    s: &App,
    title: &str,
    detail: Option<&str>,
    label: &str,
    destructive: bool,
    complete: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let control = if destructive {
        command(s, label, Weight::Danger, Size::Form, true, complete).key(CONFIRM)
    } else {
        action(s, label, CONFIRM, ENDS, Some("Return"), false, complete)
    };
    question_panel(s, title, detail, control)
}

pub(super) fn question_panel(s: &App, title: &str, detail: Option<&str>, control: El) -> El {
    question_feedback(s, title, detail, control, Default::default())
}

pub(super) fn question_feedback(
    s: &App,
    title: &str,
    detail: Option<&str>,
    control: El,
    waiting: crate::ui::action::Waiting,
) -> El {
    let p = &s.palette;
    let opacity = if waiting.busy() { 0.55 } else { 1. };
    col()
        .key(QUESTION_KEY)
        .min_w(0.)
        .w_full()
        .gap(S8)
        .px(S12)
        .py(S10)
        .radius(8.)
        .fill(p.sheet_2)
        .child(
            line(title, 13., SEMIBOLD, p.ink)
                .wrap_anywhere()
                .opacity(opacity),
        )
        .children(detail.map(|sentence| note(s, sentence).opacity(opacity)))
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .flex_wrap()
                .center_y()
                .child(control)
                .child(action(
                    s,
                    "Cancel",
                    "secrets-cancel-question",
                    DISMISSES,
                    Some("Esc"),
                    waiting.busy(),
                    cancel,
                )),
        )
}
