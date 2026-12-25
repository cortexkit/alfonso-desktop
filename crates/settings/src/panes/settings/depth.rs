//! Which settings a page shows for the person's technical level. A module
//! marks each setting `simple`, `advanced` or `expert` with the
//! `x-ck-level` keyword of Subconscious's settings schemas; the switch on
//! Settings' bar picks how far a page goes.
//!
//! The rules are Subconscious's own (subc-config 0.1.20): a setting
//! inherits the nearest level a group around it declares and can only be
//! as technical or more; a setting nothing classifies reads as `advanced`,
//! and a word this app doesn't know reads as `expert`. A group, or a
//! section, that declares no level of its own shows while any setting in
//! it shows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::forms::{self, Form, Position};
use super::{Section, words};
use crate::chat_levels::Level as Savviness;
use crate::wire::settings::Field;

/// How far the settings shown go, from the plainest to every setting.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Depth {
    Simple,
    #[default]
    Advanced,
    Expert,
}

/// The switch's choices, in the order it shows them.
pub const DEPTHS: [Depth; 3] = [Depth::Simple, Depth::Advanced, Depth::Expert];

impl Depth {
    /// The word on the switch.
    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Advanced => "Advanced",
            Self::Expert => "Expert",
        }
    }

    /// Where the switch starts for a person who hasn't moved it: their
    /// technical level as Entorhinal's profile gives it (1 is Simple, 2
    /// Advanced, 3 Expert), which the app already reads for the level a
    /// chat opens at. Before the profile is read, or when it gives none,
    /// Advanced.
    pub fn for_person(level: Option<Savviness>) -> Self {
        match level {
            Some(Savviness::Conversation) => Self::Simple,
            Some(Savviness::Everything) => Self::Expert,
            _ => Self::Advanced,
        }
    }
}

/// The level a module declares on one setting or group, read from its
/// `x-ck-level` keyword. This is the only place the keyword is read: the
/// keyword's shape is taken from Subconscious's rules, and once Subconscious
/// publishes sample schemas that carry it, a change in their shape is
/// handled here alone. None when the schema declares no level here.
pub fn declared(field: &Field) -> Option<Depth> {
    let word = field.annotations.get("x-ck-level")?;
    Some(match word.as_str() {
        Some("simple") => Depth::Simple,
        Some("advanced") => Depth::Advanced,
        // A word this app doesn't know, or a value that isn't a word, is
        // read as the most technical so it never shows too early.
        _ => Depth::Expert,
    })
}

/// A setting's own level once the groups around it are counted: the most
/// technical of its own and its nearest group's, since a setting can't be
/// plainer than the group it sits in.
fn inherited(parent: Option<Depth>, field: &Field) -> Option<Depth> {
    parent.max(declared(field))
}

/// Whether a row's place on the page is its members' rather than its own:
/// a group or an object of named settings, each of which is classified on
/// its own.
fn holds_members(field: &Field) -> bool {
    matches!(
        forms::form(field, Position::Row),
        Form::Object | Form::Switches | Form::Group
    )
}

/// The plainest level at which `field` shows, inside groups whose levels
/// come to `parent`.
pub fn first_shown(field: &Field, parent: Option<Depth>) -> Depth {
    let own = inherited(parent, field);
    if holds_members(field)
        && let Some(plainest) = field
            .children
            .iter()
            // A member its module hides never shows, at any level.
            .filter(|child| !super::dependencies::hidden(child))
            .map(|child| first_shown(child, own))
            .min()
    {
        return plainest;
    }
    own.unwrap_or(Depth::Advanced)
}

/// Whether `field` shows when the switch is at `at`.
pub fn shows(field: &Field, parent: Option<Depth>, at: Depth) -> bool {
    first_shown(field, parent) <= at
}

/// The level the groups around a section's rows declare, which each row
/// inherits.
pub fn section_level(section: &Section<'_>) -> Option<Depth> {
    section.group.and_then(declared)
}

/// The level the settings named along `path` come to, from the top-level
/// group down to the setting `path` names: what a setting inside it
/// inherits. A map's key or a list's item adds nothing of its own.
pub fn level_at(schema: &crate::wire::settings::Schema, path: &str) -> Option<Depth> {
    let mut level = None;
    if path.len() < 2 {
        return level;
    }
    let mut fields = &schema.fields;
    let mut at = 0;
    while let Some(next) = path[at + 1..]
        .find('/')
        .map(|cut| cut + at + 1)
        .or_else(|| (at < path.len()).then_some(path.len()))
    {
        let Some(field) = fields.iter().find(|field| field.pointer == path[..next]) else {
            break;
        };
        level = level.max(declared(field));
        fields = &field.children;
        if next == path.len() {
            break;
        }
        at = next;
    }
    level
}

/// Whether the row of the setting at `row` holds `reveal`: the setting a
/// search led to, or a group around it. A revealed setting shows whatever
/// the switch shows, with the rows around it, until the window leaves its
/// page; the switch itself stays where the person put it.
pub fn holds(row: &str, reveal: Option<&str>) -> bool {
    reveal.is_some_and(|reveal| {
        reveal
            .strip_prefix(row)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
    })
}

/// Whether the row of `field`, in a section whose groups come to
/// `parent`, shows at `at`: at its level, or holding `reveal`.
pub fn row_shows(field: &Field, parent: Option<Depth>, at: Depth, reveal: Option<&str>) -> bool {
    shows(field, parent, at) || holds(&field.pointer, reveal)
}

/// A section's rows that show at `at`, and the one holding `reveal`, in
/// page order.
pub fn shown_rows<'a>(section: &Section<'a>, at: Depth, reveal: Option<&str>) -> Vec<&'a Field> {
    let parent = section_level(section);
    forms::page_rows(&section.fields)
        .into_iter()
        .filter(|field| row_shows(field, parent, at, reveal))
        .collect()
}

/// How many of a page's rows each level past `at` adds: the rows that show
/// first at that level, but for the one holding `reveal`, which shows.
pub fn left_out(
    sections: &[Section<'_>],
    at: Depth,
    reveal: Option<&str>,
) -> BTreeMap<Depth, usize> {
    let mut counts = BTreeMap::new();
    for section in sections {
        let parent = section_level(section);
        for field in forms::page_rows(&section.fields) {
            let level = first_shown(field, parent);
            if level > at && !holds(&field.pointer, reveal) {
                *counts.entry(level).or_insert(0) += 1;
            }
        }
    }
    counts
}

/// The quiet line at the end of a page that leaves settings out: how many
/// the other levels add, naming the levels that add any. None when the
/// page shows every setting.
pub fn more_line(left_out: &BTreeMap<Depth, usize>) -> Option<String> {
    let count: usize = left_out.values().sum();
    if count == 0 {
        return None;
    }
    let levels: Vec<&str> = left_out
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(level, _)| level.name())
        .collect();
    Some(words::more_settings(count, &levels))
}

/// One line of a module's page, by what it shows rather than by its place
/// among the lines, so the same line can be found once the switch moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A section's heading, by the section's key.
    Heading(String),
    /// A section's feature switch, by the section's key.
    Feature(String),
    /// A setting's row, by its pointer.
    Field(String),
    /// The line that says how many settings the other levels add.
    More,
    /// The line that links to Everywhere for the settings only it can
    /// change, at the end of a workspace's or a project's page.
    Everywhere,
    /// A line of its own on one module's page, such as a link or a note
    /// the Routing page adds, by its name.
    Link(String),
}

/// Where the reader is once the switch moves: the line of `new` that
/// stands for `old[at]`, the first line in sight before the move. That is
/// the same line, else its nearest ancestor still shown (the setting it
/// belongs to, then its section's heading). A line with no such ancestor,
/// such as the heading of a section the new level leaves out, gives way to
/// the first line after it that still shows. None when nothing from it on
/// still shows.
pub fn kept_line(old: &[Line], at: usize, new: &[Line]) -> Option<usize> {
    let find = |line: &Line| new.iter().position(|shown| shown == line);
    let line = old.get(at)?;
    if let Some(found) = find(line) {
        return Some(found);
    }
    let ancestor = match line {
        Line::Field(pointer) => pointer
            .rmatch_indices('/')
            .filter(|(cut, _)| *cut > 0)
            .map(|(cut, _)| &pointer[..cut])
            .find_map(|parent| {
                find(&Line::Field(parent.into())).or_else(|| find(&Line::Heading(parent.into())))
            })
            .or_else(|| {
                // The section the setting is in: the nearest heading above.
                old[..at]
                    .iter()
                    .rev()
                    .find(|line| matches!(line, Line::Heading(_)))
                    .and_then(find)
            }),
        Line::Feature(section) => find(&Line::Heading(section.clone())),
        Line::Heading(_) | Line::More | Line::Everywhere | Line::Link(_) => None,
    };
    ancestor.or_else(|| old[at + 1..].iter().find_map(find))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::panes::settings::form_sections;
    use crate::wire::settings::{Schema, decode_schema};

    fn schema(properties: Value) -> Schema {
        decode_schema(
            json!({"module_id":"m", "schema_digest":"d",
                "schema":{"type":"object","properties":properties}})
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    }

    fn titles(schema: &Schema, at: Depth) -> Vec<String> {
        form_sections(&schema.fields)
            .iter()
            .flat_map(|section| shown_rows(section, at, None))
            .map(|field| field.pointer.clone())
            .collect()
    }

    #[test]
    fn pinned_setting_levels_show_the_union_and_array_once_each() {
        let schema = decode_schema(include_bytes!(
            "../../../../../fixtures/config-settings-v1/schema-setting-levels.reply.json"
        ))
        .unwrap();
        let sections = form_sections(&schema.fields);
        let history = sections
            .iter()
            .find(|section| section.key == "/history")
            .unwrap();
        assert_eq!(section_level(history), Some(Depth::Advanced));
        assert_eq!(level_at(&schema, "/history/days"), Some(Depth::Advanced));
        assert_eq!(
            level_at(&schema, "/history/cache_limit"),
            Some(Depth::Expert)
        );
        assert_eq!(titles(&schema, Depth::Simple), ["/enabled"]);
        assert_eq!(
            titles(&schema, Depth::Advanced),
            ["/backend", "/enabled", "/history/days"]
        );
        assert_eq!(
            titles(&schema, Depth::Expert),
            [
                "/backend",
                "/enabled",
                "/search_paths",
                "/history/cache_limit",
                "/history/days"
            ]
        );
    }

    #[test]
    fn levels_read_each_declared_word_and_take_unknown_words_as_expert() {
        let schema = schema(json!({
            "a": {"type":"integer", "x-ck-level":"simple"},
            "b": {"type":"integer", "x-ck-level":"advanced"},
            "c": {"type":"integer", "x-ck-level":"expert"},
            "d": {"type":"integer", "x-ck-level":"wizard"},
            "e": {"type":"integer", "x-ck-level":3},
            "f": {"type":"integer"}
        }));
        let found: Vec<_> = schema.fields.iter().map(declared).collect();
        assert_eq!(
            found,
            [
                Some(Depth::Simple),
                Some(Depth::Advanced),
                Some(Depth::Expert),
                Some(Depth::Expert),
                Some(Depth::Expert),
                None
            ]
        );
        // Unclassified settings read as advanced.
        assert_eq!(titles(&schema, Depth::Simple), ["/a"]);
        assert_eq!(titles(&schema, Depth::Advanced), ["/a", "/b", "/f"]);
        assert_eq!(titles(&schema, Depth::Expert).len(), 6);
    }

    #[test]
    fn a_setting_inherits_its_group_level_and_can_only_be_more_technical() {
        let schema = schema(json!({
            "plain": {"type":"integer", "x-ck-level":"simple"},
            "tuning": {"type":"object", "x-ck-level":"expert", "properties": {
                "simple_inside": {"type":"integer", "x-ck-level":"simple"},
                "untagged": {"type":"integer"}
            }},
            "basics": {"type":"object", "x-ck-level":"simple", "properties": {
                "untagged": {"type":"integer"},
                "deeper": {"type":"integer", "x-ck-level":"advanced"}
            }}
        }));
        assert_eq!(
            titles(&schema, Depth::Simple),
            ["/plain", "/basics/untagged"]
        );
        assert_eq!(
            titles(&schema, Depth::Advanced),
            ["/plain", "/basics/untagged", "/basics/deeper"]
        );
        assert_eq!(
            titles(&schema, Depth::Expert),
            [
                "/plain",
                "/tuning/simple_inside",
                "/tuning/untagged",
                "/basics/untagged",
                "/basics/deeper"
            ]
        );
    }

    #[test]
    fn an_untagged_group_shows_while_any_setting_in_it_shows() {
        let schema = schema(json!({
            "group": {"type":"object", "properties": {
                "row": {"type":"object", "properties": {
                    "plain": {"type":"boolean", "x-ck-level":"simple"},
                    "deep": {"type":"boolean", "x-ck-level":"expert"}
                }},
                "hidden": {"type":"object", "properties": {
                    "deep": {"type":"boolean", "x-ck-level":"expert"}
                }}
            }}
        }));
        assert_eq!(titles(&schema, Depth::Simple), ["/group/row"]);
        assert_eq!(
            titles(&schema, Depth::Expert),
            ["/group/row", "/group/hidden"]
        );
    }

    #[test]
    fn the_line_at_a_page_end_counts_what_each_level_past_the_switch_adds() {
        let schema = schema(json!({
            "a": {"type":"integer", "x-ck-level":"simple"},
            "b": {"type":"integer"},
            "c": {"type":"integer"},
            "d": {"type":"integer", "x-ck-level":"expert"}
        }));
        let sections = form_sections(&schema.fields);
        let line = |at| more_line(&left_out(&sections, at, None));
        assert_eq!(
            line(Depth::Simple).as_deref(),
            Some("3 more settings show under Advanced and Expert.")
        );
        assert_eq!(
            line(Depth::Advanced).as_deref(),
            Some("1 more setting shows under Expert.")
        );
        assert_eq!(line(Depth::Expert), None);
    }

    /// A setting a search led to shows on its page, with the row around
    /// it, whatever the switch shows, and the line at the page's end no
    /// longer counts it.
    #[test]
    fn a_setting_a_search_led_to_shows_at_any_depth() {
        let schema = schema(json!({
            "a": {"type":"integer", "x-ck-level":"simple"},
            "group": {"type":"object", "properties": {
                "row": {"type":"object", "properties": {
                    "deep": {"type":"boolean", "x-ck-level":"expert"}
                }},
                "other": {"type":"integer", "x-ck-level":"expert"}
            }}
        }));
        let sections = form_sections(&schema.fields);
        let rows = |reveal| -> Vec<String> {
            sections
                .iter()
                .flat_map(|section| shown_rows(section, Depth::Simple, reveal))
                .map(|field| field.pointer.clone())
                .collect()
        };
        assert_eq!(rows(None), ["/a"]);
        assert_eq!(rows(Some("/group/row/deep")), ["/a", "/group/row"]);
        assert_eq!(
            more_line(&left_out(&sections, Depth::Simple, Some("/group/row/deep"))).as_deref(),
            Some("1 more setting shows under Expert.")
        );
        assert!(holds("/group/row", Some("/group/row")));
        assert!(!holds("/group/ro", Some("/group/row/deep")));
    }

    #[test]
    fn the_switch_starts_at_the_person_s_technical_level() {
        assert_eq!(
            Depth::for_person(Some(Savviness::Conversation)),
            Depth::Simple
        );
        assert_eq!(
            Depth::for_person(Some(Savviness::Activity)),
            Depth::Advanced
        );
        assert_eq!(
            Depth::for_person(Some(Savviness::Everything)),
            Depth::Expert
        );
        assert_eq!(Depth::for_person(None), Depth::Advanced);
    }

    /// Moving the switch keeps the reader at the line they were reading,
    /// else at its nearest ancestor still shown, else at the next line that
    /// still shows.
    #[test]
    fn the_line_in_sight_or_its_nearest_shown_ancestor_stays_after_a_switch() {
        use Line::{Feature, Field, Heading, More};
        let field = |pointer: &str| Field(pointer.into());
        let heading = |key: &str| Heading(key.into());
        let expert = [
            heading(""),
            field("/plain"),
            field("/deep"),
            heading("/history"),
            Feature("/history".into()),
            field("/history/budget"),
            field("/history/budget/cap"),
            heading("/expert_only"),
            field("/expert_only/knob"),
            heading("/tail"),
            field("/tail/last"),
        ];
        let simple = [
            heading(""),
            field("/plain"),
            heading("/history"),
            field("/history/budget"),
            heading("/tail"),
            field("/tail/last"),
            More,
        ];
        let at = |line: &Line| expert.iter().position(|old| old == line).unwrap();
        // The same line where it still shows.
        assert_eq!(kept_line(&expert, at(&field("/plain")), &simple), Some(1));
        // A member left out: the setting that holds it.
        assert_eq!(
            kept_line(&expert, at(&field("/history/budget/cap")), &simple),
            Some(3)
        );
        // A loose setting left out: its section's heading.
        assert_eq!(kept_line(&expert, at(&field("/deep")), &simple), Some(0));
        // A feature switch: its section's heading.
        assert_eq!(
            kept_line(&expert, at(&Feature("/history".into())), &simple),
            Some(2)
        );
        // A whole section left out: the next line still shown.
        assert_eq!(
            kept_line(&expert, at(&field("/expert_only/knob")), &simple),
            Some(4)
        );
        assert_eq!(
            kept_line(&expert, at(&heading("/expert_only")), &simple),
            Some(4)
        );
        // Nothing from the line on still shows.
        assert_eq!(kept_line(&simple, 6, &expert), None);
    }
}
