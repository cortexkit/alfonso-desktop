//! Full messages are read on demand when a step opens, never on a frame tick.

use alfonso_core::step_log::{ExactRead, ExactRequest};
use alfonso_core::wire::quick_chat::listed_session;
use alfonso_core::wire::transcript::{self, Key, Readable};

use super::chat_messages::Around;
use super::{Data, Live};

fn due(data: &Data, key: &Key, around: &Around, id: &str) -> Option<ExactRequest> {
    let message = data.peek_messages(key, around.as_deref())?.message(id)?;
    let readable = match data.chat_list_is_forbidden(key) {
        true => Readable::NotReadable,
        false => Readable::Ready,
    };
    data.exact_steps.request(key, message, Some(readable))
}

pub(crate) fn read(live: Option<&Live>, data: &mut Data, (key, around): (&Key, &Around), id: &str) {
    let Some(request) = due(data, key, around, id) else {
        return;
    };
    let Some(live) = live.filter(|live| live.here_conn().is_some()) else {
        data.exact_steps
            .set(request.key, request.message_id, ExactRead::disconnected());
        return;
    };
    // Asked again on a later frame, once the computer the chat is read
    // from has a link.
    let Some(reached) = live.reach_chat(data, key) else {
        return;
    };
    let key = request.key.clone();
    let id = request.message_id.clone();
    data.exact_steps
        .set(key.clone(), id.clone(), ExactRead::Reading);
    let conn = reached.conn.clone();
    let call = live.runtime.spawn(async move {
        let (ordinal, id) = (request.ordinal, &request.message_id);
        transcript::fetch_exact_sized(&conn, &request.key, ordinal, id).await
    });
    let read = call.abort_handle();
    let (out, guard) = (live.out.clone(), reached.clone());
    live.spawn_reached(data, &reached, async move {
        let answer = call.await;
        out.change(move |data| {
            let waits = matches!(data.exact_steps.of(&key, &id), Some(ExactRead::Reading));
            if waits && !guard.current(data) && listed_session(&key) != key.1 {
                // The quick session stopped being the only one listed with its
                // id while this was read. The step can be asked for again.
                data.exact_steps.set(key, id, ExactRead::stopped());
            } else if waits && guard.current(data) && !data.chat_refused(&key) {
                match answer {
                    Ok(result) => data.apply_chat_read(&key, result, |data, result| {
                        data.exact_steps.land(key.clone(), id, result);
                    }),
                    Err(_) => data.exact_steps.set(key, id, ExactRead::stopped()),
                }
            }
        });
    });
    live.close_with(data, &reached, read);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_chat::list::sample::Sample;
    use alfonso_core::wire::Link;
    use alfonso_core::wire::transcript::ExactMessage;

    #[test]
    fn opened_call_is_asked_once_until_it_fails() {
        let mut data = Data::new(Link::Connecting);
        let key = ("pi".into(), "home".into());
        let id = "m1";
        let row = |ordinal: Option<u64>| {
            let mut row = serde_json::json!({
                "messageId": id, "role": "assistant",
                "parts": [{"type": "tool", "tool": "read", "arguments": "{}"}],
            });
            if let Some(ordinal) = ordinal {
                row["ordinal"] = ordinal.into();
            }
            row
        };
        let before = serde_json::json!({
            "messageId": "m0", "ordinal": 6, "role": "user",
            "parts": [{"type": "text", "text": "Read it."}],
        });
        let mut sample = Sample::of_page(&serde_json::json!({"messages": [before]}));
        data.hold_chat_list(&key, &sample);
        data.hear_chat_list(&key, &sample.writes(&row(None)));
        data.tell_chat(&key, &None);
        assert!(data.messages(&key, None).unwrap().message(id).is_some());
        assert!(
            due(&data, &key, &None, id).is_none(),
            "a step that isn't stored has no number to be asked for by"
        );
        data.hear_chat_list(&key, &sample.stores(&[row(Some(7))]));
        data.tell_chat(&key, &None);

        let due = |data: &Data| due(data, &key, &None, id);
        let request = due(&data).unwrap();
        assert_eq!(
            (request.key, request.message_id, request.ordinal),
            (key.clone(), id.into(), 7)
        );
        data.exact_steps
            .set(key.clone(), id.into(), ExactRead::Reading);
        assert!(
            due(&data).is_none(),
            "an in-flight read was requested again"
        );

        let whole = ExactMessage {
            message: data
                .messages(&key, None)
                .unwrap()
                .message(id)
                .unwrap()
                .clone(),
            unavailable: None,
        };
        data.exact_steps
            .set(key.clone(), id.into(), ExactRead::answered(Ok(whole)));
        assert!(due(&data).is_none(), "a complete read was requested again");

        data.exact_steps
            .set(key.clone(), id.into(), ExactRead::stopped());
        assert!(due(&data).is_some());
    }
}
