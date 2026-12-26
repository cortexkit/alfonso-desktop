//! A scripted computer's Chat Views. It has each chat as one list, made of the
//! page that the test pinned for `session.transcript_page`, with the records that it
//! gave for its calls, and answers watches and reads of the list from
//! it. A test that pins answers for `session.chat_watch` itself gets those.

use alfonso_chat::list::follow::{Of, Target, What};
use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, View};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{Held, Recorder, fits};
use crate::source::chat_list::served;
use alfonso_core::wire::conn::PairedError;

pub(super) const WATCH: &str = "session.chat_watch";
pub(super) const READ: &str = "session.chat_read";
pub(super) const SEND: &str = "session.enqueue_user_message";
const PAGE: &str = "session.transcript_page";
/// One chat, and the watches that are open on it.
pub(super) struct Chat {
    of: Value,
    sample: Sample,
    watches: Vec<mpsc::UnboundedSender<Vec<u8>>>,
}

fn bytes(answer: &Answer) -> Vec<u8> {
    serde_json::to_vec(answer).expect("an answer can be written")
}

/// What a request asks for, back from its members.
fn asked(method: &str, params: &Value) -> Option<What> {
    let word = |name: &str| params[name].as_str().map(str::to_owned);
    let view = match params["view"].as_str() {
        Some("simple") => View::Simple,
        _ => View::Full,
    };
    let entries = params["count"].as_u64().unwrap_or(100) as u32;
    if method == WATCH {
        return Some(What::Watch {
            view,
            entries,
            after: None,
        });
    }
    let of = if let Some(place) = word("before") {
        Of::Before(place)
    } else if let Some(place) = word("after") {
        Of::From(place)
    } else if let Some(name) = word("around") {
        Of::Around(Target::Message(name))
    } else if let Some(key) = word("aroundCall") {
        Of::Around(Target::Call(key))
    } else {
        let ids = params["ids"].as_array()?.iter();
        Of::Entries(ids.filter_map(Value::as_str).map(str::to_owned).collect())
    };
    Some(What::Read { view, entries, of })
}

/// The call that runs as the list says it: with what its own entry says of it.
/// `page` has the messages, and a page names the call by its key alone.
pub(crate) fn running(page: &Value, call: &Value) -> Value {
    let page = page.get("result").unwrap_or(page);
    let messages = page["messages"].as_array().into_iter().flatten();
    let mut parts = messages.flat_map(|message| message["parts"].as_array().into_iter().flatten());
    let own = parts.find(|part| part["callKey"] == call["callKey"]);
    let mut says = own.cloned().unwrap_or_else(|| json!({}));
    let named = call.as_object().expect("a page names the call by members");
    for (name, value) in named {
        let name = if name == "pin" { "schemaPin" } else { name };
        says[name] = value.clone();
    }
    says
}

fn pinned(held: &Held, method: &str, params: &Value) -> Option<Result<Vec<u8>, PairedError>> {
    let replies = held.replies.get(method)?.iter();
    let mut fitting = replies.filter(|(pattern, _)| fits(params, pattern));
    fitting.next().map(|(_, reply)| reply.clone())
}

/// The chat that `params` name, made of what is pinned by now. None when no
/// page is.
fn chat<'a>(held: &'a mut Held, params: &Value) -> Option<Result<&'a mut Chat, PairedError>> {
    let of = json!({"harness": params["harness"], "session": params["session"]});
    if let Some(at) = held.chats.iter().position(|chat| chat.of == of) {
        return Some(Ok(&mut held.chats[at]));
    }
    let page = match pinned(held, PAGE, &of)? {
        Ok(page) => serde_json::from_slice::<Value>(&page).expect("a pinned page is JSON"),
        Err(refused) => return Some(Err(refused)),
    };
    let mut sample = Sample::of_page(&page);
    let page = page.get("result").unwrap_or(&page);
    if !page["running"].is_null() {
        let _ = sample.stands(json!({"running": running(page, &page["running"])}));
    }
    for reply in &held.records {
        let _ = sample.knows(reply);
    }
    held.chats.push(Chat {
        of,
        sample,
        watches: Vec::new(),
    });
    held.chats.last_mut().map(Ok)
}

/// What a watch says first, and where the rest comes from.
type Opening = (Vec<u8>, mpsc::UnboundedReceiver<Vec<u8>>);

/// How a watch of a list opens. None when no page of the chat is pinned.
pub(super) fn open(held: &mut Held, params: &Value) -> Option<Result<Opening, PairedError>> {
    let what = asked(WATCH, params)?;
    let chat = match chat(held, params)? {
        Ok(chat) => chat,
        Err(refused) => return Some(Err(refused)),
    };
    let (send, receive) = mpsc::unbounded_channel();
    chat.watches.push(send);
    let opening = served(&chat.sample.opening(), &what);
    Some(Ok((bytes(&opening), receive)))
}

pub(super) fn read(held: &mut Held, params: &Value) -> Option<Result<Vec<u8>, PairedError>> {
    let what = asked(READ, params)?;
    let chat = match chat(held, params)? {
        Ok(chat) => chat,
        Err(refused) => return Some(Err(refused)),
    };
    Some(Ok(bytes(&served(&chat.sample.opening(), &what))))
}

/// The computer answered a sent message with `reply`. One it took waits in its
/// chat from then on, and the chat's watches are told.
pub(super) fn takes(held: &mut Held, params: &Value, reply: &[u8]) {
    let reply: Value = serde_json::from_slice(reply).unwrap_or_default();
    if reply["result"]["ok"] != true {
        return;
    }
    let Some(Ok(chat)) = chat(held, params) else {
        return;
    };
    let id = &params["clientMessageId"];
    let text = &params["text"];
    let entry = json!({
        "id": id, "kind": "person", "simple": true, "state": "waiting",
        "content": {
            "clientMessageId": id, "state": "queued", "text": text,
            "parts": [{"type": "text", "text": text}],
        },
    });
    let told = bytes(&chat.sample.waits(&[entry]));
    chat.watches
        .retain(|watch| watch.send(told.clone()).is_ok());
}

impl Recorder {
    fn with_chat<R>(&self, session: &str, then: impl FnOnce(&mut Chat) -> R) -> R {
        let mut held = self.held.lock().unwrap();
        let mut chats = held.chats.iter_mut();
        let chat = chats.find(|chat| chat.of["session"] == session);
        then(chat.expect("the chat was asked for"))
    }

    /// The chat with the session `session` as this computer has it now.
    pub(crate) fn chat_sample(&self, session: &str) -> Sample {
        self.with_chat(session, |chat| chat.sample.clone())
    }

    /// The chat with the session `session` has `page` above what it had, which only
    /// a read finds.
    pub(crate) fn chat_has_above(&self, session: &str, page: &Value) {
        self.with_chat(session, |chat| _ = chat.sample.reads_above(page));
    }

    /// The watches of the chat with the session `session` end, and meanwhile
    /// something happens in it. The ones opened next begin with that.
    pub(crate) fn chat_watch_drops(&self, session: &str, on: impl FnOnce(&mut Sample) -> Answer) {
        self.with_chat(session, |chat| {
            chat.watches.clear();
            let _ = on(&mut chat.sample);
        });
    }

    /// Something happens in the chat with the session `session`: its open
    /// watches are told, and later ones open with it.
    #[track_caller]
    pub(crate) fn chat_goes_on(&self, session: &str, on: impl FnOnce(&mut Sample) -> Answer) {
        self.with_chat(session, |chat| {
            let told = bytes(&on(&mut chat.sample));
            chat.watches
                .retain(|watch| watch.send(told.clone()).is_ok());
        });
    }
}
