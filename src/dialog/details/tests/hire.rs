//! A hire's rows in its details dialog: what it is in charge of, which
//! Change… sends to Prefrontal, and whom it reports to, which a workspace head
//! has none of.

use alfonso_core::wire::residence::Residence;

use super::*;

/// Gives the window's Alfonso the sampled details of a hire, or of a
/// workspace head.
fn as_sampled(rt: &mut Runtime<App>, id: &str, cto: bool) -> Option<String> {
    let name = if cto {
        "details-workspace-head"
    } else {
        "details-supervised-alfonso"
    };
    let sampled = crate::dialog::hire::scenes::sample(name);
    let (mut details, _) =
        alfonso_core::wire::details::details(sampled["reply"].to_string().as_bytes()).unwrap();
    let id = id.to_owned();
    let head = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != id)
        .map(|agent| agent.id.clone());
    if !cto {
        details.supervisor = head.clone();
    }
    rt.update(move |s, _| {
        s.data.details.by_agent.insert(id.clone(), details);
        if cto {
            let fleet = crate::dialog::hire::scenes::sample("fleet-hired-agents");
            let mut row = fleet["reply"]["result"]["agents"][1].clone();
            row["agentId"] = json!(id);
            let row: Residence = serde_json::from_value(row).unwrap();
            s.data.residences.rows.insert(id, row);
        }
    });
    settle(rt, 3);
    head.filter(|_| !cto)
}

#[test]
fn a_hires_details_show_whom_it_reports_to_and_a_workspace_heads_none() {
    let (mut rt, id, _) = window();
    let head = as_sampled(&mut rt, &id, false).expect("another Fonso heads it");
    show(&mut rt, &id);
    assert!(element(&rt, |e| e.key.as_deref() == Some("details-reports-row")).is_some());
    let head_name = rt.state.agent(&head).unwrap().name.clone();
    assert!(text(&rt, &head_name), "the head is named");
    assert!(text(&rt, "Triage new GitHub issues for this project."));
    assert!(rect_of(&rt, REPORTS_OPEN).is_some());
    assert!(rect_of(&rt, PERSONA).is_some());
    press(&mut rt, REPORTS_OPEN);
    assert!(
        opened(&rt.state, crate::state::FIRST).is_none(),
        "Open shows the head's page in place of the dialog"
    );

    let (mut rt, id, _) = window();
    as_sampled(&mut rt, &id, true);
    show(&mut rt, &id);
    assert!(
        element(&rt, |e| e.key.as_deref() == Some("details-reports-row")).is_none(),
        "a workspace head is hired under no project head, so it has no Reports to row"
    );
    assert!(
        element(&rt, |e| e.key.as_deref() == Some("details-place-row")).is_none(),
        "with no head above it and none under it, it has no Place row either"
    );
    // A workspace head's persona is any head persona, chosen and changed
    // like any Alfonso's.
    assert!(
        rect_of(&rt, PERSONA).is_some(),
        "its persona can be changed"
    );
    let source = rules::window::persona_line(Some("@cortexkit/persona-swe-head 42.0.0"));
    assert!(text(&rt, &source), "{source}");
}

#[test]
fn purpose_change_sends_set_purpose_once_with_the_words_as_typed() {
    let (mut rt, id, calls) = window();
    as_sampled(&mut rt, &id, false);
    show(&mut rt, &id);
    press(&mut rt, PURPOSE_CHANGE);
    rt.update(|s, _| {
        let opened = opened_mut(s, crate::state::FIRST).unwrap();
        opened.edit = TextEdit::new(" Look after the issues. ");
    });
    settle(&mut rt, 2);
    assert!(sent(&calls, Op::CoreAgentSetPurpose).is_empty());
    press(&mut rt, PURPOSE_SAVE);
    assert_eq!(
        sent(&calls, Op::CoreAgentSetPurpose),
        [json!({"agent_id": id, "purpose": " Look after the issues. "})]
    );
    assert!(matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Rows
    ));
    assert!(text(&rt, "Look after the issues."), "the stored words show");

    // A hire's purpose can't be cleared: Save sends nothing for an empty
    // field and says why.
    press(&mut rt, PURPOSE_CHANGE);
    rt.update(|s, _| {
        opened_mut(s, crate::state::FIRST).unwrap().edit = TextEdit::new("");
    });
    settle(&mut rt, 2);
    press(&mut rt, PURPOSE_SAVE);
    assert_eq!(sent(&calls, Op::CoreAgentSetPurpose).len(), 1);
    assert!(text(&rt, "A hire needs something it is in charge of."));
}
