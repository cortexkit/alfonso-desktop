//! The Skills tab of an existing Alfonso: one list of the skills Agent
//! Coordination resolves for it, in the order it gives them, whatever each
//! one's source and whatever the persona asks of it. A row says what the
//! skill is, where it comes from and which of Off, Search and Pinned it
//! stands at, and takes the person's choice where it may be changed. Where
//! each row stands, and what may be made of it, is core's
//! (`panes::persona_config::skills`); this module has the words around it,
//! what a screen reader hears, and the presses.
//!
//! A choice only changes the page's draft, and only while the read under it
//! is the last good one ([`changeable`]): not while another is on its way,
//! not after one failed, and not once the Alfonso is on another computer
//! than the page was opened for. Until then the controls are dim and take no
//! press, but they keep the keyboard, so a read that lands leaves the person
//! where they were.
//!
//! The list builds only the rows near sight. Up, Down, Home and End move the
//! keyboard from skill to skill, before the three choices see those keys:
//! left to them, walking down the list would change every skill on the way.
//! The keyboard then stands on the skill's words, which say the whole row,
//! and Tab goes on to that row's controls.
//!
//! The hire form, before the Alfonso exists, has no such list: its Skills
//! tab checks the persona's own skills.

use alfonso_core::panes::persona_config::skills::{SKILL_MODES, SkillAction, SkillRow};
use alfonso_core::panes::persona_config::{About, Draft, Item, Mode, Tab};
use alfonso_core::wire::agent_configuration::{
    InventorySkill, SkillInventory, SkillMode, SkillPersonaNeed,
};
use rune::{Key, KeyEvent, Mods, Tx};

use super::{
    Opened, control_key, edit, flows, list_key, on_original_holder, opened, read_failed, showing,
    source,
};
use crate::state::App;

mod draw;

pub(super) use draw::section;

/// The list's rows, which Up, Down, Home and End scroll among.
pub(crate) const ROWS: &str = "persona-config-skills-rows";

/// In place of the list, when the read gave none this app can read.
pub(super) const NOT_AVAILABLE: &str = "Skills aren\u{2019}t available right now.";
/// In place of the list, when the read gave one with nothing in it.
pub(super) const NONE: &str = "No skills are available.";
/// Over the list, when some of what the read gave can't be shown.
pub(super) const SOME_MISSING: &str = "Some skills can\u{2019}t be shown right now.";
/// What Space does on this tab, in the page's foot: nothing here is
/// checked.
pub(super) const CHOOSE_HINT: &str = "Choose";
/// What a row says before the reason it was given, while nothing tells
/// which choice is in effect.
const UNAVAILABLE: &str = "Unavailable.";
/// What a row the person can't change says when no reason came for it.
const FIXED: &str = "This choice can\u{2019}t be changed now.";
/// What a screen reader hears of a row the person can't change, where the
/// others see a lock.
const LOCKED: &str = "Locked";
/// The Alfonso, where its name isn't known.
const NAMELESS: &str = "the Fonso";

pub(super) fn mode_word(mode: SkillMode) -> &'static str {
    match mode {
        SkillMode::Off => "Off",
        SkillMode::Search => "Search",
        SkillMode::Pinned => "Pinned",
    }
}

/// The line under the tab for the Alfonso named `name`: what the three
/// choices do, each of their names set stronger.
pub(super) fn about(name: &str) -> About {
    let name = match name.trim() {
        "" => NAMELESS,
        name => name,
    };
    let [off, search, pinned] = SKILL_MODES.map(mode_word);
    let mut about = About::default();
    for (word, does) in [
        (off, " hides a skill. ".to_owned()),
        (search, format!(" lets {name} find it when needed. ")),
        (pinned, " also puts a shortcut in the prompt.".to_owned()),
    ] {
        let start = about.words.len();
        about.words.push_str(word);
        about.strong.push(start..about.words.len());
        about.words.push_str(&does);
    }
    about
}

/// What stands over the rows: why each source that couldn't be listed
/// couldn't, in the order given, then that some skills are missing. A
/// source given with no reason at all is one more thing missing.
pub(super) fn notices(inventory: &SkillInventory) -> Vec<&str> {
    let reasons = &inventory.unavailable_sources;
    let said = reasons.iter().filter(|reason| !reason.trim().is_empty());
    let mut notices: Vec<&str> = said.map(String::as_str).collect();
    if inventory.partial || notices.len() < reasons.len() {
        notices.push(SOME_MISSING);
    }
    notices
}

/// A skill's title and source, which its controls are called by: two
/// skills may share a title.
fn named(skill: &InventorySkill) -> String {
    format!("{}, {}", skill.title, skill.source.label)
}

fn details_label(skill: &InventorySkill) -> String {
    format!("Details of {}", named(skill))
}

/// The reset arrow's words, which name the default it goes back to.
fn reset_words(default: SkillMode) -> String {
    format!("Reset to {}", mode_word(default))
}

fn reset_label(skill: &InventorySkill, default: SkillMode) -> String {
    format!("Reset {} to {}", named(skill), mode_word(default))
}

/// The words of the control that saves the choice already in effect.
fn action_words(action: SkillAction) -> String {
    match action {
        SkillAction::UseSearch => format!("Use {}", mode_word(action.mode())),
        SkillAction::Keep(mode) => format!("Keep {}", mode_word(mode)),
    }
}

fn action_label(skill: &InventorySkill, action: SkillAction) -> String {
    format!("{} for {}", action_words(action), named(skill))
}

/// What a row says of why it stands as it does, in Agent Coordination's own
/// words after the few that only this page can say: that nothing tells
/// which choice is in effect, or which one is saved instead of it. A locked
/// row that came without a reason says that it is locked, so the lock isn't
/// left unexplained; one the persona requires says that already.
fn explained(row: &SkillRow<'_>) -> Option<String> {
    let first = if row.unavailable {
        Some(UNAVAILABLE.to_owned())
    } else {
        row.saved
            .map(|saved| format!("Saved as {}.", mode_word(saved)))
    };
    let reason = row.skill.reason.as_deref().map(str::trim);
    let required = row.skill.persona_need == Some(SkillPersonaNeed::Mandatory);
    let fixed = row.locked && !row.unavailable && !required && reason.unwrap_or("").is_empty();
    let parts: Vec<&str> = [first.as_deref(), reason, fixed.then_some(FIXED)]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// What a row says while a Reset waits whose default none of its choices
/// can show.
fn resets(row: &SkillRow<'_>) -> Option<String> {
    row.default
        .map(|default| format!("Resets to the default, {}.", mode_word(default)))
}

/// The whole row as a screen reader hears it when the keyboard comes to it.
fn row_label(row: &SkillRow<'_>, persona: Option<&str>) -> String {
    let (note, explained, resets) = (row.persona_note(persona), explained(row), resets(row));
    let name = named(row.skill);
    flows::sentences(
        [
            Some(name.as_str()),
            row.selected.map(mode_word),
            row.locked.then_some(LOCKED),
            note.as_deref(),
            explained.as_deref(),
            resets.as_deref(),
            row.prompt_status(),
        ]
        .into_iter()
        .flatten(),
    )
}

/// The key of one of a skill's parts. Its id is only ever a key here: the
/// page never shows it.
pub(crate) fn skill_key(id: &str, part: &str) -> String {
    control_key(&Item::skill(id), part)
}

/// Whether the person may change a skill on `page` now: only over the very
/// read the page shows, while that is the last one and good, on the computer
/// the page was opened for. A picture reads nothing, so it shows its rows
/// as they are after a read, unless it is one of a read that failed.
pub(super) fn changeable(s: &App, page: &Opened) -> bool {
    if page.mode != Mode::Alfonso || !on_original_holder(s, page) {
        return false;
    }
    let (Some(agent), Some(draft)) = (page.agent.as_deref(), &page.draft) else {
        return false;
    };
    if source::pictured(s) {
        return read_failed(s, page).is_none();
    }
    source::fresh(s, agent).is_some()
        && s.data
            .configurations
            .of(agent)
            .and_then(|held| held.read.as_ref())
            == Some(draft.read())
}

/// Changes the draft of the page in the window `tx` is for, where a skill
/// may be changed now. A press that comes from the list as drawn before the
/// tab, the read or the computer changed does nothing.
fn change(s: &mut App, tx: &mut Tx, change: impl FnOnce(&mut Draft) -> bool) {
    if showing(s, Tab::Skills, tx)
        && opened(s, tx.window_key()).is_some_and(|page| changeable(s, page))
    {
        edit(s, tx, change);
    }
}

/// Picks Off, Search or Pinned for the skill `id`, by its place in
/// [`SKILL_MODES`].
pub(crate) fn pick(s: &mut App, id: &str, at: usize, tx: &mut Tx) {
    if let Some(mode) = SKILL_MODES.get(at).copied() {
        change(s, tx, |draft| draft.pick_skill(id, mode));
    }
}

/// The reset arrow of the skill `id`.
pub(crate) fn reset(s: &mut App, id: &str, tx: &mut Tx) {
    change(s, tx, |draft| draft.reset_skill(id));
    keep_keyboard(s, id, "reset", tx);
}

/// Saves the choice already in effect for the skill `id`, from the control
/// drawn for `action`.
pub(crate) fn confirm(s: &mut App, id: &str, action: SkillAction, tx: &mut Tx) {
    change(s, tx, |draft| draft.confirm_skill(id, action));
    keep_keyboard(s, id, "action", tx);
}

/// A reset arrow, or a control that saves the choice in effect, goes once
/// what it does waits for Save. The keyboard, where it stood on that, goes
/// to the skill's words, which say how the skill stands now.
fn keep_keyboard(s: &App, id: &str, part: &str, tx: &mut Tx) {
    if tx.focused() != Some(skill_key(id, part).as_str()) {
        return;
    }
    let gone = opened(s, tx.window_key())
        .and_then(|page| page.draft.as_ref())
        .and_then(|draft| draft.skill_rows().find(|row| row.skill.id == id))
        .is_none_or(|row| match part {
            "reset" => row.reset_to.is_none(),
            _ => row.action.is_none(),
        });
    if gone {
        crate::ui::focus(tx, skill_key(id, "words"));
    }
}

/// Up, Down, Home and End in a list of the skills `ids`: the keyboard goes
/// to the skill before, after, first or last. Says whether it took the key,
/// which it does at either end too, so that the choices never see it.
fn walk(ids: &[String], ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let step: fn(usize, usize) -> usize = match ev.key {
        Key::Up => |at, _| at.saturating_sub(1),
        Key::Down => |at, last| (at + 1).min(last),
        Key::Home => |_, _| 0,
        Key::End => |_, last| last,
        _ => return false,
    };
    let Some(at) = ids
        .iter()
        .position(|id| tx.focus_within(&skill_key(id, "row")))
    else {
        return false;
    };
    let id = &ids[step(at, ids.len() - 1)];
    tx.scroll_into_view_in(list_key(Tab::Skills), skill_key(id, "row"));
    crate::ui::focus_when_shown(tx, skill_key(id, "words"));
    true
}

/// Before another tab is shown: where the list stands, so the tab comes back
/// to the skill at its top. Its rows' heights are measured afresh as they
/// are built, so a distance would lead elsewhere.
pub(super) fn leaving(opened: &Opened, tx: &mut Tx) {
    let anchor = opened.skills_at.clone();
    tx.read_anchor(ROWS, move |_: &mut App, at: Option<(String, f32)>, _| {
        anchor.replace(at);
    });
}
