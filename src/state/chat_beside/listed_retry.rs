//! Keeps the shared refusal row's words while reconciling its retry with
//! the desktop's in-flight requests and older text-only send path.

use super::{Here, Outside, QueuedSend, SentHere, Standing, State, Thing};
use crate::chat::items::{Action, Does, Item};
use crate::chat::subject::Subject;
use crate::state::chat_writes::can_send_listed;
use alfonso_chat::list::shared::Kind;
use alfonso_chat::list::thing::thing;
use alfonso_core::wire::outbox::QuotaRetry;

pub(super) fn standing(here: &Here<'_>, id: &str) -> Option<SentHere> {
    let Subject::Alfonso(agent) = &here.kept.subject else {
        return None;
    };
    let chat = &here.of.chat;
    let entry = here.data.held_chat_list(chat)?.held().entry(id)?;
    if entry.kind != Kind::Person || entry.state != State::Refused {
        return None;
    }
    let setting = &here.kept.setting;
    let can_send = can_send_listed(here.data, agent, chat, id, setting.now);
    // Let shared rules draw the row outright when both agree on the button.
    let shared = setting.retries_unsent && QuotaRetry::can_retry_listed(entry);
    if can_send == shared {
        return None;
    }
    let made = thing(entry, None, setting, &WithoutOutbox(here));
    let mut sending = made.things.iter().find_map(|thing| {
        let Thing::Item(item) = thing else {
            return None;
        };
        let Item::User(user) = item.as_ref() else {
            return None;
        };
        user.sending.clone()
    })?;
    sending
        .actions
        .retain(|action| action.does != Some(Does::TryAgain));
    if can_send {
        sending.actions.insert(
            0,
            Action {
                label: "Send again".into(),
                does: Some(Does::TryAgain),
            },
        );
    }
    // A row whose standing is supplied by the app no longer has a countdown
    // scheduled by the shared list. Refresh it at the same reset boundary.
    if let Some(when) = QueuedSend::of_entry(entry)
        .and_then(|queued| queued.account_limit_reset())
        .and_then(|reset| reset.next_wake(setting.now, setting.zone))
    {
        here.listed_reset_wakes.borrow_mut().insert(id.into(), when);
    }
    Some(SentHere {
        standing: Some(sending),
        ..SentHere::default()
    })
}

struct WithoutOutbox<'a>(&'a Here<'a>);

impl Outside for WithoutOutbox<'_> {
    fn name(&self, agent: &str) -> Option<String> {
        self.0.name(agent)
    }
    fn standing(&self, ask: &str) -> Standing {
        self.0.standing(ask)
    }
    fn mark(&self, message: &str) -> Option<&alfonso_chat::context::MessageState> {
        self.0.mark(message)
    }
    fn summary(&self, pin: &str) -> Option<&serde_json::Value> {
        self.0.summary(pin)
    }
    fn model(&self, id: &str) -> Option<alfonso_core::wire::model_names::ModelName> {
        self.0.model(id)
    }
    fn computer(&self) -> Option<String> {
        self.0.computer()
    }
}
