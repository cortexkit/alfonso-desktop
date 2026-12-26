//! Reviews for 1, 6, 7 and 64 computers, each with a long name, at the smallest
//! window size, 980 by 640, with Allow offered by the grant driver after a
//! synthetic recorder answered the filing computer's status read. The footer stays
//! whole and pinned while the body scrolls, every computer comes whole into sight
//! on the way with its name uncut and spoken, the warning that a listed computer
//! may apply the approval later ends the footer only when two or more are listed,
//! and the keyboard reaches both answers.

use alfonso_core::grant_review::edit_fixture;

use super::native::{assert_footer_whole, assert_later_last, element, inside};
use super::*;
use crate::source::approval_key::card_demand::integration::grant_answers::keys as keyboard;

const BODY: &str = "approval-card-scroll";

/// The name of computer `index`: long, though short enough that its label
/// fits this computer's check of the person.
fn long_name(index: usize) -> String {
    format!("Studio workstation by the long north window {index:02}")
}

/// The served one-repository review for `count` computers, each with a
/// long name. The payload, its signed record and the card the review shows
/// are changed together, as the producer makes them.
fn for_computers(count: usize) -> Value {
    let mut record = card(ID);
    edit_fixture(&mut record, |payload, card, signed| {
        let ids: Vec<String> = (0..count)
            .map(|index| format!("{}{}", 10_000_000 + index, "0".repeat(24)))
            .collect();
        payload["computers"] = json!(ids);
        signed["computers"] = json!(ids);
        card["computers"] = ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                json!({
                    "machine_id": id,
                    "name": long_name(index),
                    "name_source": "paired",
                    "clash": false,
                    "short_id": &id[..8],
                })
            })
            .collect();
    });
    record
}

/// How far down the review's body is scrolled.
fn scrolled(w: &Window) -> f64 {
    w.rt.scroll_offset_f64(BODY)
        .expect("the review's body scrolls")
        .1
}

/// Whether the element `key` stands whole inside the body's viewport.
fn whole_in_body(w: &Window, key: &str) -> bool {
    let (Some(item), Some(body)) = (element(w, key), element(w, BODY)) else {
        return false;
    };
    let [_, top, _, high] = item.rect;
    let [_, body_top, _, body_high] = body.rect;
    top >= body_top - 0.5 && top + high <= body_top + body_high + 0.5
}

/// Scrolls the body down from its top a little at a time, checking on the
/// way that the footer stays whole and pinned, until each of the `count`
/// computers has come whole into sight with its name uncut and spoken.
fn assert_every_computer_reached(w: &mut Window, count: usize) {
    let mut reached = std::collections::BTreeSet::new();
    w.rt.update(|_, tx| tx.scroll_to_y(BODY, 0.));
    w.rt.frame(0.);
    let mut stuck = 0;
    for _ in 0..400 {
        assert_footer_whole(w, &format!("{count} computers"));
        for index in 0..count {
            let key = format!("permission-computer-{index}");
            if !whole_in_body(w, &key) {
                continue;
            }
            let name = long_name(index);
            let line = element(w, &key).expect("the computer is drawn");
            assert!(
                line.label
                    .as_deref()
                    .is_some_and(|said| said.contains(&name)),
                "computer {index} is spoken as {:?}",
                line.label
            );
            let words = inside(w, &key)
                .into_iter()
                .find(|element| {
                    element
                        .text
                        .as_deref()
                        .is_some_and(|text| text.contains(&name))
                })
                .unwrap_or_else(|| panic!("computer {index} doesn't show its name"));
            assert!(!words.text_cut, "computer {index}'s name is cut");
            reached.insert(index);
        }
        if reached.len() == count {
            return;
        }
        let before = scrolled(w);
        let to = before as f32 + 80.;
        w.rt.update(move |_, tx| tx.scroll_to_y(BODY, to));
        w.rt.frame(0.);
        w.rt.frame(0.);
        if scrolled(w) - before < 0.5 {
            stuck += 1;
            assert!(
                stuck < 3,
                "scrolling never showed computers {:?} whole",
                (0..count)
                    .filter(|index| !reached.contains(index))
                    .collect::<Vec<_>>()
            );
        } else {
            stuck = 0;
        }
    }
    panic!("the body never reached its end");
}

#[test]
fn reviews_for_1_6_7_and_64_computers_show_every_long_name_beside_a_pinned_footer() {
    for count in [1, 6, 7, 64] {
        let (mut w, _a, _) = Window::paired(false);
        w.rt.set_viewport((980., 640.), 1.);
        let body = list_of(&for_computers(count));
        w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
        w.open(ID);
        w.until("Allow for the checked review", allow);
        w.rt.frame(0.);
        let computers = w.state().data.approvals.cards[ID]
            .grant_review()
            .expect("a checked review")
            .records()[0]
            .card()
            .computers
            .len();
        assert_eq!(computers, count);
        assert_later_last(&w);
        assert_eq!(
            element(&w, "permission-later").is_some(),
            count >= 2,
            "{count} computers"
        );
        assert_every_computer_reached(&mut w, count);
        crate::screen_tests::read_card(&mut w.rt);
        for (key, said) in [
            (
                "permission-answer-1",
                "Allow, then verify it\u{2019}s you, 1",
            ),
            ("permission-answer-2", "Decline, 2"),
        ] {
            keyboard::tab_to(&mut w, key);
            let control = element(&w, key).expect("the answer");
            assert_eq!(control.label.as_deref(), Some(said));
            assert_eq!(control.role, "button");
        }
    }
}
