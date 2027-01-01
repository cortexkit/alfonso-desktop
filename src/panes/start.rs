//! The start page: what stands beside the rail in place of the views Focus,
//! Chats and Fleet while the person has no active Fonso. Core says when it
//! shows and in which words (`alfonso_core::panes::start`); what it reads is
//! in `crate::source::start`.
//!
//! It is one column in the middle of the room. Its buttons only open what
//! there is already: the Add dialog of Sign-ins & keys at one provider, New
//! Fonso at its last step with the answers filled in, and the places its quiet
//! links name. Nothing is sent from here, so no press here passes the input
//! gate; those dialogs' own presses do.

use alfonso_core::panes::computers::desktop::Joining;
use alfonso_core::panes::start::{
    self as rules, First, Later, Others, Page, Plan, PlanState, Ready, Registry,
};
use alfonso_core::sign_ins::{Tile, add_tile, row_tile};
use alfonso_core::views::PageInfo as _;
use rune::{Align, El, FileDialogOptions, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx};
use rune::{col, el, row, text};

use super::commands::new_alfonso as steps;
use super::sign_ins;
use crate::dialog::hire;
use crate::icons::{CHECK, PLUG, PLUS};
use crate::shell::VIEW_INSET;
use crate::shown::ShownBy;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    BODY, HEADING, PAGE, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16, S24, TEXT,
    TITLE, pill,
};
use crate::ui::{app_icon, icon, pressable};

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

pub(crate) const PAGE_KEY: &str = "start-page";
/// Add…, the button for any other provider or a key.
pub(crate) const ADD: &str = "start-add";
/// One of step 1's rows, its tile and the mark in it.
const ROW: f32 = 44.;
const TILE: f32 = 24.;
const LOGO: f32 = 17.;
const GLYPH: f32 = 15.;
/// How much sooner an account's words give way than the provider's name.
const GIVES_WAY: f32 = 10_000.;
/// The most letters of a row's state that always show whole.
const WHOLE: usize = 24;
/// The disc a step's number stands in.
const NUMBER: f32 = 20.;
/// The room the vault's lines take before they are read: three sign-ins and
/// the line for any other, so nothing moves when they come.
const ROWS: f32 = 4. * ROW;

/// The key of the button on step 1's row `id`.
pub(crate) fn plan_key(id: &str) -> String {
    format!("start-plan-{id}")
}

/// The key of one of step 2's two cards.
pub(crate) fn first_key(which: First) -> &'static str {
    match which {
        First::Assistant => "start-assistant",
        First::Partner => "start-partner",
    }
}

/// The key of one of the quiet links.
pub(crate) fn later_key(link: Later) -> &'static str {
    match link {
        Later::Archive => "start-open-archive",
        Later::Phone => "start-add-phone",
        Later::Backup => "start-backup",
        Later::Account => "start-account",
        Later::OldChats => "start-old-chats",
    }
}

/* ------------------------------------------------------- when it shows */

/// What the account says of the other computers connected to this one.
fn others(s: &App) -> Others {
    if !s.panes.computers.account.settled() {
        return Others::Unread;
    }
    let ready = s.data.links.ready_computers();
    if s.data.links.paired_computers().is_subset(&ready) {
        Others::Answer
    } else {
        Others::Silent
    }
}

/// Whether the page stands in the window `which`, and as which: only in place
/// of a page of the title bar, never of a place such as the Catalog.
pub(crate) fn shows(s: &App, which: impl Which) -> Option<Page> {
    if !s.view_of(which).is_page() || *s.windows.get(which).archive_opened || s.covered(which) {
        return None;
    }
    // The status bar asks too, and isn't built again whenever some Fonso's
    // place is read: `crate::source::start::poll` marks this page's own cell
    // as changed when the last active one is archived or one comes back.
    rules::page(
        s.fleet_model().source,
        &s.data.link,
        &s.data.fleet,
        others(s),
        |agent| ShownBy::peek(&s.data.places).by_agent.get(agent),
        s.data.start.hired.as_deref(),
    )
}

/// Whether some window on screen shows the page, which then reads what it
/// lists.
pub(crate) fn in_sight(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        let own = s.windows.get(window);
        (own.on_screen || own.gate.looks_only()) && shows(s, window).is_some()
    })
}

/* ------------------------------------------------------------ its state */

/// Whether a plan is connected, none while the vault's list isn't read.
fn plan(s: &App) -> Option<bool> {
    rules::has_plan(s.panes.sign_ins.vault.rows())
}

/// Step 1's lines, or why there are none: in words, and whether that is a
/// failure.
fn plans(s: &App) -> Result<Vec<Plan>, (String, bool)> {
    let vault = &s.panes.sign_ins.vault;
    match (vault.providers(), vault.rows()) {
        (Some(providers), Some(rows)) => Ok(rules::plans(providers, rows)),
        (providers, _) => {
            let failure = match providers {
                None => vault.providers_failure().or(vault.list_failure()),
                Some(_) => vault.list_failure(),
            };
            Err(failure.map_or_else(
                || (rules::READING_VAULT.into(), false),
                |why| (why.into(), true),
            ))
        }
    }
}

fn ready(s: &App) -> Ready {
    let held = &s.data.projects;
    let registry = match (&held.registry, held.failed) {
        (Some(_), _) => Registry::Read,
        (None, true) => Registry::Unread,
        (None, false) => Registry::Reading,
    };
    rules::ready(&s.data.start.models(), plan(s), registry)
}

/// Whether this computer or this app is in an account, or on its way into one.
fn in_account(s: &App) -> bool {
    let account = &s.panes.computers.account;
    account.computer_has_account()
        || matches!(
            account.joining(None),
            Some(
                Joining::Approving { .. }
                    | Joining::Unproven(_)
                    | Joining::Installing
                    | Joining::Joined { .. }
            )
        )
}

fn links(s: &App, page: Page) -> Vec<Later> {
    rules::later(page, in_account(s), crate::dialog::import049::offered(s))
}

/// The page's buttons in reading order, and the first that is still to do:
/// connecting a plan, or else making a Fonso once that can be done.
fn buttons(s: &App, page: Page, which: impl crate::state::Which) -> (Vec<String>, usize) {
    let mut keys = Vec::new();
    if rules::asks_for_account(page, in_account(s)) {
        keys.push(later_key(Later::Account).to_owned());
    }
    let steps = keys.len();
    let ready = ready(s).on() || s.windows.get(which).hire_away.is_some();
    if page.connects(plan(s))
        && let Ok(plans) = plans(s)
    {
        keys.extend(
            plans
                .iter()
                .filter(|plan| !matches!(plan.state, PlanState::Done(_)))
                .map(|plan| plan_key(&plan.id)),
        );
        keys.push(ADD.into());
    }
    let first = if ready { keys.len() } else { steps };
    if ready {
        keys.extend(First::ALL.map(|which| first_key(which).to_owned()));
    }
    keys.extend(links(s, page).into_iter().map(|l| later_key(l).to_owned()));
    (keys, first)
}

/// Tab from nowhere goes to the first thing still to do. From one of the
/// page's buttons, and from the rest of the window, it goes on as the buttons
/// stand.
pub(crate) fn tab_key(s: &App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Tab || ev.mods != Mods::default() || tx.focused().is_some() {
        return false;
    }
    let Some(page) = shows(s, tx.window_key()) else {
        return false;
    };
    let (keys, first) = buttons(s, page, tx.window_key());
    let Some(key) = keys.get(first) else {
        return false;
    };
    tx.scroll_into_view(key.clone());
    crate::ui::focus(tx, key.clone());
    true
}

/* -------------------------------------------------------------- presses */

fn press_first(s: &mut App, which: First, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).dialog.is_some() {
        return;
    }
    if hire::resume(s, tx) || !ready(s).on() {
        return;
    }
    let Some(list) = s.data.projects.registry.as_ref() else {
        return;
    };
    match which {
        First::Assistant => {
            let place = rules::assistant_place(list, &s.data.fleet);
            open(s, window, which, place, tx);
        }
        First::Partner => choose_folder(s, window, tx),
    }
}

/// The folder a project partner works in comes first: the system's picker,
/// whose answer only fills New Fonso. A window a script drives opens none.
fn choose_folder(s: &mut App, window: WindowId, tx: &mut Tx) {
    if s.windows.get(window).gate.looks_only() {
        return;
    }
    if s.windows.get(window).start_picker_problem.is_some() {
        *s.windows.get_mut(window).start_picker_problem = None;
    }
    let view = s.view_of(window).id.clone();
    tx.open_folder(
        FileDialogOptions {
            title: alfonso_core::panes::new_alfonso::PICKER_TITLE.into(),
            ..Default::default()
        },
        // The picker answers in a later frame: its folder counts only while
        // the page that asked still stands there.
        move |s: &mut App, result, tx| {
            let result = super::projects::picked_path(result);
            if !s.windows.has(window)
                || s.view_of(window).id != view
                || shows(s, window).is_none()
                || !ready(s).on()
            {
                return;
            }
            let folder = match result {
                Ok(Some(folder)) => folder,
                Ok(None) => return,
                Err(words) => {
                    *s.windows.get_mut(window).start_picker_problem = Some(words);
                    return;
                }
            };
            let Some(space) = s.data.projects.registry.as_ref().map(rules::partner_space) else {
                return;
            };
            let spot = steps::folder_spot(folder);
            open(s, window, First::Partner, (space, spot), tx);
        },
    );
}

/// Opens New Fonso at its last step, with everything `which` stands for
/// filled in.
fn open(
    s: &mut App,
    window: WindowId,
    which: First,
    place: (
        alfonso_core::panes::new_alfonso::Space,
        alfonso_core::panes::new_alfonso::Spot,
    ),
    tx: &mut Tx,
) {
    let Ready::On(harness) = ready(s) else {
        return;
    };
    let taken: Vec<&str> = s
        .data
        .fleet
        .agents
        .values()
        .map(|agent| agent.display_name.as_str())
        .collect();
    let answers = hire::Answers {
        persona: which.persona(),
        harness,
        models: s.data.start.choices(harness),
        name: (which == First::Assistant).then(|| rules::assistant_name(&taken)),
        avatar: s.data.start.faces.avatar(which).cloned(),
    };
    steps::begin_at_hire(s, window, place, answers, tx);
}

fn press_later(s: &mut App, link: Later, tx: &mut Tx) {
    match link {
        Later::Archive => open_archive(s, tx),
        Later::Phone => s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx),
        Later::Backup => s.open_view_keyed(alfonso_core::panes::backup::TITLE, tx),
        Later::Account => {
            // The numbered sign-in actions belong to the Computers pane.
            super::computers::open_list(s, tx);
            // The ways to sign in stand open there; nothing is asked of the
            // account service before one of them is pressed.
            if matches!(
                s.panes.computers.account.joining(None),
                Some(Joining::NotJoined { .. } | Joining::Failed(_))
            ) {
                s.panes.computers.account.choose();
            }
        }
        Later::OldChats => crate::dialog::import049::open(s, tx),
    }
}

/// Archived Fonsos are Fleet's last cards, so the link shows Fleet itself in
/// this window, until it shows another page.
fn open_archive(s: &mut App, tx: &mut Tx) {
    let fleet = s
        .views()
        .iter()
        .find(|view| view.is_page() && view.template_name() == "Fleet")
        .map(|view| view.id.clone());
    match fleet {
        Some(id) => s.open_view(&id, tx),
        None => crate::pages::add(s, "Fleet", tx),
    }
    if s.view_of(tx.window_key()).template_name() == "Fleet" {
        *s.windows.get_mut(tx.window_key()).archive_opened = true;
        tx.instant();
    }
}

/// The Fonso hired from the page opens in Focus, whichever view the page
/// stood in place of, with the keyboard in its message box.
pub(crate) fn show_first(s: &mut App, agent: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.view_of(window).template_name() != "Focus" {
        let focus = s
            .views()
            .iter()
            .find(|view| view.is_page() && view.template_name() == "Focus")
            .map(|view| view.id.clone());
        if let Some(focus) = focus {
            s.open_view(&focus, tx);
        }
    }
    s.show_alfonso(agent, tx);
    // The group picked for the Fonso shows it only once the list of Fonsos
    // names it. The keyboard waits for its box until then.
    let root = &s.view_of(window).root;
    let chat = s
        .focused_group_of(window)
        .into_iter()
        .flat_map(|group| root.group_panes(group))
        .find(|(_, component)| *component == crate::views::Component::Chat)
        .map(|(pane, _)| pane);
    if let Some(pane) = chat {
        let key = crate::chat::moved_away::keyboard_key(s, pane, agent);
        crate::ui::focus_when_shown(tx, key);
    }
}

/* ----------------------------------------------------------------- draw */

/// The page in the room beside the rail, when it stands in this window.
pub(crate) fn view(s: &InWindow) -> Option<El> {
    let page = shows(s, s.id())?;
    // No pane is drawn, so none wants a picture read.
    crate::chat::files::keep_drawn(s, s.id(), None);
    let p = &s.palette;
    let connects = page.connects(plan(s));
    let column = col()
        .w_full()
        .max_w(rules::WIDTH + 2. * S16)
        .px(S16)
        .py(S24)
        .gap(S24)
        .child(head(s, page))
        .children(connects.then(|| connect(s)))
        .child(make(s, page, connects))
        .child(later(s, page));
    Some(
        el().key("view")
            .grow(1.)
            .shrink()
            .h_full()
            .min_w(0.)
            .pr(VIEW_INSET)
            .child(
                col()
                    .key(PAGE_KEY)
                    .role("group")
                    .label(page.title())
                    .w_full()
                    .h_full()
                    .radius(crate::ui::scale::RADIUS_PANEL)
                    .fill(p.sheet)
                    .border(1., p.rule)
                    .border_layout()
                    .scroll(ScrollSpec::default())
                    .items_center()
                    // The room over and under the column shares what is left,
                    // so a short page stands in the middle and a longer one
                    // starts at the top and scrolls.
                    .child(el().grow(1.))
                    .child(column.shrink_by(0.))
                    .child(el().grow(1.)),
            ),
    )
}

fn head(s: &App, page: Page) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .items_center()
        .gap(S4)
        .child(app_icon::page())
        .child(
            text(page.title())
                .font(PAGE)
                .color(p.ink)
                .role("heading")
                .pt(S8)
                .align(Align::Center),
        )
        .child(
            text(page.line())
                .font(BODY)
                .color(p.ink_2)
                .w_full()
                .align(Align::Center)
                .wrap(),
        )
        .children(rules::asks_for_account(page, in_account(s)).then(|| {
            row()
                .w_full()
                .flex_wrap()
                .justify_center()
                .center_y()
                .child(text(rules::HAVE_FONSOS).font(BODY).color(p.ink_2))
                .child(link(s, Later::Account, rules::JOIN_ACCOUNT, BODY))
        }))
}

/// A step's title, after its number in a disc when the steps are counted,
/// and the line under it.
fn step(s: &App, number: Option<u8>, title: &str, line: &str) -> El {
    let p = &s.palette;
    let inset = if number.is_some() { NUMBER + S8 } else { 0. };
    col()
        .w_full()
        .gap(S2)
        .child(
            row()
                .w_full()
                .gap(S8)
                .center_y()
                .children(number.map(|number| {
                    row()
                        .size(NUMBER, NUMBER)
                        .center()
                        .radius(pill(NUMBER))
                        .fill(p.sheet_3)
                        .a11y_hidden()
                        .child(text(number.to_string()).font(BADGE).color(p.ink_2))
                }))
                .child(
                    text(title)
                        .font(HEADING)
                        .color(p.ink)
                        .role("heading")
                        .label(match number {
                            Some(number) => format!("Step {number}: {title}"),
                            None => title.to_owned(),
                        }),
                ),
        )
        .child(
            text(line)
                .font(BODY)
                .color(p.ink_2)
                .w_full()
                .pl(inset)
                .wrap(),
        )
}

/// A step's number in its disc.
const BADGE: TextStyle = crate::ui::scale::LABEL;

fn connect(s: &App) -> El {
    let p = &s.palette;
    let card = col()
        .w_full()
        .min_h(ROWS)
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout();
    let card = match plans(s) {
        Ok(plans) => {
            let count = plans.len();
            card.children(
                plans
                    .iter()
                    .enumerate()
                    .map(|(at, plan)| plan_row(s, plan, at > 0)),
            )
            .child(another_row(s, count > 0))
        }
        Err((why, failed)) => card.center().px(S24).child(
            text(why)
                .font(BODY)
                .color(if failed { p.danger } else { p.ink_3 })
                .role("status")
                .align(Align::Center)
                .wrap(),
        ),
    };
    col()
        .w_full()
        .gap(S10)
        .child(step(s, Some(1), rules::CONNECT, rules::CONNECT_LINE))
        .child(card)
}

/// One line of step 1's card, under a hairline when another stands above it.
fn line(s: &App, ruled: bool, tile: El, name: &str, end: impl IntoIterator<Item = El>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .children(ruled.then(|| el().w_full().h(1.).fill(p.rule_2)))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .h(ROW)
                .px(S12)
                .gap(S10)
                .center_y()
                .child(tile)
                .child(
                    text(name)
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(el().grow(1.).min_w(S8))
                .children(end),
        )
}

fn tile(s: &App, face: Option<El>) -> El {
    el().size(TILE, TILE)
        .shrink_by(0.)
        .radius(RADIUS_CONTROL)
        .fill(s.palette.sheet_3)
        .center()
        .a11y_hidden()
        .children(face)
}

/// The logo the Catalog draws for the provider of `plan`, or its initial.
fn logo(s: &App, plan: &Plan) -> El {
    let p = &s.palette;
    let vault = &s.panes.sign_ins.vault;
    let kind = vault
        .providers()
        .and_then(|entries| entries.iter().find(|entry| entry.id == plan.id))
        .map(add_tile)
        .or_else(|| {
            vault
                .rows()?
                .iter()
                .find(|row| row.id == plan.id)
                .map(|row| row_tile(row, vault.names().name(row)))
        });
    let initial = |letter: Option<char>| {
        letter.map(|letter| {
            text(letter.to_uppercase().collect::<String>())
                .font(BADGE)
                .color(p.ink_2)
        })
    };
    let face = kind.and_then(|kind| match kind {
        // A provider whose mark the app doesn't carry has its initial.
        Tile::Logo(logo) => crate::service_marks::mark(logo)
            .map(|mark| icon(mark, LOGO, p.ink))
            .or_else(|| initial(plan.name.chars().next())),
        Tile::Initial(letter) => initial(letter),
        Tile::Gateway => Some(icon(&PLUG, GLYPH, p.ink_2)),
    });
    tile(s, face)
}

fn plan_row(s: &App, plan: &Plan, ruled: bool) -> El {
    let p = &s.palette;
    // Where the two don't fit, a long account name gives way before the
    // provider's name does; short words such as "Key added" stay whole.
    let words = |line: &str| {
        let words = text(line).font(TEXT).color(p.ink_2);
        if line.chars().count() > WHOLE {
            words.min_w(0.).shrink_by(GIVES_WAY).truncate()
        } else {
            words.nowrap().shrink_by(0.)
        }
    };
    let end: Vec<El> = match &plan.state {
        PlanState::Open => {
            let id = plan.id.clone();
            vec![button(
                s,
                plan_key(&plan.id),
                rules::SIGN_IN,
                format!("{}: {}", plan.name, rules::SIGN_IN),
                move |s, tx| sign_ins::add_at(s, Some(&id), tx),
            )]
        }
        PlanState::Done(line) => vec![
            words(line),
            icon(&CHECK, GLYPH, p.ok).shrink_by(0.).a11y_hidden(),
        ],
        PlanState::Broken { words: why, row } => {
            let id = row.clone();
            vec![
                words(why),
                button(
                    s,
                    plan_key(&plan.id),
                    rules::OPEN_SIGN_INS,
                    format!("{}, {why}: {}", plan.name, rules::OPEN_SIGN_INS),
                    move |s, tx| sign_ins::open_on(s, &id, tx),
                ),
            ]
        }
    };
    line(s, ruled, logo(s, plan), &plan.name, end)
}

fn another_row(s: &App, ruled: bool) -> El {
    let add = button(
        s,
        ADD.into(),
        rules::ADD,
        format!("{}: {}", rules::ANOTHER, rules::ADD),
        |s, tx| sign_ins::add_at(s, None, tx),
    );
    let plus = icon(&PLUS, GLYPH, s.palette.ink_2);
    line(s, ruled, tile(s, Some(plus)), rules::ANOTHER, [add])
}

fn button(
    s: &App,
    key: String,
    label: &str,
    spoken: String,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    action::with_icon(&s.palette, label, Weight::Plain, Size::Compact, None, true)
        .key(key)
        .label(spoken)
        .shrink_by(0.)
        .press_on_return()
        .on_press(press)
}

fn make(s: &InWindow, page: Page, counted: bool) -> El {
    let ready = ready(s);
    let line = match &ready {
        Ready::On(_) => rules::CHOOSE,
        Ready::Not(why) => why.as_str(),
    };
    col()
        .w_full()
        .gap(S10)
        .child(step(s, counted.then_some(2), page.make(), line).role("status"))
        .child(row().w_full().min_w(0.).gap(S12).items_stretch().children(
            First::ALL.map(|which| card(s, which, ready.on() || s.window().hire_away.is_some())),
        ))
        .children(s.window().start_picker_problem.map(|words| {
            text(words)
                .font(TEXT)
                .color(s.palette.danger)
                .role("status")
                .wrap()
        }))
}

/// One of the two choices, a card as the Catalog draws one, with a creature
/// at its start.
fn card(s: &App, which: First, on: bool) -> El {
    let p = &s.palette;
    let card = row()
        .key(first_key(which))
        .role("button")
        .label(format!("{}. {}", which.title(), which.line()))
        .focusable(on)
        .disabled(!on)
        .keyboard_focus_only()
        .grow(1.)
        .w(0.)
        .min_w(0.)
        .gap(S12)
        .px(S12)
        .py(S12)
        .center_y()
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .cursor(crate::ui::hand_if(on))
        .child(s.data.start.faces.paint(which).shrink_by(0.))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .a11y_hidden()
                .child(
                    text(which.title())
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap(),
                )
                .child(
                    text(which.line())
                        .font(TEXT)
                        .color(p.ink_2)
                        .min_w(0.)
                        .wrap(),
                ),
        );
    if on {
        pressable(card.hover(p.sheet_2), move |s, tx| {
            press_first(s, which, tx)
        })
    } else {
        card.opacity(0.55)
    }
}

/// A quiet link that goes where `to` does, in these `words`.
fn link(s: &App, to: Later, words: &'static str, size: TextStyle) -> El {
    let p = &s.palette;
    pressable(
        row()
            .key(later_key(to))
            .role("button")
            .label(words)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .px(S6)
            .py(S4)
            .radius(RADIUS_CONTROL)
            .hover(p.sheet_2)
            .child(
                text(words)
                    .font(size)
                    .color(p.link_ink)
                    .nowrap()
                    .a11y_hidden(),
            ),
        move |s, tx| {
            if !tx.key_repeat() {
                press_later(s, to, tx);
            }
        },
    )
}

fn later(s: &App, page: Page) -> El {
    let p = &s.palette;
    let links = row()
        .w_full()
        .flex_wrap()
        .justify_center()
        .center_y()
        .gap(S6)
        .children(
            links(s, page)
                .into_iter()
                .map(|one| link(s, one, one.words(), TEXT)),
        );
    col()
        .w_full()
        .items_center()
        .gap(S2)
        .child(text(rules::LATER).font(TEXT).color(p.ink_3))
        .child(links)
}
