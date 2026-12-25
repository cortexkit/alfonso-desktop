//! Presses drawn before something they showed changed, delivered as such a
//! press reaches the app; and the one change per tool that every window
//! waits out. Each press that must do nothing is paired with a fresh press
//! that goes out, so the stale one fails for the change alone.

use alfonso_core::gate::Gate;
use alfonso_core::panes::connections::tools::Choice;
use alfonso_core::panes::connections::tools::shared::Press;
use alfonso_core::panes::connections::tools::write::Action;
use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};

use super::super::actions::{choice_key, write};
use super::writes::{
    REMOVE, SEARCH, approvals, control, drafted, enabled, notice_shows, press, press_at,
    press_draft, sets, tools_with,
};
use super::*;

/// The press `action` on the row named `tool`, as the window keyed `key`
/// draws it now: what its control keeps until it is pressed.
fn drawn(rt: &Runtime<App>, key: Option<&str>, tool: &str, action: Action) -> Press {
    let s = &rt.state;
    let own = &s.windows.get(key).panes.catalog.tools;
    let view = s
        .data
        .connection_tools
        .shared
        .view(own.target.as_ref().expect("the window shows a target"))
        .expect("its list is held");
    let row = view
        .list()
        .and_then(|list| list.tools.iter().find(|row| row.name == tool))
        .expect("the row is listed");
    view.press(row, action, &own.local)
}

/// Delivers `press`, drawn earlier, as a press in the window keyed `key`
/// now, on the control keyed `control`.
fn deliver(rt: &mut Runtime<App>, key: Option<&'static str>, control: String, press: Press) {
    let pane = side_pane(&rt.state);
    rt.set_window_key(key);
    rt.update(move |s, tx| write(s, pane, &control, &press, tx));
    rt.set_window_key(None);
    frames(rt);
}

/// Turn off on Search, drawn in the first window now.
fn turn_off(rt: &Runtime<App>) -> (String, Press) {
    (
        control(rt, SEARCH, "turn-off"),
        drawn(rt, None, "search", Action::TurnOff),
    )
}

/// Delivers the stale Turn off, which must send nothing; then presses Turn
/// off as drawn now, which must send it once. `case` names the change.
fn stale_then_fresh(rt: &mut Runtime<App>, (key, stale): (String, Press), case: &str) {
    wait(rt, case, |rt| live(rt, "search"));
    deliver(rt, None, key, stale);
    assert_eq!(sets().len(), 0, "{case}: the stale press sent nothing");
    press_at(rt, SEARCH, "turn-off");
    assert_eq!(sets().len(), 1, "{case}: the fresh press went out");
}

/// A change to what the window shows, after which the press drawn before
/// it must do nothing.
type Change = (&'static str, fn(&mut Runtime<App>));

#[test]
fn a_press_drawn_before_the_target_or_the_row_changed_sends_nothing() {
    let cases: [Change; 9] = [
        ("the package version", |rt| {
            update(rt, |s| {
                catalog_version(s, LINEAR, "2.4.0", "2026-12-09T09:00:00Z");
                installed(s, |rows| {
                    rows.retain(|row| row["name"] != LINEAR);
                    add(rows, LINEAR, "plugin", "2.4.0");
                });
            });
        }),
        ("the credential", |rt| {
            plexus(|plexus| {
                plexus.overview = overview(|body| {
                    for connection in body["connections"].as_array_mut().unwrap() {
                        if connection["plugin"] == LINEAR {
                            connection["credential"] = json!("oauth:linear-2");
                        }
                    }
                    body["digest"] = json!(CHANGED);
                });
            });
            update(rt, |s| frame_for_test(s, CHANGED));
        }),
        ("the account", |rt| {
            plexus(|plexus| plexus.overview = another_account());
            update(rt, |s| frame_for_test(s, CHANGED));
        }),
        ("the vault's name for the sign-in", |rt| {
            update(rt, |s| {
                hold_rows(
                    s,
                    vec![account(
                        "oauth:linear",
                        "Linear (work)",
                        "person@example.com",
                    )],
                );
            });
        }),
        ("the plugin picked", |rt| {
            update(rt, |s| {
                s.windows.first_mut().panes.catalog.pick =
                    Some(Pick::Package("@cortexkit/plugin-notion".into()));
            });
            update(rt, |s| {
                s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(LINEAR.into()));
            });
        }),
        ("the title, at the same revision", |rt| {
            plexus(|plexus| {
                plexus.tools = tools_with("search", |row| row["title"] = json!("Search all"));
                plexus.overview = overview(|body| body["digest"] = json!(CHANGED));
            });
            update(rt, |s| frame_for_test(s, CHANGED));
            wait(rt, "the new title shows", |rt| shows(rt, "Search all"));
        }),
        ("the description, at the same revision", |rt| {
            plexus(|plexus| {
                plexus.tools =
                    tools_with("search", |row| row["description"] = json!("Search it all"));
                plexus.overview = overview(|body| body["digest"] = json!(CHANGED));
            });
            update(rt, |s| frame_for_test(s, CHANGED));
            wait(rt, "the new description shows", |rt| {
                shows(rt, "Search it all")
            });
        }),
        ("leaving the page and coming back", |rt| {
            update(rt, |s| {
                s.show_view_keyed(alfonso_core::panes::backup::TITLE)
            });
            update(rt, |s| {
                s.show_view_keyed(alfonso_core::panes::catalog::TITLE)
            });
            update(rt, |s| frame_for_test(s, &digest()));
        }),
        ("the remove screen opened and closed", |rt| {
            update(rt, |s| {
                s.windows.first_mut().panes.catalog.open = Some(Open::Remove(LINEAR.into()));
            });
            update(rt, |s| s.windows.first_mut().panes.catalog.open = None);
        }),
    ];
    for (case, change) in cases {
        let (mut rt, _) = listed();
        let stale = turn_off(&rt);
        change(&mut rt);
        stale_then_fresh(&mut rt, stale, case);
    }
}

/// The control for the cases above: a press delivered just as it was
/// drawn, with nothing changed since, goes out.
#[test]
fn a_press_delivered_as_drawn_goes_out_once() {
    let (mut rt, _) = listed();
    let (key, fresh) = turn_off(&rt);
    deliver(&mut rt, None, key.clone(), fresh.clone());
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": "search", "off": true })]
    );
    // The same press again does nothing: the change is out, then the tool
    // waits for the list after it.
    deliver(&mut rt, None, key, fresh);
    assert_eq!(sets().len(), 1);
}

/// A pointer pressed on Turn off and held while Search's server lists a new
/// revision: released over the redrawn control, it turns nothing off.
#[test]
fn a_pointer_held_across_a_tool_revision_must_not_turn_off_the_replacement() {
    let (mut rt, _) = listed();
    let key = control(&rt, SEARCH, "turn-off");
    let [x, y, w, h] = rect_of(&rt, &key).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    plexus(|p| {
        p.tools = tools_with("search", |row| {
            row["title"] = json!("Search replacements");
            row["revision"] = json!(format!("sha256:{}", "e".repeat(64)));
        });
        p.overview = overview(|body| body["digest"] = json!(CHANGED));
    });
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "new revision", |rt| {
        shows(rt, "Search replacements") && live(rt, "search")
    });
    assert!(enabled(&rt, &key));
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert_eq!(
        sets().len(),
        0,
        "the original press acted on a new revision"
    );
    rt.frame(1.);
    press_at(&mut rt, SEARCH, "turn-off");
    assert_eq!(sets().len(), 1);
}

/// A new address can arrive before Catalog reports a new package or the
/// tool list supplies new revisions. Turn off sends no revision, so the
/// address change alone must cancel a press on the previous server.
fn address(path: &str, digest: &str) -> Value {
    overview(|body| {
        let row = body["connections"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["plugin"] == LINEAR)
            .unwrap();
        row["url"] = json!(format!("https://Mcp.example.com/{path}"));
        row["credential"] = Value::Null;
        row["account"] = Value::Null;
        body["digest"] = json!(digest);
    })
}

#[test]
fn changing_only_a_saved_servers_query_retires_its_open_review() {
    let (mut rt, pane) = added_server();
    press(&mut rt, &format!("catalog-{pane}-server-{ADDED_ID}"));
    wait(&mut rt, "first server tool", |rt| live(rt, "remove"));
    press_at(&mut rt, REMOVE, "review");
    let key = drafted(&rt, "approve");
    assert!(enabled(&rt, &key));
    let old = drawn(&rt, None, "remove", Action::Approve);
    plexus(|p| {
        p.overview["connections"][0]["url"] = json!("https://Docs.Example.test:443/MCP?team=other");
        p.overview["digest"] = json!(CHANGED);
    });
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "fresh target", |rt| {
        list_reads().len() == 2 && live(rt, "remove")
    });
    assert!(!enabled(&rt, &key));
    press_at(&mut rt, REMOVE, "review");
    assert!(enabled(&rt, &key));
    deliver(&mut rt, None, key, old);
    assert!(approvals().is_empty());
    press_draft(&mut rt, "approve");
    assert_eq!(approvals().len(), 1);
}

#[test]
fn a_press_held_across_an_address_change_waits_for_a_fresh_click() {
    let (mut rt, _) = window(|p| p.overview = address("team-a/", &digest()), |_| {});
    wait(&mut rt, "the first list", |rt| {
        live(rt, "search") && shows(rt, "Remove an item")
    });
    let at = middle_of(&rt, &control(&rt, SEARCH, "turn-off"));
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    plexus(|p| p.overview = address("team-b/", CHANGED));
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "the second list", |rt| {
        list_reads().len() == 2 && live(rt, "search")
    });
    assert_eq!(at, middle_of(&rt, &control(&rt, SEARCH, "turn-off")));
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert!(
        sets().is_empty(),
        "the previous server's press changed the replacement's tool"
    );
    rt.frame(1.);
    press_at(&mut rt, SEARCH, "turn-off");
    assert_eq!(
        sets(),
        [json!({"connection_id": CONNECTION, "tool":"search", "off":true})]
    );
}

/// A pointer pressed on Turn off and held while Linear signs in as another
/// account: released over the redrawn control, it changes nothing.
#[test]
fn a_pointer_held_across_a_replacement_account_does_not_change_its_tool() {
    let (mut rt, _) = listed();
    let key = control(&rt, SEARCH, "turn-off");
    let [x, y, w, h] = rect_of(&rt, &key).unwrap();
    let at = (x + w / 2., y + h / 2.);
    let old = target(&rt).unwrap();
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    plexus(|p| p.overview = another_account());
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "new account", |rt| {
        target(rt).is_some_and(|target| target != old) && live(rt, "search")
    });
    assert!(enabled(&rt, &key));
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert_eq!(sets().len(), 0, "the original press acted on a new account");
    rt.frame(1.);
    press_at(&mut rt, SEARCH, "turn-off");
    assert_eq!(sets().len(), 1);
}

/// Where the middle of the control keyed `key` is drawn.
fn middle_of(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap();
    (x + w / 2., y + h / 2.)
}

/// The control for the two cases above: a pointer held on Turn off while
/// the list is read again with nothing changed still turns it off, once.
#[test]
fn a_pointer_held_across_a_refresh_that_changes_nothing_still_presses() {
    let (mut rt, _) = listed();
    let at = middle_of(&rt, &control(&rt, SEARCH, "turn-off"));
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    plexus(|p| p.overview = overview(|body| body["digest"] = json!(CHANGED)));
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "the list read again", |rt| {
        list_reads().len() == 2 && live(rt, "search")
    });
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": "search", "off": true })]
    );
}

#[test]
fn a_tool_replaced_then_restored_between_draws_is_not_the_pressed_row() {
    let (mut rt, _) = listed();
    let at = middle_of(&rt, &control(&rt, SEARCH, "turn-off"));
    let visible = target(&rt).unwrap();
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    update(&mut rt, move |s| {
        // Another window can refresh twice before this one draws. Even if
        // the tool looks the same again, it cannot inherit the old press.
        let shared = &mut s.data.connection_tools.shared;
        let list = shared.view(&visible).unwrap().list().unwrap().clone();
        let mut replacement = list.clone();
        replacement.tools[SEARCH].title = "Replacement".into();
        for (digest, answer) in [("replacement", replacement), ("original", list)] {
            let sent = shared.overview_sent();
            shared.overview_answered(sent, Some(digest));
            let [(target, sent)]: [_; 1] = shared.reads().try_into().unwrap();
            assert_eq!(target, visible);
            assert!(shared.list_answered(&target, sent, Ok(answer)));
        }
    });
    assert!(live(&rt, "search"));
    assert_eq!(at, middle_of(&rt, &control(&rt, SEARCH, "turn-off")));
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert!(sets().is_empty(), "the replacement inherited the press");
    rt.frame(1.);
    press_at(&mut rt, SEARCH, "turn-off");
    assert_eq!(sets().len(), 1);
}

/// A pointer pressed on Approve… and held while the keyboard closes the
/// review and opens it again just as it was: released, it approves
/// nothing. Pressed afresh, Approve… approves.
#[test]
fn a_pointer_held_on_approve_across_a_reopened_review_approves_nothing() {
    let (mut rt, _) = listed();
    press_at(&mut rt, REMOVE, "review");
    let approve = drafted(&rt, "approve");
    let review = control(&rt, REMOVE, "review");
    let at = middle_of(&rt, &approve);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    frames(&mut rt);
    assert!(rt.accessibility_action(&review, Access::Focus, None));
    rt.frame(0.);
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    frames(&mut rt);
    assert!(enabled(&rt, &approve), "the review is open again");
    assert_eq!(middle_of(&rt, &approve), at, "Approve… is where it was");
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert!(approvals().is_empty(), "pressed on the review that closed");
    rt.frame(1.);
    press(&mut rt, &approve);
    assert_eq!(approvals().len(), 1);
}

/// A pointer pressed on Save and held while another label is chosen:
/// released, it saves nothing. Pressed afresh, Save saves the label shown.
#[test]
fn a_pointer_held_on_save_across_another_choice_saves_nothing() {
    let (mut rt, pane) = listed();
    press_at(&mut rt, SEARCH, "change-label");
    press(&mut rt, &choice_key(pane, Choice::Destructive));
    let save = drafted(&rt, "save");
    let at = middle_of(&rt, &save);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    assert!(rt.accessibility_action(&choice_key(pane, Choice::Write), Access::Click, None));
    frames(&mut rt);
    assert!(enabled(&rt, &save), "another label is chosen");
    rt.pointer_up(at.0, at.1);
    frames(&mut rt);
    assert!(sets().is_empty(), "pressed on another choice");
    rt.frame(1.);
    press(&mut rt, &save);
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": "search", "label": "write" })]
    );
}

#[test]
fn a_press_drawn_in_another_window_sends_nothing_there() {
    let (mut rt, _) = listed();
    second_window(&mut rt);
    let (key, stale) = turn_off(&rt);
    deliver(&mut rt, Some(B), key, stale);
    assert_eq!(sets().len(), 0, "drawn in the first window, pressed in B");
    draw_window(&mut rt, Some(B));
    press_at(&mut rt, SEARCH, "turn-off");
    rt.set_window_key(None);
    assert_eq!(sets().len(), 1, "B's own press went out");
}

#[test]
fn approve_drawn_on_a_review_closed_and_opened_again_sends_nothing() {
    let (mut rt, _) = listed();
    press_at(&mut rt, REMOVE, "review");
    let key = drafted(&rt, "approve");
    let stale = drawn(&rt, None, "remove", Action::Approve);
    press_draft(&mut rt, "cancel");
    press_at(&mut rt, REMOVE, "review");
    assert!(enabled(&rt, &key), "the same review is open again");
    deliver(&mut rt, None, key.clone(), stale);
    assert!(approvals().is_empty(), "drawn on the review that closed");
    press(&mut rt, &key);
    assert_eq!(approvals().len(), 1);
}

/// The test runtime has one drawn tree. Changing its window key redirects
/// events but does not draw the second window's controls for the pointer.
fn draw_window(rt: &mut Runtime<App>, window: Option<&'static str>) {
    rt.set_window_key(window);
    wait(rt, "the requested window's tool controls", |rt| {
        let area = &rt.state.windows.get(window).panes.catalog.tools;
        let Some(view) = area
            .target
            .as_ref()
            .and_then(|target| rt.state.data.connection_tools.shared.view(target))
        else {
            return false;
        };
        let key = control(
            rt,
            SEARCH,
            &format!("state-{}", view.controls_key(&area.local, "search")),
        );
        rect_of(rt, &key).is_some()
    });
}

/// Opens a second window, keyed `B`, on the first one's page with Linear
/// picked, settled for presses, and waits for its rows.
fn second_window(rt: &mut Runtime<App>) {
    let page = rt.state.windows.get(None::<&str>).pages.shown.clone();
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(move |s, tx| {
        s.open_view(&page, tx);
        s.windows.get_mut(Some(B)).panes.catalog.pick = Some(Pick::Package(LINEAR.into()));
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
    });
    draw_window(rt, Some(B));
    assert!(shows(rt, "Remove an item"));
    draw_window(rt, None);
}

/// Whether window `key` may press the controls of the tool `tool`.
fn live_in(rt: &Runtime<App>, key: Option<&str>, tool: &str) -> bool {
    target_in(rt, key).is_some_and(|target| {
        rt.state
            .data
            .connection_tools
            .shared
            .view(&target)
            .is_some_and(|view| view.live(tool))
    })
}

#[test]
fn one_change_per_tool_holds_every_window_until_a_list_sent_after_its_result_answers() {
    let (mut rt, pane) = listed();
    second_window(&mut rt);
    let review = control(&rt, REMOVE, "review");
    // Window B opens its own review of the tool first.
    draw_window(&mut rt, Some(B));
    press(&mut rt, &review);
    assert!(enabled(&rt, &drafted(&rt, "approve")));
    assert!(
        rt.state
            .windows
            .get(Some(B))
            .panes
            .catalog
            .tools
            .local
            .draft()
            .is_some()
    );
    assert!(
        rt.state
            .windows
            .get(None::<&str>)
            .panes
            .catalog
            .tools
            .local
            .draft()
            .is_none()
    );
    let b_approve = drawn(&rt, Some(B), "remove", Action::Approve);
    draw_window(&mut rt, None);
    // The first window approves it, and the answer waits.
    plexus(|plexus| plexus.hold = vec!["connections.tools.approve"]);
    press(&mut rt, &review);
    press_draft(&mut rt, "approve");
    assert_eq!(approvals().len(), 1);
    for key in [None, Some(B)] {
        assert!(!live_in(&rt, key, "remove"), "{key:?}: held while out");
        assert!(
            live_in(&rt, key, "search"),
            "{key:?}: other tools stay live"
        );
    }
    rt.set_window_key(Some(B));
    frames(&mut rt);
    assert!(
        rt.state
            .windows
            .get(Some(B))
            .panes
            .catalog
            .tools
            .local
            .draft()
            .is_none(),
        "B's review closed"
    );
    assert!(!enabled(&rt, &review), "B's Review… is disabled");
    rt.set_window_key(None);
    let approve = drafted(&rt, "approve");
    deliver(&mut rt, Some(B), approve, b_approve);
    assert_eq!(approvals().len(), 1, "B's press does nothing");
    // A list goes out before the result, and answers after it, with what
    // was listed before the approval.
    plexus(|plexus| {
        plexus.hold = vec!["connections.tools.approve", "connections.tools"];
        plexus.overview = overview(|body| body["digest"] = json!(CHANGED));
    });
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    assert_eq!(list_reads().len(), 2);
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools.approve",
            wrapped(&json!({ "outcome": "approved", "tools": ["remove"] }))
        ));
    });
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools",
            wrapped(&sample_tools())
        ));
    });
    for key in [None, Some(B)] {
        assert!(
            !live_in(&rt, key, "remove"),
            "{key:?}: a list sent before the result"
        );
        assert!(
            rt.state
                .windows
                .get(key)
                .panes
                .catalog
                .tools
                .local
                .draft()
                .is_none(),
            "{key:?}: no review comes back"
        );
    }
    // The list after the result fails, and is tried again.
    assert_eq!(list_reads().len(), 3, "the list after the result went out");
    update(&mut rt, |s| {
        assert!(answer_held_for_test(s, "connections.tools", Err(refused())));
    });
    assert!(shows(&rt, OUT_OF_DATE));
    assert!(!live_in(&rt, None, "remove"));
    plexus(|plexus| {
        plexus.hold.clear();
        plexus.tools = tools_with("remove", |row| {
            row["status"] = json!("active");
            row["held_reason"] = Value::Null;
        });
    });
    press(&mut rt, &try_again_key(pane));
    wait(&mut rt, "the list after the result answers", |rt| {
        live_in(rt, None, "remove") && live_in(rt, Some(B), "remove")
    });
    assert_eq!(count(&rt, rules::ON), 2);
    assert_eq!(approvals().len(), 1, "sent once");
}

#[test]
fn a_window_that_leaves_while_its_change_is_out_finds_a_fresh_list_on_return() {
    let (mut rt, _) = listed();
    plexus(|plexus| plexus.hold = vec!["connections.tools.approve"]);
    press_at(&mut rt, REMOVE, "review");
    press_draft(&mut rt, "approve");
    let shown = target(&rt).unwrap();
    update(&mut rt, |s| {
        s.show_view_keyed(alfonso_core::panes::backup::TITLE)
    });
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools.approve",
            wrapped(&json!({ "outcome": "declined" }))
        ));
    });
    assert!(
        rt.state.data.connection_tools.shared.view(&shown).is_none(),
        "no window shows it, so nothing of it is kept"
    );
    let reads = list_reads().len();
    update(&mut rt, |s| {
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE)
    });
    update(&mut rt, |s| frame_for_test(s, &digest()));
    wait(&mut rt, "a fresh list", |rt| live(rt, "remove"));
    assert_eq!(list_reads().len(), reads + 1);
    assert!(
        !notice_shows(&rt, "The change was declined."),
        "a result settled out of sight"
    );
    assert_eq!(approvals().len(), 1);
}

/// The second window approves Remove an item and the answer waits; then
/// `leave` takes the second window off the tool, while the first still
/// shows it.
fn approved_in_b_then(leave: fn(&mut Runtime<App>)) {
    let (mut rt, _) = listed();
    second_window(&mut rt);
    plexus(|plexus| plexus.hold = vec!["connections.tools.approve"]);
    draw_window(&mut rt, Some(B));
    press_at(&mut rt, REMOVE, "review");
    assert!(
        rt.state
            .windows
            .get(Some(B))
            .panes
            .catalog
            .tools
            .local
            .draft()
            .is_some()
    );
    press_draft(&mut rt, "approve");
    rt.set_window_key(None);
    assert_eq!(approvals().len(), 1);
    leave(&mut rt);
    frames(&mut rt);
    assert!(
        !live(&rt, "remove"),
        "the first window waits for the result too"
    );
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools.approve",
            wrapped(&json!({ "outcome": "declined" }))
        ));
    });
    wait(&mut rt, "the list after the result", |rt| {
        live(rt, "remove")
    });
    assert!(notice_shows(&rt, "The change was declined."));
    // Leaving the plugin after the result drops what was kept of it; coming
    // back reads a new list and says nothing of the old result.
    let reads = list_reads().len();
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.pick =
            Some(Pick::Package("@cortexkit/plugin-notion".into()));
    });
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(LINEAR.into()));
    });
    wait(&mut rt, "a fresh list", |rt| live(rt, "remove"));
    assert_eq!(list_reads().len(), reads + 1);
    assert!(!notice_shows(&rt, "The change was declined."));
    assert_eq!(approvals().len(), 1, "sent once");
}

#[test]
fn the_window_that_approved_closes_while_another_shows_the_tool() {
    approved_in_b_then(|rt| rt.update(|s, _| s.windows.remove(Some(B))));
}

#[test]
fn the_window_that_approved_switches_away_while_another_shows_the_tool() {
    approved_in_b_then(|rt| {
        rt.set_window_key(Some(B));
        rt.update(|s, _| {
            s.show_view_in(
                Some(B),
                crate::views::place_key(alfonso_core::panes::backup::TITLE),
            );
        });
        frames(rt);
        assert!(target_in(rt, Some(B)).is_none(), "B left the tool");
        rt.set_window_key(None);
    });
}
