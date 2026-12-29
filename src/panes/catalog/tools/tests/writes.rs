//! The changes a tool's row lets the person make, pressed in a settled
//! window whose requests go to the recorded stand-in for Service
//! Connections: which controls each state offers, the inline review and the
//! label editor, the exact requests and how long each call waits, what each
//! result says, and that a change goes out once at one real press, however
//! it is pressed.

use std::time::Duration;

use alfonso_core::panes::connections::tools::shared::DraftKind;
use alfonso_core::panes::connections::tools::write::{Action, Write};
use alfonso_core::panes::connections::tools::{CONFIRM_SENTENCE, Choice, DELETION_SENTENCE};
use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};
use subc_protocol::ErrorBody;

use super::super::actions::{choice_key, control_key, draft_key};
use super::super::{CANCEL, LABEL_QUESTION, SAVE, slot_key};
use super::*;
use crate::source::connections::waits_for_test;

/// The revisions of the recorded list's two tools.
pub(super) const REMOVE_REVISION: &str =
    "sha256:7d2dd2079abcb047be15dcd756fd9d7c50b06673659e5a28e21351ae971d2792";
pub(super) const SEARCH_REVISION: &str =
    "sha256:13fe1bdecf631f942820d952468984d89a59427301ba6f0519b9ab48b3482b26";
/// Where the recorded list's two tools stand.
pub(super) const REMOVE: usize = 0;
pub(super) const SEARCH: usize = 1;

/// The review's question for the recorded held tool.
const REVIEW_REMOVE: &str = "Approve this version of Remove an item?";

/// The key of the control `name` on the row of the tool listed at `index`.
pub(super) fn control(rt: &Runtime<App>, index: usize, name: &str) -> String {
    control_key(side_pane(&rt.state), &id_at(rt, index), name)
}

/// The key of the open draft's control `name`.
pub(super) fn drafted(rt: &Runtime<App>, name: &str) -> String {
    draft_key(side_pane(&rt.state), name)
}

/// Presses the control keyed `key` with the pointer once it is drawn, and
/// lets the window settle.
pub(super) fn press(rt: &mut Runtime<App>, key: &str) {
    wait(rt, key, |rt| rect_of(rt, key).is_some());
    click(rt, rect_of(rt, key).unwrap());
    frames(rt);
}

/// Presses the control `name` of the row at `index`, opening the row first
/// with a press on its title where the control stands among its details.
pub(super) fn press_at(rt: &mut Runtime<App>, index: usize, name: &str) {
    let key = control(rt, index, name);
    let tool = listed_tools(rt)[index].name.clone();
    let open = rt
        .state
        .windows
        .first()
        .panes
        .catalog
        .tools
        .open
        .contains(&tool);
    if rect_of(rt, &key).is_none() && !open {
        let title = control(rt, index, "open");
        press(rt, &title);
    }
    press(rt, &key);
}

/// Presses the open draft's control `name`.
pub(super) fn press_draft(rt: &mut Runtime<App>, name: &str) {
    let key = drafted(rt, name);
    press(rt, &key);
}

/// Whether the control keyed `key` is drawn and can be pressed.
pub(super) fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && !e.disabled)
}

/// Whether the control keyed `key` holds the keyboard.
pub(super) fn focused(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.focused)
}

/// Whether a row says `words` as why its last change didn't go through.
pub(super) fn notice_shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.role == "status" && e.label.as_deref() == Some(words))
}

pub(super) fn sets() -> Vec<Value> {
    asked("connections.tools.set")
}

pub(super) fn approvals() -> Vec<Value> {
    asked("connections.tools.approve")
}

/// Every change sent to a tool, of either kind.
pub(super) fn writes() -> usize {
    sets().len() + approvals().len()
}

/// The recorded list, with the row named `name` changed by `change`.
pub(super) fn tools_with(name: &str, change: impl FnOnce(&mut Value)) -> Value {
    let mut tools = sample_tools();
    let row = tools["tools"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == name)
        .unwrap();
    change(row);
    tools
}

/// A refusal Service Connections sends as an error frame.
fn refusal(code: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(ErrorBody::new(code, "refused")))
}

/// What window `rt`'s open draft is, if one is open.
fn draft_kind(rt: &Runtime<App>) -> Option<DraftKind> {
    rt.state
        .windows
        .first()
        .panes
        .catalog
        .tools
        .local
        .draft()
        .map(|draft| draft.kind)
}

/// Scrolls the row at `index` into the side's sight.
fn reveal(rt: &mut Runtime<App>, index: usize) {
    let pane = side_pane(&rt.state);
    let side = crate::panes::catalog::side::scroll_key(pane);
    let slot = slot_key(pane, &id_at(rt, index));
    rt.update(move |_, tx| tx.scroll_into_view_in(side, slot));
    let row = row_at(rt, index);
    wait(rt, "the row shows", |rt| rect_of(rt, &row).is_some());
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn plain(rt: &mut Runtime<App>, pressed: Key) {
    key(rt, pressed, Mods::default());
}

#[test]
fn each_row_offers_exactly_the_controls_its_state_allows() {
    let rows: [(&str, &str, Value, &[&str]); 11] = [
        ("on", "active", Value::Null, &["turn-off", "change-label"]),
        (
            "new",
            "held",
            json!("new_tool_requires_approval"),
            &["review", "turn-off", "change-label"],
        ),
        (
            "changed",
            "held",
            json!("tool_changed_requires_approval"),
            &["review", "turn-off", "change-label"],
        ),
        (
            "blocked",
            "held",
            json!("credential_returning_tool"),
            &["turn-off"],
        ),
        ("off", "off", Value::Null, &["turn-on", "change-label"]),
        (
            "off_new",
            "off",
            json!("new_tool_requires_approval"),
            &["turn-on", "change-label"],
        ),
        (
            "off_changed",
            "off",
            json!("tool_changed_requires_approval"),
            &["turn-on", "change-label"],
        ),
        (
            "off_blocked",
            "off",
            json!("credential_returning_tool"),
            &[],
        ),
        ("held_bare", "held", Value::Null, &[]),
        (
            "active_reason",
            "active",
            json!("new_tool_requires_approval"),
            &[],
        ),
        ("odd", "paused", Value::Null, &[]),
    ];
    let mut listed: Vec<Value> = rows
        .iter()
        .map(|(name, status, reason, _)| {
            tool(
                name,
                &format!("Tool {name}"),
                status,
                reason.clone(),
                "write",
                "server",
            )
        })
        .collect();
    // A row whose description key is missing, and two rows of one name.
    let mut undescribed = tool(
        "undescribed",
        "Tool undescribed",
        "active",
        Value::Null,
        "write",
        "you",
    );
    undescribed.as_object_mut().unwrap().remove("description");
    listed.push(undescribed);
    listed.push(tool(
        "twin",
        "Tool twin",
        "active",
        Value::Null,
        "write",
        "you",
    ));
    listed.push(tool(
        "twin",
        "Tool twin again",
        "off",
        Value::Null,
        "read",
        "you",
    ));
    let none: &[&str] = &[];
    let expected: Vec<&[&str]> = rows
        .iter()
        .map(|(.., offered)| *offered)
        .chain([none; 3])
        .collect();
    let (mut rt, _) = window(
        move |plexus| plexus.tools = json!({ "tools": listed }),
        |_| {},
    );
    wait(&mut rt, "the rows show", |rt| shows(rt, "Tool on"));
    open_all(&mut rt);
    for (index, offered) in expected.iter().enumerate() {
        reveal(&mut rt, index);
        for name in ["review", "turn-on", "turn-off", "change-label"] {
            assert_eq!(
                rect_of(&rt, &control(&rt, index, name)).is_some(),
                offered.contains(&name),
                "row {index}: {name}"
            );
        }
        assert!(
            !shows(&rt, rules::APPROVE),
            "Approve\u{2026} waits in a review"
        );
    }
    // An off tool held underneath says switching it on won't approve it.
    reveal(&mut rt, 5);
    assert!(shows(&rt, rules::HELD_UNDERNEATH));
    reveal(&mut rt, 3);
    assert!(shows(&rt, rules::RETURNS_CREDENTIALS));
}

#[test]
fn an_off_tools_approval_note_is_only_in_its_opened_details() {
    let reason = "new_tool_requires_approval";
    let (mut rt, _) = window(
        |plexus| {
            plexus.tools = tools_with("search", |row| {
                row["status"] = json!("off");
                row["held_reason"] = json!(reason);
            });
        },
        |_| {},
    );
    wait(&mut rt, "the off switch shows", |rt| {
        target(rt).is_some()
            && listed_tools(rt).len() > SEARCH
            && enabled(rt, &control(rt, SEARCH, "turn-on"))
    });
    let says = |rt: &Runtime<App>, words: &str| {
        let row = row_at(rt, SEARCH);
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some(&row)
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.contains(words))
        })
    };
    assert!(!shows(&rt, rules::HELD_UNDERNEATH) && !says(&rt, rules::HELD_UNDERNEATH));
    press_at(&mut rt, SEARCH, "open");
    assert!(shows(&rt, rules::HELD_UNDERNEATH) && says(&rt, rules::HELD_UNDERNEATH));
    rt.frame(1.);
    press_at(&mut rt, SEARCH, "open");
    assert!(!shows(&rt, rules::HELD_UNDERNEATH) && !says(&rt, rules::HELD_UNDERNEATH));

    plexus(|plexus| {
        plexus.tools = tools_with("search", |row| {
            row["status"] = json!("held");
            row["held_reason"] = json!(reason);
        });
    });
    press_at(&mut rt, SEARCH, "turn-on");
    wait(
        &mut rt,
        "the held tool offers review instead of the switch",
        |rt| enabled(rt, &control(rt, SEARCH, "review")),
    );
    assert!(says(&rt, rules::NEEDS_APPROVAL));
    assert!(!says(&rt, rules::HELD_UNDERNEATH));
}

#[test]
fn review_opens_in_the_row_and_cancel_or_escape_change_nothing() {
    let (mut rt, _) = listed();
    crate::gate::take_attempted();
    let review = control(&rt, REMOVE, "review");
    press(&mut rt, &review);
    wait(&mut rt, "the review opens", |rt| shows(rt, REVIEW_REMOVE));
    assert!(shows(&rt, DELETION_SENTENCE), "the tool is destructive");
    assert!(!shows(&rt, CONFIRM_SENTENCE));
    // In the row, not over the window: its controls lie inside the row.
    let row = rect_of(&rt, &row_at(&rt, REMOVE)).unwrap();
    let approve = rect_of(&rt, &drafted(&rt, "approve")).unwrap();
    assert!(approve[1] > row[1] && approve[1] + approve[3] < row[1] + row[3]);
    assert!(enabled(&rt, &drafted(&rt, "approve")));
    assert!(
        focused(&rt, &drafted(&rt, "cancel")),
        "the keyboard is on Cancel"
    );
    plain(&mut rt, Key::Tab);
    frames(&mut rt);
    assert!(
        focused(&rt, &drafted(&rt, "approve")),
        "Tab goes on to Approve\u{2026}"
    );
    key(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    frames(&mut rt);
    assert!(
        focused(&rt, &drafted(&rt, "cancel")),
        "Shift+Tab comes back"
    );
    // The row's own controls give way to the review.
    for name in ["review", "turn-off", "change-label"] {
        assert!(
            rect_of(&rt, &control(&rt, REMOVE, name)).is_none(),
            "{name}"
        );
    }
    press_draft(&mut rt, "cancel");
    assert!(!shows(&rt, REVIEW_REMOVE));
    assert!(draft_kind(&rt).is_none());
    assert!(rect_of(&rt, &review).is_some());
    // Escape closes it too, and gives the keyboard back to Review….
    press(&mut rt, &review);
    wait(&mut rt, "the review opens", |rt| shows(rt, REVIEW_REMOVE));
    plain(&mut rt, Key::Escape);
    frames(&mut rt);
    assert!(!shows(&rt, REVIEW_REMOVE));
    assert!(focused(&rt, &review));
    assert_eq!(writes(), 0, "nothing was sent");
    assert!(
        crate::gate::take_attempted().is_empty(),
        "nothing asked the gate"
    );

    // Any other tool's review says the computer asks first.
    let (mut rt, _) = window(
        |plexus| {
            plexus.tools = json!({ "tools": [tool(
                "archive",
                "Archive",
                "held",
                json!("tool_changed_requires_approval"),
                "write",
                "server",
            )]});
        },
        |_| {},
    );
    wait(&mut rt, "the row shows", |rt| shows(rt, "Archive"));
    press_at(&mut rt, 0, "review");
    wait(&mut rt, "the review opens", |rt| {
        shows(rt, "Approve this version of Archive?")
    });
    assert!(shows(&rt, CONFIRM_SENTENCE));
    assert!(!shows(&rt, DELETION_SENTENCE));
}

#[test]
fn approve_sends_the_tool_at_its_displayed_revision_once_and_shows_what_is_listed_after() {
    let (mut rt, _) = listed();
    crate::gate::take_authorized();
    press_at(&mut rt, REMOVE, "review");
    // Service Connections lists the tool on once it is approved.
    plexus(|plexus| {
        plexus.tools = tools_with("remove", |row| {
            row["status"] = json!("active");
            row["held_reason"] = Value::Null;
        });
    });
    let target = target(&rt).unwrap();
    press_draft(&mut rt, "approve");
    assert_eq!(
        approvals(),
        [json!({
            "connection_id": CONNECTION,
            "tools": [{ "name": "remove", "revision": REMOVE_REVISION }],
        })]
    );
    let write = Write {
        target,
        tool: "remove".into(),
        revision: REMOVE_REVISION.into(),
        action: Action::Approve,
    };
    assert_eq!(
        crate::gate::take_authorized(),
        [write.operation()],
        "the press authorised exactly this approval"
    );
    wait(&mut rt, "the refreshed row shows", |rt| {
        count(rt, rules::ON) == 2 && live(rt, "remove")
    });
    assert!(!shows(&rt, REVIEW_REMOVE));
    assert!(rect_of(&rt, &control(&rt, REMOVE, "notice")).is_none());
    frames(&mut rt);
    assert_eq!(approvals().len(), 1, "sent once");
    assert_eq!(
        list_reads().len(),
        2,
        "the list is read again after the result"
    );
}

#[test]
fn each_change_sends_exactly_its_keys_and_waits_as_long_as_its_check_needs() {
    let (mut rt, _) = listed();
    let ordinary = alfonso_core::wire::call_options().timeout;
    let confirmation = Duration::from_secs(300);
    assert_ne!(ordinary, confirmation);
    // Each step lists the tool as the change leaves it, presses, and waits
    // for the list read after the result.
    let step = |rt: &mut Runtime<App>, listed: Value, presses: &[&str]| {
        plexus(|plexus| plexus.tools = listed);
        // A second press on the same spot moments after the first would be
        // a double click.
        rt.frame(1.);
        let before = list_reads().len();
        for key in presses {
            press(rt, key);
        }
        wait(rt, "the list after the change answers", |rt| {
            list_reads().len() > before && live(rt, "search")
        });
    };
    let search = |change: fn(&mut Value)| tools_with("search", change);
    let pane = side_pane(&rt.state);
    let off = control(&rt, SEARCH, "turn-off");
    let on = control(&rt, SEARCH, "turn-on");
    let labels = control(&rt, SEARCH, "change-label");
    let save = drafted(&rt, "save");
    step(&mut rt, search(|row| row["status"] = json!("off")), &[&off]);
    step(&mut rt, sample_tools(), &[&on]);
    let mut destructive = search(|row| row["label"] = json!("destructive"));
    destructive["tools"][1]["label_source"] = json!("you");
    step(
        &mut rt,
        destructive,
        &[&labels, &choice_key(pane, Choice::Destructive), &save],
    );
    step(
        &mut rt,
        search(|row| row["label"] = json!("write")),
        &[&labels, &choice_key(pane, Choice::Write), &save],
    );
    step(
        &mut rt,
        sample_tools(),
        &[&labels, &choice_key(pane, Choice::Read), &save],
    );
    let id = CONNECTION;
    assert_eq!(
        sets(),
        [
            json!({ "connection_id": id, "tool": "search", "off": true }),
            json!({ "connection_id": id, "tool": "search", "off": false, "revision": SEARCH_REVISION }),
            json!({ "connection_id": id, "tool": "search", "label": "destructive" }),
            json!({ "connection_id": id, "tool": "search", "label": "write" }),
            json!({ "connection_id": id, "tool": "search", "label": "read", "revision": SEARCH_REVISION }),
        ]
    );
    let waits = waits_for_test(&rt.state);
    let of = |method: &str| -> Vec<Duration> {
        waits
            .iter()
            .filter(|(asked, _)| asked == method)
            .map(|(_, wait)| *wait)
            .collect()
    };
    assert_eq!(
        of("connections.tools.set"),
        // From destructive to write allows more, so it can ask the person.
        [ordinary, confirmation, ordinary, confirmation, confirmation]
    );
    for read in ["connections.tools", "connections.overview"] {
        assert!(of(read).iter().all(|wait| *wait == ordinary), "{read}");
    }

    // Approving waits as long as switching on.
    let (mut rt, _) = listed();
    press_at(&mut rt, REMOVE, "review");
    press_draft(&mut rt, "approve");
    let waits = waits_for_test(&rt.state);
    assert!(
        waits
            .iter()
            .any(|(asked, wait)| asked == "connections.tools.approve" && *wait == confirmation)
    );
}

#[test]
fn the_label_editor_moves_with_arrows_and_tab_saves_on_return_and_closes_on_escape() {
    let (mut rt, pane) = listed();
    let change = control(&rt, SEARCH, "change-label");
    let save = drafted(&rt, "save");
    let open = |rt: &mut Runtime<App>| {
        assert!(rt.accessibility_action(&change, Access::Focus, None));
        rt.frame(0.);
        plain(rt, Key::Text(" ".into()));
        frames(rt);
        assert!(shows(rt, LABEL_QUESTION));
    };
    open(&mut rt);
    let chosen = |rt: &Runtime<App>| match draft_kind(rt) {
        Some(DraftKind::Label(chosen)) => chosen,
        other => panic!("the label editor is open: {other:?}"),
    };
    // It opens on the tool's own label, with Save disabled.
    assert_eq!(chosen(&rt), Some(Choice::Read));
    assert!(focused(&rt, &choice_key(pane, Choice::Read)));
    assert!(shows(&rt, SAVE) && shows(&rt, CANCEL));
    assert!(
        !rules::CHOICES
            .iter()
            .any(|choice| choice.words() == rules::NOT_CLASSIFIED)
    );
    assert!(!shows(&rt, rules::NOT_CLASSIFIED));
    assert!(!enabled(&rt, &save), "nothing different is chosen");
    plain(&mut rt, Key::Down);
    frames(&mut rt);
    assert_eq!(chosen(&rt), Some(Choice::Write));
    assert!(focused(&rt, &choice_key(pane, Choice::Write)));
    assert!(enabled(&rt, &save));
    plain(&mut rt, Key::Up);
    frames(&mut rt);
    assert_eq!(chosen(&rt), Some(Choice::Read));
    assert!(!enabled(&rt, &save), "the tool's own label again");
    plain(&mut rt, Key::Right);
    plain(&mut rt, Key::Right);
    frames(&mut rt);
    assert_eq!(chosen(&rt), Some(Choice::Destructive));
    // Tab goes from the choices, as one stop, to Cancel, then Save, then
    // past the end to the side's next control; Shift+Tab comes back the same
    // way and past the start to the pane. Moving presses nothing.
    let shift_tab = |rt: &mut Runtime<App>| {
        key(
            rt,
            Key::Tab,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
        frames(rt);
    };
    let tab = |rt: &mut Runtime<App>| {
        plain(rt, Key::Tab);
        frames(rt);
    };
    let to = |rt: &mut Runtime<App>, key: &str| {
        assert!(rt.accessibility_action(key, Access::Focus, None));
        frames(rt);
    };
    crate::gate::take_attempted();
    let cancel = drafted(&rt, "cancel");
    let destructive = choice_key(pane, Choice::Destructive);
    let side = crate::holder::pane_key(pane);
    tab(&mut rt);
    assert!(focused(&rt, &cancel));
    tab(&mut rt);
    assert!(focused(&rt, &save));
    // Where the keyboard is, when that is a control of the side.
    let on_side = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
            .filter(|key| key.starts_with(&format!("catalog-{pane}-")))
    };
    tab(&mut rt);
    let after = on_side(&rt).expect("past Save, a control of the side");
    assert!(after != save && after != cancel && after != destructive);
    to(&mut rt, &save);
    shift_tab(&mut rt);
    assert!(focused(&rt, &cancel));
    shift_tab(&mut rt);
    assert!(focused(&rt, &destructive));
    shift_tab(&mut rt);
    assert!(focused(&rt, &side), "before the choices, the pane");
    // From a control outside the editor Tab goes to the side's next one.
    let outside = control(&rt, REMOVE, "turn-off");
    to(&mut rt, &outside);
    tab(&mut rt);
    assert!(!focused(&rt, &outside) && !focused(&rt, &cancel));
    assert!(on_side(&rt).is_some(), "on to another control of the side");
    assert!(
        shows(&rt, LABEL_QUESTION),
        "leaving it keeps the editor open"
    );
    assert_eq!(chosen(&rt), Some(Choice::Destructive));
    assert_eq!(writes(), 0, "moving pressed nothing");
    assert!(crate::gate::take_attempted().is_empty());
    to(&mut rt, &destructive);
    // Escape closes it, sends nothing, and gives the keyboard back.
    plain(&mut rt, Key::Escape);
    frames(&mut rt);
    assert!(!shows(&rt, LABEL_QUESTION));
    assert!(focused(&rt, &change));
    assert_eq!(writes(), 0);
    // Return on a choice only chooses it, as Space does. Save sends it.
    open(&mut rt);
    plain(&mut rt, Key::Down);
    frames(&mut rt);
    plain(&mut rt, Key::Enter);
    frames(&mut rt);
    assert_eq!(chosen(&rt), Some(Choice::Write));
    assert_eq!(writes(), 0, "Return on a choice saved it");
    press_draft(&mut rt, "save");
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": "search", "label": "write" })]
    );
    assert!(
        !shows(&rt, LABEL_QUESTION),
        "the editor closed with the change"
    );
}

#[test]
fn a_look_only_or_repeated_press_sends_nothing() {
    let (mut rt, _) = listed();
    let off = control(&rt, SEARCH, "turn-off");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_authorized();
    press(&mut rt, &off);
    assert_eq!(writes(), 0, "a window a script drives sends nothing");
    assert!(crate::gate::take_authorized().is_empty());

    let (mut rt, _) = listed();
    plexus(|plexus| plexus.hold = vec!["connections.tools.set"]);
    // A double click is one press.
    let at = rect_of(&rt, &off).unwrap();
    let (x, y) = (at[0] + at[2] / 2., at[1] + at[3] / 2.);
    rt.pointer_move(x, y);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    frames(&mut rt);
    assert_eq!(sets().len(), 1);
    // While the change is out the tool can't be pressed again, here or
    // by a screen reader.
    assert!(!enabled(&rt, &off));
    rt.frame(1.);
    press(&mut rt, &off);
    rt.accessibility_action(&off, Access::Click, None);
    frames(&mut rt);
    assert_eq!(sets().len(), 1, "sent once");
}

/// The press `how` reaches Turn off on Search: each way of pressing sends
/// the same one request.
fn turn_off_search(how: fn(&mut Runtime<App>, &str)) {
    let (mut rt, _) = listed();
    let off = control(&rt, SEARCH, "turn-off");
    how(&mut rt, &off);
    frames(&mut rt);
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": "search", "off": true })]
    );
}

#[test]
fn pointer_keyboard_and_screen_reader_presses_send_the_same_change() {
    turn_off_search(press);
    turn_off_search(|rt, key| {
        assert!(rt.accessibility_action(key, Access::Focus, None));
        rt.frame(0.);
        plain(rt, Key::Text(" ".into()));
    });
    // A screen reader's press goes once the person confirmed it to the
    // computer and pressed again.
    turn_off_search(|rt, key| {
        crate::source::screen_reader::played::person_agrees(rt);
        assert!(rt.accessibility_action(key, Access::Click, None));
        frames(rt);
        assert!(sets().is_empty(), "sent before it was confirmed");
        assert!(rt.accessibility_action(key, Access::Click, None));
        rt.frame(0.);
    });
}

#[test]
fn a_row_reached_by_scrolling_sends_its_own_change() {
    let last = 299;
    let (mut rt, _) = window(
        |plexus| {
            let tools: Vec<Value> = (0..=last)
                .map(|i| {
                    tool(
                        &format!("tool_{i}"),
                        &format!("Tool {i}"),
                        "active",
                        Value::Null,
                        "write",
                        "server",
                    )
                })
                .collect();
            plexus.tools = json!({ "tools": tools });
        },
        |_| {},
    );
    wait(&mut rt, "the first rows show", |rt| shows(rt, "Tool 0"));
    reveal(&mut rt, last);
    press_at(&mut rt, last, "turn-off");
    assert_eq!(
        sets(),
        [json!({ "connection_id": CONNECTION, "tool": format!("tool_{last}"), "off": true })]
    );
    // The label editor opens and closes near the end too.
    press_at(&mut rt, last - 1, "change-label");
    assert!(shows(&rt, LABEL_QUESTION));
    let cancel = drafted(&rt, "cancel");
    let (side, reach) = (
        crate::panes::catalog::side::scroll_key(side_pane(&rt.state)),
        cancel.clone(),
    );
    rt.update(move |_, tx| tx.scroll_into_view_in(side, reach));
    frames(&mut rt);
    press(&mut rt, &cancel);
    assert!(!shows(&rt, LABEL_QUESTION));
}

/// How one change is pressed in a window listing `outcome_tools`.
#[derive(Clone, Copy, Debug)]
enum How {
    Approve,
    TurnOff,
    TurnOn,
    MarkRead,
}

/// The tools the outcome cases change: the recorded held tool, a tool on
/// that changes data, and a tool switched off.
fn outcome_tools() -> Value {
    let mut tools = tools_with("search", |row| row["label"] = json!("write"));
    tools["tools"].as_array_mut().unwrap().push(tool(
        "archive",
        "Archive",
        "off",
        Value::Null,
        "write",
        "server",
    ));
    tools
}

/// Presses the change `how` and returns the name of the tool it changes.
fn change(rt: &mut Runtime<App>, how: How) -> &'static str {
    let pane = side_pane(&rt.state);
    match how {
        How::Approve => {
            press_at(rt, REMOVE, "review");
            press_draft(rt, "approve");
            "remove"
        }
        How::TurnOff => {
            press_at(rt, SEARCH, "turn-off");
            "search"
        }
        How::TurnOn => {
            press_at(rt, 2, "turn-on");
            "archive"
        }
        How::MarkRead => {
            press_at(rt, SEARCH, "change-label");
            press(rt, &choice_key(pane, Choice::Read));
            press_draft(rt, "save");
            "search"
        }
    }
}

type Answer = fn(&str, &Value) -> Result<Vec<u8>, CallError>;

#[test]
fn every_result_says_its_own_line_once_the_list_after_it_answers() {
    const UNCONFIRMED: &str = "The change couldn\u{2019}t be confirmed.";
    const GONE: &str = "This tool is no longer available as shown.";
    const REFUSED: &str = "Service Connections refused the change.";
    const CHANGED_ON: &str = "The tool changed. Review the current version before trying again.";
    let cases: [(How, Answer, Option<&str>); 19] = [
        (How::Approve, made, None),
        (How::TurnOff, made, None),
        (How::TurnOn, made, None),
        (How::MarkRead, made, None),
        (
            How::Approve,
            |_, _| wrapped(&json!({ "outcome": "approved", "tools": ["search"] })),
            Some(UNCONFIRMED),
        ),
        (
            How::Approve,
            |_, _| wrapped(&json!({ "outcome": "approved", "tools": ["remove", "search"] })),
            Some(UNCONFIRMED),
        ),
        (
            How::TurnOff,
            |_, _| wrapped(&json!({ "outcome": "updated", "tool": "remove" })),
            Some(UNCONFIRMED),
        ),
        (
            How::Approve,
            |_, _| wrapped(&json!({ "outcome": "declined" })),
            Some("The change was declined."),
        ),
        (
            How::TurnOn,
            |_, _| refusal("operator_confirmation_unavailable"),
            Some("This computer couldn\u{2019}t ask you to verify it\u{2019}s you."),
        ),
        (
            How::Approve,
            |_, _| refusal("tool_revision_changed"),
            Some(
                "The tool changed during approval. Review the current version before approving it.",
            ),
        ),
        (
            How::TurnOn,
            |_, _| refusal("tool_revision_changed"),
            Some(CHANGED_ON),
        ),
        (
            How::MarkRead,
            |_, _| refusal("tool_revision_changed"),
            Some(CHANGED_ON),
        ),
        (How::Approve, |_, _| refusal("unknown_tool"), Some(GONE)),
        (How::Approve, |_, _| refusal("tool_not_held"), Some(GONE)),
        (
            How::TurnOff,
            |_, _| refusal("tools_not_from_server"),
            Some(GONE),
        ),
        (
            How::Approve,
            |_, _| refusal("credential_returning_tool"),
            Some(rules::RETURNS_CREDENTIALS),
        ),
        (
            How::TurnOff,
            |_, _| refusal("invalid_request"),
            Some(REFUSED),
        ),
        (How::TurnOff, |_, _| refusal("rate_limited"), Some(REFUSED)),
        (
            How::TurnOff,
            |_, _| Err(CallError::OutcomeUnknown("the route closed".into())),
            Some(UNCONFIRMED),
        ),
    ];
    let mut all = cases.to_vec();
    all.push((
        How::TurnOff,
        |_, _| wrapped(&json!({ "outcome": "queued", "tool": "search" })),
        Some(UNCONFIRMED),
    ));
    for (how, answer, words) in all {
        let case = format!("{how:?} answered {words:?}");
        let (mut rt, _) = window(
            move |plexus| {
                plexus.tools = outcome_tools();
                plexus.wrote = answer;
            },
            |_| {},
        );
        wait(&mut rt, "the rows show", |rt| shows(rt, "Archive"));
        let tool = change(&mut rt, how);
        wait(&mut rt, &case, |rt| {
            list_reads().len() == 2 && live(rt, tool)
        });
        assert_eq!(writes(), 1, "{case}: sent once");
        let index = match tool {
            "remove" => REMOVE,
            "search" => SEARCH,
            _ => 2,
        };
        let notice = control(&rt, index, "notice");
        match words {
            Some(words) => assert!(
                notice_shows(&rt, words) && rect_of(&rt, &notice).is_some(),
                "{case}"
            ),
            None => assert!(
                rect_of(&rt, &notice).is_none(),
                "{case}: a change made shows only the list after it"
            ),
        }
        frames(&mut rt);
        assert_eq!(writes(), 1, "{case}: never sent again");
    }
}

/// A destructive tool labelled "Changes data", for which Service Connections
/// asks the person first: until they answered the old label stands, a yes
/// shows the new one, and a declined check leaves the old one and says so.
#[test]
fn a_less_strict_label_shows_only_once_the_person_confirmed_it() {
    const SET: &str = "connections.tools.set";
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/connections-app-v1.26/tools-set-less-strict.json"
    ))
    .unwrap();
    for confirms in [true, false] {
        let (mut rt, pane) = listed();
        plexus(|plexus| plexus.hold = vec![SET]);
        press_at(&mut rt, REMOVE, "change-label");
        press(&mut rt, &choice_key(pane, Choice::Write));
        press_draft(&mut rt, "save");
        let mut asked = recorded["request"]["params"].clone();
        asked["connection_id"] = json!(CONNECTION);
        assert_eq!(sets(), [asked]);
        assert_eq!(count(&rt, rules::DESTRUCTIVE), 1, "nothing is said yet");
        assert_eq!(count(&rt, rules::CHANGES_DATA), 0);
        let answer = if confirms {
            plexus(|plexus| {
                plexus.tools = tools_with("remove", |row| {
                    row["label"] = json!("write");
                    row["label_source"] = json!("you");
                })
            });
            recorded["reply"]["body"].clone()
        } else {
            json!({ "outcome": "declined" })
        };
        update(&mut rt, move |s| {
            assert!(answer_held_for_test(s, SET, wrapped(&answer)));
        });
        wait(&mut rt, "the list after the answer", |rt| {
            list_reads().len() == 2 && live(rt, "remove")
        });
        let (destructive, changes_data) = if confirms { (0, 1) } else { (1, 0) };
        assert_eq!(count(&rt, rules::DESTRUCTIVE), destructive);
        assert_eq!(count(&rt, rules::CHANGES_DATA), changes_data);
        assert_eq!(notice_shows(&rt, "The change was declined."), !confirms);
        frames(&mut rt);
        assert_eq!(writes(), 1, "never sent again");
    }
}

#[test]
fn a_refusals_own_words_reach_neither_the_log_nor_the_window() {
    let (mut rt, _) = window(
        |plexus| {
            // Hundreds of rows that can't be read beside the two that can.
            let mut tools = sample_tools();
            let rows = tools["tools"].as_array_mut().unwrap();
            for i in 0..500 {
                rows.push(json!({ "name": "", "title": format!("XYZZY row {i}") }));
            }
            plexus.tools = tools;
            plexus.wrote = |_, _| {
                Err(CallError::Module(ErrorBody {
                    code: "XYZZY_code".into(),
                    message: "XYZZY message from the server".into(),
                    detail: Some(json!({ "why": "XYZZY detail", "tool": "search" })),
                }))
            };
        },
        |_| {},
    );
    let lines = alfonso_core::log::capture(|| {
        wait(&mut rt, "the rows show", |rt| shows(rt, "Search"));
        press_at(&mut rt, SEARCH, "turn-off");
        wait(&mut rt, "the refusal shows", |rt| {
            notice_shows(rt, "Service Connections refused the change.")
        });
    });
    assert!(
        lines.iter().all(|line| !line.contains("XYZZY")),
        "{lines:#?}"
    );
    assert!(lines.len() <= 12, "{} lines: {lines:#?}", lines.len());
    assert!(lines.iter().all(|line| line.len() < 400), "{lines:#?}");
    assert!(!rt.accessibility_json().to_string().contains("XYZZY"));
    assert!(!rt.elements().iter().any(|e| {
        e.text.as_deref().is_some_and(|text| text.contains("XYZZY"))
            || e.label
                .as_deref()
                .is_some_and(|label| label.contains("XYZZY"))
    }));
    assert_eq!(sets().len(), 1);
}

#[test]
fn a_change_out_across_a_reconnect_is_never_sent_again() {
    let (mut rt, _) = listed();
    plexus(|plexus| plexus.hold = vec!["connections.tools.set"]);
    press_at(&mut rt, SEARCH, "turn-off");
    assert_eq!(sets().len(), 1);
    update(&mut rt, |s| {
        watch_ends_for_test(s, Err("the route closed".into()))
    });
    assert!(!live(&rt, "search"));
    update(&mut rt, |s| frame_for_test(s, &digest()));
    wait(&mut rt, "the overview and list after the reconnect", |rt| {
        list_reads().len() == 2 && !rt.state.data.connection_tools.shared.wants_overview()
    });
    assert!(!live(&rt, "search"), "the change is still out");
    plexus(|plexus| plexus.tools = tools_with("search", |row| row["status"] = json!("off")));
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools.set",
            wrapped(&json!({ "outcome": "updated", "tool": "search" }))
        ));
    });
    wait(&mut rt, "the list after the result", |rt| {
        live(rt, "search")
    });
    assert!(enabled(&rt, &control(&rt, SEARCH, "turn-on")));
    update(&mut rt, |s| {
        watch_ends_for_test(s, Err("lost again".into()))
    });
    update(&mut rt, |s| frame_for_test(s, &digest()));
    wait(&mut rt, "live again", |rt| live(rt, "search"));
    assert_eq!(sets().len(), 1, "never sent again");
}
