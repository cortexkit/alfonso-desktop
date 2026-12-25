//! Draws the update dialog's pages with the setup sheet's rows, bars and
//! prompt box.

use alfonso_core::panes::setup as setup_rules;
use alfonso_core::panes::update::{self as rules, Act, Page};
use alfonso_core::setup::PlanPart;
use alfonso_core::setup::upgrade::{NeedsApproval, Preview};
use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, row, text};

use super::{BACKUP, Opened, backup_ticked, key_of, open_settings, settings_key};
use crate::dialog::setup::draw::{part_row, part_row_saying, prompt, words};
use crate::dialog::{Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    BODY, CODE, FOLDER_COMPUTER, RADIUS_CHIP, S2, S4, S8, S10, S12, S16, TOOL_TITLE,
};
use crate::ui::{MEDIUM, REGULAR, icon, pressable};

const WIDTH: f32 = 560.;
/// The list of parts, which scrolls by itself once the window is too low
/// for all of them, so that the lines around it stay in sight.
pub(super) const PARTS: &str = "update-parts";
/// The most of the window's height the list takes.
const PARTS_SHARE: f32 = 0.45;
const TEXT: f32 = 13.;
/// The group of the parts that stay as they are.
pub(super) const STAYS: &str = "update-stays";

/// The key of part `at`'s row.
pub(super) fn part_key(at: usize) -> String {
    format!("update-part-{at}")
}

fn line(p: &Palette, value: &str) -> El {
    words(value, TEXT, REGULAR, p.ink_2)
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let read = &*s.data.update;
    let run = read.run.as_ref();
    let page = rules::page(&read.plan, run);
    let ticked = backup_ticked(s, s.id());
    let title = rules::title(&page);
    let mut foot = Foot::new([]);
    let buttons = rules::buttons(&page, run, ticked);
    let has_log_button = buttons.iter().any(|button| button.act == Act::OpenLog);
    foot.cancel = buttons
        .iter()
        .any(|button| button.act == Act::Close && button.label == rules::CANCEL);
    // On these pages Return presses the main button (`super::key`).
    if matches!(page, Page::Review { .. } | Page::CutOff(_)) {
        let main = buttons.last().map(|button| button.label);
        foot.hints = main
            .map(|label| (&["Return"][..], label))
            .into_iter()
            .collect();
    }
    if matches!(page, Page::Running) {
        foot.note = Some(rules::GOES_ON.into());
        foot.note_wraps = true;
    }
    foot.actions = buttons
        .into_iter()
        .map(|button| action(s, button))
        .collect();
    let mut body = body(s, &page, window[1] * PARTS_SHARE);
    if has_log_button && let Some(failure) = opened.open_failure.failure() {
        body.push(crate::ui::open_failure::draw(
            s,
            failure,
            "update-open-failure",
            0,
        ));
    }
    // A plan's own page puts the group right under its list of parts.
    if !matches!(page, Page::Review { .. }) {
        body.extend(stays(p, rules::stays(&page, run)));
    }
    Frame {
        width: WIDTH,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, title),
        body: if body.is_empty() {
            col()
        } else {
            col()
                .w_full()
                .min_w(0.)
                .padding(S16)
                .gap(S12)
                .children(body)
        },
        foot,
    }
}

fn action(s: &InWindow, button: rules::Button) -> FootAction {
    let weight = if button.main {
        Weight::Primary
    } else {
        Weight::Plain
    };
    let act = button.act;
    foot_action(s, key_of(&act), button.label, weight).bind(move |control| {
        pressable(control.focusable(true), move |s: &mut App, tx: &mut Tx| {
            super::act(s, act.clone(), tx);
        })
    })
}

fn body(s: &InWindow, page: &Page<'_>, height: f32) -> Vec<El> {
    let p = &s.palette;
    let run = s.data.update.run.as_ref();
    match page {
        Page::Reading => vec![line(p, rules::READING).role("status")],
        Page::CantPlan(why) | Page::Failed(why) => vec![line(p, why)],
        Page::CutOff(last) => rules::cut_off_lines(last)
            .iter()
            .map(|value| line(p, value))
            .collect(),
        Page::TooOld => vec![line(p, rules::TOO_OLD), command(p)],
        Page::UpToDate => vec![line(
            p,
            alfonso_core::panes::settings::updates::COMPUTER_CURRENT,
        )],
        Page::Review { plan, note } => review(s, plan, *note, height),
        // The group of the parts that wait says all there is to say.
        Page::AllStay(_) => Vec::new(),
        Page::Running => run.map_or_else(Vec::new, |run| {
            let state = &run.state;
            let rows = state
                .parts
                .iter()
                .map(|part| part_row(p, part, setup_rules::under_way(state)));
            // A prompt's box says what happens now, before the first stage.
            let waits = state.prompt.is_some() && state.phase.is_none();
            (!waits)
                .then(|| line(p, rules::stage(state)).role("status"))
                .into_iter()
                .chain(
                    state
                        .prompt
                        .as_deref()
                        .map(|sentence| prompt(p, sentence, rules::PROMPT_NOTE)),
                )
                .chain(list(rows, height))
                .chain(notices(p, state))
                .collect()
        }),
        Page::OutOfSight => vec![line(p, rules::LOST_SIGHT)],
        Page::Updated | Page::Partly => run.map_or_else(Vec::new, |run| {
            let rows = run
                .end_rows()
                .into_iter()
                .map(|part| part_row_saying(p, part, &rules::end_line(part).unwrap_or_default()));
            list(rows, height)
                .into_iter()
                .chain(notices(p, &run.state))
                .collect()
        }),
        Page::NothingChanged { up_to_date } => {
            if *up_to_date {
                vec![line(p, rules::EVERYTHING_CURRENT)]
            } else {
                run.map_or_else(Vec::new, |run| {
                    rules::unchanged_lines(run)
                        .iter()
                        .map(|text| line(p, text))
                        .collect()
                })
            }
        }
        Page::Unseen => vec![line(p, rules::UNSEEN_NOTE)],
    }
}

/// `ck`'s notices, which stay in sight whatever the page shows.
fn notices(p: &Palette, state: &alfonso_core::setup::state::SetupState) -> Vec<El> {
    state.notices.iter().map(|notice| line(p, notice)).collect()
}

/// The parts in one framed list, or nothing when there are none.
fn list(rows: impl Iterator<Item = El>, height: f32) -> Option<El> {
    let rows: Vec<_> = rows
        .enumerate()
        .map(|(at, row)| row.px(0.).key(part_key(at)))
        .collect();
    (!rows.is_empty()).then(|| {
        col()
            .key(PARTS)
            .role("list")
            .w_full()
            .min_w(0.)
            .max_h(height)
            .scroll(ScrollSpec::default())
            .children(rows)
    })
}

/// The command for a `ck` too old for this dialog, written as code.
fn command(p: &Palette) -> El {
    let [before, after] = rules::TOO_OLD_NOTE;
    let plain = |value: &str| text(value.trim()).font(BODY).color(p.ink_2);
    row()
        .label(format!("{before}{}{after}", rules::TOO_OLD_COMMAND))
        .role("note")
        .gap(S4)
        .center_y()
        .child(plain(before).a11y_hidden())
        .child(
            row()
                .px(S4)
                .radius(RADIUS_CHIP)
                .fill(p.sheet_3)
                .a11y_hidden()
                .child(text(rules::TOO_OLD_COMMAND).font(CODE).color(p.ink)),
        )
        .child(plain(after).a11y_hidden())
}

fn review(s: &InWindow, plan: &Preview, note: Option<&str>, height: f32) -> Vec<El> {
    let p = &s.palette;
    note.map(|note| notice(p, note))
        .into_iter()
        .chain(plan.note.as_deref().map(|note| line(p, note)))
        .chain(list(
            rules::updated_parts(plan)
                .into_iter()
                .map(|part| plan_row(p, part)),
            height,
        ))
        .chain(stays(p, &plan.needs_approval))
        .chain(rules::review_lines(plan).iter().map(|value| line(p, value)))
        .chain([backup(s, plan)])
        .collect()
}

/// The parts an update leaves as they are until the person approves their
/// new file: the service's sentence for each, and the way to its settings.
/// It is no failure, so nothing here is red.
fn stays(p: &Palette, parts: &[NeedsApproval]) -> Option<El> {
    (!parts.is_empty()).then(|| {
        col()
            .key(STAYS)
            .role("group")
            .label(rules::STAYS)
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(
                text(rules::STAYS)
                    .font(FOLDER_COMPUTER)
                    .color(p.ink_3)
                    .role("heading")
                    .label(rules::STAYS),
            )
            .children(parts.iter().map(|part| {
                let module = part.module_id.clone();
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .items_start()
                    .child(
                        text(part.name.clone())
                            .font(TOOL_TITLE)
                            .color(p.ink)
                            .min_w(0.)
                            .wrap_anywhere(),
                    )
                    .child(line(p, &part.sentence))
                    .child(pressable(
                        text(rules::OPEN_SETTINGS)
                            .font(BODY)
                            .color(p.link_ink)
                            .key(settings_key(&part.module_id))
                            .role("link")
                            .label(format!("{}: {}", rules::OPEN_SETTINGS, part.name))
                            .focusable(true)
                            .cursor(Cursor::Pointer),
                        move |s: &mut App, tx: &mut Tx| open_settings(s, module.clone(), tx),
                    ))
            }))
    })
}

fn notice(p: &Palette, value: &str) -> El {
    row()
        .role("status")
        .label(value.to_owned())
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            el().pt(S2)
                .child(icon(&icons::CIRCLE_ALERT, 15., p.warn))
                .a11y_hidden(),
        )
        .child(
            words(value, TEXT, MEDIUM, p.ink)
                .grow(1.)
                .shrink()
                .a11y_hidden(),
        )
}

/// "CortexKit service 0.25.12 → 0.26.0", the name giving way first.
fn plan_row(p: &Palette, part: &PlanPart) -> El {
    let versions = rules::versions(part);
    row()
        .role("listitem")
        .label(format!("{}. {versions}", part.name))
        .w_full()
        .min_w(0.)
        .py(S4)
        .gap(S8)
        .child(
            text(part.name.clone())
                .font(TOOL_TITLE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(
            text(versions)
                .font(BODY)
                .color(p.ink_3)
                .max_w(WIDTH * 0.7)
                .min_w(0.)
                .truncate()
                .a11y_hidden(),
        )
}

/// The backup's box and its line. Without room for a backup the box is off
/// and takes no press.
fn backup(s: &InWindow, plan: &Preview) -> El {
    let p = &s.palette;
    let possible = plan.backup.possible;
    let ticked = possible && backup_ticked(s, s.id());
    let ink: Color = if possible { p.ink } else { p.ink_3 };
    let square = row()
        .size(16., 16.)
        .center()
        .radius(RADIUS_CHIP)
        .a11y_hidden();
    let square = if ticked {
        square
            .fill(p.picked_mark)
            .child(icon(&icons::CHECK, 12., p.sheet))
    } else {
        square
            .fill(if possible { p.sheet } else { p.sheet_3 })
            .border(1.5, p.control_rule)
            .border_layout()
    };
    let value = rules::backup_line(plan);
    let control = row()
        .key(BACKUP)
        .role("checkbox")
        .label(value.clone())
        .checked(ticked)
        .focusable(possible)
        .disabled(!possible)
        .keyboard_focus_only()
        .cursor(if possible {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(el().pt(1.).child(square))
        .child(
            words(&value, TEXT, REGULAR, ink)
                .grow(1.)
                .shrink()
                .a11y_hidden(),
        );
    if possible {
        pressable(control, super::toggle_backup)
    } else {
        control
    }
}
