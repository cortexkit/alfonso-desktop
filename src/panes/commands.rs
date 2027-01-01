//! The command list over the window and the rail's workspace picker. Core
//! supplies the rows and their order; the field and the footer stay still
//! while Rune mounts only the rows in and around the scroll viewport.

use std::borrow::Cow;
use std::time::Duration;

use alfonso_core::artifacts_list::{FilterChoice, PlaceFilter, filter_choices};
use alfonso_core::commands::{self as rules, Action, Choices, Lead, Row, Section, ViewKind};
use alfonso_core::panes::command_sheet as chat_rules;
use alfonso_core::panes::new_alfonso::picker::Pick as PlacePick;
use alfonso_core::panes::settings::{self as settings, Page};
use alfonso_core::views::{PageAction, PageInfo, STATUS_PAGE_PLACE, TEMPLATE_PROMPT};
use rune::{
    Cursor, Cx, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, el,
    row, text_input,
};

use crate::dialog::one_holder::By;
use crate::dialog::{Dialog, Foot, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{self, GROUP_ABOVE, GROUP_BELOW, S4, S10};
use crate::ui::{MEDIUM, MOD, REGULAR, avatar, icon, label};
use crate::views::{self, NodeView as _, Reach};
use crate::{icons, rail, shell};

pub(crate) mod new_alfonso;
pub(crate) mod new_project;
#[cfg(test)]
mod tests;

const FIELD: &str = "command-query";
const LIST: &str = "command-list";
const COMMANDS: &str = "Commands";
const NO_RESULTS: &str = "No results found.";
const ROW: f32 = 36.;
/// A group heading takes a row's height: its words then keep
/// `GROUP_ABOVE` from the row above and `GROUP_BELOW` from the one under
/// them, whose picked fill would otherwise run up to them.
const HEADING: f32 = ROW;
const INSET: f32 = 6.;
/// The box's width, which the hire form takes too as New Alfonso's last
/// step.
pub(crate) const WIDTH: f32 = 680.;

/// The two lists of a palette, the query, and the rows it currently keeps.
pub struct Opened {
    name: &'static str,
    placeholder: &'static str,
    full: Vec<Section<Choice>>,
    brief: Vec<Section<Choice>>,
    edit: TextEdit,
    lines: Vec<Line>,
    picks: Vec<usize>,
    selected: Option<usize>,
    version: usize,
    height: f32,
    chat_commands: Option<Section>,
    /// What the Settings rows of the window's command list were made from
    /// ([`settings_inputs`]); none for any other list.
    settings_inputs: Option<([u64; 3], settings::Listed)>,
    /// Whose details the search offers, and the reviews it can open now.
    details_agent: Option<String>,
    detail_reviews: Vec<Row>,
    /// One review per kind, shared by every time offered for it.
    holds: Vec<crate::source::dnd_writes::Reviewed>,
    /// New Alfonso's steps, while the list shows one of them: its rows are
    /// the step's, for what is typed.
    flow: Option<Box<new_alfonso::Flow>>,
    /// The command list came back from New Alfonso's first step, and comes
    /// in from the side it went back to.
    returning: bool,
    /// The New menu's question of which workspace a new project goes into,
    /// while the list asks it: its rows are the registry's workspaces.
    chooser: Option<new_project::Chooser>,
    picker_problem: Option<&'static str>,
}

impl Opened {
    /// Whether the list shows a step of New Fonso, with what was typed and
    /// picked for it.
    pub(crate) fn asks(&self) -> bool {
        self.flow.is_some()
    }

    /// Whether the hire form the person went back from, kept for coming back
    /// to it, holds something they typed or picked.
    pub(crate) fn keeps_a_filled_form(&self) -> bool {
        self.flow.as_ref().is_some_and(|flow| flow.keeps_changes())
    }
}

/// Headings and options share one scroll viewport, but only options can be
/// reached by the keyboard. The pick indexes `Opened::picks`, not `lines`.
struct Line {
    key: String,
    content: Content,
}

enum Content {
    Heading(String),
    Option { pick: usize, row: Choice },
}

/// What a command picker selection does once focus has returned to its opener.
#[derive(Clone)]
pub(crate) enum Pending {
    Approvals,
    Phone(alfonso_core::panes::computers::add_phone::Availability),
    AddComputer,
    /// A command in the window's command list or workspace picker.
    Command(Action),
    ArtifactsFilter(PlaceFilter),
    /// Propose this Alfonso to the Members pane, without sending.
    Invite(String),
    /// A page action from the window's command list.
    Page(PageAction),
    /// The template picked for a new page.
    Template(&'static str),
    /// What to show in the pane that opened the picker.
    Component(u64, views::Component),
    /// The Alfonso whose group the view will gain.
    Group(String),
    /// Open the named Settings page. For a module page whose contents
    /// depend on the Remote Builds answer, also the answer held when the row
    /// was picked: a row in the list holds none, the press fills it in
    /// ([`picked`]), and the page then opens only while that same answer is
    /// held ([`run_pending_after_arrivals`]).
    Settings(Page, Option<u64>),
    /// Open the focused Alfonso's model choices.
    Model(String),
    /// Ask before stopping what the focused Alfonso started.
    StopEverything(String),
    /// Show the page about CortexKit's modules on this computer.
    Modules,
    Doctor,
    TryConnecting,
    BringBackFile,
    /// Open the dialog that makes a room.
    NewRoom,
    /// Open a window beside the one the list was opened in.
    NewWindow,
    /// Start a quick session, or show the other of the rail's two lists.
    Rail(rail::by_command::Command),
    /// A row of New Alfonso's steps, or the command that starts them.
    NewAlfonso(new_alfonso::Picked),
    /// A row of the New menu's question of which workspace a new project
    /// goes into.
    NewProject(new_project::Picked),
}

impl Pending {
    /// Whether it acts on the page the window showed when it was picked,
    /// so it must not run once that page has gone from under the window.
    pub(crate) fn binds_page(&self) -> bool {
        matches!(self, Self::Page(_) | Self::Component(..) | Self::Group(_))
    }

    /// Whether it changes the panes of the page showing, or runs a command
    /// of the chat in focus there. Under a quick session the person sees
    /// neither, so it is dropped, also when it was picked just before the
    /// session opened.
    fn needs_page_in_sight(&self) -> bool {
        matches!(
            self,
            Self::Component(..) | Self::Group(_) | Self::Command(Action::Command { .. })
        )
    }
}

#[derive(Clone)]
struct Choice {
    lead: Lead,
    label: String,
    detail: Option<String>,
    keys: Vec<String>,
    label_gives_way: bool,
    action: Pending,
}

impl From<Row> for Choice {
    fn from(row: Row) -> Self {
        Self {
            lead: row.lead,
            label: row.label,
            detail: row.detail,
            keys: row.keys,
            label_gives_way: row.label_gives_way,
            action: Pending::Command(row.action),
        }
    }
}

#[cfg(test)]
impl Opened {
    /// What a pane picker offers, in order. Rune builds only the rows near
    /// sight, so a test reads the whole list here rather than from what was
    /// drawn.
    pub(crate) fn offered_components(&self) -> Vec<views::Component> {
        self.full
            .iter()
            .flat_map(|section| &section.entries)
            .filter_map(|choice| match choice.action {
                Pending::Component(_, component) => Some(component),
                _ => None,
            })
            .collect()
    }
}

impl Opened {
    fn with_choices(
        name: &'static str,
        placeholder: &'static str,
        full: Vec<Section<Choice>>,
        brief: Vec<Section<Choice>>,
    ) -> Self {
        let mut list = Self {
            name,
            placeholder,
            full,
            brief,
            edit: TextEdit::new(""),
            lines: Vec::new(),
            picks: Vec::new(),
            selected: None,
            version: 0,
            height: 0.,
            chat_commands: None,
            settings_inputs: None,
            details_agent: None,
            detail_reviews: Vec::new(),
            holds: Vec::new(),
            flow: None,
            returning: false,
            chooser: None,
            picker_problem: None,
        };
        list.refresh();
        list
    }

    /// The list showing New Alfonso's step `flow` stands at, with `typed`
    /// in its search.
    fn steps(flow: Box<new_alfonso::Flow>, typed: String) -> Self {
        let mut list = Self::with_choices(
            alfonso_core::panes::new_alfonso::CRUMB,
            "",
            Vec::new(),
            Vec::new(),
        );
        list.flow = Some(flow);
        list.edit = TextEdit::new(typed);
        list.refresh();
        list
    }

    /// Rebuilds only when the query changes, keeping the draw and hover paths
    /// free of any scan through matching words or clone of all the rows.
    fn refresh(&mut self) {
        self.lines.clear();
        self.picks.clear();
        self.version += 1;
        self.height = 2. * INSET;
        let show_holds = rules::searches_holds(&self.edit.text);
        let key = |at| format!("command-line-{}-{at}", self.version);
        let sections = if let Some(flow) = &self.flow {
            // The steps already rank their matches, including names they
            // search but don't draw, and put the ways to add a project last.
            flow.sections(&self.edit.text)
        } else {
            let sections = if self.edit.text.is_empty() {
                &self.brief
            } else {
                &self.full
            };
            rules::filter(sections, &self.edit.text, |r| {
                let detail = r.detail.as_deref().or_else(|| match &r.action {
                    Pending::Command(action) => action.aliases(),
                    Pending::Settings(page, _) => settings::command_aliases(page),
                    _ => None,
                });
                (&r.label, detail)
            })
            .into_iter()
            .map(|section| {
                (
                    section.title.map(str::to_owned),
                    section.entries.into_iter().cloned().collect(),
                )
            })
            .collect()
        };
        for (title, rows) in sections {
            let mut entries = rows
                .into_iter()
                .filter(|row| {
                    show_holds || !matches!(row.action, Pending::Command(Action::Hold { .. }))
                })
                .peekable();
            if entries.peek().is_none() {
                continue;
            }
            if let Some(title) = title {
                self.lines.push(Line {
                    key: key(self.lines.len()),
                    content: Content::Heading(title.to_uppercase()),
                });
                self.height += HEADING;
            }
            for row in entries {
                let pick = self.picks.len();
                self.picks.push(self.lines.len());
                self.lines.push(Line {
                    key: key(self.lines.len()),
                    content: Content::Option { pick, row },
                });
                self.height += ROW;
            }
        }
        self.selected = rules::select_by(None, self.picks.len(), 1);
    }

    fn selected_line(&self) -> Option<&Line> {
        self.selected
            .and_then(|pick| self.picks.get(pick))
            .map(|&at| &self.lines[at])
    }

    /// [`Self::refresh`] after some rows changed under the open list, with
    /// the pick kept on the row it was on while that row is still offered.
    fn refresh_keeping_pick(&mut self) {
        let identity = |row: &Choice| {
            let page = match &row.action {
                Pending::Settings(page, _) => Some(page.clone()),
                _ => None,
            };
            (row.label.clone(), page)
        };
        let held = self.selected_line().and_then(|line| match &line.content {
            Content::Option { row, .. } => Some(identity(row)),
            Content::Heading(_) => None,
        });
        self.refresh();
        if let Some(held) = held
            && let Some(pick) = self.picks.iter().position(|&at| {
                matches!(&self.lines[at].content, Content::Option { row, .. } if identity(row) == held)
            })
        {
            self.selected = Some(pick);
        }
    }
}

/// Whether a quick session or the start page stands in the page's place, so
/// that no command about the page's panes or its chat applies.
fn page_hidden(s: &App, which: impl Which) -> bool {
    s.covered(which) || super::start::shows(s, which).is_some()
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Commands(list)) => Some(list),
        _ => None,
    }
}

/// Whether window `which` shows the command list.
pub(crate) fn is_open(s: &App, which: impl Which) -> bool {
    opened(s, which).is_some()
}

/// Keeps the holder's offers through the frame between choosing a command and
/// opening its review, so a paired Fonso's controls can be checked again.
pub(crate) fn review_agent(s: &App, which: crate::state::WindowId) -> Option<&str> {
    match s.windows.get(which).pending_command.as_ref() {
        Some((Pending::Command(Action::Retire(agent) | Action::Archive(agent)), _)) => Some(agent),
        _ => opened(s, which)?.details_agent.as_deref(),
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Commands(list)) => Some(list),
        _ => None,
    }
}

pub(crate) fn reopen_with_picker_problem(
    s: &mut App,
    window: crate::state::WindowId,
    words: &'static str,
) {
    if s.windows.has(window) && s.windows.get(window).dialog.is_none() {
        open(s, window);
        if let Some(list) = opened_mut(s, window) {
            list.picker_problem = Some(words);
        }
    }
}

/// A menu or a dialog that holds a form keeps its keyboard.
pub(crate) fn can_open(s: &App, which: impl Which) -> bool {
    let window = s.windows.get(which);
    window.menu.is_none()
        && (!window.rail_panel.is_open() || window.rail_panel.searches())
        && crate::dialog::yields_to_commands(s, which)
}

/// Replaces any open list before giving the keyboard to Commands.
pub fn open(s: &mut App, which: impl Which) {
    if !can_open(s, which) {
        return;
    }
    crate::ui::picker::dismiss(s, which);
    crate::panes::analytics::runs_filters::dismiss(s, which);
    crate::magic_context::dismiss_projects(s, which);
    if s.windows.get(which).rail_panel.searches() {
        s.windows.get_mut(which).rail_panel.close();
    }
    let needs = views::NEEDS_PLACE;
    let views: Vec<_> = s
        .views()
        .iter()
        .filter_map(|view| {
            let kind = match view.reach()? {
                Reach::Tab => ViewKind::Tab,
                Reach::Rail => ViewKind::Rail,
                Reach::Elsewhere => ViewKind::Elsewhere,
                Reach::Own => return None,
            };
            Some(rules::View {
                id: &view.id,
                title: view.title(),
                kind,
                showing: view.id == s.view_of(which).id,
            })
        })
        .collect();
    let order = s.panes.needs.order();
    let mut sections = rules::sections(
        &s.model,
        &views,
        Choices {
            needs_order: order,
            rail: &s.windows.get(which).rail_list,
            rail_open: *s.windows.get(which).rail_open,
            modifier: MOD,
        },
    )
    .map(|section| Section {
        title: section.title,
        entries: section.entries.into_iter().map(Choice::from).collect(),
    })
    .to_vec();
    if let Some(views) = sections
        .iter_mut()
        .find(|section| section.title == Some("Views"))
    {
        let title = s.view_of(which).title();
        views
            .entries
            .extend(rules::connection_rows(&s.data.link).map(|row| {
                let action = match row {
                    rules::ConnectionRow::Modules => Pending::Modules,
                    rules::ConnectionRow::Doctor => Pending::Doctor,
                };
                agent_command(row.label().into(), action)
            }));
        if s.view_of(which).is_page() {
            let locked = s.view_of(which).locked;
            views.entries.extend(
                PageAction::PAGE_ROWS.map(|action| page_choice(action.on_page(locked), title)),
            );
        }
        if s.pages.can_reopen() {
            views.entries.push(page_choice(PageAction::Reopen, title));
        }
    }
    if let Some(app) = sections
        .iter_mut()
        .find(|section| section.title == Some("App"))
    {
        let mut add = |label: &str, action| {
            app.entries.push(Choice {
                lead: Lead::Blank,
                label: label.to_owned(),
                detail: None,
                keys: Vec::new(),
                label_gives_way: true,
                action: Pending::Command(action),
            });
        };
        if crate::dialog::import049::findable(s) {
            add(alfonso_core::panes::import049::OPEN, Action::Import049);
        }
        add(
            alfonso_core::panes::speech_model::TITLE,
            Action::SpeechModel,
        );
    }
    if s.view_of(which).is_page() {
        let panes = Section::new(
            "Panes",
            vec![page_choice(PageAction::Reset, s.view_of(which).title())],
        );
        let at = sections
            .iter()
            .position(|section| section.title == Some("App"))
            .unwrap_or(sections.len());
        sections.insert(at, panes);
    }
    let agent = &*s.windows.get(which).focus;
    let mut transcript = Vec::new();
    let can_act = !s.data.out_of_hand(agent);
    if let Some(words) =
        alfonso_core::panes::model_dialog::command(&s.model, &s.data.details, agent)
            .filter(|_| can_act)
    {
        transcript.push(agent_command(words, Pending::Model(agent.clone())));
    }
    if let Some(words) = alfonso_core::panes::stop_all::command(&s.model, agent).filter(|_| can_act)
    {
        transcript.push(agent_command(words, Pending::StopEverything(agent.clone())));
    }
    if !transcript.is_empty() {
        let at = sections
            .iter()
            .position(|section| section.title == Some("App"))
            .unwrap_or(sections.len());
        sections.insert(at, Section::new("Transcript", transcript));
    }
    let offers_try = !s.data.update_outside.restarting
        && crate::module_health::unlinked(s).is_some_and(|link| link.offers_try_now());
    // What makes something new: an Alfonso, a page, a window.
    let mut create = vec![new_alfonso::start_choice()];
    create.extend(rail::by_command::Command::new_session(s).map(rail_choice));
    create.push(page_choice(PageAction::New, s.view_of(which).title()));
    if crate::windows::opens_windows() {
        let mut choice = agent_command("New window".into(), Pending::NewWindow);
        choice.keys.push(format!("{MOD}N"));
        create.push(choice);
    }
    let at = sections
        .iter()
        .position(|section| section.title == Some("App"))
        .unwrap_or(sections.len());
    sections.insert(
        at,
        Section::new(alfonso_core::panes::new_alfonso::CREATE, create),
    );
    if let Some(app) = sections
        .iter_mut()
        .find(|section| section.title == Some("App"))
    {
        let lists = rail::by_command::Command::other_list(s, which);
        app.entries.push(rail_choice(lists));
    }
    // As the Rooms list draws its button once a read has answered.
    if s.data.rooms.read
        && let Some(app) = sections
            .iter_mut()
            .find(|section| section.title == Some("App"))
    {
        app.entries.push(agent_command(
            alfonso_core::panes::rooms::NEW_ROOM_COMMAND.into(),
            Pending::NewRoom,
        ));
    }
    if offers_try
        && let Some(app) = sections
            .iter_mut()
            .find(|section| section.title == Some("App"))
    {
        app.entries.push(agent_command(
            alfonso_core::wire::reconnect::TRY_COMMAND.into(),
            Pending::TryConnecting,
        ));
    }
    if crate::source::archive_fleet::can_pick(s)
        && let Some(app) = sections
            .iter_mut()
            .find(|section| section.title == Some("App"))
    {
        app.entries.push(agent_command(
            alfonso_core::panes::archive::BRING_BACK_FROM_FILE.into(),
            Pending::BringBackFile,
        ));
    }
    let brief = rules::brief(
        sections.clone(),
        s.model.asks_in_order(order).len(),
        Some(needs),
        Choice::from,
    );
    let mut full = rules::searched(sections);
    if let Some(agent) = s.model.agent(agent)
        && let Some(alfonsos) = full
            .iter_mut()
            .find(|section| section.title == Some("Fonsos"))
    {
        alfonsos
            .entries
            .extend(rules::hold_rows(agent).map(Choice::from));
        if crate::dialog::details::can_open(s, &agent.id) {
            alfonsos
                .entries
                .push(Choice::from(rules::details_row(agent)));
        }
        if let Some(project) = agent.project_id.as_deref()
            && crate::dialog::hire::project_place(s, project).is_some()
            && let Some(hire) = rules::hire_row(agent)
        {
            alfonsos.entries.push(Choice::from(hire));
        }
    }
    if let Some(agent) = s
        .model
        .agent(agent)
        .filter(|agent| crate::dialog::details::can_open(s, &agent.id))
    {
        let pages = rules::details_page_rows(agent, s.data.mail.available());
        full.push(rules::Section::new(
            rules::DETAILS_PAGES,
            pages.entries.into_iter().map(Choice::from).collect(),
        ));
    }
    let entries = settings_choices(s);
    if let Some(app) = full.iter_mut().find(|section| section.title == Some("App")) {
        // The desktop app puts the retry after the rail command and before
        // module settings. Leave the rest of the list alone without a retry.
        let at = if offers_try {
            app.entries.len()
        } else {
            app.entries
                .iter()
                .position(|row| matches!(row.action, Pending::Command(Action::ToggleRail)))
                .unwrap_or(app.entries.len())
        };
        app.entries.splice(at..at, entries);
    }
    let mut list = Opened::with_choices(COMMANDS, "Type a command, a Fonso or a view", full, brief);
    list.settings_inputs = Some(settings_inputs(s));
    if let Some(shown) = s.model.agent(agent) {
        list.details_agent = Some(shown.id.clone());
        list.holds.extend(
            alfonso_core::dnd::HoldKind::ALL
                .map(|kind| crate::source::dnd_writes::Reviewed::new(&s.data, shown, kind)),
        );
    }
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
    if !page_hidden(s, which)
        && let Some(chat) = s.data.chat_of(&s.windows.get(which).focus)
        && let Some((subject, _)) = crate::source::command_reads::known(s, &chat)
    {
        s.data.commands.all.refresh_list(&subject);
        s.data.commands.all.invalidate(&subject);
    }
    sync_window_choices(s, which);
}

/// Updates the parts of an open list that depend on answers: chat commands,
/// the Approvals and phone entries, the modules' Settings rows, and the reviews the
/// focused Fonso's details would offer. Returns whether the list changed.
pub(crate) fn sync_window_choices(s: &mut App, which: impl Which) -> bool {
    let Some(list) = opened(s, which).filter(|list| list.name == COMMANDS) else {
        return false;
    };
    // A module's commands run on this computer: none is offered for an
    // Alfonso read from another one. Nor is one over a quick session, where
    // the chat in focus is on the page the session covers.
    let section = s
        .data
        .chat_of(&s.windows.get(which).focus)
        .filter(|_| !page_hidden(s, which))
        .and_then(|chat| {
            if s.data.out_of_hand(&s.windows.get(which).focus) {
                return None;
            }
            let (_, listed) = crate::source::command_reads::known(s, &chat)?;
            (!listed.is_empty()).then(|| chat_rules::palette_entries(&chat, listed))
        });
    let approvals = !crate::approvals_panel::ordered(s).is_empty();
    let had_approvals = list.full.iter().any(|section| {
        section
            .entries
            .iter()
            .any(|row| matches!(row.action, Pending::Approvals))
    });
    let phone = super::computers::phone_command(s);
    let had_phone = list
        .full
        .iter()
        .flat_map(|section| &section.entries)
        .find_map(|row| {
            if let Pending::Phone(action) = row.action {
                Some(action)
            } else {
                None
            }
        });
    let phone_changed = phone.map(|(action, _)| action) != had_phone;
    let add_computer = s.data.computer_add.shows_offer();
    let add_changed = add_computer
        != list
            .full
            .iter()
            .flat_map(|section| &section.entries)
            .any(|row| matches!(row.action, Pending::AddComputer));
    let chat_changed = list.chat_commands != section;
    let detail_reviews = detail_reviews(s, list.details_agent.as_deref());
    let reviews_changed = list.detail_reviews != detail_reviews;
    // The Settings rows are built again only once what they are made from
    // changed, and replaced only when that changed the rows.
    let inputs = settings_inputs(s);
    let stale = list.settings_inputs.is_some_and(|held| held != inputs);
    let settings = stale.then(|| settings_choices(s)).filter(|settings| {
        list.full
            .iter()
            .find(|section| section.title == Some("App"))
            .is_some_and(|app| settings_rows(&app.entries) != settings_rows(settings))
    });
    if !chat_changed
        && !reviews_changed
        && !phone_changed
        && !add_changed
        && approvals == had_approvals
        && settings.is_none()
    {
        if stale
            && let Some(Dialog::Commands(list)) =
                crate::shown::Shown::quiet(&mut s.windows.get_mut(which).dialog)
        {
            // Nothing drawn changes, so nothing is built again.
            list.settings_inputs = Some(inputs);
        }
        return false;
    }
    let list = opened_mut(s, which).expect("the open command list");
    list.settings_inputs = Some(inputs);
    let keep_pick = !chat_changed && approvals == had_approvals;
    if reviews_changed
        && let Some(fonsos) = list
            .full
            .iter_mut()
            .find(|section| section.title == Some("Fonsos"))
    {
        fonsos.entries.retain(|row| {
            !matches!(
                row.action,
                Pending::Command(Action::Retire(_) | Action::Archive(_))
            )
        });
        fonsos
            .entries
            .extend(detail_reviews.iter().cloned().map(Choice::from));
        list.detail_reviews = detail_reviews;
    }
    if let Some(settings) = settings
        && let Some(app) = list
            .full
            .iter_mut()
            .find(|section| section.title == Some("App"))
    {
        let at = app
            .entries
            .iter()
            .position(|row| matches!(row.action, Pending::Settings(..)))
            .unwrap_or(app.entries.len());
        app.entries
            .retain(|row| !matches!(row.action, Pending::Settings(..)));
        app.entries.splice(at..at, settings);
    }
    for rows in [&mut list.full, &mut list.brief] {
        if add_changed
            && let Some(app) = rows.iter_mut().find(|section| section.title == Some("App"))
        {
            app.entries
                .retain(|row| !matches!(row.action, Pending::AddComputer));
            if add_computer {
                app.entries.push(agent_command(
                    alfonso_core::panes::computers::add_computer::OPEN.into(),
                    Pending::AddComputer,
                ));
            }
        }
        if phone_changed
            && let Some(app) = rows.iter_mut().find(|section| section.title == Some("App"))
        {
            app.entries
                .retain(|row| !matches!(row.action, Pending::Phone(_)));
            if let Some((action, label)) = phone {
                app.entries
                    .push(agent_command(label.into(), Pending::Phone(action)));
            }
        }
        if approvals != had_approvals
            && let Some(app) = rows.iter_mut().find(|section| section.title == Some("App"))
        {
            if approvals {
                app.entries.insert(0, approvals_choice());
            } else {
                app.entries
                    .retain(|row| !matches!(row.action, Pending::Approvals));
            }
        }
        if chat_changed {
            rows.retain(|section| section.title != Some(COMMANDS));
            if let Some(section) = section.clone() {
                let at = rows
                    .iter()
                    .position(|section| section.title == Some(views::NEEDS_PLACE))
                    .map_or(0, |at| at + 1);
                rows.insert(at, section.with_entries(Choice::from));
            }
        }
    }
    list.chat_commands = section;
    if keep_pick {
        list.refresh_keeping_pick();
    } else {
        list.refresh();
    }
    if chat_changed {
        s.windows.get_mut(which).palette_previews.get_mut().clear();
    }
    true
}

fn detail_reviews(s: &App, agent: Option<&str>) -> Vec<Row> {
    use crate::dialog::details;
    let Some(agent) = agent.and_then(|id| s.agent(id)) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if details::offers_retirement(s, &agent.id) {
        rows.push(rules::retire_row(agent));
    }
    if details::offers_archive(s, &agent.id) {
        rows.push(rules::archive_row(agent));
    }
    rows
}

/// The versions of what the Settings rows are made from: the modules and
/// their schemas, the modules' names, the Remote Builds answer, and which
/// of Settings' own pages it lists only at times are listed now.
fn settings_inputs(s: &App) -> ([u64; 3], settings::Listed) {
    use crate::shown::Shown;
    (
        [
            Shown::version(&s.data.settings),
            Shown::version(&s.data.module_names),
            Shown::version(&s.data.remote_builds),
        ],
        crate::panes::settings::own_pages(s),
    )
}

/// The App section's Settings rows: Settings' own pages as its list down the
/// left has them now, then the same list of modules the pane shows.
fn settings_choices(s: &App) -> Vec<Choice> {
    let setting = |label, page| Choice {
        lead: Lead::Settings,
        label,
        detail: None,
        keys: Vec::new(),
        label_gives_way: false,
        action: Pending::Settings(page, None),
    };
    let mut entries: Vec<Choice> = crate::panes::settings::own_commands(s)
        .into_iter()
        .map(|(page, title)| setting(title, page))
        .collect();
    entries.extend(
        crate::panes::settings::visibility(s)
            .ordered_modules(&s.data.settings, &s.data.module_names)
            .into_iter()
            .map(|module| setting(module.command(), Page::Module(module.module_id))),
    );
    entries
}

/// Whether the command list offers a row for Settings' `page` now. A
/// module's page is withheld while the Remote Builds rule hides the module
/// or leaves it nothing to show ([`crate::panes::settings::command_offers`]).
fn settings_offered(s: &App, page: &Page) -> bool {
    let Page::Module(module) = page else {
        return *page == Page::Appearance
            || crate::panes::settings::own_commands(s)
                .iter()
                .any(|(offered, _)| offered == page);
    };
    crate::panes::settings::command_offers(s, module)
}

/// The account a command was picked under, so it can still open the page
/// while the same account's answer is read again.
fn page_answer(s: &App, page: &Page) -> Option<u64> {
    match page {
        Page::Module(module) => super::settings::drawn_account(s, module),
        _ => None,
    }
}

/// Whether a picked row depends on a service answer or on the Fonso's
/// current holder and its offers. Such a row is carried out only after the app's
/// poll has taken the answers and the account changes that arrived since
/// it was picked ([`run_pending_after_arrivals`]), never by the poll's
/// first pass, which runs before them.
fn waits_for_answer(action: &Pending) -> bool {
    matches!(action, Pending::Settings(Page::Module(module), _) if super::settings::affected(module))
        || matches!(
            action,
            Pending::Command(Action::Retire(_) | Action::Archive(_))
        )
}

/// The words and page of each Settings row among `rows`, to tell whether
/// an open list still offers the rows it would offer now.
fn settings_rows(rows: &[Choice]) -> Vec<(&str, &Page)> {
    rows.iter()
        .filter_map(|row| match &row.action {
            Pending::Settings(page, _) => Some((row.label.as_str(), page)),
            _ => None,
        })
        .collect()
}

fn approvals_choice() -> Choice {
    let mut choice = agent_command(
        alfonso_core::panes::approvals_panel::TITLE.into(),
        Pending::Approvals,
    );
    choice.keys.push(if cfg!(target_os = "macos") {
        "⇧⌘P".into()
    } else {
        "Ctrl+Shift+P".into()
    });
    choice
}

fn agent_command(label: String, action: Pending) -> Choice {
    Choice {
        lead: Lead::Blank,
        label,
        detail: None,
        keys: Vec::new(),
        label_gives_way: true,
        action,
    }
}

fn rail_choice(command: rail::by_command::Command) -> Choice {
    agent_command(command.words().into(), Pending::Rail(command))
}

fn page_choice(action: PageAction, title: &str) -> Choice {
    let keys = match action {
        PageAction::New => vec![format!("{MOD}T")],
        PageAction::Reopen => vec![crate::pages::reopen_key()],
        _ => Vec::new(),
    };
    Choice {
        lead: Lead::Blank,
        label: action.command_title(title),
        detail: None,
        keys,
        label_gives_way: true,
        action: Pending::Page(action),
    }
}

/// Offers the templates as command rows with the same search and keys.
pub(crate) fn open_templates(s: &mut App, which: impl Which) {
    if s.windows.get(which).dialog.is_some() {
        return;
    }
    let entries = alfonso_core::views::page_templates()
        .map(|(name, label)| Choice {
            lead: Lead::Blank,
            label: label.into(),
            detail: None,
            keys: Vec::new(),
            label_gives_way: false,
            action: Pending::Template(name),
        })
        .collect();
    let sections = vec![Section::untitled(entries)];
    let list = Opened::with_choices(TEMPLATE_PROMPT, TEMPLATE_PROMPT, sections.clone(), sections);
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
}

pub(crate) fn open_components(s: &mut App, which: impl Which, pane: u64) {
    if s.windows.get(which).dialog.is_some() {
        return;
    }
    // A pane in an Alfonso's group is offered what is about that Alfonso;
    // one outside any group, what is about the whole computer.
    let in_group = s.view_of(which).root.group_of(pane).is_some();
    let entries = views::Component::offers(in_group)
        .filter(|&component| component != views::Component::Transcript)
        .map(|component| Choice {
            lead: Lead::Blank,
            label: component.title().into(),
            detail: None,
            keys: Vec::new(),
            label_gives_way: false,
            action: Pending::Component(pane, component),
        })
        .collect();
    open_layout_picker(s, which, "What should this pane show?", entries);
}

pub(crate) fn open_groups(s: &mut App, tx: &mut Tx) {
    use alfonso_core::views::MAX_GROUPS;

    let shown = s.view_of(tx.window_key()).root.groups();
    if shown.is_empty() || s.windows.get(tx.window_key()).dialog.is_some() {
        return;
    }
    if shown.len() >= MAX_GROUPS {
        crate::pages::notify(
            s,
            format!("A view shows up to {MAX_GROUPS} Fonsos. Remove one to add another."),
            tx,
        );
        return;
    }
    let entries = s
        .model
        .by_need()
        .into_iter()
        .filter(|agent| !shown.iter().any(|(_, id)| *id == agent.id))
        .map(|agent| Choice {
            lead: Lead::Creature(agent.id.clone()),
            label: format!("Add {}", agent.name),
            detail: Some(agent.status.clone()),
            keys: Vec::new(),
            label_gives_way: true,
            action: Pending::Group(agent.id.clone()),
        })
        .collect();
    open_layout_picker(s, tx.window_key(), "Add a Fonso to this view", entries);
}

fn open_layout_picker(s: &mut App, which: impl Which, prompt: &'static str, entries: Vec<Choice>) {
    let sections = vec![Section::untitled(entries)];
    let list = Opened::with_choices(prompt, prompt, sections.clone(), sections);
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
}

/// Shows every workspace on the window's rail for none, or the one
/// workspace `id` names, in place of whatever the rail's list chose. The
/// order stays as the person set it. Written only when it changes, so the
/// rail and the panes that follow it are built again only then.
fn show_workspaces(s: &mut App, which: impl Which, id: Option<String>) {
    let choices: Vec<_> = id
        .map(alfonso_core::panes::rail::Choice::Workspace)
        .into_iter()
        .collect();
    if s.windows.get(which).rail_list.choices != choices {
        s.windows.get_mut(which).rail_list.choices = choices;
    }
}

/// The projects and Alfonsos the window's rail lists, on the command sheet.
pub(crate) fn open_artifacts_filter(s: &mut App, which: impl Which) {
    if s.windows.get(which).dialog.is_some() {
        return;
    }
    let listed = rail::order(&s.model, Some(&s.windows.get(which).rail_list));
    let showing = s.windows.get(which).panes.artifacts.filter();
    let choices = filter_choices(&listed, showing);
    let entry = |choice: FilterChoice, lead| Choice {
        lead,
        label: choice.title,
        detail: (!choice.detail.is_empty()).then(|| choice.detail.into()),
        keys: Vec::new(),
        label_gives_way: true,
        action: Pending::ArtifactsFilter(choice.filter),
    };
    let sections = vec![
        Section::untitled(vec![entry(choices.everything, Lead::Workspace)]),
        Section::new(
            "Projects",
            choices
                .projects
                .into_iter()
                .map(|choice| entry(choice, Lead::Blank))
                .collect(),
        ),
        Section::new(
            "Fonsos",
            choices
                .alfonsos
                .into_iter()
                .map(|(agent, choice)| entry(choice, Lead::Creature(agent.id.clone())))
                .collect(),
        ),
    ];
    let prompt = "Show the artifacts of\u{2026}";
    let list = Opened::with_choices(prompt, prompt, sections.clone(), sections);
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
}

/// Opens the Members pane's picker as a command list. A pick only proposes the invitation.
pub fn open_invitees(s: &mut App, which: impl Which) {
    use alfonso_core::panes::rooms::{INVITE_LABEL, invitees};

    if s.windows.get(which).dialog.is_some() {
        return;
    }
    let Some(invitees) = invitees(s.picked_room_feed(which), &s.model) else {
        return;
    };
    let entries = invitees
        .into_iter()
        .map(|invitee| {
            let agent = invitee.agent;
            Choice {
                lead: Lead::Creature(agent.id.clone()),
                label: invitee.label,
                detail: (!agent.status.trim().is_empty()).then(|| agent.status.clone()),
                keys: Vec::new(),
                label_gives_way: false,
                action: Pending::Invite(agent.name.clone()),
            }
        })
        .collect();
    let sections = vec![Section::untitled(entries)];
    let list = Opened::with_choices(INVITE_LABEL, INVITE_LABEL, sections.clone(), sections);
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
}

/// Opens Settings, as the rail's Settings button does.
pub fn open_settings(s: &mut App, tx: &mut Tx) {
    crate::panes::settings::opening_level(s, tx.window_key(), None);
    s.open_view_keyed(views::SETTINGS_PLACE, tx);
}

/// Opens Settings from the keyboard for the current project.
pub(crate) fn press_settings(s: &mut App, tx: &mut Tx) {
    s.press_leaving_view(views::SETTINGS_PLACE, tx);
    super::settings::open_from_current(s, tx);
}

fn picked(s: &mut App, action: Pending, tx: &mut Tx) {
    // A Settings row drawn or picked before its page was withheld does
    // nothing: the list stays open, and its next refresh leaves the row out.
    // A row still offered carries the answer it is picked under.
    let action = match action {
        Pending::Settings(page, _) => {
            if !settings_offered(s, &page) {
                return;
            }
            let answer = page_answer(s, &page);
            Pending::Settings(page, answer)
        }
        action => action,
    };
    // New Alfonso's rows move the box from step to step, in place.
    if let Pending::NewAlfonso(picked) = action {
        new_alfonso::picked(s, picked, tx);
        return;
    }
    if let Pending::NewProject(picked) = &action
        && !new_project::closes(s, picked, tx)
    {
        return;
    }
    // A write uses the press that selected it, not the poll which normally
    // follows closing the list and restoring focus.
    if let Pending::Phone(command) = action {
        s.close_dialog(tx.window_key());
        super::computers::press_phone_command(s, command, tx);
        tx.instant();
        return;
    }
    if let Pending::AddComputer = action {
        if !s.data.computer_add.offered() {
            return;
        }
        s.close_dialog(tx.window_key());
        crate::dialog::add_computer::open(s, tx);
        return;
    }
    if let Pending::Command(Action::Hold {
        agent,
        kind,
        choice,
    }) = action
    {
        let reviewed = opened(s, tx.window_key())
            .and_then(|list| list.holds.iter().find(|hold| hold.matches(&agent, kind)))
            .cloned();
        s.close_dialog(tx.window_key());
        if let Some(reviewed) = reviewed
            && let Some(change) = choice.change(kind, s.model.now, s.zone())
        {
            crate::source::dnd_writes::pick(s, tx, &reviewed, change);
        }
        tx.instant();
        return;
    }
    s.close_dialog(tx.window_key());
    match &action {
        Pending::Command(Action::View(id) | Action::Needs(id)) => s.press_leaving_view(id, tx),
        Pending::Command(Action::Computers) => s.press_leaving_view(views::COMPUTERS_PLACE, tx),
        Pending::Command(Action::Settings) | Pending::Settings(..) => {
            s.press_leaving_view(views::SETTINGS_PLACE, tx);
        }
        Pending::Modules if crate::module_health::opens(s) => {
            s.press_leaving_view(STATUS_PAGE_PLACE, tx);
        }
        Pending::Command(Action::Alfonso(agent)) => s.press_leaving_for_alfonso(agent, tx),
        Pending::Template(_) => {
            super::sign_ins::leave(s, alfonso_core::sign_ins::state::Close::Place, tx);
        }
        Pending::Page(PageAction::Reopen) if s.pages.can_reopen() => {
            super::sign_ins::leave(s, alfonso_core::sign_ins::state::Close::Place, tx);
        }
        _ => {}
    }
    after_modal(s, action, tx);
}

pub(crate) fn details_after_menu(s: &mut App, agent: String, tx: &mut Tx) {
    after_modal(s, Pending::Command(Action::Details(agent)), tx);
}

fn after_modal(s: &mut App, action: Pending, tx: &mut Tx) {
    *s.windows.get_mut(tx.window_key()).pending_command = Some((action, tx.clock()));
    // Closing is a commit of its own so Rune restores the old focus before
    // the command can change the view, give a field focus or open an ask.
    tx.instant();
    tx.wake_after(Duration::ZERO);
}

/// Runs a picked row on the poll after Rune committed the modal's removal,
/// before the app's own poll takes what arrived. A row whose eligibility
/// depends on those arrivals waits for [`run_pending_after_arrivals`] instead.
pub fn run_pending(s: &mut App, tx: &mut Tx) -> bool {
    run_pending_in(s, tx, false)
}

/// Runs a picked row whose eligibility depends on the replies and account
/// changes the poll has taken since it was picked.
pub(crate) fn run_pending_after_arrivals(s: &mut App, tx: &mut Tx) -> bool {
    run_pending_in(s, tx, true)
}

fn run_pending_in(s: &mut App, tx: &mut Tx, after_arrivals: bool) -> bool {
    let ready = match s.windows.get(tx.window_key()).pending_command.as_ref() {
        None => return false,
        Some((action, _)) if waits_for_answer(action) != after_arrivals => return false,
        Some((_, at)) => tx.clock() > *at,
    };
    if !ready {
        // A poll after input in the same frame still sees the closing modal.
        tx.wake_after(Duration::ZERO);
        return false;
    }
    // Asked while the command is still there: one that is picked keeps the page
    // of a copy about to open itself again away, so that a form can open.
    let hidden = crate::module_health::takes_window(s);
    let Some((action, _)) = s.windows.get_mut(tx.window_key()).pending_command.take() else {
        return false;
    };
    // A command picked just before the page that hides the workspace came up
    // would act behind it. Only the doctor opens over that page.
    if hidden && !matches!(action, Pending::Doctor) {
        return false;
    }
    tx.instant();
    if action.needs_page_in_sight() && page_hidden(s, tx.window_key()) {
        return true;
    }
    let action = match action {
        Pending::Approvals => {
            if s.windows.get(tx.window_key()).approvals_panel.is_none() {
                crate::approvals_panel::toggle(s, true, tx);
            }
            return true;
        }
        Pending::Command(action) => action,
        Pending::ArtifactsFilter(filter) => {
            crate::panes::artifacts::refine(s, tx.window_key(), filter);
            return true;
        }
        Pending::Page(action) => {
            crate::pages::act(s, action, tx);
            return true;
        }
        Pending::Template(template) => {
            crate::pages::add(s, template, tx);
            return true;
        }
        Pending::Component(pane, component) => {
            crate::layout_mode::replace(s, pane, component, tx);
            return true;
        }
        Pending::Group(agent) => {
            crate::layout_mode::add_group(s, &agent, tx);
            return true;
        }
        Pending::Invite(name) => {
            if let Some(room) = s.picked_room_id(tx.window_key()).map(str::to_owned) {
                s.data.update_room_feed(&room, |feed, _| {
                    alfonso_core::panes::rooms::propose_invitee(feed, &name);
                });
            }
            return true;
        }
        // The page may have been withheld since the row was picked, while
        // the list closed, or the answer it was picked under replaced or
        // lost; then the window stays where it is. A renewal of the same
        // answer keeps it.
        Pending::Settings(page, picked_under) => {
            if settings_offered(s, &page) && page_answer(s, &page) == picked_under {
                super::settings::open(s, page, tx);
            }
            return true;
        }
        Pending::Model(agent) => {
            crate::dialog::model::open(s, &agent, tx);
            return true;
        }
        Pending::StopEverything(agent) => {
            let window = s.windows.id_of(tx.window_key());
            crate::dialog::stop_everything::open(s, By::Later(window), &agent);
            return true;
        }
        Pending::Modules => {
            if crate::module_health::opens(s) {
                s.open_view_keyed(STATUS_PAGE_PLACE, tx);
            }
            return true;
        }
        Pending::Doctor => {
            s.press_doctor(
                alfonso_core::panes::doctor::CalledFrom::CommandList,
                None,
                None,
                tx,
            );
            return true;
        }
        Pending::TryConnecting => {
            crate::module_health::connect_now(s, tx.window_key());
            return true;
        }
        Pending::BringBackFile => {
            crate::source::archive_fleet::pick(s, tx);
            return true;
        }
        Pending::NewRoom => {
            crate::dialog::new_room::open(s, tx.window_key());
            return true;
        }
        Pending::NewWindow => {
            crate::windows::new_window(s, tx);
            return true;
        }
        Pending::Rail(command) => {
            command.run(s, tx);
            return true;
        }
        // Picked in place, never after the list closes.
        Pending::NewAlfonso(_) | Pending::Phone(_) | Pending::AddComputer => return false,
        Pending::NewProject(picked) => {
            new_project::run(s, picked, tx);
            return true;
        }
    };
    match action {
        Action::Ask(id) => {
            let window = s.windows.id_of(tx.window_key());
            super::ask_dialog::open(s, By::Later(window), &id);
        }
        Action::Computers => s.open_view_keyed(views::COMPUTERS_PLACE, tx),
        Action::Details(id) => crate::dialog::details::open(s, &id, tx),
        Action::DetailsPage(id, part) => crate::dialog::details::open_at(s, &id, part, tx),
        Action::Retire(id) => {
            if crate::dialog::details::offers_retirement(s, &id) {
                crate::dialog::details::open_agent_retirement(s, &id, tx);
            }
        }
        Action::Archive(id) => crate::dialog::details::open_agent_archive(s, &id, tx),
        Action::Hire(project) => crate::dialog::hire::open_project(s, &project, tx),
        Action::Alfonso(id) => {
            s.show_alfonso(&id, tx);
            let root = &s.view_of(tx.window_key()).root;
            if let Some((group, _)) = root.groups().into_iter().find(|(_, agent)| *agent == id)
                && let Some((pane, _)) = root
                    .group_panes(group)
                    .into_iter()
                    .find(|(_, component)| component.is_chat())
            {
                crate::ui::focus(tx, crate::chat::moved_away::keyboard_key(s, pane, &id));
            }
        }
        Action::View(id) | Action::Needs(id) => s.open_view_keyed(&id, tx),
        Action::Workspace(id) => show_workspaces(s, tx.window_key(), id),
        Action::ToggleRail => {
            *s.windows.get_mut(tx.window_key()).rail_open =
                !*s.windows.get(tx.window_key()).rail_open
        }
        Action::Settings => super::settings::open_from_current(s, tx),
        Action::InstallServer => crate::dialog::add_server::open_picked(s, tx),
        Action::Import049 => crate::dialog::import049::open(s, tx),
        Action::SpeechModel => crate::dialog::speech_model::open(s, "search", tx),
        Action::Hold { .. } => unreachable!("a hold write runs on the selecting press"),
        Action::Command { chat, module, id } => {
            let agent = s.windows.get(tx.window_key()).focus.clone();
            let return_to = s
                .windows
                .get(tx.window_key())
                .focused_pane
                .filter(|pane| {
                    s.view_of(tx.window_key())
                        .root
                        .pane_subject(*pane)
                        .is_some_and(|(_, name)| name == agent)
                        && s.view_of(tx.window_key())
                            .root
                            .panes()
                            .iter()
                            .any(|(id, c)| id == pane && c.is_chat())
                })
                .map(|pane| crate::chat::composer::words_key(pane, &agent));
            let window = s.windows.id_of(tx.window_key());
            crate::dialog::command_sheet::open(
                s,
                By::Later(window),
                &chat,
                &module,
                &id,
                &agent,
                return_to,
            );
        }
    }
    true
}

fn changed(s: &mut App, tx: &mut Tx) {
    if let Some(list) = opened_mut(s, tx.window_key()) {
        list.refresh();
        tx.instant();
        tx.scroll_to_instant(LIST, 0., 0.);
        s.windows
            .get_mut(tx.window_key())
            .palette_previews
            .get_mut()
            .clear();
    }
}

/// Handles navigation and confirmation before the editor takes a key.
/// An empty Escape passes through so the modal can restore focus.
pub fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(list) = opened_mut(s, tx.window_key()) else {
        return false;
    };
    match ev.key {
        Key::Up | Key::Down => {
            let step = if ev.key == Key::Up { -1 } else { 1 };
            let next = rules::select_by(list.selected, list.picks.len(), step);
            if next != list.selected {
                list.selected = next;
                if let Some(line) = list.selected_line() {
                    tx.instant();
                    tx.scroll_into_view_in(LIST, &line.key);
                }
            }
        }
        Key::Enter => {
            if let Some(Line {
                content: Content::Option { row, .. },
                ..
            }) = list.selected_line()
            {
                let action = row.action.clone();
                picked(s, action, tx);
            }
        }
        Key::Escape
            if list.flow.as_ref().is_some_and(|flow| {
                flow.rules.escape(&list.edit.text) == alfonso_core::panes::new_alfonso::Escape::Back
            }) =>
        {
            return new_alfonso::back_from_list(s, tx);
        }
        // Backspace in an empty search has nothing left to delete: at a
        // step it goes back one, as Esc does.
        Key::Backspace
            if list
                .flow
                .as_ref()
                .is_some_and(|flow| flow.rules.backspace_goes_back(&list.edit.text)) =>
        {
            return new_alfonso::back_from_list(s, tx);
        }
        Key::Escape if !list.edit.text.is_empty() => {
            list.edit = TextEdit::new("");
            changed(s, tx);
        }
        _ => return false,
    }
    true
}

/// Draws the list in the dialogs' shared frame: the field is the head, the
/// rows scroll under it, and the foot names the keys.
pub fn draw(s: &InWindow, list: &Opened, height: f32, cx: &Cx<App>) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let above = list.flow.as_ref().map(|flow| flow.above());
    let placeholder = above.as_ref().map_or_else(
        || list.placeholder.to_owned(),
        |above| sentences::text(&above.search),
    );
    let mut field = text_input(&list.edit, TextStyle::new(15., REGULAR))
        .key(FIELD)
        .label(placeholder.clone())
        .single_line()
        .placeholder(placeholder, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .autofocus()
        .no_focus_ring()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| opened_mut(s, window).map(|opened| &mut opened.edit))
        })
        .on_input_change(changed)
        .on_input_key(key);
    if list.flow.is_some() {
        // The same field searches the list and names a new place.
        field = field.max_len(alfonso_core::panes::new_alfonso::picker::LONGEST_NAME);
    }
    if let Some(line) = list.selected_line() {
        field = field.active_descendant(&line.key);
    }
    let search = row()
        .grow(1.)
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(icon(&icons::SEARCH, 16., p.ink_3))
        .children(
            list.flow
                .as_ref()
                .map(|flow| new_alfonso::crumbs(s, &flow.rules.crumbs())),
        )
        .child(field);
    let question = above
        .as_ref()
        .and_then(|above| above.question.as_ref().map(sentences::text));
    let tallest = (height * 0.72).clamp(260., 640.);
    let viewport = cx.layout(LIST);
    let visible: Vec<_> = list
        .lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let Content::Option { row, .. } = &line.content else {
                return None;
            };
            let visible = match (viewport, cx.layout(&line.key)) {
                (Some([_, top, _, h]), Some([_, y, _, row_h])) => y + row_h > top && y < top + h,
                (None, _) => i as f32 * ROW < tallest,
                _ => false,
            };
            visible.then(|| command_preview(s, &row.action)).flatten()
        })
        .collect();
    if *s.window().palette_previews.borrow() != visible {
        s.window().palette_previews.replace(visible);
        s.wake_for_poll();
    }
    let rows = if list.lines.is_empty() {
        // A step whose rows aren't read yet says so, rather than that
        // nothing matches.
        let line = above
            .as_ref()
            .and_then(|above| above.line.as_ref().map(sentences::text));
        let words = line
            .as_deref()
            .or_else(|| list.chooser.as_ref().and_then(|chooser| chooser.waiting()))
            .unwrap_or(NO_RESULTS);
        row()
            .key("command-empty")
            .w_full()
            .h(76.)
            .center()
            .child(label(words, 14., REGULAR, p.ink_3))
    } else {
        col()
            .key(LIST)
            .role("listbox")
            .label(question.clone().unwrap_or_else(|| list.name.into()))
            .w_full()
            .h(list.height.min(tallest))
            .min_h(0.)
            .shrink()
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .key("command-lines")
                    .w_full()
                    .padding(INSET)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        list.lines.len(),
                        ROW,
                        move |s: &App, at| {
                            opened(s, window).map_or(Cow::Borrowed(""), |list| {
                                Cow::Borrowed(&list.lines[at].key)
                            })
                        },
                        move |s: &App, at| {
                            // Rune builds the rows in sight later, handing each the app.
                            let s = &InWindow::new(s, window);
                            #[cfg(test)]
                            crate::screen_tests::kept_rows::List::Commands.built();
                            opened(s, window).map_or_else(el, |list| draw_line(s, list, at))
                        },
                    )
                    .virtual_rows_version(list.version),
            )
    };
    let mut hints: Vec<Hint> = Vec::new();
    if !list.lines.is_empty() {
        hints.push((&["↑", "↓"], "Move"));
        hints.push((
            &["Return"],
            if list.flow.is_some() || list.chooser.is_some() {
                alfonso_core::panes::new_alfonso::PICK_HINT
            } else {
                "Run"
            },
        ));
    }
    let mut foot = Foot::new(hints);
    // The first Esc empties a typed search; only the next one closes, or
    // goes back a step of New Alfonso.
    if !list.edit.text.is_empty() {
        foot.escape_action("Clear");
    } else if list.flow.is_some() {
        foot.escape_action(alfonso_core::panes::new_alfonso::BACK);
    }
    let body = col()
        .w_full()
        .shrink()
        .min_h(0.)
        .children(question.map(|words| {
            rune::text(words)
                .key("command-question")
                .font(scale::LABEL)
                .color(p.ink_2)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .px(INSET + S10)
                .pt(S10)
        }))
        .child(rows)
        .children(list.picker_problem.map(|words| {
            rune::text(words)
                .key("command-picker-problem")
                .color(p.danger)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .padding(INSET)
                .role("status")
        }));
    let body = match &list.flow {
        Some(flow) => new_alfonso::step(flow, body),
        None if list.returning => new_alfonso::returned(body),
        None => body,
    };
    Frame {
        width: WIDTH,
        label: list.name.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head: Head::field(search),
        body,
        foot,
    }
}

fn command_preview(
    s: &App,
    action: &Pending,
) -> Option<alfonso_core::wire::commands::AppPreviewRequest> {
    let Pending::Command(Action::Command { chat, module, id }) = action else {
        return None;
    };
    let (subject, listed) = crate::source::command_reads::known(s, chat)?;
    let listed = listed
        .iter()
        .find(|listed| &listed.module == module && &listed.command.id == id)?;
    chat_rules::params(&subject, module, &listed.command)
}

fn draw_line(s: &InWindow, list: &Opened, at: usize) -> El {
    let line = &list.lines[at];
    let p = &s.palette;
    let Content::Option { pick, row: entry } = &line.content else {
        let Content::Heading(title) = &line.content else {
            unreachable!()
        };
        return row()
            .w_full()
            .h(HEADING)
            .px(S10)
            .pt(GROUP_ABOVE)
            .pb(GROUP_BELOW)
            .center_y()
            .child(label(title, 10.5, MEDIUM, p.ink_3));
    };
    let pick = *pick;
    let selected = list.selected == Some(pick);
    let enabled = !matches!(entry.action, Pending::AddComputer) || s.data.computer_add.offered();
    let creature = match &entry.lead {
        Lead::Creature(id) => s.agent(id).map(|a| avatar(s, a, 20.)),
        _ => None,
    };
    let glyph = match &entry.lead {
        Lead::Bell => Some(&icons::BELL),
        Lead::Workspace => Some(&icons::LAYOUT_GRID),
        Lead::Settings => Some(&icons::SETTINGS),
        Lead::Command => Some(&icons::SQUARE_TERMINAL),
        Lead::Rail if *s.window().rail_open => Some(&icons::PANEL_LEFT_CLOSE),
        Lead::Rail => Some(&icons::PANEL_LEFT_OPEN),
        Lead::View(id) => s.views().iter().find(|view| &view.id == id).map(|view| {
            if view.reach() == Some(Reach::Tab) {
                shell::page_icon(view.template_name())
            } else if view.title() == views::NEEDS_PLACE {
                &icons::BELL
            } else {
                shell::place_icon(view.title())
            }
        }),
        Lead::Creature(_) => None,
        Lead::Blank => match entry.action {
            Pending::Approvals => Some(&icons::SHIELD_CHECK),
            Pending::ArtifactsFilter(PlaceFilter::Project(_)) => Some(&icons::FOLDER),
            Pending::Model(_) => Some(&icons::CPU),
            Pending::StopEverything(_) => Some(&icons::OCTAGON_X),
            Pending::Modules => Some(&icons::ACTIVITY),
            Pending::Doctor => Some(&icons::STETHOSCOPE),
            Pending::TryConnecting => Some(&icons::PLUG),
            Pending::NewWindow => Some(&icons::APP_WINDOW),
            Pending::Rail(command) => Some(command.icon()),
            Pending::NewAlfonso(new_alfonso::Picked::Row(PlacePick::Project { .. })) => {
                Some(&icons::FOLDER)
            }
            Pending::NewAlfonso(new_alfonso::Picked::Row(PlacePick::AnotherComputer)) => {
                Some(&icons::MONITOR)
            }
            Pending::NewAlfonso(_) => Some(&icons::PLUS),
            Pending::NewProject(new_project::Picked::NewWorkspace) => Some(&icons::PLUS),
            Pending::NewProject(new_project::Picked::ReadAgain) => Some(&icons::REFRESH_CCW),
            Pending::Template(template) => Some(shell::page_icon(template)),
            Pending::Page(action) => Some(match action {
                PageAction::New => &icons::PLUS,
                PageAction::Rename => &icons::PENCIL,
                PageAction::Duplicate => &icons::COPY,
                PageAction::MoveLeft => &icons::CHEVRON_LEFT,
                PageAction::MoveRight => &icons::CHEVRON_RIGHT,
                PageAction::Close => &icons::X,
                PageAction::Lock => &icons::LOCK,
                PageAction::Unlock => &icons::LOCK_OPEN,
                PageAction::Reset | PageAction::Reopen => &icons::LAYOUT_GRID,
            }),
            _ => None,
        },
    };
    let lead = row()
        .size(20., 20.)
        .center()
        .children(creature.or_else(|| glyph.map(|glyph| icon(glyph, 15., p.ink_3))));
    // Keep the original question for search; the list reads as plain words.
    let shown_label = if matches!(entry.action, Pending::Command(Action::Ask(_))) {
        alfonso_core::panes::notices_panel::preview_words(&entry.label)
    } else {
        entry.label.clone()
    };
    let title = label(
        &shown_label,
        13.5,
        MEDIUM,
        if enabled { p.ink } else { p.ink_3 },
    );
    // A filter's or a step's names can be long: they give way, with their
    // row, rather than push its end out of sight.
    let filter_row = matches!(
        &entry.action,
        Pending::ArtifactsFilter(_) | Pending::NewAlfonso(_) | Pending::NewProject(_)
    );
    let title = if filter_row || matches!(&entry.action, Pending::Command(Action::Command { .. })) {
        title.min_w(0.).shrink().truncate()
    } else if entry.label_gives_way {
        title.truncate()
    } else {
        title
    };
    let live = match &entry.action {
        Pending::Command(Action::Command { chat, module, id }) => {
            crate::source::command_reads::known(s, chat).and_then(|(_, listed)| {
                let command = listed
                    .iter()
                    .find(|listed| &listed.module == module && &listed.command.id == id)?;
                let params = command_preview(s, &entry.action);
                Some(
                    chat_rules::preview_line(
                        &s.data.commands.all,
                        params.as_ref(),
                        &command.command.summary,
                    )
                    .0,
                )
            })
        }
        _ => None,
    };
    let detail = live.as_ref().or(entry.detail.as_ref()).map(|words| {
        let detail = label(words, 12.5, REGULAR, p.ink_3).key("command-detail");
        if entry.label_gives_way {
            detail
        } else {
            detail.grow(1.).truncate()
        }
    });
    let action = entry.action.clone();
    let version = list.version;
    let option = row().w_full();
    let option = if filter_row {
        option.min_w(0.).shrink()
    } else {
        option
    };
    option
        .h(ROW)
        .px(S10)
        .gap(S10)
        .center_y()
        .radius(7.)
        .fill(if selected {
            p.sheet_2
        } else {
            rune::Color::TRANSPARENT
        })
        .role("option")
        .label(shown_label)
        .disabled(!enabled)
        .focusable(enabled)
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .on_pointer_move_local(move |s: &mut App, _, tx| {
            if let Some(list) = opened_mut(s, tx.window_key())
                && list.version == version
                && list.selected != Some(pick)
            {
                // Revealing the clipped row would move a new row under the
                // resting pointer, causing a loop of hovers and scrolling.
                list.selected = Some(pick);
                tx.instant();
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| picked(s, action.clone(), tx))
        .child(lead)
        .child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(S10)
                .center_y()
                .child(title)
                .children(detail),
        )
        .child(
            row()
                .gap(S4)
                .children(entry.keys.iter().map(|k| crate::ui::key_cap(k, p))),
        )
}

/// Sets the search field of an open list before drawing a sample scene.
pub(crate) fn scene_query(s: &mut App, query: &str) {
    if let Some(list) = opened_mut(s, s.windows.first_id()) {
        list.edit = TextEdit::new(query);
        list.refresh();
    }
}
