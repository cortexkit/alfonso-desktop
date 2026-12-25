//! Full messages are read on demand when a step opens, never on a frame tick.

use alfonso_core::step_log::{ExactRead, ExactRequest};
use alfonso_core::wire::transcript::{self, Key};

use super::{Data, Live};

fn due(data: &Data, key: &Key, id: &str) -> Option<Result<ExactRequest, String>> {
    let chat = data.transcripts.of(key)?;
    // An older page arriving since the last draw may have moved this row.
    let message = chat
        .messages
        .iter()
        .find(|message| message.message_id == id)?;
    data.exact_steps
        .request(key, message, data.transcripts.readable_of(key))
}

pub(crate) fn read(live: Option<&Live>, data: &mut Data, key: &Key, id: &str) {
    let Some(request) = due(data, key, id) else {
        return;
    };
    let request = match request {
        Ok(request) => request,
        Err(reason) => {
            data.exact_steps
                .set(key.clone(), id.into(), ExactRead::Answer(Err(reason)));
            return;
        }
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
        transcript::fetch_exact(&conn, &request.key, request.ordinal, &request.message_id).await
    });
    let read = call.abort_handle();
    let (out, guard) = (live.out.clone(), reached.clone());
    live.spawn_reached(data, &reached, async move {
        let answer = call.await;
        out.change(move |data| {
            if guard.current(data)
                && !data.transcripts.is_not_readable(&key)
                && matches!(data.exact_steps.of(&key, &id), Some(ExactRead::Reading))
            {
                match answer {
                    Ok(result) => data.apply_chat_read(&key, result, |data, result| {
                        data.exact_steps
                            .set(key.clone(), id, ExactRead::answered(result));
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
    use alfonso_core::wire::Link;
    use alfonso_core::wire::transcript::{ExactMessage, Readable, Transcript};

    #[test]
    fn opened_call_is_asked_once_until_it_fails() {
        let mut data = Data::new(Link::Connecting);
        let key = ("pi".into(), "home".into());
        let id = "m1";
        let message = serde_json::from_value(serde_json::json!({
            "messageId": id, "ordinal": 7, "role": "assistant",
            "parts": [{"type": "tool", "tool": "read", "arguments": "{}"}],
        }))
        .unwrap();
        let mut chat = Transcript::default();
        chat.messages = vec![message];
        chat.readable = Readable::Ready;
        data.transcripts.hold_for_test(key.clone(), chat);

        let request = due(&data, &key, id).unwrap().unwrap();
        assert_eq!(
            (request.key, request.message_id, request.ordinal),
            (key.clone(), id.into(), 7)
        );
        data.exact_steps
            .set(key.clone(), id.into(), ExactRead::Reading);
        assert!(
            due(&data, &key, id).is_none(),
            "an in-flight read was requested again"
        );

        let whole = ExactMessage {
            message: data.transcripts.of(&key).unwrap().messages[0].clone(),
            unavailable: None,
        };
        data.exact_steps
            .set(key.clone(), id.into(), ExactRead::answered(Ok(whole)));
        assert!(
            due(&data, &key, id).is_none(),
            "a complete read was requested again"
        );

        data.exact_steps
            .set(key.clone(), id.into(), ExactRead::stopped());
        assert!(matches!(due(&data, &key, id), Some(Ok(_))));
    }
}
