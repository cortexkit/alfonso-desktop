//! Runs with the same id and start time on two computers, as a window
//! receives them on consecutive pages. Recorded replies replace live reads.

use super::*;
use crate::shown::{Change, ShownBy};
use alfonso_core::wire::analytics::computers::Computers;
use alfonso_core::wire::runs::v2::{self, ScopedRead};
use serde_json::{Value, json};

const LINK: live::Link = live::Link {
    connection: 7,
    epoch: 14,
};
const SIGHT: live::Sight = live::Sight::Shown(Ok(v2::Range {
    from_ms: 0,
    to_ms: 3_600_000,
}));

fn replies(name: &str) -> Vec<Value> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/analytics-fleet-v1/cases.json"
    ))
    .unwrap();
    fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()["exchanges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["reply"].clone())
        .collect()
}

fn load(s: &mut App, partial: bool) {
    runs_scenes::runs_tab(s);
    s.data.analytics.set_computers(Computers::All);
    let window = s.windows.first_id();
    let analytics = &s.data.analytics;
    let receipt = live::Receipt {
        analytics,
        sight: SIGHT,
        link: Some(LINK),
        sent: LINK,
    };
    ShownBy::apply(&mut s.data.runs_tab, |held| {
        let live = &mut held.live;
        let clock = std::time::Instant::now();
        live.sync_scoped(vec![(window, SIGHT)], Some(LINK), analytics);
        let pages = replies("runs-interleaved-two-page-walk-with-tie");
        assert_eq!(pages.len(), 2);
        for (i, mut page) in pages.into_iter().enumerate() {
            if i == 1 {
                live.window_mut(window).in_sight(1..3);
                if partial {
                    // The second computer went offline after the first page.
                    let result = &mut page["result"];
                    result["computers"][1] = json!({
                        "computer":"b".repeat(32), "included":false, "name":null, "reason":"offline"
                    });
                    result["rows"]
                        .as_array_mut()
                        .unwrap()
                        .retain(|r| r["key"]["computer"] == "a".repeat(32));
                    result["totals"]["executions"] = 3.into();
                }
            }
            let [(owner, ScopedRead::Page(ticket, request))]: [_; 1] =
                live.scoped_reads(clock).try_into().unwrap()
            else {
                panic!("expected one list page")
            };
            assert_eq!(owner, window);
            let page =
                v2::ScopedListPage::decode(&serde_json::to_vec(&page).unwrap(), &request).unwrap();
            assert!(live.apply_scoped_page(&window, &receipt, ticket, Ok(page), clock));
        }
        Change::Keys(vec![window])
    });
}

#[test]
fn tied_rows_name_the_owner_and_detail_uses_its_own_answer() {
    let (mut rt, pane) = window(|s| load(s, false), (1400., 970.));
    assert!(shows(&rt, "Includes This computer and Desktop."));
    let listing = runs_tab::window(&rt.state, rt.state.windows.first_id())
        .unwrap()
        .listing()
        .unwrap();
    assert_eq!(listing.len(), 6);
    let keys: Vec<_> = listing
        .rows()
        .skip(2)
        .take(2)
        .map(|row| row.key.clone())
        .collect();
    assert_eq!(keys[0].id, keys[1].id);
    assert_ne!(keys[0].computer, keys[1].computer);
    let rows = keys
        .iter()
        .zip(["This computer", "Desktop"])
        .map(|(key, name)| {
            // The virtual list can supply the execution key itself in place
            // of the element's own key. Both identify the same row.
            let id = super::super::run_key(pane, key);
            let own = format!("{id}-row");
            let row = rt
                .elements()
                .into_iter()
                .find(|e| {
                    !e.exiting
                        && e.role == "row"
                        && (e.key.as_deref() == Some(&id) || e.key.as_deref() == Some(&own))
                })
                .unwrap_or_else(|| panic!("expected row {id}"));
            assert!(row.label.unwrap().split(", ").any(|part| part == name));
            let [_, y, _, h] = row.rect;
            assert!(
                rt.elements().iter().any(|e| !e.exiting
                    && e.text.as_deref() == Some(name)
                    && e.visible[3] > 0.
                    && e.rect[1] >= y
                    && e.rect[1] + e.rect[3] <= y + h + 0.5),
                "{name} in {id}"
            );
            row.rect
        })
        .collect::<Vec<_>>();
    assert!(rows[0][1] < rows[1][1]);
    click(&mut rt, rows[1]);
    settle(&mut rt, 3);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        let receipt = live::Receipt {
            analytics: &s.data.analytics,
            sight: SIGHT,
            link: Some(LINK),
            sent: LINK,
        };
        ShownBy::apply(&mut s.data.runs_tab, |held| {
            let [(owner, ticket, request)]: [_; 1] =
                held.live.scoped_detail_reads().try_into().unwrap();
            assert_eq!(owner, window);
            assert_eq!(request.params().unwrap()["key"], json!(keys[1]));
            let mut answer = replies("runs-forwarded-detail").remove(0);
            answer["result"]["computers"][1]["name"] = "Workshop".into();
            let detail =
                v2::ScopedDetail::decode(&serde_json::to_vec(&answer).unwrap(), &request).unwrap();
            assert!(
                held.live
                    .apply_scoped_detail(&window, &receipt, ticket, Ok(detail))
            );
            Change::Keys(vec![window])
        });
    });
    settle(&mut rt, 4);
    assert!(shows(&rt, "Workshop"));
    assert!(shows(&rt, "Includes This computer and Desktop."));
}

/// A list of computers that can't be read is not an empty report, and it
/// doesn't cost the person the runs of the computer they sit at.
#[test]
fn an_unread_list_of_computers_leaves_this_computers_runs_and_says_so() {
    let (rt, pane) = window(
        |s| {
            runs_scenes::runs_tab(s);
            let window = s.windows.first_id();
            let analytics = &mut s.data.analytics;
            analytics.set_computers(Computers::All);
            let clock = std::time::Instant::now();
            ShownBy::apply(&mut s.data.runs_tab, |held| {
                let refused = v2::Failure::Refused {
                    code: v2::Refusal::Other("fleet_unavailable".into()),
                    message: "ignored service detail".into(),
                };
                let sight = live::Sight::Shown(Ok(runs_scenes::RECORDED));
                let replies: [Result<Vec<u8>, v2::ScopedFailure>; 2] = [
                    Err(refused.into()),
                    Ok(runs_scenes::recorded_list(&[runs_scenes::PAID_FIRST])),
                ];
                for reply in replies {
                    held.live
                        .sync_scoped(vec![(window, sight)], Some(LINK), analytics);
                    let [(owner, ScopedRead::Page(ticket, request))]: [_; 1] =
                        held.live.scoped_reads(clock).try_into().unwrap()
                    else {
                        panic!("one read")
                    };
                    let receipt = live::Receipt {
                        analytics,
                        sight,
                        link: Some(LINK),
                        sent: LINK,
                    };
                    let reply = reply.and_then(|body| v2::ScopedListPage::decode(&body, &request));
                    held.live
                        .apply_scoped_page(&owner, &receipt, ticket, reply, clock);
                }
                Change::Keys(vec![window])
            });
        },
        (980., 640.),
    );
    let message = "Only this computer: the list of your computers couldn’t be read.";
    let note = top_of(&rt, message).expect("the line under the runs");
    let table = rect_of(&rt, &super::super::table_key(pane)).expect("this computer's runs");
    assert!(table[1] + table[3] <= note && table[3] > 0.);
    assert!(!shows(&rt, "Couldn’t read the list of computers."));
    assert!(!shows(&rt, "ignored service detail"));
}

#[test]
fn the_second_page_explains_a_missing_computer_below_the_table() {
    let (mut rt, pane) = window(|s| load(s, true), (980., 640.));
    let message = "Not included: Desktop is offline.";
    let note = top_of(&rt, message).expect("the first page gave the missing computer's name");
    assert!(note > 0. && note < 640.);
    let table = rect_of(&rt, &super::super::table_key(pane)).unwrap();
    assert!(table[1] + table[3] <= note && table[3] > 0.);
    assert!(!shows(&rt, "Includes This computer and Desktop."));
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(message))
    );
    let listing = runs_tab::window(&rt.state, rt.state.windows.first_id())
        .unwrap()
        .listing()
        .unwrap();
    assert_eq!(listing.len(), 3);
    assert!(listing.rows().all(|row| row.key.computer == "a".repeat(32)));
    let first = listing.rows().next().unwrap().key.clone();
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::edit(s, window, |runs| runs.select(first.clone()));
        let runs = runs_tab::window(s, window).unwrap();
        assert_eq!(runs.listing().unwrap().selected(), Some(&first));
        assert!(runs.shows_computers(&s.data.analytics));
        s.data.analytics.set_computers(Computers::This);
        s.data.analytics.set_computers(Computers::All);
        assert!(!crate::dialog::run_detail::open_in(
            s,
            s.windows.first_id(),
            pane
        ));
    });
    settle(&mut rt, 3);
    assert!(!shows(&rt, message));
    assert!(rect_of(&rt, &super::super::table_key(pane)).is_none());
}
