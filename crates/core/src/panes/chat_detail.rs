//! The Chat detail panel's words, controls and keyboard order.

use crate::chat_levels::{Detail, Kind, Level, Levels, Stretches, View, Width};

pub const TITLE: &str = "Chat detail";
pub const LEVELS: &str = "Detail level";
pub const FOLLOW: &str = "Match my technical level";
pub const WIDTH: &str = "Width";
pub const ADVANCED: &str = "Advanced";
pub const GROUP: &str = "Group";
pub const COLLAPSE: &str = "Collapse";
pub const STRETCHES: &str = "Stretches of work";
pub const RESET: &str = "Reset";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Levels,
    Reset,
    Width,
    Advanced,
    Show(Kind),
    Group(Kind),
    Collapse(Kind),
    Stretches,
    Switch(Switch),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Bubbles,
    Time,
    Tokens,
    Seal,
    Lines,
}

impl Switch {
    pub const ALL: [Self; 5] = [
        Self::Bubbles,
        Self::Time,
        Self::Tokens,
        Self::Seal,
        Self::Lines,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bubbles => "Messages in bubbles",
            Self::Time => "How long each call took",
            Self::Tokens => "What each result costs, in tokens",
            Self::Seal => "The mark of what is to be dropped",
            Self::Lines => "Lines between calls",
        }
    }
}

impl Control {
    pub fn label(self, level: Level) -> String {
        match self {
            Self::Levels => LEVELS.into(),
            Self::Reset => format!(
                "Reset {} to defaults",
                level.name(sentences::Language::English)
            ),
            Self::Width => WIDTH.into(),
            Self::Advanced => ADVANCED.into(),
            Self::Show(kind) => format!("Show {}", kind.label(sentences::Language::English)),
            Self::Group(kind) => format!("Group {}", kind.label(sentences::Language::English)),
            Self::Collapse(kind) => format!(
                "Collapse {}: {}",
                kind.label(sentences::Language::English),
                kind.short_form(sentences::Language::English)
                    .unwrap_or_default()
            ),
            Self::Stretches => STRETCHES.into(),
            Self::Switch(switch) => switch.label().into(),
        }
    }

    /// Absent controls have no meaning for the kind. Disabled ones become
    /// available when the kind is shown, without losing their values.
    pub fn toggle_value(self, view: &View) -> Option<Toggle> {
        let (on, enabled) = match self {
            Self::Show(kind) => (view.kind(kind).show, true),
            Self::Group(kind) if kind.can_stand_apart() => {
                let value = view.displayed_kind(kind);
                (value.group, value.show && view.grouping_available())
            }
            Self::Collapse(kind) if kind.short_form(sentences::Language::English).is_some() => {
                let value = view.kind(kind);
                (value.collapse, value.show)
            }
            Self::Switch(switch) => (
                match switch {
                    Switch::Bubbles => view.bubbles,
                    Switch::Time => view.time,
                    Switch::Tokens => view.tokens,
                    Switch::Seal => view.seal,
                    Switch::Lines => view.lines,
                },
                true,
            ),
            _ => return None,
        };
        Some(Toggle { on, enabled })
    }

    pub fn toggle(self, view: &mut View) -> bool {
        if !self.toggle_value(view).is_some_and(|value| value.enabled) {
            return false;
        }
        let value = match self {
            Self::Show(kind) => &mut view.kind_mut(kind).show,
            Self::Group(kind) => &mut view.kind_mut(kind).group,
            Self::Collapse(kind) => &mut view.kind_mut(kind).collapse,
            Self::Switch(Switch::Bubbles) => &mut view.bubbles,
            Self::Switch(Switch::Time) => &mut view.time,
            Self::Switch(Switch::Tokens) => &mut view.tokens,
            Self::Switch(Switch::Seal) => &mut view.seal,
            Self::Switch(Switch::Lines) => &mut view.lines,
            _ => unreachable!("only controls with a toggle value can be toggled"),
        };
        *value = !*value;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toggle {
    pub on: bool,
    pub enabled: bool,
}

pub struct Panel {
    pub subtitle: String,
    pub level_caption: String,
    pub level_description: String,
    pub show_reset: bool,
    pub advanced_note: Option<String>,
    pub detail: Detail,
    pub level: Level,
    pub values: View,
}

impl Panel {
    pub fn new(agent: &str, detail: Detail, level: Level, levels: &Levels, advanced: bool) -> Self {
        let name = level.name(sentences::Language::English);
        let show_reset = levels.changed(level);
        Self {
            subtitle: format!("How much of {agent}'s work the chat shows."),
            level_caption: format!("{name}:"),
            level_description: if show_reset {
                "changed by you.".into()
            } else {
                level.says(agent, sentences::Language::English)
            },
            show_reset,
            advanced_note: advanced
                .then(|| format!("These change what {name} shows, in every chat.")),
            detail,
            level,
            values: levels.view(level),
        }
    }

    /// Tab visits each choice group once, and skips absent and disabled switches.
    pub fn tab_order(&self) -> Vec<Control> {
        let mut order = vec![Control::Levels];
        if self.show_reset {
            order.push(Control::Reset);
        }
        order.extend([Control::Width, Control::Advanced]);
        if self.advanced_note.is_some() {
            for kind in Kind::ALL {
                order.extend(
                    [
                        Control::Show(kind),
                        Control::Group(kind),
                        Control::Collapse(kind),
                    ]
                    .into_iter()
                    .filter(|c| c.toggle_value(&self.values).is_some_and(|v| v.enabled)),
                );
            }
            order.push(Control::Stretches);
            order.extend(Switch::ALL.map(Control::Switch));
        }
        order
    }
}

fn step<T: Copy + PartialEq>(choices: &[T], current: T, forward: bool) -> T {
    let i = choices
        .iter()
        .position(|value| *value == current)
        .expect("current choice is listed");
    choices[(i + if forward { 1 } else { choices.len() - 1 }) % choices.len()]
}

pub fn step_level(level: Option<Level>, forward: bool) -> Option<Level> {
    let [conversation, activity, work, everything] = Level::ALL.map(Some);
    step(
        &[None, conversation, activity, work, everything],
        level,
        forward,
    )
}

pub fn step_width(width: Width, forward: bool) -> Width {
    step(&Width::ALL, width, forward)
}

pub fn step_stretches(stretches: Stretches, forward: bool) -> Stretches {
    step(&Stretches::ALL, stretches, forward)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_level_has_a_description_and_changed_level_has_reset() {
        let detail = Detail {
            level: Some(Level::Work),
            width: Width::Wide,
        };
        let mut levels = Levels::default();
        let panel = Panel::new("Focus", detail, Level::Work, &levels, false);
        assert_eq!(panel.subtitle, "How much of Focus's work the chat shows.");
        assert_eq!(panel.level_caption, "Work:");
        assert_eq!(
            panel.level_description,
            "The newest stretch open, call by call, with thinking and the mark of what is to be dropped. Older stretches are one line."
        );
        assert_eq!(
            panel.tab_order(),
            [Control::Levels, Control::Width, Control::Advanced]
        );
        let mut changed = Level::Work.view();
        Control::Switch(Switch::Time).toggle(&mut changed);
        levels.set(Level::Work, changed);
        let panel = Panel::new("Focus", detail, Level::Work, &levels, true);
        assert_eq!(panel.level_description, "changed by you.");
        assert_eq!(
            panel.advanced_note.as_deref(),
            Some("These change what Work shows, in every chat.")
        );
        assert_eq!(
            &panel.tab_order()[..4],
            [
                Control::Levels,
                Control::Reset,
                Control::Width,
                Control::Advanced
            ]
        );
        assert_eq!(Control::Reset.label(Level::Work), "Reset Work to defaults");
    }

    #[test]
    fn keyboard_skips_inapplicable_and_disabled_switches_in_order() {
        let detail = Detail {
            level: Some(Level::Work),
            ..Detail::default()
        };
        let panel = Panel::new(
            "Focus",
            detail,
            Level::Work,
            &crate::chat_levels::Levels::default(),
            true,
        );
        let order = panel.tab_order();
        use Control::*;
        assert_eq!(
            &order[3..7],
            [
                Show(Kind::Thinking),
                Group(Kind::Thinking),
                Collapse(Kind::Thinking),
                Show(Kind::Commentary)
            ]
        );
        assert!(!order.contains(&Group(Kind::Rides)));
        assert!(!order.contains(&Collapse(Kind::Edits)));
        assert!(order.contains(&Show(Kind::Housekeeping)));
        assert!(!order.contains(&Group(Kind::Housekeeping)));
        assert_eq!(
            &order[order.len() - 6..],
            [
                Stretches,
                Switch(self::Switch::Bubbles),
                Switch(self::Switch::Time),
                Switch(self::Switch::Tokens),
                Switch(self::Switch::Seal),
                Switch(self::Switch::Lines)
            ]
        );
        assert_eq!(
            Group(Kind::Housekeeping).toggle_value(&panel.values),
            Some(Toggle {
                on: true,
                enabled: false
            })
        );
        assert_eq!(
            Collapse(Kind::Thinking).label(Level::Work),
            "Collapse Thinking: Three lines of each piece"
        );
        let mut values = panel.values;
        assert!(!Group(Kind::Housekeeping).toggle(&mut values));
        assert!(Show(Kind::Housekeeping).toggle(&mut values));
        assert!(Group(Kind::Housekeeping).toggle(&mut values));
        assert!(!values.kind(Kind::Housekeeping).group);
    }

    #[test]
    fn hidden_stretches_disable_group_without_changing_the_saved_choices() {
        for level in Level::ALL {
            let mut view = level.view();
            view.stretches = Stretches::Hidden;
            for kind in Kind::ALL {
                view.kind_mut(kind).show = true;
                view.kind_mut(kind).group = kind != Kind::Arrivals;
            }
            let mut levels = Levels::default();
            levels.set(level, view.clone());
            let reopened = Levels::from_text(&levels.to_text().unwrap());
            let panel = Panel::new("Scout", Detail::default(), level, &reopened, true);
            let order = panel.tab_order();
            assert!(!order.iter().any(|c| matches!(c, Control::Group(_))));
            assert!(order.contains(&Control::Collapse(Kind::Sent)));
            let mut restored = panel.values;
            for kind in Kind::ALL {
                let group = Control::Group(kind);
                assert_eq!(
                    group.toggle_value(&restored),
                    kind.can_stand_apart().then_some(Toggle {
                        on: false,
                        enabled: false
                    })
                );
                assert!(!group.toggle(&mut restored));
            }
            assert_eq!(restored, view);
            for mode in [Stretches::Collapsed, Stretches::Older, Stretches::Open] {
                restored.stretches = mode;
                for kind in [Kind::Sent, Kind::Arrivals] {
                    assert_eq!(
                        Control::Group(kind).toggle_value(&restored),
                        Some(Toggle {
                            on: kind == Kind::Sent,
                            enabled: true
                        })
                    );
                }
            }
        }
    }

    #[test]
    fn choice_groups_move_in_both_directions() {
        assert_eq!(
            step_level(Some(Level::Activity), false),
            Some(Level::Conversation)
        );
        assert_eq!(step_level(Some(Level::Everything), true), None);
        assert_eq!(step_level(None, true), Some(Level::Conversation));
        assert_eq!(step_level(None, false), Some(Level::Everything));
        assert_eq!(step_width(Width::Comfortable, true), Width::Wide);
        assert_eq!(step_width(Width::Focused, false), Width::Wide);
        assert_eq!(
            step_stretches(Stretches::Hidden, true),
            Stretches::Collapsed
        );
    }
}
