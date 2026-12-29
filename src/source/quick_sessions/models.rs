//! Changing the model of a quick session that runs. The picker opened over
//! its chat (`crate::dialog::choose_model`) says which model, and shows what
//! became of the change; this file says when one may be made and sends it.
//!
//! A computer says that it can in its answer about its personas, which is
//! read once over each link of a computer whose session a window shows. One
//! that says nothing of it keeps the model as plain words.
//!
//! The person's press ([`press`]) passes the input gate once and hands off
//! one `session.set_model`, over the very link the picker was opened on. How
//! it ended is core's to say ([`Sessions::model_change`]): after an answer
//! that tells nothing it has the session's row read once more. Nothing is
//! sent again on its own.
//!
//! [`Sessions::model_change`]: alfonso_core::panes::quick_sessions::Sessions::model_change

use std::sync::Arc;

use alfonso_core::gate::Operation;
use alfonso_core::panes::quick_sessions::{AppliedChoices, ModelState, ModelTicket, RowKey};
use alfonso_core::wire::call_options;
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::model_change::Moment;
use alfonso_core::wire::quick_sessions::ModelWords;
use rune::Tx;
use subc_client_rs::{CallError, CallOptions};

use super::chats::{self, ShownChat};
use super::deletes::{Asked, owner_name};
use super::forms::send::OPEN_WAIT;
use super::{App, Host, forms, proof};
use crate::source::reach::QuickReached;

/// The answers waiting for the pass, which first hands core the links as they
/// stand now.
#[derive(Default)]
pub(super) struct Models {
    answers: Vec<(ModelTicket, Result<Vec<u8>, CallError>)>,
}

/// The harness whose models the session `shown` names may choose from.
pub(crate) fn harness(shown: &ShownChat) -> Option<&'static str> {
    proof::harness(&shown.chat)
}

/// Whether the model of the session `shown` names can be changed now: the
/// session is there and proved, its computer can be reached, and that
/// computer says that it changes models.
pub(crate) fn offered(s: &App, shown: &ShownChat) -> bool {
    let host = &s.data.quick_sessions;
    host.chats.sendable(&shown.chat)
        && host
            .engine
            .persona_choices(&shown.row.owner)
            .is_some_and(AppliedChoices::changes_models)
        && proof::proved(s, shown)
        && !chats::away(s, &shown.chat)
}

/// The link a change of the session `shown` names would go over, while the
/// session is proved.
pub(crate) fn link(s: &App, shown: &ShownChat) -> Option<QuickReached> {
    proof::route(s, shown)
}

/// The model the session `shown` names has, as its row says.
pub(crate) fn current<'a>(s: &'a App, shown: &ShownChat) -> Option<&'a Selection> {
    let row = s.data.quick_sessions.engine.row(&shown.row)?;
    Some(&row.model)
}

/// How the last change of the session's model stands, by any window, and its
/// number.
pub(crate) fn change<'a>(s: &'a App, shown: &ShownChat) -> Option<(u64, &'a ModelState)> {
    s.data.quick_sessions.engine.model_change(&shown.row)
}

/// Reads again which models the session `shown` names may choose from.
pub(crate) fn read_again(s: &mut App, shown: &ShownChat) {
    if let Some(harness) = harness(shown) {
        forms::reread_models(s, &shown.row.owner, harness);
    }
}

/// What a sentence calls the session's computer where it begins with it, and
/// inside it.
pub(crate) fn computer(s: &App, shown: &ShownChat) -> (String, String) {
    let first = chats::head(s, shown).map_or_else(
        || "The computer".to_owned(),
        |head| owner_name(s, &shown.row.owner, &head.computer(s)),
    );
    let inside = match first.as_str() {
        "This computer" => "this computer".to_owned(),
        "The computer" => "the computer".to_owned(),
        name => name.to_owned(),
    };
    (first, inside)
}

/// What the picker says of a change that ended as `state` with no new model;
/// none for one that is still on its way or gave the session its model.
pub(crate) fn words(s: &App, shown: &ShownChat, state: &ModelState) -> Option<String> {
    let (first, inside) = computer(s, shown);
    let words = ModelWords {
        first: &first,
        inside: &inside,
    };
    match state {
        ModelState::Sending | ModelState::Reading | ModelState::Changed => None,
        ModelState::Refused(said) => Some(words.refused(said.as_deref())),
        ModelState::Unconfirmed(said) => Some(words.unconfirmed(said.as_deref())),
        ModelState::NotSent => Some(words.not_sent()),
        ModelState::StillOld => Some(words.still_old()),
        ModelState::Unread => Some(words.unread()),
    }
}

/// What a press on the picker's main button authorises: giving exactly this
/// session of exactly this computer exactly this model, with its effort and
/// level.
pub(crate) fn operation(row: &RowKey, to: &Selection) -> Operation {
    Operation {
        kind: "session.set_model",
        target: format!("quick-row:{:?}", (row.owner.as_str(), &row.id)),
        choice: format!(
            "{:?}",
            (&to.provider, &to.model, &to.variant, &to.service_tier)
        ),
    }
}

/// A press on `control`, the main button of the picker that window `tx` has
/// open for `asked`, whose link was `opened` then. Taken only while the
/// window still shows that visit, the session is proved over that very link
/// and no other change of its model is on its way. It passes the input gate
/// once and hands off one `session.set_model`. Returns the change's number
/// if it went.
pub(crate) fn press(
    s: &mut App,
    (asked, opened): (&Asked, &QuickReached),
    to: &Selection,
    control: &str,
    tx: &mut Tx,
) -> Option<u64> {
    let link = change_link(s, tx, asked, opened)?;
    if !s.allows(control, &operation(&asked.shown.row, to), tx) {
        return None;
    }
    send_at(s, &asked.shown, link, to, &Moment::Unspecified, tx)
}

pub(crate) fn change_link(
    s: &App,
    tx: &Tx,
    asked: &Asked,
    opened: &QuickReached,
) -> Option<QuickReached> {
    let shown = &asked.shown;
    let stands = asked.stands(s, tx.window_key())
        && offered(s, shown)
        && change(s, shown).is_none_or(|(_, state)| !state.is_pending());
    link(s, shown).filter(|link| s.live.is_some() && stands && link.same_route(opened))
}

/// Dispatches a change after the caller has spent the press for that moment.
pub(crate) fn send_at(
    s: &mut App,
    shown: &ShownChat,
    link: QuickReached,
    to: &Selection,
    moment: &Moment,
    tx: &mut Tx,
) -> Option<u64> {
    let engine = &mut s.data.quick_sessions.engine;
    let (ticket, request) = engine.press_model_at(&shown.row, to, moment).ok()?;
    let number = ticket.number();
    let live = s.live.as_ref()?;
    let write = Write::new(link.conn, Arc::default());
    let out = live.out.clone();
    live.runtime.spawn(async move {
        // The computer asks the session's runner before it answers, as when
        // it opens one.
        let options = CallOptions {
            timeout: OPEN_WAIT,
            ..call_options()
        };
        let result = write.call(request.op(), request.params(), options).await;
        out.change(move |data| {
            data.quick_sessions.models.answers.push((ticket, result));
        });
    });
    tx.instant();
    Some(number)
}

impl Host {
    /// Hands core the answer to each change, in the order they came. Returns
    /// whether any settled something.
    pub(super) fn answer_models(&mut self) -> bool {
        let mut changed = false;
        for (ticket, result) in std::mem::take(&mut self.models.answers) {
            changed |= self
                .engine
                .model_reply(&ticket, result.as_ref().map(Vec::as_slice));
        }
        changed
    }
}
