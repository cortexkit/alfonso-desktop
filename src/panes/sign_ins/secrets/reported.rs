//! A reported permission is not a copy on the local key. Revoke and its
//! confirmation refer to the exact report even if a search moves its row.

use alfonso_core::sign_ins::secrets::fleet::ReportRow;
use rune::{El, Tx, col, row as line, text};

use super::{Question, draw, driver, fleet};
use crate::panes::sign_ins::{list::command, note, session::ENDS, windows_showing};
use crate::state::{App, WindowId};
use crate::ui::{
    action::{Size, Weight},
    key_cap,
    scale::{S2, S6, S8, S12, TEXT, TITLE},
};

pub(super) const UNCONFIRMED: &str =
    "Couldn’t confirm the revocation. Check the latest list before trying again.";

pub(super) fn groups(s: &App) -> Vec<(String, String, Vec<ReportRow>)> {
    let page = &s.panes.sign_ins.secrets;
    page.book.reports(
        &page.search.text,
        |id| fleet::computer_name(s, id),
        |id| s.agent(id).map(|agent| agent.name.as_str()),
    )
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Review {
    window: WindowId,
    row: ReportRow,
}

impl Review {
    pub(super) fn new(window: WindowId, row: &ReportRow) -> Self {
        Self {
            window,
            row: row.clone(),
        }
    }

    pub(super) fn control(&self) -> String {
        format!("secrets-confirm-report-{}", self.row.report.reference())
    }

    fn current(&self, s: &App) -> bool {
        let page = &s.panes.sign_ins.secrets;
        page.selected
            && page.add.is_none()
            && page.book.writable()
            && driver::has_transport(s)
            && windows_showing(s).contains(&self.window)
            && self.row.report.can_revoke
            && !self.row.report.grant.removing
            && page.book.report_current(
                &self.row,
                &page.search.text,
                fleet::computer_name(s, &self.row.report.computer),
                |id| s.agent(id).map(|agent| agent.name.as_str()),
            )
    }
}

pub(super) fn close_stale(s: &mut App) -> bool {
    let Some(Question::RevokeReport(review)) = &s.panes.sign_ins.secrets.question else {
        return false;
    };
    if review.current(s) {
        return false;
    }
    s.panes.sign_ins.secrets.question = None;
    true
}

fn open(s: &mut App, tx: &mut Tx, key: &str, review: &Review) {
    if s.windows.id_of(tx.window_key()) != review.window || !review.current(s) {
        return;
    }
    let opened = driver::control(s, key, tx, |page, input| {
        if page.question.is_some() || input.gate.check_press(input.press, input.now).is_err() {
            return false;
        }
        page.question = Some(Question::RevokeReport(Box::new(review.clone())));
        true
    });
    if opened == Some(true) {
        draw::show_question(s, tx);
    }
}

fn confirm(s: &mut App, tx: &mut Tx, drawn: &Review) {
    if s.windows.id_of(tx.window_key()) != drawn.window || !drawn.current(s) {
        return;
    }
    let request = driver::control(s, &drawn.control(), tx, |page, input| {
        let Some(Question::RevokeReport(current)) = &page.question else {
            return None;
        };
        if current.as_ref() != drawn {
            return None;
        }
        page.book.revoke_report(&drawn.row, input)
    })
    .flatten();
    if let Some(request) = request {
        s.panes.sign_ins.secrets.question = None;
        driver::send(
            s,
            driver::Call::Plain(request),
            driver::Purpose::RevokeReport(Box::new(drawn.row.clone())),
            tx,
        );
    }
}

pub(super) fn row(
    s: &App,
    window: WindowId,
    pane: u64,
    shown: &ReportRow,
    first: bool,
    last: bool,
) -> El {
    let page = &s.panes.sign_ins.secrets;
    let name = &shown.report.name;
    let who = if shown.scope.is_empty() {
        shown.who.clone()
    } else {
        format!("{} · {}", shown.who, shown.scope)
    };
    let removing = shown.removing_words(s.zone());
    let words = col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S2)
        .child(
            text(name.clone())
                .font(TITLE)
                .color(s.palette.ink)
                .wrap_anywhere(),
        )
        .child(note(s, &who));
    let review = Review::new(window, shown);
    let mut card = col().min_w(0.).w_full().px(S12).py(S8).gap(S8);
    let enabled = !page.busy && !page.waits() && page.book.writable();
    let mut item = draw::list_item(s, &format!("{name}. {who}"), first, last);
    if let Some((visible, spoken)) = removing {
        let state = text(visible)
            .font(TEXT)
            .color(s.palette.ink_2)
            .min_w(0.)
            .wrap_anywhere()
            .a11y_hidden();
        item = item.description(spoken);
        card = at_row_end(s, pane, card, words, state);
    } else if matches!(&page.question, Some(Question::RevokeReport(open)) if **open == review) {
        let drawn = review.clone();
        let button = line()
            .center_y()
            .gap(S6)
            .child(
                command(
                    s,
                    "Revoke",
                    ENDS.0,
                    ENDS.1,
                    enabled,
                    move |s: &mut App, tx: &mut Tx| confirm(s, tx, &drawn),
                )
                .key(review.control()),
            )
            .child(key_cap("Return", &s.palette).a11y_hidden());
        card = card.child(words).child(draw::question_panel(
            s,
            &format!("Revoke access to {name}?"),
            Some(&shown.question()),
            button,
        ));
    } else if shown.report.can_revoke {
        let key = format!("secrets-revoke-report-{}", shown.report.reference());
        let control = key.clone();
        let button = command(
            s,
            "Revoke",
            Weight::Plain,
            Size::Compact,
            enabled && page.question.is_none() && page.add.is_none(),
            move |s: &mut App, tx: &mut Tx| open(s, tx, &control, &review),
        )
        .key(key)
        .label(format!(
            "Revoke access to {name}, {who}, reported by {}",
            shown.computer
        ));
        card = at_row_end(s, pane, card, words, button);
    } else {
        card = card.child(words);
    }
    item.child(card)
}

fn at_row_end(s: &App, pane: u64, card: El, words: El, end: El) -> El {
    if fleet::narrow(s, pane) {
        card.child(words).child(line().min_w(0.).child(end))
    } else {
        card.child(
            line()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(words)
                .child(end),
        )
    }
}
