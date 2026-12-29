use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use alfonso_core::{gate::Gate, wire::Op};
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::{scenes::Seeds, *};
use crate::dialog::agent_scenes::value;
use crate::screen_tests::{click, rect_of, settle, window_of};

type Sent = Rc<RefCell<Vec<Op>>>;

fn window(link_locked: bool) -> (Runtime<App>, Seeds, Sent) {
    window_with_refusal(link_locked, None)
}

fn window_with_refusal(
    link_locked: bool,
    refusal: Option<&'static str>,
) -> (Runtime<App>, Seeds, Sent) {
    let mut rt = window_of((1400., 1000.));
    let calls = Sent::default();
    let seen = calls.clone();
    let mut seeds = None;
    rt.update(|s, _| {
        let data = scenes::seed(s);
        if !link_locked { s.model.agents[1].place = None; }
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().window_active = true;
        let listing = s.data.archive_fleet.listing.clone().unwrap();
        let listing = json!({"result":{"protection":"account_keys", "archives":listing.archives.iter().map(row).collect::<Vec<_>>()}});
        let agent = data.agent.clone();
        let status = value(scenes::ROUNDTRIP).as_array().unwrap().iter()
            .find(|row| row["op"] == "agent.restore_status").unwrap()["reply"].clone();
        let cut = status["result"]["cut_id"].clone();
        let mut status = status;
        status["result"]["agent_id"] = json!(agent);
        let mut told_wrong = false;
        s.data.archive_fleet.calls = Some(Box::new(move |op, params| {
            seen.borrow_mut().push(op);
            let reply = match op {
                Op::ArchiveList => listing.clone(),
                Op::AgentArchives => json!({"result":{"archives":[]}}),
                Op::AgentArchiveTargets => json!({"result":{"agent_id": params["agent_id"], "targets":[]}}),
                Op::AgentRestore => match refusal {
                    Some(reason) => json!({"code": "operator_presence_unavailable", "message": "Verification unavailable",
                        "detail": {"reason": reason}}),
                    None => json!({"result":{"cut_id":cut}}),
                },
                Op::AgentRestoreStatus => status.clone(),
                Op::ArchiveDelete => value(scenes::IN_USE)["reply"].clone(),
                Op::ArchiveTicket if !told_wrong => {
                    told_wrong = true;
                    value(scenes::WRONG)["reply"].clone()
                }
                Op::ArchiveTicket => {
                    value(include_str!("../../../fixtures/engram-archive-v1/ticket-restore.json"))["reply"].clone()
                }
                other => panic!("unexpected call {other:?}"),
            };
            Ok(reply.to_string().into_bytes())
        }));
        seeds = Some(data);
    });
    settle(&mut rt, 4);
    (rt, seeds.unwrap(), calls)
}

fn row(file: &wire::File) -> Value {
    json!({"archiveId":file.archive_id,"createdAt":file.created_at,"size":file.size,
        "protection":if file.locked {"password"} else {"account_keys"},"locked":file.locked,"spent":file.spent,
        "label":file.label.as_ref().map(|label| json!({"agentId":label.agent_id,"name":label.name,"computerName":label.computer_name,"participants":[]}))})
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("control {key} is missing"));
    click(rt, rect);
    settle(rt, 4);
}

fn text(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn seen(calls: &Sent, op: Op) -> usize {
    calls.borrow().iter().filter(|&&sent| sent == op).count()
}

fn select(rt: &mut Runtime<App>, file: &str) -> u64 {
    let pane = scenes::pane(&rt.state);
    press(rt, &format!("fleet-{pane}-archive-{file}"));
    pane
}

#[test]
fn archived_alfonso_leaves_the_rail_and_shows_in_fleet() {
    let (rt, seeds, _) = window(true);
    let pane = scenes::pane(&rt.state);
    assert!(rect_of(&rt, &format!("fleet-{pane}-archive-{}", seeds.account)).is_some());
    assert!(
        rect_of(&rt, &format!("rail-{}", seeds.agent)).is_none(),
        "an archived Fonso must not stay on the rail"
    );
    let words = crate::panes::fleet::archived::date(
        &rt.state,
        rt.state
            .data
            .archive_fleet
            .listing
            .as_ref()
            .unwrap()
            .archives[0]
            .created_at,
        false,
    );
    assert!(text(&rt, &format!("Archived {words} on mac-garden")));
    assert!(text(&rt, &format!("Archived {words}")));
}

#[test]
fn fleet_can_open_a_saved_copy_without_importing_it_or_restoring_anything() {
    let (mut rt, seeds, calls) = window(true);
    let pane = scenes::pane(&rt.state);
    let button = format!("fleet-{pane}-from-file");
    assert!(rect_of(&rt, &button).is_none());
    rt.update(|s, tx| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
        let files = &mut s.data.archive_fleet.listing.as_mut().unwrap().archives;
        files[1].created_at = files[0].created_at + 3_600_000;
        tx.focus(crate::holder::pane_key(pane), true);
    });
    settle(&mut rt, 4);
    let files = &rt
        .state
        .data
        .archive_fleet
        .listing
        .as_ref()
        .unwrap()
        .archives;
    let dates: Vec<_> = files
        .iter()
        .map(|f| crate::panes::fleet::archived::date(&rt.state, f.created_at, false))
        .collect();
    assert_ne!(dates[0], dates[1]);
    assert!(text(&rt, &format!("Archived {} on mac-garden", dates[0])));
    assert!(text(&rt, &format!("Archived {}", dates[1])));
    if let Some(path) = std::env::var_os("ALFONSO_ARCHIVE_PICTURE") {
        let mut renderer = crate::screen_tests::gpu::Pictures::sized(1400, 1000);
        renderer.capture(&mut rt);
        rune::render::write_png(
            std::path::Path::new(&path),
            1400,
            1000,
            &renderer.capture(&mut rt),
        )
        .unwrap();
    }
    rt.key(KeyEvent::from(Key::Tab));
    settle(&mut rt, 3);
    assert_eq!(
        crate::screen_tests::keyboard_at(&rt).as_deref(),
        Some(button.as_str())
    );
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog_files(None).unwrap();
    settle(&mut rt, 3);
    assert!(rt.state.data.archive_fleet.import.is_none());
    let before = calls.borrow().len();
    press(&mut rt, &button);
    rt.resolve_file_dialog_files(Some(vec![PathBuf::from("saved-copy.ckagent")]))
        .unwrap();
    settle(&mut rt, 4);
    assert!(text(&rt, "saved-copy.ckagent"));
    assert_eq!(calls.borrow().len(), before);
    assert!(
        !rt.state
            .data
            .archive_fleet
            .restores
            .contains_key(&seeds.account)
    );
}

#[test]
fn selecting_the_last_archive_reveals_its_buttons_and_keeps_other_rows_compact() {
    let mut rt = window_of((1000., 720.));
    rt.update(|s, _| {
        scenes::seed(s);
        let files = &mut s.data.archive_fleet.listing.as_mut().unwrap().archives;
        let file = files[1].clone();
        for n in 1..=24 {
            let mut copy = file.clone();
            copy.archive_id = format!("{n:032x}");
            files.push(copy);
        }
    });
    settle(&mut rt, 4);
    let pane = scenes::pane(&rt.state);
    let viewport = format!("fleet-scroll-{pane}");
    rt.update(|_, tx| tx.scroll_to_y(viewport.clone(), 100_000.));
    settle(&mut rt, 5);
    let prefix = format!("fleet-{pane}-archive-");
    let last = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let id = e.key?.strip_prefix(&prefix)?.to_owned();
            (id.len() == 32).then_some((e.rect[1], id))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
        .1;
    select(&mut rt, &last);
    let [_, top, _, h] = rect_of(&rt, &viewport).unwrap();
    for action in ["bring", "save", "delete"] {
        let [_, y, _, height] = rect_of(&rt, &format!("fleet-{pane}-{action}-{last}")).unwrap();
        assert!(
            y >= top && y + height <= top + h + 0.01,
            "{action} is outside the viewport"
        );
    }
}

#[test]
fn archived_card_only_offers_file_actions_for_a_local_file() {
    let (mut rt, seeds, _) = window(true);
    let pane = select(&mut rt, &seeds.elsewhere);
    assert!(text(&rt, rules::BRING_BACK_WHERE_FILE_IS));
    for action in ["bring", "save", "retire", "delete"] {
        assert!(rect_of(&rt, &format!("fleet-{pane}-{action}-{}", seeds.elsewhere)).is_none());
    }
    select(&mut rt, &seeds.account);
    for action in ["bring", "save", "retire", "delete"] {
        assert!(rect_of(&rt, &format!("fleet-{pane}-{action}-{}", seeds.account)).is_some());
    }
}

/// An archived Fonso's card and what it offers, without a mouse: Tab goes to
/// the card, Return picks it, and Tab goes on through its buttons.
#[test]
fn tab_reaches_an_archived_fonso_and_what_its_card_offers() {
    use crate::screen_tests::keyboard_at;

    let (mut rt, seeds, _) = window(true);
    let pane = scenes::pane(&rt.state);
    let key = |rt: &mut Runtime<App>, key: Key| {
        rt.key(KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        settle(rt, 4);
        keyboard_at(rt).expect("something holds the keyboard")
    };
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 2);
    assert!(text(&rt, "Reach the buttons"), "the status bar names Tab");
    let prefix = format!("fleet-{pane}-archive-");
    let first = key(&mut rt, Key::Tab);
    let card = format!("{prefix}{}", seeds.account);
    assert!(first.starts_with(&prefix), "{first}");
    for _ in 0..8 {
        if keyboard_at(&rt).as_ref() == Some(&card) {
            break;
        }
        key(&mut rt, Key::Down);
    }
    assert_eq!(key(&mut rt, Key::Enter), card);
    for action in ["bring", "save", "retire", "delete"] {
        let button = format!("fleet-{pane}-{action}-{}", seeds.account);
        assert_eq!(key(&mut rt, Key::Tab), button);
    }
    // Past the last button Tab goes on to the next pane.
    let next = key(&mut rt, Key::Tab);
    let panes = rt.state.view_of(crate::state::FIRST).root.panes();
    let is_pane = panes
        .iter()
        .any(|(id, _)| crate::holder::pane_key(*id) == next);
    assert!(is_pane, "{next}");
}

#[test]
fn reopening_restore_uses_the_file_and_waits_for_the_same_operations_status() {
    for (locked, answer) in [
        (true, "taking_over"),
        (false, "taking_over"),
        (false, "other"),
        (false, "claiming"),
    ] {
        let (mut rt, seeds, calls) = window(true);
        let file = if locked {
            &seeds.password
        } else {
            &seeds.account
        };
        let agent = if locked {
            rt.state.model.agents[1].id.clone()
        } else {
            seeds.agent.clone()
        };
        let sample = value(include_str!(
            "../../../fixtures/agent-archive-v1.5/admission.json"
        ));
        let mut reply = sample[44]["reply"].clone();
        let row = &mut reply["result"]["archives"][0];
        row["agent_id"] = json!(agent);
        row["archive_id"] = json!(file);
        let cut = row["cut_id"].as_str().unwrap().to_owned();
        let expected = cut.clone();
        let sent = calls.clone();
        rt.update(|s, _| {
            let mut other = s.data.archive_fleet.calls.take().unwrap();
            s.data.archive_fleet.calls = Some(Box::new(move |op, params| {
                let result = match op {
                    Op::AgentArchives => {
                        assert_eq!(params, json!({}));
                        reply.clone()
                    }
                    Op::AgentRestoreStatus => {
                        assert_eq!(params["cut_id"], expected);
                        let (id, kind) = if answer == "other" {
                            ("replacement", "taking_over")
                        } else {
                            (expected.as_str(), answer)
                        };
                        json!({"result":{"cut_id":id,"agent_id":agent,"state":{"kind":kind}}})
                    }
                    Op::AgentRestoreCancel => {
                        assert_eq!(params["cut_id"], expected);
                        json!({"result":{"cut_id":expected,"state":{"kind":"cancelling"}}})
                    }
                    _ => return other(op, params),
                };
                sent.borrow_mut().push(op);
                Ok(result.to_string().into_bytes())
            }));
        });
        let pane = select(&mut rt, file);
        press(&mut rt, &format!("fleet-{pane}-bring-{file}"));
        assert_eq!(seen(&calls, Op::AgentRestoreStatus), 1);
        assert!(rect_of(&rt, START).is_none() && rect_of(&rt, PASSWORD).is_none());
        assert_eq!(seen(&calls, Op::AgentRestore), 0);
        assert_eq!(seen(&calls, Op::ArchiveTicket), 0);
        assert_eq!(rect_of(&rt, CANCEL).is_some(), answer == "taking_over");
        rt.update(|s, tx| {
            cancel(s, tx, file, "old-cut");
            cancel(s, tx, "wrong-file", &cut);
        });
        assert_eq!(seen(&calls, Op::AgentRestoreCancel), 0);
        if answer == "taking_over" {
            press(&mut rt, CANCEL);
            assert_eq!(seen(&calls, Op::AgentRestoreCancel), 1);
            assert!(rect_of(&rt, CANCEL).is_none());
        }
    }
}

#[test]
fn the_restore_request_does_not_claim_progress_before_the_computer_answers() {
    let (mut rt, seeds, calls) = window(true);
    let pane = select(&mut rt, &seeds.account);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    // The usual test answer arrives in the same frame as the press. Hold
    // the request open here, as it is while the system asks for a password.
    rt.update(|s, _| {
        let restore = s
            .data
            .archive_fleet
            .restores
            .get_mut(&seeds.account)
            .unwrap();
        restore.start = RestoreStart::Sending {
            key: "request".into(),
            was_uncertain: false,
        };
    });
    settle(&mut rt, 4);
    assert!(text(&rt, "Bringing Clio back"));
    assert!(text(&rt, rules::RESTORE_REQUESTED));
    assert!(!text(&rt, "You can close this. Bringing it back goes on."));
    assert!(rect_of(&rt, START).is_none() && rect_of(&rt, CANCEL).is_none());
    assert!(rect_of(&rt, CLOSE).is_some());
    press(&mut rt, CLOSE);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    assert!(text(&rt, rules::RESTORE_REQUESTED));
    assert!(rect_of(&rt, START).is_none());
    rt.update(|s, _| {
        s.data.archive_fleet.calls = None;
        let restore = s
            .data
            .archive_fleet
            .restores
            .get_mut(&seeds.account)
            .unwrap();
        let track = source::Track::new("cut".into(), seeds.agent.clone());
        restore.start = RestoreStart::Tracking(Box::new(track));
    });
    settle(&mut rt, 4);
    assert!(!text(&rt, rules::RESTORE_REQUESTED));
    assert!(text(&rt, "Checking restore progress…"));
    assert!(rect_of(&rt, CANCEL).is_none());
    rt.update(|s, _| {
        for reply in value(scenes::ROUNDTRIP)
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["op"] == "agent.restore_status")
        {
            let mut status =
                wire::body::<wire::Status>(reply["reply"].to_string().as_bytes()).unwrap();
            status.cut_id = "cut".into();
            status.agent_id.clone_from(&seeds.agent);
            source::frame(&mut s.data, &seeds.account, status);
        }
    });
    settle(&mut rt, 4);
    assert!(text(&rt, "Clio is back"));
    assert!(text(&rt, "Clio now runs on Test VM."));
    assert!(!text(&rt, rules::RESTORE_REQUESTED));
    assert_eq!(seen(&calls, Op::AgentRestore), 0);
}

#[test]
fn restore_starts_once_on_the_bring_back_press() {
    let (mut rt, seeds, calls) = window(true);
    let pane = select(&mut rt, &seeds.account);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    assert_eq!(seen(&calls, Op::AgentRestore), 0);
    press(&mut rt, START);
    settle(&mut rt, 6);
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
}

#[test]
fn a_lost_restore_reply_is_never_a_refusal_or_another_start() {
    let (mut rt, seeds, calls) = window(true);
    let pane = select(&mut rt, &seeds.account);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    let seen_calls = calls.clone();
    let attempts = Rc::new(RefCell::new(Vec::new()));
    let log = attempts.clone();
    rt.update(|s, _| {
        let state = &mut *s.data.archive_fleet;
        let mut fallback = state.calls.take().unwrap();
        state.calls = Some(Box::new(move |op, params| {
            if op != Op::AgentRestore {
                return fallback(op, params);
            }
            seen_calls.borrow_mut().push(op);
            log.borrow_mut().push(params);
            Err(subc_client_rs::CallError::OutcomeUnknown(
                "lost restore reply".into(),
            ))
        }));
    });
    let lists = seen(&calls, Op::ArchiveList);
    press(&mut rt, START);
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
    assert!(!text(&rt, rules::REFUSED));
    assert!(!text(&rt, rules::TRY_AGAIN));
    assert!(text(
        &rt,
        "Alfonso couldn’t confirm whether the restore started. Check Fleet before trying again."
    ));
    assert!(rect_of(&rt, START).is_none());
    assert!(seen(&calls, Op::ArchiveList) > lists);
    settle(&mut rt, 6);
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
    let lookups = seen(&calls, Op::AgentArchives);
    press(&mut rt, CLOSE);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    assert_eq!(seen(&calls, Op::AgentArchives), lookups + 1);
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
    assert!(text(&rt, rules::TRY_AGAIN));
    press(&mut rt, START);
    let attempts = attempts.borrow();
    assert_eq!(attempts.len(), 2);
    assert!(
        attempts[0]["request_key"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
    assert_eq!(attempts[0], attempts[1]);
}

#[test]
fn reopening_after_a_lost_start_follows_the_matching_restore_instead_of_retrying() {
    let (mut rt, seeds, calls) = window(true);
    let pane = select(&mut rt, &seeds.account);
    let bring = format!("fleet-{pane}-bring-{}", seeds.account);
    press(&mut rt, &bring);
    let sample = value(include_str!(
        "../../../fixtures/agent-archive-v1.5/admission.json"
    ));
    let mut reply = sample[44]["reply"].clone();
    let row = &mut reply["result"]["archives"][0];
    row["agent_id"] = json!(seeds.agent);
    row["archive_id"] = json!(seeds.account);
    let cut = row["cut_id"].clone();
    let sent = calls.clone();
    let agent = seeds.agent.clone();
    rt.update(|s, _| {
        let mut fallback = s.data.archive_fleet.calls.take().unwrap();
        let mut first = true;
        s.data.archive_fleet.calls = Some(Box::new(move |op, params| {
            let result = match op {
                Op::AgentRestore => {
                    sent.borrow_mut().push(op);
                    return Err(subc_client_rs::CallError::OutcomeUnknown("lost".into()));
                }
                Op::AgentArchives if std::mem::take(&mut first) => json!({"code":"storage_error"}),
                Op::AgentArchives => reply.clone(),
                Op::AgentRestoreStatus => {
                    assert_eq!(params["cut_id"], cut);
                    json!({"result":{"cut_id":cut,"agent_id":agent,"state":{"kind":"taking_over"}}})
                }
                _ => return fallback(op, params),
            };
            sent.borrow_mut().push(op);
            Ok(result.to_string().into_bytes())
        }));
    });
    press(&mut rt, START);
    press(&mut rt, CLOSE);
    press(&mut rt, &bring);
    assert!(rect_of(&rt, START).is_none());
    press(&mut rt, "restore-check");
    assert_eq!(seen(&calls, Op::AgentRestoreStatus), 1);
    assert!(rect_of(&rt, START).is_none());
    assert!(rect_of(&rt, CANCEL).is_some());
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
}

#[test]
fn a_used_file_after_a_lost_reply_is_not_proof_of_activation() {
    let (mut rt, seeds, calls) = window(true);
    let pane = select(&mut rt, &seeds.account);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    let seen_calls = calls.clone();
    rt.update(|s, _| {
        let state = &mut *s.data.archive_fleet;
        let mut fallback = state.calls.take().unwrap();
        state.calls = Some(Box::new(move |op, params| match op {
            Op::ArchiveList => {
                let mut listing: Value = serde_json::from_slice(&fallback(op, params)?).unwrap();
                listing["result"]["archives"][0]["spent"] = json!(true);
                Ok(serde_json::to_vec(&listing).unwrap())
            }
            Op::AgentRestore => {
                seen_calls.borrow_mut().push(op);
                Ok(json!({"code":"storage_error"}).to_string().into_bytes())
            }
            _ => fallback(op, params),
        }));
    });
    press(&mut rt, START);
    assert!(text(&rt, rules::RESTORE_ACCEPTED));
    assert!(!text(&rt, rules::REFUSED));
    assert!(rect_of(&rt, START).is_none());
    assert!(rect_of(&rt, CLOSE).is_some());
    assert!(!can_start(
        &rt.state,
        &rt.state.data.archive_fleet.restores[&seeds.account]
    ));
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
}

#[test]
fn an_explicitly_declined_restore_can_still_start_with_a_new_press() {
    let (mut rt, seeds, calls) = window(true);
    let pane = select(&mut rt, &seeds.account);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
    let sent = calls.clone();
    rt.update(|s, _| {
        let state = &mut *s.data.archive_fleet;
        let mut fallback = state.calls.take().unwrap();
        let mut first = true;
        state.calls = Some(Box::new(move |op, params| {
            if op == Op::AgentRestore && std::mem::take(&mut first) {
                sent.borrow_mut().push(op);
                return Ok(json!({"code":"operator_declined"}).to_string().into_bytes());
            }
            fallback(op, params)
        }));
    });
    press(&mut rt, START);
    assert_eq!(seen(&calls, Op::AgentRestore), 1);
    assert!(text(&rt, "You declined, so nothing was changed."));
    assert!(!text(&rt, rules::RESTORE_UNCONFIRMED));
    rt.frame(1.);
    press(&mut rt, START);
    assert_eq!(seen(&calls, Op::AgentRestore), 2);
    assert_eq!(seen(&calls, Op::AgentRestoreStatus), 1);
}

#[test]
fn restore_setup_offer_keeps_the_file_without_restarting() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    const OFFER: &str = "restore-setup-operator-prompt";
    for reason in ["setup_required", "timeout"] {
        let (mut rt, seeds, calls) = window_with_refusal(true, Some(reason));
        rt.update(|s, _| setup::service_setup_required(s));
        let pane = select(&mut rt, &seeds.account);
        press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.account));
        press(&mut rt, START);
        setup::wait_for(&mut rt, |rt| {
            rt.state.data.archive_fleet.restores[&seeds.account]
                .error
                .is_some()
        });
        if reason == "timeout" {
            assert!(rect_of(&rt, OFFER).is_none());
        } else {
            setup::visit_sheet(&mut rt, OFFER);
            rt.update(|s, _| setup::service_ready(s));
            setup::wait_for(&mut rt, |rt| {
                rt.state.data.archive_fleet.restores[&seeds.account]
                    .error
                    .is_none()
            });
            assert!(
                matches!(&opened(&rt.state, crate::state::FIRST).unwrap().input, Input::File(file) if file == &seeds.account)
            );
            assert!(rect_of(&rt, START).is_some());
        }
        assert_eq!(seen(&calls, Op::AgentRestore), 1);
    }
}

#[test]
fn restore_locked_file_stays_unnamed_until_the_password_opens_it() {
    let (mut rt, seeds, calls) = window(false);
    let pane = select(&mut rt, &seeds.password);
    press(&mut rt, &format!("fleet-{pane}-bring-{}", seeds.password));
    let title = rules::bring_back_title("Casey");
    assert!(text(&rt, rules::LOCKED_TITLE));
    assert!(text(&rt, rules::LOCKED_FILE));
    assert!(!text(&rt, &title));
    press(&mut rt, PASSWORD);
    rt.key(KeyEvent::from(Key::Text("not-the-password".into())));
    settle(&mut rt, 3);
    press(&mut rt, OPEN);
    assert!(text(&rt, rules::WRONG_PASSWORD));
    assert_eq!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .password
            .text,
        "not-the-password"
    );
    assert!(!text(&rt, "not-the-password"));
    assert!(!text(&rt, &title));
    assert_eq!(seen(&calls, Op::AgentRestore), 0);
    rt.frame(0.7);
    rt.key(KeyEvent::from(Key::Text("-corrected".into())));
    settle(&mut rt, 3);
    press(&mut rt, OPEN);
    assert_eq!(seen(&calls, Op::ArchiveTicket), 2);
    assert!(text(&rt, &title));
    assert!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .password
            .text
            .is_empty()
    );
    assert_eq!(seen(&calls, Op::AgentRestore), 0);
}

#[test]
fn archived_unspent_delete_requires_a_full_hold_and_never_retries_refusal() {
    let (mut rt, seeds, calls) = window(true);
    hold_delete(&mut rt, &seeds, &calls, rules::FILE_IN_USE);
}

#[test]
fn archived_spent_delete_still_requires_the_hold_and_respects_the_identity_check() {
    let (mut rt, seeds, calls) = window(true);
    let seen = calls.clone();
    rt.update(|s, _| {
        let state = &mut *s.data.archive_fleet;
        let file = &mut state.listing.as_mut().unwrap().archives[0];
        assert_eq!(file.archive_id, seeds.account);
        file.spent = true;
        let mut original = state.calls.take().unwrap();
        state.calls = Some(Box::new(move |op, params| {
            if op != Op::ArchiveDelete {
                return original(op, params);
            }
            seen.borrow_mut().push(op);
            Ok(json!({"code":"operator_declined"}).to_string().into_bytes())
        }));
    });
    settle(&mut rt, 3);
    hold_delete(
        &mut rt,
        &seeds,
        &calls,
        "You declined, so nothing was changed.",
    );
    assert!(
        rt.state
            .data
            .archive_fleet
            .listing
            .as_ref()
            .unwrap()
            .archives[0]
            .spent
    );
}

fn hold_delete(rt: &mut Runtime<App>, seeds: &Seeds, calls: &Sent, words: &str) {
    let pane = select(rt, &seeds.account);
    let key = crate::panes::fleet::archived::delete_key(pane, &seeds.account);
    press(rt, &key);
    assert_eq!(
        seen(calls, Op::ArchiveDelete),
        0,
        "a single press cannot delete an archive"
    );
    rt.frame(0.7);
    let [x, y, w, h] = rect_of(rt, &key).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.frame(1.4);
    assert_eq!(
        seen(calls, Op::ArchiveDelete),
        0,
        "the authorization is not usable before 1.5 seconds"
    );
    rt.frame(0.12);
    rt.frame(0.08);
    rt.pointer_up(x, y);
    settle(rt, 4);
    assert_eq!(seen(calls, Op::ArchiveDelete), 1);
    assert!(text(rt, words));
    rt.frame(5.);
    settle(rt, 4);
    assert_eq!(
        seen(calls, Op::ArchiveDelete),
        1,
        "a refused delete cannot resend a write"
    );
}

/// Fleet before any read of the archive files here, which engram refuses
/// until the returned switch is on. No Fonso is known to be archived.
fn unread_window() -> (Runtime<App>, Seeds, Sent, Rc<Cell<bool>>) {
    let mut rt = window_of((1400., 1000.));
    let calls = Sent::default();
    let answers = Rc::new(Cell::new(false));
    let (seen, on) = (calls.clone(), answers.clone());
    let mut seeds = None;
    rt.update(|s, _| {
        let data = scenes::seed(s);
        for agent in &mut s.model.agents {
            agent.place = None;
        }
        let listing = s.data.archive_fleet.listing.take().unwrap();
        let listing = json!({"result": {
            "protection": "account_keys",
            "archives": listing.archives.iter().map(row).collect::<Vec<_>>(),
        }});
        s.data.archive_fleet.calls = Some(Box::new(move |op, _| {
            assert_eq!(op, Op::ArchiveList);
            seen.borrow_mut().push(op);
            if on.get() {
                Ok(listing.to_string().into_bytes())
            } else {
                Err(subc_client_rs::CallError::Module(
                    subc_protocol::ErrorBody::new("storage_error", "not now"),
                ))
            }
        }));
        seeds = Some(data);
    });
    settle(&mut rt, 4);
    (rt, seeds.unwrap(), calls, answers)
}

fn seconds(rt: &mut Runtime<App>, count: usize) {
    for _ in 0..count {
        rt.frame(1.);
    }
}

/// A first read of the archive files that fails is read again after a pause
/// while Fleet shows, says so with Try again, and is silent about a later
/// failure, which leaves what was read.
#[test]
fn an_archive_list_never_read_says_so_and_is_read_again() {
    let (mut rt, seeds, calls, answers) = unread_window();
    let pane = scenes::pane(&rt.state);
    let again = format!("fleet-{pane}-archive-again");
    let card = format!("fleet-{pane}-archive-{}", seeds.account);
    assert!(text(&rt, rules::ARCHIVE_UNREAD));
    assert_eq!(seen(&calls, Op::ArchiveList), 1);
    seconds(&mut rt, 25);
    assert_eq!(seen(&calls, Op::ArchiveList), 1, "read again at once");
    seconds(&mut rt, 7);
    assert_eq!(seen(&calls, Op::ArchiveList), 2, "never read again");
    assert!(text(&rt, rules::ARCHIVE_UNREAD));

    answers.set(true);
    press(&mut rt, &again);
    assert_eq!(seen(&calls, Op::ArchiveList), 3, "Try again read nothing");
    assert!(!text(&rt, rules::ARCHIVE_UNREAD) && rect_of(&rt, &again).is_none());
    assert!(
        rect_of(&rt, &card).is_some(),
        "the archived file is missing"
    );

    answers.set(false);
    rt.update(|s, _| source::refresh(&mut s.data));
    settle(&mut rt, 3);
    assert_eq!(seen(&calls, Op::ArchiveList), 4);
    assert!(
        !text(&rt, rules::ARCHIVE_UNREAD),
        "a later failure spoke up"
    );
    assert!(rect_of(&rt, &card).is_some(), "it took away what was read");
}

#[test]
fn an_archive_list_never_read_is_read_at_once_over_a_new_link() {
    let (mut rt, _, calls, answers) = unread_window();
    answers.set(true);
    rt.update(|s, _| {
        let restored = subc_client_rs::ConnectionState::Restored { epoch: 2 };
        crate::source::connection::connection_changed(&mut s.data, restored);
    });
    settle(&mut rt, 3);
    assert_eq!(seen(&calls, Op::ArchiveList), 2);
    assert!(!text(&rt, rules::ARCHIVE_UNREAD));
}

/// Windows share the list, so another window's poll neither ends its read
/// nor starts one, whatever that window shows.
#[test]
fn another_window_leaves_the_archive_list_of_a_shown_fleet_alone() {
    use crate::views::{Component, Node};

    let (mut rt, _, calls, answers) = unread_window();
    answers.set(true);
    let again = format!("fleet-{}-archive-again", scenes::pane(&rt.state));
    press(&mut rt, &again);
    let read = seen(&calls, Op::ArchiveList);
    rt.update(|s, tx| {
        let now = tx.clock();
        let shows_fleet = |s: &App, window: Option<&str>| {
            s.shown_panes(window)
                .iter()
                .any(|&(_, pane)| pane == Component::Fleet)
        };
        // A test's second window opens on the first one's page.
        s.open_test_window("b");
        s.windows.get_mut(Some("b")).on_screen = true;
        s.windows.get_mut(Some("b")).view.root = Node::pane(2, Component::Quotas);
        assert!(shows_fleet(s, None) && !shows_fleet(s, Some("b")));
        source::poll(s, None, now);

        // Fleet goes from one window to the other without a gap.
        let fleet = s.windows.first().view.clone();
        *s.windows.get_mut(Some("b")).view = fleet;
        source::poll(s, None, now);
        s.windows.first_mut().on_screen = false;
        source::poll(s, None, now);
        s.windows.first_mut().on_screen = true;
        source::poll(s, None, now);
    });
    assert_eq!(seen(&calls, Op::ArchiveList), read, "it was read again");
}
