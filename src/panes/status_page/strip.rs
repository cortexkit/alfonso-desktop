//! The strip across the top of the page: each module that needs attention,
//! the same ones the status bar counts, with why, and the command its health
//! report gives for it, if it gives one, with a button that copies it. Where
//! the app can do the fix itself ([`alfonso_core::status_page::fixes`]), the
//! strip offers that in place of the command, which stays in the module's
//! details. Low disk space and a permission a Fonso needs on this Mac stand
//! in the same strip, since they are counted with the modules.

use alfonso_core::panes::settings::computer_permissions::{CLOSE, Feature, Hint, SET_UP};
use alfonso_core::panes::settings::routing_page::paid_choice::words;
use alfonso_core::status_page::fixes::Fix;
use rune::{El, Span, TextStyle, col, rich, row, text};

use super::{open_details, reach};
use crate::holder::pane_key;
use crate::icons;
use crate::palette::Palette;
use crate::panes::LINE_HEIGHT;
use crate::state::{App, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, S2, S8, S10, S12, TITLE};
use crate::ui::tick::level_with;
use crate::ui::{REGULAR, SEMIBOLD, icon, pressable};

/// One module needing attention, as the strip shows it.
pub(super) struct Line {
    pub(super) id: String,
    pub(super) name: String,
    /// Why, without the command.
    pub(super) words: String,
    pub(super) command: Option<String>,
    /// What the app does itself in place of the command, when what it
    /// holds calls for it.
    pub(super) fix: Option<Fix>,
}

/// The strip's buttons for the same `lines`, `hints` and `paid_choice` as
/// [`draw`] takes, in the order it draws them.
pub(super) fn stops(
    lines: &[Line],
    hints: &[Hint],
    paid_choice: Option<&PaidChoice>,
) -> Vec<String> {
    let decide = paid_choice.filter(|entry| entry.can_decide());
    let mut keys: Vec<String> = decide.map(|_| DECIDE.to_owned()).into_iter().collect();
    for hint in hints {
        keys.extend([set_up_key(hint.feature), close_key(hint.feature)]);
    }
    for Line {
        id, command, fix, ..
    } in lines
    {
        if fix.is_some() {
            keys.push(fix_key(id));
        } else if command.is_some() {
            keys.push(copy_key(id));
        }
        keys.push(details_key(id));
    }
    keys
}

/// Storage has no module to open or command to run. Keep it in the same
/// list without offering to open the folder that holds the person's data.
pub(super) fn draw(
    lines: Vec<Line>,
    disk: Option<&alfonso_core::wire::disk::DiskStatus>,
    hints: Vec<Hint>,
    paid_choice: Option<PaidChoice>,
    window: WindowId,
    pane: u64,
    p: &Palette,
) -> Option<El> {
    let storage = alfonso_core::wire::disk::low(disk);
    let nothing =
        storage.is_none() && hints.is_empty() && paid_choice.is_none() && lines.is_empty();
    (!nothing).then(|| {
        col()
            .key(format!("status-strip-{pane}"))
            .w_full()
            .min_w(0.)
            .mb(8.)
            .py(9.)
            .pl(S12)
            .pr(S10)
            .gap(S10)
            .radius(10.)
            .fill(p.warn.alpha(0.1))
            .border(1., p.warn.alpha(0.45))
            .border_layout()
            .children(storage.map(|disk| {
                let title = "Disk space is low";
                let words = format!("{title} · {}", alfonso_core::wire::disk::warning(disk));
                row()
                    .key("status-disk")
                    .role("status")
                    .label(words.clone())
                    .w_full()
                    .min_w(0.)
                    .gap(S10)
                    .center_y()
                    .child(icon(&icons::TRIANGLE_ALERT, 16., p.warn).a11y_hidden())
                    .child(
                        rich(
                            words,
                            vec![Span::new(0, title.len()).weight(SEMIBOLD).color(p.ink)],
                        )
                        .font(BODY)
                        .color(p.ink_2)
                        .grow(1.)
                        .min_w(0.)
                        .wrap_anywhere()
                        .a11y_hidden(),
                    )
            }))
            .children(paid_choice.map(|entry| draw_paid_choice(entry, p)))
            .children(hints.into_iter().map(|hint| draw_hint(hint, p)))
            .children(
                lines
                    .into_iter()
                    .map(|line| draw_line(line, window, pane, p)),
            )
    })
}

/// No task can run by itself until somebody says whether Fonsos may use a
/// key with a price per use.
pub(super) struct PaidChoice {
    words: String,
    /// The plan Decide… opens the question about. None when none can be
    /// answered on this computer.
    plan: Option<String>,
}

impl PaidChoice {
    /// Whether it has the button Decide….
    pub(super) fn can_decide(&self) -> bool {
        self.plan.is_some()
    }
}

/// The entry for that question, while routing says it is open.
pub(super) fn paid_choice(s: &App) -> Option<PaidChoice> {
    let plans = crate::source::routing_page::paid::question(s).refused()?;
    Some(PaidChoice {
        words: words::entry(plans.iter().map(|plan| plan.id.as_str())),
        plan: plans
            .iter()
            .find(|plan| plan.locked.is_none())
            .map(|plan| plan.id.clone()),
    })
}

/// The button of that entry.
pub(super) const DECIDE: &str = "status-paid-choice-decide";

fn draw_paid_choice(entry: PaidChoice, p: &Palette) -> El {
    let title = format!("{}.", words::NO_JOB_RUNS);
    let said = format!("{title} {}", entry.words);
    let decide = entry.plan.map(|plan| {
        pressable(
            action::pointer_focus(p, words::DECIDE, Weight::Plain, Size::Compact, None, true)
                .key(DECIDE),
            move |s: &mut App, tx| crate::dialog::paid_choice::open(s, &plan, tx),
        )
    });
    let spans = vec![
        Span::new(0, title.len()).weight(SEMIBOLD).color(p.ink),
        Span::new(title.len(), said.len()).color(p.ink_2),
    ];
    row()
        .key("status-paid-choice")
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(icon(&icons::TRIANGLE_ALERT, 16., p.warn).a11y_hidden())
        .child(
            rich(said.clone(), spans)
                .font(BODY)
                .color(p.ink)
                .role("status")
                .label(said)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .wrap(),
        )
        .children(decide)
}

/// A Fonso needs a permission on this Mac: the way to the page that says
/// which, and an x that puts the hint away until something new asks.
fn draw_hint(hint: Hint, p: &Palette) -> El {
    let feature = hint.feature;
    let words = hint.words();
    let set_up = pressable(
        action::pointer_focus(p, SET_UP, Weight::Plain, Size::Compact, None, true)
            .key(set_up_key(feature))
            .label(format!("{SET_UP} {}", feature.name())),
        move |s: &mut App, tx| {
            crate::panes::settings::computer_permissions::open_on(s, feature, tx)
        },
    );
    let close = pressable(
        action::compact_icon(p, CLOSE, &icons::X, true)
            .key(close_key(feature))
            .label(format!("{CLOSE}, {words}"))
            .help(CLOSE),
        move |s: &mut App, _| crate::source::permission_setup::close_hint(s, feature),
    );
    row()
        .key(format!("status-permission-{}", feature.key()))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(icon(&icons::TRIANGLE_ALERT, 16., p.warn).a11y_hidden())
        .child(
            text(words.clone())
                .font(TITLE)
                .color(p.ink)
                .role("status")
                .label(words)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .wrap(),
        )
        .child(set_up)
        .child(close)
}

pub(super) fn set_up_key(feature: Feature) -> String {
    format!("status-permission-set-up-{}", feature.key())
}

pub(super) fn close_key(feature: Feature) -> String {
    format!("status-permission-close-{}", feature.key())
}

/// What the strip says of a module.
const SAID_LINE: f32 = 13. * 1.4;
const SAID: TextStyle = TextStyle::new(13., REGULAR).lh(SAID_LINE);

/// The key of module `id`'s words with their buttons.
pub(super) fn words_key(id: &str) -> String {
    format!("status-words-{id}")
}

fn draw_line(line: Line, window: WindowId, pane: u64, p: &Palette) -> El {
    let Line {
        id,
        name,
        words,
        command,
        fix,
    } = line;
    // A fix the app does itself takes the command's place: the command is
    // still in the module's details, behind Details.
    let command = command.filter(|_| fix.is_none());
    let words = if fix.is_some() {
        alfonso_core::status_page::card::without_lead_in(&words).to_owned()
    } else {
        words
    };
    let lead = format!("{name} needs attention");
    let said = format!("{lead} \u{b7} {words}");
    let spans = vec![
        Span::new(0, name.len()).weight(SEMIBOLD).color(p.ink),
        Span::new(lead.len(), said.len()).color(p.ink_2),
    ];
    let command_line = command.as_ref().map(|command| {
        text(command.clone())
            .font(TextStyle::new(11.5, REGULAR).lh(11.5 * LINE_HEIGHT).mono())
            .color(p.ink_2)
            .w_full()
            .min_w(0.)
            .wrap()
            // An id in it can be longer than the line.
            .wrap_anywhere()
    });
    // The words and the command have the strip's whole width, and the buttons
    // stand under them.
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .items_start()
        .child(level_with(
            icon(&icons::TRIANGLE_ALERT, 16., p.warn).a11y_hidden(),
            SAID_LINE,
        ))
        .child(
            col()
                .key(words_key(&id))
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S8)
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .gap(S2)
                        .child(
                            rich(said, spans)
                                .font(SAID)
                                .color(p.ink)
                                .w_full()
                                .min_w(0.)
                                .wrap()
                                // A login or a path in the summary can be one
                                // long word.
                                .wrap_anywhere(),
                        )
                        .children(command_line),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .flex_wrap()
                        .gap(S8)
                        .children(fix.map(|fix| fix_button(&id, &name, fix, p)))
                        .children(command.map(|command| copy_button(&id, &name, command, p)))
                        .child(details_button(id, &name, window, pane, p)),
                ),
        )
}

/// Copies the command the module's health report gave. Copying writes
/// nothing to the daemon; a window that only looks copies nothing.
fn copy_button(id: &str, name: &str, command: String, p: &Palette) -> El {
    let words = "Copy the command";
    pressable(
        action::pointer_focus(
            p,
            words,
            Weight::Plain,
            Size::Compact,
            Some(&icons::COPY),
            true,
        )
        .key(copy_key(id))
        .label(format!("{words} for {name}")),
        move |s: &mut App, tx| crate::panes::document::copy_text(s, command.clone(), tx),
    )
}

/// Does the fix the app offers in place of the module's command, as the
/// place it belongs to does it ([`Fix`]): Sign in again starts the
/// login's sign-in through this window's gate, exactly as its own row in
/// Sign-ins & keys does; Open Sign-ins & keys shows that place on the first
/// login that needs it.
fn fix_button(id: &str, name: &str, fix: Fix, p: &Palette) -> El {
    let words = fix.words();
    let key = fix_key(id);
    pressable(
        action::pointer_focus(
            p,
            words,
            Weight::Plain,
            Size::Compact,
            Some(&icons::KEY_ROUND),
            true,
        )
        .key(key.clone())
        .label(format!("{words} for {name}")),
        move |s: &mut App, tx| match &fix {
            Fix::SignInAgain { row } => crate::panes::sign_ins::sign_in_again(s, row, &key, tx),
            Fix::OpenSignIns { row } => crate::panes::sign_ins::open_on(s, row, tx),
        },
    )
}

fn copy_key(id: &str) -> String {
    format!("status-copy-{id}")
}

fn details_key(id: &str) -> String {
    format!("status-details-{id}")
}

/// The key of the fix's button on module `id`'s line, which its press is
/// recorded under.
pub(super) fn fix_key(id: &str) -> String {
    format!("status-fix-{id}")
}

fn details_button(id: String, name: &str, window: WindowId, pane: u64, p: &Palette) -> El {
    let words = "Details";
    pressable(
        action::pointer_focus(p, words, Weight::Plain, Size::Compact, None, true)
            .key(details_key(&id))
            .label(format!("{words} of {name}")),
        move |s: &mut App, tx| {
            reach(s, window, pane, &id, super::now(tx), tx);
            open_details(s, window, &id);
            crate::ui::focus(tx, pane_key(pane));
        },
    )
}
