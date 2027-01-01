//! The places listed in the rail drawn by [`crate::shell`], and the order
//! of its Alfonsos, which core's rail lays out
//! ([`alfonso_core::panes::rail`]). The rail counts Fonsos its filter hides;
//! Fleet says when no Fonso matches. The rail's header is [`head`], and
//! the panels its controls open, Filter and sort among them, are [`panel`].

use alfonso_core::model::{Agent, Model};
use alfonso_core::panes::rail::{Choice, RailList, hidden_words};
use rune::{Align, El, Tx, col, row, text};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::state::{App, InWindow, Which};
use crate::ui::scale::{META, RADIUS_RAIL_CONTROL, S2, S4, S6, S8, S10, S12, S16, TEXT};
use crate::views::Reach;
use alfonso_core::views::Page;

pub(crate) mod by_command;
pub(crate) mod filter_scenes;
pub(crate) mod head;
pub(crate) mod panel;
pub(crate) mod quick_area;
pub(crate) mod quick_delete;
pub(crate) mod quick_folder;
pub(crate) mod quick_form;
pub(crate) mod quick_personas;
pub(crate) mod quick_replace;
pub(crate) mod quick_scenes;
pub(crate) mod session_name;
pub(crate) mod sessions;
pub(crate) mod sight;
pub(crate) mod split;

pub(crate) fn places(views: &[Page]) -> impl Iterator<Item = &Page> {
    views
        .iter()
        .filter(|view| view.reach() == Some(Reach::Rail))
}

/// The Alfonsos a window's rail lists for `list`, in the order it draws
/// them, or for every workspace in the default order for none. The keys
/// that step through the rail or pick its Nth Alfonso follow this order, so
/// they reach the Alfonsos as the eye does.
pub fn order<'a>(model: &'a Model, list: Option<&RailList>) -> Vec<&'a Agent> {
    match list {
        Some(list) => alfonso_core::panes::rail::order(model, list),
        None => alfonso_core::panes::rail::order(model, &RailList::default()),
    }
}

/// Up to two letters for a name: "Clio" gives "CK", "Canary Head" "CH".
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let letters: String = match words.as_slice() {
        [one] => one.chars().take(2).collect(),
        [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
        [] => String::new(),
    };
    letters.to_uppercase()
}

/// What Fleet says in place of its Alfonsos when the filter matches none.
pub(crate) const NO_MATCHES: &str = "No matching Fonsos";
/// The control beside [`NO_MATCHES`] that shows every workspace again.
pub(crate) const CLEAR_FILTERS: &str = "Clear filters";
/// The quiet line after the last visible Fonso and the start of its button's
/// key (see [`clear_key`]).
pub(crate) const FILTER_SUMMARY: &str = "rail-filter-summary";
pub(crate) const SHOW_ALL: &str = "rail-show-all";

/// The rail's list and the summary scroll together, so showing only one
/// workspace still leaves the rest a single press away at the end of the list.
pub(crate) fn filter_summary(s: &InWindow, hidden: usize, waiting: usize) -> Option<El> {
    let list = &s.window().rail_list;
    let words = hidden_words(list, hidden, waiting)?;
    let p = &s.palette;
    let drawn = list.choices.clone();
    let key = clear_key(SHOW_ALL, &drawn);
    let focused_key = key.clone();
    let button = row()
        .key(key)
        .role("button")
        .label("Show all")
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .shrink_by(0.)
        .px(S4)
        .py(S2)
        .radius(RADIUS_RAIL_CONTROL)
        .hover_fill(p.sheet_2)
        .child(
            text("Show all")
                .font(META)
                .color(p.ink_2)
                .nowrap()
                .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let held = tx.focused() == Some(focused_key.as_str());
            // The button disappears with the filter. Keep the keyboard in
            // the rail if it was on that button, but don't take it otherwise.
            if clear_filters(s, tx, &drawn) && held {
                crate::ui::focus(tx, panel::FILTER_BUTTON);
            }
        });
    Some(
        row()
            .key(FILTER_SUMMARY)
            .w_full()
            .min_w(0.)
            .px(S6)
            .py(S4)
            .gap(S10)
            .center_y()
            .child(
                row()
                    .role("label")
                    .help(words.spoken.clone())
                    .label(words.spoken)
                    .min_w(0.)
                    .shrink()
                    .child(
                        text(words.visible)
                            .font(META)
                            .color(p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .wrap()
                            .a11y_hidden(),
                    ),
            )
            .child(button),
    )
}

/// Whether the filter of window `which` chooses some workspaces or projects
/// and the fleet's list of Alfonsos has answered. Only then does an empty
/// list mean that nothing matches: before the first answer, after a failed
/// read or while the daemon can't be reached, the Alfonsos are unknown, and
/// Fleet says so in its own words instead.
pub(crate) fn filter_answered(s: &App, which: impl Which) -> bool {
    !s.windows.get(which).rail_list.is_all()
        && alfonso_core::panes::fleet::notice(s.model.source, 0, &s.data.fleet, &s.data.link)
            .is_none()
}

/// [`NO_MATCHES`] with a Clear filters button under it, centred where the
/// Alfonsos would be, keyed `key`, its button keyed from `button` (see
/// [`clear_key`]). Nothing takes the keyboard by itself; the button is
/// reached and pressed like any other.
pub(crate) fn no_matches(s: &InWindow, key: String, button: &str) -> El {
    let drawn = s.window().rail_list.choices.clone();
    let button = clear_key(button, &drawn);
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .items_center()
        .px(S12)
        .py(S16)
        .gap(S8)
        .child(
            text(NO_MATCHES)
                .font(TEXT)
                .color(s.palette.ink_3)
                .wrap()
                .align(Align::Center)
                .w_full()
                .min_w(0.),
        )
        .child(
            crate::ui::action::compact(s, CLEAR_FILTERS, None, true, move |s, tx| {
                clear_filters(s, tx, &drawn);
            })
            .key(button),
        )
}

/// The key of a Clear filters control, starting `base`, drawn for the
/// filter `choices`. Another filter gives another key, so when a press went
/// down on the control for one filter and another filter was applied before
/// it came up, the control it went down on is gone and Rune presses nothing.
pub(crate) fn clear_key(base: &str, choices: &[Choice]) -> String {
    let mut hash = DefaultHasher::new();
    choices.hash(&mut hash);
    format!("{base}-{:016x}", hash.finish())
}

/// Shows every workspace again in the window the press came from, keeping
/// the order the person chose, but only while its filter is still `drawn`,
/// the one the pressed control was drawn for: a press that lands after
/// another filter was applied leaves that filter alone.
pub(crate) fn clear_filters(s: &mut App, tx: &mut Tx, drawn: &[Choice]) -> bool {
    let which = tx.window_key().map(str::to_owned);
    let which = which.as_deref();
    let list = &s.windows.get(which).rail_list;
    if list.is_all() || list.choices != drawn {
        return false;
    }
    tx.instant();
    s.windows.get_mut(which).rail_list.choices.clear();
    true
}

/// How the rail draws reports under the Alfonsos they report to. Only the
/// Project order nests them. Sorting by name or by the number of questions
/// and approvals waiting for the person keeps the list flat.
#[cfg(test)]
mod tests {
    use alfonso_core::model::{Agent, Model, Place, Workspace};
    use alfonso_core::panes::rail::{Choice, Heading, Nest, RailList, Row, Sort, lay_out};
    use alfonso_core::wire::reporting::ReportLink;

    /// Every workspace, ordered by project.
    fn by_project() -> RailList {
        RailList {
            sort: Sort::Project,
            choices: Vec::new(),
        }
    }

    /// Only workspace `id`, ordered by project.
    fn only(id: &str) -> RailList {
        RailList {
            sort: Sort::Project,
            choices: vec![Choice::Workspace(id.into())],
        }
    }

    /// The sample fleet split over two workspaces: the first three Alfonsos
    /// in `ours`, in one project called `project`, the rest in another
    /// workspace with no project.
    fn fleet(ours: &str, project: &str) -> Model {
        let mut model = Model::sample(0);
        for (i, agent) in model.agents.iter_mut().enumerate() {
            let (id, name) = if i < 3 {
                ("w1", ours)
            } else {
                ("w2", "Elsewhere")
            };
            agent.workspace = Some(Workspace {
                id: id.into(),
                name: name.into(),
            });
            agent.project_id = (i < 3).then(|| "p1".to_owned());
            agent.project = if i < 3 { project.into() } else { String::new() };
        }
        model
    }

    fn project_headings(model: &Model) -> Vec<String> {
        lay_out(model, &by_project(), &[])
            .rows
            .into_iter()
            .filter_map(|row| match row {
                Row::Heading(Heading::Project(name)) => Some(name),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_project_named_like_its_workspace_takes_no_second_heading() {
        assert!(project_headings(&fleet("Moving-House", "moving-house")).is_empty());
        assert_eq!(
            project_headings(&fleet("Bakehouse", "billing-api")),
            ["billing-api"]
        );
    }

    /// The sample fleet and its Alfonsos' ids in name order, which, with no
    /// workspace, project or supervisor named, is also the rail's order by
    /// project. The sample names each Alfonso by its id.
    fn named() -> (Model, Vec<String>) {
        let model = Model::sample(0);
        let ids: Vec<String> = super::order(&model, Some(&by_project()))
            .iter()
            .map(|a| a.id.clone())
            .collect();
        let mut by_name = ids.clone();
        by_name.sort_by_key(|id| (id.to_lowercase(), id.clone()));
        assert_eq!(ids, by_name, "with nothing placed, Project lists by name");
        (model, ids)
    }

    fn agent<'a>(model: &'a mut Model, id: &str) -> &'a mut Agent {
        model.agents.iter_mut().find(|a| a.id == id).unwrap()
    }

    /// Puts the Alfonsos at `places` of the name order into one project.
    fn project(model: &mut Model, ids: &[String], places: &[usize], name: &str) {
        for at in places {
            let member = agent(model, &ids[*at]);
            member.project_id = Some(name.into());
            member.project = name.into();
        }
    }

    /// Makes the Alfonso at place `report` of the name order a hire under
    /// the one at place `head`.
    fn hire(model: &mut Model, ids: &[String], report: usize, head: usize) {
        agent(model, &ids[report]).project_supervisor = Some(ids[head].clone());
    }

    /// The rail's order for `list`, by place in the name order.
    fn places(model: &Model, ids: &[String], list: &RailList) -> Vec<usize> {
        super::order(model, Some(list))
            .iter()
            .map(|a| ids.iter().position(|id| *id == a.id).unwrap())
            .collect()
    }

    fn nest<'a>(model: &'a Model, ids: &[String], at: usize) -> Nest<'a> {
        lay_out(model, &by_project(), &[])
            .stops
            .into_iter()
            .find(|(agent, _)| agent.id == ids[at])
            .unwrap()
            .1
    }

    /// Everything after the first `from` places of the name order, as it
    /// stands.
    fn rest(ids: &[String], from: usize) -> std::ops::Range<usize> {
        from..ids.len()
    }

    #[test]
    fn a_report_follows_its_supervisor_in_its_project() {
        let (mut model, ids) = named();
        project(&mut model, &ids, &[1, 2, 3, 4], "bakery-kitchen");
        hire(&mut model, &ids, 1, 4);
        hire(&mut model, &ids, 3, 4);
        // The project first, then the Alfonsos with none.
        let mut expected = vec![2, 4, 1, 3, 0];
        expected.extend(rest(&ids, 5));
        assert_eq!(
            places(&model, &ids, &by_project()),
            expected,
            "each report after its supervisor, in name order"
        );
        assert_eq!(
            nest(&model, &ids, 1),
            Nest {
                lines: vec![true],
                reports_to: Some(ids[4].as_str())
            },
            "the line runs on to the next report"
        );
        assert_eq!(nest(&model, &ids, 3).lines, [false]);
        assert_eq!(nest(&model, &ids, 4), Nest::default());
        let drawn: Vec<usize> = lay_out(&model, &by_project(), &[])
            .rows
            .into_iter()
            .filter_map(|row| match row {
                Row::Alfonso(agent, _) => ids.iter().position(|id| *id == agent.id),
                _ => None,
            })
            .collect();
        assert_eq!(drawn, expected, "the rows are drawn in the same order");
    }

    #[test]
    fn a_report_whose_supervisor_is_elsewhere_keeps_its_place_and_names_it() {
        let (mut model, ids) = named();
        project(&mut model, &ids, &[1, 2], "one");
        project(&mut model, &ids, &[3, 4], "two");
        // In another project.
        hire(&mut model, &ids, 1, 4);
        // Archived, so not listed.
        hire(&mut model, &ids, 5, 6);
        agent(&mut model, &ids[6]).place = Some(Place {
            agent_id: ids[6].clone(),
            status: "archived".into(),
            holder_name: None,
            holder_box: None,
            archive_id: Some("archive".into()),
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        });
        // Not in the fleet: a hire's head has no name to show, a
        // workspace head is named by its link.
        agent(&mut model, &ids[7]).project_supervisor = Some("gone".into());
        agent(&mut model, &ids[8]).reporting.reports_to = Some(ReportLink {
            agent_id: "elsewhere".into(),
            name: "Ocean head".into(),
        });
        // Each alone in a project of its own.
        project(&mut model, &ids, &[0], "zero");
        project(&mut model, &ids, &[9], "nine");
        hire(&mut model, &ids, 9, 0);
        // The projects by name, then the Alfonsos with none.
        let mut expected = vec![9, 1, 2, 3, 4, 0, 5, 7, 8];
        expected.extend(rest(&ids, 10));
        assert_eq!(places(&model, &ids, &by_project()), expected);
        let named = |at: usize| nest(&model, &ids, at).elsewhere();
        assert_eq!(named(1), Some(ids[4].as_str()));
        assert_eq!(named(5), Some(ids[6].as_str()));
        assert_eq!(named(7), None);
        assert_eq!(named(8), Some("Ocean head"));
        assert_eq!(named(9), Some(ids[0].as_str()));
    }

    #[test]
    fn a_loop_of_reports_stays_at_the_top_level() {
        let (mut model, ids) = named();
        hire(&mut model, &ids, 1, 2);
        hire(&mut model, &ids, 2, 1);
        hire(&mut model, &ids, 3, 1);
        hire(&mut model, &ids, 4, 4);
        let mut expected = vec![0, 1, 3, 2];
        expected.extend(rest(&ids, 4));
        assert_eq!(
            places(&model, &ids, &by_project()),
            expected,
            "a report of one in the loop still follows it"
        );
        assert_eq!(nest(&model, &ids, 1).elsewhere(), Some(ids[2].as_str()));
        assert_eq!(nest(&model, &ids, 2).elsewhere(), Some(ids[1].as_str()));
        assert_eq!(nest(&model, &ids, 3).lines, [false]);
        assert_eq!(nest(&model, &ids, 4), Nest::default(), "itself is no one");
    }

    #[test]
    fn reports_nest_two_levels_and_a_third_starts_again_after_its_supervisor() {
        let (mut model, ids) = named();
        // 4 heads 3 and 6; 3 heads 2 and 5; 2 heads 1, one level too deep,
        // and 1 heads 0.
        for (report, head) in [(3, 4), (6, 4), (2, 3), (5, 3), (1, 2), (0, 1)] {
            hire(&mut model, &ids, report, head);
        }
        let mut expected = vec![4, 3, 2, 1, 0, 5, 6];
        expected.extend(rest(&ids, 7));
        assert_eq!(places(&model, &ids, &by_project()), expected);
        let lines = |at: usize| nest(&model, &ids, at).lines;
        assert_eq!(lines(3), [true]);
        assert_eq!(lines(2), [true, true], "both lines run on below");
        assert_eq!(lines(5), [true, false]);
        assert_eq!(lines(6), [false]);
        assert_eq!(
            lines(1),
            Vec::<bool>::new(),
            "too deep, it starts again at the left edge"
        );
        assert_eq!(nest(&model, &ids, 1).elsewhere(), Some(ids[2].as_str()));
        assert_eq!(lines(0), [false]);
    }

    #[test]
    fn only_a_supervisor_in_the_same_workspace_takes_its_reports() {
        let (mut model, ids) = named();
        for (at, id) in ids.iter().enumerate() {
            let name = if at < 3 { "w1" } else { "w2" };
            agent(&mut model, id).workspace = Some(Workspace {
                id: name.into(),
                name: name.into(),
            });
        }
        let head = |model: &mut Model, report: usize, head: usize| {
            agent(model, &ids[report]).reporting.reports_to = Some(ReportLink {
                agent_id: ids[head].clone(),
                name: format!("head {head}"),
            });
        };
        head(&mut model, 4, 1);
        head(&mut model, 5, 7);
        head(&mut model, 2, 0);
        let mut expected = vec![0, 2, 1, 3, 4, 6, 7, 5];
        expected.extend(rest(&ids, 8));
        assert_eq!(places(&model, &ids, &by_project()), expected);
        assert_eq!(
            places(&model, &ids, &only("w2")),
            expected[3..],
            "the same in the workspace picked"
        );
        assert_eq!(nest(&model, &ids, 4).elsewhere(), Some(ids[1].as_str()));
        assert_eq!(nest(&model, &ids, 5).lines, [false]);
        // Shown in the view but outside the workspace picked, a report names
        // its supervisor.
        let outside = lay_out(&model, &only("w2"), &[ids[2].as_str()]).rows.pop();
        assert!(matches!(
            outside,
            Some(Row::Alfonso(agent, Nest { lines, reports_to }))
                if agent.id == ids[2] && lines.is_empty() && reports_to == Some(ids[0].as_str())
        ));
    }
}
