//! Sends the preparation's calls over this computer's own connection, off the
//! window thread, and hands each answer back to the dialog that asked
//! (`dialog::poll_agent_dialogs`).
//!
//! - The verified publishers are read when the dialog opens, and again only on
//!   Check again after a read that failed.
//! - Prepare preview's one `persona.publish_prepare` goes out as a write, once.
//!   When its answer is lost, nothing is sent again by itself: no read can tell
//!   whether the folder was written, so only a new press asks again.
//! - The final review's `catalog.preview_release` is read when the person asks
//!   for it, and again only on Check again after a read that failed.
//! - Publish publicly's one `catalog.publish_release` goes out as a write, once,
//!   and like the preparation is never sent again by itself.
//!
//! An answer for a dialog that has closed or been replaced changes nothing. A
//! window drawn with no connection (a scene, a script) sends nothing; the
//! scenes stand samples in for the service's answers.

use alfonso_core::panes::persona_publish::prepare::{ReadTicket, SendTicket};
use alfonso_core::panes::persona_publish::release::{PublishRequest, PublishTicket, ReviewTicket};
use alfonso_core::wire::persona_authoring::publish::{
    PrepareFailure, PrepareRelease, prepared_for,
};
use alfonso_core::wire::projects::publishers;
use alfonso_core::wire::projects::release::{ReleaseFolder, ReleaseReview, Reply as ReleaseReply};
use alfonso_core::wire::{Op, no_link};
use serde_json::Value;
use subc_client_rs::CallError;

use super::dialog_mut;
use crate::dialog::Dialog;
use crate::source::agent_dialogs::Reply as AgentReply;
use crate::state::{App, WindowId};

/// One answer, for the dialog `serial` in window `window` that asked.
pub(crate) struct Reply {
    window: WindowId,
    serial: u64,
    ask: Ask,
    answer: Result<Vec<u8>, CallError>,
}

/// What was asked.
enum Ask {
    /// A read of the verified publishers.
    Publishers(ReadTicket),
    /// The preparation `request`, sent under the ticket.
    Prepare {
        ticket: SendTicket,
        request: Box<PrepareRelease>,
    },
    /// The final review, decoded against the exact folder sent for checking.
    Review {
        ticket: ReviewTicket,
        folder: ReleaseFolder,
    },
    /// The publication of `review`, sent under the ticket; its answer is
    /// read against the review it publishes.
    Publish {
        ticket: PublishTicket,
        review: Box<ReleaseReview>,
    },
}

/// Whether `reply` answers what `dialog` asked.
pub(crate) fn sent(dialog: &Dialog, reply: &Reply) -> bool {
    matches!(dialog, Dialog::PersonaPublish(opened) if opened.serial == reply.serial)
}

/// Whether a write sent now can leave the app.
pub(super) fn can_send(s: &App) -> bool {
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return true;
    }
    crate::source::agent_dialogs::here_connected(s)
}

/// Sends `params` as `op` for dialog `serial` in window `window`, its
/// answer coming back as `ask`'s. False when nothing could leave the app.
fn call(
    s: &mut App,
    window: WindowId,
    serial: u64,
    ask: Ask,
    op: Op,
    params: Value,
    write: bool,
) -> bool {
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let answer = calls(op, params);
        let reply = AgentReply::PersonaPublish(Box::new(Reply {
            window,
            serial,
            ask,
            answer,
        }));
        s.data.agent_dialogs.replies.push(reply);
        return true;
    }
    let reply = move |answer| {
        AgentReply::PersonaPublish(Box::new(Reply {
            window,
            serial,
            ask,
            answer,
        }))
    };
    if write {
        crate::source::agent_dialogs::write_here(s, op, params, reply)
    } else {
        crate::source::agent_dialogs::read_here(s, op, params, reply)
    }
}

/// Reads the verified publishers for dialog `serial`: when it opens, or on
/// Check again after a failed read. With no connection the read fails at
/// once, and Check again is offered.
pub(super) fn read_publishers(s: &mut App, window: WindowId, serial: u64) {
    let Some(ticket) = dialog_mut(s, window, serial).and_then(|o| o.preparation.issue_read())
    else {
        return;
    };
    let ask = Ask::Publishers(ticket);
    if !call(
        s,
        window,
        serial,
        ask,
        publishers::OP,
        publishers::params(),
        false,
    ) && let Some(opened) = dialog_mut(s, window, serial)
    {
        opened.preparation.read_landed(ticket, Err(()));
    }
}

/// Sends `request` for dialog `serial`, once, under `ticket`. When it
/// can't leave the app after all, the preparation hears that it wasn't
/// sent.
pub(super) fn send_prepare(
    s: &mut App,
    window: WindowId,
    serial: u64,
    ticket: SendTicket,
    request: &PrepareRelease,
) {
    let ask = Ask::Prepare {
        ticket,
        request: Box::new(request.clone()),
    };
    if !call(s, window, serial, ask, request.op(), request.params(), true)
        && let Some(opened) = dialog_mut(s, window, serial)
    {
        let unsent = Err(PrepareFailure::Unanswered { maybe_sent: false });
        opened.preparation.answered(ticket, unsent);
    }
}

/// Gives `reply` to the dialog that asked, when it is still open. True when
/// what it shows may have changed.
pub(crate) fn landed(s: &mut App, reply: Reply) -> bool {
    let Reply {
        window,
        serial,
        ask,
        answer,
    } = reply;
    let Some(opened) = dialog_mut(s, window, serial) else {
        return false;
    };
    match ask {
        Ask::Publishers(ticket) => {
            let read = answer
                .ok()
                .and_then(|bytes| publishers::decode(&bytes).ok())
                .ok_or(());
            opened.preparation.read_landed(ticket, read)
        }
        Ask::Prepare { ticket, request } => {
            let outcome = prepared_for(&opened.slot, &request, answer.as_deref());
            opened.preparation.answered(ticket, outcome)
        }
        Ask::Review { ticket, folder } => {
            let Some(release) = opened.release.as_mut() else {
                return false;
            };
            if release.folder() != &folder {
                return false;
            }
            release.read_landed(ticket, folder.preview_reply(answer))
        }
        Ask::Publish { ticket, review } => {
            let Some(release) = opened.release.as_mut() else {
                return false;
            };
            release.answered(ticket, review.publish_reply(answer))
        }
    }
}

/// Reads the final review of dialog `serial`'s prepared folder: when the
/// person first asks for it, or on Check again after a failed read. With
/// no connection the read fails at once, and Check again is offered.
pub(super) fn read_review(s: &mut App, window: WindowId, serial: u64) {
    let Some((ticket, folder)) = dialog_mut(s, window, serial)
        .and_then(|opened| opened.release.as_mut())
        .and_then(|release| Some((release.issue_read()?, release.folder().clone())))
    else {
        return;
    };
    let request = folder.preview();
    let (op, params) = (request.op(), request.params().clone());
    let ask = Ask::Review { ticket, folder };
    if !call(s, window, serial, ask, op, params, false)
        && let Some(release) = dialog_mut(s, window, serial).and_then(|o| o.release.as_mut())
    {
        release.read_landed(ticket, ReleaseReply::NoAnswer(no_link()));
    }
}

/// Sends the publication `request` for dialog `serial`, once, under
/// `ticket`. When it can't leave the app after all, the release hears that
/// it never left.
pub(super) fn send_publish(
    s: &mut App,
    window: WindowId,
    serial: u64,
    ticket: PublishTicket,
    request: &PublishRequest,
) {
    let ask = Ask::Publish {
        ticket,
        review: Box::new(request.review().clone()),
    };
    let built = request.request();
    let (op, params) = (built.op(), built.params().clone());
    if !call(s, window, serial, ask, op, params, true)
        && let Some(release) = dialog_mut(s, window, serial).and_then(|o| o.release.as_mut())
    {
        release.never_left(ticket);
    }
}

// --- Sample replies ---

/// Replies standing in for the service's answer to the read of the verified
/// publishers, shaped as the pinned catalog-publish-scopes-v1 samples, with the
/// scenes' names: one verified publisher, two, none, and a read the service
/// couldn't answer.
pub(super) const SCENE_ONE: &str = r#"{"result": {"state": "ok", "other": [],
    "scopes": [{"scope": "@example", "registry": "https://registry.example"}]}}"#;
pub(super) const SCENE_SEVERAL: &str = r#"{"result": {"state": "ok", "other": [],
    "scopes": [{"scope": "@example", "registry": "https://registry.example"},
               {"scope": "@example-studio", "registry": "https://registry.example"}]}}"#;
pub(super) const SCENE_NONE: &str = r#"{"result": {"state": "ok", "scopes": [], "other": []}}"#;
pub(super) const SCENE_FAILED: &str =
    r#"{"result": {"state": "unavailable", "reason": "registry_unreachable"}}"#;

/// Lands `reply` as the answer to dialog `serial`'s read of the verified
/// publishers, as the service's answer would land. Nothing is sent.
pub(super) fn land_scene_publishers(s: &mut App, window: WindowId, serial: u64, reply: &str) {
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    let Some(ticket) = opened.preparation.issue_read() else {
        return;
    };
    let read = publishers::decode(reply.as_bytes()).map_err(|_| ());
    opened.preparation.read_landed(ticket, read);
}

/// The one verified publisher of the final review's scene, shaped as the pinned
/// catalog-publish-scopes-v1 samples, with the sample's registry.
pub(super) const SCENE_PUBLISHER: &str = r#"{"result": {"state": "ok", "other": [],
    "scopes": [{"scope": "@example", "registry": "https://catalog.example.org"}]}}"#;

/// The written folder standing in for the service's answer to the preparation
/// of Reviewer under `@example` at 1.0.0, a fork of Code 2.0.0.
pub(super) const SCENE_PREPARED: &str = r#"{"result": {
    "path": "/data/persona-releases/example/persona-reviewer/1.0.0",
    "changelog": [{"version":"1.0.0", "changes":["Checks project guidelines before reviewing a change.", "Points to the affected lines in each comment."]}],
    "preview": {
        "body": {"capabilities": [], "flows": [], "options": [], "prompt": "PROMPT.md",
                 "skills": []},
        "files": [{"bytes":112,"path":"CHANGELOG.md","sha256":"0bafd6b4d585b38b2acf794b603974c7d13c45dcb2f2204048a4ea9db4406cf2"},
                  {"bytes": 20, "path": "PROMPT.md",
                   "sha256": "4422dfef8fb61e7c5b419e329cec039820764d8e2c2ce6bce81dbe785119d68a"}],
        "forked_from": {"name": "@cortexkit/persona-code", "version": "2.0.0"},
        "kind": "persona", "license": "MIT", "name": "@example/persona-reviewer",
        "requires": {"capabilities": [], "packages": {}},
        "schema": "ck-package/v1", "source": "https://example.org/reviewer",
        "summary": "Checks changes against project guidelines.", "title": "Reviewer",
        "version": "1.0.0"}}}"#;

/// The review standing in for the Catalog service's check of that folder,
/// including its confirmation that the prepared files matched. Its digests
/// stand in for the service's; the app never works one out.
pub(super) const SCENE_REVIEW: &str = r#"{"result": {
    "expect_matched": true,
    "packages": [{"archive_sha256":
                      "6b1f0c2d9e8a7b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4",
                  "kind": "persona", "name": "@example/persona-reviewer", "version": "1.0.0"}],
    "release_digest": "9c8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d9c8b"}}"#;

/// Lands `prepared` as the answer to dialog `serial`'s preparation of the
/// form as it stands, then `review` as the answer to the final review of
/// that folder, and shows the review, as the service's answers would land.
/// Nothing is sent.
pub(super) fn land_scene_release(
    s: &mut App,
    window: WindowId,
    serial: u64,
    prepared: &str,
    review: &str,
) {
    use alfonso_core::panes::persona_publish::release::Release;
    use alfonso_core::wire::persona_authoring::private::RequestKey;

    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    let form = opened.fields.form();
    let Some(key) = RequestKey::new("scene") else {
        return;
    };
    let Ok(request) = opened.preparation.request(&opened.slot.digest, &form, key) else {
        return;
    };
    let ticket = opened.preparation.sent(request.clone());
    let outcome = prepared_for(&opened.slot, &request, Ok(prepared.as_bytes()));
    opened.preparation.answered(ticket, outcome);
    let Some((written, publisher)) = opened.preparation.prepared() else {
        return;
    };
    let mut release = Release::new(written, publisher);
    if let Some(ticket) = release.issue_read() {
        let reply = release
            .folder()
            .preview_reply(Ok(review.as_bytes().to_vec()));
        release.read_landed(ticket, reply);
    }
    opened.release = Some(release);
    opened.view = super::View::Review;
}
