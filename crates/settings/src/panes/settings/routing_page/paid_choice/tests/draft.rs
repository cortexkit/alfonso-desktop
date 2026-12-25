//! The question on the page itself, where an answer is a change of the
//! draft.

use super::super::notice::{Line, Notice, notice as notice_with};
use super::*;
use crate::panes::settings::routing_page::words::Names;

/// The notice with the page's own names and no vault lookup.
fn notice(draft: &PageDraft) -> Option<Notice> {
    notice_with(draft, &Names::of(draft.page()?))
}

/// The page read as `saved`.
fn shown(saved: Page) -> PageDraft {
    let mut draft = PageDraft::default();
    draft.link_changed(true);
    draft.shown_in(1);
    let read = draft.poll(Instant::now()).request.unwrap();
    assert!(draft.answered(read.id, Ok(saved)));
    draft
}

fn line(picked: Option<bool>) -> Vec<Line> {
    vec![Line {
        plan: PLAN.into(),
        company: "Example AI".into(),
        locked: None,
        picked,
    }]
}

#[test]
fn an_answer_on_the_page_is_a_change_of_the_draft_that_the_other_one_replaces() {
    let mut draft = shown(page("open"));
    let notice_of = |draft: &PageDraft| notice(draft).expect("the notice").lines;
    assert_eq!(notice_of(&draft), line(None));
    for (case, on) in [("after-yes", true), ("after-no", false)] {
        let change = AskedChange::Own(notice_of(&draft)[0].change(on));
        draft.press(&change, By::Press).unwrap();
        assert_eq!(notice_of(&draft), line(Some(on)), "at once");
        let asked = draft.poll(Instant::now()).request.unwrap();
        let PageQuery::Change { change: sent, .. } = &asked.query else {
            panic!("the change goes to routing");
        };
        let sent = serde_json::to_value(sent).unwrap();
        assert_eq!(sent, json!({"kind": "paid_choice", "plan": PLAN, "on": on}));
        assert!(draft.answered(asked.id, Ok(page(case))));
        // Routing says the question is answered in the draft. It stands
        // until that is saved.
        assert_eq!(notice_of(&draft), line(Some(on)));
    }
    assert!(draft.discard());
    assert_eq!(notice_of(&draft), line(None));
}

#[test]
fn the_page_says_nothing_while_tasks_can_run() {
    assert_eq!(notice(&shown(page("second-key-after-a-saved-yes"))), None);
    assert_eq!(notice(&shown(saved_as("after-no"))), None);
}

#[test]
fn a_locked_plan_says_why_and_takes_no_change() {
    let mut reply = reply("open");
    reply["paid_choice"]["plans"][0]["locked"] = json!("set_for_all_computers");
    reply["plans"][0]["paid_automatic"]["locked"] = json!("set_for_all_computers");
    let mut draft = shown(decoded(&reply));
    let line = notice(&draft).unwrap().lines.remove(0);
    assert!(line.locked.is_some());
    let change = AskedChange::Own(line.change(true));
    assert!(draft.press(&change, By::Press).is_err());
}

#[test]
fn a_switch_and_an_answer_set_the_same_thing() {
    let mut draft = shown(page("open"));
    let yes = AskedChange::Own(Change::PaidAutomatic {
        plan: PLAN.into(),
        on: true,
    });
    draft.press(&yes, By::Press).unwrap();
    assert_eq!(notice(&draft).unwrap().lines, line(Some(true)));
    let no = AskedChange::Own(line(None)[0].change(false));
    assert!(draft.press(&no, By::Press).is_err(), "one waits already");
}

#[test]
fn a_plan_named_by_its_account_id_is_called_by_the_accounts_name() {
    let account_id = "apikey:xai:3f2a9b1c";
    let mut reply = reply("open");
    reply["plans"][0]["id"] = json!(account_id);
    reply["plans"][0]["accounts"][0]["account_id"] = json!(account_id);
    reply["plans"][0]["accounts"][0]["label"] = Value::Null;
    reply["paid_choice"]["plans"][0]["id"] = json!(account_id);
    let draft = shown(decoded(&reply));

    let lookup =
        || std::collections::HashMap::from([(account_id.to_owned(), "Studio xAI".to_owned())]);
    let names = Names::of(draft.page().unwrap()).with_accounts(Some(lookup()));
    let said = notice_with(&draft, &names).unwrap();
    assert_eq!(said.lines[0].company, "Studio xAI");
    assert_eq!(
        said.text,
        "You have no subscription, and Fonsos may not use your Studio xAI key by themselves yet. \
         Each use costs money."
    );
    assert!(!said.text.contains("apikey"));

    // A label from routing wins over the vault's name for the account.
    let mut labelled = reply.clone();
    labelled["plans"][0]["accounts"][0]["label"] = json!("From routing");
    let labelled = shown(decoded(&labelled));
    let names = Names::of(labelled.page().unwrap()).with_accounts(Some(lookup()));
    assert_eq!(
        notice_with(&labelled, &names).unwrap().lines[0].company,
        "From routing"
    );
}
