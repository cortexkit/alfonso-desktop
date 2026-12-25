//! Which version of its base a private persona's newest version took over by
//! itself, for the Catalog's page of that persona. The list says that the
//! service made the version; only the read of it names the base's version.
//!
//! One read goes out for each such version, the first time its page is shown,
//! and what it said is kept for as long as the list has that version. A read
//! that failed isn't sent again over the same connection: the page then shows
//! the version's number alone.

use std::collections::BTreeMap;

use alfonso_core::panes::catalog::Pick;
use alfonso_core::wire::Op;
use alfonso_core::wire::persona_authoring::private::{
    KeptVersion, PersonaList, read_params, read_reply,
};
use alfonso_core::wire::persona_authoring::{Digest, ExactVersion, PackageName};

use crate::shown::Shown;
use crate::source::Data;
use crate::state::App;
use crate::views::Component;

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// Asked over the connection of this number, with no answer yet.
    Out(u64),
    /// The base and the version of it the persona took over; none when the
    /// read named none.
    Read(Option<(PackageName, ExactVersion)>),
    Failed,
}

/// What is known of each version the service made by itself, by its digest.
#[derive(Default)]
pub(crate) struct Renewals(BTreeMap<Digest, State>);

impl Renewals {
    /// The base, and its version, that the version `digest` was updated with.
    pub(crate) fn of(&self, digest: &Digest) -> Option<(&PackageName, &ExactVersion)> {
        match self.0.get(digest)? {
            State::Read(Some((package, version))) => Some((package, version)),
            _ => None,
        }
    }

    /// The connection ended: what was read stays true, since a digest names
    /// one content, and the rest may be asked over the next connection.
    pub(super) fn disconnected(&mut self) {
        self.0.retain(|_, state| matches!(state, State::Read(_)));
    }

    /// Drops what was read of versions `list` no longer has.
    pub(super) fn keep(&mut self, list: &PersonaList) {
        self.0
            .retain(|digest, _| list.rows().iter().any(|row| row.slot().digest == *digest));
    }
}

/// Reads each version whose page a window shows and which the service made by
/// itself, unless it was asked already.
pub(super) fn poll(s: &mut App) {
    let held = Shown::peek(&s.data.persona_list);
    let mut due: Vec<Digest> = Vec::new();
    for window in s.windows.ids() {
        let Some(Pick::Private(slot)) = &s.windows.get(window).panes.catalog.pick else {
            continue;
        };
        if held.renewals.0.contains_key(&slot.digest) || due.contains(&slot.digest) {
            continue;
        }
        let renewed = crate::panes::catalog::personas::private_row(s, window, slot)
            .is_some_and(|row| row.is_renewed());
        let page_shown = s
            .shown_panes(window)
            .iter()
            .any(|(_, component)| matches!(component, Component::Package));
        if renewed && page_shown {
            due.push(slot.digest.clone());
        }
    }
    for digest in due {
        read(s, digest);
    }
}

fn read(s: &mut App, digest: Digest) {
    let held = Shown::quiet(&mut s.data.persona_list);
    let generation = held.generation;
    let params = read_params(&digest);
    held.renewals
        .0
        .insert(digest.clone(), State::Out(generation));
    #[cfg(test)]
    if let Some(calls) = &mut held.calls {
        let reply = calls(Op::CorePersonaRead, params);
        let kept = read_reply(&digest, reply.as_deref()).ok();
        land(&mut s.data, &digest, generation, kept);
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let Some(conn) = live.here_conn() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = conn
            .call(
                Op::CorePersonaRead,
                &params,
                alfonso_core::wire::call_options(),
            )
            .await;
        let kept = read_reply(&digest, reply.as_deref()).ok();
        out.change(move |data| land(data, &digest, generation, kept));
    });
}

/// Keeps the answer of the read of `digest` asked over connection
/// `generation`, while that read is still the one waited for.
fn land(data: &mut Data, digest: &Digest, generation: u64, kept: Option<KeptVersion>) {
    Shown::apply(&mut data.persona_list, |held| {
        let Some(state) = held.renewals.0.get_mut(digest) else {
            return false;
        };
        if *state != State::Out(generation) {
            return false;
        }
        *state = kept.map_or(State::Failed, |kept| {
            let with = kept.renewed_with();
            State::Read(with.map(|(package, version)| (package.clone(), version.clone())))
        });
        // Only a version that is named changes what the page says.
        matches!(state, State::Read(Some(_)))
    });
}

/// Puts `kept` in place as the answer of its read, for a scene.
pub(crate) fn scene(s: &mut App, kept: &KeptVersion) {
    let (digest, generation) = (kept.base().digest().clone(), u64::MAX);
    let held = Shown::quiet(&mut s.data.persona_list);
    held.renewals
        .0
        .insert(digest.clone(), State::Out(generation));
    land(&mut s.data, &digest, generation, Some(kept.clone()));
}
