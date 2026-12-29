use super::*;
use crate::source::quick_sessions::{
    recorders::row_of,
    tests::{HERE, Rig},
};
use alfonso_core::{
    gate::{Gate, Press},
    panes::quick_sessions::{OwnerKey, RowKey},
};
use serde_json::{Value, json};

fn setup() -> Rig {
    let mut rig = Rig::with_service();
    rig.rt.update(|s, _| {
        crate::screen_tests::live_sample_fleet(s);
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    rig.show_sessions(1, true);
    let mut row = row_of("open-code-web", HERE, "Studio", "one");
    row.as_object_mut().unwrap().remove("project_id");
    row["runner"] = json!("thalamus-harness");
    row["harness"] = json!("claude-code");
    row["session"] = json!("example-session");
    row["folder"] = json!("/old/work");
    row["own_folder"] = json!(false);
    rig.service().script.set_rows(vec![row]);
    rig.until("local row", |r| r.rows(1, HERE) == ["one"]);
    rig.ready_here();
    rig.rt.update(|s, _| {
        let w = s.windows.first_id();
        let key = RowKey {
            owner: OwnerKey::new(HERE),
            id: "one".into(),
        };
        assert!(area::open_chat(s, w, &key));
    });
    rig.until("proved session", |r| {
        let s = &r.rt.state;
        area::visit(s, s.windows.first_id()).is_some_and(|visit| {
            let chat = &visit.shown.chat;
            let held = &s.data.quick_sessions.chats;
            held.claims(chat, held.claim(chat))
        })
    });
    rig
}

fn requests(rig: &Rig) -> Vec<Value> {
    rig.service()
        .received()
        .into_iter()
        .filter(|r| r.op == Op::HarnessChooseFolder.name())
        .map(|r| r.body)
        .collect()
}

#[test]
fn only_one_choice_reaches_the_local_runner_for_the_same_waiting_visit() {
    let op = Op::HarnessChooseFolder.name();
    for leave in [true, false] {
        let mut rig = setup();
        rig.service()
            .script
            .queue_made(op, json!({"result":{"state":"restoring"}}));
        let window = rig.rt.state.windows.first_id();
        let visit = area::visit(&rig.rt.state, window).unwrap();
        let pane = visit.chat_shown().unwrap();
        let key = visit.shown.chat.listed();
        rig.rt.update(move |s, _| {
            crate::chat::scenes::restore_folder::waiting(s, &key);
            assert!(
                for_quick(s, window, pane).is_none(),
                "no operation advertised"
            );
        });
        rig.advertise_local(Op::HarnessChooseFolder);
        rig.rt.update(move |s, tx| {
            let offer = for_quick(s, window, pane).expect("the local session needs a folder");
            let recorded: serde_json::Value = serde_json::from_str(include_str!(
                "../../../fixtures/chat-list-restoring-v1/read-needs-folder.json"
            ))
            .unwrap();
            let path = recorded["detail"]["path"].as_str().unwrap();
            assert_eq!(offer.old.as_deref(), Some(path));
            let Action::Choose(choice) = &offer.action else {
                panic!("no project")
            };
            let now = crate::gate::now(s);
            let gate = &mut s.windows.first_mut().gate;
            **gate = Gate::settled(now);
            let token = gate
                .authorize_pick(
                    op,
                    chats::send::target(&choice.shown.chat),
                    Press::Direct,
                    now,
                )
                .unwrap();
            if leave {
                area::leave(s, window);
            }
            let path = std::env::temp_dir();
            offer.picked(s, token, Ok(Some(path)), tx);
            assert!(
                !offer.current(s),
                "a late press must not send a second choice"
            );
        });
        if !leave {
            rig.until("the folder choice", |r| !requests(r).is_empty());
        }
        rig.settle();
        let sent = requests(&rig);
        assert_eq!(sent.len(), usize::from(!leave));
        if !leave {
            assert_eq!(
                sent[0]["params"],
                json!({"session_ref":"3d77e1cda7178dbf120b2793d18b3df9","folder":std::env::temp_dir()})
            );
        }
    }
}
