//! A media rule's facts, opened from its amount in the Generated media
//! section: its allowance, what the Spending Tracker counted toward it
//! (charged, held and estimated), what is left and when it resets. The
//! facts follow the status as it is read again; once the section no longer
//! shows a balance for the rule the dialog closes.

use alfonso_core::panes::spending::media::view::{self, Facts};
use rune::{El, col, el, row};

use super::super::{Foot, Frame, Ground, Head, Weight, form_button};
use crate::panes::analytics::budget_media;
use crate::state::{App, InWindow};
use crate::ui::scale::{BODY, BUDGETS_DIALOG, RADIUS_CARD, S4, S8, S10, S12, S16, TEXT, TITLE};

/// The dialog's Done.
pub(crate) const DONE: &str = "budget-media-facts-done";

/// The width of a fact's name, beside its value.
const LABEL_WIDTH: f32 = 100.;

fn words_in(value: impl Into<String>, style: rune::TextStyle, ink: rune::Color) -> El {
    rune::text(value.into()).font(style).color(ink)
}

/// Rule `rule`'s facts as the section shows its balance now.
fn of(s: &App, rule: &str) -> Option<Facts> {
    let shown = budget_media::shown(s);
    let row = shown.section.rows.iter().find(|row| row.id == rule)?;
    let tracker = match s.data.spending.read.as_ref() {
        Some(Ok(read)) => read.status.time_zone.clone(),
        _ => None,
    };
    let viewer = alfonso_core::analytics::spend::zone();
    view::facts(row, tracker.as_deref(), &viewer)
}

pub(super) fn draw(s: &InWindow, rule: &str, pane: u64) -> Frame {
    let p = &s.palette;
    let facts = of(s, rule);
    let title = facts
        .as_ref()
        .map_or_else(|| view::SECTION.to_owned(), |facts| facts.title.clone());
    let mut body = col().w_full().min_w(0.).padding(S16).gap(S12);
    if let Some(facts) = &facts {
        body = body
            .child(words_in(&facts.place, TEXT, p.ink_3).min_w(0.).wrap())
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .children(facts.facts.iter().map(|fact| {
                        let style = if fact.strong { TITLE } else { BODY };
                        row()
                            .w_full()
                            .min_w(0.)
                            .gap(S12)
                            .items_baseline()
                            .role("text")
                            .label(format!("{}: {}", fact.label, fact.value))
                            .child(
                                words_in(fact.label, TEXT, p.ink_2)
                                    .w(LABEL_WIDTH)
                                    .a11y_hidden(),
                            )
                            .child(
                                words_in(&fact.value, style, p.ink)
                                    .min_w(0.)
                                    .wrap()
                                    .a11y_hidden(),
                            )
                    })),
            )
            .child(
                el().w_full()
                    .min_w(0.)
                    .px(S12)
                    .py(S10)
                    .radius(RADIUS_CARD)
                    .fill(p.sheet_2)
                    .child(
                        col().w_full().min_w(0.).gap(S4).children(
                            facts
                                .notes
                                .iter()
                                .map(|note| words_in(*note, TEXT, p.ink_2).min_w(0.).wrap()),
                        ),
                    ),
            );
    }
    let mut foot = Foot::new([]);
    let id = rule.to_owned();
    foot.actions.push(form_button(
        s,
        DONE,
        alfonso_core::panes::spending::DONE,
        Weight::Primary,
        move |s, tx| {
            // Only this rule's facts, on top in this window, close.
            let on_top = matches!(
                &*s.windows.get(tx.window_key()).dialog,
                Some(crate::dialog::Dialog::Budget(opened))
                    if matches!(&**opened, super::Opened::Facts { rule, .. } if *rule == id)
            );
            if on_top {
                crate::dialog::close(s, tx);
                crate::ui::focus_when_shown(tx, budget_media::usage_key(pane, &id));
            }
        },
    ));
    Frame {
        width: BUDGETS_DIALOG,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}
