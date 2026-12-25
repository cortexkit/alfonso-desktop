use super::*;

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/session-cards-v1")
            .join(format!("{name}.json")),
    )
    .unwrap()
}

#[test]
fn quick_session_list_get_and_watch_offer_only_one_time_answers() {
    let (listed, next, unreadable) = page(&sample("desktop-list-reply")).unwrap();
    assert!(unreadable.is_empty() && next.is_none());
    assert_eq!(listed.len(), 2);
    for (name, choices) in [
        ("access", ["allow_once", "deny"]),
        ("sandbox", ["run_once", "decline"]),
    ] {
        let got =
            card(&serde_json::from_slice(&sample(&format!("{name}-desktop-get-reply"))).unwrap())
                .unwrap();
        let Item::Changed { card: changed, .. } =
            item(&sample(&format!("{name}-watch-created"))).unwrap()
        else {
            panic!("expected a new card")
        };
        assert_eq!(&*changed, &got);
        assert!(listed.contains(&got));
        assert_eq!(got.agent, None);
        assert_eq!(
            got.options
                .iter()
                .map(|o| o.id.as_str())
                .collect::<Vec<_>>(),
            choices
        );
        if name == "access" {
            assert_eq!(got.subject.as_deref(), Some("Quick session"));
            assert!(AnswerRequest::new(&got, "allow_scope", vec![]).is_err());
            for id in choices {
                assert_eq!(AnswerRequest::new(&got, id, vec![]).unwrap().choice(), id);
            }
        } else {
            use sandbox_escape::Choice;
            let kept = AnswerRequests::default();
            let request = |choice| AnswerRequest::command(&got, choice, true, true, 10_000, &kept);
            assert!(request(Choice::Always).is_err());
            for choice in [Choice::RunOnce, Choice::Decline] {
                let answer = request(choice).unwrap();
                assert_eq!(answer.choice(), choice.id());
                assert_eq!(answer.include_worktrees(), None);
                let body: Value = serde_json::from_slice(answer.body()).unwrap();
                assert!(body["params"].get("includeWorktrees").is_none());
            }
        }
    }
}
