//! What Service Connections says about the rows of Sign-ins & keys
//! (`alfonso_core::panes::connections`): the health of the connections
//! that use a key, on each of its listings; a web search provider's
//! searches this month on its key's listing under Search and, opened there,
//! its monthly limit with the form that sets, changes or clears it; and the
//! Bots group, each Alfonso's GitHub bot, read-only. The vault's own rows
//! and words come first; these add to them. The keys that move through
//! what stands below the vault's rows, the bots, then the services that need
//! no sign-in (`services.rs`) and then the logins that went with a removed
//! computer (`other_computers.rs`), are here too.

use alfonso_core::panes::connections::{self as rules, LimitForm, Shown as Health};
use alfonso_core::sign_ins::uses::{self, Listing};
use alfonso_core::sign_ins::{GITHUB, Tile};
use alfonso_core::wire::connections::{Bot, LimitRefusal, LimitSet, Search};
use alfonso_core::wire::connectors::{Connector, LostLogin};
use rune::{
    Color, Cursor, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, el, row, text, text_input,
};

use super::list::{ROW, command, tile};
use super::{note, viewport_key};
use crate::holder::pane_key;
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT};
use crate::shown::{Shown, ShownBy};
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{self, CONTROL_REGULAR, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12};

/// Words for when Service Connections' overview couldn't be read and none is
/// held.
const UNREAD: &str = "Service Connections isn\u{2019}t running right now, so bots and searches can\u{2019}t be shown.";
/// Where an opened row's facts start, under its name, as the vault's own
/// opened rows draw them (`detail.rs`); the scale has no such step.
const OPENED_INDENT: f32 = 54.;
/// The key that opens the monthly limit's form on an opened search key.
pub(super) const LIMIT_SHORTCUT: &str = "l";

/// A row that stands below the vault's own, by what names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Below {
    /// A GitHub bot, by the id of the agent it belongs to.
    Bot(String),
    /// A service that needs no sign-in, by its connection's id.
    Service(String),
    /// A login that went with a removed computer, by its id and that
    /// computer's: two computers may have had a login of one id.
    Lost { id: String, computer: String },
}

impl Below {
    pub(super) fn lost(login: &LostLogin) -> Self {
        Self::Lost {
            id: login.id.clone(),
            computer: login.home_computer.clone(),
        }
    }
}

/// What the place keeps of what it adds: the bot opened, the row below the
/// vault's own that is picked (a vault row is picked while none is), and
/// the monthly limit's form.
#[derive(Default)]
pub(crate) struct Page {
    pub(super) bot_opened: Option<String>,
    pub(super) picked: Option<Below>,
    pub(super) limit: Option<LimitEdit>,
    /// The form closed under the keyboard, which goes back to the list at
    /// the next poll of the window used last.
    refocus: bool,
}

pub(super) struct LimitEdit {
    pub(super) form: LimitForm,
    pub(super) text: TextEdit,
}

/// The health of the connections that use the vault row `connector`.
pub(super) fn health(s: &App, connector: &Connector) -> Option<Health> {
    rules::key(s.data.connections.overview.as_ref()?, &connector.id)
}

/// The search provider whose key is the vault row `connector`.
pub(super) fn search<'a>(s: &'a App, connector: &Connector) -> Option<&'a Search> {
    rules::search(s.data.connections.overview.as_ref()?, &connector.id)
}

/// Each Alfonso's GitHub bot, once the overview has been read.
pub(super) fn bots(s: &App) -> &[Bot] {
    s.data
        .connections
        .overview
        .as_ref()
        .map_or(&[], |overview| &overview.bots[..])
}

/// The sentence that Service Connections can't be read, while no overview is
/// held.
pub(super) fn unread(s: &App) -> Option<&'static str> {
    let held = &s.data.connections;
    (held.failed && held.overview.is_none()).then_some(UNREAD)
}

/// The name of the Alfonso `agent`, as the fleet lists it.
pub(super) fn alfonso<'a>(s: &'a App, agent: &str) -> Option<&'a str> {
    ShownBy::of(&s.model, &None)
        .agents
        .iter()
        .find(|one| one.id == agent)
        .map(|one| one.name.as_str())
}

pub(super) fn bot_key(pane: u64, agent: &str) -> String {
    format!("sign-ins-{pane}-bot-{agent}")
}

/// What a bot's row reads from besides the overview, registered before
/// Rune keeps the pane: the fleet's names, and the clock an opened bot's
/// last check is told from.
pub(super) fn register(s: &App) {
    if !bots(s).is_empty() {
        let _ = ShownBy::of(&s.model, &None).agents.len();
        if s.panes.sign_ins.outside.bot_opened.is_some() {
            let _ = s.fleet_model().now;
        }
    }
}

/// One bot's card in the Bots group.
pub(super) fn bot_card(s: &InWindow, pane: u64, bot: &Bot, first: bool, last: bool) -> El {
    let p = &s.palette;
    let page = &s.panes.sign_ins.outside;
    let agent = bot.agent_id.clone();
    let opened = page.bot_opened.as_deref() == Some(agent.as_str());
    let picked = matches!(&page.picked, Some(Below::Bot(picked)) if *picked == agent);
    let name = alfonso(s, &agent);
    let face = rules::bot_face(bot, name);
    let key = bot_key(pane, &agent);
    let secondary = |words: &str| {
        styled(words, scale::TEXT, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    let spoken = [face.title.as_str(), face.sub.as_str(), face.count.as_str()].join(", ");
    let disclose = row()
        .key(format!("{key}-disclose"))
        .role("button")
        .label(spoken.clone())
        .expanded(opened)
        .focusable(false)
        .focus_selected(picked)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(
            icon(
                if opened {
                    &CHEVRON_DOWN
                } else {
                    &CHEVRON_RIGHT
                },
                13.,
                p.ink_3,
            )
            .a11y_hidden(),
        )
        .child(tile(
            s,
            Tile::Logo(GITHUB),
            Some(if face.working { p.ok } else { p.ink_4 }),
        ))
        .child(
            row()
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S8)
                .child(
                    styled(face.title.clone(), scale::TITLE, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(secondary(&face.sub)),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            pick_below(s, pane, Below::Bot(agent.clone()), tx);
            toggle_bot(s, &agent);
            crate::ui::focus(tx, pane_key(pane));
        });
    let head = row()
        .gap(S10)
        .center_y()
        .min_h(ROW - 1.)
        .px(S12)
        .child(disclose)
        .children((!opened).then(|| secondary(&face.count).max_w(216.)));
    col()
        .role("listitem")
        .label(spoken)
        .min_w(0.)
        .w_full()
        .corners([
            if first { 10. } else { 0. },
            if first { 10. } else { 0. },
            if last { 10. } else { 0. },
            if last { 10. } else { 0. },
        ])
        .fill(if picked && crate::panes::shows_ring(s, pane) {
            p.sheet_2
        } else {
            p.sheet
        })
        .children((!first).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
        .child(head)
        .children(opened.then(|| bot_detail(s, bot, name)))
}

fn bot_detail(s: &App, bot: &Bot, name: Option<&str>) -> El {
    let now = s.fleet_model().now;
    col()
        .min_w(0.)
        .gap(S8)
        .pl(OPENED_INDENT)
        .pr(S12)
        .pb(S12)
        .child(fact(
            s,
            rules::STATUS_FACT,
            value(s, rules::bot_status(bot, now, s.zone())),
        ))
        .child(fact(
            s,
            rules::REPOSITORIES_FACT,
            col().min_w(0.).shrink().grow(1.).gap(S4).children(
                rules::repositories(bot)
                    .into_iter()
                    .map(|repository| value(s, repository)),
            ),
        ))
        .child(note(s, &rules::bot_note(name)).pt(S2))
}

/// A labelled fact of an opened row, as the vault's own facts are drawn.
fn fact(s: &App, label: &str, value: El) -> El {
    row()
        .role("label")
        .min_w(0.)
        .items_start()
        .gap(S10)
        .child(styled(label, scale::TEXT, s.palette.ink_3).w(98.))
        .child(value)
}

fn value(s: &App, words: impl Into<String>) -> El {
    styled(words, scale::TEXT, s.palette.ink_2)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .wrap_anywhere()
}

/// The rows below the vault's own that the search leaves in sight, in the
/// list's order.
fn below(s: &App) -> Vec<Below> {
    let bots = super::search::bots(s)
        .into_iter()
        .map(|(_, bot)| Below::Bot(bot.agent_id.clone()));
    let services = super::search::services(s)
        .into_iter()
        .map(|service| Below::Service(service.id));
    let lost = super::other_computers::matching_lost(s)
        .into_iter()
        .map(Below::lost);
    bots.chain(services).chain(lost).collect()
}

/// The picked row below the vault's own, while the list shows it.
pub(super) fn picked_below(s: &App) -> Option<Below> {
    let picked = s.panes.sign_ins.outside.picked.clone()?;
    below(s).contains(&picked).then_some(picked)
}

/// Picks `at` in pane `pane` and brings it into sight.
fn pick_below(s: &mut App, pane: u64, at: Below, tx: &mut Tx) {
    let key = match &at {
        Below::Bot(agent) => bot_key(pane, agent),
        Below::Service(id) => super::services::free_key(pane, id),
        Below::Lost { id, computer } => super::other_computers::key_of(pane, id, computer),
    };
    pick(s, at);
    tx.scroll_into_view_in(viewport_key(pane), key);
}

/// Picks `at` where it stands: for a press on it, which the arrow keys go on
/// from.
pub(super) fn pick(s: &mut App, at: Below) {
    if s.panes.sign_ins.outside.picked.as_ref() != Some(&at) {
        s.panes.sign_ins.outside.picked = Some(at);
    }
}

/// Opens bot `agent`, or closes it when it is open. Opening one shows
/// facts and writes nothing, so it needs no press through the gate.
fn toggle_bot(s: &mut App, agent: &str) {
    let page = &mut s.panes.sign_ins.outside;
    page.bot_opened = if page.bot_opened.as_deref() == Some(agent) {
        None
    } else {
        Some(agent.to_owned())
    };
}

/// Lets go of the row picked below the vault's own, when a vault row is
/// picked.
pub(super) fn unpick_below(s: &mut App) {
    if s.panes.sign_ins.outside.picked.is_some() {
        s.panes.sign_ins.outside.picked = None;
    }
}

// ---- A key's row

/// The searches this month at the end of a search key's row.
pub(super) fn row_searches(s: &App, connector: &Connector) -> Option<String> {
    rules::search_row(search(s, connector)?)
}

/// Of the vault rows `listed` under Search, in the list's order, the ones
/// whose closed row shows its provider's searches this month: a count two
/// keys of one provider share shows on the first of them only.
pub(super) fn summary_rows<'a>(s: &App, listed: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    s.data
        .connections
        .overview
        .as_ref()
        .map(|overview| rules::summary_rows(overview, listed))
        .unwrap_or_default()
}

/// The searches fact of the open Search listing `at` of a search key, with
/// the button that opens the limit's form, or the form, and how the
/// providers are picked. `provider` names the key's provider, for the line
/// saying the count and limit are the provider's when several keys share
/// them. Only a Search listing shows it.
pub(super) fn search_section(
    s: &App,
    pane: u64,
    at: &Listing,
    connector: &Connector,
    provider: &str,
) -> Option<El> {
    if !uses::shows_searches(at.section) {
        return None;
    }
    let overview = s.data.connections.overview.as_ref()?;
    let search = search(s, connector)?;
    let shared = rules::provider_keys(overview, search) > 1;
    let opens = at.clone();
    let editing = s
        .panes
        .sign_ins
        .outside
        .limit
        .as_ref()
        .filter(|edit| edit.form.row == connector.id);
    let control = match editing {
        Some(edit) => limit_form(s, pane, at, edit),
        None => row().child(
            command(
                s,
                rules::limit_button(search),
                Weight::Plain,
                Size::Compact,
                true,
                move |s: &mut App, tx: &mut Tx| open_limit(s, pane, &opens, tx),
            )
            .key(limit_key(pane, at)),
        ),
    };
    Some(
        col()
            .min_w(0.)
            .gap(S8)
            .child(fact(
                s,
                rules::SEARCHES_FACT,
                value(s, rules::search_fact(search)),
            ))
            .children(shared.then(|| note(s, &rules::covers_all(provider))))
            .child(control)
            .child(note(s, rules::SEARCH_NOTE)),
    )
}

pub(super) fn limit_key(pane: u64, at: &Listing) -> String {
    format!("{}-limit", super::row_key(pane, at))
}

pub(super) fn field_key(pane: u64, at: &Listing) -> String {
    format!("{}-limit-field", super::row_key(pane, at))
}

pub(super) fn save_key(pane: u64, at: &Listing) -> String {
    format!("{}-limit-save", super::row_key(pane, at))
}

pub(super) fn remove_key(pane: u64, at: &Listing) -> String {
    format!("{}-limit-remove", super::row_key(pane, at))
}

pub(super) fn cancel_key(pane: u64, at: &Listing) -> String {
    format!("{}-limit-cancel", super::row_key(pane, at))
}

/// Opens the monthly limit's form under the Search listing `at` of a
/// search key, its field holding the limit there is, with the keyboard.
fn open_limit(s: &mut App, pane: u64, at: &Listing, tx: &mut Tx) {
    if !uses::shows_searches(at.section) {
        return;
    }
    let Some(search) = s
        .panes
        .sign_ins
        .vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == at.id))
        .and_then(|connector| search(s, connector))
    else {
        return;
    };
    let text = search
        .monthly_limit
        .map(|limit| limit.to_string())
        .unwrap_or_default();
    let form = LimitForm::new(&at.id, search);
    s.panes.sign_ins.outside.limit = Some(LimitEdit {
        form,
        text: TextEdit::new(text),
    });
    crate::ui::focus(tx, field_key(pane, at));
}

/// Closes the monthly limit's form when it is open under the vault row
/// `id`, as another of the row's listings opens.
pub(super) fn close_limit_of(s: &mut App, id: &str) {
    if s.panes
        .sign_ins
        .outside
        .limit
        .as_ref()
        .is_some_and(|edit| edit.form.row == id)
    {
        s.panes.sign_ins.outside.limit = None;
    }
}

fn limit_form(s: &App, pane: u64, at: &Listing, edit: &LimitEdit) -> El {
    let p = &s.palette;
    let sending = edit.form.sending();
    let typed = rules::parse_limit(&edit.text.text);
    let invalid = typed.is_none() && !edit.text.text.is_empty();
    let field_at = at.clone();
    let mut field = text_input(&edit.text, scale::BODY)
        .key(field_key(pane, at))
        .label(rules::LIMIT_FIELD.to_owned())
        .single_line()
        .placeholder(rules::LIMIT_PLACEHOLDER.to_owned(), p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .on_input_key(move |s: &mut App, event, tx| field_key_event(s, pane, &field_at, event, tx));
    // The field keeps taking typing while a write is out: what it holds
    // goes only with the next press, and that press sends nothing until
    // the write out has answered.
    field = field.on_edit(|s: &mut App| s.editor_or_spare(limit_text));
    let frame = row()
        .w(180.)
        .min_w(0.)
        .shrink()
        .h(CONTROL_REGULAR)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_within_ring(2., 0., p.control_ring)
        .child(field);
    let (save, remove) = (save_key(pane, at), remove_key(pane, at));
    let controls = row()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .flex_wrap()
        .child(styled(rules::LIMIT_FIELD, scale::TEXT, p.ink_3).a11y_hidden())
        .child(frame)
        .child(
            command(
                s,
                rules::SAVE_LIMIT,
                Weight::Primary,
                Size::Form,
                !(sending || typed.is_none()),
                move |s: &mut App, tx: &mut Tx| {
                    press_save(s, &save, false, tx);
                },
            )
            .key(save_key(pane, at)),
        )
        .children(edit.form.had_limit.then(|| {
            command(
                s,
                rules::REMOVE_LIMIT,
                Weight::Plain,
                Size::Form,
                !sending,
                move |s: &mut App, tx: &mut Tx| {
                    press_save(s, &remove, true, tx);
                },
            )
            .key(remove_key(pane, at))
        }))
        .child(
            command(
                s,
                rules::CANCEL,
                Weight::Plain,
                Size::Form,
                true,
                move |s: &mut App, tx: &mut Tx| close_limit(s, pane, tx),
            )
            .key(cancel_key(pane, at)),
        );
    col().min_w(0.).gap(S6).child(controls).children(
        invalid
            .then_some(rules::LIMIT_RANGE)
            .or_else(|| edit.form.refusal())
            .map(|words| {
                styled(words, scale::TEXT, p.danger)
                    .role("alert")
                    .min_w(0.)
                    .wrap()
            }),
    )
}

/// The limit form's field, while the form is open.
fn limit_text(s: &mut App) -> Option<&mut TextEdit> {
    s.panes
        .sign_ins
        .outside
        .limit
        .as_mut()
        .map(|edit| &mut edit.text)
}

/// Return in the limit's field saves what it holds, as a press on Save
/// does; Escape closes the form.
fn field_key_event(s: &mut App, pane: u64, at: &Listing, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    match event.key {
        Key::Enter => {
            if !tx.key_repeat() {
                press_save(s, &save_key(pane, at), false, tx);
            }
            true
        }
        Key::Escape => {
            if !tx.key_repeat() {
                close_limit(s, pane, tx);
            }
            true
        }
        _ => false,
    }
}

fn close_limit(s: &mut App, pane: u64, tx: &mut Tx) {
    if s.panes.sign_ins.outside.limit.is_some() {
        s.panes.sign_ins.outside.limit = None;
    }
    crate::ui::focus(tx, pane_key(pane));
}

/// A press on Save (or Return in the field), or on Remove the limit
/// (`clear`), keyed `control`: the input gate lets exactly this limit
/// through once, and the form sends it once. A press while a write is on
/// its way sends nothing.
fn press_save(s: &mut App, control: &str, clear: bool, tx: &mut Tx) {
    let Some(edit) = Shown::peek(&s.panes.sign_ins).outside.limit.as_ref() else {
        return;
    };
    let limit = if clear {
        None
    } else {
        match rules::parse_limit(&edit.text.text) {
            Some(limit) => Some(limit),
            None => return,
        }
    };
    let provider = edit.form.provider.clone();
    if !s.allows(control, &rules::limit_operation(&provider, limit), tx) {
        return;
    }
    let id = Shown::peek(&s.data.connections).writes + 1;
    let Some(edit) = s.panes.sign_ins.outside.limit.as_mut() else {
        return;
    };
    if !edit.form.send(id, limit) {
        return;
    }
    Shown::quiet(&mut s.data.connections).writes = id;
    if !crate::source::connections::send_limit(s, id, &provider, limit) {
        // There is no link, so the write never left.
        limit_answered(s, id, &Err(LimitRefusal::Unreached));
    }
}

/// The answer to the monthly limit's write numbered `id`. A limit changed
/// closes the form; a refusal stays in it, in words. True when the place
/// draws something new.
pub(crate) fn limit_answered(
    s: &mut App,
    id: u64,
    answer: &Result<LimitSet, LimitRefusal>,
) -> bool {
    let Some(edit) = Shown::peek(&s.panes.sign_ins).outside.limit.as_ref() else {
        return false;
    };
    let mut form = edit.form.clone();
    let done = form.answered(id, answer);
    if done {
        let page = &mut s.panes.sign_ins.outside;
        page.limit = None;
        page.refocus = true;
        true
    } else if form != edit.form {
        if let Some(edit) = s.panes.sign_ins.outside.limit.as_mut() {
            edit.form = form;
        }
        true
    } else {
        false
    }
}

/// Gives the keyboard back to the list once the form it was in closed, in
/// the window used last; and closes a form whose key the vault no longer
/// lists, or whose provider Service Connections no longer has.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let page = &Shown::peek(&s.panes.sign_ins).outside;
    let refocus = page.refocus;
    let gone = page.limit.as_ref().is_some_and(|edit| {
        !s.panes
            .sign_ins
            .vault
            .rows()
            .is_some_and(|rows| rows.iter().any(|row| row.id == edit.form.row))
    });
    if gone {
        s.panes.sign_ins.outside.limit = None;
    }
    if !refocus || s.windows.id(tx.window_key()) != Some(s.last_used_window()) {
        return gone;
    }
    Shown::quiet(&mut s.panes.sign_ins).outside.refocus = false;
    if let Some((pane, _)) = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
    {
        crate::ui::focus(tx, pane_key(pane));
    }
    gone
}

// ---- Keys

/// The keys for what this module adds: Escape closes the limit's form or an
/// opened bot; Up, Down, Home and End move between the vault's rows, the
/// bots, the services that need no sign-in and the logins that went with a
/// removed computer; Return, Right and Left open and close a picked bot, and
/// Return opens a picked service's rules and history; the letters of a
/// picked lost login press its buttons; and `l` opens the limit's form on an
/// opened search key. `None` for a key the vault's rows handle.
pub(super) fn key(s: &mut App, pane: u64, event: &KeyEvent, tx: &mut Tx) -> Option<bool> {
    let page = &s.panes.sign_ins.outside;
    if event.key == Key::Escape && page.limit.is_some() {
        if !tx.key_repeat() {
            close_limit(s, pane, tx);
        }
        return Some(true);
    }
    let below = below(s);
    let picked = page.picked.clone().filter(|at| below.contains(at));
    let on_pane = tx.focused() == Some(pane_key(pane).as_str());
    match (&event.key, picked) {
        (Key::Escape, Some(Below::Bot(agent)))
            if page.bot_opened.as_deref() == Some(agent.as_str()) =>
        {
            if !tx.key_repeat() {
                toggle_bot(s, &agent);
            }
            Some(true)
        }
        (Key::Down | Key::Up | Key::Home | Key::End, Some(picked)) => {
            let at = below.iter().position(|one| *one == picked).unwrap_or(0);
            let next = match event.key {
                Key::Down => Some((at + 1).min(below.len() - 1)),
                Key::Up if at == 0 => None,
                Key::Up => Some(at - 1),
                Key::Home => None,
                _ => Some(below.len() - 1),
            };
            match next {
                Some(next) => pick_below(s, pane, below[next].clone(), tx),
                // Up from the first of them goes back to the vault's last
                // listing, Home to its first. With no listing in sight, the
                // first of them is the list's first row.
                None => {
                    let ordered = super::search::listings(&s.panes.sign_ins);
                    let target = if event.key == Key::Home {
                        ordered.first()
                    } else {
                        ordered.last()
                    };
                    match target {
                        Some(at) => super::actions::pick_row(s, pane, at, tx),
                        None => pick_below(s, pane, below[0].clone(), tx),
                    }
                }
            }
            Some(true)
        }
        (Key::Text(letter), Some(Below::Lost { .. })) => {
            Some(super::other_computers::press_letter(s, pane, letter, tx))
        }
        (Key::Enter, Some(picked)) if on_pane => {
            if !tx.key_repeat() {
                match picked {
                    Below::Bot(agent) => toggle_bot(s, &agent),
                    Below::Service(id) => super::services::open_picked(s, pane, &id, tx),
                    // It has nothing to open; its buttons have their letters.
                    Below::Lost { .. } => {}
                }
            }
            Some(true)
        }
        (Key::Right, Some(Below::Bot(agent))) => {
            if !tx.key_repeat() && page.bot_opened.as_deref() != Some(agent.as_str()) {
                toggle_bot(s, &agent);
            }
            Some(true)
        }
        (Key::Left, Some(Below::Bot(agent))) => {
            if !tx.key_repeat() && page.bot_opened.as_deref() == Some(agent.as_str()) {
                toggle_bot(s, &agent);
            }
            Some(true)
        }
        (_, Some(_)) => Some(false),
        (Key::Down | Key::End, None) if !below.is_empty() && at_last_row(s, event) => {
            let next = if event.key == Key::End {
                below.len() - 1
            } else {
                0
            };
            pick_below(s, pane, below[next].clone(), tx);
            Some(true)
        }
        (Key::Text(letter), None) if letter == LIMIT_SHORTCUT => {
            // Only the open listing under Search has the limit's control.
            let at = super::actions::picked(&s.panes.sign_ins)?;
            if super::actions::opened(&s.panes.sign_ins).as_ref() != Some(&at)
                || !uses::shows_searches(at.section)
            {
                return None;
            }
            if !tx.key_repeat() {
                open_limit(s, pane, &at, tx);
            }
            s.panes.sign_ins.outside.limit.as_ref().map(|_| true)
        }
        _ => None,
    }
}

/// Whether the picked listing is the last, so Down, or End from anywhere,
/// goes on to what stands below the vault's rows.
fn at_last_row(s: &App, event: &KeyEvent) -> bool {
    if event.key == Key::End {
        return true;
    }
    let state = &s.panes.sign_ins;
    if state.vault.rows().is_none() {
        return true;
    }
    let last = super::search::listings(state).pop();
    last.is_none() || super::actions::picked(state) == last
}

/// Words in the type style `style`, in `ink`.
fn styled(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(words.into()).font(style).color(ink)
}
