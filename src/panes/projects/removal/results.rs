//! The results of a confirmed project removal, drawn from the core editor's
//! model (`alfonso_core::panes::projects::removal::editor::Results`): the
//! green check with the registration's title and subtitle, the heading (or
//! the warning band when deletions couldn't be sent), the tip while work
//! goes on, and one line with one mark for each checked group, section by
//! section. Every word comes from core; this file only lays them out.

use alfonso_core::panes::projects::removal::{
    editor::Results,
    outcome::{Entry, Icon, Section, words},
};
use rune::{Color, El, col, row, text};

use super::review::{CLOSE, button, plain};
use crate::{
    dialog::{self, Foot, Frame, Ground, Head},
    icons,
    palette::Palette,
    state::InWindow,
    ui::{
        icon,
        scale::{BODY, HEADING, LABEL, RADIUS_CONTROL, S4, S6, S8, S10, S12, S16, S24, TITLE},
    },
};

/// Wide enough for a status line and its mark side by side.
const WIDTH: f32 = 620.;
const MARK: f32 = 16.;

pub(super) fn draw(s: &InWindow, results: &Results) -> Frame {
    let p = &s.palette;
    let mut head = Head::new(s, results.title.clone());
    head.tile = Some(icon(&icons::CIRCLE_CHECK, S24, p.ok).a11y_hidden());
    head.subtitle = Some(results.subtitle.to_owned());
    let mut body = col()
        .key("removal-results")
        .padding(S16)
        .w_full()
        .min_w(0.)
        .gap(S16);
    if let Some(words) = results.registration_only {
        body = body.child(plain(words, BODY, p.ink_2));
    } else {
        body = body.child(summary(p, &results.summary));
    }
    body = body.children(
        results
            .sections
            .iter()
            .enumerate()
            .map(|(at, section)| draw_section(p, at, section, at + 1 < results.sections.len())),
    );
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.actions
        .push(button(s, CLOSE, "Close", dialog::close_pressed));
    Frame {
        width: WIDTH,
        label: results.title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// The heading, or the band saying some deletions were never sent, and the
/// tip while any computer is still working.
fn summary(p: &Palette, summary: &words::Summary) -> El {
    let tip = summary.tip.map(|tip| plain(tip, BODY, p.ink_2));
    match &summary.heading {
        words::Heading::NotSent { title, text } => col()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .child(
                row()
                    .key("removal-results-not-sent")
                    .w_full()
                    .min_w(0.)
                    .items_start()
                    .gap(S8)
                    .padding(S10)
                    .radius(RADIUS_CONTROL)
                    .fill(p.ask_wash)
                    .child(icon(&icons::TRIANGLE_ALERT, MARK, p.ask_ink).a11y_hidden())
                    .child(
                        col()
                            .min_w(0.)
                            .grow(1.)
                            .shrink()
                            .gap(S4)
                            .child(plain(title, HEADING, p.ink).role("heading"))
                            .child(plain(text, BODY, p.ink_2)),
                    ),
            )
            .children(tip),
        words::Heading::Plain(heading) => col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(
                plain(heading, HEADING, p.ink)
                    .key("removal-results-heading")
                    .role("heading"),
            )
            .children(tip),
        // No group was checked; the registration-only words stand instead.
        words::Heading::NothingChosen => col().children(tip),
    }
}

/// One section: its heading and one line per checked group. A section of
/// one group carries that group's mark beside the heading; otherwise each
/// line carries its own.
fn draw_section(p: &Palette, at: usize, section: &Section, rule: bool) -> El {
    let single = section.entries.len() == 1;
    let heading = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            plain(&section.heading, TITLE, p.ink)
                .role("heading")
                .grow(1.)
                .shrink(),
        )
        .children(
            single
                .then(|| mark(p, at, 0, &section.entries[0]))
                .flatten(),
        );
    col()
        .key(format!("removal-results-section-{at}"))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .pb(if rule { S12 } else { 0. })
        .border_sides([0., 0., if rule { 1. } else { 0. }, 0.], p.rule)
        .border_layout()
        .child(heading)
        .children(section.entries.iter().enumerate().map(|(index, entry)| {
            let line = plain(&words::status(entry), BODY, p.ink_2)
                .grow(1.)
                .shrink();
            if single {
                line
            } else {
                row()
                    .w_full()
                    .min_w(0.)
                    .items_start()
                    .gap(S12)
                    .child(line)
                    .children(mark(p, at, index, entry))
            }
        }))
}

/// The one mark of a group: its icon and its words, in the colour of what
/// it says. A group settled with nothing to report has none.
fn mark(p: &Palette, section: usize, index: usize, entry: &Entry) -> Option<El> {
    let words = entry.mark.text()?;
    let (glyph, ink, words_ink): (&'static rune::Icon, Color, Color) = match entry.mark.icon() {
        Icon::Warning => (&icons::CIRCLE_ALERT, p.ask_ink, p.ask_ink),
        Icon::Clock => (&icons::CLOCK, p.info, p.ink_2),
        Icon::Minus => (&icons::CIRCLE_MINUS, p.ink_2, p.ink_2),
        Icon::Check => (&icons::CIRCLE_CHECK, p.ok, p.ok),
    };
    Some(
        row()
            .key(format!("removal-results-mark-{section}-{index}"))
            .gap(S6)
            .center_y()
            .child(icon(glyph, MARK, ink).a11y_hidden())
            .child(text(words).font(LABEL).color(words_ink)),
    )
}
