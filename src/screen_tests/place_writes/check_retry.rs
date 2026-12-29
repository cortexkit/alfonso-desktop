use std::cell::Cell;

use super::*;

pub(super) const FIRST: i64 = 1_784_030_430_000;
pub(super) const DAY: i64 = 86_400_000;

const CHECKING: &str =
    "The earlier reset couldn’t be confirmed. Checking the current limits. No new reset was sent.";
const FAILED: &str =
    "Couldn’t confirm the current limits. Try again to refresh them. No new reset was sent.";
const REFRESHED: &str =
    "The current limits are shown. Hold again only if you want to use a new reset.";

pub(super) fn clock(rt: &mut Runtime<App>, at: i64) -> Rc<Cell<i64>> {
    let clock = Rc::new(Cell::new(at));
    rt.update(|s, _| s.test_clock = Some(clock.clone()));
    clock
}

fn refresh_reply() -> Value {
    let mut row: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/quota-wire-v2/usage-get-row-before.json"
    ))
    .unwrap();
    row["savedResets"]["availableCount"] = json!(1);
    json!({"completeProviders": ["codex"], "result": [row]})
}

fn refresh_answer(op: Op, params: &Value) -> Option<Result<Vec<u8>, CallError>> {
    match op {
        Op::InsulaUsageGet => {
            assert_eq!(params, &json!({}));
            Some(Ok(serde_json::to_vec(&refresh_reply()).unwrap()))
        }
        Op::InsulaUseSavedReset => reset_answer(op, params),
        _ => panic!("unexpected call {op:?}"),
    }
}

fn journal(path: &std::path::Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn seed_legacy(folder: &Folder, target: &Target) {
    fs::write(
        folder.file(),
        json!({(target.key()): "old-reset-id"}).to_string(),
    )
    .unwrap();
}

fn says(rt: &Runtime<App>, expected: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(expected))
}

#[test]
fn an_expired_reset_on_reopen_only_reads_and_a_later_hold_spends_with_a_new_id() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let wanted = target();
    let mut rt = quota_window(
        &folder,
        calls.sender(|_, _| Some(Err(CallError::OutcomeUnknown("recorded lost reset".into())))),
        false,
    );
    clock(&mut rt, FIRST);
    pick_reset(&mut rt, &wanted);
    hold_key(&mut rt);
    let old_id = calls.ids()[0].clone();
    drop(rt);

    let path = folder.file();
    let old_on_read = old_id.clone();
    let reads = Cell::new(0);
    let mut rt = quota_window(
        &folder,
        calls.sender(move |op, params| {
            if op == Op::InsulaUsageGet {
                assert_eq!(params, &json!({}));
                assert_eq!(journal(&path)[target().key()]["id"], old_on_read);
                let at = if reads.replace(1) == 0 {
                    FIRST - 2 * DAY
                } else {
                    FIRST + DAY - 5 * 60_000
                };
                let mut reply = refresh_reply();
                reply["result"][0]["fetchedAt"] = json!(
                    chrono::DateTime::from_timestamp_millis(at)
                        .unwrap()
                        .to_rfc3339()
                );
                return Some(Ok(serde_json::to_vec(&reply).unwrap()));
            }
            reset_answer(op, params)
        }),
        false,
    );
    let time = clock(&mut rt, FIRST + DAY - 1);
    assert_eq!(calls.requests().len(), 1, "reopening made a request");
    pick_reset(&mut rt, &wanted);
    physical(&mut rt, '\n', true, false);
    assert!(rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 0.8);
    time.set(FIRST + DAY);
    until_read_result(&mut rt, FAILED);
    assert_eq!(calls.requests()[1..], [(Op::InsulaUsageGet, json!({}))]);
    assert_eq!(journal(&folder.file())[wanted.key()]["id"], old_id);
    physical(&mut rt, '\n', false, false);

    // The provider read the limits five minutes before this press, but
    // after the unanswered reset. This cached reading can retire its id.
    physical(&mut rt, '\n', true, false);
    until_read_result(&mut rt, REFRESHED);
    assert_eq!(
        calls.requests()[1..],
        [
            (Op::InsulaUsageGet, json!({})),
            (Op::InsulaUsageGet, json!({}))
        ]
    );
    assert_eq!(journal(&folder.file()), json!({}));
    let row = rt
        .state
        .data
        .quotas
        .entries
        .iter()
        .find(|row| row.account.as_deref() == Some(wanted.account.as_str()))
        .unwrap();
    assert_eq!(row.saved_resets.as_ref().unwrap().available_count, 1);
    physical(&mut rt, '\n', true, true);
    wait(&mut rt, 1.6);
    assert_eq!(
        calls.requests().len(),
        3,
        "the held key spent another reset"
    );
    physical(&mut rt, '\n', false, false);
    hold_key(&mut rt);
    let sent = calls.requests();
    assert_eq!(sent.len(), 4);
    assert_eq!(sent[3].0, Op::InsulaUseSavedReset);
    assert_ne!(sent[3].1["request_id"], old_id);
}

fn until_read_result(rt: &mut Runtime<App>, words: &str) {
    for _ in 0..240 {
        if says(rt, words) {
            return;
        }
        rt.frame(0.01);
    }
    assert!(says(rt, words), "waiting for {words:?}");
}

#[test]
fn an_expired_reset_with_a_failed_or_partial_read_remains_interlocked() {
    let folder = Folder::new();
    let wanted = target();
    seed_legacy(&folder, &wanted);
    let calls = Recorded::default();
    let count = Cell::new(0);
    let mut rt = quota_window(
        &folder,
        calls.sender(move |op, _| {
            assert_eq!(op, Op::InsulaUsageGet);
            let next = count.get() + 1;
            count.set(next);
            Some(match next {
                1 => Err(CallError::OutcomeUnknown("recorded failed read".into())),
                2 => {
                    let mut partial = refresh_reply();
                    partial["completeProviders"] = json!([]);
                    Ok(serde_json::to_vec(&partial).unwrap())
                }
                3 => {
                    let mut other = refresh_reply();
                    other["result"][0]["personId"] = json!("a-different-seat");
                    Ok(serde_json::to_vec(&other).unwrap())
                }
                _ => panic!("an extra read was sent"),
            })
        }),
        false,
    );
    clock(&mut rt, FIRST);
    pick_reset(&mut rt, &wanted);
    for number in 1..=3 {
        hold_key(&mut rt);
        assert_eq!(calls.requests().len(), number);
        assert!(says(&rt, FAILED));
        assert_eq!(journal(&folder.file())[wanted.key()]["id"], "old-reset-id");
    }
}

#[test]
fn the_expired_reset_refresh_holds_its_allowance_but_not_another_account() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = quota_window(
        &folder,
        calls.sender(|op, _| match op {
            Op::InsulaUsageGet => None,
            Op::InsulaUseSavedReset => {
                Some(Err(CallError::OutcomeUnknown("recorded lost reset".into())))
            }
            _ => panic!("unexpected call {op:?}"),
        }),
        false,
    );
    let (claude, other_kind) = claude_targets(&rt);
    seed_legacy(&folder, &claude);
    clock(&mut rt, FIRST);
    pick_reset(&mut rt, &claude);
    hold_key(&mut rt);
    assert!(says(&rt, CHECKING));
    let at = pointer_down(&mut rt, &other_kind);
    wait(&mut rt, 1.6);
    pointer_up(&mut rt, at);
    assert_eq!(calls.requests(), [(Op::InsulaUsageGet, json!({}))]);

    let codex = target();
    pick_reset(&mut rt, &codex);
    hold_key(&mut rt);
    let sent = calls.requests();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].0, Op::InsulaUseSavedReset);
    assert_eq!(sent[1].1["account"], codex.account);
    let disk = journal(&folder.file());
    assert_eq!(disk[claude.key()]["id"], "old-reset-id");
    assert_eq!(disk[codex.key()]["id"], sent[1].1["request_id"]);
}

#[test]
fn a_screen_reader_must_start_a_new_sequence_after_an_expired_reset_refresh() {
    let folder = Folder::new();
    let wanted = target();
    seed_legacy(&folder, &wanted);
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(refresh_answer), false);
    clock(&mut rt, FIRST);
    pick_reset(&mut rt, &wanted);
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assistive_reset(&mut rt, &wanted);
    assistive_reset(&mut rt, &wanted);
    assert!(calls.requests().is_empty());
    assistive_reset(&mut rt, &wanted);
    assert_eq!(calls.requests(), [(Op::InsulaUsageGet, json!({}))]);
    until_read_result(&mut rt, REFRESHED);
    assistive_reset(&mut rt, &wanted);
    assert_eq!(reset_label(&rt, &wanted), quotas::RESET_READY_LABEL);
    assistive_reset(&mut rt, &wanted);
    assert_eq!(calls.requests().len(), 1);
    assistive_reset(&mut rt, &wanted);
    let sent = calls.requests();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].0, Op::InsulaUseSavedReset);
    assert_ne!(sent[1].1["request_id"], "old-reset-id");
}

#[test]
fn an_expired_reset_refresh_cancels_an_older_hold_in_another_window() {
    use crate::dialog::usage_account;
    use crate::screen_tests::window_draws::in_window;

    let folder = Folder::new();
    let wanted = target();
    seed_legacy(&folder, &wanted);
    let calls = Recorded::default();
    let mut rt = quota_window(&folder, calls.sender(refresh_answer), false);
    clock(&mut rt, FIRST);
    let second = super::check_windows::second_window(&mut rt);
    let pane = rt
        .state
        .shown_panes(Some(second.as_str()))
        .into_iter()
        .find(|(_, kind)| *kind == Component::Quotas)
        .unwrap()
        .0;
    in_window(&mut rt, &second, |s, tx| {
        usage_account::open(s, pane, &account_id(&wanted), tx)
    });
    let button = usage_account::reset_key(pane, &wanted);
    pick_reset(&mut rt, &wanted);
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assistive_reset(&mut rt, &wanted);
    assistive_reset(&mut rt, &wanted);
    assert!(calls.requests().is_empty());
    rt.with_window(&second, |window| {
        until(window, "the second window's reset button has focus", |rt| {
            focus(rt, &button)
        });
        physical(window, '\n', true, false);
        assert!(
            window
                .state
                .windows
                .get(Some(second.as_str()))
                .holds
                .is_holding()
        );
    })
    .unwrap();

    assistive_reset(&mut rt, &wanted);
    until_read_result(&mut rt, REFRESHED);
    rt.with_window(&second, |window| {
        assert!(
            !window
                .state
                .windows
                .get(Some(second.as_str()))
                .holds
                .is_holding()
        );
        wait(window, 1.6);
        physical(window, '\n', false, false);
    })
    .unwrap();
    assert_eq!(calls.requests(), [(Op::InsulaUsageGet, json!({}))]);
}
