use super::*;

const NOW: u64 = END - 1;

#[test]
fn chat_records_follow_only_selected_chats_on_the_named_computer() {
    let mut s = complete(|_, _| {});
    assert!(s.selected_chats(A, NOW).unwrap().is_none());
    assert_eq!(s.selected_chat_count(A, NOW), Ok(0));
    assert_eq!(s.selected_chat_count(C, NOW), Err(Problem::InvalidRoster));
    assert_eq!(s.selected_chats(C, NOW).err(), Some(Problem::InvalidRoster));
    s.set(A, GroupId::Chats, true).unwrap();
    assert_eq!(s.selected_chat_count(A, NOW), Ok(0));
    assert!(s.selected_chats(A, NOW).unwrap().is_none());
    s.set(A, GroupId::QuickSessions, true).unwrap();
    let quick = s.selected_chats(A, NOW).unwrap().unwrap();
    assert_eq!(quick.computer(), A);
    // Agent Coordination counts three other chats it will keep regardless
    // of the choices. Their records must not enter this review.
    let [chat] = quick.rows() else {
        panic!("expected one quick session")
    };
    assert_eq!(chat.runner.as_deref(), Some("broca"));
    assert_eq!(chat.harness, "broca");
    assert_eq!(chat.session_id, "quick-idle");
    assert!(s.selected_chats(B, NOW).unwrap().is_none());
    s.set(B, GroupId::WorkerChats, true).unwrap();
    let other = s.selected_chats(B, NOW).unwrap().unwrap();
    assert_eq!(other.computer(), B);
    assert_eq!(other.rows().len(), 1);
    assert_eq!(other.rows()[0].session_id, "alfonso:bg_review_done");
    s.set(A, GroupId::Notes, true).unwrap();
    s.set(A, GroupId::QuickSessions, true).unwrap();
    assert!(quick.current(&s, NOW));
    s.set(A, GroupId::WorkerChats, true).unwrap();
    assert!(!quick.current(&s, NOW));
    let both = s.selected_chats(A, NOW).unwrap().unwrap();
    assert_eq!(s.selected_chat_count(A, NOW), Ok(both.rows().len()));
    assert_eq!(s.selected_chat_count(B, NOW), Ok(1));
    assert_eq!(both.rows(), [chat.clone(), other.rows()[0].clone()]);
    s.set(A, GroupId::WorkerChats, false).unwrap();
    assert!(!both.current(&s, NOW));
    assert!(
        !quick.current(&s, NOW),
        "a late reply cannot restore old choices"
    );
    assert!(other.current(&s, NOW));
    assert!(s.selected_chats(A, NOW).unwrap().unwrap().current(&s, NOW));
    s.set(A, GroupId::QuickSessions, false).unwrap();
    assert!(s.selected_chats(A, NOW).unwrap().is_none());
    assert!(!other.current(&s, END));
    assert_eq!(s.selected_chats(B, END).err(), Some(Problem::Expired));
    assert_eq!(s.selected_chat_count(A, END), Err(Problem::Expired));
    let mut fresh = complete(|_, _| {});
    fresh.set(B, GroupId::WorkerChats, true).unwrap();
    assert!(!other.current(&fresh, NOW));
}

#[test]
fn a_record_read_keeps_distinct_runners_and_never_truncates_a_large_selection() {
    let mut s = complete(|query, body| {
        if query.computer() == A && query.owner == Owner::AgentCoordination {
            let group = &mut body["groups"][0];
            let rows = (0..1000)
                .map(|i| {
                    json!({
                        "harness":"broca", "runner":format!("runner-{i}"), "session_id":"same"
                    })
                })
                .collect::<Vec<_>>();
            group["counts"]["chats"] = json!(rows.len());
            group["chats"] = json!(rows);
        }
    });
    s.set(A, GroupId::QuickSessions, true).unwrap();
    let full = s.selected_chats(A, NOW).unwrap().unwrap();
    assert_eq!(full.rows().len(), 1000);
    assert_eq!(s.selected_chat_count(A, NOW), Ok(1000));
    assert_eq!(full.rows()[999].runner.as_deref(), Some("runner-999"));
    s.set(A, GroupId::WorkerChats, true).unwrap();
    assert!(!full.current(&s, NOW));
    assert_eq!(s.selected_chats(A, NOW).err(), Some(Problem::TooLarge));
    assert_eq!(s.selected_chat_count(A, NOW), Err(Problem::TooLarge));
}
