//! Whole-computer restore previews. The scenes send no commands and never
//! use the selected-file restore controls underneath them.

use super::{State, draw, own, own_mut};
use alfonso_core::panes::backup::replacement::{Report, Review, Row};
use alfonso_core::wire::restore_run::Action;
use alfonso_desktop::{
    palette::Palette,
    state::{App, InWindow},
    ui::{
        action::{self, Size, Weight},
        checkbox_mark, pressable,
        scale::{BODY, RESTORE_HEADING, S4, S8, S12, S16, S24, TITLE},
    },
};
use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, row, text};

pub(super) enum Page {
    Review {
        review: Review,
        settings: Option<String>,
    },
    Status(Report),
    Finish,
}

impl Page {
    pub(super) fn show(self, s: &mut App) {
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
        s.windows.scene_mut().of_mut::<State>().view.replacement = Some(self);
    }

    pub(super) fn draw(&self, s: &InWindow, pane: u64) -> El {
        let p = &s.palette;
        let heading = match self {
            Self::Review { review, .. } => {
                format!("Bring back {} on this computer?", review.computer())
            }
            Self::Status(report) => report.heading.clone(),
            Self::Finish => "Studio is back".into(),
        };
        let page = col().w_full().min_w(0.).max_w(680.).gap(S16).child(
            col()
                .gap(S4)
                .w_full()
                .child(
                    text(heading)
                        .font(RESTORE_HEADING)
                        .color(p.ink)
                        .wrap()
                        .role("heading"),
                )
                .child(line(
                    match self {
                        Self::Review { review, .. } => {
                            format!("{}  ·  25 December at 18:40  ·  2.4 GB", review.computer())
                        }
                        Self::Finish => "Studio  ·  25 December at 18:40  ·  2.4 GB".into(),
                        // The service's status names the computer, not the size or date of the backup.
                        Self::Status(report) => report.computer.clone(),
                    },
                    p.ink_3,
                )),
        );
        let body = match self {
            Self::Review { review, settings } => page
                .child(section(p, "From the backup", [
                    line(if settings.is_some() { "4 Fonsos with their chats, 12 quick sessions, memories, saved keys, spending history, automations and settings." } else { "4 Fonsos with their chats, 12 quick sessions, memories, saved keys, spending history and automations." }, p.ink),
                    line("You’ll need to sign in again to GitHub and Google.", p.ink),
                    line("Get the project files from GitHub or another backup. Only files selected for this backup will come back.", p.ink),
                    line("6.1 GB needed  ·  84 GB available", p.ink_3),
                ]))
                .child(section(p, "What changes here", [
                    review.losses().map(|loss| line(format!("{loss} Your quick sessions will stay."), p.danger)),
                    settings.as_ref().map(|words| line(words.clone(), p.ink)),
                    Some(line(format!("{} will leave your account and won’t get new backups. Don’t use it again, or both computers could do the same work.",review.computer()), p.ink)),
                ].into_iter().flatten()))
                .child(line("You won’t be able to use chats on this computer until the restore finishes, including while it downloads the backup.", p.ink))
                .child(agreement(p, pane, review))
                .child(actions(p, "Go back", &format!("Bring back {}",review.computer()), review.agreed_plan().is_some())),
            Self::Status(report) => page
                .children(report.notes.iter().map(|note| line(note.clone(), p.ink)))
                .children((!report.rows.is_empty()).then(|| section(p, report.section,
                    report.rows.iter().map(|item| progress(p, item)))))
                .child(status_actions(p, report)),
            Self::Finish => page
                .child(line("All four Fonsos are asleep. No automation has started.", p.ink))
                .child(section(p, "What’s left to do", [
                    task(p, "Choose folders for 3 projects", "Choose folders…"),
                    task(p, "GitHub and Google need a new sign-in", "Sign in…"),
                    task(p, "Pair your phone again", "Add phone…"),
                    task(p, "Review the permissions for this computer", "Permissions"),
                    task(p, "Replace the old recovery key", "Create key…"),
                    task(p, "Choose which Fonsos to wake", "Fonsos"),
                    task(p, "Choose which automations to switch on", "Automations"),
                    task(p, "Delete the old backup once everything is here", "Review backup…"),
                ])),
        };
        col()
            .key(format!("backup-{pane}-replacement"))
            .test_id("replacement")
            .w_full()
            .h_full()
            .min_h(0.)
            .px(S24)
            .py(S24)
            .items_center()
            .scroll(ScrollSpec::default())
            .child(body)
    }
}

fn agreement(p: &Palette, pane: u64, review: &Review) -> El {
    let checked = review.agreed_plan().is_some();
    let shown = review.plan().to_owned();
    let words = review.agreement();
    let control = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .items_start()
        .key(format!("replacement-{pane}-agreement"))
        .test_id("replacement-agreement")
        .role("checkbox")
        .checked(checked)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .label(words.clone())
        .child(checkbox_mark(p, checked))
        .child(
            text(words)
                .font(TITLE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        );
    row().key(format!("plan-{shown}")).w_full().child(pressable(control, move |s: &mut App, tx: &mut Tx| {
        let window = tx.window_key();
        if tx.key_repeat() || !matches!(&own(s, window).replacement, Some(Page::Review { review, .. }) if review.plan() == shown) {
            return;
        }
        if let Some(Page::Review { review, .. }) = &mut own_mut(s, window).replacement {
            review.agree(&shown, !checked);
            tx.instant();
        }
    }))
}

fn line(words: impl Into<String>, color: Color) -> El {
    text(words.into())
        .font(BODY)
        .color(color)
        .w_full()
        .min_w(0.)
        .wrap()
}

fn section(p: &Palette, title: &str, lines: impl IntoIterator<Item = El>) -> El {
    draw::card(title)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .gap(S12)
        .child(draw::title(title, p))
        .children(lines)
}

fn progress(p: &Palette, item: &Row) -> El {
    row()
        .w_full()
        .gap(S8)
        .center_y()
        .child(
            text(item.name.clone())
                .font(BODY)
                .color(p.ink)
                .min_w(0.)
                .grow(1.)
                .wrap_anywhere(),
        )
        .child(
            text(item.status.clone())
                .font(BODY)
                .color(if item.complete { p.ok } else { p.ink_2 }),
        )
}

fn status_actions(p: &Palette, report: &Report) -> El {
    // Close only leaves the preview. Dismiss would change the restore itself.
    let button = |label, weight| action::button(p, label, weight, Size::Form, true);
    let mut bar = row().w_full().flex_wrap().gap(S8).child(el().grow(1.));
    for action in &report.actions {
        let label = match action {
            Action::Stop => "Stop…",
            Action::Undo => "Undo…",
            Action::Dismiss => "Dismiss",
            Action::TryAgain => continue,
        };
        bar = bar.child(button(label, Weight::Plain));
    }
    if report.actions.contains(&Action::TryAgain) {
        bar.child(button("Close", Weight::Plain))
            .child(button("Try again", Weight::Primary))
    } else {
        bar.child(button("Close", Weight::Primary))
    }
}

fn task(p: &Palette, name: &'static str, action: &str) -> El {
    row()
        .w_full()
        .gap(S8)
        .center_y()
        .child(text(name).font(BODY).color(p.ink).min_w(0.).grow(1.).wrap())
        .child(action::button(
            p,
            action,
            Weight::Plain,
            Size::Compact,
            true,
        ))
}

fn actions(p: &Palette, left: &str, right: &str, enabled: bool) -> El {
    row()
        .w_full()
        .gap(S8)
        .child(el().grow(1.))
        .child(action::button(p, left, Weight::Plain, Size::Form, true))
        .child(action::button(
            p,
            right,
            Weight::Primary,
            Size::Form,
            enabled,
        ))
}
