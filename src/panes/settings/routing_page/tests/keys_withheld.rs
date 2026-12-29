//! The notice about keys that the vault keeps from routing: it stands over
//! every tab, also beside plans that work, and its button has the vault file
//! one card.

use alfonso_core::panes::keys_withheld::{ALLOW, OPEN};
use alfonso_core::wire::access_request::{Answer, Permission};
use alfonso_core::wire::consent::{self, Update};

use super::*;
use crate::dialog::Dialog;
use crate::panes::ask_dialog::vault_access_scenes::routing_record;
use crate::source::vault_access;

const GROUP: &str = "llm-gateway";
const SENTENCE: &str = "AI Model Routing isn’t allowed to see your company gateway keys, so it can’t offer their models.";

/// The page as it is read while `groups` are withheld.
fn page(groups: &[&str]) -> Value {
    let mut page = sample(PAGE);
    if !groups.is_empty() {
        page["keys_withheld"] = json!(groups);
    }
    page
}

fn opened(groups: &[&str]) -> Runtime<App> {
    let mut rt = unread();
    rt.update(|s, _| {
        vault_access::sample(&mut s.data);
        s.data.vault_access.sent = Some(Vec::new());
        *s.windows.first_mut().window_active = true;
    });
    answer(&mut rt, &page(groups));
    rt.update(|s, _| settings_read(s));
    settle(&mut rt, 3);
    let _ = crate::gate::take_authorized();
    rt
}

fn label(rt: &Runtime<App>) -> Option<String> {
    let key = part(rt, "allow-keys");
    let elements = rt.elements();
    let button = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))?;
    button.label.as_deref().map(str::to_owned)
}

fn card_waits(rt: &mut Runtime<App>, waits: bool) {
    rt.update(move |s, _| {
        let cards = waits.then(|| consent::card(&routing_record(GROUP)).unwrap());
        s.data
            .approvals
            .apply(Update::All(cards.into_iter().collect()));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        s.wake_for_poll();
    });
    settle(rt, 4);
}

#[test]
fn the_notice_stands_on_every_tab_only_while_keys_are_withheld() {
    let older = opened(&[]);
    assert!(!says(&older, SENTENCE));
    assert!(label(&older).is_none());

    let mut rt = opened(&[GROUP]);
    let plans = &rt.state.data.routing_page.draft().page().unwrap().plans;
    assert!(!plans.is_empty(), "it stands beside plans that work");
    for tab in [Tab::Tasks, Tab::Models, Tab::Plans, Tab::Simulation] {
        if shown(&rt.state, FIRST) != Some(tab) {
            let key = tabs::tab_key(pane(&rt, FIRST), tab);
            click_on(&mut rt, &key);
        }
        assert!(says(&rt, SENTENCE), "{tab:?}");
        assert_eq!(label(&rt).as_deref(), Some(ALLOW), "{tab:?}");
    }
}

#[test]
fn a_press_held_over_a_change_of_key_group_cannot_request_the_new_group() {
    let mut rt = opened(&[GROUP]);
    let button = part(&rt, "allow-keys");
    crate::screen_tests::let_pass(&mut rt, 1.);
    let [x, y, w, h] = rect_of(&rt, &button).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| wire::refresh_keys(s));
    settle(&mut rt, 3);
    answer(&mut rt, &page(&["llm-provider"]));
    let [left, top, w, h] = rect_of(&rt, &button).unwrap();
    assert!(x > left && x < left + w && y > top && y < top + h);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(rt.state.data.vault_access.sent.as_ref().unwrap().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    crate::screen_tests::let_pass(&mut rt, 1.);
    click_on(&mut rt, &button);
    assert_eq!(
        crate::gate::take_authorized(),
        [Permission::offered("striatum", "llm-provider")
            .unwrap()
            .request()]
    );
}

#[test]
fn a_press_on_the_notice_opens_its_card_and_the_page_is_read_after_the_answer() {
    let mut rt = opened(&[GROUP]);
    let button = part(&rt, "allow-keys");
    crate::screen_tests::let_pass(&mut rt, 1.);
    click_on(&mut rt, &button);
    let gateway = Permission::offered("striatum", GROUP).unwrap();
    assert_eq!(crate::gate::take_authorized(), [gateway.request()]);
    assert_eq!(rt.state.data.vault_access.sent.as_ref().unwrap().len(), 1);
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        vault_access::answered(&mut s.data, gateway, Answer::Filed, now);
    });
    card_waits(&mut rt, true);
    let card = |rt: &Runtime<App>| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::Ask(opened)) if opened.id == "el_1"
        )
    };
    assert!(card(&rt));
    push(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(label(&rt).as_deref(), Some(OPEN));
    assert_eq!(asked(&mut rt), Vec::<Value>::new(), "nothing was answered");

    card_waits(&mut rt, false);
    assert!(says(&rt, SENTENCE), "what was read stands until the answer");
    answer(&mut rt, &page(&[]));
    assert!(!says(&rt, SENTENCE));
    assert!(label(&rt).is_none());
}
