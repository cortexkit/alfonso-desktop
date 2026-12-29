//! Generated media in Budgets: the section between Overall and the rows
//! by computer and by Alfonso, as the list's lines draw it. What it lists
//! and which controls can act is core's ([`list::section`]); this file
//! names the targets from the fleet and the project registry the page
//! already reads, and draws the lines. A rule's dialog and what its
//! controls do are in [`super::budget_media_edit`]; a rule's facts and
//! Check an Alfonso are dialogs in [`crate::dialog::budget`].

use alfonso_core::panes::spending::base::Base;
use alfonso_core::panes::spending::media::list::{self, Row, Section, Slot, StatusMedia};
use alfonso_core::panes::spending::media::record::Record;
use alfonso_core::panes::spending::media::review::{RuleReview, reviewed};
use alfonso_core::panes::spending::media::{Covers, MediaKind, Roster, Saved, view};
use alfonso_core::panes::spending::{self as rules, Bar, Named, Tone, settings as limits};
use rune::{El, Tx, col, el, row};

use super::budget_media_edit as edit;
use super::budgets::{
    Edge, LEAD, Layout, alert, caption, card_piece, meter, pressable, styled, tag,
};
use crate::icons;
use crate::state::{App, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{BODY, HEADING, S2, S8, S10, S12, S24, TEXT, TITLE};

/// The Alfonsos, projects and workspaces a rule's target is named from,
/// and the sign-ins a check's ordinary limit can be for: the ones Budgets
/// already reads for its rows, never a list of its own.
pub(crate) struct People {
    agents: Vec<Named>,
    projects: Vec<Named>,
    workspaces: Vec<Named>,
    sign_ins: Vec<Named>,
}

impl People {
    pub(crate) fn roster(&self) -> Roster<'_> {
        Roster {
            agents: &self.agents,
            projects: &self.projects,
            workspaces: &self.workspaces,
            sign_ins: &self.sign_ins,
        }
    }
}

/// Check the selected Alfonso without grouping and sorting the entire
/// list on every frame that the dialog is open.
pub(crate) fn alfonso_listed(s: &App, id: &str) -> bool {
    s.model.agent(id).is_some_and(rules::can_budget_here)
}

/// Whether project `id` is one the project registry Budgets reads lists,
/// as [`rules::projects`] names them: a project with an id.
pub(crate) fn project_listed(s: &App, id: &str) -> bool {
    s.data
        .projects
        .registry
        .as_ref()
        .and_then(|listing| listing.projects.as_deref())
        .unwrap_or_default()
        .iter()
        .any(|project| project.id() == Some(id))
}

/// Who and what a rule can be for, from the fleet, the project registry
/// and the vault's sign-ins as Budgets has them now.
pub(crate) fn people(s: &App) -> People {
    let (agents, projects, sign_ins) = crate::panes::settings::with_spending_inputs(s, |inputs| {
        (
            inputs.agents.to_vec(),
            inputs.projects.to_vec(),
            inputs.every_sign_in.to_vec(),
        )
    });
    let workspaces = s
        .data
        .projects
        .registry
        .as_ref()
        .and_then(|listing| listing.workspaces.as_deref())
        .unwrap_or_default()
        .iter()
        .filter_map(|workspace| {
            Some(Named {
                id: workspace.workspace_id.clone()?,
                name: workspace.name.clone(),
                about: None,
                provider: None,
            })
        })
        .collect();
    People {
        agents,
        projects,
        workspaces,
        sign_ins,
    }
}

/// The media rules the status reported, when it sent a readable list.
pub(crate) fn reported(s: &App) -> Option<&[alfonso_core::wire::spend_limits::MediaRule]> {
    match StatusMedia::of(s.data.spending.read.as_ref()) {
        StatusMedia::Read(listed) => Some(&listed.items),
        _ => None,
    }
}

/// The accepted settings' saved list, while they are read.
pub(crate) fn saved(s: &App) -> Option<Saved> {
    s.data
        .settings
        .show_pairs
        .get(&limits::key())
        .map(Saved::of)
}

/// The changes to media rules the draft records.
pub(crate) fn record(s: &App) -> Option<Record> {
    s.data
        .settings
        .drafts
        .get(&limits::key())
        .and_then(|draft| draft.media_record())
        .cloned()
}

/// The section as it stands, and the draft's record it was drawn over,
/// which a removal's Undo is checked against.
pub(crate) struct Shown {
    pub(crate) section: Section,
    pub(crate) record: Option<Record>,
}

pub(crate) fn shown(s: &App) -> Shown {
    let reading = matches!(super::budgets::base(s), Base::Reading);
    let people = people(s);
    let section = list::section(
        StatusMedia::of(s.data.spending.read.as_ref()),
        list::Settings::of(&s.data.settings, reading),
        &people.roster(),
    );
    Shown {
        section,
        record: record(s),
    }
}

/// Every media rule the draft changes, as Review and the bar under the
/// list say them.
pub(crate) fn reviews(s: &App) -> Vec<RuleReview> {
    let (Some(saved), Some(record)) = (saved(s), record(s)) else {
        return Vec::new();
    };
    let people = people(s);
    reviewed(&saved, &record, reported(s), &people.roster())
}

/// One line of the section in Budgets' list.
pub(super) enum Line {
    Head,
    Explanation,
    /// Why the status's rules aren't shown.
    Notice(&'static str),
    /// A rule the status or the settings hold couldn't be read.
    Incomplete,
    Rule {
        at: usize,
        edge: Edge,
    },
    /// What applies when no rule matches, in the rules' card.
    Default {
        edge: Edge,
    },
}

/// The section's lines, in their order on the page.
pub(super) fn lines(shown: &Shown) -> Vec<Line> {
    let section = &shown.section;
    let mut lines = vec![Line::Head, Line::Explanation];
    lines.extend(section.notice.map(Line::Notice));
    if section.incomplete {
        lines.push(Line::Incomplete);
    }
    let count = section.rows.len() + usize::from(section.default_row.is_some());
    lines.extend((0..section.rows.len()).map(|at| Line::Rule {
        at,
        edge: Edge::at(at, count),
    }));
    if section.default_row.is_some() {
        lines.push(Line::Default {
            edge: Edge::at(count - 1, count),
        });
    }
    lines
}

/// Line `line`'s key in the list: a rule's is its id, which it keeps
/// while it moves, is changed or waits to be saved.
pub(super) fn key(shown: &Shown, line: &Line) -> String {
    match line {
        Line::Head => "head-media".into(),
        Line::Explanation => "media-explanation".into(),
        Line::Notice(_) => "media-notice".into(),
        Line::Incomplete => "media-incomplete".into(),
        Line::Rule { at, .. } => shown.section.rows.get(*at).map_or_else(
            || format!("media-row-{at}"),
            |row| format!("media-rule-{}", row.id),
        ),
        Line::Default { .. } => "media-default".into(),
    }
}

/// About how tall a line is before it has been measured.
pub(super) fn estimate(line: &Line) -> f32 {
    match line {
        Line::Head => 2. * S24,
        Line::Explanation | Line::Notice(_) | Line::Incomplete => S24,
        Line::Rule { .. } | Line::Default { .. } => 2. * S24 + S10,
    }
}

/// The key of Add rule… in `pane`.
pub(crate) fn add_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets-media-add")
}

/// The key of Check an Alfonso… in `pane`.
pub(crate) fn check_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets-media-check")
}

/// The key of rule `id`'s Edit, or Undo, in `pane`.
pub(crate) fn slot_key(pane: u64, id: &str) -> String {
    format!("analytics-{pane}-budgets-media-{id}-slot")
}

/// The key of rule `id`'s amount, which opens its facts, in `pane`.
pub(crate) fn usage_key(pane: u64, id: &str) -> String {
    format!("analytics-{pane}-budgets-media-{id}-usage")
}

/// An outlined command beside the section's heading or a rule's line: off,
/// with why spoken after its name, while `blocked`. Return presses it as
/// Space does; a control that is off takes no press.
fn control(
    s: &App,
    words: &str,
    spoken: String,
    blocked: bool,
    key: String,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let button = action::button(&s.palette, words, Weight::Plain, Size::Compact, !blocked)
        .press_on_return()
        .key(key)
        .label(spoken);
    if blocked {
        button
    } else {
        button.on_press(press)
    }
}

/// A control of the section, with why it is off spoken after its name.
fn section_control(
    s: &App,
    words: &'static str,
    blocked: Option<String>,
    key: String,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let label = match &blocked {
        Some(why) => format!("{words}, {why}"),
        None => words.to_owned(),
    };
    control(s, words, label, blocked.is_some(), key, press)
}

/// Line `line`, as window `window` shows it in `pane`.
pub(super) fn build(
    s: &App,
    window: WindowId,
    pane: u64,
    shown: &Shown,
    line: &Line,
    lay: Layout,
    key: &str,
) -> El {
    let p = &s.palette;
    let section = &shown.section;
    match line {
        Line::Head => {
            let check = section_control(
                s,
                view::CHECK,
                section.check.err().map(str::to_owned),
                check_key(pane),
                move |s, tx| crate::dialog::budget::check::open(s, pane, tx),
            );
            let add_blocked = section
                .add
                .err()
                .map(str::to_owned)
                .or_else(|| edit::blocked(s, window));
            let add = section_control(
                s,
                view::ADD_RULE,
                add_blocked,
                add_key(pane),
                move |s, tx| edit::open(s, pane, None, tx),
            );
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gaps(S8, S8)
                .pt(S24)
                .pb(S2)
                .child(
                    styled(view::SECTION, HEADING, p.ink)
                        .role("heading")
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .wrap(),
                )
                .child(row().gap(S8).center_y().child(check).child(add))
        }
        Line::Explanation => col().w_full().pb(S8).child(caption(view::EXPLANATION, p)),
        Line::Notice(words) => alert(*words, p),
        Line::Incomplete => alert(view::INCOMPLETE, p),
        Line::Rule { at, edge } => match section.rows.get(*at) {
            Some(data) => card_piece(rule_row(s, window, pane, shown, data, lay, key), *edge, p),
            None => el(),
        },
        Line::Default { edge } => match &section.default_row {
            Some(default) => {
                let face = row()
                    .w_full()
                    .min_w(0.)
                    .gap(S10)
                    .px(lay.pad)
                    .py(S10)
                    .center_y()
                    .role("text")
                    .label(format!(
                        "{}. {}. {}.",
                        default.title, default.terms, default.line
                    ))
                    .child(lead(&icons::BELL, p))
                    .child(names(&default.title, default.terms, None, key, p))
                    .child(styled(default.line, TEXT, p.ink_2).nowrap().a11y_hidden());
                card_piece(face, *edge, p)
            }
            None => el(),
        },
    }
}

fn lead(glyph: &'static rune::Icon, p: &crate::palette::Palette) -> El {
    el().size(LEAD, LEAD)
        .center()
        .a11y_hidden()
        .child(icon(glyph, 15., p.ink_3))
}

/// A rule's name, with its mark when the draft changes it, and its terms
/// under it.
fn names(
    title: &str,
    terms: &str,
    mark: Option<&'static str>,
    key: &str,
    p: &crate::palette::Palette,
) -> El {
    col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S2)
        .a11y_hidden()
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(styled(title, TITLE, p.ink).min_w(0.).shrink().truncate())
                .children(mark.map(|mark| {
                    tag(mark, p.ink_2, p.raised, p.control_rule).key(format!("{key}-mark"))
                })),
        )
        .child(styled(terms, TEXT, p.ink_3).min_w(0.).shrink().truncate())
}

/// The mark at a rule's start: what it covers, or a bell for one that asks.
fn glyph(data: &Row) -> &'static rune::Icon {
    if data.terms == alfonso_core::panes::spending::media::ASK {
        return &icons::BELL;
    }
    match data.covers {
        Covers::Only(MediaKind::Video) => &icons::PLAY,
        Covers::Only(MediaKind::Image) => &icons::IMAGE,
        _ => &icons::WALLET,
    }
}

/// What a screen reader says for a rule's row.
fn spoken(data: &Row) -> String {
    let mut words = data.title.clone();
    if let Some(mark) = data.mark() {
        words.push_str(&format!(", {mark}"));
    }
    words.push_str(&format!(". {}.", data.terms));
    match &data.balance {
        Some(balance) => words.push_str(&format!(" {}.", balance.left)),
        None if data.unavailable => words.push_str(&format!(" {}.", rules::TOTAL_UNREAD)),
        None => {}
    }
    words
}

/// One rule: its mark, name and terms; what is left with its bar, which
/// opens the rule's facts; then Edit, or Undo for a rule being removed.
fn rule_row(
    s: &App,
    window: WindowId,
    pane: u64,
    shown: &Shown,
    data: &Row,
    lay: Layout,
    key: &str,
) -> El {
    let p = &s.palette;
    let usage = match &data.balance {
        Some(balance) => {
            let tone = if balance.reached {
                Tone::Reached
            } else if balance.part >= 0.8 {
                Tone::Near
            } else {
                Tone::Room
            };
            let ink = if balance.reached {
                p.page_warning
            } else {
                p.ink_2
            };
            let face = col()
                .w(lay.amount)
                .gap(S8)
                .items_end()
                .role("button")
                .label(format!("{}, {}", data.title, balance.left))
                .child(styled(&balance.left, TEXT, ink).nowrap())
                .child(meter(
                    Bar {
                        part: balance.part,
                        tone,
                    },
                    format!("{key}-usage"),
                    p,
                ));
            let id = data.id.clone();
            Some(
                pressable(face, usage_key(pane, &data.id), move |s, tx| {
                    edit::open_facts(s, pane, &id, tx)
                })
                .radius(crate::ui::scale::RADIUS_CARD),
            )
        }
        // An allowance whose amounts aren't known shows a dash, never zero.
        None if data.unavailable => Some(
            row()
                .w(lay.amount)
                .justify_end()
                .a11y_hidden()
                .child(styled("\u{2014}", BODY, p.faint_words())),
        ),
        None => None,
    };
    let slot = slot(s, window, pane, shown, data);
    let line = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(lay.pad)
        .py(S10)
        .center_y()
        .child(
            row()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S10)
                .center_y()
                .role("text")
                .label(spoken(data))
                .child(lead(glyph(data), p))
                .child(names(&data.title, &data.terms, data.mark(), key, p)),
        )
        .children(usage)
        .child(slot);
    if lay.wrapped {
        return line.flex_wrap();
    }
    line
}

/// A rule's Edit, or Undo for a rule the draft removes, off with why while
/// it can't act.
fn slot(s: &App, window: WindowId, pane: u64, shown: &Shown, data: &Row) -> El {
    let blocked = match &data.slot {
        Slot::Edit(Err(why)) | Slot::Undo(Err(why)) => Some((*why).to_owned()),
        Slot::Edit(Ok(())) => edit::blocked(s, window),
        Slot::Undo(Ok(())) => super::budget_edit::edit_blocked(s, window),
    };
    let words = data.slot.label();
    let spoken = match &blocked {
        Some(why) => format!("{words} {}, {why}", data.title),
        None => format!("{words} {}", data.title),
    };
    let id = data.id.clone();
    let drawn = shown.record.clone();
    let undo = matches!(data.slot, Slot::Undo(_));
    control(
        s,
        words,
        spoken,
        blocked.is_some(),
        slot_key(pane, &data.id),
        move |s: &mut App, tx: &mut Tx| {
            if undo {
                edit::undo(s, pane, &id, drawn.as_ref(), tx);
            } else {
                edit::open(s, pane, Some(&id), tx);
            }
        },
    )
}

#[cfg(test)]
tests_in! { analytics:
    #[path = "budget_media_tests.rs"]
    pub(crate) mod tests;
}
