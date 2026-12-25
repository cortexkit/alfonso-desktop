//! The words Settings uses for forms, levels and review.

use std::fmt::Display;

pub const NUMBER: &str = "Must be a number.";
pub const INTEGER: &str = "Must be a whole number.";
pub const TEXT: &str = "Must be text.";
pub const BOOLEAN: &str = "Must be true or false.";
pub const OBJECT: &str = "Must be a group of named values.";
pub const LIST: &str = "Must be a list.";
pub const NULL: &str = "Can't be empty.";
pub const PATTERN: &str = "Not in the form this setting takes.";
pub const ENUM: &str = "Pick one of the choices.";
/// Why a duration isn't one: its unit is part of the form it takes.
pub const DURATION: &str =
    "Use a whole number of seconds, minutes or hours, such as 90s, 15m or 2h.";

pub fn minimum(min: impl Display) -> String {
    format!("Must be at least {min}.")
}

pub fn maximum(max: impl Display) -> String {
    format!("Must be at most {max}.")
}

pub fn exclusive_minimum(min: impl Display) -> String {
    format!("Must be more than {min}.")
}

pub fn exclusive_maximum(max: impl Display) -> String {
    format!("Must be less than {max}.")
}

pub fn min_length(n: usize) -> String {
    format!(
        "Must be at least {n} {}.",
        noun(n, "character", "characters")
    )
}

pub fn max_length(n: usize) -> String {
    format!(
        "Must be at most {n} {}.",
        noun(n, "character", "characters")
    )
}

pub fn min_items(n: usize) -> String {
    format!("Needs at least {n} {}.", noun(n, "item", "items"))
}

pub fn max_items(n: usize) -> String {
    format!("Holds at most {n} {}.", noun(n, "item", "items"))
}

/// Keep the member name separate so an untitled member's key can use a code-style typeface.
/// The name leads ("Account is missing.") because a title can't take an article in front.
pub const REQUIRED_MEMBER: (&str, &str) = ("", " is missing.");

fn noun(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

pub fn fix_count(n: usize) -> String {
    format!("Fix {n} {} to review.", noun(n, "setting", "settings"))
}

pub const NOT_HERE_YET: &str = "This setting can't be changed here yet.";
pub const NO_SETTINGS: &str = "This module has no settings.";
pub const NOT_MANAGED: &str = "Not managed here yet";
pub const ONLY_EVERYWHERE: &str = "Set only for everywhere. Change it under Everywhere.";
pub const ONLY_WORKSPACE: &str = "Set only for a workspace. Change it under a workspace.";
pub const ONLY_PROJECT: &str = "Set only for a project. Change it under a project.";
pub const EVERYWHERE_AND_WORKSPACE: &str =
    "Not set for one project. Change it under Everywhere or the workspace.";
pub const EVERYWHERE_AND_PROJECT: &str =
    "Not set for a workspace. Change it under Everywhere or a project.";
pub const WORKSPACE_AND_PROJECT: &str =
    "Not set for everywhere. Change it under a workspace or a project.";

pub const ADD: &str = "Add…";
pub const ADD_TOOL: &str = "Add tool";
pub const ADD_MODEL: &str = "Add model";
pub const PER_MODEL_SETTINGS: &str = "Per-model settings";
pub const MODEL: &str = "Model";
pub const NAME: &str = "Name";
pub const MODEL_ID: &str = "Model ID";
pub const SEARCH_MODELS: &str = "Search models";
pub const MODEL_RETIRED: &str = "Retired";
pub const CHANGE: &str = "Change…";
pub const CHOOSE: &str = "Choose…";
pub const ADD_FOLDER: &str = "Add a folder…";
pub const ADD_FILE: &str = "Add a file…";
pub const ADD_PROJECT: &str = "Add a project";
pub const ADD_CONSUMER: &str = "Add consumer";
pub const EMPTY_NAME: &str = "Type a name.";
pub const NAME_PATTERN: &str = "This setting doesn't take that name.";
pub const EMPTY_MAP: &str = "None";

/// The choices of a schedule setting's picker, and what each one adds
/// beside it (see [`super::schedule`]).
pub const SCHEDULE_OFF: &str = "Off";
pub const SCHEDULE_DAILY: &str = "Every day";
pub const SCHEDULE_WEEKLY: &str = "Every week";
pub const SCHEDULE_CUSTOM: &str = "Custom";
/// The line under a schedule's own cron text.
pub const SCHEDULE_HELP: &str =
    "Five fields: minute, hour, day of month, month, day of week. Uses this computer's time.";
/// Why a schedule's time field drafts nothing.
pub const SCHEDULE_TIME: &str = "Use a 24-hour time such as 03:00.";
/// The spoken names of a schedule's pieces beside its picker.
pub const SCHEDULE_DAY: &str = "Day";
pub const SCHEDULE_AT: &str = "Time";
/// The days of the week by their number in a cron expression, Sunday
/// first as 0.
pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn duplicate_name(name: &str) -> String {
    format!("{name} is already here.")
}

pub fn member_name(name: &str) -> String {
    format!("{name} is its own setting above.")
}

pub const EVERYWHERE: &str = "Everywhere";
pub const REMOVE: &str = "Remove";
/// The first line of the arrow's card on a row whose value is set at the
/// level shown; the second says what pressing it does.
pub const SET_HERE: &str = "Set here.";
/// What the arrow on such a row does when no level above gives it a value.
pub const PRESS_TO_CLEAR: &str = "Clear it";
/// The workspace a project falls back to, when the registry gives it no name.
pub const THE_WORKSPACE: &str = "the workspace";

/// What the arrow on a row set under Everywhere does: it takes the value
/// out, back to the module's default.
pub fn back_to_default(value: &str) -> String {
    format!("Press to go back to the default: {value}.")
}

/// What the arrow on a row set under a workspace or a project does: it
/// takes the value out, and the row shows the level above's.
pub fn use_value_of(whose: &str, value: &str) -> String {
    format!("Use {whose}\u{2019}s value: {value}")
}
pub const FROM_EVERYWHERE: &str = "From Everywhere";
pub const FROM_UNNAMED_WORKSPACE: &str = "From a workspace";
pub const LEVELS_LOADING: &str = "Reading your workspaces…";
pub const LEVELS_FAILED: &str =
    "Your workspaces and projects couldn't be read. Everywhere still works.";
pub const LEVELS_EMPTY: &str = "You have no workspaces or projects yet.";
pub const LEVELS_ABOVE_LOADING: &str = "Reading the levels above…";
pub const WORKSPACE_FAILED: &str = "This workspace couldn't be read.";

pub fn from_workspace(workspace: &str) -> String {
    format!("From the workspace {workspace}")
}

pub fn workspace_without_project(workspace: &str) -> String {
    format!("Add a project to {workspace} to change its settings here.")
}

pub const APPLY_NO_REPLY: &str =
    "Couldn't tell whether the changes were applied. Reading them again.";
pub const REVIEW_DRAFT_CHANGED: &str =
    "Your changes changed, so this review closed. Review them again.";
pub const PLAN_BASE_CHANGED: &str =
    "The settings changed while you were reviewing. Your changes are kept; review them again.";
/// The plan Subconscious made changes something other than the edits it
/// was asked about, so it is set aside and the edits stay.
pub const PLAN_MISMATCH: &str =
    "The proposed changes don\u{2019}t match your edits. Review them again.";
/// The plan's effects can't all be checked against the edits, so nothing
/// can be approved; the edits stay.
pub const PLAN_UNVERIFIED: &str = "This change couldn\u{2019}t be verified, so it can\u{2019}t be approved. Your changes are kept.";
/// Every edit asks the level to store what it already stores.
pub const NOTHING_WOULD_CHANGE: &str = "Nothing would change.";
/// Another window is reviewing the draft this window shows, so neither
/// its fields nor its review can be used here until that review ends.
pub const REVIEWED_ELSEWHERE: &str = "These changes are being reviewed in another window.";
/// Another window is reviewing a different draft; only one review can be
/// under way at a time, though this draft can still be edited.
pub const REVIEW_ELSEWHERE_FIRST: &str =
    "Finish the review in the other window before reviewing these changes.";

pub fn apply_in_progress(module: &str) -> String {
    format!("Changes in {module} are being applied. Review when they're done.")
}

pub fn schema_changes_dropped(n: usize) -> String {
    if n == 1 {
        "1 change was dropped: its setting is gone.".into()
    } else {
        format!("{n} changes were dropped: their settings are gone.")
    }
}

pub const NO_KEY: &str = "No key picked";
/// The vault's list leaves out signing and opaque keys, so a key it doesn't
/// name may still be there: the line says only what the list shows.
pub const KEY_UNLISTED: &str = "A key that isn't listed in Sign-ins & keys";
pub const KEY_LOADING: &str = "Looking up the key…";
pub const VAULT_FAILED: &str = "The vault couldn't be read.";
pub const NO_API_KEYS: &str = "The vault has no API keys.";
pub const PICK_KEY: &str = "Pick a key…";

pub const FEATURE_TURNED_ON: &str =
    "Turned on just now: the recommended values are filled in, ready to review.";

pub fn feature_folded(n: usize) -> String {
    if n == 1 {
        "Off. Its 1 setting shows when you turn it on.".into()
    } else {
        format!("Off. Its {n} settings show when you turn it on.")
    }
}

/// The reset card draws the default like the control, between the second and third lines.
pub const DEFAULT_CARD: [&str; 3] = ["Not the default.", "Default: ", "Press to go back to it."];

/// What a row's reset arrow says it does under Everywhere: it puts the
/// module's default back. `value` is written as the row writes values.
pub fn use_default(value: &str) -> String {
    format!("Use the default: {value}")
}

/// How an empty text reads where a value is written out, so it never
/// reads as nothing at all.
pub const EMPTY_TEXT: &str = "empty";
/// The faint word in the box of a text set to nothing.
pub const EMPTY_BOX: &str = "Empty";

/// The line at the end of a page that leaves settings out. `levels` names
/// the levels past the switch that add any.
pub fn more_settings(count: usize, levels: &[&str]) -> String {
    let levels = match levels {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    if count == 1 {
        format!("1 more setting shows under {levels}.")
    } else {
        format!("{count} more settings show under {levels}.")
    }
}

/// The word before the technical-level switch.
pub const SHOW: &str = "Show";
/// The switch's spoken name.
pub const SHOW_LABEL: &str = "Settings to show";
/// The spoken name of the button that clears the search.
pub const CLEAR_SEARCH: &str = "Clear the search";
/// What the search page says when everything was searched and nothing
/// matches.
pub const NO_MATCHES: &str = "No settings match.";
/// The title over a search's matches.
pub const SEARCH_RESULTS: &str = "Search results";
/// The heading over the matches, and the tag beside it that says they come
/// from every depth the switch has.
pub const SEARCH_MATCHES: &str = "Matching pages and settings";
pub const ALL_LEVELS: &str = "All levels";
/// What a match of a module's own page says under its title.
pub const SEARCH_MODULE_TRAIL: &str = "Module";
/// What a match of one of Settings' own pages says under its title.
pub const SEARCH_PAGE_TRAIL: &str = "Settings";
/// A match only Everywhere can change, found at a workspace or project.
pub const CHANGE_UNDER_EVERYWHERE: &str = "Change this setting under Everywhere.";
/// The button of a match another scope changes, which opens the scope
/// picker with only the scopes that can change it.
pub const CHOOSE_SCOPE: &str = "Choose scope\u{2026}";
/// Why a scope in that picker can't be picked.
pub const SCOPE_CANT_CHANGE: &str = "Can\u{2019}t change this setting";
/// Why a search's matches may be incomplete. Only once everything was
/// searched does a search say nothing matches.
pub const SEARCH_READING: &str = "Still reading some settings, so more may match.";
pub const SEARCH_INCOMPLETE: &str =
    "Some settings couldn\u{2019}t be read. Results may be incomplete.";
pub const SEARCH_NAMES_UNCHECKED: &str =
    "Some model and provider names couldn\u{2019}t be checked.";
/// Said before the module list's own reason when it couldn't be read:
/// Settings' own pages are still searched.
pub const SEARCH_UNAVAILABLE: &str = "Module settings can\u{2019}t be searched right now.";

/// The count on a row whose values open their own page. `noun` is the
/// singular and plural of what it counts.
pub fn counted(n: usize, (one, many): (&str, &str)) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What a list's items are counted as.
pub const ITEMS: (&str, &str) = ("item", "items");
/// What a map's keys are counted as.
pub const KEYS: (&str, &str) = ("key", "keys");
/// What the keys of a map keyed by model are counted as.
pub const MODELS: (&str, &str) = ("model", "models");
/// What a list of entries this app can't change yet counts.
pub const ENTRIES: (&str, &str) = ("entry", "entries");
/// Added to a map's count when it holds the key that covers every key it
/// doesn't name.
pub const AND_EVERY_OTHER: &str = " and every other";
/// The caption beside that key on its setting's page.
pub const EVERY_OTHER_MODEL: &str = "Every other model";
pub const EVERY_OTHER_KEY: &str = "Every other key";
/// The link back from a setting's own page to its module's.
pub fn back_to(module: &str) -> String {
    format!("Back to {module}")
}
/// A map key's bin, as a screen reader says it.
pub fn remove_named(name: &str) -> String {
    format!("Remove {name}")
}
/// The button under a map keyed by model.
pub const ADD_A_MODEL: &str = "Add a model\u{2026}";

/// The foot's count of changes waiting at the shown level.
pub fn not_approved(n: usize) -> String {
    if n == 1 {
        "1 change not approved yet".into()
    } else {
        format!("{n} changes not approved yet")
    }
}

/// How many edits a draft holds, as the foot under its module's pages
/// counts them: each held edit once, however many settings or projects it
/// reaches.
pub fn unsaved(n: usize) -> String {
    format!("{n} unsaved {}", noun(n, "change", "changes"))
}

/// Where a draft is saved: its module's title, then its scope as the
/// button over the page names it, or, for a project's personal settings,
/// as [`personal_scope`] names it.
pub fn draft_target(module: &str, scope: &str) -> String {
    format!("{module} \u{b7} {scope}")
}

/// The scope of a project's personal settings, as the review, the foot,
/// the notice of drafts elsewhere, a reset arrow and a screen reader say
/// it: the person's own settings for that project, never the project's
/// own file. `label` is the project with its workspace
/// (`super::scope::personal_label`), such as "Studio / Atlas Web".
pub fn personal_scope(label: &str) -> String {
    format!("your personal settings for {label}")
}

/// The line over a project's rows of personal settings on its page, with
/// the project's own name: those rows are saved in the person's own
/// settings file, not in the project's.
pub fn saved_for_project(project: &str) -> String {
    format!("Saved in your personal settings for {project}.")
}

/// The first line of the foot under a module's pages: how many edits the
/// draft holds, then where it is saved (`target`, from [`draft_target`]).
/// A draft that holds nothing yet, only settings to fix, is named by
/// where it is saved alone, never with a count of nothing.
pub fn unsaved_at(n: usize, target: &str) -> String {
    if n == 0 {
        target.to_owned()
    } else {
        format!("{} \u{b7} {target}", unsaved(n))
    }
}

/// The foot of a scope with no changes while another scope of the same
/// module holds some. `scope` is that scope as the scope button names it.
pub fn unsaved_in(n: usize, scope: &str) -> String {
    format!("{} in {scope}", unsaved(n))
}

/// The same foot when that scope's draft holds only settings to fix, so it
/// has no edits to count.
pub fn fix_in(n: usize, scope: &str) -> String {
    format!("Fix {n} {} in {scope}", noun(n, "setting", "settings"))
}

/// The line on the foot that names, before Discard or Review… is pressed,
/// the draft's edits that pages other than the one shown hold: both act on
/// every one of them. `all` when the page shown holds none. The first two
/// are named and the rest counted.
pub fn on_other_pages(names: &[String], all: bool) -> String {
    let lead = if all {
        "On other pages"
    } else {
        "Also on other pages"
    };
    let listed = match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    };
    format!("{lead}: {listed}.")
}

/// The foot after Subconscious refused a plan or an approval because the
/// saved settings changed under it, while the read that shows them now
/// has failed: the page offers to read them again.
pub const SAVED_CHANGED: &str = "The saved settings changed.";
/// The same, while that read is under way: Review… waits for it.
pub const SAVED_CHANGED_READING: &str = "The saved settings changed. Reading them again\u{2026}";
/// The same, once that read is in: Review… compares the settings saved now
/// with the draft before anything is planned again.
pub const SAVED_CHANGED_COMPARE: &str = "The saved settings changed. Compare them with your draft.";
/// The button that switches the level picker to that level.
pub const SHOW_THERE: &str = "Show";
/// The foot after typing withdrew an open review.
pub const REVIEW_WITHDRAWN: &str = "Changed since the review. Review again.";

/// What a refused key name says when the map shows what names look like.
pub fn names_look_like(examples: &[&str]) -> String {
    format!("{NAME_PATTERN} Names look like {}.", examples.join(" or "))
}
/// What a refused key name says for a map keyed by model.
pub fn use_model_id(example: Option<&str>) -> String {
    match example {
        Some(example) => format!("{NAME_PATTERN} Use a model id such as {example}."),
        None => format!("{NAME_PATTERN} Use a model id."),
    }
}
/// A value that breaks a setting's pattern, with an example of the form.
pub fn pattern_such_as(example: &str) -> String {
    format!("Not in the form this setting takes, such as {example}.")
}

/// The line under a setting that needs a module this computer doesn't
/// have, when the daemon names the one module that provides it.
pub fn install_to_use(module: &str) -> String {
    format!("Install {module} to use this.")
}
/// The line under a setting that needs a module this computer doesn't
/// have, when the daemon names none, or several.
pub const NEEDS_A_MODULE: &str = "Needs a module that isn't installed.";
/// The line under a setting that does nothing on this computer's system,
/// when its schema names no system this app knows.
pub const NOT_ON_THIS_COMPUTER: &str = "Doesn't apply on this computer.";

/// The line under a setting that does nothing on this computer's system:
/// the systems it applies on, from the names its schema lists (`macos`,
/// `linux`, `windows`), always in that order. A name this app doesn't know
/// is left out.
pub fn applies_only_on(systems: &[&str]) -> String {
    let known: Vec<&str> = [
        ("macos", "macOS"),
        ("linux", "Linux"),
        ("windows", "Windows"),
    ]
    .into_iter()
    .filter(|(id, _)| systems.contains(id))
    .map(|(_, name)| name)
    .collect();
    match known.as_slice() {
        [] => NOT_ON_THIS_COMPUTER.into(),
        [one] => format!("Applies on {one} only."),
        [rest @ .., last] => format!("Applies on {} and {last} only.", rest.join(", ")),
    }
}

/// The line a review gives a change that shows or hides another setting:
/// `condition` is the changed setting's title and `target` the title of the
/// one it shows or hides. `switched` is where a switch was turned (true for
/// on); None for any other kind of setting.
pub fn shows_or_hides(
    condition: &str,
    switched: Option<bool>,
    shows: bool,
    target: &str,
) -> String {
    let what = if shows { "shows" } else { "hides" };
    match switched {
        Some(on) => {
            let way = if on { "on" } else { "off" };
            format!("Turning {condition} {way} also {what} {target}.")
        }
        None => format!("Changing {condition} also {what} {target}."),
    }
}

/// The search box over every Settings page: its hint and spoken name.
pub const SEARCH_ALL: &str = "Search all settings";
/// The button that stands in for the list of pages when the pane is too
/// narrow for it, and the list's spoken name when it opens.
pub const PAGES_BUTTON: &str = "Settings";
pub const PAGES_LIST: &str = "Settings pages";
pub const FIND_PAGE: &str = "Find a page";
pub const NO_PAGE_MATCHES: &str = "No page matches.";

/// The scope picker over a module's page: where its settings are read and
/// changed.
pub const SCOPES: &str = "Workspaces and projects";
pub const FIND_SCOPE: &str = "Find a workspace or project";
pub const NO_SCOPE_MATCHES: &str = "No workspace or project matches.";
/// What a workspace or project row is, said beside its name.
pub const WORKSPACE_KIND: &str = "Workspace";
pub const PROJECT_KIND: &str = "Project";

/// The note on a workspace's or project's page that stands for every
/// setting only Everywhere can change, which the page leaves out, and its
/// one link to Everywhere.
pub const ONLY_UNDER_EVERYWHERE: &str = "Some settings can only be changed under Everywhere.";
pub const VIEW_EVERYWHERE: &str = "View Everywhere";

/// The mark on Settings' bar while Subconscious says this installation has
/// no release stamp: a change written straight into a settings file is
/// used without asking. It says only what is known; whether approval for
/// such changes can be turned on isn't in any reply, so it never says.
pub const FILE_CHANGES_APPLY: &str = "File changes apply immediately";
/// The explanation the mark opens.
pub const FILE_CHANGES_TITLE: &str = "Settings file changes apply immediately";
pub const FILE_CHANGES_ABOUT: &str =
    "CortexKit does not ask before using changes made directly to a settings file.";
pub const FILE_CHANGES_REVIEW: &str = "You can still review changes you make in the app.";
/// The explanation's title once Subconscious no longer confirms the
/// installation is unstamped.
pub const FILE_CHANGES_HEAD: &str = "Settings file changes";
/// The explanation once Subconscious no longer says the installation is
/// unstamped, or can't be read: it claims nothing about the current state.
pub const FILE_CHANGES_UNKNOWN: &str = "Settings can\u{2019}t tell right now whether changes made directly to a settings file wait for your approval.";
pub const DONE: &str = "Done";

/// The tags beside a setting's value, each saying where the value stands.
pub const TAG_EDITED: &str = "Edited";
pub const TAG_OUT_OF_RANGE: &str = "Out of range";
pub const TAG_NEEDS_FIX: &str = "Needs a fix";
pub const TAG_SET_HERE: &str = "Set here";
pub const TAG_DEFAULT: &str = "Default";
pub const TAG_UNKNOWN: &str = "Unknown";
pub const TAG_UNREADABLE: &str = "Unavailable";
pub const TAG_STALE: &str = "Out of date";

/// What the dot beside a value set at the level shown says when pointed at
/// or reached by the keyboard, one for each level.
pub const SET_EVERYWHERE: &str = "Set Everywhere";
pub const SET_FOR_WORKSPACE: &str = "Set for this workspace";
pub const SET_FOR_PROJECT: &str = "Set for this project";

/// Why a setting's row has no value: the module's reply left it out.
pub fn not_reported(module: &str) -> String {
    format!("{module} didn\u{2019}t report this value.")
}

/// Why a setting's row has no value this app can use: the reply's value
/// isn't one the setting takes, so it is never shown as if it were.
pub fn reported_invalid(module: &str) -> String {
    format!("{module} reported an invalid value for this setting.")
}

/// Why a row's value may not be current: the latest read of its level
/// failed, so the value is the one an earlier read gave.
pub const STALE_VALUE: &str = "This value is from an earlier read.";
/// The link that reads a module's settings at the scope shown again.
pub const READ_AGAIN: &str = "Read again";
/// The spoken name of the link: which module's settings it reads again.
pub fn read_again_named(module: &str) -> String {
    format!("Read {module}\u{2019}s settings again")
}

/// The choices of a switch no one has set: it has no On or Off until
/// the person picks one.
pub const SWITCH_ON: &str = "On";
pub const SWITCH_OFF: &str = "Off";

/// Why a list inside another list's item can't be changed at this scope:
/// the outer list is saved whole, and its entries hold settings only
/// another scope can hold. `names` are those settings' titles and `there`
/// says where they can be changed.
pub fn list_holds_others(names: &[String], there: &str) -> String {
    let names = match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("This list is saved with the whole list around it, which also holds {names}. {there}")
}

/// The buttons that move an ordered list's item, and their spoken names.
pub const MOVE_UP: &str = "Move up";
pub const MOVE_DOWN: &str = "Move down";
pub fn move_named(way: &str, item: &str) -> String {
    format!("{way}: {item}")
}

/// The review dialog's title: how many edits the draft holds, as the foot
/// under the module's pages counts them.
pub fn review_title(n: usize) -> String {
    format!("Review {n} {}", noun(n, "change", "changes"))
}
/// The review's button that sends the approval.
pub fn apply_changes(n: usize) -> String {
    format!("Apply {}", noun(n, "change", "changes"))
}
/// The same button once the approval is out.
pub const APPLYING: &str = "Applying\u{2026}";
/// The button that closes the review or the comparison and keeps the draft.
pub const BACK_TO_EDITING: &str = "Back to editing";
/// The comparison's button that moves the draft onto the settings saved now.
pub const REVISE_DRAFT: &str = "Revise draft\u{2026}";
/// The two sides of a change in the review, and in the comparison after the
/// saved settings changed.
pub const SAVED: &str = "Saved";
pub const NOW_SAVED: &str = "Now saved";
pub const YOUR_DRAFT: &str = "Your draft";
/// The disclosure under the changes that shows each one's exact path in
/// the module's settings, and hides it again.
pub fn show_exact(n: usize) -> String {
    format!("Show exact {}", noun(n, "setting", "settings"))
}
pub fn hide_exact(n: usize) -> String {
    format!("Hide exact {}", noun(n, "setting", "settings"))
}
/// While the plan for the review is being made.
pub const MAKING_THE_PLAN: &str = "Making the plan\u{2026}";
/// The comparison's note once the saved settings that changed are read.
pub const SAVED_CHANGED_REVISE: &str = "The saved settings changed. Revise your draft against the latest settings before you review again.";
/// What the review reaches: the settings its plan changes, and the projects
/// the plan names, when it names any.
pub fn review_reach(settings: usize, projects: usize) -> String {
    let settings = format!("{settings} {}", noun(settings, "setting", "settings"));
    if projects == 0 {
        settings
    } else {
        format!(
            "{settings} \u{b7} {projects} {}",
            noun(projects, "project", "projects")
        )
    }
}
/// The line naming the projects a change reaches, by the names the scope
/// picker gives them.
pub fn affects_projects(names: &[String]) -> String {
    let listed = match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("Affects {listed}.")
}
/// Where and when one change applies: `when` says when it takes effect, as
/// the module declares it, and `place` the scope or project whose settings
/// it is.
pub fn applies_where(when: &str, place: &str) -> String {
    format!("{when} \u{b7} {place}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_words_name_the_rule_and_bound() {
        assert_eq!(NUMBER, "Must be a number.");
        assert_eq!(INTEGER, "Must be a whole number.");
        assert_eq!(TEXT, "Must be text.");
        assert_eq!(BOOLEAN, "Must be true or false.");
        assert_eq!(OBJECT, "Must be a group of named values.");
        assert_eq!(LIST, "Must be a list.");
        assert_eq!(NULL, "Can't be empty.");
        assert_eq!(PATTERN, "Not in the form this setting takes.");
        assert_eq!(ENUM, "Pick one of the choices.");
        assert_eq!(minimum(0.05), "Must be at least 0.05.");
        assert_eq!(maximum(0.5), "Must be at most 0.5.");
        assert_eq!(exclusive_minimum(-1), "Must be more than -1.");
        assert_eq!(exclusive_maximum(90), "Must be less than 90.");
        assert_eq!(min_length(1), "Must be at least 1 character.");
        assert_eq!(min_length(4), "Must be at least 4 characters.");
        assert_eq!(max_length(1), "Must be at most 1 character.");
        assert_eq!(max_length(4), "Must be at most 4 characters.");
        assert_eq!(min_items(1), "Needs at least 1 item.");
        assert_eq!(min_items(2), "Needs at least 2 items.");
        assert_eq!(max_items(1), "Holds at most 1 item.");
        assert_eq!(max_items(2), "Holds at most 2 items.");
        let (before, after) = REQUIRED_MEMBER;
        assert_eq!(
            format!("{before}Pinned model{after}"),
            "Pinned model is missing."
        );
    }

    #[test]
    fn level_words_name_the_source_and_where_to_change_a_setting() {
        assert_eq!(EVERYWHERE, "Everywhere");
        assert_eq!(REMOVE, "Remove");
        assert_eq!(SET_HERE, "Set here.");
        assert_eq!(PRESS_TO_CLEAR, "Clear it");
        assert_eq!(use_default("On"), "Use the default: On");
        assert_eq!(
            use_value_of(EVERYWHERE, "500,000"),
            "Use Everywhere\u{2019}s value: 500,000"
        );
        assert_eq!(
            use_value_of(THE_WORKSPACE, "7"),
            "Use the workspace\u{2019}s value: 7"
        );
        assert_eq!(FROM_EVERYWHERE, "From Everywhere");
        assert_eq!(from_workspace("Atlas"), "From the workspace Atlas");
        assert_eq!(FROM_UNNAMED_WORKSPACE, "From a workspace");
        assert_eq!(NOT_HERE_YET, "This setting can't be changed here yet.");
        assert_eq!(NO_SETTINGS, "This module has no settings.");
        assert_eq!(NOT_MANAGED, "Not managed here yet");
        assert_eq!(
            ONLY_EVERYWHERE,
            "Set only for everywhere. Change it under Everywhere."
        );
        assert_eq!(
            ONLY_WORKSPACE,
            "Set only for a workspace. Change it under a workspace."
        );
        assert_eq!(
            ONLY_PROJECT,
            "Set only for a project. Change it under a project."
        );
        assert_eq!(
            EVERYWHERE_AND_WORKSPACE,
            "Not set for one project. Change it under Everywhere or the workspace."
        );
        assert_eq!(
            EVERYWHERE_AND_PROJECT,
            "Not set for a workspace. Change it under Everywhere or a project."
        );
        assert_eq!(
            WORKSPACE_AND_PROJECT,
            "Not set for everywhere. Change it under a workspace or a project."
        );
        assert_eq!(LEVELS_LOADING, "Reading your workspaces…");
        assert_eq!(
            LEVELS_FAILED,
            "Your workspaces and projects couldn't be read. Everywhere still works."
        );
        assert_eq!(LEVELS_EMPTY, "You have no workspaces or projects yet.");
        assert_eq!(LEVELS_ABOVE_LOADING, "Reading the levels above…");
        assert_eq!(WORKSPACE_FAILED, "This workspace couldn't be read.");
        assert_eq!(
            workspace_without_project("Atlas"),
            "Add a project to Atlas to change its settings here."
        );
    }

    #[test]
    fn add_words_distinguish_why_a_name_was_refused() {
        assert_eq!(ADD, "Add…");
        assert_eq!(ADD_TOOL, "Add tool");
        assert_eq!(ADD_MODEL, "Add model");
        assert_eq!(ADD_PROJECT, "Add a project");
        assert_eq!(ADD_CONSUMER, "Add consumer");
        assert_eq!(EMPTY_NAME, "Type a name.");
        assert_eq!(duplicate_name("read"), "read is already here.");
        assert_eq!(member_name("default"), "default is its own setting above.");
        assert_eq!(NAME_PATTERN, "This setting doesn't take that name.");
        assert_eq!(EMPTY_MAP, "None");
    }

    #[test]
    fn review_words_say_what_changed_and_what_to_do() {
        assert_eq!(fix_count(1), "Fix 1 setting to review.");
        assert_eq!(fix_count(2), "Fix 2 settings to review.");
        assert_eq!(
            schema_changes_dropped(1),
            "1 change was dropped: its setting is gone."
        );
        assert_eq!(
            schema_changes_dropped(4),
            "4 changes were dropped: their settings are gone."
        );
        assert_eq!(
            APPLY_NO_REPLY,
            "Couldn't tell whether the changes were applied. Reading them again."
        );
        assert_eq!(
            apply_in_progress("AFT"),
            "Changes in AFT are being applied. Review when they're done."
        );
        assert_eq!(
            REVIEW_DRAFT_CHANGED,
            "Your changes changed, so this review closed. Review them again."
        );
        assert_eq!(
            PLAN_BASE_CHANGED,
            "The settings changed while you were reviewing. Your changes are kept; review them again."
        );
        assert_eq!(
            PLAN_MISMATCH,
            "The proposed changes don’t match your edits. Review them again."
        );
        assert_eq!(
            PLAN_UNVERIFIED,
            "This change couldn’t be verified, so it can’t be approved. Your changes are kept."
        );
        assert_eq!(NOTHING_WOULD_CHANGE, "Nothing would change.");
    }

    #[test]
    fn a_project_s_personal_settings_are_named_as_the_person_s_own_for_that_project() {
        let scope = personal_scope("Studio / Atlas Web");
        let target = draft_target("Context and Memory Manager", &scope);
        assert_eq!(
            target,
            "Context and Memory Manager · your personal settings for Studio / Atlas Web"
        );
        assert_eq!(
            unsaved_at(1, &target),
            "1 unsaved change · Context and Memory Manager · your personal settings for \
             Studio / Atlas Web"
        );
        assert_eq!(
            unsaved_in(2, &scope),
            "2 unsaved changes in your personal settings for Studio / Atlas Web"
        );
        assert_eq!(
            fix_in(1, &personal_scope("Notebook")),
            "Fix 1 setting in your personal settings for Notebook"
        );
    }

    #[test]
    fn foot_words_count_held_edits_name_the_target_and_the_other_pages() {
        let routing = draft_target("AI Model Routing", "Everywhere");
        assert_eq!(
            unsaved_at(1, &routing),
            "1 unsaved change · AI Model Routing · Everywhere"
        );
        assert_eq!(
            unsaved_at(2, &draft_target("AI Model Routing", "Studio / Billing")),
            "2 unsaved changes · AI Model Routing · Studio / Billing"
        );
        assert_eq!(unsaved_at(0, &routing), "AI Model Routing · Everywhere");
        assert_eq!(unsaved_in(1, "Studio"), "1 unsaved change in Studio");
        assert_eq!(
            unsaved_in(2, "Studio / Billing"),
            "2 unsaved changes in Studio / Billing"
        );
        assert_eq!(fix_in(1, "Studio"), "Fix 1 setting in Studio");
        let names = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            on_other_pages(&names(&["Preferred account order"]), true),
            "On other pages: Preferred account order."
        );
        assert_eq!(
            on_other_pages(&names(&["Preferred account order", "Default model"]), false),
            "Also on other pages: Preferred account order and Default model."
        );
        assert_eq!(
            on_other_pages(
                &names(&["Preferred account order", "Default model", "A", "B"]),
                false
            ),
            "Also on other pages: Preferred account order, Default model and 2 more."
        );
        assert_eq!(
            SAVED_CHANGED_READING,
            "The saved settings changed. Reading them again…"
        );
        assert_eq!(
            SAVED_CHANGED_COMPARE,
            "The saved settings changed. Compare them with your draft."
        );
    }

    #[test]
    fn review_dialog_words_count_edits_and_name_what_each_button_does() {
        assert_eq!(review_title(1), "Review 1 change");
        assert_eq!(review_title(3), "Review 3 changes");
        assert_eq!(apply_changes(1), "Apply change");
        assert_eq!(apply_changes(2), "Apply changes");
        assert_eq!(BACK_TO_EDITING, "Back to editing");
        assert_eq!(REVISE_DRAFT, "Revise draft…");
        assert_eq!(show_exact(1), "Show exact setting");
        assert_eq!(hide_exact(2), "Hide exact settings");
        assert_eq!(review_reach(1, 0), "1 setting");
        assert_eq!(review_reach(2, 1), "2 settings · 1 project");
        assert_eq!(
            affects_projects(&["Studio / Billing".into(), "Billing (2)".into()]),
            "Affects Studio / Billing and Billing (2)."
        );
        assert_eq!(
            applies_where("Applies at once", "Everywhere"),
            "Applies at once · Everywhere"
        );
    }

    #[test]
    fn key_words_distinguish_empty_missing_loading_and_failed() {
        assert_eq!(NO_KEY, "No key picked");
        assert_eq!(KEY_UNLISTED, "A key that isn't listed in Sign-ins & keys");
        assert_eq!(KEY_LOADING, "Looking up the key…");
        assert_eq!(VAULT_FAILED, "The vault couldn't be read.");
        assert_eq!(NO_API_KEYS, "The vault has no API keys.");
        assert_eq!(PICK_KEY, "Pick a key…");
    }

    #[test]
    fn fold_line_and_default_card_name_what_the_control_does() {
        assert_eq!(
            FEATURE_TURNED_ON,
            "Turned on just now: the recommended values are filled in, ready to review."
        );
        assert_eq!(
            feature_folded(1),
            "Off. Its 1 setting shows when you turn it on."
        );
        assert_eq!(
            feature_folded(3),
            "Off. Its 3 settings show when you turn it on."
        );
        let [title, prefix, action] = DEFAULT_CARD;
        assert_eq!(
            format!("{title} {prefix}On. {action}"),
            "Not the default. Default: On. Press to go back to it."
        );
    }
}
