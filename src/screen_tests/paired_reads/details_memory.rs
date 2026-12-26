//! The details dialog's Memory row in a live window. When the project
//! records no memory pack, Magic Context's meta row for the Alfonso's own
//! chat names the pack it applies, so that chat is read even when no group
//! on the page shows the Alfonso.

use alfonso_core::wire::Op;
use alfonso_core::wire::context::SessionRef;
use subc_client_rs::CallError;

use super::*;
use crate::views::Component;

const METHOD: &str = "session_data.read";
const CHOSEN: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-chosen.json");

/// The dialog's own reads: Entorhinal records no pack for the project, and
/// the dialog's other reads go unanswered.
fn dialog_reply(op: Op, _: Value) -> Result<Vec<u8>, CallError> {
    match op {
        Op::ProjectGetPack => Ok(bytes(
            &json!({"result": {"project_id": "pj-atlas", "state": "unset"}}),
        )),
        _ => Err(CallError::OutcomeUnknown("not read in this test".into())),
    }
}

/// Whether this computer was asked for the meta row of `session`.
fn asked_meta(here: &Recorder, session: &SessionRef) -> bool {
    here.asked().iter().any(|asked| {
        asked.method == METHOD
            && asked.params["section"] == "meta"
            && asked.params["session"] == json!(session)
    })
}

#[test]
fn a_details_dialog_reads_the_chat_meta_of_an_alfonso_no_group_shows() {
    let mut out_of_sight = None;
    let mut w = window_with_recorder(|s, focus, recorder| {
        // The page shows the focused Alfonso alone, so no group shows another.
        s.show_pane_alone(focus.to_owned(), Component::Context);
        let other = s
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .find(|id| id != focus)
            .expect("a second Fonso");
        let home = s.data.chat_of(&other).expect("the fleet names a home chat");
        s.data.scene_head(&other, &home);
        s.data
            .apply_context_runner(home.clone(), Ok(Some("broca".into())), None, Instant::now());
        let session = s.data.runners.context_ref(home).expect("a named home");
        recorder.reply_when(
            METHOD,
            json!({"section": "meta", "session": session}),
            bytes(&json_of(CHOSEN)["response"]),
        );
        s.data.agent_dialogs.calls = Some(Box::new(dialog_reply));
        out_of_sight = Some((other, session));
    });
    let (other, session) = out_of_sight.unwrap();
    let here = w.here.clone();
    w.idle();
    assert!(
        !asked_meta(&here, &session),
        "the meta row of a Fonso out of sight was read"
    );

    w.rt.update(|s, tx| {
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == other)
            .unwrap();
        agent.project_id = Some("pj-atlas".into());
        agent.project = "Atlas".into();
        crate::dialog::details::open(s, &other, tx);
    });
    w.until("the meta row of the dialog's Fonso read", |_| {
        asked_meta(&here, &session)
    });
    w.rt.update(|s, tx| {
        crate::dialog::details::show_page(
            s,
            alfonso_core::panes::details_dialog::window::Part::Memory,
            tx,
        );
    });
    w.until("the Memory row naming the built-in pack", |rt| {
        drawn(rt, "Built-in memory")
    });
}
