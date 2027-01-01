//! The rows a window's command list and workspace picker share. Each app
//! supplies the views it can show, draws their rows and runs their actions.
//! Picking a chat command opens its sheet, a dialog that explains what the
//! command would do and lets the person confirm a run when one is offered.
//! Picking the row does not run the command.

use std::collections::HashSet;

use crate::dnd::{HoldChoice, HoldKind, When};
use crate::model::{Agent, Model, NeedsOrder, ago};
use crate::panes::{
    details_dialog::window::{Part, parts},
    needs,
    rail::{self, Choice, RailList},
};
use crate::wire::{Link, health::MODULES_COMMAND};

pub use crate::doctor::CALL_DOCTOR;

/// What opens the page that installs an MCP server, in the command list, the
/// Catalog and Settings alike.
pub const INSTALL_SERVER: &str = "Install MCP server\u{2026}";

/// Connection-related rows in Views. `Call the doctor` needs no link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionRow {
    Modules,
    Doctor,
}

impl ConnectionRow {
    pub fn label(self) -> &'static str {
        match self {
            Self::Modules => MODULES_COMMAND,
            Self::Doctor => CALL_DOCTOR,
        }
    }
}

pub fn connection_rows(link: &Link) -> impl Iterator<Item = ConnectionRow> {
    link.is_connected()
        .then_some(ConnectionRow::Modules)
        .into_iter()
        .chain([ConnectionRow::Doctor])
}

/// What leads a command's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    /// An Alfonso's creature, by Alfonso id.
    Creature(String),
    /// A bell for an ask or a device awaiting approval.
    Bell,
    /// The grid for workspaces.
    Workspace,
    /// The gear for Settings.
    Settings,
    /// A terminal icon for a module's chat command.
    Command,
    /// The rail icon for showing or hiding its names.
    Rail,
    /// A page or place's own icon, by view id.
    View(String),
    /// An empty slot before the words.
    Blank,
}

/// What a command does after the list closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open the ask with this id.
    Ask(String),
    /// Open the Computers place, where device approvals are answered.
    Computers,
    /// Show this Alfonso and put the caret in its message box if it has one.
    Alfonso(String),
    /// Open the details dialog about this Alfonso.
    Details(String),
    /// Open this page of its details.
    DetailsPage(String, Part),
    /// Open the retirement review, without retiring the Alfonso.
    Retire(String),
    /// Open the archive review, without starting an archive.
    Archive(String),
    /// Open the hire form for this project, by id.
    Hire(String),
    /// Set or end a hold on the Alfonso that was in view when the list opened.
    Hold {
        agent: String,
        kind: HoldKind,
        choice: HoldChoice,
    },
    /// Go to this page or place by view id.
    View(String),
    /// Show everything that needs the person in this view.
    Needs(String),
    /// Show this workspace on the rail, or every workspace for `None`.
    Workspace(Option<String>),
    /// Show or hide the rail's names.
    ToggleRail,
    /// Open Settings.
    Settings,
    /// Open the page that installs an MCP server.
    InstallServer,
    /// Open the import from Legacy Magic Context.
    Import049,
    /// Choose or download a speech model on the computer running the app.
    SpeechModel,
    /// Open a module's command sheet on this chat.
    Command {
        /// The software that runs the chat and its session id. The sheet
        /// stays with the chat that offered the command even if focus moves.
        chat: crate::wire::transcript::Key,
        /// The module's wire identifier, not the display name in the list.
        module: String,
        /// The command's identifier within that module.
        id: String,
    },
}

impl Action {
    /// Search words that are useful but do not belong in the visible row.
    pub fn aliases(&self) -> Option<&'static str> {
        match self {
            Self::Retire(_) => Some("delete remove end close down"),
            Self::Archive(_) => Some("save put away keep"),
            Self::Hold {
                kind: HoldKind::DoNotDisturb,
                ..
            } => Some("quiet dnd"),
            Self::Hold {
                kind: HoldKind::Sleep,
                ..
            } => Some("sleep wake hold"),
            Self::View(place) => place_words(place),
            Self::Import049 => Some("0.49 old plugin"),
            Self::SpeechModel => {
                Some("voice messages dictation microphone transcribe Parakeet Qwen")
            }
            _ => None,
        }
    }
}

/// What a person may type for a place whose own name doesn't say it: what it
/// lists, the names of its tabs, and the other word for the same thing. A
/// search takes the typed words as one piece of this text, so words that are
/// often typed together stand together.
fn place_words(place: &str) -> Option<&'static str> {
    Some(match place {
        "Analytics" => "budgets spending limits runs plans quota scores cost money",
        "Artifacts" => "files documents reports pages",
        "Backup & Restore" => "recovery key cloud copy",
        "Catalog" => "plugins skills personas mcp servers install apps",
        "Computers" => "phones apps account pair a phone sign in",
        "Permissions" => "allowed now access revoke history answers approvals",
        "Flows" => "automations schedules reminders",
        "Memories" => "memory notes magic context dreamer",
        "Projects & Workspaces" => "folders repositories github",
        "Rooms" => "channels group chats",
        "Sign-ins & keys" => {
            "sign in api keys passwords secrets sudo subscriptions providers recovery key passkey"
        }
        "Usage" => "plans quota limits reset tokens",
        crate::wire::health::STATUS_PAGE_PLACE => "health modules services errors",
        _ => return None,
    })
}

/// A name search is for showing that Alfonso. Offer writes when the search
/// also asks about holding notices, so they don't fill an ordinary name search.
pub fn searches_holds(query: &str) -> bool {
    query.split(|c: char| !c.is_alphanumeric()).any(|word| {
        ["disturb", "quiet", "dnd", "sleep", "wake", "hold"]
            .iter()
            .any(|key| word.eq_ignore_ascii_case(key))
    })
}

/// The hold commands for the Alfonso in view, added only to search results.
pub fn hold_rows(agent: &Agent) -> impl Iterator<Item = Row> + '_ {
    let row = move |kind, label, choice| {
        Row::new(
            label,
            Lead::Creature(agent.id.clone()),
            Action::Hold {
                agent: agent.id.clone(),
                kind,
                choice,
            },
        )
    };
    HoldKind::ALL.into_iter().flat_map(move |kind| {
        When::ALL
            .into_iter()
            .map(move |when| row(kind, when.command(kind, &agent.name), HoldChoice::Set(when)))
            .chain(kind.personal(&agent.dnd).then(|| {
                let label = match kind {
                    HoldKind::DoNotDisturb => format!("Turn off Do not disturb for {}", agent.name),
                    HoldKind::Sleep => format!("Wake {}", agent.name),
                };
                row(kind, label, HoldChoice::Clear)
            }))
    })
}

/// A search-only command for the Alfonso in view.
pub fn details_row(agent: &Agent) -> Row {
    Row::new(
        crate::panes::details_dialog::command_words(&agent.name),
        Lead::Creature(agent.id.clone()),
        Action::Details(agent.id.clone()),
    )
}

/// The heading over the commands that open one page of a Fonso's details.
pub const DETAILS_PAGES: &str = "Details";

/// Search-only commands for the pages of the details of the Fonso in view.
/// They stand in a section of their own after the others, so that typing
/// "permissions" still leads to the place of that name first. About is what
/// [`details_row`] opens, and whether there is a page about GitHub is known
/// only once the details are open.
pub fn details_page_rows(agent: &Agent, mail: bool) -> Section<Row> {
    let rows = parts(false, mail)
        .filter(|part| *part != Part::About)
        .map(|part| {
            Row::new(
                format!("{} of {}", part.words(), agent.name),
                Lead::Creature(agent.id.clone()),
                Action::DetailsPage(agent.id.clone(), part),
            )
        })
        .collect();
    Section::new(DETAILS_PAGES, rows)
}

/// A search-only command for the same retirement review as the details button.
pub fn retire_row(agent: &Agent) -> Row {
    Row::new(
        format!(
            "{}…",
            crate::panes::details_dialog::retire_title(&agent.name)
        ),
        Lead::Creature(agent.id.clone()),
        Action::Retire(agent.id.clone()),
    )
}

/// A search-only command for the same archive review as the details button.
pub fn archive_row(agent: &Agent) -> Row {
    Row::new(
        format!("{}…", crate::panes::archive::archive_button(&agent.name)),
        Lead::Creature(agent.id.clone()),
        Action::Archive(agent.id.clone()),
    )
}

/// A search-only command that hires an Alfonso into the project of the
/// Alfonso in view, so the keyboard reaches the hire form; none for an
/// Alfonso in no project.
pub fn hire_row(agent: &Agent) -> Option<Row> {
    let project = agent.project_id.clone()?;
    Some(
        Row::new("Hire a Fonso…", Lead::Blank, Action::Hire(project))
            .detail(format!("Into {}", agent.project)),
    )
}

/// A row of the command list, before an app draws it or attaches its action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<A = Action> {
    /// The creature, icon or blank space before its words.
    pub lead: Lead,
    /// The command's words.
    pub label: String,
    /// Quieter words that a search also matches.
    pub detail: Option<String>,
    /// The keys that run it, in the order their chips are drawn.
    pub keys: Vec<String>,
    /// Whether the command's words give way before the quieter words do.
    pub label_gives_way: bool,
    /// What picking the row does.
    pub action: A,
}

impl<A> Row<A> {
    /// Starts a row with no detail or keyboard shortcut shown.
    pub(crate) fn new(label: impl Into<String>, lead: Lead, action: A) -> Self {
        Self {
            lead,
            label: label.into(),
            detail: None,
            keys: Vec::new(),
            label_gives_way: false,
            action,
        }
    }

    /// Gives the row secondary text for display and search. All-whitespace
    /// text is treated as absent rather than taking room beside the label.
    pub(crate) fn detail(mut self, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.trim().is_empty()).then_some(detail);
        self
    }

    fn key(mut self, key: String) -> Self {
        self.keys.push(key);
        self
    }

    fn label_gives_way(mut self) -> Self {
        self.label_gives_way = true;
        self
    }
}

/// A section of the list, with its heading or none for rows shown alone.
/// Apps can use the same sections after attaching their own actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section<T = Row> {
    /// The heading, when the rows take one.
    pub title: Option<&'static str>,
    /// The rows in order before searching.
    pub entries: Vec<T>,
}

impl<T> Section<T> {
    /// Gives a list of rows a heading.
    pub fn new(title: &'static str, entries: Vec<T>) -> Self {
        Self {
            title: Some(title),
            entries,
        }
    }

    /// Lists rows without a heading.
    pub fn untitled(entries: Vec<T>) -> Self {
        Self {
            title: None,
            entries,
        }
    }

    /// Changes the rows without changing the section's heading or their order.
    pub fn with_entries<U>(self, map: impl FnMut(T) -> U) -> Section<U> {
        Section {
            title: self.title,
            entries: self.entries.into_iter().map(map).collect(),
        }
    }
}

/// Where the person can reach a page or place outside the command list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    /// A page with a tab in the title bar.
    Tab,
    /// A place on the rail, under the Alfonsos.
    Rail,
    /// A place elsewhere in the window, such as Asks.
    Elsewhere,
}

/// A page or place that can appear as a “Go to” row.
pub struct View<'a> {
    /// The view's stable id, for opening it and drawing its icon.
    pub id: &'a str,
    /// Its name on its tab or in the rail.
    pub title: &'a str,
    /// Where the person can reach it outside the list.
    pub kind: ViewKind,
    /// Whether the view is showing now.
    pub showing: bool,
}

/// A window's current choices when opening the command list.
pub struct Choices<'a> {
    /// The order the person chose for waiting asks.
    pub needs_order: NeedsOrder,
    /// The window's rail list: what its rail shows and in what order.
    pub rail: &'a RailList,
    /// Whether the rail shows its names.
    pub rail_open: bool,
    /// The printed label for Command on macOS and Control elsewhere.
    pub modifier: &'a str,
}

/// The shared sections: Asks, Alfonsos, Views, Places, Workspaces and
/// App. The app adds any of its own commands before opening the list.
pub fn sections(model: &Model, views: &[View<'_>], choices: Choices<'_>) -> [Section; 6] {
    let Choices {
        needs_order,
        rail,
        rail_open,
        modifier,
    } = choices;
    let listed = model.asks_in_order(needs_order);
    let needs: Vec<_> = listed
        .into_iter()
        .map(|ask| {
            let agent = model.agent(&ask.agent);
            let who = agent.map_or("No Fonso", |a| a.name.as_str());
            let lead = agent.map_or(Lead::Bell, |a| Lead::Creature(a.id.clone()));
            Row::new(ask.q.clone(), lead, Action::Ask(ask.id.clone()))
                .detail(format!("{who} \u{b7} {}", ago(model.now, ask.at)))
                .label_gives_way()
        })
        .collect();
    // The rail's Alfonsos get their number keys, in the order the rail
    // draws them. The other Alfonsos, those the rail's filter leaves out
    // and archived ones, are still searchable, so a filter never hides
    // them here.
    let mut listed = rail::order(model, rail);
    let on_rail = listed.len();
    let numbered: HashSet<&str> = listed.iter().map(|agent| agent.id.as_str()).collect();
    listed.extend(
        model
            .by_need()
            .into_iter()
            .filter(|agent| !numbered.contains(agent.id.as_str())),
    );
    let alfonsos = listed
        .into_iter()
        .enumerate()
        .map(|(place, agent)| {
            let row = Row::new(
                format!("Show {}", agent.name),
                Lead::Creature(agent.id.clone()),
                Action::Alfonso(agent.id.clone()),
            )
            .detail(agent.status.clone());
            if place < 9.min(on_rail) {
                row.key(format!("{modifier}{}", place + 1))
            } else {
                row
            }
        })
        .collect();
    let go_to = |kind| {
        views
            .iter()
            .filter(move |view| view.kind == kind)
            .map(|view| {
                let row = Row::new(
                    format!("Go to {}", view.title),
                    Lead::View(view.id.to_string()),
                    Action::View(view.id.to_string()),
                );
                if view.showing {
                    row.detail("Showing")
                } else {
                    row
                }
            })
    };
    let workspaces = model.workspaces();
    let mut spaces = Vec::new();
    // Every workspace is offered back whenever a filter is on, even with
    // one workspace or none in the fleet, so a choice can always be
    // cleared. Each workspace is offered only while there are several.
    if workspaces.len() > 1 || !rail.is_all() {
        spaces.push(workspace(
            "Show every workspace",
            None,
            showing(rail.is_all()),
        ));
    }
    if workspaces.len() > 1 {
        for space in workspaces {
            spaces.push(workspace(
                format!("Show {}", space.name),
                Some(&space.id),
                showing(only(rail, &space.id)),
            ));
        }
    }
    [
        Section::new(needs::TITLE, needs),
        Section::new("Fonsos", alfonsos),
        Section::new("Views", go_to(ViewKind::Tab).collect()),
        Section::new(
            "Places",
            go_to(ViewKind::Rail)
                .chain(go_to(ViewKind::Elsewhere))
                .collect(),
        ),
        Section::new("Workspaces", spaces),
        Section::new(
            "App",
            vec![
                Row::new("Open Settings", Lead::Settings, Action::Settings)
                    .key(format!("{modifier},")),
                Row::new(INSTALL_SERVER, Lead::Blank, Action::InstallServer),
                Row::new(
                    if rail_open {
                        "Collapse the rail"
                    } else {
                        "Expand the rail"
                    },
                    Lead::Rail,
                    Action::ToggleRail,
                )
                .key(format!("{modifier}\\")),
            ],
        ),
    ]
}

fn showing(show: bool) -> &'static str {
    if show { "Showing" } else { "" }
}

/// Whether the rail shows exactly the one whole workspace `id`, the only
/// choice a workspace's row marks as showing.
fn only(rail: &RailList, id: &str) -> bool {
    matches!(rail.choices.as_slice(), [Choice::Workspace(chosen)] if chosen == id)
}

fn workspace(label: impl Into<String>, id: Option<&str>, detail: impl Into<String>) -> Row {
    Row::new(
        label,
        Lead::Workspace,
        Action::Workspace(id.map(str::to_string)),
    )
    .detail(detail)
}

/// How many waiting asks the command list shows before anything is typed.
pub const NEEDS_SHOWN: usize = 5;

/// Before typing, keep the first few asks and every waiting device, followed
/// by a row for the Asks view when there are more asks. `draw_row` lets
/// an app attach its own action if its other rows already have actions.
pub fn brief<T>(
    mut sections: Vec<Section<T>>,
    asks: usize,
    needs_view: Option<&str>,
    draw_row: impl FnOnce(Row) -> T,
) -> Vec<Section<T>> {
    let Some(needs) = sections
        .first_mut()
        .filter(|section| section.title == Some(needs::TITLE))
    else {
        return sections;
    };
    if asks <= NEEDS_SHOWN {
        return sections;
    }
    let total = needs.entries.len();
    let devices = needs.entries.split_off(asks.min(total));
    needs.entries.truncate(NEEDS_SHOWN);
    needs.entries.extend(devices);
    if let Some(view) = needs_view {
        needs.entries.push(draw_row(Row::new(
            format!("Asks ({total})"),
            Lead::Bell,
            Action::Needs(view.to_string()),
        )));
    }
    sections
}

/// Once something is typed, list Alfonsos ahead of their asks, which also
/// match their names. The rest of the sections keep their order.
pub fn searched<T>(mut sections: Vec<Section<T>>) -> Vec<Section<T>> {
    if let Some(at) = sections
        .iter()
        .position(|section| section.title == Some("Fonsos"))
    {
        let alfonsos = sections.remove(at);
        sections.insert(0, alfonsos);
    }
    sections
}

/// The rows matching the query, ignoring case and outer whitespace, with
/// empty sections left out. In each section, matches at the start of a word
/// come before matches inside a word, then matches only in the quieter words.
/// Rows of equal rank keep their order.
///
/// The sections follow the same thought, since Return takes the first row: one
/// where a name matches comes before the asks, whose labels are whole
/// questions, and one that matches only in the quieter words comes last. So
/// "catalog" leads to the Catalog, not to a Fonso whose status mentions it.
pub fn filter<'a, T>(
    sections: &'a [Section<T>],
    query: &str,
    words: impl Fn(&T) -> (&str, Option<&str>),
) -> Vec<Section<&'a T>> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = sections
        .iter()
        .filter_map(|section| {
            let mut matches: Vec<_> = section
                .entries
                .iter()
                .filter_map(|row| {
                    let (label, detail) = words(row);
                    match_rank(label, detail, &query).map(|rank| (rank, row))
                })
                .collect();
            matches.sort_by_key(|(rank, _)| *rank);
            let place = match matches.first()?.0 {
                _ if query.is_empty() => 0,
                QUIETER => 2,
                _ if section.title == Some(needs::TITLE) => 1,
                _ => 0,
            };
            let section = Section {
                title: section.title,
                entries: matches.into_iter().map(|(_, row)| row).collect(),
            };
            Some((place, section))
        })
        .collect();
    found.sort_by_key(|(place, _)| *place);
    found.into_iter().map(|(_, section)| section).collect()
}

/// The rank of a row that matches only in its quieter words.
const QUIETER: u8 = 2;

fn match_rank(label: &str, detail: Option<&str>, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let label = label.to_lowercase();
    let mut held = false;
    for (at, _) in label.match_indices(query) {
        held = true;
        if label[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric())
        {
            return Some(0);
        }
    }
    if held {
        return Some(1);
    }
    detail
        .is_some_and(|words| words.to_lowercase().contains(query))
        .then_some(QUIETER)
}

/// Moves the highlight through the matching rows (not the headings), wrapping
/// at either end. With no highlight, Down starts at the first row and Up at
/// the last; with no rows, there is nothing to highlight.
pub fn select_by(selected: Option<usize>, len: usize, step: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let at = selected.unwrap_or(if step >= 0 { len - 1 } else { 0 });
    Some((at as isize + step).rem_euclid(len as isize) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retire_and_archive_reviews_match_everyday_words_without_displacing_project_removal() {
        let agent = crate::dnd::test_agent();
        let retire = retire_row(&agent);
        let archive = archive_row(&agent);
        assert_eq!(retire.action, Action::Retire(agent.id.clone()));
        assert_eq!(archive.action, Action::Archive(agent.id.clone()));
        let sections = [
            Section::new("Fonsos", vec![retire, archive]),
            Section::new(
                "Projects",
                vec![Row::new("Remove project…", Lead::Blank, Action::Settings)],
            ),
        ];
        for (query, expected) in [
            ("retire", "Retire Clio…"),
            ("delete", "Retire Clio…"),
            ("remove", "Retire Clio…"),
            ("end", "Retire Clio…"),
            ("close down", "Retire Clio…"),
            ("archive", "Archive Clio…"),
            ("save", "Archive Clio…"),
            ("put away", "Archive Clio…"),
            ("keep", "Archive Clio…"),
        ] {
            let found = filter(&sections, query, |r| (&r.label, r.action.aliases()));
            assert!(
                found
                    .iter()
                    .flat_map(|s| &s.entries)
                    .any(|row| row.label == expected),
                "{query}"
            );
        }
        let found = filter(&sections, "remove project", |r| {
            (&r.label, r.action.aliases())
        });
        assert_eq!(found[0].entries[0].label, "Remove project…");
    }

    #[test]
    fn a_details_page_is_found_by_its_name_after_the_place_of_the_same_name() {
        let agent = crate::dnd::test_agent();
        let place = Action::View("Permissions".into());
        let places = Section::new("Places", vec![Row::new("Permissions", Lead::Blank, place)]);
        let sections = [places, details_page_rows(&agent, true)];
        let found = |query: &str| {
            filter(&sections, query, |row| (&row.label, row.action.aliases()))
                .into_iter()
                .flat_map(|section| section.entries)
                .map(|row| row.label.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(found("mail"), ["Mail of Clio"]);
        let permissions = found("permissions");
        assert_eq!(permissions[0], "Permissions");
        assert!(permissions.contains(&"Permissions of Clio".to_owned()));
        assert!(found("about of").is_empty() && found("github of").is_empty());

        let without = details_page_rows(&agent, false);
        assert!(
            without
                .entries
                .iter()
                .all(|row| row.label != "Mail of Clio")
        );
    }

    #[test]
    fn installing_a_server_is_offered_by_the_words_every_place_uses() {
        let sections = listed(&placed(true), &RailList::default());
        let row = sections[5]
            .entries
            .iter()
            .find(|row| row.action == Action::InstallServer)
            .expect("the command is under App");
        assert_eq!(row.label, "Install MCP server\u{2026}");
        assert_eq!(filter(&sections, "mcp", |row| (&row.label, None)).len(), 1);
    }

    #[test]
    fn dnd_hold_rows_match_each_search_word_and_only_clear_the_personal_layer() {
        let mut agent = crate::dnd::test_agent();
        agent
            .dnd
            .push(crate::model::DndLayer::until("user_fleet", 2));
        assert_eq!(
            hold_rows(&agent)
                .filter(|row| matches!(
                    row.action,
                    Action::Hold {
                        kind: HoldKind::DoNotDisturb,
                        ..
                    }
                ))
                .count(),
            3
        );
        agent
            .dnd
            .push(crate::model::DndLayer::until("user_agent", 2));
        let section = [Section::untitled(hold_rows(&agent).collect())];
        for query in ["disturb", "quiet", "dnd"] {
            assert!(searches_holds(query));
            let result = filter(&section, query, |r| (&r.label, r.action.aliases()));
            let words: Vec<_> = result[0]
                .entries
                .iter()
                .map(|row| row.label.as_str())
                .collect();
            assert_eq!(
                words,
                [
                    "Do not disturb Clio for 1 hour",
                    "Do not disturb Clio until 08:00",
                    "Do not disturb Clio until I turn it off",
                    "Turn off Do not disturb for Clio"
                ]
            );
        }
        assert!(searches_holds("Do not disturb Clio for 1 hour"));
        assert!(!searches_holds("Clio"));
    }

    #[test]
    fn dnd_sleep_commands_are_search_only_and_wake_names_the_persons_claim() {
        use crate::model::{DndLayer, HoldClaim};
        let mut agent = crate::dnd::test_agent();
        let mut sleep = DndLayer::until("move_hold", 1000);
        for personal in [false, true] {
            sleep.held_by.push(HoldClaim {
                claim: if personal { "person" } else { "restart" }.into(),
                until_ms: None,
            });
            agent.dnd = vec![sleep.clone()];
            let section = [Section::untitled(hold_rows(&agent).collect())];
            for query in ["sleep", "wake", "hold"] {
                assert!(searches_holds(query));
                let result = filter(&section, query, |r| (&r.label, r.action.aliases()));
                let mut expected = vec![
                    "Sleep Clio for 1 hour",
                    "Sleep Clio until 08:00",
                    "Sleep Clio until I wake it",
                ];
                if personal {
                    expected.push("Wake Clio");
                }
                let found: Vec<_> = result[0]
                    .entries
                    .iter()
                    .map(|row| row.label.as_str())
                    .collect();
                assert_eq!(found.len(), expected.len());
                assert!(
                    expected.iter().all(|word| found.contains(word)),
                    "{query}: {found:?}"
                );
            }
        }
        assert!(!searches_holds(""));
    }

    #[test]
    fn doctor_command_is_offered_with_and_without_a_link() {
        for (link, expected) in [
            (Link::Connecting, vec!["Call the doctor"]),
            (Link::Unavailable("no link".into()), vec!["Call the doctor"]),
            (
                Link::Recovery(crate::wire::recognition::Recovery::Installed),
                vec!["Call the doctor"],
            ),
            (
                Link::Connected {
                    modules: 1,
                    ready: 1,
                },
                vec![MODULES_COMMAND, "Call the doctor"],
            ),
        ] {
            assert_eq!(
                connection_rows(&link)
                    .map(ConnectionRow::label)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn before_anything_is_typed_the_palette_lists_a_few_asks_then_the_devices_and_everything() {
        let entry = |label: &str| Row::new(label, Lead::Blank, Action::Settings);
        let needs = (1..=8)
            .map(|n| entry(&format!("Ask {n}")))
            .chain([entry("Device")])
            .collect();
        let sections = vec![
            Section::new("Asks", needs),
            Section::new("Fonsos", vec![entry("Show Abel")]),
        ];
        let short = brief(sections, 8, Some("Asks"), std::convert::identity);
        let labels: Vec<&str> = short[0].entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Ask 1", "Ask 2", "Ask 3", "Ask 4", "Ask 5", "Device", "Asks (9)"
            ]
        );
        assert_eq!(short[1].entries.len(), 1, "the other sections stay whole");
        // A few asks list whole, with nothing added.
        let few = brief(
            vec![Section::new("Asks", vec![entry("Ask 1"), entry("Ask 2")])],
            2,
            Some("Asks"),
            std::convert::identity,
        );
        assert_eq!(few[0].entries.len(), 2);
    }

    /// Return takes the first row, so a name goes before a question that
    /// mentions the word, and both before a Fonso whose status does.
    #[test]
    fn a_name_that_matches_leads_over_a_question_and_a_status_that_mention_it() {
        let entry = |label: &str| Row::new(label, Lead::Blank, Action::Settings);
        let sections = searched(vec![
            Section::new(
                needs::TITLE,
                vec![entry("Should the catalog show logos?").detail("Hazel")],
            ),
            Section::new(
                "Fonsos",
                vec![entry("Hazel").detail("The catalog build waits")],
            ),
            Section::new("Places", vec![entry("Catalog")]),
        ]);
        let first = |query: &str| -> Vec<String> {
            filter(&sections, query, |row| (&row.label, row.detail.as_deref()))
                .iter()
                .map(|section| section.entries[0].label.clone())
                .collect()
        };
        assert_eq!(
            first("catalog"),
            ["Catalog", "Should the catalog show logos?", "Hazel"]
        );
        assert_eq!(first("haz"), ["Hazel", "Should the catalog show logos?"]);
        assert_eq!(first("logos"), ["Should the catalog show logos?"]);
        assert_eq!(
            first(""),
            ["Hazel", "Should the catalog show logos?", "Catalog"]
        );
    }

    #[test]
    fn a_place_is_found_by_what_it_lists() {
        let view = |id: &str| Action::View(id.into());
        let row = |id: &str| Row::new(format!("Go to {id}"), Lead::Blank, view(id));
        let places = [Section::new(
            "Places",
            vec![
                row("Catalog"),
                row("Computers"),
                row("Permissions"),
                row("Analytics"),
                row("Memories"),
                row("Flows"),
                row("Sign-ins & keys"),
            ],
        )];
        for (query, place) in [
            ("permission", "Permissions"),
            ("revoke", "Permissions"),
            ("pair a phone", "Computers"),
            ("budgets", "Analytics"),
            ("Spending", "Analytics"),
            ("plugins", "Catalog"),
            ("memory", "Memories"),
            ("automations", "Flows"),
            ("api key", "Sign-ins & keys"),
            ("password", "Sign-ins & keys"),
            ("sudo", "Sign-ins & keys"),
        ] {
            let found = filter(&places, query, |row| (&row.label, row.action.aliases()));
            let [section] = &found[..] else {
                panic!("{query}: one section is found");
            };
            let found: Vec<_> = section.entries.iter().map(|row| &row.action).collect();
            assert_eq!(found, [&view(place)], "{query}");
        }
    }

    /// The words stand under a place's id, so a place that gets another one
    /// must take its words along.
    #[test]
    fn every_place_but_settings_and_the_old_needs_list_has_words() {
        let without: Vec<_> = crate::views::places()
            .into_iter()
            .map(|(name, ..)| name)
            .filter(|name| place_words(name).is_none())
            .collect();
        assert_eq!(without, [crate::panes::needs::SAVED_PLACE_ID, "Settings"]);
    }

    #[test]
    fn a_search_lists_the_alfonsos_before_what_needs_the_person() {
        let entry = |label: &str| Row::new(label, Lead::Blank, Action::Settings);
        let sections = vec![
            Section::new("Asks", vec![entry("Ask from Clio")]),
            Section::new("Fonsos", vec![entry("Show Clio")]),
            Section::new("Views", vec![entry("Show Focus")]),
        ];
        let titles: Vec<_> = searched(sections)
            .iter()
            .map(|section| section.title)
            .collect();
        assert_eq!(titles, [Some("Fonsos"), Some("Asks"), Some("Views")]);
    }

    /// The sample fleet with its first three Alfonsos in workspace `a`, in
    /// project `p`, and the rest in workspace `b`, or all in `a` when
    /// `one` is set.
    fn placed(one: bool) -> Model {
        let mut model = Model::sample(0);
        for (at, agent) in model.agents.iter_mut().enumerate() {
            let (id, name) = if at < 3 || one {
                ("a", "Alder")
            } else {
                ("b", "Birch")
            };
            agent.workspace = Some(crate::model::Workspace {
                id: id.into(),
                name: name.into(),
            });
            if at < 3 {
                agent.project_id = Some("p".into());
                agent.project = "Pine".into();
            }
        }
        model
    }

    fn listed(model: &Model, rail: &RailList) -> [Section; 6] {
        sections(
            model,
            &[],
            Choices {
                needs_order: NeedsOrder::default(),
                rail,
                rail_open: false,
                modifier: "⌘",
            },
        )
    }

    /// Each row of the Workspaces section, with what its detail says.
    fn workspace_rows(model: &Model, rail: &RailList) -> Vec<(String, String)> {
        listed(model, rail)[4]
            .entries
            .iter()
            .map(|row| (row.label.clone(), row.detail.clone().unwrap_or_default()))
            .collect()
    }

    fn chosen(choices: Vec<Choice>) -> RailList {
        RailList {
            sort: rail::Sort::Name,
            choices,
        }
    }

    /// With a filter on, every workspace is offered back even where the
    /// fleet has one workspace or none, so the filter can always be
    /// cleared; each workspace is offered only while there are several.
    #[test]
    fn show_every_workspace_is_offered_whenever_a_filter_is_on() {
        let one = placed(true);
        assert!(workspace_rows(&one, &RailList::default()).is_empty());
        assert_eq!(
            workspace_rows(&one, &chosen(vec![Choice::Project("p".into())])),
            [("Show every workspace".to_owned(), String::new())]
        );
        let none = Model::sample(0);
        assert!(none.workspaces().is_empty());
        assert_eq!(
            workspace_rows(&none, &chosen(vec![Choice::Workspace("gone".into())])),
            [("Show every workspace".to_owned(), String::new())]
        );
        let action = &listed(&none, &chosen(vec![Choice::NoWorkspace]))[4].entries[0].action;
        assert_eq!(*action, Action::Workspace(None));
    }

    /// A row says Showing only where the rail shows exactly what it would:
    /// every workspace with no filter, or that workspace chosen alone.
    #[test]
    fn a_workspace_row_shows_showing_only_on_an_exact_match() {
        let two = placed(false);
        let showing = |rail: &RailList| -> Vec<String> {
            workspace_rows(&two, rail)
                .into_iter()
                .filter(|(_, detail)| detail == "Showing")
                .map(|(label, _)| label)
                .collect()
        };
        assert_eq!(
            showing(&RailList::default()),
            ["Show every workspace".to_owned()]
        );
        assert_eq!(
            showing(&chosen(vec![Choice::Workspace("a".into())])),
            ["Show Alder".to_owned()]
        );
        for partial in [
            vec![Choice::Workspace("a".into()), Choice::Project("p".into())],
            vec![Choice::Project("p".into())],
            vec![Choice::Workspace("a".into()), Choice::Workspace("b".into())],
        ] {
            assert!(showing(&chosen(partial.clone())).is_empty(), "{partial:?}");
        }
    }

    /// For each sort, the number keys go to the rail's Alfonsos in the order
    /// the rail draws them, and the Alfonsos the filter leaves out are still
    /// listed, with no key.
    #[test]
    fn the_rails_alfonsos_take_the_number_keys_in_its_order_for_each_sort() {
        let model = placed(false);
        for sort in [rail::Sort::Asks, rail::Sort::Name, rail::Sort::Project] {
            for choices in [Vec::new(), vec![Choice::Workspace("b".into())]] {
                let list = RailList {
                    sort,
                    choices: choices.clone(),
                };
                let on_rail: Vec<String> = rail::order(&model, &list)
                    .iter()
                    .map(|agent| format!("Show {}", agent.name))
                    .collect();
                let sections = listed(&model, &list);
                let rows = &sections[1].entries;
                let keyed: Vec<String> = rows
                    .iter()
                    .filter(|row| !row.keys.is_empty())
                    .map(|row| row.label.clone())
                    .collect();
                let nine = on_rail.len().min(9);
                assert_eq!(keyed, on_rail[..nine], "{sort:?} {choices:?}");
                for (at, row) in rows.iter().take(nine).enumerate() {
                    assert_eq!(row.keys, [format!("⌘{}", at + 1)]);
                }
                assert_eq!(rows.len(), model.agents.len(), "everyone is searchable");
            }
        }
    }
}
