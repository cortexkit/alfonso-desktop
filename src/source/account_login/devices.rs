//! Background reads of the local account’s list of signed-in computers.

use std::collections::BTreeSet;
use std::time::Duration;

use alfonso_core::account_login::devices_list::{self, Read};
use alfonso_core::account_login::refusal_for_log;
use alfonso_core::model::Source;
use alfonso_core::panes::computers::account_only::{self, Row};
use alfonso_core::wire::device_approvals::{Answer as Approval, Decision};
use rune::Tx;

use super::{App, Arrived, Out, Shown, ck, may_start, showing};
use crate::shared_clock;

const EVERY: f64 = 60.;
const VERSION_WAIT: Duration = Duration::from_secs(1);
const LIST_WAIT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct Driver {
    pub(crate) rows: Vec<Row>,
    listed_account: Option<String>,
    app_account: Option<String>,
    last: Option<f64>,
    answered: bool,
    reading: bool,
    dirty: bool,
    unsupported_version: Option<Vec<u8>>,
    logged: BTreeSet<String>,
    approvals: BTreeSet<String>,
    devices: Option<BTreeSet<(String, String)>>,
    #[cfg(test)]
    pub(crate) script: Option<Script>,
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct Script {
    pub(crate) reads: usize,
    pub(crate) replies: usize,
    pub(crate) logs: Vec<String>,
}

#[derive(Clone, Copy)]
enum Unread {
    Missing,
    CannotStart,
    Timeout,
}

pub(super) struct Answer {
    version: Option<Vec<u8>>,
    read: Result<Read, Unread>,
}

/// A window that cannot run the account command won't receive these extra rows.
pub(crate) fn opening_ready(s: &App) -> bool {
    s.panes.computers.account_computers.answered || !may_start(s)
}

pub(super) fn changed(s: &mut App) {
    Shown::quiet(&mut s.panes.computers).account_computers.dirty = true;
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.model.source != Source::Live {
        return false;
    }
    let showing = !showing(s).is_empty();
    let now = shared_clock::now(s, tx);
    let changed = follow(s);
    let held = &s.panes.computers.account_computers;
    if held.reading || (!showing && held.last.is_some()) {
        return changed;
    }
    if let Some(last) = held.last.filter(|_| !held.dirty)
        && last + EVERY > now.seconds()
    {
        tx.wake_at(now.wake(last + EVERY));
        return changed;
    }
    start(s, now.seconds());
    changed
}

fn follow(s: &mut App) -> bool {
    let state = Shown::quiet(&mut s.panes.computers);
    let app_account = state.account.account_id();
    let held = &mut state.account_computers;
    if held.app_account.as_deref() != app_account {
        held.app_account = app_account.map(str::to_owned);
        held.dirty = true;
    }
    for (id, (_, answer)) in &s.data.device_approvals.answers {
        if matches!(answer, Approval::Taken(Decision::Approve)) && held.approvals.insert(id.clone())
        {
            held.dirty = true;
        }
    }
    if let Some(Ok(list)) = &s.data.computers.read {
        let devices = list
            .devices
            .iter()
            .map(|one| (one.fingerprint.clone(), one.state.clone()))
            .collect();
        if held.devices.as_ref() != Some(&devices) {
            // The first daemon snapshot isn't an account change. Later changes
            // can be a pairing or a removal on another computer.
            held.dirty |= held.devices.replace(devices).is_some();
        }
    }
    let hide = !held.rows.is_empty()
        && app_account
            .zip(held.listed_account.as_deref())
            .is_some_and(|(app, listed)| app != listed);
    if hide {
        s.panes.computers.account_computers.rows.clear();
    }
    hide
}

fn start(s: &mut App, now: f64) {
    #[cfg(test)]
    if let Some(script) = &mut Shown::quiet(&mut s.panes.computers)
        .account_computers
        .script
    {
        script.reads += 1;
        let held = &mut Shown::quiet(&mut s.panes.computers).account_computers;
        held.last = Some(now);
        held.reading = true;
        held.dirty = false;
        return;
    }
    // Test windows and scenes may use the live model without running any CLI.
    if cfg!(test) || !may_start(s) {
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let state = Shown::quiet(&mut s.panes.computers);
    let held = &mut state.account_computers;
    held.last = Some(now);
    held.reading = true;
    held.dirty = false;
    let unsupported = held.unsupported_version.clone();
    let out = Out(state.add_here.send.clone(), live.poll_waker());
    live.runtime.spawn(async move {
        out.send(Arrived::Devices(read(unsupported).await));
    });
}

async fn read(unsupported: Option<Vec<u8>>) -> Answer {
    let Ok(path) = ck::find() else {
        return Answer {
            version: None,
            read: Err(Unread::Missing),
        };
    };
    let version = tokio::time::timeout(
        VERSION_WAIT,
        ck::answer_at(path.clone(), vec!["--version".into()], true),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .and_then(|(code, mut stdout)| {
        stdout.truncate(stdout.trim_ascii_end().len());
        (code == Some(0) && !stdout.is_empty()).then_some(stdout)
    });
    // An unsupported flag says nothing about a newer copy installed since.
    let read = if version.is_some() && version == unsupported {
        Ok(Read::Unsupported)
    } else {
        match tokio::time::timeout(LIST_WAIT, ck::answer_at(path, devices_list::args(), true)).await
        {
            Ok(Ok((exit, stdout))) => Ok(devices_list::decode(exit, &stdout)),
            Ok(Err(_)) => Err(Unread::CannotStart),
            Err(_) => Err(Unread::Timeout),
        }
    };
    Answer { version, read }
}

pub(super) fn take(s: &mut App, answer: Answer) -> bool {
    let state = Shown::quiet(&mut s.panes.computers);
    let held = &mut state.account_computers;
    held.reading = false;
    let first = !std::mem::replace(&mut held.answered, true);
    #[cfg(test)]
    if let Some(script) = &mut held.script {
        script.replies += 1;
    }
    held.unsupported_version = matches!(&answer.read, Ok(Read::Unsupported))
        .then_some(answer.version)
        .flatten();
    let reason = match &answer.read {
        Ok(Read::Listed { .. }) => None,
        Ok(Read::Refused(error)) => Some(refusal_for_log(&error.code)),
        Ok(Read::Unsupported) => Some("unsupported option"),
        Ok(Read::Unreadable) => Some("unreadable reply"),
        Err(Unread::Missing) => Some("program not installed"),
        Err(Unread::CannotStart) => Some("program could not start"),
        Err(Unread::Timeout) => Some("read timed out"),
    };
    if let Some(reason) = reason
        && held.logged.insert(reason.into())
    {
        alfonso_core::log_line!("account computers: {reason}");
        #[cfg(test)]
        if let Some(script) = &mut held.script {
            script.logs.push(reason.into());
        }
    }
    // A read that failed for the moment keeps the rows that stand there.
    if !answer.read.as_ref().is_ok_and(Read::settles) {
        return first;
    }
    held.listed_account = match &answer.read {
        Ok(Read::Listed { account, .. }) => Some(account.clone()),
        _ => None,
    };
    let rows = answer.read.map_or_else(
        |_| Vec::new(),
        |read| account_only::rows(read, state.account.account_id()),
    );
    if held.rows == rows {
        return first;
    }
    s.panes.computers.account_computers.rows = rows;
    true
}

#[cfg(test)]
pub(crate) fn reply(s: &mut App, exit: i32, stdout: &[u8]) {
    assert!(s.panes.computers.account_computers.reading);
    let answer = Answer {
        version: None,
        read: Ok(devices_list::decode(Some(exit), stdout)),
    };
    s.panes
        .computers
        .add_here
        .send
        .send(Arrived::Devices(answer))
        .unwrap();
}

#[cfg(test)]
pub(crate) fn script(s: &App) -> &Script {
    s.panes.computers.account_computers.script.as_ref().unwrap()
}
