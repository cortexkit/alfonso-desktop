//! Settings' Settings protection page: whether CortexKit uses a settings file
//! or a program file on this computer only once the person has approved it,
//! what waits for that, and the button that opens the review of turning it
//! on or off (`super::approval_review`). Over the other pages stands the
//! notice that offers it, on a computer where it was never turned on or off.
//! The rules and words are core's (`panes::settings::approval`); the reads
//! and the press go through `source::settings_approval`.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::approval::{
    self as rules, Approval, Standing, WaitingRow, Waits,
};
use alfonso_core::wire::settings::approval::Turn;
use rune::{El, HasPopup, Tx, col, row, text};

use super::review::button;
use super::safety_page::{caption, section};
use super::{Edge, fields, file_change, frame, line, note};
use crate::icons;
use crate::palette::Palette;
use crate::source::settings_approval as source;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    BODY, CONTROL_REGULAR, PAGE as PAGE_TITLE, S2, S4, S8, S10, S12, S16, TEXT,
};
use crate::ui::{MEDIUM, REGULAR, icon};

/// The page's one button. It keeps its key whichever way it turns approval,
/// so the keyboard is on it again after the review turned it the other way.
pub(crate) const SWITCH: &str = "settings-approval-switch";
pub(crate) const TRY_AGAIN: &str = "settings-approval-try-again";
const REVIEW_PROJECT_FILES: &str = "settings-approval-review-project-files";
/// The service's sentence saying why this computer can't ask.
pub(crate) const CANT_ASK: &str = "settings-approval-cant-ask";
pub(super) const SET_UP_CHECK: &str = "settings-approval-setup-operator-prompt";

const ABOUT_SIZE: f32 = 13.;
const ROW_SIZE: f32 = 13.;

/// The notice's two buttons.
pub(crate) const INVITE_REVIEW: &str = "settings-approval-invite-review";
pub(crate) const NOT_NOW: &str = "settings-approval-not-now";

fn state(s: &App) -> &Approval {
    &s.data.settings_approval.page
}

pub(crate) fn review_key(waits: &Waits) -> String {
    match waits {
        Waits::Settings => "settings-approval-review-settings".to_owned(),
        Waits::Program(module) => format!("settings-approval-review-program-{module}"),
    }
}

/// Whether the page is in the list, and the lock in the bar leads to it.
pub(super) fn listed(s: &App) -> bool {
    state(s).listed()
}

/// Whether the protection is offered on this computer now: the notice over
/// Settings' pages and the row in the title bar's Approvals list.
pub(crate) fn invites(s: &App) -> bool {
    state(s).invites() && s.data.module_names.release_install()
}

/// The notice that offers the protection, over every page but the
/// protection's own, which has the button itself.
pub(super) fn invite(s: &App, window: WindowId) -> Option<El> {
    if !invites(s) || shown(s, window) {
        return None;
    }
    let p = &s.palette;
    Some(
        row()
            .key("settings-approval-invite")
            .role("group")
            .label(rules::INVITE_TITLE)
            .w_full()
            .min_w(0.)
            .gap(S10)
            .padding(S12)
            .center_y()
            .radius(super::pages::CARD_RADIUS)
            .fill(p.ask_wash)
            .border(1., p.ask_rule)
            .border_layout()
            .child(icon(&icons::LOCK_OPEN, 15., p.ask_ink).a11y_hidden())
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .gap(S2)
                    .child(
                        line(rules::INVITE_TITLE, ROW_SIZE, MEDIUM, p.ink)
                            .role("heading")
                            .label(rules::INVITE_TITLE)
                            .min_w(0.)
                            .wrap_anywhere(),
                    )
                    .child(
                        text(rules::INVITE_ABOUT)
                            .font(TEXT)
                            .color(p.ink_2)
                            .min_w(0.)
                            .wrap_anywhere(),
                    ),
            )
            .child(fields::activate(
                action::button(p, rules::REVIEW, Weight::Plain, Size::Compact, true)
                    .focus_on_press()
                    .label(rules::REVIEW)
                    .has_popup(HasPopup::Dialog),
                INVITE_REVIEW,
                |s: &mut App, tx| {
                    if !tx.key_repeat() {
                        super::approval_review::open_from(s, Turn::On, INVITE_REVIEW, tx);
                    }
                },
            ))
            .child(fields::activate(
                action::button(p, rules::NOT_NOW, Weight::Plain, Size::Compact, true)
                    .label(rules::NOT_NOW),
                NOT_NOW,
                not_now,
            )),
    )
}

/// "Not now": the notice and the Approvals list's row go, for good on this
/// computer. The keyboard goes to the pane, whose first control follows.
fn not_now(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    source::decline_invite(s);
    let pane = super::settings_pane(s, tx.window_key());
    if let Some(pane) = pane {
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}

/// Whether window `window` shows the page.
pub(super) fn shown(s: &App, window: WindowId) -> bool {
    super::query(s, window).is_none() && *super::shown_page(s, window) == Page::Approval
}

/// "On" or "Off" after the page's title, with since when where that is
/// known; nothing while it isn't known how approval stands.
pub(super) fn standing(s: &App) -> Option<El> {
    let word = state(s).standing_words(s.zone())?;
    let p = &s.palette;
    Some(
        super::toolbar::styled(
            format!("\u{b7} {word}"),
            PAGE_TITLE.lh(CONTROL_REGULAR),
            p.ink_3,
        )
        .role("status")
        .label(word)
        .min_w(0.)
        .shrink()
        .truncate(),
    )
}

fn about(words: &str, p: &Palette) -> El {
    line(words, ABOUT_SIZE, REGULAR, p.ink_2)
        .min_w(0.)
        .wrap_anywhere()
}

pub(super) fn page(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let column = col().w_full().min_w(0.);
    match state(s).standing() {
        Standing::NotKnown => column
            .gap(S12)
            .child(note(rules::NOT_KNOWN, p))
            .child(row().child({
                let retry = button(
                    TRY_AGAIN,
                    rules::TRY_AGAIN,
                    Weight::Plain,
                    Size::Form,
                    false,
                    p,
                );
                if state(s).reading() {
                    crate::ui::action::dim_waiting(retry)
                } else {
                    fields::activate(retry, TRY_AGAIN, |s: &mut App, _| {
                        if !state(s).reading() {
                            source::recheck(s);
                        }
                    })
                }
            })),
        Standing::Off => column.child(about(rules::OFF_ABOUT, p)).child(switch(s)),
        Standing::On => {
            let info = crate::ui::more_info::Info {
                id: format!("settings-protection-{pane}-about"),
                label: "About Settings protection",
                paragraphs: vec![rules::ON_DETAILS.into()],
            };
            let summary = about(rules::ON_ABOUT, p).key(info.line_key());
            let rows = state(s).waiting(
                &s.data.settings_waiting.waiting,
                &s.data.settings,
                &s.data.module_names,
            );
            let parts = state(s).waiting_parts(&s.data.settings_waiting.waiting);
            let n = rows.len();
            column
                .child(info.summary(s, row().min_w(0.).child(summary), 18.))
                .children((n > 0 || !parts.is_empty()).then(|| {
                    col()
                        .key("settings-approval-waiting-for-you")
                        .w_full()
                        .min_w(0.)
                        .child(section(rules::WAITING_FOR_YOU, p))
                        .children(
                            rows.iter()
                                .enumerate()
                                .map(|(at, row)| frame(waiting(s, pane, row), Edge::at(at, n), p)),
                        )
                        .children((!parts.is_empty()).then(|| {
                            col()
                                .key("settings-approval-waiting-parts")
                                .w_full()
                                .min_w(0.)
                                .pt(S8)
                                .gap(S4)
                                .children(parts.iter().enumerate().map(|(at, sentence)| {
                                    caption(sentence, p)
                                        .key(format!("settings-approval-waiting-part-{at}"))
                                }))
                        }))
                }))
                .children(project_files(s))
                .child(switch(s))
        }
    }
}

fn project_files(s: &App) -> Option<El> {
    let files = s.data.settings_waiting.waiting.project_files();
    if files.is_empty() {
        return None;
    }
    let p = &s.palette;
    let rows = rules::project_files(files, &s.data.settings, &s.data.module_names, &|project| {
        super::project_name(s, project)
    });
    Some(
        col()
            .key("settings-approval-project-files")
            .w_full()
            .min_w(0.)
            .pt(S16)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .center_y()
                    .gap(S8)
                    .pb(S8)
                    .child(
                        section(rules::PROJECTS_WAITING, p)
                            .pt(0.)
                            .pb(0.)
                            .min_w(0.)
                            .grow(1.)
                            .shrink()
                            .wrap_anywhere(),
                    )
                    .child(file_change::project_review_button(p, REVIEW_PROJECT_FILES)),
            )
            .children(rows.into_iter().enumerate().map(|(at, file)| {
                let entry = col()
                    .w_full()
                    .min_w(0.)
                    .gap(S2)
                    .px(S16)
                    .py(S10)
                    .key(format!("settings-approval-project-file-{at}"))
                    .child(
                        line(&file.title, ROW_SIZE, MEDIUM, p.ink)
                            .min_w(0.)
                            .wrap_anywhere(),
                    )
                    .child(caption(file.path, p));
                frame(entry, Edge::at(at, files.len()), p)
            })),
    )
}

/// One thing that waits, and the way to its review.
fn waiting(s: &App, pane: u64, waits: &WaitingRow) -> El {
    let p = &s.palette;
    let glyph = match &waits.waits {
        Waits::Settings => &icons::SETTINGS,
        Waits::Program(module) => icons::module_icon(s.data.module_names.icon_name(module)),
    };
    let key = review_key(&waits.waits);
    let mut label = format!("{}. {}", waits.title, waits.about);
    if let Some(no_card) = waits.no_card {
        label.push(' ');
        label.push_str(no_card);
    }
    row()
        .role("group")
        .label(label)
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S16)
        .py(S10)
        // As high as a row with its button, so rows with and without one
        // stand alike.
        .min_h(56.)
        .center_y()
        .child(icon(glyph, 16., p.ink_2).a11y_hidden())
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    line(&waits.title, ROW_SIZE, MEDIUM, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(caption(&waits.about, p))
                .children(waits.no_card.map(|sentence| caption(sentence, p))),
        )
        .children(waits.review.then(|| {
            let button = action::button(p, rules::REVIEW, Weight::Plain, Size::Compact, true)
                .focus_on_press()
                .label(format!("{} {}", rules::REVIEW, waits.title));
            let button = match &waits.waits {
                Waits::Settings => button.has_popup(HasPopup::Dialog),
                Waits::Program(_) => button,
            };
            let what = waits.waits.clone();
            let opener = key.clone();
            fields::activate(button, key, move |s: &mut App, tx| match &what {
                Waits::Settings => file_change::open_from(s, opener.clone(), tx),
                Waits::Program(module) => review_program(s, pane, module, tx),
            })
        }))
}

/// Where a replaced program is reviewed. This is the one place that decides
/// it: the client library, `subc-client-rs`, has no call for the review of a
/// program yet, so the button leads to the page of the program's module.
fn review_program(s: &mut App, pane: u64, module: &str, tx: &mut Tx) {
    if !tx.key_repeat() {
        super::go(s, pane, Page::Module(module.to_owned()), tx);
    }
}

/// Turn on… or Turn off…, and under it why this computer can't ask whether
/// it's the person, while it can't. An older service has a sentence instead of
/// Turn on.
fn switch(s: &App) -> El {
    let p = &s.palette;
    if let Some(why) = state(s).says_instead() {
        return col()
            .key("settings-approval-turn")
            .w_full()
            .min_w(0.)
            .pt(super::pages::SECTION_GAP)
            .child(cant_ask(why, p));
    }
    let Some((turn, enabled)) = state(s).offer() else {
        return col();
    };
    let label = rules::open_label(turn);
    let weight = match turn {
        Turn::On => Weight::Primary,
        Turn::Off => Weight::Plain,
    };
    let control = button(SWITCH, label, weight, Size::Form, !enabled, p)
        .label(label)
        .has_popup(HasPopup::Dialog);
    let control = if enabled {
        fields::activate(control, SWITCH, open)
    } else {
        control
    };
    col()
        .key("settings-approval-turn")
        .w_full()
        .min_w(0.)
        .pt(super::pages::SECTION_GAP)
        .gap(S10)
        .child(row().child(control))
        .children(state(s).prompt_says().map(|why| {
            use crate::ui::setup_offer;
            if !state(s).prompt_matches(s.data.operator_prompt()) || !setup_offer::can_offer(s) {
                return cant_ask(why, p);
            }
            let offer = setup_offer::OfferedLine {
                words: alfonso_core::panes::setup::operator_prompt::CANT_CHECK_YET.to_owned(),
                button: true,
            };
            setup_offer::element(s, SET_UP_CHECK, &offer, |words| cant_ask(words, p))
        }))
}

/// The service's sentence with its command drawn as code, which can be
/// selected and copied.
fn cant_ask(why: &str, p: &Palette) -> El {
    let mut plain = String::with_capacity(why.len());
    let mut spans = Vec::new();
    for (at, part) in why.split('`').enumerate() {
        let from = plain.len();
        plain.push_str(part);
        if at % 2 == 1 {
            spans.push(rune::Span::new(from, plain.len()).mono().color(p.ink));
        }
    }
    row()
        .key(CANT_ASK)
        .role("note")
        .label(plain.clone())
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(icon(&icons::INFO, 14., p.ink_3).mt(S2).a11y_hidden())
        .child(
            text(plain)
                .font(BODY)
                .color(p.ink_2)
                .spans(spans)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .selectable(true),
        )
        .pt(S4)
}

fn open(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some((turn, true)) = state(s).offer() else {
        return;
    };
    super::approval_review::open_from(s, turn, SWITCH, tx);
}
