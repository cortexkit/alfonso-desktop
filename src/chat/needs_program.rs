//! How a message shows that was refused because the program its chat runs
//! in, such as Claude Code, isn't installed or doesn't work: core's line
//! about the program and what can be done, in place of what an unsent
//! message says otherwise. Nothing is sent by itself once the program is
//! ready: Send again sends the words.

use alfonso_core::panes::harness_install::{self as rules, At, ChatAct};
use alfonso_core::wire::outbox::{SendState, Sent};

use super::items::{Action, Does, Item, SendingKind};
use crate::source::harness_programs::Held;

/// `item`, the message `sent` as the chat shows it at its end, with what is
/// known of its program. `computer` is the name of the paired computer it
/// went to, when known.
pub(crate) fn shown(sent: &Sent, held: &Held, computer: Option<&str>, item: Item) -> Item {
    let SendState::NeedsProgram(needs) = &sent.state else {
        return item;
    };
    let at = if sent.computer.is_some() {
        At::Computer(computer)
    } else {
        At::Here
    };
    let Some(line) = rules::in_chat(
        &sent.harness,
        needs,
        &held.programs,
        held.checked_since(&sent.id),
        at,
    ) else {
        return item;
    };
    let Item::User(mut user) = item else {
        return item;
    };
    if let Some(sending) = &mut user.sending {
        sending.kind = if line.calm {
            SendingKind::Unsent
        } else {
            SendingKind::Failed
        };
        sending.text = line.words;
        sending.reason = line.reason;
        sending.press = None;
        sending.tip = None;
        // Edit and Delete stay: the words are the person's to take back.
        sending
            .actions
            .retain(|action| matches!(action.does, Some(Does::Edit | Does::Delete)));
        if let Some((label, act)) = line.act {
            let does = match act {
                ChatAct::Install => Does::InstallProgram,
                ChatAct::Settings => Does::ProgramSettings,
                ChatAct::SendAgain => Does::TryAgain,
            };
            sending.actions.insert(
                0,
                Action {
                    label,
                    does: Some(does),
                },
            );
        }
    }
    Item::User(user)
}
