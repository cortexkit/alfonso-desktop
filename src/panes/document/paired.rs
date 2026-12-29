//! Read the proposed Alfonso’s instructions from the Markdown attachment on
//! the computer that filed the hire proposal, over the link it was read on.

#[cfg(test)]
tests_in! { document: mod tests; }

use alfonso_core::model::Ask;
use alfonso_core::wire::artifacts::Address;
use rune::Tx;

use super::{App, Body, Dialog, Document, Opened, Reply, active_mut, opened_mut, rules};
use crate::panes::ask_dialog::{paired_reader_stale, proposal::REOPEN};
use crate::source::{Data, reach::WritePlace};
use crate::state::Which;

pub(super) struct Opening {
    place: WritePlace,
    address: Address,
    proposal: String,
    invalid: bool,
}

impl Opening {
    fn fingerprint<'a>(place: &'a WritePlace, data: &Data) -> Option<&'a str> {
        let WritePlace::Paired {
            fingerprint,
            number,
        } = place
        else {
            return None;
        };
        data.computer_bindings
            .is_current(fingerprint, *number)
            .then_some(fingerprint.as_str())
    }
}

impl Opened {
    pub(in crate::panes) fn new_paired(
        s: &mut App,
        document: Document,
        place: WritePlace,
        proposal: String,
    ) -> Option<Self> {
        Opening::fingerprint(&place, &s.data)?;
        let Document::Attachment { ask, artifact, .. } = &document else {
            return None;
        };
        if artifact.trim().is_empty() {
            return None;
        }
        let address = Address::AskArtifact {
            ask: ask.clone(),
            artifact: artifact.clone(),
        };
        // An ask's current index can change. Neither that index nor an
        // artifact cached by another computer can identify the reviewed file.
        let mut view = Self::with_serial(&mut s.documents, document);
        view.probe_folder = false;
        view.paired = Some(Box::new(Opening {
            place,
            address,
            proposal,
            invalid: false,
        }));
        Some(view)
    }

    pub(in crate::panes) fn is_paired_persona(&self) -> bool {
        self.paired.is_some()
    }

    pub(super) fn attachment_history(&self, asks: &[Ask]) -> Option<rules::AttachmentHistory> {
        if self.is_paired_persona() {
            return None;
        }
        rules::attachment_history(&self.document, asks)
    }

    fn invalidate_paired(&mut self, words: &str) {
        self.paired.as_mut().expect("paired reader").invalid = true;
        self.started = true;
        self.pending = None;
        self.markdown = None;
        *self.find = None;
        self.set_body(Body::Say(words.into(), false));
    }
}

fn stale(s: &App, dialog: &Dialog) -> Option<&'static str> {
    let Dialog::Ask(ask) = dialog else {
        return None;
    };
    let view = ask.document.as_ref()?;
    let binding = view.paired.as_ref()?;
    if binding.invalid {
        return None;
    }
    if Opening::fingerprint(&binding.place, &s.data).is_none() {
        return Some(REOPEN);
    }
    paired_reader_stale(s, ask, &binding.place, &binding.proposal, &view.document)
}

pub(super) fn discard_covered(s: &mut App, which: impl Which) -> bool {
    let invalid: Vec<_> = s
        .windows
        .get(which)
        .covered_dialogs
        .iter()
        .enumerate()
        .filter_map(|(i, (dialog, _))| Some((i, stale(s, dialog)?)))
        .collect();
    if invalid.is_empty() {
        return false;
    }
    let window = s.windows.get_mut(which);
    for (i, words) in invalid {
        if let Some(view) = opened_mut(&mut window.covered_dialogs[i].0) {
            view.invalidate_paired(words);
        }
    }
    true
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = tx.window_key();
    let invalid = s
        .windows
        .get(which)
        .dialog
        .as_ref()
        .and_then(|dialog| stale(s, dialog));
    let dialog = &mut s.windows.get_mut(which).dialog;
    let Some(view) = active_mut(crate::shown::Shown::quiet(dialog)) else {
        return false;
    };
    if let Some(words) = invalid {
        view.invalidate_paired(words);
        let _ = &mut **dialog;
        return true;
    }
    let Some(binding) = view.paired.as_ref().filter(|binding| !binding.invalid) else {
        return false;
    };
    // Both dispatch and receipt are under the same validity check; dropping
    // a viewer also drops its private receiver, with nowhere else to land.
    let mut reply = None;
    if view.screen.get_mut().visible && !view.started {
        view.started = true;
        view.pending = s.live.as_ref().and_then(|live| {
            let fingerprint = Opening::fingerprint(&binding.place, &s.data)?;
            let conn = live.files_conn(&s.data, Some(fingerprint))?;
            Some(live.read_paired_persona(conn, binding.address.clone(), view.document.clone()))
        });
        if view.pending.is_none() {
            reply = Some(Reply::absent());
        }
    }
    let Some(reply) = reply.or_else(|| super::take(&mut view.pending).map(|reply| reply.value))
    else {
        return false;
    };
    if matches!(reply.preview(), Reply::Stored(_, super::Content::Bytes { mime, bytes, .. })
        if mime != "text/markdown" || view.byte_shape(Some(mime), bytes) != rules::Shape::Markdown)
    {
        view.invalidate_paired(REOPEN);
    } else {
        view.show(reply, (&s.data, &s.drafts), &s.model);
        view.reveal_find(tx);
    }
    let _ = &mut **dialog;
    true
}

pub(super) fn retry(s: &mut App, which: impl Which) {
    let invalid = s
        .windows
        .get(which)
        .dialog
        .as_ref()
        .and_then(|dialog| stale(s, dialog));
    let Some(view) = active_mut(&mut s.windows.get_mut(which).dialog) else {
        return;
    };
    if let Some(words) = invalid {
        view.invalidate_paired(words);
    } else if matches!(view.body, Body::Say(_, true)) && view.pending.is_none() {
        view.started = false;
        view.set_body(Body::Reading);
    }
}
