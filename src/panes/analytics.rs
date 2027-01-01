//! Analytics draws the shared frame, drill trail and selected tab.

use std::path::{Path, PathBuf};

use alfonso_core::analytics::{self as rules, Analytics, Frame, Shortcut, Tab, Target, spend};
use alfonso_core::clock::Zone;
use chrono::{DateTime, Offset as _};
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, Tx, col, el, row};

use super::{
    Drawn, GUTTER,
    flows::{line, viewport},
    notice, room,
};
use crate::state::{InWindow, Which, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S2, S4, S6, S8, S10, S12};
use crate::ui::typed;
use crate::{
    palette::Palette,
    state::App,
    ui::{REGULAR, SEMIBOLD},
    views::Component,
};

pub(crate) mod budget_draw;
pub(crate) mod budget_edit;
pub(crate) mod budget_media;
pub(crate) mod budget_media_edit;
pub(crate) mod budget_media_scenes;
pub(crate) mod budget_named;
pub(crate) mod budget_named_scenes;
pub(crate) mod budget_shared;
pub(crate) mod budget_uncounted;
pub(crate) mod budget_uncounted_scenes;
pub(crate) mod budgets;
pub(crate) mod budgets_scenes;
#[cfg(test)]
tests_in! { analytics: pub(crate) mod commands_tests; }
mod computers;
#[cfg(test)]
tests_in! { analytics: mod content_stays_tests; }
pub(crate) mod explore;
mod overview;
mod plans;
pub(crate) mod range;
pub(crate) mod runs;
pub(crate) mod runs_cases;
#[cfg(test)]
tests_in! { analytics: mod runs_cases_tests; }
pub(crate) mod runs_entry;
pub(crate) mod runs_filters;
#[cfg(test)]
tests_in! { analytics: mod runs_picker_tests; }
pub(crate) mod runs_scenes;
mod scores;
pub(crate) mod scores_scenes;
#[cfg(test)]
tests_in! { analytics: mod tests; }
#[cfg(test)]
tests_in! { analytics: mod worker_folders_tests; }

pub(crate) fn scene_menu(s: &mut App, rows: bool) {
    if let Some((pane, _)) = s
        .view_of(s.windows.first_id())
        .root
        .panes()
        .into_iter()
        .find(|&(_, component)| component == Component::Analytics)
    {
        explore::scene_menu(s, pane, rows);
    }
}

/// An offline recording can pin the calendar at the time of its replies.
#[derive(Default)]
pub struct State {
    pub replay_at: Option<DateTime<Zone>>,
    hovered_bar: Option<(u64, usize)>,
    /// The plan row or dimension control whose help is open on pointer entry.
    hovered_help: Option<String>,
    pub(crate) choices_file: Option<PathBuf>,
    /// The choices as last written to `choices_file`, or as loaded from it.
    kept: std::cell::Cell<Option<rules::Choices>>,
    difficulty_preview: Option<scores::DifficultyPreview>,
    /// The Runs tab's figures popover, in the one window that has it open.
    runs_about: Option<runs::About>,
    /// How far each window's shared Analytics viewport was scrolled, by
    /// window and pane. Runs and Budgets draw their own viewport in its
    /// place, so the tab shown again after them starts where it was.
    scrolled: std::cell::RefCell<std::collections::HashMap<(WindowId, u64), rune::Live<f32>>>,
}

/// What Analytics keeps for one window: its open calendar. The span it picks
/// is every window's.
#[derive(Default)]
pub(crate) struct Views {
    range: Option<range::Opened>,
}

/// Sets `into` from the choices kept in `config`'s Analytics file, and
/// says where changed choices may be saved: there, unless there is no
/// folder or the file is there but can't be read. A file that can't be
/// read is left as it was found for this launch, and its choices start at
/// their defaults. A missing file is not one that can't be read: it is
/// written once a choice changes.
pub(crate) fn load(config: Option<&Path>, into: &mut Analytics) -> Option<PathBuf> {
    let file = config?.join(rules::CHOICES_FILE);
    let read = match std::fs::read(&file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| error.to_string()),
    };
    match read {
        Ok(choices) => {
            *into = Analytics::with(choices.unwrap_or_default());
            Some(file)
        }
        Err(why) => {
            alfonso_core::log_line!(
                "could not read {}: {why}; Analytics opens with its first choices and leaves \
                 the file as it is until the app starts again",
                file.display()
            );
            *into = Analytics::default();
            None
        }
    }
}

/// Whether a window this launch opens starts where an earlier build showed
/// its Runs place's list, a run's details or its transcript: on that place,
/// or on a page whose pane, or the tab the window chose for it, showed one
/// of them and shows Analytics now.
pub(crate) fn opens_on_runs(s: &App) -> bool {
    s.window_place.opens_runs_place()
        || s.windows.ids().into_iter().any(|window| {
            let pages = &s.windows.get(window).pages;
            s.pages
                .starts_on_retired_runs(&pages.shown, pages.choices.get(&pages.shown))
        })
}

/// Opens the Runs tab if a window last showed the old Runs place or one of
/// its panes ([`opens_on_runs`]). All windows share the selected tab. Keep
/// the old choice for the first poll to compare against in [`keep_changed`],
/// so it saves the new tab before the next launch needs it.
pub(crate) fn open_on_runs(s: &mut App) {
    s.panes.analytics.kept.set(Some(s.data.analytics.choices()));
    s.data.analytics.tab = Tab::Runs;
}

/// Saves the place's choices once any of them differs from what the file
/// holds. The window's poll calls this, which runs after every key and
/// press, so each way of changing a choice (a key, a press, the calendar)
/// is covered without having to name the file itself.
pub(crate) fn keep_changed(s: &App, which: impl Which) {
    let now = s.data.analytics.choices();
    let kept = &s.panes.analytics.kept;
    if kept.get() == Some(now) {
        return;
    }
    // The first look only records what the launch loaded.
    if kept.replace(Some(now)).is_some() {
        keep_choices(s, which);
    }
}

pub(crate) fn keep_choices(s: &App, which: impl Which) {
    if s.windows.get(which).gate.looks_only() {
        return;
    }
    let Some(file) = s.panes.analytics.choices_file.as_ref() else {
        return;
    };
    let text = serde_json::to_vec_pretty(&s.data.analytics.choices())
        .expect("Analytics choices serialize");
    s.saves.save(file, text);
}

/// The calendar the pane counts its days from: the fleet model's clock,
/// which every pane ages by, or the time of the recorded replies in a scene.
/// The model's clock counts milliseconds.
pub(crate) fn at(s: &App) -> DateTime<Zone> {
    s.panes.analytics.replay_at.unwrap_or_else(|| {
        s.zone()
            .at(s.fleet_model().now)
            .unwrap_or_else(|| s.zone().at(0).unwrap())
    })
}

/// Whether a window shows a tab that groups work by project. A finished
/// project has work in it and no Fonso, so only the list of projects names it.
pub(crate) fn wants_registry(s: &App) -> bool {
    matches!(s.data.analytics.tab, Tab::Overview | Tab::Explore)
        && s.windows.ids().into_iter().any(|window| {
            s.panes_in_sight(window)
                .iter()
                .any(|(_, component)| *component == Component::Analytics)
        })
}

fn scroll_key(pane: u64) -> String {
    format!("analytics-scroll-{pane}")
}

/// Scrolls window `window`'s shared Analytics viewport in `pane` back to
/// where it was, when `tab` is drawn in it again after `from`, a tab that
/// draws its own.
fn scroll_back(s: &App, window: WindowId, pane: u64, from: Tab, tab: Tab, tx: &mut Tx) {
    let own = |tab| matches!(tab, Tab::Runs | Tab::Budgets);
    if !own(from) || own(tab) {
        return;
    }
    if let Some(at) = s.panes.analytics.scrolled.borrow().get(&(window, pane)) {
        tx.scroll_to_y(scroll_key(pane), at.get());
    }
}

pub(crate) fn tab_key(s: &App, pane: u64, reverse: bool, tx: &mut Tx) -> bool {
    match s.data.analytics.tab {
        Tab::Scores => scores::focus_next(pane, reverse, tx),
        // Runs and Budgets already give Tab to Rune's normal traversal.
        Tab::Runs | Tab::Budgets => false,
        Tab::Overview | Tab::Explore | Tab::Plans => computers::tab(s, pane, reverse, tx),
    }
}

fn target_key(pane: u64, target: &Target) -> String {
    format!("analytics-pick-{pane}-{target:?}")
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let p = &s.palette;
    let held = &s.data.analytics;
    let now = at(s);
    let frame = rules::frame(held, now.offset().fix().local_minus_utc());
    let names = spend::Names::of(&s.data.fleet).with_listed(s.data.projects.registry.as_ref());
    if held.tab == Tab::Runs {
        return Some(runs::pane(s, pane, frame));
    }
    if held.tab == Tab::Budgets {
        return Some(budgets::pane(s, pane, frame));
    }
    let waiting = held.waiting();
    let opening = (!waiting.pending())
        .then(|| super::first_picture::analytics_body(s, pane))
        .flatten();
    let show_controls = opening.is_none();
    let damage = page_damage(s);
    let trail = (frame.show_trail && damage.is_none_or(|(_, has_values)| has_values))
        .then(|| trail(pane, held, &names, p))
        .flatten();
    // Explore's summary and table use the same report. A change to the date or
    // controls need not rebuild the table while its replacement is still reading.
    let explore = std::cell::OnceCell::new();
    let draw_explore = || {
        spend::explore(
            crate::shown::Shown::peek(&s.data.analytics),
            &names,
            &s.data.machines(),
            s.sample(),
        )
    };
    let explore_controls = (show_controls && held.tab == Tab::Explore).then(|| {
        let draw = || {
            explore::summary(s, pane, explore.get_or_init(draw_explore)).opacity(waiting.opacity())
        };
        let summary = if held.display_version() == 0 {
            draw()
        } else {
            rune::memo(
                format!("analytics-explore-summary-{pane}"),
                (
                    held.display_version(),
                    waiting.opacity().to_bits(),
                    s.panes.analytics.hovered_help.clone(),
                ),
                draw,
            )
        };
        explore::controls(s, pane, spend::explore_controls(held), summary)
    });
    let body = opening.unwrap_or_else(|| {
        if let Some((damage, false)) = damage {
            return super::damaged_notice(s, pane, "Analytics", damage, false);
        }
        let values = match held.tab {
            Tab::Overview => {
                let hovered = s
                    .panes
                    .analytics
                    .hovered_bar
                    .filter(|(id, _)| *id == pane)
                    .map(|(_, index)| index);
                let draw = || {
                    let analytics = crate::shown::Shown::peek(&s.data.analytics);
                    col()
                        .w_full()
                        .min_w(0.)
                        .gap(S12)
                        .children(
                            spend::page_heading(analytics, &names)
                                .map(|heading| page_heading(pane, heading, p)),
                        )
                        .child(
                            match spend::overview(
                                analytics,
                                &names,
                                &s.data.machines(),
                                s.sample(),
                                now,
                            ) {
                                Ok(model) => {
                                    overview::body(s, pane, model, hovered, ring(s, pane), p)
                                }
                                Err(reason) => read_notice(s, pane, &reason),
                            },
                        )
                };
                if held.display_version() == 0 {
                    draw()
                } else {
                    rune::memo(
                        format!("analytics-overview-{pane}"),
                        (
                            held.display_version(),
                            hovered,
                            ring(s, pane),
                            held.metric.label(),
                            held.compare,
                            held.split(),
                        ),
                        draw,
                    )
                }
            }
            Tab::Explore => {
                let wide_folders = explore::wide_folder_column(pane);
                let draw = || {
                    explore::body(
                        s,
                        pane,
                        explore.into_inner().unwrap_or_else(draw_explore),
                        wide_folders,
                    )
                };
                if held.display_version() == 0 {
                    draw()
                } else {
                    // The date and loading label change independently of the table.
                    rune::memo(
                        format!("analytics-explore-table-{pane}"),
                        (
                            held.display_version(),
                            ring(s, pane),
                            s.panes.analytics.hovered_help.clone(),
                            wide_folders,
                        ),
                        draw,
                    )
                }
            }
            Tab::Plans => plans::body(s, pane),
            Tab::Scores => {
                let draw = || scores::body(s, pane, now);
                if held.display_version() == 0 {
                    draw()
                } else {
                    rune::memo(
                        format!("analytics-scores-{pane}"),
                        held.display_version(),
                        draw,
                    )
                }
            }
            Tab::Runs | Tab::Budgets => unreachable!("drawn above"),
        };
        match damage {
            Some((damage, _)) => col()
                .w_full()
                .min_w(0.)
                .child(super::damaged_notice(s, pane, "Analytics", damage, true))
                .child(values),
            None => values,
        }
    });
    let content = col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(GUTTER)
        .child(
            col()
                .key("analytics-heading")
                .w_full()
                .child(header(s, pane, &frame))
                .child(tabs(s, pane, frame, None))
                .children(trail),
        )
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(match held.tab {
                    Tab::Explore => S12,
                    Tab::Scores => scores::RESULTS_GAP,
                    _ => 0.,
                })
                .children(explore_controls)
                .children(
                    (show_controls && held.tab == Tab::Scores).then(|| scores::controls(s, pane)),
                )
                .child(waiting_body(pane, waiting, body)),
        );
    let at = s
        .panes
        .analytics
        .scrolled
        .borrow_mut()
        .entry((s.id(), pane))
        .or_insert_with(|| rune::Live::new(0.))
        .clone();
    Some(Drawn {
        body: viewport(pane, scroll_key(pane))
            .on_scroll_offset(move |position| {
                at.set(position.offset[1]);
            })
            .child(content),
        count: None,
        // Analytics is its own header on the recessed sheet even while reading.
        bare: true,
        trailing: None,
        recessed: true,
        column: None,
    })
}

fn waiting_body(pane: u64, waiting: rules::Waiting, body: El) -> El {
    let region = col()
        .key(format!("analytics-{pane}-results"))
        .w_full()
        .min_w(0.)
        .opacity(waiting.opacity());
    let region = if waiting.pending() {
        region.role("group").label("Analytics results, busy")
    } else {
        region
    };
    region.child(body)
}

pub(super) fn page_damage(s: &App) -> Option<(&alfonso_core::wire::DamagedRead, bool)> {
    let held = &s.data.analytics;
    if held.tab == Tab::Plans {
        held.plans_damage()
    } else {
        spend::damaged(held)
    }
}

pub(super) fn opening_ready(s: &App, window: WindowId, tab: Tab) -> bool {
    let held = &s.data.analytics;
    match tab {
        Tab::Overview | Tab::Explore => held.opening_reports_answered(),
        Tab::Plans => {
            (held.plans.result.is_some() || held.plans.failed.is_some())
                && (held.quota.result.is_some() || held.quota_latest_error().is_some())
        }
        Tab::Scores => !matches!(held.score_view(at(s)).table, Err(rules::Notice::Unread(_))),
        Tab::Runs => runs::opening_ready(s, window),
        Tab::Budgets => budgets::opening_ready(s),
    }
}

/// Keeps the shared notice layout without losing the Analytics header and controls.
fn read_notice(s: &App, pane: u64, reason: &rules::Notice<'_>) -> El {
    notice_words(s, pane, reason.words())
}

/// The shared notice layout, saying `words`.
fn notice_words(s: &App, pane: u64, words: &str) -> El {
    let body = notice(s, pane, Component::Analytics, words).body;
    // The Analytics frame already supplies a title and a gutter.
    el().mt(14.).mx(-GUTTER).child(body)
}

fn figure_note(words: impl Into<String>, ink: Color) -> El {
    let words = words.into();
    line(&words, 11.5, REGULAR, ink)
        .min_w(0.)
        .wrap()
        .role("label")
        .label(words)
}

fn computer_note(note: rules::coverage::Line, p: &Palette) -> El {
    figure_note(
        note.words,
        if note.warning {
            p.page_warning
        } else {
            p.ink_3
        },
    )
}

/// Adds no space when there is nothing to explain. Each note has its own row
/// so another can arrive without shifting the figures above it.
fn figure_notes(notes: impl IntoIterator<Item = El>) -> Option<El> {
    let mut notes = notes.into_iter();
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(notes.next()?)
            .children(notes),
    )
}

/// Draws the title and explanation of the work held to one Alfonso or model.
fn page_heading(pane: u64, heading: spend::PageHeading, p: &Palette) -> El {
    col()
        .key(format!("analytics-{pane}-page-title"))
        .role("label")
        .label(heading.label)
        .min_w(0.)
        .gap(S2)
        .child(line(heading.name, 20., SEMIBOLD, p.ink).wrap())
        .child(line(heading.detail, 12., REGULAR, p.ink_3).wrap())
}

/// Draws the fleet button, individual step removals and the Backspace prompt.
fn trail(pane: u64, held: &Analytics, names: &spend::Names, p: &Palette) -> Option<El> {
    let steps = spend::trail(held, names);
    if steps.is_empty() {
        return None;
    }
    Some(
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .flex_wrap()
            .gap(S6)
            .pb(S12)
            .child(
                trail_button(pane, "all", spend::ALL_WORK_LABEL, p)
                    .px(S6)
                    .py(S2)
                    .child(line(spend::ALL_WORK, 12., REGULAR, p.ink_2))
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.data.analytics.clear();
                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                    }),
            )
            .children(steps.into_iter().enumerate().map(|(i, step)| {
                row()
                    .center_y()
                    .gap(S6)
                    .child(line(spend::TRAIL_SEPARATOR, 12., REGULAR, p.faint_words()))
                    .child(
                        row()
                            .center_y()
                            .gap(S4)
                            .pl(S8)
                            .pr(S2)
                            .py(S2)
                            .radius(6.)
                            .border(1., p.rule_2)
                            .border_layout()
                            .fill(p.sheet)
                            .child(line(step.name, 12., SEMIBOLD, p.ink))
                            .child(
                                trail_button(pane, &format!("drop-{i}"), &step.drop_label, p)
                                    .px(S4)
                                    .radius(4.)
                                    .child(line(spend::TRAIL_DROP, 12., REGULAR, p.ink_3))
                                    .on_press(move |s: &mut App, tx: &mut Tx| {
                                        s.data.analytics.remove(i);
                                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                                    }),
                            ),
                    )
            }))
            .child(el().grow(1.).min_w(0.))
            .child(
                row()
                    .center_y()
                    .gap(5.)
                    .child(overview::small_mark(spend::BACK_HINT, 4., 3., p))
                    .child(line(spend::BACK, 11., REGULAR, p.ink_3)),
            ),
    )
}

/// Gives a trail action the same hover and spoken role at either end of a chip.
fn trail_button(pane: u64, id: &str, label: &str, p: &Palette) -> El {
    row()
        .key(format!("analytics-{pane}-trail-{id}"))
        .role("button")
        .label(label)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_3)
}

/// Opens help on pointer entry rather than scheduling a delayed frame.
fn immediate_help(item: El, s: &App, key: String, words: String) -> El {
    let item = if s.panes.analytics.hovered_help.as_deref() == Some(&key) {
        item.help(words).help_open(true)
    } else {
        item
    };
    item.key(key.clone())
        .on_hover_change(move |s: &mut App, over, _| {
            let shown = &mut s.panes.analytics.hovered_help;
            if over {
                *shown = Some(key.clone());
            } else if shown.as_ref() == Some(&key) {
                *shown = None;
            }
        })
}

/// The room over the page's title.
const HEADER_TOP: f32 = 14.;

/// The page's title, the same on every tab, so that changing tabs moves
/// neither it nor the tabs.
fn title(p: &Palette) -> El {
    line(rules::TITLE, 18., SEMIBOLD, p.ink)
}

/// The page's title, with the note on which time zone its days are in when
/// the pane is wide enough for both. When it isn't, the note is said by the
/// date button instead and written inside the calendar it opens.
fn header(s: &InWindow, pane: u64, model: &Frame) -> El {
    let p = &s.palette;
    let key = header_key(pane);
    let ideal = header_ideal_key(pane);
    let show_zone = zone_fits(
        rune::memo::layout_size(&key),
        rune::memo::layout_size(&ideal),
    );
    let title = || title(p);
    let zone = || line(&model.time_note, 11.5, REGULAR, p.ink_3);
    let chooser = !matches!(s.data.analytics.tab, Tab::Budgets | Tab::Scores);
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .center_y()
        .flex_wrap()
        .gaps(S8, S12)
        .pt(HEADER_TOP)
        .pb(S10)
        .child(title())
        .children(chooser.then(|| computers::switch(s, Some(pane)).key("computer-choice")))
        .children(show_zone.then(|| {
            row()
                .key("time-zone-note")
                .grow(1.)
                .justify_end()
                .child(zone().key(format!("analytics-{pane}-time-zone")))
        }))
        // Measure with the same fonts, but without the pane's width
        // constraint; otherwise hiding the note would erase its measured width.
        .child(
            row()
                .absolute(0., 0.)
                .w(1200.)
                .opacity(0.)
                .a11y_hidden()
                .child(
                    row()
                        .key(ideal)
                        .gap(S12)
                        .child(title())
                        .children(
                            chooser
                                .then(|| computers::switch(s, None).key("measure-computer-choice")),
                        )
                        .child(zone()),
                ),
        )
}

fn header_key(pane: u64) -> String {
    format!("analytics-{pane}-header")
}

fn header_ideal_key(pane: u64) -> String {
    format!("analytics-{pane}-header-ideal")
}

fn zone_fits(room: Option<[f32; 2]>, required: Option<[f32; 2]>) -> bool {
    room.zip(required)
        .is_none_or(|([room, _], [required, _])| room >= required.ceil())
}

/// The tabs, and at the end of their line the date button between its
/// arrows, which set the span every tab reads. When the pane is too narrow
/// for both, the button and its arrows move to a line of their own under the
/// tabs, so the button is never squeezed.
/// The tabs, and at the line's end the span controls, or a tab's own
/// `trailing` control such as Budgets' Budget rules….
fn tabs(s: &InWindow, pane: u64, model: Frame, trailing: Option<El>) -> El {
    let p = &s.palette;
    let note = (!zone_fits(
        rune::memo::layout_size(&header_key(pane)),
        rune::memo::layout_size(&header_ideal_key(pane)),
    ))
    .then_some(model.time_note.clone());
    col()
        .w_full()
        .min_w(0.)
        .mb(14.)
        .child(
            row()
                .key(tab_row_key(pane))
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gaps(8., 12.)
                .pb(S12)
                // The tabs stay together on the first line; only the button
                // wraps. A pane too narrow for every tab wraps the tabs too,
                // rather than push the last ones out of sight.
                .child(
                    row()
                        .key(tab_list_key(pane))
                        .min_w(0.)
                        .shrink()
                        .flex_wrap()
                        .center_y()
                        .gap(S4)
                        .children(model.tabs.into_iter().enumerate().map(
                            |(i, (tab, key, selected))| {
                                let label = tab.label();
                                button(pane, format!("tab-{i}"), "tab", label, selected, p)
                                    .gap(S6)
                                    .px(S10)
                                    .py(5.)
                                    .child(line(
                                        label,
                                        12.5,
                                        SEMIBOLD,
                                        if selected { p.ink } else { p.page_note },
                                    ))
                                    .child(line(key, 10.5, REGULAR, p.page_note))
                                    .on_press(move |s: &mut App, tx: &mut Tx| {
                                        change(s, pane, tx, Shortcut::Tab(tab))
                                    })
                            },
                        )),
                )
                .child(el().grow(1.).min_w(0.))
                .children(
                    model
                        .show_span
                        .then(|| range::controls(s, pane, note.as_deref())),
                )
                .children(trailing),
        )
        .child(el().w_full().h(1.).fill(p.rule))
}

fn tab_row_key(pane: u64) -> String {
    format!("analytics-{pane}-tab-row")
}

fn tab_list_key(pane: u64) -> String {
    format!("analytics-{pane}-tab-list")
}

fn button(
    pane: u64,
    id: String,
    role: &'static str,
    words: &str,
    selected: bool,
    p: &Palette,
) -> El {
    row()
        .key(format!("analytics-{pane}-{id}"))
        .role(role)
        .label(words)
        .focusable(false)
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .center_y()
        .radius(7.)
        .border(
            1.,
            if selected {
                p.rule_2
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .fill(if selected {
            p.sheet
        } else {
            Color::TRANSPARENT
        })
}

fn change(s: &mut App, pane: u64, tx: &mut Tx, choice: Shortcut) {
    shortcut(s, pane, tx, choice);
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Applies one of the pane's letter or digit shortcuts in the window whose
/// press or key it is. A tab's goes through the window's own switch, which
/// enters Runs from Explore with Explore's steps down.
fn shortcut(s: &mut App, pane: u64, tx: &mut Tx, choice: Shortcut) {
    match choice {
        Shortcut::Tab(tab) => {
            let window = s.windows.id_of(tx.window_key());
            runs_entry::show_tab(s, window, pane, tab, tx);
        }
        other => s.data.analytics.apply_shortcut(other),
    }
}

/// Whether the row the arrow keys picked shows its ring: only while the pane
/// holds the keyboard. The pick itself is kept either way.
pub(super) fn ring(s: &InWindow, pane: u64) -> bool {
    s.data.analytics.picked.is_some() && super::shows_ring(s, pane)
}

/// The date keys, alike on every tab with dates: `t` opens the calendar,
/// and `,` and `.` move the span as the arrows beside the date button do,
/// the left one moving it the way the left arrow does. Whether `typed` was
/// one of them.
fn date_key(s: &mut App, pane: u64, typed: &str, tx: &mut Tx) -> bool {
    match typed {
        "t" => {
            if !tx.key_repeat() {
                range::open(s, pane, tx);
            }
        }
        "," | "." => {
            if !tx.key_repeat() {
                let left = rules::range::Step::LEFT;
                let step = if typed == "," { left } else { left.other() };
                range::step_span(s, step, tx);
            }
        }
        _ => return false,
    }
    true
}

/// Handles keys while this pane has focus, using the same picks and trail as presses.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if computers::key(s, pane, ev, tx) {
        return true;
    }
    // The tabs' numbers and the date's signs are the same on every tab that has
    // them, and some keyboards type them with Shift.
    if let Some(choice @ Shortcut::Tab(_)) = typed::digit(ev, tx).and_then(rules::shortcut) {
        shortcut(s, pane, tx, choice);
        return true;
    }
    if !matches!(s.data.analytics.tab, Tab::Budgets)
        && let Some(sign @ ("," | ".")) = typed::sign(ev)
    {
        return date_key(s, pane, sign, tx);
    }
    // Runs has its own rows and keys; the steps down, picks and shortcuts
    // below belong to the other tabs.
    if s.data.analytics.tab == Tab::Runs {
        return runs::key(s, pane, ev, tx);
    }
    if s.data.analytics.tab == Tab::Budgets && budget_edit::shortcut(s, pane, ev, tx) {
        return true;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    if s.data.analytics.tab == Tab::Budgets {
        // Budgets has no date, pick or step down: only the tabs' numbers
        // act there, so no key changes what another tab shows while it is
        // out of sight.
        let Key::Text(text) = &ev.key else {
            return false;
        };
        let Some(choice @ Shortcut::Tab(_)) = rules::shortcut(text) else {
            return false;
        };
        shortcut(s, pane, tx, choice);
        return true;
    }
    let scores = s.data.analytics.tab == Tab::Scores;
    if scores
        && matches!(
            ev.key,
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
        )
        && scores::difficulty_has_focus(pane, tx)
    {
        // The pane's row navigation runs before Rune's slider steps.
        return false;
    }
    let (by, vertical) = match &ev.key {
        Key::Up => (-1, true),
        Key::Down => (1, true),
        Key::Left => (-1, false),
        Key::Right => (1, false),
        Key::Home => (isize::MIN, false),
        Key::End => (isize::MAX, false),
        Key::Escape
            if s.data.analytics.tab == Tab::Explore && s.data.analytics.picked.is_some() =>
        {
            s.data.analytics.picked = None;
            return true;
        }
        // Return on the swap control belongs to the button, not the cell
        // that is still selected for Show runs.
        Key::Enter
            if s.data.analytics.tab == Tab::Explore
                && tx.focused() == Some(explore::swap_key(pane).as_str()) =>
        {
            return false;
        }
        Key::Enter if !scores => {
            let today = at(s).date_naive();
            if s.data.analytics.tab == Tab::Plans {
                let newest = s.data.analytics.can_show_newest(today);
                if newest || s.data.analytics.plan_range_note(today).is_some() {
                    if !tx.key_repeat() {
                        plans::change_span(s, pane, newest, tx);
                    }
                    return true;
                }
            }
            let held = &mut s.data.analytics;
            if held.picked.is_none() || !held.can_act_on_content() {
                return false;
            }
            held.open_picked();
            return true;
        }
        Key::Backspace if !scores => return s.data.analytics.back(),
        Key::Text(text) if date_key(s, pane, text, tx) => return true,
        Key::Text(text) => match text.as_str() {
            "h" => (-1, false),
            "j" => (1, true),
            "k" => (-1, true),
            "l" => (1, false),
            name => {
                let Some(choice) = rules::shortcut(name) else {
                    return false;
                };
                if matches!(choice, Shortcut::Origin)
                    && (!s.data.analytics.can_switch_usage() || tx.key_repeat())
                {
                    return s.data.analytics.can_switch_usage();
                }
                if matches!(choice, Shortcut::Effort) {
                    if scores && !tx.key_repeat() {
                        s.data.analytics.apply_shortcut(choice);
                    }
                    return scores;
                }
                if scores && !matches!(choice, Shortcut::Tab(_)) {
                    return false;
                }
                shortcut(s, pane, tx, choice);
                return true;
            }
        },
        _ => return false,
    };
    let now = at(s);
    let analytics = &mut s.data.analytics;
    if !analytics.can_act_on_content() {
        return false;
    }
    analytics.step(now, by, vertical);
    if let Some(target) = analytics.picked.as_ref().filter(|_| analytics.reveal) {
        tx.instant();
        tx.scroll_into_view_in(scroll_key(pane), target_key(pane, target));
        analytics.reveal = false;
    }
    true
}
