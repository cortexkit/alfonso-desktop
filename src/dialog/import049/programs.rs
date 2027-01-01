//! The programs the chats run in, in the import sheet: the line over the
//! chats when theirs keeps them out, Review's line when Import installs one
//! first, and the run page while it does. The rules and words are
//! `alfonso_core::panes::import049::programs`'s.
//!
//! One press on Import passes the input gate for the installations and the
//! import together. The sheet then installs one program after the other and
//! starts the import once each is ready ([`step`]). It does so only while it
//! is open: closing it leaves an installation going on in the service, and
//! the import waits for another press.

use std::borrow::Cow;

use alfonso_core::panes::import049::launch::Launch;
use alfonso_core::panes::import049::no_model;
use alfonso_core::panes::import049::programs::{self as rules, Installs, Next};
use alfonso_core::panes::import049::run::{Button, Line};
use alfonso_core::panes::import049::{self as sheet_rules, Stage};
use alfonso_core::wire::harness_programs::Write;
use alfonso_core::wire::mc_import::Scan;
use rune::{El, Tx, col, row, text};

use super::{
    BACK, CLOSE, IMPORT, Launching, Opened, draw, opened, opened_mut, row_button_key, source,
};
use crate::dialog::{Foot, Weight};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{BODY, S2, S8, S12, S16, S24, TEXT, TOOL_TITLE};

/// The size of a line's mark.
const MARK: f32 = 16.;

/// A press on Import that installs the programs its chats run in first.
pub(crate) struct Preparing {
    pub launch: Launch,
    pub installs: Installs,
}

/// The key of the line that says why the chats of `program` can't come.
pub(crate) fn kept_out_key(program: &str) -> String {
    format!("import049-kept-out-{program}")
}

/// The key of Review's line about `program`.
pub(crate) fn need_key(program: &str) -> String {
    format!("import049-need-{program}")
}

fn read(s: &App) -> Option<&Scan> {
    s.data.import049.scan.as_ref()?.as_ref().ok()
}

/// The programs that keep chats of the scan out.
pub(super) fn kept_out(s: &App, opened: &Opened) -> Vec<&'static str> {
    read(s).map_or_else(Vec::new, |scan| {
        rules::kept_out(scan, &s.data.harness_programs.programs, &opened.missing)
    })
}

/// The scan, where a chat whose program keeps it out is one that can't come.
pub(super) fn left<'a>(s: &'a App, opened: &Opened) -> Option<Cow<'a, Scan>> {
    Some(rules::without(read(s)?, &kept_out(s, opened)))
}

/// The same with each chat in the folder of the project it goes into. One that
/// waits for the person to say so can't come before.
pub(super) fn scan<'a>(s: &'a App, opened: &Opened) -> Option<Cow<'a, Scan>> {
    let places = super::places::of(s, opened);
    Some(places.placed(places.marked(left(s, opened)?)))
}

/// What the app knows of the programs, for the rules of a project's page.
pub(super) fn stands<'a>(s: &'a App, opened: &'a Opened) -> rules::Stands<'a> {
    rules::Stands {
        programs: &s.data.harness_programs.programs,
        missing: &opened.missing,
        fresh: &s.data.import049.fresh,
        routing: s
            .data
            .module_names
            .running_version(alfonso_core::wire::Op::RoutingSettingsPage.module()),
    }
}

/// Whether the sheet shows how a program stands now, and whether that is on
/// Review or after it, which asks for a status read of its own. A project's
/// page shows it where a Fonso finds no model.
pub(crate) fn in_sight(s: &App, opened: &Opened) -> Option<bool> {
    match opened.stage {
        _ if opened.preparing.is_some() => Some(true),
        Stage::Found | Stage::Chats => read(s).is_some_and(rules::any_needed).then_some(false),
        Stage::Review => {
            (!rules::needed(&opened.setup).is_empty() || !opened.taken.is_empty()).then_some(true)
        }
        Stage::Project(at) => opened.setup.projects.get(at).and_then(|project| {
            no_model::unmet(project, &s.data.import049.models)
                .into_iter()
                .any(|harness| rules::program_of(harness).is_some())
                .then_some(false)
        }),
        Stage::Import => None,
    }
}

/// Takes the chats whose program keeps them out off Review, which then says
/// so. They were picked before anyone knew. A project left without a chat
/// stays for its memories and notes where the chats' page has those ticked.
pub(super) fn settle(s: &mut App, which: WindowId) -> bool {
    let Some(sheet) = opened(s, which).filter(|sheet| sheet.stage == Stage::Review) else {
        return false;
    };
    let programs = &s.data.harness_programs.programs;
    let out: Vec<_> = rules::needed(&sheet.setup)
        .into_iter()
        .filter(|program| rules::keeps_out(program, programs, &sheet.missing))
        .collect();
    if out.is_empty() {
        return false;
    }
    let alone: Vec<_> = scan(s, sheet).map_or_else(Vec::new, |scan| {
        let known = super::known(s);
        super::groups(s, sheet, &scan, &known)
            .iter()
            .filter(|group| group.alone(&sheet.picks))
            .map(|group| group.key.clone())
            .collect()
    });
    let sheet = opened_mut(s, which).expect("the sheet on Review");
    let gone = sheet.setup.leave_out(
        |chat| rules::program_of(&chat.harness).is_some_and(|program| out.contains(&program)),
        |project| alone.contains(project),
    );
    for chat in gone {
        sheet.names.remove(&chat);
    }
    sheet.taken.extend(out);
    true
}

/// Does what the installations before the import need next: asks for the
/// next program, or starts the import once each is ready. True when the
/// window draws something new.
pub(super) fn step(s: &mut App, which: WindowId) -> bool {
    let Some(held) = opened(s, which).and_then(|sheet| sheet.preparing.as_ref()) else {
        return false;
    };
    // A window that a script drives, or that is drawn for a picture, never
    // installs or imports anything.
    if s.windows.get(which).gate.looks_only() {
        return false;
    }
    let mut installs = held.installs.clone();
    let next = installs.next(&s.data.harness_programs.programs);
    let changed = installs != held.installs;
    if changed && let Some(preparing) = opened_mut(s, which).and_then(|one| one.preparing.as_mut())
    {
        preparing.installs = installs;
    }
    match next {
        Next::Wait | Next::Stopped => changed,
        Next::Send(program) => {
            crate::source::harness_programs::send(s, Write::Install, program);
            true
        }
        Next::Import => {
            let sheet = opened_mut(s, which).expect("the sheet that installed");
            let Preparing { launch, installs } =
                sheet.preparing.take().expect("installations that are done");
            sheet.installed = installs.programs().to_vec();
            sheet.launching = Some(Launching {
                launch: launch.clone(),
                sending: true,
                failure: None,
            });
            source::launch(s, launch);
            true
        }
    }
}

/// Try again on the step that failed: a press of its own for what is left
/// to install and the same import. A program that is ready by now isn't
/// installed again.
pub(super) fn again(s: &mut App, row: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let programs = &s.data.harness_programs.programs;
    let Some(held) = opened(s, which).and_then(|sheet| sheet.preparing.as_ref()) else {
        return;
    };
    let offered = held
        .installs
        .steps(programs)
        .iter()
        .any(|line| line.row == row && line.button == Some(Button::TryAgain));
    let Some(installs) = held.installs.again().filter(|_| offered) else {
        return;
    };
    let operation = held.launch.operation_after(&installs.left(programs));
    if !s.allows(&row_button_key(row), &operation, tx) {
        return;
    }
    if let Some(preparing) = opened_mut(s, which).and_then(|one| one.preparing.as_mut()) {
        preparing.installs = installs;
    }
    step(s, which);
    // The button that was pressed is gone.
    crate::ui::focus_when_shown(tx, CLOSE);
    tx.instant();
}

/// Goes back to Review when the import this sheet started ended without a
/// single chat because their programs aren't on this computer, as if the
/// status had said so before.
pub(super) fn nothing_came(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let Some(sheet) = opened(s, which).filter(|sheet| sheet.stage == Stage::Import) else {
        return false;
    };
    let Some((id, _)) = sheet
        .started
        .as_ref()
        .filter(|(id, _)| sheet.run.as_ref() == Some(id))
    else {
        return false;
    };
    let Some(missing) = s.data.import049.run(id).and_then(rules::nothing_came) else {
        return false;
    };
    let mut noted = sheet.missing.clone();
    for program in missing {
        noted.note(program, &s.data.harness_programs.programs);
    }
    let sheet = opened_mut(s, which).expect("the sheet whose import brought nothing");
    sheet.missing = noted;
    sheet.run = None;
    sheet.installed.clear();
    sheet.launching = sheet.started.take().map(|(_, launch)| Launching {
        launch: launch.accepted(),
        sending: false,
        failure: None,
    });
    sheet.stage = Stage::Review;
    crate::ui::focus_when_shown(tx, IMPORT);
    settle(s, which);
    // Review's own look at the programs is due.
    s.wake_for_poll();
    true
}

/// The steps that install programs, over the rows of the run.
pub(super) fn steps(s: &App, opened: &Opened) -> Vec<Line> {
    match &opened.preparing {
        Some(preparing) => preparing.installs.steps(&s.data.harness_programs.programs),
        None => rules::finished(&opened.installed),
    }
}

fn kept_out_line(s: &InWindow, program: &str) -> El {
    let p = &s.palette;
    let why = if s
        .data
        .harness_programs
        .programs
        .row(program)
        .is_some_and(|row| row.switched_off)
    {
        rules::switched_off_words(program)
    } else {
        rules::kept_out_words(program)
    };
    draw::card(s)
        .key(kept_out_key(program))
        .role("status")
        .px(S16)
        .py(S12)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(icon(&icons::INFO, MARK, p.ink_3).a11y_hidden())
                .child(
                    text(why)
                        .font(BODY)
                        .color(p.ink)
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .wrap(),
                ),
        )
}

/// Under those lines, when nothing is left to bring: no other chat, and no
/// project's memories without one.
fn remembered(s: &InWindow, opened: &Opened) -> Option<El> {
    (!super::places::any_to_pick(s, opened)).then(|| {
        text(rules::REMEMBERED)
            .font(TEXT)
            .color(s.palette.ink_3)
            .key("import049-remembered")
            .px(S16)
    })
}

/// Over the chats: why those of a program that isn't there can't be picked.
pub(super) fn over_chats(s: &InWindow, opened: &Opened) -> Vec<El> {
    let out = kept_out(s, opened);
    let mut lines: Vec<El> = out
        .iter()
        .map(|program| kept_out_line(s, program))
        .collect();
    if !out.is_empty() {
        lines.extend(remembered(s, opened));
    }
    lines
}

/// First on Review: what was taken off it, and what Import installs before
/// it brings the chats.
pub(super) fn over_review(s: &InWindow, opened: &Opened) -> Vec<El> {
    let programs = &s.data.harness_programs.programs;
    let mut lines: Vec<El> = opened
        .taken
        .iter()
        .filter(|program| rules::keeps_out(program, programs, &opened.missing))
        .map(|program| kept_out_line(s, program))
        .collect();
    if !lines.is_empty() {
        lines.extend(remembered(s, opened));
    }
    lines.extend(
        rules::needs(&opened.setup, programs, &opened.missing)
            .into_iter()
            .map(|need| need_line(s, need)),
    );
    lines
}

fn need_line(s: &InWindow, need: rules::Need) -> El {
    let p = &s.palette;
    let line = |words: String| {
        text(words)
            .font(TOOL_TITLE)
            .color(p.ink)
            .w_full()
            .min_w(0.)
            .wrap()
    };
    draw::card(s)
        .key(need_key(need.program))
        .role("status")
        .px(S16)
        .py(S12)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(icon(&icons::DOWNLOAD, MARK, p.ink_2).a11y_hidden())
                .child(
                    col()
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .gap(S2)
                        .child(line(need.words))
                        .children(need.why.map(|why| {
                            text(why)
                                .font(TEXT)
                                .color(p.ink_3)
                                .w_full()
                                .min_w(0.)
                                .wrap()
                        })),
                ),
        )
}

/// Why Import is off on Review, for its foot.
pub(super) fn off_words(s: &App, opened: &Opened) -> Option<&'static str> {
    rules::off_words(
        &opened.setup,
        &s.data.harness_programs.programs,
        &opened.missing,
    )
}

/// The run page while a program is installed before the import, and after
/// that failed. None once the import itself runs.
pub(super) fn run_page(s: &InWindow, opened: &Opened) -> Option<(El, Foot)> {
    let preparing = opened.preparing.as_ref()?;
    let steps = steps(s, opened);
    let ids: Vec<&str> = steps.iter().map(|line| line.row.as_str()).collect();
    let stop = draw::stop_of(opened, &ids);
    let programs = &s.data.harness_programs.programs;
    let body = col()
        .w_full()
        .min_w(0.)
        .px(S24)
        .py(S16)
        .gap(S12)
        .child(
            draw::card(s).key("import049-run").px(S8).py(S8).children(
                steps
                    .iter()
                    .map(|line| draw::run_line(s, opened, line, stop)),
            ),
        )
        .child(
            text(preparing.installs.after(programs))
                .key("import049-after-install")
                .role("status")
                .font(TEXT)
                .color(s.palette.ink_3)
                .w_full()
                .min_w(0.)
                .wrap(),
        );
    let hints = sheet_rules::hints(Stage::Import, false, rules::foot_return(&steps));
    let mut foot = draw::foot(hints, false, None, s);
    if preparing.installs.failed() {
        foot.actions.push(draw::button(
            s,
            BACK,
            sheet_rules::BACK,
            Weight::Plain,
            true,
            super::back,
        ));
    }
    foot.actions.push(draw::button(
        s,
        CLOSE,
        sheet_rules::CLOSE,
        Weight::Plain,
        true,
        crate::dialog::close_pressed,
    ));
    Some((body, foot))
}
