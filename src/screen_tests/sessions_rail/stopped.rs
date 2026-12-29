use super::*;
use alfonso_core::panes::quick_sessions::ScopeStatus;
use alfonso_core::panes::stopped_by_error::WORDS;
use alfonso_core::wire::residence::LastTurnFailed;

const TITLE: &str = "Investigate the unexpected failure in the nightly Windows checks";
const ID: &str = "shared-id";

fn failed(row: &mut Value, at: i64, activity: &str) {
    row["activity"] = json!(activity);
    row["last_turn_failed"] = json!({
        "at_ms": at,
        "in_a_row": 2,
        "code": "provider_code",
        "message": "provider message",
    });
}

fn under_row(rig: &Rig, owner: &str, words: &str) -> Option<ElementInfo> {
    let row = element(&rig.rt, &key_of(owner, ID))?;
    rig.rt.elements().into_iter().find(|element| {
        !element.exiting
            && element.path.starts_with(&row.path)
            && element.text.as_deref() == Some(words)
    })
}

#[test]
fn session_error_mark_keeps_its_title_and_height_and_follows_the_chat_on_its_computer() {
    // At the minimum window width the open rail has its ordinary fixed width.
    let (mut rig, a, _) = two(
        (720., 480.),
        |rig| {
            vec![session(
                rig,
                (A, "Studio"),
                ID,
                Some(TITLE),
                "/w/folder-name",
                1,
            )]
        },
        |rig| {
            let mut row = session(rig, (B, "Workshop"), ID, None, "/w/notes", 2);
            failed(&mut row, rig.rt.state.model.now - 2000, "idle");
            vec![row]
        },
    );
    rig.ready_paired(A, &a);
    let before = element(&rig.rt, &key_of(A, ID)).unwrap().rect;
    let title = under_row(&rig, A, TITLE).unwrap();
    assert!(
        title.text_cut,
        "the long title already gives way at the rail edge"
    );
    let other = under_row(&rig, B, WORDS).unwrap();
    assert!(other.help.unwrap().contains("\nWorkshop · notes · "));
    let at = rig.rt.state.model.now - 1000;
    let mut row = session(&rig, (A, "Studio"), ID, Some(TITLE), "/w/folder-name", 1);
    failed(&mut row, at, "idle");
    a.script.set_rows(vec![row.clone()]);
    a.notice(&json!({"version": 1, "changed": [ID]}));
    rig.until("the paired session's error mark", |rig| {
        under_row(rig, A, WORDS).is_some()
    });
    let marked = under_row(&rig, A, WORDS).unwrap();
    assert!(!marked.text_cut);
    assert_eq!(
        marked.help.as_deref(),
        Some("The last 2 turns ended in an error. Open the chat to see it.\nfolder-name")
    );
    assert!(under_row(&rig, A, "folder-name").is_none());
    assert_eq!(element(&rig.rt, &key_of(A, ID)).unwrap().rect, before);
    assert_eq!(under_row(&rig, A, TITLE).unwrap().rect, title.rect);

    rig.rt
        .update(|s, _| *s.windows.first_mut().window_active = false);
    click_row(&mut rig.rt, A, ID);
    rig.until("the inactive window shows the session's chat", |rig| {
        chat::shown(rig).is_some()
    });
    assert!(under_row(&rig, A, WORDS).is_some());
    chat::in_front(&mut rig.rt);
    rig.until("the opened chat clears its error mark", |rig| {
        under_row(rig, A, "folder-name").is_some() && under_row(rig, A, WORDS).is_none()
    });
    assert!(
        under_row(&rig, B, WORDS).is_some(),
        "the other computer's same ID is not seen"
    );
    chat::back(&mut rig.rt);

    failed(&mut row, at + 1, "working");
    a.script.set_rows(vec![row.clone()]);
    a.notice(&json!({"version": 2, "changed": [ID]}));
    rig.until("a new run's ring", |rig| {
        element(&rig.rt, "working-ring").is_some()
    });
    assert!(
        under_row(&rig, A, WORDS).is_none(),
        "working wins over an unseen error"
    );

    failed(&mut row, at + 2, "idle");
    a.script.set_rows(vec![row]);
    a.notice(&json!({"version": 3, "changed": [ID]}));
    rig.until("the later error marks the row again", |rig| {
        under_row(rig, A, WORDS).is_some()
    });
}

#[test]
fn session_error_mark_forgets_a_deleted_session_only_after_a_complete_list() {
    let (mut rig, a, _) = two(
        (980., 640.),
        |rig| {
            let mut row = session(
                rig,
                (A, "Studio"),
                ID,
                Some("Read the notes"),
                "/w/notes",
                1,
            );
            failed(&mut row, rig.rt.state.model.now - 1000, "idle");
            vec![row]
        },
        |_| Vec::new(),
    );
    rig.ready_paired(A, &a);
    let key = row_key_of(A, ID);
    let failure: LastTurnFailed = rig
        .host()
        .engine()
        .row(&key)
        .unwrap()
        .last_turn_failed
        .clone()
        .unwrap();
    let seen = |rig: &Rig| {
        rig.rt
            .state
            .session_stopped_by_error(&key, Some(&failure), false)
            .is_none()
    };
    assert!(!seen(&rig));
    chat::in_front(&mut rig.rt);
    click_row(&mut rig.rt, A, ID);
    rig.until("the chat's failure is seen", seen);
    chat::back(&mut rig.rt);

    a.notice(&json!({"version": 1, "deleted": [ID]}));
    rig.until("the watch removes the row from the rail", |rig| {
        rig.rows(1, A).is_empty()
    });
    assert!(seen(&rig), "the list has not confirmed the deletion yet");

    a.script
        .queue_page(json!({"result": {"sessions": [{"id": "unreadable"}]}}));
    a.notice(&json!({"version": 2, "changed": [ID]}));
    rig.until("the incomplete list", |rig| {
        rig.status(1, A) == Some(ScopeStatus::IncompleteOrFailed)
    });
    assert!(
        seen(&rig),
        "the incomplete list did not forget what was seen"
    );

    a.script.set_rows(Vec::new());
    a.notice(&json!({"version": 3, "changed": [ID]}));
    rig.until(
        "a complete list no longer contains the deleted session",
        |rig| rig.status(1, A) == Some(ScopeStatus::Complete) && rig.rows(1, A).is_empty(),
    );
    assert!(
        !seen(&rig),
        "the complete list discarded the deleted session's record"
    );
}
