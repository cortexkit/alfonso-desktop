//! An Alfonso's timeline: what it did and what reached it, newest first.

use alfonso_core::model::{Agent, Event};
use alfonso_core::panes::timeline::{self as rules, Mark, Row};
use rune::{El, KeyEvent, ScrollFade, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{Drawn, room};
use crate::palette::Palette;
use crate::state::App;
use crate::ui::scale::S10;
use crate::ui::{REGULAR, SEMIBOLD, label};

// The pane shares these insets with the other panes, so their contents line up.
const GUTTER: f32 = 14.;
const END: f32 = 14.;
const STRIP_GAP: f32 = 12.;
const CARD_Y: f32 = 10.;
const ROW_LINE: f32 = 20.;
const FADE: f32 = 18.;

/// The timeline has no selection or open groups. Rune keeps its scroll position.
#[derive(Default)]
pub struct State;

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &App, pane: u64, agent: &Agent) -> Option<Drawn> {
    // Live, a timeline not read yet is not an empty one.
    let Some(events) = s.agent_model(&agent.id).timeline() else {
        let why = s.data.details_notice(&agent.id);
        return Some(super::notice(
            s,
            pane,
            crate::views::Component::Timeline,
            &why,
        ));
    };
    let bare = room(pane).is_some_and(|[_, height]| rules::is_strip(height));
    let body = if bare {
        strip(events, s.fleet_model().now, &s.palette)
    } else {
        list(pane, events, &agent.name, s.fleet_model().now, &s.palette)
    };
    Some(Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare,
        trailing: None,
    })
}

fn strip(events: &[Event], now: i64, p: &Palette) -> El {
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center_y()
        .gap(STRIP_GAP)
        .px(GUTTER)
        .child(label(
            rules::CAPTION.to_ascii_uppercase(),
            10.5,
            SEMIBOLD,
            p.ink_3,
        ))
        .child(
            label(rules::strip_words(events, now), 12.5, REGULAR, p.ink_2)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
}

fn list(pane: u64, events: &[Event], name: &str, now: i64, p: &Palette) -> El {
    let key = format!("timeline-list-{pane}");
    let mut rows = col().w_full().px(GUTTER).pb(END);
    if let Some(empty) = rules::empty_list(events, name) {
        // In the scrolling list, inside its gutters and its padding at the
        // end.
        let room = super::empty_room(pane, &key, [2. * GUTTER, END]);
        rows = rows.child(super::empty(
            p,
            &crate::icons::CLOCK,
            &empty,
            room,
            |short| {
                el().py(CARD_Y).child(
                    text(short)
                        .font(TextStyle::new(12.5, REGULAR))
                        .color(p.ink_3)
                        .wrap(),
                )
            },
        ));
    }
    rows = rows.children(rules::rows(events, now).map(|event| event_row(event, p)));
    col()
        .key(key)
        .role("list")
        .label(rules::CAPTION)
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec::default())
        // Only an edge with more to read fades into the sheet.
        .scroll_fade(ScrollFade::strength(FADE).linear().full_at(0.5))
        .child(rows)
}

fn event_row(event: Row<'_>, p: &Palette) -> El {
    let color = match event.mark {
        Mark::Ask => p.ink,
        Mark::Status => p.ink_2,
        Mark::Other => p.ink_4,
    };
    row()
        .role("listitem")
        .label(format!("{}, {}", event.text, event.age))
        .w_full()
        .items_start()
        .gap(S10)
        .py(5.)
        .child(
            text(event.age)
                .font(TextStyle::new(11., REGULAR).lh(ROW_LINE))
                .color(p.ink_3)
                .nowrap()
                .w(28.),
        )
        // The dot sits on the first line's centre, even when the words wrap.
        .child(
            row()
                .h(ROW_LINE)
                .center_y()
                .child(el().size(6., 6.).radius(3.).fill(color)),
        )
        .child(
            text(event.text)
                .font(TextStyle::new(12.5, REGULAR).lh(ROW_LINE))
                .color(p.ink)
                .wrap()
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
}

/// The timeline has no row actions or pane keys.
pub fn key(_s: &mut App, _pane: u64, _agent: &str, _ev: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::screen_tests::{rect_of, settle, top_of, window_of};
    use crate::views::Component;

    const FIRST: &str = "“Real photos for the cakes” is done: Ava sent 23 JPGs";
    const SECOND: &str = "Paper sketch first, then a test page. Photos asked from Ava.";
    const LAST: &str = "Asked Ada: email the 48 shop regulars?";

    fn timeline_window(size: (f32, f32)) -> Runtime<App> {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(move |s, _| s.show_pane_alone(agent, Component::Timeline));
        rt.frame(0.);
        settle(&mut rt, 2);
        rt
    }

    #[test]
    fn short_window_replaces_the_list_with_a_strip() {
        let short = timeline_window((760., 156.));
        assert!(rect_of(&short, "pane-2").unwrap()[3] < 84.);
        assert!(rect_of(&short, "timeline-list-2").is_none());
        assert!(
            top_of(
                &short,
                "6m · “Real photos for the cakes” is done: Ava sent 23 JPGs"
            )
            .is_some()
        );
        assert!(top_of(&short, SECOND).is_none());

        let tall = timeline_window((520., 900.));
        assert!(rect_of(&tall, "timeline-list-2").is_some());
        let header = top_of(&tall, "TIMELINE").unwrap();
        let first = top_of(&tall, FIRST).unwrap();
        let second = top_of(&tall, SECOND).unwrap();
        let last = top_of(&tall, LAST).unwrap();
        assert!(header < first && first < second && second < last);
    }

    #[test]
    fn wheel_scrolls_timeline_rows_without_moving_the_header() {
        let mut rt = timeline_window((340., 420.));
        let [x, y, w, h] = rect_of(&rt, "timeline-list-2").unwrap();
        let head = top_of(&rt, "TIMELINE").unwrap();
        let second_before = top_of(&rt, SECOND).unwrap();
        assert!(second_before >= y && second_before < y + h);
        rt.wheel(x + w / 2., y + h / 2., -45.);
        rt.frame(0.);
        let second_after = top_of(&rt, SECOND).unwrap();
        assert!(second_after < second_before);
        assert_eq!(top_of(&rt, "TIMELINE"), Some(head));
    }
}
