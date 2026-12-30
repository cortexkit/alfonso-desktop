//! The details as a window with pages at the left: which pages there are and
//! in what order, the number beside each, which keys go from one to the next,
//! and the words that belong to the window itself.

use super::elsewhere::Away;
use crate::panes::persona_config::{Draft, Tab};
use crate::wire::ability_access::Ability;
use crate::wire::agent_configuration::{Configuration, Kind, SkillMode, SkillReasonCode};
use crate::wire::plugin_access::Access;

/// The window's size, whichever page it shows, and the room it leaves to the
/// app's window on each side.
pub const WIDTH: f32 = 970.;
pub const HEIGHT: f32 = 650.;
pub const CLEAR: f32 = 24.;
/// In an app window narrower than this, the column at the left holds only
/// pictures, so that the shown page keeps its room.
pub const NARROW: f32 = 860.;

pub const BACK: &str = "Back";
pub const PAGE_HINT: &str = "Page";
pub const INTO_HINT: &str = "Into the page";
pub const CLOSE_HINT: &str = "Close";

pub const NAME_AND_AVATAR: &str = "Name and avatar";
pub const CHANGE: &str = "Change\u{2026}";
pub const CHANGE_AVATAR: &str = "Change avatar\u{2026}";
pub const SWITCH: &str = "Switch\u{2026}";
pub const QUESTIONS: &str = "When you don\u{2019}t answer a question";
pub const FROM_SETTINGS: &str = "From Settings";
pub const USE_SETTINGS: &str = "Use Settings\u{2019} level";
pub const OPEN: &str = "Open";
pub const NO_PROJECT: &str = "No project";
pub const STARTS: &str = "Where it starts";
pub const NO_PURPOSE: &str = "No purpose yet";
/// The heading over the plugins on the page of abilities.
pub const SERVICES: &str = "Services";
/// Leads to where abilities come from.
pub const ADD_ABILITY: &str = "Add an ability\u{2026}";
/// Under the list of abilities: when a change counts. A switch turned off
/// ends the access with the save itself, not with the next message.
pub const ABILITIES_COUNT: &str =
    "Changes count once you save them. Turning something off stops its access at once.";
/// The way from a service's row to all the Catalog says of it.
pub const IN_CATALOG: &str = "Open in the Catalog";
/// In the opened row of a service on another computer, which this computer's
/// Catalog says nothing of.
pub const NOTHING_MORE: &str = "There is nothing more about it on this computer.";
pub const SEARCH: &str = "Search";
pub const NOTHING_FOUND: &str = "Nothing in this list matches.";
/// What the dot of a changed row and of its page says.
pub const NOT_SAVED: &str = "Not saved yet";
/// How many rows the list of abilities may have before it gets a search.
const LOOKED_THROUGH: usize = 12;

/// Whether a list of `rows` abilities has a search over it.
pub fn searches(rows: usize) -> bool {
    rows > LOOKED_THROUGH
}

/// Whether a row with these words is among what `typed` looks for: every word
/// typed is somewhere in them.
pub fn matches(typed: &str, words: &[&str]) -> bool {
    let words = words.join(" ").to_lowercase();
    typed
        .to_lowercase()
        .split_whitespace()
        .all(|part| words.contains(part))
}

/// In place of the services where there are none: on this computer, or on the
/// paired one `there`, by its name when it has one to show.
pub fn no_services(there: Option<Option<&str>>) -> String {
    let at = match there {
        None => "this computer",
        Some(name) => name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(super::elsewhere::ANOTHER_COMPUTER),
    };
    format!("No service is added on {at} yet.")
}

/// What a screen reader says of the arrow that opens the row `title`.
pub fn more_about(title: &str) -> String {
    format!("More about {title}")
}

/// The order in which the list shows `listed`, the ids with whether each is
/// on. `held` is the order since the page opened: it stands, whatever was
/// switched meanwhile, and what is new comes after it. Before there is one,
/// those that are on come first.
pub fn in_order(held: &[String], listed: &[(&str, bool)]) -> Vec<String> {
    let known = held
        .iter()
        .filter(|id| listed.iter().any(|(listed, _)| listed == id))
        .cloned();
    let new = |on: bool| {
        listed
            .iter()
            .filter(move |(id, is_on)| *is_on == on && !held.iter().any(|held| held == id))
            .map(|(id, _)| (*id).to_owned())
    };
    known.chain(new(true)).chain(new(false)).collect()
}

/// The question before the window closes over `count` changes.
pub fn not_saved(count: usize) -> String {
    match count {
        1 => "1 change isn\u{2019}t saved.".to_owned(),
        count => format!("{count} changes aren\u{2019}t saved."),
    }
}

/// What a screen reader says of the slider while the Fonso follows Settings,
/// which stand at `level`.
pub fn from_settings_at(level: impl std::fmt::Display) -> String {
    format!("{FROM_SETTINGS}, {level}")
}

/// The title over how a retirement ended, once there is nothing to ask.
pub const RETIREMENT: &str = "Retirement";
pub const OPEN_MEMORIES: &str = "Open its memories";
pub const ARCHIVING: &str = "Archiving\u{2026}";
pub const SAVE_HINT: &str = "Save";

/// The question before typed words go with the page they stand on.
pub const LEAVE_TITLE: &str = "Throw away what you typed?";
pub const LEAVE_DETAIL: &str = "It isn\u{2019}t saved yet.";
pub const KEEP_EDITING: &str = "Keep editing";
pub const THROW_AWAY: &str = "Throw away";

pub const DISCARD: &str = "Discard";

/// One page of the window, as the list at the left names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    About,
    Abilities,
    Mail,
    Skills,
    Automations,
    Permissions,
    Folders,
    GitHub,
    Memory,
    Tools,
    Workers,
}

impl Part {
    pub const ALL: [Self; 11] = [
        Self::About,
        Self::Abilities,
        Self::Mail,
        Self::Skills,
        Self::Automations,
        Self::Permissions,
        Self::Folders,
        Self::GitHub,
        Self::Memory,
        Self::Tools,
        Self::Workers,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::About => "About",
            Self::Abilities => "Abilities",
            Self::Mail => super::mail::MAIL,
            Self::Skills => "Skills",
            Self::Automations => "Automations",
            Self::Permissions => "Permissions",
            Self::Folders => "Folders",
            Self::GitHub => "GitHub",
            Self::Memory => "Memory",
            Self::Tools => "Tools",
            Self::Workers => "Workers",
        }
    }

    /// The part of what the Fonso is made of that the page shows. Abilities
    /// has the plugins' above the abilities'.
    pub fn tab(self) -> Option<Tab> {
        match self {
            Self::Abilities => Some(Tab::Abilities),
            Self::Skills => Some(Tab::Skills),
            Self::Automations => Some(Tab::Flows),
            Self::Tools => Some(Tab::Tools),
            Self::Workers => Some(Tab::Workers),
            Self::About
            | Self::Mail
            | Self::Permissions
            | Self::Folders
            | Self::GitHub
            | Self::Memory => None,
        }
    }

    /// The page that shows `tab`.
    pub fn of(tab: Tab) -> Self {
        match tab {
            Tab::Abilities => Self::Abilities,
            Tab::Skills => Self::Skills,
            Tab::Flows => Self::Automations,
            Tab::Tools => Self::Tools,
            Tab::Workers => Self::Workers,
        }
    }

    /// The first page under the thin line in the list.
    pub fn starts_group(self) -> bool {
        self == Self::Tools
    }
}

/// A Fonso's GitHub page and the receiving page each need their own offer.
pub fn parts(github: bool, mail: bool) -> impl Iterator<Item = Part> + Clone {
    Part::ALL.into_iter().filter(move |part| match part {
        Part::GitHub => github,
        Part::Mail => mail,
        _ => true,
    })
}

/// The page above or below `at` in the list, which ends at its ends.
pub fn beside(at: Part, down: bool, github: bool, mail: bool) -> Part {
    let list: Vec<Part> = parts(github, mail).collect();
    let now = list.iter().position(|part| *part == at).unwrap_or(0);
    let to = if down {
        (now + 1).min(list.len() - 1)
    } else {
        now.saturating_sub(1)
    };
    list[to]
}

/// The page the digit `key` opens while the list has the keyboard.
pub fn by_digit(key: &str, github: bool, mail: bool) -> Option<Part> {
    let at: usize = key.parse().ok().filter(|at| (1..=9).contains(at))?;
    parts(github, mail).nth(at - 1)
}

/// How many skills reach the Fonso now, whether its persona asks for them or
/// not. None where the read doesn't list what is installed: its other list
/// names only what the persona wants.
pub fn skills_on(config: &Configuration) -> Option<usize> {
    let inventory = config.skill_inventory.as_ref()?;
    Some(
        inventory
            .items
            .iter()
            .filter(|skill| {
                let mode = skill.effective.as_ref().and_then(|choice| choice.known());
                matches!(mode, Some(SkillMode::Search | SkillMode::Pinned))
                    && skill.reason_code != Some(SkillReasonCode::NotInstalled)
            })
            .count(),
    )
}

/// How many abilities are on, services and this computer's own together:
/// known only once both lists are.
pub fn abilities_on(plugins: Option<&[Access]>, abilities: Option<&[Ability]>) -> Option<usize> {
    abilities_on_except(plugins, abilities, &[])
}

/// A tool can keep its own permission while a separate setting turns it off.
pub fn abilities_on_except(
    plugins: Option<&[Access]>,
    abilities: Option<&[Ability]>,
    off: &[&str],
) -> Option<usize> {
    use crate::wire::{ability_access, plugin_access};
    let plugins = plugins?
        .iter()
        .filter(|plugin| {
            plugin.state == plugin_access::State::Granted && !off.contains(&plugin.package.as_str())
        })
        .count();
    let abilities = abilities?
        .iter()
        .filter(|ability| {
            ability.state == ability_access::State::Granted
                && !off.contains(&ability.ability.as_str())
        })
        .count();
    Some(plugins + abilities)
}

/// Where a Fonso on another computer is, under its name, and whether that
/// computer can't be reached now.
pub fn place(away: &Away<'_>) -> (String, bool) {
    let computer = away.computer();
    if away.waiting() {
        (format!("{computer} doesn\u{2019}t answer"), true)
    } else {
        (format!("on {computer}"), false)
    }
}

/// The line under its project's name.
pub fn project_line(workspace: Option<&str>) -> String {
    match workspace.filter(|name| !name.is_empty()) {
        Some(name) => format!("Its project, in the workspace {name}"),
        None => "Its project".to_owned(),
    }
}

/// The line under its persona's name: where that comes from, when it is known.
pub fn persona_line(source: Option<&str>) -> String {
    match source {
        Some(source) => format!("Its persona \u{b7} {source}"),
        None => "Its persona".to_owned(),
    }
}

/// The line under the computer it works on.
pub fn computer_line(here: bool) -> &'static str {
    if here {
        "Works on this computer"
    } else {
        "Where it works"
    }
}

/// The line under its name, beside "Name and avatar".
pub fn name_line(name: &str, kind: Option<&str>) -> String {
    match kind {
        Some(kind) => format!("{name}, one of the {kind} ones"),
        None => name.to_owned(),
    }
}

pub fn harness_title(name: &str) -> String {
    format!("Switch what {name} runs on")
}

pub fn computer_title(name: &str) -> String {
    format!("Move {name} to another computer")
}

pub fn list_label(name: &str) -> String {
    format!("Pages about {name}")
}

/// What the bar says once every change is saved.
pub fn saved(name: &str) -> String {
    format!("Saved. It counts from {name}\u{2019}s next message.")
}

/// A checked on-demand kind is available to set up, not a running copy.
pub fn saved_on_demand(name: &str, enabled: &[String]) -> String {
    let what = match enabled {
        [] => return saved(name),
        // A title can be a plural, such as "GitHub CI failures", so no article.
        [one] => format!("\u{201c}{one}\u{201d}"),
        [one, two] => format!("\u{201c}{one}\u{201d} and \u{201c}{two}\u{201d}"),
        more => format!("{} more automations", more.len()),
    };
    format!("Saved. {name} can set up {what} from its next message on. Ask {name} for it.")
}

/// The titles of what `draft` changes, in the order the pages show them, for
/// the help of the bar's count.
pub fn changed_titles(draft: &Draft) -> Vec<String> {
    let edited = draft.edited();
    let mut titles: Vec<String> = draft
        .skill_changes()
        .iter()
        .filter_map(|change| {
            let inventory = edited.skill_inventory.as_ref()?;
            let skill = inventory.items.iter().find(|skill| skill.id == change.id)?;
            Some(skill.title.clone())
        })
        .collect();
    let changes = draft.changes();
    for kind in [Kind::Skill, Kind::Flow, Kind::Capability] {
        for change in changes.iter().filter(|change| change.kind == kind) {
            let id = change.id.as_str();
            let title = match kind {
                Kind::Skill => edited
                    .skills()
                    .find(|skill| skill.id == id)
                    .map(|skill| &skill.title),
                Kind::Flow => edited
                    .flows()
                    .find(|flow| flow.package == id)
                    .map(|flow| &flow.title),
                Kind::Capability => edited
                    .capabilities()
                    .find(|capability| capability.tag == id)
                    .map(|capability| &capability.title),
            };
            titles.extend(title.cloned());
        }
    }
    titles
}

/// The pages with something of `draft` on them.
pub fn changed_tabs(draft: &Draft) -> impl Iterator<Item = Tab> {
    let changes = draft.changes();
    let any = |kind| changes.iter().any(|change| change.kind == kind);
    [
        (
            Tab::Skills,
            !draft.skill_changes().is_empty() || any(Kind::Skill),
        ),
        (Tab::Flows, any(Kind::Flow)),
        (Tab::Tools, any(Kind::Capability)),
    ]
    .into_iter()
    .filter_map(|(tab, changed)| changed.then_some(tab))
}

/// The first page with something of `draft` on it, for a refusal of the
/// changes as a whole.
pub fn first_changed(draft: &Draft) -> Option<Tab> {
    changed_tabs(draft).next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_leaves_github_out_where_a_fonso_has_none() {
        let with: Vec<Part> = parts(true, true).collect();
        assert_eq!(with, Part::ALL);
        let without: Vec<&str> = parts(false, false).map(Part::words).collect();
        assert_eq!(
            without,
            [
                "About",
                "Abilities",
                "Skills",
                "Automations",
                "Permissions",
                "Folders",
                "Memory",
                "Tools",
                "Workers"
            ]
        );
    }

    #[test]
    fn the_arrows_stop_at_the_lists_ends_and_step_over_a_missing_page() {
        assert_eq!(beside(Part::About, false, true, false), Part::About);
        assert_eq!(beside(Part::Workers, true, true, false), Part::Workers);
        assert_eq!(beside(Part::Folders, true, true, false), Part::GitHub);
        assert_eq!(beside(Part::Folders, true, false, false), Part::Memory);
        assert_eq!(beside(Part::Memory, false, false, false), Part::Folders);
        assert_eq!(beside(Part::Abilities, true, false, true), Part::Mail);
    }

    #[test]
    fn a_digit_opens_the_page_at_its_place_and_no_other() {
        assert_eq!(by_digit("1", true, false), Some(Part::About));
        assert_eq!(by_digit("5", true, false), Some(Part::Permissions));
        assert_eq!(by_digit("5", false, false), Some(Part::Permissions));
        assert_eq!(by_digit("9", true, false), Some(Part::Tools));
        assert_eq!(by_digit("9", false, false), Some(Part::Workers));
        assert_eq!(by_digit("7", false, false), Some(Part::Memory));
        assert_eq!(by_digit("3", false, true), Some(Part::Mail));
        for key in ["0", "10", "a", ""] {
            assert_eq!(by_digit(key, true, false), None, "{key}");
        }
    }

    #[test]
    fn every_page_of_what_it_is_made_of_leads_back_to_itself() {
        for part in Part::ALL {
            if let Some(tab) = part.tab() {
                assert_eq!(Part::of(tab), part);
            }
        }
    }

    #[test]
    fn a_count_that_is_only_half_known_is_not_known() {
        assert_eq!(abilities_on(Some(&[]), None), None);
        assert_eq!(abilities_on(None, Some(&[])), None);
        assert_eq!(abilities_on(Some(&[]), Some(&[])), Some(0));
    }

    #[test]
    fn those_that_are_on_come_first_and_then_nothing_moves() {
        let first = in_order(&[], &[("a", false), ("b", true), ("c", false), ("d", true)]);
        assert_eq!(first, ["b", "d", "a", "c"]);
        let switched = in_order(
            &first,
            &[("new", true), ("a", true), ("b", false), ("d", true)],
        );
        assert_eq!(switched, ["b", "d", "a", "new"], "c is gone, new is last");
    }

    #[test]
    fn a_search_finds_every_typed_word_wherever_it_stands() {
        assert!(!searches(12) && searches(13));
        let words = ["Google Calendar", "Finds free times"];
        assert!(matches("", &words) && matches("times google", &words));
        assert!(!matches("google mail", &words));
    }

    #[test]
    fn closing_counts_what_would_be_lost() {
        assert_eq!(not_saved(1), "1 change isn\u{2019}t saved.");
        assert_eq!(not_saved(3), "3 changes aren\u{2019}t saved.");
    }

    #[test]
    fn saved_on_demand_words_describe_setup_not_running() {
        let flows = ["Daily check-in", "GitHub CI failures", "Review reminders"].map(str::to_owned);
        assert_eq!(
            saved_on_demand("Bob", &flows[..0]),
            "Saved. It counts from Bob’s next message."
        );
        assert_eq!(
            saved_on_demand("Bob", &flows[..1]),
            "Saved. Bob can set up “Daily check-in” from its next message on. Ask Bob for it."
        );
        assert_eq!(
            saved_on_demand("Bob", &flows[..2]),
            "Saved. Bob can set up “Daily check-in” and “GitHub CI failures” from its next message on. Ask Bob for it."
        );
        assert_eq!(
            saved_on_demand("Bob", &flows),
            "Saved. Bob can set up 3 more automations from its next message on. Ask Bob for it."
        );
    }

    #[test]
    fn a_fonso_elsewhere_says_where_and_whether_it_answers() {
        assert_eq!(
            place(&Away::new(Some("laptop"), false)),
            ("on laptop".to_owned(), false)
        );
        assert_eq!(
            place(&Away::new(Some("laptop"), true)),
            ("laptop doesn\u{2019}t answer".to_owned(), true)
        );
        assert_eq!(
            place(&Away::new(None, false)).0,
            "on another computer".to_owned()
        );
    }
}
