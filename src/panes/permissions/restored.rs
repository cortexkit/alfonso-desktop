//! A restored inventory can contain permissions the person already removed.
//! The date describes the snapshot, not the later moment the service saw it.

use super::{App, Component, Data, InWindow, Model, S16, Target, icon, icons, screen_reader};
use crate::source::permission_reads::paired::dismissal;
use crate::ui::{
    action::{self, Size, Weight},
    scale::{BODY, RADIUS_CARD, S8, S12},
};
use alfonso_core::{panes::permissions::elsewhere::There, wire::permissions::Restored};
use rune::{El, Tx, col, row, text};

pub(super) struct Card {
    pub words: String,
    machine: Option<String>,
    notice: Restored,
    target: Option<dismissal::Target>,
}

pub(super) fn cards(s: &InWindow, others: &[There<'_>]) -> Vec<Card> {
    let local = (None, "this computer", &*s.data.permissions);
    std::iter::once(local)
        .chain(others.iter().map(|one| (Some(one.machine), one.name, one.held)))
        .filter_map(|(machine, name, held)| {
            let notice = held.inventory.as_ref()?.restored?;
            let date = i64::try_from(notice.to_ms).ok().and_then(|ms| s.zone().at(ms));
            let from = date.map_or_else(|| "an earlier backup".to_owned(), |d| d.format("%-d %B %Y").to_string());
            Some(Card {
                words: format!("The permissions on {name} were restored from {from}. Some that you removed since then may be back."),
                machine: machine.map(str::to_owned),
                notice,
                target: dismissal::Target::for_notice(&s.data, machine, notice),
            })
        })
        .collect()
}

impl Card {
    pub(super) fn key(&self, pane: u64) -> String {
        format!(
            "permission-restored-{pane}-{}-{}-{}-{:?}",
            self.machine.as_deref().unwrap_or("here"),
            self.notice.noticed_at_ms,
            self.notice.to_ms,
            self.target.as_ref().map(dismissal::Target::binding)
        )
    }

    pub(super) fn draw(&self, s: &App, pane: u64) -> El {
        let p = &s.palette;
        let key = format!("dismiss-{}", self.key(pane));
        let mut button = action::button(
            p,
            "Dismiss",
            Weight::Plain,
            Size::Compact,
            self.target.is_some(),
        )
        .key(key.clone())
        .press_on_return()
        .keyboard_focus_only();
        if let Some(target) = self.target.clone() {
            let summary = format!("Dismiss this notice: {}", self.words);
            button = button
                .focusable(true)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if tx.key_repeat() || !target.current(&s.data) {
                        return;
                    }
                    let press = s.press_kind(&key, tx);
                    let before = target.clone();
                    let arrived = target.clone();
                    let send = target.clone();
                    screen_reader::perform(
                        s,
                        tx,
                        "permissions-dismiss",
                        summary.clone(),
                        press,
                        Target::new(
                            move |s, owner| {
                                let window = s.windows.get(owner);
                                (window.dialog.is_none()
                                    && window.menu.is_none()
                                    && !super::history::active(s, owner, pane)
                                    && s.shown_panes(owner)
                                        .contains(&(pane, Component::Permissions))
                                    && before.current(&s.data))
                                .then(|| before.operation())
                            },
                            move |data: &Data, _: &Model| arrived.current(data),
                        ),
                        move |s, _| send.send(s),
                    );
                });
        }
        row()
            .w_full()
            .min_w(0.)
            .px(S12)
            .py(S12)
            .gap(S8)
            .items_start()
            .radius(RADIUS_CARD)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
            .child(icon(&icons::TRIANGLE_ALERT, S16, p.warn))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(S8)
                    .items_start()
                    .child(
                        text(self.words.clone())
                            .font(BODY)
                            .color(p.ink)
                            .w_full()
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(button),
            )
    }
}
