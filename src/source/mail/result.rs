use alfonso_core::panes::details_dialog::mail::{Request, ResultCheck};
use rune::{Tx, WakeKey};

use super::Sent;
use crate::state::{App, WindowId};

const WAKE: WakeKey = WakeKey::new(0x4d41_494c_5253_4c54);

pub(super) fn shown(s: &App, window: WindowId) -> Option<&str> {
    if !s.windows.has(window) || s.windows.get(window).gate.looks_only() {
        return None;
    }
    crate::dialog::details::mail_result_agent(s, window)
        .or_else(|| crate::dialog::persona_config::mail_limit::result_agent(s, window))
        .filter(|agent| s.data.mail.available() && super::held_here(s, agent))
}

fn checking(s: &App, window: WindowId) -> Option<(&str, &str, ResultCheck)> {
    let agent = shown(s, window)?;
    match s.data.mail.inbox(agent)?.sent.as_ref()? {
        Sent::Checking(commit, check) => Some((agent, &commit.request_id, *check)),
        _ => None,
    }
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some((agent, id, check)) = checking(s, window) else {
        s.data.mail.result_visits.remove(&window);
        tx.cancel_wake(WAKE);
        return false;
    };
    let (agent, id) = (agent.to_owned(), id.to_owned());
    let now = crate::gate::now(s);
    let lookup = Request::Result {
        request_id: id.clone(),
    };
    let data = &mut s.data.mail;
    if now >= check.until {
        data.result_visits.remove(&window);
        tx.cancel_wake(WAKE);
        // A read with no answer by the deadline must not hold the next press.
        let matches = |call: &super::Call| call.agent == agent && call.request == lookup;
        data.queued.retain(|call| !matches(call));
        data.flight.retain(|_, (call, _)| !matches(call));
        data.revise(&agent, |inbox| {
            if let Some(Sent::Checking(commit, _)) = inbox.sent.take() {
                inbox.sent = Some(Sent::Uncertain(commit));
            }
            true
        });
        // The list can still show what the lost answer would have said.
        data.overview(&agent);
        return true;
    }
    let just_shown = data.result_visits.get(&window) != Some(&id);
    if just_shown {
        data.result_visits.insert(window, id);
    }
    let in_flight = data
        .flight
        .values()
        .any(|(call, _)| call.agent == agent && call.request == lookup);
    let wake = check.wake(in_flight, just_shown, now);
    let wake = if wake <= now {
        data.send(&agent, lookup, Some(window));
        check.until
    } else {
        wake
    };
    tx.wake_after_key(WAKE, wake.saturating_duration_since(now));
    false
}

pub(crate) fn check_again(s: &mut App, id: &str, tx: &mut Tx) {
    if s.run().looks_only() || s.run().draws_pictures() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(agent) = shown(s, window).map(str::to_owned) else {
        return;
    };
    let Some(Sent::Uncertain(commit)) = s
        .data
        .mail
        .inbox(&agent)
        .and_then(|inbox| inbox.sent.as_ref())
    else {
        return;
    };
    if commit.request_id != id {
        return;
    }
    let check = ResultCheck::once(
        crate::gate::now(s),
        alfonso_core::wire::call_options().timeout,
    );
    let commit = commit.clone();
    s.data.mail.revise(&agent, |inbox| {
        inbox.sent = Some(Sent::Checking(commit, check));
        true
    });
    tx.instant();
}
