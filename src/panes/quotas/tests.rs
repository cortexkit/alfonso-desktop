use alfonso_core::model::Source;
use alfonso_core::wire::quota::{Event, reply};
use rune::{ElementInfo, Runtime};

use super::*;
use crate::holder::pane_key;
use crate::screen_tests::{labelled, recessed, rect_of, settle, top_of, window_of};

fn live_window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        crate::live_quotas_scene(s);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    rt
}

#[test]
fn quotas_draws_pinned_limits_credit_and_reset_marks_without_buttons() {
    let rt = live_window((1400., 820.));
    assert!(recessed(&rt, 2));
    let codex = rect_of(&rt, "quota-card-2-codex").expect("Codex card");
    let claude = rect_of(&rt, "quota-card-2-claude").expect("Claude card");
    assert_eq!(codex[1], claude[1], "the cards start side by side");
    assert!(codex[0] < claude[0]);
    for words in [
        "Shared · 5 hours · 1.4 of 2 used",
        "100% used · resets in 3h 25m",
        "Reading from 1 h ago: the provider isn’t answering",
        "No reading: the sign-in was refused",
        "+2 resets",
    ] {
        assert!(top_of(&rt, words).is_some(), "missing {words}");
    }
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|line| {
        line.starts_with("Synthetic subscription credit: 55,598.24 credits left · in the plan · expires ")
    })));
    for label in ["Hold to reset now", "Hold to reset the model weekly limit"] {
        assert!(
            labelled(&rt, label).is_none(),
            "unexpected page button {label}"
        );
    }

    let rt = live_window((760., 140.));
    assert!(!recessed(&rt, 2));
    assert!(rect_of(&rt, "quota-card-2-codex").is_none());
    assert!(top_of(&rt, "USAGE").is_some());
    assert!(top_of(&rt, "Codex 69% used").is_some());
}

#[test]
fn quota_keys_pick_every_account_in_order_without_sending() {
    let mut rt = live_window((1400., 820.));
    let rows = rules::account_rows(&rt.state.data.quotas);
    let selected = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|element| {
                element.item_selected
                    && element
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("quota-account-2-"))
            })
            .and_then(|element| element.key)
    };
    let press = |rt: &mut Runtime<App>, key| {
        let event = KeyEvent {
            key,
            mods: Mods::default(),
        };
        rt.key(event.clone());
        rt.frame(0.);
        rt.key_up(event);
        rt.frame(0.);
    };
    assert_eq!(selected(&rt), Some(row_key(2, &rows[0])));
    for id in rows.iter().skip(1) {
        press(&mut rt, Key::Down);
        assert_eq!(selected(&rt), Some(row_key(2, id)));
    }
    for id in rows.iter().rev().skip(1) {
        press(&mut rt, Key::Up);
        assert_eq!(selected(&rt), Some(row_key(2, id)));
    }
    press(&mut rt, Key::Text("u".into()));
    assert_eq!(selected(&rt), Some(row_key(2, &rows[0])));
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(top_of(&rt, "Resetting…").is_none());
}

#[test]
fn quota_window_distinguishes_unread_refused_empty_and_older_readings() {
    let mut rt = window_of((1400., 1200.));
    rt.update(|s, _| crate::pane_alone(s, Component::Quotas));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(!recessed(&rt, 2));
    assert!(rect_of(&rt, "quota-card-2-codex").is_none());
    rt.update(|s, _| s.model.source = Source::Live);
    rt.frame(0.);
    assert!(top_of(&rt, "Reading…").is_some());
    rt.update(|s, _| {
        s.data
            .apply_quota(Event::Failed("the read was refused".into()))
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Quotas are unavailable: the read was refused").is_some());
    rt.update(|s, _| {
        s.data
            .apply_quota(Event::Read(reply(br#"{"result":[]}"#).unwrap()))
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Usage Limits has no quota readings yet.").is_some());
    rt.update(|s, _| crate::live_quota_readings(s));
    rt.frame(0.);
    assert!(rect_of(&rt, "quota-card-2-codex").is_some());
    let stands = |rt: &Runtime<App>| {
        ["quota-card-2-codex", "quota-spending-line"].map(|key| rect_of(rt, key))
    };
    let before = stands(&rt);
    rt.update(|s, _| {
        s.data
            .apply_quota(Event::Failed("the read was refused".into()))
    });
    rt.frame(0.);
    assert_eq!(stands(&rt), before, "nothing moves for the line");
    assert!(
        top_of(
            &rt,
            "Showing the last reading. The latest refresh failed: the read was refused"
        )
        .is_some()
    );
    assert!(rect_of(&rt, "quota-card-2-codex").is_some());
}

#[test]
fn the_quotas_title_stands_over_the_centred_cards_not_at_the_panes_edge() {
    // One column of cards is narrower than this pane and sits in its middle.
    let rt = live_window((900., 700.));
    let column = rect_of(&rt, "quota-scroll-2").expect("the cards' column");
    let sheet = rect_of(&rt, &pane_key(2)).expect("the pane");
    assert!(
        column[0] - sheet[0] > 4.,
        "the column is centred, so it starts inside the pane's edge"
    );
    let title = rt
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some("USAGE") && !element.exiting)
        .expect("the header's title");
    assert!(
        (title.rect[0] - (column[0] + GUTTER)).abs() < 0.5,
        "the title starts where the cards do: {} against {}",
        title.rect[0],
        column[0] + GUTTER
    );
}

#[test]
fn the_usage_page_says_where_the_spending_limits_are() {
    let rt = live_window((1400., 820.));
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("quota-spending-line"))
        .and_then(|e| e.text)
        .expect("the line pointing to Spending");
    assert_eq!(
        line,
        "Money charged per use isn\u{2019}t listed. Its spending limits are in Analytics, under Budgets."
    );
}

/// A pane showing one of insula's samples of pools a provider doesn't
/// measure.
fn unmetered_window(bytes: &'static [u8]) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Quotas);
        s.model.source = Source::Live;
        s.data.apply_quota(Event::Read(reply(bytes).unwrap()));
    });
    settle(&mut rt, 3);
    rt
}

/// Where `words` stand inside the row of the Antigravity account `account`.
fn inside_row(rt: &Runtime<App>, account: &str, words: &str) -> bool {
    let id = AccountId::named("antigravity", account);
    let row = rect_of(rt, &row_key(2, &id)).expect("the account's row");
    top_of(rt, words).is_some_and(|top| top >= row[1] && top < row[1] + row[3])
}

#[test]
fn quotas_draws_unmetered_pools_by_name_with_words_where_a_bar_goes() {
    let rt = unmetered_window(include_bytes!(
        "../../../fixtures/insula-unmetered-v1-pretag/usage-get-unmetered.json"
    ));
    assert!(rect_of(&rt, "quota-card-2-antigravity").is_some());
    for words in [
        "Gemini Models",
        "Quota unknown",
        "Third-Party Models",
        "Pay as you go",
    ] {
        assert!(
            inside_row(&rt, "member@example.com", words),
            "{words} is not on the account's row"
        );
    }
    assert!(inside_row(
        &rt,
        "personal@example.com",
        "Gemini Models weekly"
    ));
    // The tile's summary is the one window's.
    assert!(top_of(&rt, "42% used").is_some());

    let rt = unmetered_window(include_bytes!(
        "../../../fixtures/insula-unmetered-v1-pretag/usage-get-unknown-charge.json"
    ));
    assert!(inside_row(&rt, "member@example.com", "Gemini Models"));
    // Once on the row and once as the tile's line.
    let said = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some("Pay as you go"))
        .count();
    assert_eq!(said, 2);
    assert!(top_of(&rt, "Nothing reported").is_none());
}

/// A window with the Usage pane `width` points wide, tall enough to show
/// every row, with the readings `fill` puts in the app.
fn narrow_window(width: f32, fill: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1280., 3000.));
    rt.update(|s, _| {
        fill(s);
        scenes::beside(s, width);
    });
    settle(&mut rt, 3);
    let pane = rect_of(&rt, &pane_key(2)).expect("the pane");
    assert_eq!(pane[2], width, "the pane's own width");
    rt
}

/// The pinned readings a day before their five-hour limits start over, so
/// the words of a used-up one are as long as they get.
fn a_day_ahead(s: &mut App) {
    crate::live_quota_readings(s);
    s.model.now = chrono::DateTime::parse_from_rfc3339("2026-01-14T17:01:00Z")
        .unwrap()
        .timestamp_millis();
}

fn drawn_in(rt: &Runtime<App>, [x, y, w, h]: [f32; 4]) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            let [mid_x, mid_y] = [e.rect[0] + e.rect[2] / 2., e.rect[1] + e.rect[3] / 2.];
            !e.exiting && mid_x > x && mid_x < x + w && mid_y > y && mid_y < y + h
        })
        .collect()
}

/// Whether nothing of `e` is cut off, and it keeps to the inside of `card`.
fn whole(e: &ElementInfo, card: [f32; 4]) -> bool {
    let [left, right] = [card[0] + 1. + CARD_X, card[0] + card[2] - 1. - CARD_X + 0.5];
    !e.text_cut
        && e.rect[0] >= left
        && e.rect[0] + e.rect[2] <= right
        && e.visible[2] >= e.rect[2] - 0.5
        && e.text_size.is_none_or(|[w, _]| w <= e.rect[2] + 0.5)
}

/// The rows of the pane's accounts as core gives them, each with where its
/// card stands and what is drawn in the row.
fn rows_drawn(rt: &Runtime<App>, width: f32) -> Vec<(Account, [f32; 4], Vec<ElementInfo>)> {
    let s = &rt.state;
    let now = s.fleet_model().now;
    let View::Cards(shown) = rules::view(&s.data.quotas, now, [width, 3000.], GUTTER, s.zone())
    else {
        panic!("the pane shows cards");
    };
    shown
        .columns
        .into_iter()
        .flatten()
        .flat_map(|card| {
            let at = rect_of(rt, &format!("quota-card-2-{}", card.provider)).expect("the card");
            card.accounts.into_iter().map(move |account| (account, at))
        })
        .map(|(account, card)| {
            let row = rect_of(rt, &row_key(2, &account.id)).expect("the account's row");
            (account, card, drawn_in(rt, row))
        })
        .collect()
}

#[test]
fn every_limit_is_whole_and_inside_its_card_at_any_width_of_the_pane() {
    let unmetered: fn(&mut App) = unmetered_scene;
    for (width, stacked) in [
        (240., true),
        (292., true),
        (330., true),
        (380., true),
        (500., false),
    ] {
        for fill in [a_day_ahead, unmetered] {
            let rt = narrow_window(width, fill);
            let mut limits = 0;
            for (account, card, drawn) in rows_drawn(&rt, width) {
                let says = |words: &str| {
                    let said: Vec<_> = drawn
                        .iter()
                        .filter(|e| e.text.as_deref() == Some(words))
                        .collect();
                    assert!(!said.is_empty(), "{width}: {words:?} is not drawn");
                    for e in said {
                        assert!(
                            whole(e, card),
                            "{width}: {words:?} is cut or outside its card, at {:?} in {card:?}",
                            e.rect
                        );
                    }
                };
                let bars: Vec<_> = drawn
                    .iter()
                    .filter(|e| e.fill == rt.state.palette.sheet_3 && e.rect[3] == 5.)
                    .collect();
                assert_eq!(bars.len(), account.limits.len(), "{width}: a bar per limit");
                for bar in bars {
                    assert!(
                        bar.rect[2] >= 48. && whole(bar, card),
                        "{width}: a bar is at {:?} in {card:?}",
                        bar.rect
                    );
                }
                for limit in &account.limits {
                    limits += 1;
                    says(&limit.name);
                    if stacked {
                        says(&limit.share);
                        limit.resets.iter().for_each(|line| says(line));
                    } else {
                        says(&limit.line);
                    }
                }
                for pool in &account.unmetered {
                    says(&pool.name);
                    says(pool.line);
                }
                for credit in &account.credit {
                    says(credit.name);
                    says(&credit.line);
                }
            }
            assert!(limits > 0, "{width}: the readings hold limits");
        }
    }
}

#[test]
fn a_narrow_pane_puts_a_limits_bar_under_its_name_and_share_and_its_reset_under_that() {
    let rt = narrow_window(240., a_day_ahead);
    let rows = rows_drawn(&rt, 240.);
    let (_, card, drawn) = rows
        .iter()
        .find(|(account, ..)| account.name == "exhausted@example.com")
        .expect("the account with a used-up limit");
    let find = |words: &str| {
        drawn
            .iter()
            .find(|e| e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("{words:?} is not drawn"))
    };
    let (name, share, resets) = (
        find("5 hours"),
        find("100% used"),
        find("Resets in 23h 59m"),
    );
    let bar = drawn
        .iter()
        .find(|e| e.fill == rt.state.palette.sheet_3 && e.rect[3] == 5.)
        .expect("the first limit's bar");
    let bottom = |e: &ElementInfo| e.rect[1] + e.rect[3];
    let right = |e: &ElementInfo| e.rect[0] + e.rect[2];
    // The card's inside, which the row's own room hangs over.
    let row = card[2] - 2. * (1. + CARD_X);
    assert!(
        (bar.rect[2] - row).abs() < 0.5,
        "the bar takes the whole row: {} of {row}",
        bar.rect[2]
    );
    assert_eq!(name.rect[1], share.rect[1], "one line");
    assert_eq!(name.rect[0], bar.rect[0]);
    assert!((right(share) - right(bar)).abs() < 0.5);
    assert!((bar.rect[1] - bottom(share) - S4).abs() < 0.5);
    assert!((resets.rect[1] - bottom(bar) - S4).abs() < 0.5);
    assert_eq!(resets.rect[0], bar.rect[0]);
    let danger = Some(rt.state.palette.danger);
    assert_eq!(share.text_color, danger, "a used-up limit's words are red");
    assert_eq!(resets.text_color, danger);
}

#[test]
fn a_provider_named_limit_is_whole_on_one_line_in_a_wide_pane() {
    let rt = unmetered_window(include_bytes!(
        "../../../fixtures/insula-unmetered-v1-pretag/usage-get-unmetered.json"
    ));
    let name = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Gemini Models weekly"))
        .expect("the limit's name");
    assert!(!name.text_cut, "the name is cut at {:?}", name.rect);
    let words = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|words| words.starts_with("42% used \u{b7} resets in "))
        })
        .expect("a wide pane keeps the share and the reset in one line");
    assert_eq!(words.rect[1], name.rect[1], "on the name's line");
}

/// A label stands at the first line of its value, also where that takes two,
/// and every line of a card starts where its name does.
#[test]
fn labels_stand_at_the_first_line_and_at_the_cards_edge() {
    // How wide the words are is the system's typeface's to say, so one of
    // several widths wraps them.
    let mut wrapped = 0;
    for width in [1200., 1120., 1040., 980.] {
        let rt = live_window((width, 900.));
        let elements = rt.elements();
        let texts = || elements.iter().filter(|e| !e.exiting && e.text.is_some());
        for credit in texts().filter(|e| e.text.as_deref() == Some("Credit")) {
            let value = texts()
                .filter(|e| e.rect[0] > credit.rect[0] + credit.rect[2] - 0.5)
                .find(|e| {
                    e.rect[1] <= credit.rect[1] + 1. && credit.rect[1] < e.rect[1] + e.rect[3]
                })
                .expect("the credit's words");
            assert!(
                (value.rect[1] - credit.rect[1]).abs() <= 0.5,
                "{value:?} {credit:?}"
            );
            wrapped += usize::from(value.rect[3] > 1.5 * credit.rect[3]);
        }
    }
    assert!(
        wrapped > 0,
        "one credit takes two lines at one of the widths"
    );

    let rt = live_window((1200., 900.));
    let elements = rt.elements();
    let texts = || elements.iter().filter(|e| !e.exiting && e.text.is_some());

    for (account, card) in rows_drawn(&rt, 1200.)
        .iter()
        .map(|(account, card, _)| (account, card))
    {
        let name = texts()
            .find(|e| e.text.as_deref() == Some(&account.name))
            .expect("the account's name");
        let edge = card[0] + 1. + CARD_X;
        assert!((name.rect[0] - edge).abs() <= 0.5, "{name:?} at {edge}");
    }
}

/// The tiles and the rows under them count one thing: what is used, with the
/// bar filled from the left by as much.
#[test]
fn a_tile_and_its_rows_say_what_is_used() {
    let rt = live_window((1200., 900.));
    assert!(!rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.ends_with("% left") || text.contains(" of 2 left"))
    }));
    let View::Cards(shown) = rules::view(
        &rt.state.data.quotas,
        rt.state.fleet_model().now,
        [1200., 900.],
        GUTTER,
        rt.state.zone(),
    ) else {
        panic!("the pane shows cards");
    };
    let mut said = 0;
    for tile in &shown.tiles {
        let (Some(figure), Some(bar)) = (&tile.figure, &tile.bar) else {
            continue;
        };
        said += 1;
        assert!(figure.ends_with("% used"), "{figure}");
        let percent: f64 = figure.trim_end_matches("% used").parse().unwrap();
        assert!(
            (bar.fraction * 100. - percent).abs() <= 0.5,
            "{figure} {bar:?}"
        );
        assert!(top_of(&rt, &tile.line).is_some(), "{}", tile.line);
        assert!(tile.line.contains("reset"), "{}", tile.line);
    }
    assert!(said > 1);
}

/// What a screen reader hears under `node`, in order.
fn heard(node: &serde_json::Value, out: &mut Vec<String>) {
    for child in node["children"].as_array().into_iter().flatten() {
        out.push(format!("{} {}", child["role"], child["name"]));
        heard(child, out);
    }
}

fn node_at<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| node_at(child, key))
}

#[test]
fn a_screen_reader_hears_the_same_of_a_limit_in_either_form() {
    let said = |width| {
        let rt = narrow_window(width, a_day_ahead);
        let tree = rt.accessibility_json();
        rules::account_rows(&rt.state.data.quotas)
            .iter()
            .map(|id| {
                let mut out = Vec::new();
                heard(node_at(&tree, &row_key(2, id)).expect("the row"), &mut out);
                out
            })
            .collect::<Vec<_>>()
    };
    let (narrow, wide) = (said(240.), said(500.));
    assert_eq!(narrow, wide);
    assert!(
        wide.iter()
            .flatten()
            .any(|words| words == "\"label\" \"100% used \u{b7} resets in 23h 59m\""),
        "{wide:?}"
    );
}
