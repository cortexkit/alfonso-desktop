//! The review of turning settings protection on or off for this computer, over
//! Settings. Turning it on shows exceptions to what Setup installs. The
//! complete list stays open if the service could not compare this computer.
//! Turning it off lists what changes by that.
//! A press authorizes only the plan shown in the review
//! (`source::settings_approval::press`).

use alfonso_core::phrases::Sentences as _;
use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::panes::computer_check;
use alfonso_core::panes::settings::approval::{
    self as rules, ApprovedGroup, ApprovedProgram, ApprovedSetting, ReviewBody, ReviewView,
    SetupDifference, SignerLine,
};
use alfonso_core::wire::settings::approval::Turn;
use rune::{Color, Cursor, El, GrowthSpec, Key, KeyEvent, Tx, col, el, row, text};

use super::{Edge, approval_page, file_change, frame};
use crate::dialog::{
    BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint, Weight, foot_action,
};
use crate::icons;
use crate::palette::Palette;
use crate::source::settings_approval as source;
use crate::state::{App, InWindow, Which};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, CODE, LABEL, PICKER_VALUE, S2, S4, S6, S8, S12, S16, SETTINGS_DIALOG_WIDTH, TEXT, TITLE,
};

/// Turn on, or Turn off.
pub(crate) const PRESS: &str = "settings-approval-press";
pub(crate) const CANCEL: &str = "settings-approval-cancel";
pub(crate) const TRY_AGAIN: &str = "settings-approval-read-again";
pub(crate) const LIST: &str = "settings-approval-toggle-list";
/// The line in the foot while the press waits for the computer's check.
pub(crate) const WAITING: &str = "settings-approval-waiting";
/// The line over a list that was read again.
pub(crate) const NOTICE: &str = "settings-approval-notice";
/// The line saying how the last press went.
pub(crate) const TROUBLE: &str = "settings-approval-trouble";

/// The room at each side of the body.
const GUTTER: f32 = 18.;
/// From this many rows on, only those near sight are built.
const VIRTUAL_AT: usize = 60;
const LINE_ESTIMATE: f32 = 44.;

/// Command and Return on macOS, Control and Enter elsewhere, press the
/// review's button from anywhere in it.
const PRESS_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &["\u{2318}", "Return"]
} else {
    &["Ctrl", "Enter"]
};

/// Opens Settings, on the page it shows last, with the review of turning
/// approval on over it, as the title bar's Approvals list's row does. The
/// notice on that page then still has its "Not now".
pub(crate) fn open_in_settings(s: &mut App, tx: &mut Tx) {
    let page = super::shown_page(s, tx.window_key()).clone();
    super::open(s, page, tx);
    let window = s.windows.id_of(tx.window_key());
    let opener = if approval_page::shown(s, window) {
        approval_page::SWITCH
    } else {
        approval_page::INVITE_REVIEW
    };
    open_from(s, Turn::On, opener, tx);
}

/// Opens the review of turning approval `turn` over the window. The button
/// `opener` has the keyboard again once the review closes.
pub(super) fn open_from(s: &mut App, turn: Turn, opener: &str, tx: &mut Tx) {
    let window = tx.window_key();
    // A window a script drives asks the service for no plan either.
    if s.windows.get(window).dialog.is_some()
        || s.windows.get(window).gate.looks_only()
        || !source::open_review(s, turn)
    {
        return;
    }
    s.open_dialog(window, Dialog::SettingsApproval(opener.to_owned()));
    // Return is then Cancel, until the person moves on to Turn off.
    let first = match turn {
        Turn::On => crate::dialog::SURFACE,
        Turn::Off => CANCEL,
    };
    crate::ui::focus(tx, first);
    tx.instant();
}

/// What has the keyboard once the review closes: the button it was opened
/// from, or the pane when that button went with the notice it stood on.
pub(crate) fn return_focus(s: &App, which: impl Which, opener: &str) -> String {
    match super::settings_pane(s, which) {
        Some(pane) if opener == approval_page::INVITE_REVIEW && !approval_page::invites(s) => {
            crate::holder::pane_key(pane)
        }
        _ => opener.to_owned(),
    }
}

fn view(s: &App) -> Option<ReviewView> {
    s.data
        .settings_approval
        .page
        .view(&s.data.settings, &s.data.module_names, &|project| {
            super::project_name(s, project)
        })
}

pub(crate) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(
        s.windows.get(tx.window_key()).dialog.as_ref(),
        Some(Dialog::SettingsApproval(_))
    ) || ev.key != Key::Enter
        || !ev.mods.cmd
        || ev.mods.alt
        || ev.mods.shift
    {
        return false;
    }
    if !tx.key_repeat() {
        source::press(s, PRESS, tx);
    }
    true
}

fn words(value: impl Into<String>, ink: Color) -> El {
    text(value.into())
        .font(BODY)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

pub(crate) fn draw(s: &InWindow, width_for: impl FnOnce(f32) -> f32) -> Frame {
    let p = &s.palette;
    let view = view(s);
    let title = view
        .as_ref()
        .map_or(rules::TITLE, |view| rules::review_title(view.turn));
    let mut head = Head::new(s, title);
    head.fill = Some(p.raised);
    let (body, foot) = match &view {
        Some(view) => (
            body(s, view, width_for(SETTINGS_DIALOG_WIDTH)),
            foot(s, view),
        ),
        None => {
            // The review just ended; the window's poll closes the dialog.
            let mut foot = Foot::new([]);
            foot.fill = Some(p.raised);
            (el(), foot)
        }
    };
    Frame {
        width: SETTINGS_DIALOG_WIDTH,
        label: title.to_owned(),
        ground: Ground::Flat(p.paper),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

fn body(s: &InWindow, view: &ReviewView, width: f32) -> El {
    let p = &s.palette;
    let column = col()
        .key("settings-approval-body")
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .py(S16)
        .gap(S12)
        .children(
            view.notice
                .map(|notice| marked(NOTICE, notice, p.ask_ink, p.ink)),
        )
        .children(view.trouble.as_ref().map(|trouble| {
            let ink = if trouble.fault { p.danger } else { p.ink };
            let mark = if trouble.fault { p.danger } else { p.ink_3 };
            marked(TROUBLE, &trouble.words, mark, ink)
        }));
    match &view.body {
        ReviewBody::Reading => column.child(words(rules::READING, p.ink_3).role("status")),
        ReviewBody::Says(why) => column.child(words(why, p.ink_2)),
        ReviewBody::Unreadable(files) => column
            .child(words(rules::unreadable_heading(view.turn), p.ink))
            .children(files.iter().map(|file| {
                // Selectable, so the person can copy the path and look.
                words(file, p.ink_2).selectable(!s.window().gate.looks_only())
            })),
        ReviewBody::Approves {
            level,
            expanded,
            differences,
            settings,
            defaults,
            releases,
            programs,
        } => column
            .child(words(rules::review_about(view.turn), p.ink_2))
            .children(level.as_deref().map(|line| words(line, p.ink)))
            .child(approves(
                s,
                *expanded,
                differences,
                [settings, defaults],
                releases.as_deref(),
                programs,
            )),
        ReviewBody::Changes(groups) => {
            let column = column.child(words(rules::review_about(view.turn), p.ink_2));
            if groups.is_empty() {
                column.child(words(rules::NO_CHANGES, p.ink_2))
            } else {
                column.child(heading(rules::CHANGES_HEADING, p)).children(
                    groups
                        .iter()
                        .map(|group| file_change::plan_card(s, group, width - 2. * GUTTER)),
                )
            }
        }
    }
}

/// A line after a small mark, over the list.
pub(in crate::panes) fn marked(key: &'static str, value: &str, mark: Color, ink: Color) -> El {
    row()
        .key(key)
        .role("status")
        .label(value.to_owned())
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(icon(&icons::CIRCLE_ALERT, 14., mark).mt(S2).a11y_hidden())
        .child(words(value, ink).grow(1.).shrink().a11y_hidden())
}

fn heading(value: &str, p: &Palette) -> El {
    text(value.to_owned())
        .font(TITLE)
        .color(p.ink)
        .role("heading")
        .label(value)
        .min_w(0.)
        .wrap_anywhere()
}

/// One row of what counts as approved.
#[derive(Clone)]
enum Line {
    Heading(&'static str),
    None(&'static str),
    Difference {
        at: usize,
        message: String,
        path: Option<String>,
        edge: Edge,
    },
    Module {
        group: ApprovedGroup,
        /// Whether its settings at their defaults follow.
        defaults: bool,
    },
    Setting {
        module: String,
        setting: ApprovedSetting,
        edge: Edge,
    },
    Releases {
        words: String,
        edge: Edge,
    },
    Program {
        program: ApprovedProgram,
        edge: Edge,
    },
}

impl Line {
    fn key(&self) -> String {
        match self {
            Self::Heading(words) | Self::None(words) => format!("settings-approval-line-{words}"),
            Self::Difference { at, .. } => format!("settings-approval-difference-{at}"),
            Self::Module { group, defaults } => {
                let part = if *defaults { "defaults" } else { "module" };
                format!("settings-approval-{part}-{}", group.module_id)
            }
            Self::Setting {
                module, setting, ..
            } => format!(
                "settings-approval-setting-{module}-{}-{}",
                setting.path,
                setting.place.as_deref().unwrap_or_default()
            ),
            Self::Releases { .. } => "settings-approval-releases".to_owned(),
            Self::Program { program, .. } => {
                // A module can have several programs, told apart by their paths.
                format!(
                    "settings-approval-program-{}-{}",
                    program.module_id,
                    program.path.as_deref().unwrap_or_default()
                )
            }
        }
    }
}

fn disclosure(p: &Palette, expanded: bool) -> El {
    let title = if expanded {
        rules::HIDE_ALL
    } else {
        rules::SHOW_ALL
    };
    let chevron = if expanded {
        &icons::CHEVRON_UP
    } else {
        &icons::CHEVRON_DOWN
    };
    let button = row()
        .key(LIST)
        .role("button")
        .label(title)
        .expanded(expanded)
        .focusable(true)
        .tab_index(BODY_TAB)
        .cursor(Cursor::Pointer)
        .min_h(28.)
        .min_w(0.)
        .center_y()
        .gap(S6)
        .child(icon(chevron, 14., p.ink_2).a11y_hidden())
        .child(words(title, p.ink).a11y_hidden());
    crate::ui::pressable(button, |s: &mut App, tx: &mut Tx| {
        if !tx.key_repeat()
            && matches!(
                s.windows.get(tx.window_key()).dialog.as_ref(),
                Some(Dialog::SettingsApproval(_))
            )
        {
            crate::shown::Shown::apply(&mut s.data.settings_approval, |inbox| {
                inbox.page.toggle_list()
            });
        }
    })
}

fn approves(
    s: &App,
    expanded: Option<bool>,
    differences: &[SetupDifference],
    [settings, defaults]: [&[ApprovedGroup]; 2],
    releases: Option<&str>,
    programs: &[ApprovedProgram],
) -> El {
    let mut lines = Vec::new();
    let mut body = col().w_full().min_w(0.).gap(S12);
    let routine = differences.iter().filter(|row| row.routine).count();
    let visible = if expanded == Some(false) {
        differences.len() - routine
    } else {
        differences.len()
    };
    if visible != 0 {
        let home = dirs::home_dir();
        lines.push(Line::Heading(rules::DIFFERENCES_HEADING));
        lines.extend(
            differences
                .iter()
                .enumerate()
                .filter(|(_, row)| expanded != Some(false) || !row.routine)
                .enumerate()
                .map(|(index, (at, difference))| Line::Difference {
                    at,
                    message: difference.message.clone(),
                    path: difference.file.as_deref().map(|path| {
                        alfonso_core::panes::folder::shown_path(
                            path,
                            home.as_deref().and_then(std::path::Path::to_str),
                        )
                    }),
                    edge: Edge::at(index, visible),
                }),
        );
    }
    if let Some(open) = expanded {
        if !lines.is_empty() {
            body = body.child(line_list(
                s,
                "settings-approval-exceptions",
                std::mem::take(&mut lines),
            ));
        } else if !open && routine == 0 {
            body = body.child(words(rules::NO_DIFFERENCES, s.palette.ink));
        }
        if !open && routine != 0 {
            body = body.child(words(rules::routine_count(routine), s.palette.ink_2));
        }
        body = body.child(disclosure(&s.palette, open));
        if !open {
            return body;
        }
    }
    lines.push(Line::Heading(rules::SETTINGS_HEADING));
    if settings.is_empty() {
        lines.push(Line::None(rules::NO_SETTINGS));
    }
    let listed = |lines: &mut Vec<Line>, groups: &[ApprovedGroup], defaults| {
        for group in groups {
            lines.push(Line::Module {
                group: ApprovedGroup {
                    rows: Vec::new(),
                    ..group.clone()
                },
                defaults,
            });
            let n = group.rows.len();
            let rows = group.rows.iter().enumerate();
            lines.extend(rows.map(|(at, setting)| Line::Setting {
                module: group.module_id.clone(),
                setting: setting.clone(),
                edge: Edge::at(at, n),
            }));
        }
    };
    listed(&mut lines, settings, false);
    let before = usize::from(releases.is_some());
    let n = before + programs.len();
    if n > 0 {
        lines.push(Line::Heading(rules::PROGRAMS_HEADING));
        lines.extend(releases.map(|words| Line::Releases {
            words: words.to_owned(),
            edge: Edge::at(0, n),
        }));
        lines.extend(
            programs
                .iter()
                .enumerate()
                .map(|(at, program)| Line::Program {
                    program: program.clone(),
                    edge: Edge::at(before + at, n),
                }),
        );
    }
    if !defaults.is_empty() {
        lines.push(Line::Heading(rules::DEFAULTS_HEADING));
        lines.push(Line::None(rules::DEFAULTS_ABOUT));
        listed(&mut lines, defaults, true);
    }
    body.child(line_list(s, "settings-approval-list", lines))
}

fn line_list(s: &App, key: &'static str, lines: Vec<Line>) -> El {
    let list = col().key(key).w_full().min_w(0.);
    let first = |at: usize| at == 0;
    if lines.len() < VIRTUAL_AT {
        return list.children(
            lines
                .iter()
                .enumerate()
                .map(|(at, line)| draw_line(&s.palette, line, first(at)).key(line.key())),
        );
    }
    let lines = Rc::new(lines);
    let keys = lines.clone();
    list.growth(GrowthSpec::default()).virtual_rows(
        lines.len(),
        LINE_ESTIMATE,
        move |_: &App, at| Cow::Owned(keys[at].key()),
        move |s: &App, at| draw_line(&s.palette, &lines[at], first(at)),
    )
}

fn draw_line(p: &Palette, line: &Line, first: bool) -> El {
    let block = col().w_full().min_w(0.);
    match line {
        Line::Heading(value) => block
            .pt(if first { S4 } else { S16 })
            .pb(S4)
            .child(heading(value, p)),
        Line::None(value) => block.child(words(*value, p.ink_2)),
        Line::Difference {
            at,
            message,
            path,
            edge,
        } => frame(difference_row(p, *at, message, path.as_deref()), *edge, p),
        Line::Module { group, .. } => block
            .pt(S8)
            .pb(S6)
            .child(named(p, &group.name, &group.icon)),
        Line::Setting { setting, edge, .. } => frame(setting_row(p, setting), *edge, p),
        Line::Releases { words: value, edge } => {
            frame(words(value, p.ink).px(S12).py(S8), *edge, p)
        }
        Line::Program { program, edge } => frame(
            col()
                .w_full()
                .min_w(0.)
                .gap(S2)
                .px(S12)
                .py(S8)
                .child(named(p, &program.name, &program.icon))
                .children(program.path.as_deref().map(|path| words(path, p.ink_3)))
                .children(program.signer.as_ref().map(|signer| signed(p, signer))),
            *edge,
            p,
        ),
    }
}

fn difference_row(p: &Palette, at: usize, message: &str, path: Option<&str>) -> El {
    col()
        .role("listitem")
        .label(path.map_or_else(|| message.to_owned(), |path| format!("{message} {path}")))
        .w_full()
        .min_w(0.)
        .gap(S2)
        .px(S12)
        .py(S8)
        .child(
            words(message, p.ink)
                .key(format!("setup-difference-message-{at}"))
                .a11y_hidden(),
        )
        .children(path.map(|path| {
            words(path, p.ink_3)
                .font(TEXT)
                .key(format!("setup-difference-path-{at}"))
                .a11y_hidden()
        }))
}

/// Who signed a program file. A signature of another file is a warning.
fn signed(p: &Palette, signer: &SignerLine) -> El {
    if !signer.warns {
        return words(signer.words.as_str(), p.ink_3);
    }
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(
            icon(&icons::TRIANGLE_ALERT, 13., p.danger)
                .mt(S2)
                .a11y_hidden(),
        )
        .child(words(signer.words.as_str(), p.danger).grow(1.).shrink())
}

fn named(p: &Palette, name: &str, glyph: &Option<String>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(icon(icons::module_icon(glyph.as_deref()), 14., p.ink_2).a11y_hidden())
        .child(
            text(name.to_owned())
                .font(LABEL)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A setting and the value that counts as approved, which wraps rather than
/// cut: the person approves exactly what stands here.
fn setting_row(p: &Palette, setting: &ApprovedSetting) -> El {
    let place = setting.place.as_deref();
    row()
        .role("group")
        .label(
            [setting.label.as_str(), setting.value.as_str()]
                .into_iter()
                .chain(place)
                .collect::<Vec<_>>()
                .sentences(),
        )
        .w_full()
        .min_w(0.)
        .gap(S16)
        .px(S12)
        .py(S8)
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    text(setting.label.clone())
                        .font(BODY)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .children(place.map(|place| words(place, p.ink_3))),
        )
        .child(
            col()
                .min_w(0.)
                .max_w(SETTINGS_DIALOG_WIDTH * 0.5)
                .shrink()
                .child(
                    text(setting.value.clone())
                        .font(if setting.code { CODE } else { PICKER_VALUE })
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        )
}

fn foot(s: &App, view: &ReviewView) -> Foot {
    let p = &s.palette;
    let label = rules::press_label(view.turn);
    let hints: Vec<Hint> = view
        .operation
        .is_some()
        .then_some((PRESS_KEYS, label))
        .into_iter()
        .collect();
    let mut foot = Foot::new(hints);
    foot.fill = Some(p.raised);
    foot.cancel = true;
    if cfg!(target_os = "linux") && (view.waiting || view.operation.is_some()) {
        foot.over = Some(checking_line(s, WAITING, view.waiting));
    } else if view.waiting {
        let waits = computer_check::WAITING;
        let words = rune::text::measure(waits, &[], TEXT, None).0.ceil();
        // The mark and the room after it.
        let width = (words + 14. + S6).min(220.);
        foot.actions.push(FootAction::fixed(
            row()
                .key(WAITING)
                .role("status")
                .label(waits)
                .w(width)
                .min_w(0.)
                .gap(S6)
                .center_y()
                .child(icon(&icons::LOADER_CIRCLE, 14., p.ink_3).a11y_hidden())
                .child(
                    text(waits)
                        .font(TEXT)
                        .color(p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                ),
            width,
        ));
    }
    foot.actions.push(
        foot_action(s, CANCEL, rules::CANCEL, Weight::Plain).bind(|control| {
            crate::ui::pressable(
                control
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .tab_index(BODY_TAB),
                crate::dialog::close_pressed,
            )
        }),
    );
    if view.again {
        foot.actions.push(
            foot_action(s, TRY_AGAIN, rules::TRY_AGAIN, Weight::Primary).bind(|control| {
                crate::ui::pressable(
                    control
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .tab_index(BODY_TAB),
                    |s: &mut App, tx: &mut Tx| {
                        source::try_again(s);
                        // The button goes while the list is read.
                        crate::ui::focus(tx, crate::dialog::SURFACE);
                    },
                )
            }),
        );
        return foot;
    }
    // Where nothing can be turned on or off there is no button for it; one
    // that waits for its list or its answer keeps its place.
    let enabled = view.operation.is_some();
    // Turning it off takes a protection away, so nothing leads the eye there.
    let weight = match view.turn {
        Turn::Off => Weight::Plain,
        Turn::On if enabled => Weight::Primary,
        Turn::On => Weight::Preparing,
    };
    if enabled {
        foot.actions.push(file_change::verify_mark(p));
    }
    foot.actions
        .push(foot_action(s, PRESS, label, weight).bind(move |control| {
            let control = control
                .label(file_change::with_check(label))
                .focusable(enabled)
                .disabled(!enabled)
                .tab_index(BODY_TAB)
                .opacity(if enabled || weight != Weight::Plain {
                    1.
                } else {
                    0.5
                });
            if enabled {
                crate::ui::pressable(
                    control.cursor(Cursor::Pointer),
                    |s: &mut App, tx: &mut Tx| source::press(s, PRESS, tx),
                )
            } else {
                control
            }
        }));
    foot
}

/// Keep room across the footer, not beside the buttons where the Linux
/// direction would be cut short or push the commands out of sight.
pub(super) fn checking_line(s: &App, key: &'static str, waiting: bool) -> El {
    let text = text(computer_check::WAITING)
        .font(TEXT)
        .color(s.palette.ink_3)
        .min_w(0.)
        .w_full()
        .wrap_anywhere();
    if waiting {
        text.key(key).role("status").label(computer_check::WAITING)
    } else {
        text.opacity(0.).a11y_hidden()
    }
}
