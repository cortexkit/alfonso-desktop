//! Draws the Backup & Restore place: the head, engram's notice, the job line,
//! the restore points or the one opened on the left, and Storage, Recovery,
//! Computers and Recent backups on the
//! right, or under the restore points where the page is narrow. Elements of the page carry their name as a test id ("head", "points",
//! "storage"…), so a check can find each one.

use std::rc::Rc;

use alfonso_core::panes::backup::delete as deleting;
use alfonso_core::panes::backup::jobs::{self, Button as JobButton, DamagedFile, Look};
use alfonso_core::panes::backup::{self as rules, Part, Tone};
use alfonso_core::wire::backup::{ChildKind, Place, State as BackupState};
use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, TextStyle, col, el, row, text};

use super::{Rows, State, boxes, cannot_ask, dialog, own, own_mut, point_of, removal, rows, setup};
use alfonso_desktop::icons;
use alfonso_desktop::palette::Palette;
use alfonso_desktop::shown::Shown;
use alfonso_desktop::source::backup as source;
use alfonso_desktop::state::{App, InWindow, WindowId};
use alfonso_desktop::ui::action::{self, Size, Weight};
use alfonso_desktop::ui::scale::{
    BODY, CODE, GROUP_ABOVE, GROUP_BELOW, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12,
    S16, S24, TEXT,
};
use alfonso_desktop::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable};

/// The space on the page's left and right.
const PAGE_X: f32 = 28.;
/// The right column's width.
const SIDE: f32 = 340.;
/// The least the restore points keep beside the right column. In less, a
/// heading's words, a folder's name and a box's question have no room next
/// to their buttons.
const LIST_LEAST: f32 = 460.;
/// A restore point's row, and a group's heading, in the list.
const POINT_ROW: f32 = 36.;
/// A part's or a file's row inside a restore point, which holds a button.
const ENTRY_ROW: f32 = 44.;
/// The arrow that goes back from an opened restore point.
const BACK: f32 = 28.;
/// The words of a row's restore button.
const RESTORE: &str = "Restore\u{2026}";
/// The width every row keeps for its restore button, whether it has one or
/// not, wide enough for the button's whole words.
pub(super) const RESTORE_COLUMN: f32 = 86.;

/// Text at one of the page's type sizes: `size` on a `line`-high line.
pub(super) fn words(value: impl Into<String>, size: f32, line: f32, weight: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(line))
        .color(ink)
}

fn tone_ink(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Ok => p.ok,
        Tone::Warn => p.warn,
        Tone::Danger => p.danger,
        Tone::Quiet => p.ink_4,
    }
}

/// A labelled command in the app's shared flat face. Return presses it as
/// Space does, and a click focuses it like the page's other controls; while
/// it is disabled it has no press at all.
pub(super) fn command(
    s: &App,
    label: &str,
    weight: Weight,
    size: Size,
    enabled: bool,
    press: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> El {
    let button = action::button(&s.palette, label, weight, size, enabled)
        .focus_on_press()
        .press_on_return();
    if enabled {
        button.on_press(press)
    } else {
        button
    }
}

/// A card on the page's ground.
pub(super) fn card(id: &str) -> El {
    col()
        .test_id(id)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(14.)
        .radius(12.)
}

/// The card of the restore points or of the one opened. Beside the right
/// column it gives way to the page's height and its list scrolls.
fn list_card(id: &str, narrow: bool) -> El {
    let card = card(id);
    if narrow { card } else { card.min_h(0.) }
}

fn on_sheet(card: El, p: &Palette) -> El {
    card.fill(p.sheet).border(1., p.rule).border_layout()
}

/// A card's title, with what follows it on the same line.
pub(super) fn title(value: &str, p: &Palette) -> El {
    words(value, 15., 20., SEMIBOLD, p.ink)
        .role("heading")
        .nowrap()
}

/// Whether a page `width` wide stands in one column, the restore points
/// first and the right column's cards under them.
fn one_column(width: f32) -> bool {
    width - 2. * PAGE_X - S16 - SIDE < LIST_LEAST
}

pub(super) fn page(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    if let Some(page) = &own(s, s.id()).replacement {
        return page.draw(s, pane);
    }
    let opening =
        alfonso_desktop::area::opening_body(s, pane, alfonso_desktop::views::Component::Backup);
    let setup_reading = s.data.backup.setup_reading();
    let page = col()
        .key(format!("backup-{pane}"))
        .w_full()
        .h_full()
        .min_h(0.)
        .min_w(0.)
        .px(PAGE_X)
        .pt(S24)
        .pb(20.)
        .gap(S16)
        .child(head(s, pane, opening.is_none() && !setup_reading));
    if let Some(body) = opening {
        return page.child(body);
    }
    if setup_reading {
        return page.child(quiet("Reading…".into(), p).role("status"));
    }
    let page = if let Some(damage) = s.data.backup.overview_damage.as_ref() {
        let has_values = s.data.backup.overview.is_some();
        let notice =
            alfonso_desktop::panes::damaged_notice(s, pane, "Backup & Restore", damage, has_values);
        if !has_values {
            return page.child(
                col()
                    .grow(1.)
                    .min_h(0.)
                    .scroll(ScrollSpec::default())
                    .child(notice)
                    .child(super::recovery::card(s, pane)),
            );
        }
        page.child(notice)
    } else {
        page
    };
    if let Some(card) = setup::local_card(s, pane) {
        let left = s
            .data
            .backup
            .overview
            .as_ref()
            .is_some_and(rules::account_left);
        let why = left.then(|| notice(s)).flatten();
        return page.children(why).child(
            col()
                .test_id("setup-scroll")
                .grow(1.)
                .min_h(0.)
                .min_w(0.)
                .w_full()
                .scroll(ScrollSpec::default())
                .child(on_sheet(card, p)),
        );
    }
    if !super::page_ready(s) {
        return page.children(notice(s)).children(
            s.data
                .backup
                .overview_failure
                .is_some()
                .then(|| super::recovery::card(s, pane)),
        );
    }
    let open = own(s, s.id()).open.clone();
    let narrow = alfonso_desktop::panes::room(pane).is_some_and(|[width, _]| one_column(width));
    let left = match &open {
        Some(place) => opened(s, pane, place, narrow),
        None => points(s, pane, narrow),
    };
    let comparing = open.as_ref().is_some_and(|place| place.entry.is_none());
    let storage = on_sheet(storage(s, pane, comparing), p).key(format!("backup-{pane}-storage"));
    let computers = col()
        .min_w(0.)
        .gap(S8)
        .child(on_sheet(computers(s, pane), p).key(format!("backup-{pane}-computers")))
        .children(unpaired_computers(s, pane));
    let runs = on_sheet(runs(s), p).key(format!("backup-{pane}-recent"));
    let recovery =
        on_sheet(super::recovery::card(s, pane), p).key(format!("backup-{pane}-recovery-card"));
    let side = [storage, recovery, computers, runs];
    // The box with the control that was refused is gone, so the page itself
    // has the keyboard after this Set up….
    let page_key = alfonso_desktop::holder::pane_key(pane);
    let export_problem = (own(s, s.id()).export_problem.as_ref()).and_then(|writing| {
        cannot_ask::written(s, &page_key, writing, |said| {
            alfonso_desktop::ui::refusal_text(said, !s.windows.get(s.id()).looks_only(), |value| {
                text(value).font(TEXT).color(p.danger)
            })
            .role("status")
            .min_w(0.)
            .wrap()
        })
    });
    let page = page
        .children(notice(s))
        .children(export_problem)
        .children(job(s, pane));
    if narrow {
        // Each level has its own scroll, so a restore point or a folder
        // opened from far down the list starts at its top.
        let level = open.map_or_else(
            || "list".to_owned(),
            |place| {
                let Place {
                    computer,
                    generation,
                    entry,
                    path,
                    ..
                } = place;
                let entry = entry.unwrap_or_default();
                let parts = own(s, s.id()).module_parts;
                format!("{computer}-{generation}-{entry}-{}-{parts}", path.join("/"))
            },
        );
        return page.child(
            col()
                .key(format!("backup-{pane}-column-{level}"))
                .test_id("column")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .min_w(0.)
                .gap(S16)
                .scroll(ScrollSpec::default())
                .child(left)
                .children(side),
        );
    }
    page.child(
        row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .gap(S16)
            // Both lists need the remaining height as their scroll
            // viewport, not the height of every card put together.
            .items_stretch()
            .child(col().grow(1.).min_w(0.).min_h(0.).child(left))
            .child(
                col()
                    .key(format!("backup-{pane}-side"))
                    .w(SIDE)
                    .min_w(SIDE)
                    .min_h(0.)
                    .gap(S16)
                    .scroll(ScrollSpec::default())
                    .children(side),
            ),
    )
}

// ---- The head ----

fn head(s: &InWindow, pane: u64, show_answer: bool) -> El {
    let p = &s.palette;
    let held = &s.data.backup;
    let (now, zone) = (s.shown_now(), s.zone());
    let head = held
        .overview
        .as_ref()
        .map(|overview| rules::head(overview, now, zone));
    let (line, tone) = match &head {
        Some(head) => (head.line.clone(), head.tone),
        None => (
            held.overview_failure.clone().unwrap_or_default(),
            Tone::Quiet,
        ),
    };
    let unfinished = setup::local_setup(s);
    let first_backup = held
        .overview
        .as_ref()
        .is_some_and(|overview| held.setup.first_backup(overview));
    // Until backup is on, the setup's own state says how it stands, except
    // a `copied` computer (or its question on itself), whose backups are
    // still paused until the person answers. A computer that came back
    // (`returns()`) has a last backup to name, so its own line stays.
    let (line, tone) = if setup::enrollment(s).is_some() {
        (
            alfonso_core::panes::backup::setup::BACKUP_OFF.into(),
            Tone::Quiet,
        )
    } else if let Some(setup) = unfinished.filter(|setup| !setup.state.returns()) {
        let (words, tone) = alfonso_core::panes::backup::setup::head_status(setup);
        (words.into(), tone)
    } else if first_backup {
        let (words, tone) = alfonso_core::panes::backup::setup::status(setup::Status::On);
        (words.into(), tone)
    } else if own(s, s.id())
        .open
        .as_ref()
        .is_some_and(|place| place.entry.is_none())
        && let Some(overview) = held
            .overview
            .as_ref()
            .filter(|overview| overview.state == BackupState::UpToDate)
    {
        let line = overview.next_backup_at.map_or_else(
            || "Up to date".to_owned(),
            |next| {
                format!(
                    "Up to date · next backup {}",
                    rules::next_backup(next, now, zone)
                )
            },
        );
        (line, tone)
    } else {
        (line, tone)
    };
    let show_toggle = show_answer
        && super::page_ready(s)
        && unfinished.is_none()
        && held.overview.as_ref().is_some_and(rules::is_on);
    let toggle = &held.toggle;
    let sending = toggle.as_ref().is_some_and(|writing| writing.out);
    let button = head.as_ref().filter(|_| show_toggle).map(|head| {
        let (label, weight, id) = if head.paused {
            ("Resume backups", Weight::Primary, "button:resume")
        } else {
            ("Pause backups", Weight::Plain, "button:pause")
        };
        command(s, label, weight, Size::Form, !sending, |s, tx| {
            super::toggle_pressed(s, tx)
        })
        .key(toggle_key(pane))
        .test_id(id)
    });
    let control = toggle_key(pane);
    let refused = toggle.as_ref().filter(|_| show_toggle).and_then(|writing| {
        cannot_ask::written(s, &control, writing, |said| {
            alfonso_desktop::ui::refusal_text(said, !s.windows.get(s.id()).looks_only(), |text| {
                words(text, 12., 16., REGULAR, p.danger)
            })
            .role("status")
            .min_w(0.)
            .wrap()
        })
    });
    row()
        .test_id("head")
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(
                    words(rules::TITLE, 22., 28., SEMIBOLD, p.ink)
                        .key("backup-heading")
                        .role("heading"),
                )
                .child(
                    row()
                        .min_w(0.)
                        .shrink()
                        .gap(S8)
                        .center_y()
                        .child(
                            el().size(8., 8.)
                                .radius(4.)
                                .fill(if show_answer {
                                    tone_ink(tone, p)
                                } else {
                                    Color::TRANSPARENT
                                })
                                .a11y_hidden(),
                        )
                        .child(
                            words(
                                if show_answer { line } else { String::new() },
                                13.,
                                18.,
                                REGULAR,
                                p.ink_2,
                            )
                            .role("status")
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                        ),
                )
                .children(refused),
        )
        .children(button)
}

/// The key of Pause backups or Resume backups.
pub(super) fn toggle_key(pane: u64) -> String {
    format!("backup-{pane}-toggle")
}

/// engram's own sentence while backups are paused or failing, and under it
/// that a pause is still stopping the backup that runs.
fn notice(s: &InWindow) -> Option<El> {
    let p = &s.palette;
    let overview = s.data.backup.overview.as_ref()?;
    if overview.code.as_deref() == Some("store_damaged") {
        // The notice with the way to the doctor says the same sentence.
        return None;
    }
    let head = rules::head(overview, s.shown_now(), s.zone());
    let (notice, last_saved, stopping) = (head.notice?, head.last_saved, head.stopping);
    let spoken = std::iter::once(notice.as_str())
        .chain(last_saved.as_deref())
        .chain(stopping)
        .collect::<Vec<_>>()
        .join(" ");
    Some(
        row()
            .test_id("notice")
            .w_full()
            .min_w(0.)
            .gap(S8)
            .px(S12)
            .py(S8)
            .radius(8.)
            .center_y()
            .fill(p.warn.alpha(0.08))
            .role("note")
            .label(spoken)
            .child(icon(&icons::CIRCLE_ALERT, 16., p.warn).a11y_hidden())
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .a11y_hidden()
                    .child(words(notice, 13., 18., REGULAR, p.ink).min_w(0.).wrap())
                    .children(
                        last_saved.map(|saved| {
                            text(saved).font(TEXT).color(p.ink_3).test_id("last-saved")
                        }),
                    )
                    .children(stopping.map(|stopping| {
                        text(stopping).font(TEXT).color(p.ink_3).test_id("stopping")
                    })),
            ),
    )
}

// ---- The job line ----

fn job(s: &InWindow, pane: u64) -> Option<El> {
    let p = &s.palette;
    let job = s.data.backup.job.as_ref()?;
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let line = jobs::line(job, home.as_deref());
    let (glyph, ink) = match line.look {
        Look::Running => (&icons::LOADER_CIRCLE, p.ink_3),
        Look::Done => (&icons::CIRCLE_CHECK, p.ok),
        Look::Attention => (&icons::CIRCLE_ALERT, p.warn),
        Look::Failed => (&icons::CIRCLE_ALERT, p.danger),
        Look::Stopped => (&icons::CIRCLE_MINUS, p.ink_3),
    };
    let cancelling = s
        .data
        .backup
        .cancel
        .as_ref()
        .is_some_and(|writing| writing.out);
    let buttons = line.buttons.iter().map(|&button| {
        let weight = match button {
            JobButton::Cancel | JobButton::Show | JobButton::Close => Weight::Plain,
            JobButton::Done => Weight::Primary,
        };
        let enabled = !(button == JobButton::Cancel && cancelling);
        command(
            s,
            button.words(),
            weight,
            Size::Compact,
            enabled,
            move |s, tx| match button {
                JobButton::Cancel => super::cancel_pressed(s, tx),
                JobButton::Show => super::show_folder(s, tx),
                JobButton::Done | JobButton::Close => alfonso_desktop::source::backup::dismiss(s),
            },
        )
        .key(job_button_key(pane, button))
        .test_id(job_button_id(button))
    });
    let progress = line.progress.map(|share| {
        row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .child(
                el().grow(1.)
                    .min_w(0.)
                    .h(6.)
                    .radius(3.)
                    .fill(p.rule)
                    .role("progressbar")
                    .label(format!("{} percent", share.round()))
                    .child(el().w_frac(share / 100.).h_full().radius(3.).fill(p.ink_2)),
            )
            .children(
                line.figures
                    .clone()
                    .map(|figures| words(figures, 12., 16., REGULAR, p.ink_3).nowrap()),
            )
    });
    let failed_open = own(s, s.id()).open_failure.failure().and_then(|failure| {
        (line.buttons.contains(&JobButton::Show) && job.folder.as_deref() == Some(failure.path()))
            .then(|| alfonso_desktop::ui::open_failure::draw(s, failure, "backup-open-failure", 0))
    });
    Some(on_sheet(
        card("job")
            .key(format!("backup-{pane}-job"))
            .gap(S8)
            .role("status")
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .child(icon(glyph, 16., ink).a11y_hidden())
                    .child(
                        words(line.title, 13., 18., SEMIBOLD, p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .children(buttons),
            )
            .children(progress)
            .children(line.lines.into_iter().map(|said| {
                let couldnt = cancel_cannot_ask(s, &said);
                let control = job_button_key(pane, JobButton::Cancel);
                cannot_ask::refusal(s, &control, &said, couldnt, |said| {
                    words(said, 13., 18., REGULAR, p.ink_2)
                        .w_full()
                        .min_w(0.)
                        .wrap()
                })
            }))
            .children(damaged(s, pane, &job.id, &line.damaged))
            .children(line.failure.map(|said| {
                alfonso_desktop::ui::refusal_text(
                    &said,
                    !s.windows.get(s.id()).looks_only(),
                    |text| words(text, 13., 18., REGULAR, p.danger),
                )
                .w_full()
                .min_w(0.)
                .wrap()
            }))
            .children(failed_open),
        p,
    ))
}

/// Whether `line` of the job card is the refusal of a Cancel that this
/// computer couldn't ask the person about.
pub(super) fn cancel_cannot_ask(s: &App, line: &str) -> bool {
    let cancel = s.data.backup.cancel.as_ref();
    cancel.is_some_and(|cancel| cancel.cannot_ask && cancel.failure.as_deref() == Some(line))
}

/// The key of the job card's `button`.
pub(super) fn job_button_key(pane: u64, button: JobButton) -> String {
    format!("backup-{pane}-job-{}", job_button_id(button))
}

fn job_button_id(button: JobButton) -> &'static str {
    match button {
        JobButton::Cancel => "button:cancel",
        JobButton::Show => "button:show",
        JobButton::Done | JobButton::Close => "button:dismiss",
    }
}

/// The key of Copy beside a restored folder that couldn't be opened.
pub(super) const OPEN_FAILURE_COPY: &str = "backup-open-failure-copy";

/// The keys of the list's rows that hold buttons: a computer's heading, the box
/// that deletes its older restore points, and the line about those that
/// couldn't be read.
pub(super) fn group_row(computer: &str) -> String {
    format!("backup-group-{computer}")
}

pub(super) fn older_row(computer: &str) -> String {
    format!("backup-older-{computer}")
}

pub(super) const OLDER_UNREAD_ROW: &str = "backup-older-unread";

/// The key of the control that shows what the check of each damaged file said.
pub(super) fn details_key(pane: u64) -> String {
    format!("backup-{pane}-job-details")
}

/// The restored files that were already damaged in the backup, each with what
/// engram says about it. What its check found is only for a person who asks
/// for it.
fn damaged(s: &InWindow, pane: u64, job: &str, files: &[DamagedFile]) -> Option<El> {
    if files.is_empty() {
        return None;
    }
    let p = &s.palette;
    let open = own(s, s.id()).job_details.as_deref() == Some(job);
    let rows = files.iter().map(|file| {
        let detail = file.detail.clone().filter(|_| open);
        row()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .items_start()
            .child(icon(&icons::CIRCLE_ALERT, 14., p.warn).mt(2.).a11y_hidden())
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .child(
                        text(file.sentence.clone())
                            .font(BODY)
                            .color(p.ink)
                            .w_full()
                            .min_w(0.)
                            .wrap(),
                    )
                    .children(file.name.clone().map(|name| {
                        let name = text(name).font(TEXT).color(p.ink_3).min_w(0.).truncate();
                        match &file.path {
                            Some(path) => name.help(path.clone()),
                            None => name,
                        }
                    }))
                    .children(detail.map(|detail| {
                        text(detail)
                            .font(CODE)
                            .color(p.ink_2)
                            .test_id("damaged-detail")
                            .w_full()
                            .min_w(0.)
                            .wrap_anywhere()
                            .selectable(!s.window().looks_only())
                    })),
            )
    });
    let toggle = files.iter().any(|file| file.detail.is_some()).then(|| {
        let (label, glyph) = if open {
            (jobs::HIDE_DETAILS, &icons::CHEVRON_DOWN)
        } else {
            (jobs::SHOW_DETAILS, &icons::CHEVRON_RIGHT)
        };
        let job = job.to_owned();
        row().child(
            alfonso_desktop::ui::kit::disclosure(s, label, glyph, open, move |s, tx| {
                let state = own_mut(s, tx.window_key());
                state.job_details = (!open).then(|| job.clone());
                tx.instant();
            })
            .key(details_key(pane))
            .test_id("button:job-details")
            .focus_on_press()
            .press_on_return(),
        )
    });
    Some(
        col()
            .test_id("damaged")
            .w_full()
            .min_w(0.)
            .gap(S8)
            .px(S12)
            .py(S8)
            .radius(RADIUS_CARD)
            .fill(p.warn.alpha(0.08))
            .children(rows)
            .children(toggle),
    )
}

// ---- The restore points ----

/// One line of the restore point list: a computer's heading, the box that
/// deletes its older restore points, or a point.
enum Line {
    Group {
        computer: String,
        name: String,
        note: Option<&'static str>,
        /// Whether the heading offers "Delete older…".
        older: bool,
        /// Whether it offers "Delete all…": the computer was removed.
        all: bool,
    },
    /// The older-than box open under the computer's heading.
    Older { computer: String },
    Point {
        computer: String,
        generation: u64,
        /// The element's test id: the computer and its place in the group.
        id: String,
        row: rules::PointRow,
        picked: bool,
    },
    /// After the last point: the older ones couldn't be read.
    OlderUnread,
}

/// The point the list's cursor is on: the one picked, or the first.
pub(super) fn cursor(s: &App, window: alfonso_desktop::state::WindowId) -> Option<(String, u64)> {
    let order = super::ordered(s);
    let picked = own(s, window)
        .pick
        .as_ref()
        .filter(|(computer, generation)| {
            order
                .iter()
                .any(|point| &point.computer == computer && point.generation == *generation)
        });
    picked.cloned().or_else(|| {
        order
            .first()
            .map(|point| (point.computer.clone(), point.generation))
    })
}

/// The restore points. In a `narrow` page's one column the list takes its
/// whole height and the page scrolls; beside the right column it scrolls
/// itself.
fn points(s: &InWindow, pane: u64, narrow: bool) -> El {
    let p = &s.palette;
    let held = &s.data.backup;
    let (now, zone) = (s.shown_now(), s.zone());
    let window = s.id();
    let body = match held.points.as_deref() {
        None => held.points_failure.clone().map(|failure| quiet(failure, p)),
        Some([]) => Some(quiet("No restore points yet.".into(), p)),
        Some(points) => {
            let cursor = cursor(s, window);
            let computers = super::computers(s);
            let groups = rules::groups(points, computers.as_deref(), now, zone);
            let mut lines = Vec::new();
            for group in &groups {
                lines.push(Line::Group {
                    computer: group.computer.to_owned(),
                    name: group.name.clone(),
                    note: group.note,
                    older: deleting::offers_older(group.points.iter().copied()),
                    all: rules::removed_computer(group.computer, computers.as_deref()).is_some(),
                });
                if boxes::shown_older(s, window, group.computer).is_some() {
                    lines.push(Line::Older {
                        computer: group.computer.to_owned(),
                    });
                }
                for (at, point) in group.points.iter().enumerate() {
                    lines.push(Line::Point {
                        computer: point.computer.clone(),
                        generation: point.generation,
                        id: format!("point:{}:{at}", group.name),
                        row: rules::point_row(point, now, zone),
                        picked: cursor.as_ref()
                            == Some(&(point.computer.clone(), point.generation)),
                    });
                }
            }
            if held.older_unread() {
                lines.push(Line::OlderUnread);
            }
            Some(point_list(s, pane, lines, narrow))
        }
    };
    let count = held
        .points
        .as_deref()
        .map(|points| rules::kept_line(points, super::computers(s).as_deref()));
    on_sheet(
        list_card("points", narrow)
            .key(format!("backup-{pane}-points"))
            .px(S12)
            .py(S12)
            .gap(S4)
            .child(
                row()
                    .px(S12)
                    .pb(S4)
                    .gap(S8)
                    .min_w(0.)
                    .center_y()
                    .child(title("Restore points", p))
                    .children(count.map(|count| {
                        words(count, 12., 16., REGULAR, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            )
            .children(body),
        p,
    )
}

/// A quiet line in place of a list.
fn quiet(said: String, p: &Palette) -> El {
    words(said, 12., 16., REGULAR, p.ink_3)
        .px(S12)
        .py(S8)
        .w_full()
        .min_w(0.)
        .wrap()
}

/// What the quiet line where a read failed says.
fn unread_words(s: &App, said: &str) -> El {
    text(said)
        .font(TEXT)
        .color(s.palette.ink_3)
        .role("status")
        .min_w(0.)
        .shrink()
}

/// A pending check can be announced without putting a new line in the card.
pub(super) fn waiting_status(key: impl Into<String>) -> El {
    el().key(key.into())
        .pin(Some(0.), Some(0.), None, None)
        .size(0., 0.)
        .role("status")
        .label(rules::WAITING_FOR_CHECK)
        .live_region(rune::LiveRegion::Polite)
}

/// The quiet line where a read failed, with Try again on the same line.
fn unread(
    s: &App,
    said: El,
    key: String,
    waiting: bool,
    press: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> El {
    let button = command(
        s,
        rules::TRY_AGAIN,
        Weight::Plain,
        Size::Compact,
        true,
        press,
    )
    .key(key);
    let button = if waiting {
        alfonso_desktop::ui::action::dim_waiting(button)
    } else {
        button
    };
    row()
        .w_full()
        .min_w(0.)
        .px(S12)
        .gap(S8)
        .center_y()
        .child(said)
        .child(button)
}

/// A list's box: it scrolls itself, or stands whole in a `narrow` page.
fn list_box(key: String, narrow: bool) -> El {
    let list = col().key(key).w_full().min_w(0.);
    if narrow {
        list
    } else {
        list.min_h(0.).shrink().scroll(ScrollSpec::default())
    }
}

fn point_list(s: &InWindow, pane: u64, lines: Vec<Line>, narrow: bool) -> El {
    let window = s.id();
    let lines = Rc::new(lines);
    let (keys, rows) = (lines.clone(), lines.clone());
    let count = lines.len();
    // The line about the older points comes when the last point is in sight;
    // standing below it, it must not put the end out of sight again.
    let points = count - usize::from(matches!(lines.last(), Some(Line::OlderUnread)));
    let sight = own(s, window).sight.clone();
    list_box(format!("backup-{pane}-point-list"), narrow).child(
        col()
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                POINT_ROW,
                move |_: &App, at| match &keys[at] {
                    Line::Group { computer, .. } => group_row(computer).into(),
                    Line::Older { computer } => older_row(computer).into(),
                    Line::Point {
                        computer,
                        generation,
                        ..
                    } => format!("backup-point-{computer}-{generation}").into(),
                    Line::OlderUnread => OLDER_UNREAD_ROW.into(),
                },
                move |s: &App, at| point_line(s, window, pane, &rows[at]),
            )
            .virtual_rows_version((
                Shown::version(&s.data.backup),
                Shown::version(&s.window().of::<State>().view),
                s.shown_now(),
            ))
            .on_visible_rows(move |s: &mut App, range| {
                let end = range.end >= points;
                if sight.points_end.replace(end) != end && end {
                    s.wake_for_poll();
                }
                false
            }),
    )
}

fn point_line(s: &App, window: WindowId, pane: u64, line: &Line) -> El {
    let p = &s.palette;
    match line {
        Line::Group {
            computer,
            name,
            note,
            older,
            all,
        } => row()
            .w_full()
            .min_w(0.)
            .px(S12)
            // The heading keeps clear of the first restore point under it,
            // whose picked or hovered fill would otherwise touch its words.
            .pt(GROUP_ABOVE)
            .pb(GROUP_BELOW)
            .gap(S8)
            .center_y()
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(S8)
                    .center_y()
                    .role("heading")
                    .child(icon(&icons::MONITOR, 14., p.ink_3).a11y_hidden())
                    .child(
                        words(name.clone(), 12., 16., SEMIBOLD, p.ink_2)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .children(note.map(|note| words(note, 12., 16., REGULAR, p.ink_3).nowrap())),
            )
            .children(older.then(|| boxes::older_action(s, pane, computer)))
            .children(all.then(|| boxes::all_action(s, pane, computer))),
        Line::OlderUnread => unread(
            s,
            unread_words(s, rules::OLDER_UNREAD).truncate(),
            format!("backup-{pane}-older-again"),
            s.data.backup.older_retry_waiting(),
            |s, _| source::older_points_again(s),
        )
        .h(POINT_ROW),
        Line::Older { computer } => {
            boxes::older_box(s, window, pane, computer).unwrap_or_else(|| el().a11y_hidden())
        }
        Line::Point {
            computer,
            generation,
            id,
            row: shown,
            picked,
        } => {
            let spoken = [
                Some(shown.when.clone()),
                (!shown.kind.is_empty()).then(|| shown.kind.to_owned()),
                Some(shown.holds.clone()),
                shown.state.clone(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
            let (computer, generation) = (computer.clone(), *generation);
            pressable(
                row()
                    .test_id(id.clone())
                    .w_full()
                    .min_w(0.)
                    .h(POINT_ROW)
                    .px(S12)
                    .gap(S12)
                    .center_y()
                    .radius(RADIUS_CARD)
                    .fill(if *picked {
                        p.sheet_3
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(p.sheet_2)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(spoken)
                    .focus_selected(*picked)
                    .child(
                        words(shown.when.clone(), 13., 18., MEDIUM, p.ink)
                            .w(150.)
                            .min_w(0.)
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(
                        words(shown.kind, 12., 16., REGULAR, p.ink_3)
                            .w(64.)
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(
                        row()
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .gap(S8)
                            .center_y()
                            .a11y_hidden()
                            .child(
                                words(shown.holds.clone(), 12., 16., REGULAR, p.ink_2)
                                    .min_w(0.)
                                    .shrink()
                                    .truncate(),
                            )
                            .children(shown.state.clone().map(|state| {
                                words(state, 11., 14., MEDIUM, p.ink_2)
                                    .px(S6)
                                    .py(S2)
                                    .radius(4.)
                                    .fill(p.sheet_3)
                                    .nowrap()
                            })),
                    )
                    .child(icon(&icons::CHEVRON_RIGHT, 16., p.ink_4).a11y_hidden()),
                move |s: &mut App, tx| {
                    super::open_point(s, tx.window_key(), &computer, generation);
                },
            )
        }
    }
}

// ---- A restore point opened ----

/// One row of what is open, owned for the rows Rune builds later.
struct EntryLine {
    name: String,
    help: Option<String>,
    detail: Option<&'static str>,
    top: bool,
    copy: bool,
    uncertain: bool,
    file: bool,
    items: Option<String>,
    size: Option<String>,
    restore: bool,
    opens: bool,
    picked: bool,
}

fn opened(s: &InWindow, pane: u64, place: &Place, narrow: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let (now, zone) = (s.shown_now(), s.zone());
    let held = &s.data.backup;
    let point = point_of(s, window, place);
    let can_restore = point.is_some_and(|point| !held.changed_points.contains(&Place::of(point)));
    let computer = point.map(|point| {
        rules::name_of(
            &point.computer,
            point.this_computer,
            super::computers(s).as_deref(),
            now,
            zone,
        )
    });
    let module_name = |id: &str| super::module_name(s, id);
    let view = own(s, window);
    let cursor = view.row;
    let parts = view.module_parts;
    let lines: Vec<EntryLine> = match rows(s, place, parts) {
        Rows::Entries(entries) => {
            let grouped = !entries.parts.is_empty();
            let summary = grouped.then(|| EntryLine {
                name: rules::contents::TITLE.into(),
                help: None,
                detail: Some(rules::contents::DETAIL),
                top: true,
                copy: false,
                uncertain: false,
                file: false,
                items: None,
                size: entries.cortexkit_size().map(rules::size),
                restore: false,
                opens: true,
                picked: cursor == 0,
            });
            summary
                .into_iter()
                .chain(entries.other.into_iter().enumerate().map(|(at, entry)| {
                    let (name, help) = rules::entry_name(entry, module_name);
                    EntryLine {
                        name,
                        help,
                        detail: None,
                        top: true,
                        copy: false,
                        uncertain: false,
                        file: false,
                        items: None,
                        size: entry.size.map(rules::size),
                        restore: can_restore && entry.to_folder(place).is_some(),
                        opens: rules::opens(entry.kind),
                        picked: at + usize::from(grouped) == cursor,
                    }
                }))
                .collect()
        }
        Rows::Parts(entries) => entries
            .into_iter()
            .enumerate()
            .map(|(at, part)| {
                let restore = can_restore
                    .then(|| part.restore(place, String::new()))
                    .flatten();
                EntryLine {
                    size: part.size().map(rules::size),
                    name: part.name,
                    help: None,
                    detail: None,
                    top: false,
                    copy: true,
                    uncertain: restore
                        .as_ref()
                        .is_some_and(|restore| held.copy_uncertain(restore)),
                    file: false,
                    items: None,
                    restore: restore.is_some(),
                    opens: false,
                    picked: at == cursor,
                }
            })
            .collect(),
        Rows::Children(children) => children
            .iter()
            .enumerate()
            .map(|(at, child)| EntryLine {
                name: child.name.clone(),
                help: None,
                detail: None,
                top: false,
                copy: false,
                uncertain: false,
                file: child.kind == ChildKind::File,
                items: None,
                size: child.size.map(rules::size),
                // engram offers a file or a folder its own recipe; a link
                // comes back only with its folder.
                restore: can_restore && child.to_folder(place).is_some(),
                opens: rules::child_opens(child.kind),
                picked: at == cursor,
            })
            .collect(),
    };
    let listing = held.listing(place);
    let shown = lines.len();
    // The parts' own names, for the path above a folder's files.
    let crumbs = place.entry.as_ref().map(|entry| {
        let top = held
            .listing(&Place {
                entry: None,
                path: Vec::new(),
                ..place.clone()
            })
            .and_then(|listing| listing.entries.iter().find(|row| &row.entry == entry))
            .map_or_else(
                || entry.clone(),
                |row| rules::entry_name(row, module_name).0,
            );
        std::iter::once(top)
            .chain(place.path.iter().cloned())
            .collect::<Vec<_>>()
    });
    let total = match place.path.as_slice() {
        [] => place.entry.as_ref().and_then(|entry| {
            held.listing(&Place {
                entry: None,
                path: Vec::new(),
                ..place.clone()
            })?
            .entries
            .iter()
            .find(|row| &row.entry == entry)?
            .items
        }),
        _ => None,
    };
    let more = listing
        .filter(|listing| {
            place.entry.is_some() && listing.next.is_some() && listing.failure.is_none()
        })
        .map(|_| rules::more_line(shown, total));
    let failed = listing.and_then(|listing| Some((listing.failure.as_deref()?, listing.settled)));
    let note = match failed {
        Some((why, true)) => Some(quiet(why.to_owned(), p)),
        Some((why, false)) => {
            let place = place.clone();
            let line = unread(
                s,
                unread_words(s, why).wrap(),
                format!("backup-{pane}-listing-again"),
                false,
                move |s, _| source::listing_again(s, &place),
            );
            Some(line.py(S4))
        }
        None if listing.is_some_and(|listing| listing.read && listing.next.is_none())
            && shown == 0 =>
        {
            Some(quiet("Nothing here.".into(), p))
        }
        None => None,
    };
    let sub = match (point, &computer) {
        (Some(_), Some(computer)) if place.entry.is_none() => computer.clone(),
        (Some(point), Some(computer)) => rules::opened_sub(point, computer, place.entry.is_none()),
        _ => String::new(),
    };
    let when = point.map_or_else(String::new, |point| {
        rules::when(point.captured_at, now, zone)
    });
    let (heading, sub) = if parts {
        (
            rules::contents::TITLE.into(),
            computer.map_or_else(|| when.clone(), |computer| format!("{when} · {computer}")),
        )
    } else {
        (when, sub)
    };
    let back = pressable(
        row()
            .test_id("back")
            .key(format!("backup-{pane}-back"))
            .size(BACK, BACK)
            .center()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label("Back")
            .focusable(true)
            .keyboard_focus_only()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(icon(icons::module_icon(Some("arrow-left")), 16., p.ink_2)),
        |s: &mut App, tx| {
            super::back(s, tx.window_key());
        },
    );
    on_sheet(
        list_card("opened", narrow)
            .key(format!("backup-{pane}-opened"))
            .px(S12)
            .py(S12)
            .gap(S4)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .px(S8)
                    .pb(S4)
                    .gap(S8)
                    .center_y()
                    .child(back)
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .child(
                                words(heading, 15., 20., SEMIBOLD, p.ink)
                                    .role("heading")
                                    .min_w(0.)
                                    .shrink()
                                    .truncate(),
                            )
                            .child(
                                words(sub, 12., 16., REGULAR, p.ink_3)
                                    .min_w(0.)
                                    .shrink()
                                    .truncate(),
                            ),
                    )
                    .children(
                        (!parts)
                            .then(|| boxes::head_actions(s, pane, place))
                            .into_iter()
                            .flatten(),
                    ),
            )
            .children(boxes::kept_note(s, place).map(|note| {
                // Under the heading's words, past the arrow before them.
                row()
                    .w_full()
                    .min_w(0.)
                    .pl(S8 + BACK + S8)
                    .pr(S8)
                    .pb(S4)
                    .child(note)
            }))
            .children(boxes::delete_box(s, pane))
            .children(boxes::export_box(s, pane))
            .children(crumbs.map(|crumbs| {
                let mut path = row().px(S12).pb(S4).gap(S4).min_w(0.).center_y();
                for (at, crumb) in crumbs.into_iter().enumerate() {
                    if at > 0 {
                        path = path.child(icon(&icons::CHEVRON_RIGHT, 12., p.ink_3).a11y_hidden());
                    }
                    path = path.child(
                        words(crumb, 12., 16., REGULAR, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    );
                }
                path
            }))
            .child(entry_list(s, pane, lines, narrow))
            .children(note)
            .children(more.map(|more| words(more, 12., 16., REGULAR, p.ink_3).px(S12).pt(S4))),
        p,
    )
}

fn entry_list(s: &InWindow, pane: u64, lines: Vec<EntryLine>, narrow: bool) -> El {
    let window = s.id();
    let lines = Rc::new(lines);
    let rows = lines.clone();
    let count = lines.len();
    let sight = own(s, window).sight.clone();
    let level = if own(s, window).module_parts {
        "parts"
    } else {
        "entry"
    };
    list_box(format!("backup-{pane}-{level}-list"), narrow).child(
        col()
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                ENTRY_ROW,
                move |_: &App, at| format!("backup-{level}-{at}").into(),
                move |s: &App, at| entry_line(s, window, pane, at, &rows[at]),
            )
            .virtual_rows_version((
                Shown::version(&s.data.backup),
                Shown::version(&s.window().of::<State>().view),
            ))
            .on_visible_rows(move |s: &mut App, range| {
                let end = range.end >= count;
                if sight.open_end.replace(end) != end && end {
                    s.wake_for_poll();
                }
                false
            }),
    )
}

fn entry_line(s: &App, window: WindowId, pane: u64, at: usize, line: &EntryLine) -> El {
    if line.copy {
        return module_line(s, window, pane, at, line);
    }
    let p = &s.palette;
    let glyph = if line.file {
        &icons::FILE_TEXT
    } else {
        &icons::FOLDER
    };
    let spoken = [
        Some(line.name.clone()),
        line.detail.map(str::to_owned),
        line.items.clone(),
        line.size.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let restore = if line.restore {
        // Every row's button takes the same width, so the sizes before it
        // stand in one column; its words are said with the row's name.
        command(
            s,
            RESTORE,
            Weight::Plain,
            Size::Compact,
            true,
            move |s, tx| dialog::open(s, pane, at, tx),
        )
        .label(format!("Restore {}", line.name))
        .key(dialog::row_button(pane, at))
        .test_id(format!("button:restore:{at}"))
        .w(RESTORE_COLUMN)
    } else if line.top {
        el().w(0.).a11y_hidden()
    } else {
        // A row with nothing to restore on its own (a link, or a part
        // engram offers no folder recipe for) keeps the button's room, so
        // the sizes stand in one column.
        el().w(RESTORE_COLUMN).a11y_hidden()
    };
    let opens = line.opens;
    let mut row = row()
        .test_id(format!("entry:{at}"))
        .w_full()
        .min_w(0.)
        .h(ENTRY_ROW)
        .px(S12)
        .gap(S12)
        .center_y()
        .radius(RADIUS_CARD)
        .fill(if line.picked && !line.top {
            p.sheet_3
        } else {
            Color::TRANSPARENT
        })
        .role("button")
        .label(spoken)
        .focus_selected(line.picked)
        .children((!line.top).then(|| icon(glyph, 16., p.ink_3).a11y_hidden()))
        .child({
            let name = words(line.name.clone(), 13., 18., REGULAR, p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden();
            let name = match &line.help {
                Some(help) => name.help(help.clone()),
                None => name,
            };
            match line.detail {
                Some(detail) => col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    // Without `grow`, here or before: it starts the name at
                    // no height, and the line below it hangs out of the row.
                    .child(name)
                    .child(
                        text(detail)
                            .font(TEXT)
                            .color(p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .a11y_hidden(),
                    ),
                None => name.grow(1.),
            }
        })
        .children(line.items.clone().map(|items| {
            words(items, 12., 16., REGULAR, p.ink_3)
                .nowrap()
                .a11y_hidden()
        }))
        .child(
            words(
                line.size.clone().unwrap_or_else(|| rules::DASH.to_owned()),
                12.,
                16.,
                REGULAR,
                p.ink_3,
            )
            .w(80.)
            .align(rune::Align::End)
            .nowrap()
            .a11y_hidden(),
        )
        .child(restore)
        .child(if opens {
            icon(&icons::CHEVRON_RIGHT, 16., p.ink_4).a11y_hidden()
        } else {
            el().w(16.).a11y_hidden()
        });
    if opens {
        row = row.hover(p.sheet_2).cursor(Cursor::Pointer);
    }
    if line.detail.is_some() {
        row = row
            .key(format!("backup-{pane}-contents"))
            .focusable(true)
            .keyboard_focus_only();
    }
    let control = pressable(row, move |s: &mut App, tx| {
        super::open_row(s, tx.window_key(), at);
    });
    if line.top {
        with_rule(control, p)
    } else {
        control
    }
}

fn with_rule(control: El, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .h(ENTRY_ROW)
        .child(el().w_full().h(1.).fill(p.rule).a11y_hidden())
        .child(control.h(ENTRY_ROW - 1.))
}

fn point_at_part(s: &mut App, tx: &mut rune::Tx, part: (u64, usize), on: bool, focus: bool) {
    let window = tx.window_key();
    let find = |view: &super::View| {
        if focus {
            view.focused_part
        } else {
            view.hovered_part
        }
    };
    let before = find(own(s, window));
    let after = if on {
        Some(part)
    } else {
        before.filter(|&current| current != part)
    };
    if before != after {
        let view = own_mut(s, window);
        if focus {
            view.focused_part = after;
        } else {
            view.hovered_part = after;
        }
    }
}

fn module_line(s: &App, window: WindowId, pane: u64, at: usize, line: &EntryLine) -> El {
    let p = &s.palette;
    let part = (pane, at);
    let view = own(s, window);
    let shown = view.hovered_part == Some(part) || view.focused_part == Some(part);
    let size = line.size.as_deref().unwrap_or(rules::DASH);
    let note = "It’s not known whether the copy began.";
    let button = line.restore.then(|| {
        let open = move |s: &mut App, tx: &mut rune::Tx| dialog::open(s, pane, at, tx);
        let control = if shown {
            command(s, dialog::COPY, Weight::Plain, Size::Compact, true, open).w(132.)
        } else {
            // A painted command would clutter every row, but its keyboard
            // stop must already be mounted when Tab moves here.
            row()
                .size(S2, S24)
                .role("button")
                .focusable(true)
                .keyboard_focus_only()
                .press_on_return()
                .on_press(open)
        };
        control
            .label(format!("Copy {} to a folder", line.name))
            .key(dialog::row_button(pane, at))
            .test_id(format!("button:copy:{at}"))
            .on_focus_within_change(move |s, on, tx| point_at_part(s, tx, part, on, true))
    });
    with_rule(
        row()
            .test_id(format!("part:{at}"))
            .w_full()
            .min_w(0.)
            .px(S12)
            .gap(S12)
            .center_y()
            .radius(RADIUS_CARD)
            .fill(if shown { p.sheet_3 } else { Color::TRANSPARENT })
            .on_hover_change(move |s, on, tx| point_at_part(s, tx, part, on, false))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .child(
                        text(line.name.as_str())
                            .font(BODY)
                            .color(p.ink)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .children(line.uncertain.then(|| {
                        text(note)
                            .font(TEXT)
                            .color(p.ink_3)
                            .role("status")
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            )
            .child(text(size).font(TEXT).color(p.ink_3).nowrap())
            .children(button),
        p,
    )
}

// ---- The side ----

fn storage(s: &InWindow, pane: u64, compact: bool) -> El {
    let p = &s.palette;
    let held = &s.data.backup;
    let storage = rules::storage(held.usage.as_ref(), held.overview.as_ref(), s.shown_now());
    let dot = |part: Part| match part {
        Part::Current => p.ink_2,
        Part::Older => p.ink_4,
        Part::Freed => p.rule_2,
        Part::Recovery => p.picked_mark,
    };
    let bar = row()
        .w_full()
        .h(8.)
        .radius(4.)
        .clip_rounded(4.)
        .fill(p.rule)
        .a11y_hidden()
        .children(storage.slices.iter().filter_map(|slice| {
            let share = slice.share?;
            Some(el().w_frac(share / 100.).h_full().fill(dot(slice.part)))
        }));
    let legend = col().gap(S4).children(storage.slices.iter().map(|slice| {
        row()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .role("label")
            .label(format!("{}: {}", slice.part.name(), slice.size))
            .child(
                el().size(8., 8.)
                    .radius(4.)
                    .fill(dot(slice.part))
                    .a11y_hidden(),
            )
            .child(
                words(slice.part.name(), 12., 16., REGULAR, p.ink_2)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(
                words(slice.size.clone(), 12., 16., REGULAR, p.ink_3)
                    .nowrap()
                    .a11y_hidden(),
            )
    }));
    card("storage")
        .gap(S10)
        .child(row().gap(S8).center_y().child(title("Storage", p)))
        .child(words(storage.big, 20., 24., SEMIBOLD, p.ink).nowrap())
        .child(bar)
        .children((!compact).then_some(legend.key("storage-legend")))
        .children(storage.forecast.filter(|_| !compact).map(|(said, warn)| {
            words(
                said,
                12.,
                16.,
                REGULAR,
                if warn { p.page_warning } else { p.ink_3 },
            )
            .w_full()
            .min_w(0.)
            .wrap()
            .key("storage-forecast")
        }))
        .children(
            s.data
                .backup
                .overview
                .as_ref()
                .is_none_or(rules::is_on)
                .then(|| boxes::limit_part(s, pane)),
        )
}

fn computers(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let rows = setup::computer_rows(s);
    card("computers")
        .gap(S8)
        .child(title("Computers", p))
        .children(rows.into_iter().map(|(computer, other)| {
            let turn_on = other
                .as_ref()
                .and_then(|other| setup::other_button(s, pane, other));
            let whole = alfonso_desktop::ui::computer_spoken(s, &computer.name);
            let finish = removal::button(s, pane, &computer);
            let note = removal::note(s, pane, &computer);
            let drawn = row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .role("label")
                .label(if computer.here {
                    format!("{whole}, this computer. {}", computer.line)
                } else {
                    format!("{whole}. {}", computer.line)
                })
                .child(icon(&icons::MONITOR, 16., p.ink_3).a11y_hidden())
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .a11y_hidden()
                        .child(
                            row()
                                .min_w(0.)
                                .shrink()
                                .gap(S4)
                                .child(alfonso_desktop::ui::computer_name(
                                    s,
                                    &computer.name,
                                    |part| words(part, 13., 18., REGULAR, p.ink),
                                ))
                                .children(computer.here.then(|| {
                                    words("\u{b7} This computer", 13., 18., REGULAR, p.ink_3)
                                        .nowrap()
                                })),
                        )
                        .child(
                            words(computer.line, 12., 16., REGULAR, p.ink_3)
                                .min_w(0.)
                                .wrap(),
                        ),
                )
                .children(turn_on)
                .children(finish);
            let drawn = setup::opening(drawn, pane, other.as_ref());
            match note {
                Some(note) => col().w_full().min_w(0.).gap(S4).child(drawn).child(note),
                None => drawn,
            }
        }))
}

pub(super) fn computers_link_key(pane: u64) -> String {
    format!("backup-{pane}-open-computers")
}

fn unpaired_computers(s: &InWindow, pane: u64) -> Option<El> {
    use alfonso_desktop::area::{self, Computers, Go};
    let missing = area::unpaired_backup_computers(s);
    let (&(last_id, last_name), others) = missing.split_last()?;
    let sentence = |spoken| {
        let name = |label: &str| {
            if spoken {
                alfonso_desktop::ui::computer_spoken(s, label)
            } else {
                label.to_owned()
            }
        };
        let last = name(last_name);
        if others.is_empty() {
            format!("This app isn’t paired with {last} yet, so its backup isn’t shown here.")
        } else {
            let first = others
                .iter()
                .map(|(_, label)| name(label))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "This app isn’t paired with {first} and {last} yet, so their backups aren’t shown here."
            )
        }
    };
    let id = others.is_empty().then(|| last_id.to_owned());
    let link = pressable(
        text("Open Computers")
            .font(TEXT)
            .color(s.palette.link_ink)
            .role("link")
            .label("Open Computers")
            .key(computers_link_key(pane))
            .focusable(true)
            .cursor(Cursor::Pointer),
        move |s, tx| {
            let on = id.clone().map_or(Computers::List, Computers::Computer);
            area::go(s, Go::Computers { on }, tx);
        },
    );
    Some(
        row()
            .min_w(0.)
            .px(S12)
            .gap(S4)
            .flex_wrap()
            .child(
                text(sentence(false))
                    .font(TEXT)
                    .color(s.palette.ink_3)
                    .min_w(0.)
                    .shrink()
                    .wrap()
                    .wrap_anywhere()
                    .label(sentence(true)),
            )
            .child(link),
    )
}

fn runs(s: &InWindow) -> El {
    let p = &s.palette;
    let rows = s
        .data
        .backup
        .history
        .as_deref()
        .map(|runs| rules::run_rows(runs, s.shown_now(), s.zone()))
        .unwrap_or_default();
    card("runs")
        .gap(S8)
        .child(title("Recent backups", p))
        .children(rows.into_iter().map(|run| {
            let (glyph, ink) = if run.failed {
                (&icons::CIRCLE_ALERT, p.danger)
            } else {
                (&icons::CIRCLE_CHECK, p.ok)
            };
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_start()
                .child(icon(glyph, 14., ink).mt(2.).a11y_hidden())
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .child(
                            row()
                                .w_full()
                                .min_w(0.)
                                .gap(S8)
                                .child(
                                    words(run.when, 13., 18., REGULAR, p.ink)
                                        .grow(1.)
                                        .min_w(0.)
                                        .shrink()
                                        .truncate(),
                                )
                                .children(
                                    run.size.map(|size| {
                                        words(size, 12., 18., REGULAR, p.ink_3).nowrap()
                                    }),
                                ),
                        )
                        .children(run.reason.map(|reason| {
                            let ink = if run.failed { p.danger } else { p.ink_3 };
                            words(reason, 12., 16., REGULAR, ink)
                                .w_full()
                                .min_w(0.)
                                .wrap()
                        })),
                )
        }))
}
