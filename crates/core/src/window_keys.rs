//! Where the window's navigation keys go and what the status bar says.

use crate::pane_keys::{Hint, Hints};

/// Move among controls inside a scrollable Magic Context tab or pane.
pub fn magic_context_control(count: usize, at: Option<usize>, reverse: bool) -> Option<usize> {
    step(count, at, if reverse { -1 } else { 1 })
}

/// The keyboard mode the status bar describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusMode {
    /// The pane has its usual keys and the window's navigation keys follow.
    Normal,
    /// Pane letters show and the window awaits a letter or Escape.
    PickPane,
    /// The keys reshape the view instead of acting on a pane.
    Layout,
    /// The person types in a message box, where letters type and Tab stays
    /// in the box: the box's keys, then only the window's shortcut-key
    /// commands.
    Typing,
    /// A quick session stands in the page's place, so no key acts on the
    /// page or its panes: only the window's shortcut-key commands follow the
    /// session's own keys, which the caller puts first.
    Covered,
    /// The keys move between a quick session's panes and resize them,
    /// instead of acting on the pane that has the keyboard. `zoomed` says
    /// whether one of them is shown alone.
    Panes { zoomed: bool },
    /// The start page stands in the views' place, for a person with no active
    /// Fonso: the keys go through its buttons.
    Start,
}

/// The caption and whole key hints at the left of the status bar.
pub struct StatusKeys {
    /// The mode or pane in capitals, absent when no pane has the keyboard.
    pub caption: Option<String>,
    /// The keys to show, in order, and what each does.
    pub hints: Vec<(String, &'static str)>,
    /// The mode's way out, shown after `hints`. In a bar without room for
    /// all of them, `hints` give way to it.
    pub way_out: Option<Hint>,
}

/// The keys of layout mode, for the status bar. The way out comes first, so
/// it still shows when the bar is too narrow for every key.
pub const LAYOUT_KEYS: Hints = &[
    DONE,
    MOVE,
    RESIZE,
    ("v", "Split right"),
    ("s", "Split down"),
    ("x", "Close"),
    ("z", "Zoom"),
    ("t+arrow", "Join as tab"),
    ("u", "Take tab out"),
    ("a", "Add Fonso"),
    ("\u{21e7}X", "Remove group"),
    ("\u{21e7}Z", "Zoom group"),
    ("r", "Change"),
    ("n", "New window"),
];

/// The key that starts moving between a quick session's panes. The status
/// bar names it after the keys of the pane that has the keyboard itself.
pub const PANES: Hint = ("w", "Panes");

/// The keys that move between a quick session's panes, for the status bar.
const PANES_KEYS: Hints = &[MOVE, RESIZE, ("z", "Zoom")];

/// [`PANES_KEYS`] while one pane is shown alone.
const PANES_KEYS_ZOOMED: Hints = &[MOVE, RESIZE, ("z", "Restore")];

const MOVE: Hint = ("Arrows", "Move");
const RESIZE: Hint = ("Shift+arrows", "Resize");

/// The start page's keys.
const START_KEYS: Hints = &[
    ("Tab", "Next"),
    (
        if cfg!(target_os = "macos") {
            "Return"
        } else {
            "Enter"
        },
        "Press",
    ),
];

/// The key that ends an arranging mode.
const DONE: Hint = ("Esc", "Done");

/// The key that moves the line between the rail's Alfonsos and places up a
/// row, for one more place.
const MORE_PLACES: Hint = (
    if cfg!(target_os = "macos") {
        "\u{2325}\u{2191}"
    } else {
        "Alt+\u{2191}"
    },
    "More places",
);

/// The key that moves that line down a row, for one more Alfonso.
const MORE_ALFONSOS: Hint = (
    if cfg!(target_os = "macos") {
        "\u{2325}\u{2193}"
    } else {
        "Alt+\u{2193}"
    },
    "More Fonsos",
);

/// The keys for the line between the rail's Alfonsos and places, which the
/// status bar shows while the rail has the keyboard.
pub const RAIL_KEYS: Hints = &[MORE_PLACES, MORE_ALFONSOS];

/// The rail's keys while one of its Alfonsos has the keyboard: Return opens
/// that Alfonso's details, as a double click on its row does, then the
/// line's keys follow.
pub const RAIL_ALFONSO_KEYS: Hints = &[
    (
        if cfg!(target_os = "macos") {
            "Return"
        } else {
            "Enter"
        },
        "Details",
    ),
    MORE_PLACES,
    MORE_ALFONSOS,
];

/// The caption the status bar shows while the rail has the keyboard.
pub const RAIL: &str = "Rail";

/// Words the status bar shows for the current mode and the pane with the
/// keyboard, using the platform's shortcut label (such as `⌘` or `Ctrl+`).
pub fn status_keys(mode: StatusMode, focused: Option<(&str, &[Hint])>, m: &str) -> StatusKeys {
    let (caption, keys) = match mode {
        StatusMode::PickPane => (
            Some("PICK A PANE".to_string()),
            &[("a–z", "Pick a pane"), ("Esc", "Cancel")][..],
        ),
        StatusMode::Layout => (Some("LAYOUT".to_string()), LAYOUT_KEYS),
        StatusMode::Normal | StatusMode::Typing => match focused {
            Some((title, keys)) => (Some(title.to_uppercase()), keys),
            None => (None, &[][..]),
        },
        StatusMode::Covered => (None, &[][..]),
        StatusMode::Start => (None, START_KEYS),
        StatusMode::Panes { zoomed } => {
            let keys = if zoomed {
                PANES_KEYS_ZOOMED
            } else {
                PANES_KEYS
            };
            (Some("PANES".to_string()), keys)
        }
    };
    let mut hints: Vec<_> = keys
        .iter()
        .map(|(k, what)| (k.to_string(), *what))
        .collect();
    if mode == StatusMode::Normal {
        // A pane whose controls Tab goes through names it, some with Shift+Tab.
        if !keys.iter().any(|(key, _)| key.starts_with("Tab")) {
            hints.push(("Tab".to_owned(), "Next pane"));
        }
        hints.push(("g".to_owned(), "Jump to a pane"));
    }
    let panes = matches!(mode, StatusMode::Panes { .. });
    if !panes && !matches!(mode, StatusMode::PickPane | StatusMode::Layout) {
        hints.push((format!("{m}K"), "Commands"));
        // On the start page there is no Fonso to go to.
        if mode != StatusMode::Start {
            hints.push((format!("{m}1–9"), "Fonso"));
        }
    }
    StatusKeys {
        caption,
        hints,
        way_out: panes.then_some(DONE),
    }
}

/// Moves among panes or tabs, wrapping at the ends. Without a current
/// place, forward reaches the first and back reaches the last.
pub fn step(count: usize, at: Option<usize>, by: isize) -> Option<usize> {
    let count = count as isize;
    if count == 0 {
        return None;
    }
    let next = match at {
        Some(at) => (at as isize + by).rem_euclid(count),
        None if by > 0 => 0,
        None => count - 1,
    };
    Some(next as usize)
}

/// Moves through the title bar's pages, skipping views such as Rooms that
/// are not pages. From such a view, forward reaches the first page and back
/// reaches the last.
pub fn step_view(pages: impl IntoIterator<Item = bool>, active: usize, by: isize) -> Option<usize> {
    let tabs: Vec<usize> = pages
        .into_iter()
        .enumerate()
        .filter_map(|(i, page)| page.then_some(i))
        .collect();
    let current = tabs.iter().position(|&i| i == active);
    step(tabs.len(), current, by).map(|next| tabs[next])
}

/// Moves along the rail's order of Alfonsos, wrapping at the ends. An
/// Alfonso not listed on the rail steps from its first row.
pub fn step_alfonso<T: PartialEq>(order: &[T], active: &T, by: isize) -> Option<usize> {
    let current = order.iter().position(|id| id == active).unwrap_or(0);
    step(order.len(), Some(current), by)
}

/// Move through list rows without wrapping from the visible end to the other end.
pub fn step_list(count: usize, at: Option<usize>, down: bool) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match at {
        Some(at) if down => at.saturating_add(1).min(last),
        Some(at) => at.saturating_sub(1).min(last),
        None if down => 0,
        None => last,
    })
}

/// Letters for jumping to a pane, in pane order. Home-row letters come first.
const LETTERS: &str = "asdfqwertyuiopzxcvbnm";

/// The letter a pane shows when picking a pane, or `?` when the letters run out.
pub fn pane_letter(at: usize) -> char {
    LETTERS.chars().nth(at).unwrap_or('?')
}

/// The pane picked by the next key while pane letters show. A key that
/// matches no pane, including Escape, only puts the letters away.
pub fn pick_pane(count: usize, key: &str) -> Option<usize> {
    (0..count).find(|&at| key.len() == 1 && key.starts_with(pane_letter(at)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(status: &StatusKeys) -> Vec<(&str, &str)> {
        status
            .hints
            .iter()
            .map(|(key, what)| (key.as_str(), *what))
            .collect()
    }

    #[test]
    fn the_start_page_names_its_buttons_keys_and_no_fonso() {
        let status = status_keys(StatusMode::Start, None, "Ctrl+");
        let keys: Vec<_> = text(&status).into_iter().map(|(_, what)| what).collect();
        assert_eq!(keys, ["Next", "Press", "Commands"]);
        assert_eq!(status.caption, None);
    }

    #[test]
    fn layout_modes_way_out_shows_first() {
        // The status bar shows only the hints that fit, in order, so the way
        // out of layout mode must lead or a narrow window could hide it.
        assert_eq!(super::LAYOUT_KEYS[0], ("Esc", "Done"));
    }

    #[test]
    fn focused_panes_hints_precede_the_window_keys() {
        let status = status_keys(
            StatusMode::Normal,
            Some(("Board", crate::pane_keys::BOARD)),
            "Ctrl+",
        );
        assert_eq!(status.caption.as_deref(), Some("BOARD"));
        assert_eq!(
            text(&status),
            [
                ("↑↓", "Lane"),
                ("Enter", "Open or fold"),
                ("f", "Finished items"),
                ("Tab", "Next pane"),
                ("g", "Jump to a pane"),
                ("Ctrl+K", "Commands"),
                ("Ctrl+1–9", "Fonso"),
            ]
        );
    }

    #[test]
    fn unfocused_status_names_only_the_window_keys() {
        let status = status_keys(StatusMode::Normal, None, "⌘");
        assert_eq!(status.caption, None);
        assert_eq!(
            text(&status),
            [
                ("Tab", "Next pane"),
                ("g", "Jump to a pane"),
                ("⌘K", "Commands"),
                ("⌘1–9", "Fonso"),
            ]
        );
    }

    #[test]
    fn the_rails_keys_lead_its_status_and_the_window_keys_follow() {
        let status = status_keys(StatusMode::Normal, Some((RAIL, RAIL_KEYS)), "⌘");
        assert_eq!(status.caption.as_deref(), Some("RAIL"));
        let mac = cfg!(target_os = "macos");
        assert_eq!(
            text(&status),
            [
                (if mac { "⌥↑" } else { "Alt+↑" }, "More places"),
                (if mac { "⌥↓" } else { "Alt+↓" }, "More Fonsos"),
                ("Tab", "Next pane"),
                ("g", "Jump to a pane"),
                ("⌘K", "Commands"),
                ("⌘1–9", "Fonso"),
            ]
        );
    }

    #[test]
    fn an_alfonso_on_the_rail_leads_with_return_for_its_details() {
        let status = status_keys(StatusMode::Normal, Some((RAIL, RAIL_ALFONSO_KEYS)), "⌘");
        assert_eq!(status.caption.as_deref(), Some("RAIL"));
        let mac = cfg!(target_os = "macos");
        assert_eq!(
            text(&status)[..3],
            [
                (if mac { "Return" } else { "Enter" }, "Details"),
                (if mac { "⌥↑" } else { "Alt+↑" }, "More places"),
                (if mac { "⌥↓" } else { "Alt+↓" }, "More Fonsos"),
            ]
        );
    }

    #[test]
    fn modes_replace_the_focused_panes_caption_and_hints() {
        let focused = Some(("Board", crate::pane_keys::BOARD));
        let pick = status_keys(StatusMode::PickPane, focused, "⌘");
        assert_eq!(pick.caption.as_deref(), Some("PICK A PANE"));
        assert_eq!(text(&pick), [("a–z", "Pick a pane"), ("Esc", "Cancel")]);
        let layout = status_keys(StatusMode::Layout, focused, "⌘");
        assert_eq!(layout.caption.as_deref(), Some("LAYOUT"));
        assert_eq!(text(&layout), LAYOUT_KEYS);
        assert_eq!(layout.way_out, None);
    }

    #[test]
    fn moving_between_a_sessions_panes_names_its_own_keys_and_a_way_out_that_stays() {
        let focused = Some(("Context map", crate::pane_keys::CONTEXT_MAP));
        for (zoomed, z) in [(false, "Zoom"), (true, "Restore")] {
            let status = status_keys(StatusMode::Panes { zoomed }, focused, "⌘");
            assert_eq!(status.caption.as_deref(), Some("PANES"));
            assert_eq!(
                text(&status),
                [("Arrows", "Move"), ("Shift+arrows", "Resize"), ("z", z)]
            );
            assert_eq!(status.way_out, Some(("Esc", "Done")));
        }
    }

    #[test]
    fn typing_keeps_the_caption_and_names_only_the_window_keys_that_work_in_a_box() {
        // Tab stays in a message box and g types a g there, so neither is
        // named while the person types.
        let typing = [("Return", "Send"), ("Esc", "Leave the box")];
        let status = status_keys(StatusMode::Typing, Some(("Chat", &typing)), "Ctrl+");
        assert_eq!(status.caption.as_deref(), Some("CHAT"));
        assert_eq!(
            text(&status),
            [
                ("Return", "Send"),
                ("Esc", "Leave the box"),
                ("Ctrl+K", "Commands"),
                ("Ctrl+1–9", "Fonso"),
            ]
        );
    }

    #[test]
    fn over_a_covered_page_only_the_shortcut_key_commands_are_named() {
        // The page under a quick session keeps its focused pane, whose keys
        // do nothing while it is covered.
        let status = status_keys(
            StatusMode::Covered,
            Some(("Board", crate::pane_keys::BOARD)),
            "Ctrl+",
        );
        assert_eq!(status.caption, None);
        assert_eq!(
            text(&status),
            [("Ctrl+K", "Commands"), ("Ctrl+1–9", "Fonso")]
        );
    }

    #[test]
    fn pane_steps_wrap_in_both_directions() {
        assert_eq!(step(4, Some(3), 1), Some(0));
        assert_eq!(step(4, Some(0), -1), Some(3));
        assert_eq!(step(4, Some(2), 7), Some(1));
    }

    #[test]
    fn pane_steps_enter_at_either_end_or_stay_out_when_empty() {
        assert_eq!(step(4, None, 1), Some(0));
        assert_eq!(step(4, None, -1), Some(3));
        assert_eq!(step(0, None, 1), None);
    }

    #[test]
    fn page_steps_skip_places_and_wrap_or_enter_from_a_place() {
        let pages = [true, false, true, true, false];
        assert_eq!(step_view(pages, 0, 1), Some(2));
        assert_eq!(step_view(pages, 3, 1), Some(0));
        assert_eq!(step_view(pages, 0, -1), Some(3));
        assert_eq!(step_view(pages, 1, 1), Some(0));
        assert_eq!(step_view(pages, 4, -1), Some(3));
        assert_eq!(step_view([false], 0, 1), None);
    }

    #[test]
    fn rail_steps_follow_its_order_and_step_from_the_first_if_unlisted() {
        let order = ["second", "third", "first"];
        assert_eq!(step_alfonso(&order, &"second", 1), Some(1));
        assert_eq!(step_alfonso(&order, &"first", 1), Some(0));
        assert_eq!(step_alfonso(&order, &"second", -1), Some(2));
        assert_eq!(step_alfonso(&order, &"unlisted", 1), Some(1));
        assert_eq!(step_alfonso(&order, &"unlisted", -1), Some(2));
        assert_eq!(step_alfonso(&[], &"unlisted", 1), None);
    }

    #[test]
    fn pane_letters_follow_reading_order_and_run_out() {
        let labels: String = (0..23).map(pane_letter).collect();
        assert_eq!(labels, "asdfqwertyuiopzxcvbnm??");
    }

    #[test]
    fn a_single_matching_key_picks_a_pane_and_other_keys_dismiss() {
        assert_eq!(pick_pane(8, "e"), Some(6));
        assert_eq!(pick_pane(23, "?"), Some(21));
        assert_eq!(pick_pane(8, "u"), None);
        assert_eq!(pick_pane(8, "escape"), None);
        assert_eq!(pick_pane(8, "as"), None);
        assert_eq!(pick_pane(0, "a"), None);
    }
}
