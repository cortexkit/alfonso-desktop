use super::super::reported_scenes::{computers, samples};
use super::{fleet::answer, *};

const DEPLOY: &str = "secrets-1-disclose-deploy-key";
const WAITING: &str = "Revoked · Not confirmed yet";
const DATED_WAITING: &str = "Revoked 14 Nov, 22:13 · Not confirmed yet";
const GROUP_WAITING: &str = "Until Studio confirms a revocation, access may still work there.";

#[test]
fn remote_reports_are_not_offers_on_the_local_key() {
    let records = samples();
    let data = &records["desktop"];
    let mut rt = listed(&records, &data["list"]["desktop"]);
    let heading = "Reported by Studio";
    let automation = "Automation: deploy · Version 2 · GET only";
    wait(&mut rt, "the remote grant group", |rt| {
        has_words(rt, heading)
    });
    settle(&mut rt, 3);
    assert!(has_words(&rt, automation));
    assert!(has_words(
        &rt,
        "A Fonso · Fill in and sign in · For an hour"
    ));
    assert!(rect_of(&rt, DEPLOY).is_some());
    press(&mut rt, DEPLOY);
    wait(&mut rt, "the ordinary key has opened", |rt| {
        has_words(rt, "No active Fonso permissions listed for this computer.")
    });
    assert_eq!(report_buttons(&rt).len(), 3);
    assert!(
        rt.elements()
            .iter()
            .all(|e| !e
                .key
                .as_deref()
                .is_some_and(|k| k.starts_with("secrets-revoke-")
                    && !k.starts_with("secrets-revoke-report-")))
    );
    rt.update(|s, _| {
        let agent = &mut s.model.agents[0];
        agent.id = "build-agent".into();
        agent.name = "Cedar".into();
    });
    wait(&mut rt, "the reported holder has a name", |rt| {
        has_words(rt, "Cedar · Fill in and sign in · For an hour")
    });
    type_at(&mut rt, "secrets-search", "STUDIO");
    wait(&mut rt, "Studio, not the local key", |rt| {
        has_words(rt, automation) && rect_of(rt, DEPLOY).is_none()
    });
    quiet("a report is not a request to revoke");
}

fn report_buttons(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("secrets-revoke-report-"))
        .collect()
}

fn listed(records: &Value, list: &Value) -> Runtime<App> {
    let mut rt = window(HOME);
    rt.update(|s, _| computers(s, records));
    answer(&mut rt, "secret.list", list);
    wait(&mut rt, "the ordinary key", |rt| {
        rect_of(rt, DEPLOY).is_some()
    });
    rt
}

fn reports_window(records: &Value) -> Runtime<App> {
    let mut rt = listed(records, &records["desktop"]["list"]["desktop"]);
    rt.update(|s, _| {
        let agent = &mut s.model.agents[0];
        agent.id = "build-agent".into();
        agent.name = "Cedar".into();
    });
    wait(&mut rt, "three reported permissions", |rt| {
        report_buttons(rt).len() == 3
    });
    rt
}

fn review_report(rt: &mut Runtime<App>, revoke: &Value) -> String {
    let id = revoke["request"]["shown"]["grant_id"].as_str().unwrap();
    let button = report_buttons(rt)
        .into_iter()
        .find(|k| k.contains(id))
        .unwrap();
    let confirm = button.replacen("secrets-revoke-", "secrets-confirm-", 1);
    press(rt, &button);
    wait(rt, "review of this report", |rt| {
        rect_of(rt, &confirm).is_some()
    });
    settle(rt, 3);
    quiet("opening the question is not confirmation");
    confirm
}

#[test]
fn a_report_revokes_only_the_recorded_permission_and_waits_for_the_other_computer() {
    let records = samples();
    let data = &records["desktop"];
    for (index, revoke) in data["revokes"].as_array().unwrap().iter().enumerate() {
        let mut rt = reports_window(&records);
        let confirm = review_report(&mut rt, revoke);
        if index == 0 {
            assert!(has_words(
                &rt,
                "This asks Studio and every other computer with this permission to end Cedar’s access. If a key on this computer has the same name, it isn’t affected."
            ));
            key(&mut rt, Key::Escape);
            wait(&mut rt, "Escape closes the question", |rt| {
                report_buttons(rt).len() == 3 && rect_of(rt, &confirm).is_none()
            });
            quiet("Escape sends nothing");
            // Reopen by keyboard. A second click at the same spot this soon
            // is the second half of a double click, not a new press.
            let key_to_open = confirm.replacen("secrets-confirm-", "secrets-revoke-", 1);
            rt.update(|_, tx| crate::ui::focus(tx, &key_to_open));
            settle(&mut rt, 2);
            key(&mut rt, Key::Enter);
            wait(&mut rt, "focus on the reviewed permission", |rt| {
                crate::screen_tests::keyboard_at(rt).as_deref() == Some(&confirm)
            });
            quiet("opening by keyboard is not confirmation");
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, &confirm);
        }
        assert!(!has_words(&rt, WAITING));
        assert!(!has_words(&rt, DATED_WAITING));
        assert!(!has_words(&rt, GROUP_WAITING));
        let sent = answer(&mut rt, "operator.op", &revoke["reply"]);
        assert_eq!(sent["params"], revoke["request"]);
        wait(
            &mut rt,
            "acceptance marks the row before the read comes back",
            |rt| has_words(rt, WAITING) && has_words(rt, GROUP_WAITING),
        );
        assert_eq!(report_buttons(&rt).len(), 2);
        // desktop.removing in routes.json marks all three reported permissions.
        // This press starts removal of only the reviewed permission.
        let mut refreshed = data["list"]["desktop"].clone();
        let pending = data["removing"]["result"]["shown_grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["grant"]["grant_id"] == sent["params"]["shown"]["grant_id"])
            .unwrap();
        let target = refreshed["result"]["shown_grants"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["grant"]["grant_id"] == sent["params"]["shown"]["grant_id"])
            .unwrap();
        *target = pending.clone();
        answer(&mut rt, "secret.list", &refreshed);
        wait(&mut rt, "the list supplies the date", |rt| {
            has_words(rt, DATED_WAITING)
        });
        assert_eq!(report_buttons(&rt).len(), 2);
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(DATED_WAITING))
                .count(),
            1
        );
        assert!(rect_of(&rt, DEPLOY).is_some());
        assert!(!has_words(&rt, WAITING));
        quiet("read back once without a repeat");
    }
}

#[test]
fn a_report_leaving_the_list_does_not_confirm_delivery_to_the_offline_computer() {
    let records = samples();
    let data = &records["desktop"];
    let mut rt = reports_window(&records);
    let revoke = &data["revokes"][0];
    let confirm = review_report(&mut rt, revoke);
    press(&mut rt, &confirm);
    let sent = answer(&mut rt, "operator.op", &revoke["reply"]);
    assert_eq!(sent["params"], revoke["request"]);
    answer(
        &mut rt,
        "secret.list",
        &records["desktop_checked_revoke"]["confirmed_page"],
    );
    wait(&mut rt, "the report no longer appears", |rt| {
        !has_words(rt, "Reported by Studio")
    });
    assert!(rt.state.panes.sign_ins.secrets.notice.is_none());
    assert!(!has_words(&rt, WAITING));
    assert!(!has_words(&rt, DATED_WAITING));
    assert!(!has_words(&rt, GROUP_WAITING));
    assert!(report_buttons(&rt).is_empty());
    assert!(rect_of(&rt, DEPLOY).is_some());
    quiet("an offline computer is not a request for another revoke");
}

#[test]
fn a_report_review_cannot_transfer_to_a_new_record_or_a_checked_copy() {
    let records = samples();
    let data = &records["desktop"];
    let mut changed = data["list"]["desktop"].clone();
    changed["result"]["shown_grants"][0]["grant"]["record_digest"] = Value::from("b".repeat(64));
    for reply in [
        &changed,
        &data["removing"],
        &records["ordinary_delivery"]["checked_page"],
    ] {
        let mut rt = reports_window(&records);
        let confirm = review_report(&mut rt, &data["revokes"][0]);
        rt.update(|s, _| {
            s.panes
                .sign_ins
                .secrets
                .book
                .set_list(alfonso_core::wire::secrets::decode_list(
                    &serde_json::to_vec(reply).unwrap(),
                ))
        });
        key(&mut rt, Key::Enter);
        settle(&mut rt, 4);
        assert!(rect_of(&rt, &confirm).is_none());
        quiet("a changed or checked permission needs its own review");
    }
}

#[test]
fn a_report_not_found_is_not_proof_that_access_ended_and_loss_does_not_repeat() {
    let records = samples();
    let data = &records["desktop"];
    let mut conflicting = data["transient"]["desktop_reply"].clone();
    conflicting["result"]["error"]["started"] = Value::from("unknown");
    let mut store = data["transient"]["desktop_reply"].clone();
    store["result"]["error"]["code"] = Value::from("store_error");
    for (body, words) in [
        (
            Some(&data["stale_target"]["reply"]),
            "The vault couldn’t find that permission. Review the latest list.",
        ),
        (
            Some(&data["transient"]["desktop_reply"]),
            "Connected Devices is unavailable. Revocation didn’t start.",
        ),
        (Some(&conflicting), reported::UNCONFIRMED),
        (Some(&store), reported::UNCONFIRMED),
        (None, reported::UNCONFIRMED),
    ] {
        let mut rt = reports_window(&records);
        let key = review_report(&mut rt, &data["revokes"][0]);
        press(&mut rt, &key);
        if let Some(reply) = body {
            answer(&mut rt, "operator.op", reply);
        } else {
            unanswered::unanswered(&mut rt, "operator.op");
        }
        answer(&mut rt, "secret.list", &data["list"]["desktop"]);
        settle(&mut rt, 4);
        assert!(has_words(&rt, words), "missing: {words}");
        assert!(!has_words(&rt, WAITING));
        assert!(!has_words(&rt, GROUP_WAITING));
        assert_eq!(report_buttons(&rt).len(), 3);
        quiet("the list is read, the write is never repeated");
    }
}

#[test]
fn waiting_rows_reopen_with_or_without_a_date_and_offer_no_revoke_action() {
    use crate::screen_tests::keyboard_at;
    use rune::accesskit::{Action, Role};

    let records = samples();
    let pages = &records["desktop_checked_revoke"];
    let mut rt = reports_window(&records);
    let buttons = report_buttons(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, &buttons[0]));
    wait(&mut rt, "an active report is focusable", |rt| {
        keyboard_at(rt).as_ref() == buttons.first()
    });
    for (page, fresh) in [("offline_page", false), ("restarted_page", true)] {
        let mut list = pages[page].clone();
        // The vault may keep the removal without its acceptance time.
        list["result"]["shown_grants"][0]["grant"]
            .as_object_mut()
            .unwrap()
            .remove("removing_since_ms");
        if fresh {
            rt = listed(&records, &list);
        } else {
            rt.update(driver::refresh);
            reply(&mut rt, "secret.home", HOME);
            answer(&mut rt, "secret.list", &list);
        }
        wait(&mut rt, "both waiting sentences are visible", |rt| {
            has_words(rt, WAITING) && has_words(rt, DATED_WAITING)
        });
        assert!(report_buttons(&rt).is_empty());
        let a11y = rt.accessibility_tree();
        for words in [
            "Revoked, not confirmed yet.",
            "Revoked 14 Nov, 22:13, not confirmed yet.",
        ] {
            assert!(a11y.nodes.iter().any(
                |(_, node)| node.role() == Role::ListItem && node.description() == Some(words)
            ));
        }
        let notes: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(GROUP_WAITING))
            .collect();
        assert_eq!(notes.len(), 1);
        let row = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(WAITING))
            .unwrap();
        assert!(notes[0].rect[1] < row.rect[1]);
        assert!(!a11y.nodes.iter().any(|(_, node)| {
            node.role() == Role::Button
                && node
                    .label()
                    .is_some_and(|label| label.starts_with("Revoke"))
        }));
        for button in &buttons {
            assert!(!rt.accessibility_action(button, Action::Click, None));
        }
        for _ in 0..12 {
            key(&mut rt, Key::Tab);
            assert!(!keyboard_at(&rt).is_some_and(|key| buttons.contains(&key)));
        }
        quiet("a waiting row has no write action");
    }
}

#[test]
fn incomplete_reports_show_one_line_above_groups_or_under_their_own_heading() {
    const LINE: &str = "Some revocations may still be waiting for another computer.";
    const HEADING: &str = "Reported permissions";
    let records = samples();
    let mut list = records["incomplete_kept_revocations"]["reply"].clone();
    for with_rows in [true, false] {
        if !with_rows {
            list["result"]
                .as_object_mut()
                .unwrap()
                .remove("shown_grants");
        }
        let mut rt = listed(&records, &list);
        wait(&mut rt, "the incomplete line", |rt| has_words(rt, LINE));
        let y = |words| {
            let rows: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
                .collect();
            assert_eq!(rows.len(), 1, "{words}");
            rows[0].rect[1]
        };
        if with_rows {
            assert!(y(LINE) < y("Reported by Studio"));
            assert!(!has_words(&rt, HEADING));
        } else {
            assert!(y(HEADING) < y(LINE));
            assert!(!has_words(&rt, "Reported by Studio"));
        }
        quiet("displaying the incomplete line sends nothing");
    }
}
