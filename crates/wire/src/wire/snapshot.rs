//! Prefrontal's snapshot watches, for the lists the app follows that way: the
//! rooms the person can see (`rooms.watch_for_user`).
//!
//! A watch's first notice says to start over, which the app answers with one
//! full read of the list. Later notices carry only the rows that changed or
//! left, each with a version, and the ids of the whole list. When the watch
//! ends or fails, the app opens it again with a growing pause, which starts
//! over the same way; the rows held stay meanwhile.
//!
//! The merge follows Agent Coordination's phone-watch rules: versions
//! compare only within one
//! incarnation of Prefrontal's change feed, and a row held at a newer version
//! than a notice's is never replaced or removed by it, including by the
//! notice's list of the whole set.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::sync::mpsc;

use super::{Op, conn::Conn, full_read_options};

/// A row with an id it is known by in the list.
pub trait Keyed {
    fn key(&self) -> &str;
}

/// Where in Prefrontal's change feed something was observed.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Point {
    pub incarnation: String,
    pub seq: u64,
}

/// A list's rows by id.
pub struct Snapshot<T> {
    pub rows: HashMap<String, T>,
    /// Whether a full read has arrived, so an empty list is known to be
    /// empty rather than not read yet.
    pub read: bool,
    /// Why the last read or watch failed. A failure never drops held rows.
    pub failed: Option<String>,
    /// The incarnation of Prefrontal's change feed the rows were observed in,
    /// and each row's version there.
    incarnation: Option<String>,
    versions: HashMap<String, u64>,
}

impl<T> Default for Snapshot<T> {
    fn default() -> Self {
        Self {
            rows: HashMap::new(),
            read: false,
            failed: None,
            incarnation: None,
            versions: HashMap::new(),
        }
    }
}

/// A change to a list's rows.
#[derive(Debug)]
pub enum Update<T> {
    Failed(String),
    /// A full read, after the watch said to start over. `at` is where the
    /// read was observed, when the reply says.
    All {
        rows: Vec<T>,
        at: Option<Point>,
    },
    /// Rows that changed or left, and the ids of the whole list, as of `at`.
    Changes {
        at: Point,
        changed: Vec<(T, u64)>,
        removed: Vec<(String, u64)>,
        ids: Option<Vec<String>>,
    },
}

impl<T: Keyed + PartialEq> Snapshot<T> {
    /// Applies the list and advances the watch bookkeeping even if its rows
    /// are unchanged. Reports changes to rows, the first-read flag, and the
    /// failure reason, including when a successful read clears the reason.
    pub fn apply(&mut self, update: Update<T>) -> bool {
        self.apply_observing(update, |_, _| {})
    }

    /// `accept` sees each inserted or changed row alongside its previous
    /// value, after resolving versions and duplicate keys. Observers need
    /// neither a copy of the old list nor a second set of watch rules.
    pub(super) fn apply_observing(
        &mut self,
        update: Update<T>,
        mut accept: impl FnMut(Option<&T>, &T),
    ) -> bool {
        match update {
            Update::Failed(reason) => {
                if self.failed.as_ref() == Some(&reason) {
                    return false;
                }
                self.failed = Some(reason);
                true
            }
            Update::All { rows, at } => {
                // Every row of a read stands at the read's point. A read that
                // names none gives its rows version zero, below any change
                // the watch brings.
                let seq = at.as_ref().map_or(0, |at| at.seq);
                self.incarnation = at.map(|at| at.incarnation);
                self.versions = rows
                    .iter()
                    .map(|row| (row.key().to_string(), seq))
                    .collect();
                let rows = rows
                    .into_iter()
                    .map(|row| (row.key().to_string(), row))
                    .collect();
                let changed = self.rows != rows;
                if changed {
                    for (id, row) in &rows {
                        let before = self.rows.get(id);
                        if before != Some(row) {
                            accept(before, row);
                        }
                    }
                    self.rows = rows;
                }
                let first = !std::mem::replace(&mut self.read, true);
                let recovered = self.failed.take().is_some();
                changed || first || recovered
            }
            Update::Changes {
                at,
                changed,
                removed,
                ids,
            } => {
                // Versions from another incarnation do not compare with these.
                if self.incarnation.as_ref() != Some(&at.incarnation) {
                    self.incarnation = Some(at.incarnation.clone());
                    self.versions.clear();
                }
                let newer = |versions: &HashMap<String, u64>, key: &str, version: u64| {
                    versions.get(key).is_some_and(|&held| held > version)
                };
                // Compare the final row for each key, not intermediate rows
                // in a notice that also removes or replaces the key.
                let mut updates = HashMap::new();
                for (row, version) in changed {
                    if !newer(&self.versions, row.key(), version) {
                        self.versions.insert(row.key().to_string(), version);
                        updates.insert(row.key().to_string(), Some(row));
                    }
                }
                for (key, version) in removed {
                    if !newer(&self.versions, &key, version) {
                        self.versions.remove(&key);
                        updates.insert(key, None);
                    }
                }
                // The ids are the whole list as of the notice: a held row they
                // leave out has left, unless it was observed after the notice.
                let mut changed = false;
                let has_ids = ids.is_some();
                if let Some(ids) = ids {
                    let ids: HashSet<String> = ids.into_iter().collect();
                    let versions = &self.versions;
                    let keep = |key: &String| ids.contains(key) || newer(versions, key, at.seq);
                    let before = self.rows.len();
                    self.rows.retain(|key, _| keep(key));
                    changed = self.rows.len() != before;
                    updates.retain(|key, _| keep(key));
                }
                for (key, row) in updates {
                    match row {
                        Some(row) if self.rows.get(&key) != Some(&row) => {
                            accept(self.rows.get(&key), &row);
                            self.rows.insert(key, row);
                            changed = true;
                        }
                        None => changed |= self.rows.remove(&key).is_some(),
                        Some(_) => {}
                    }
                }
                if has_ids {
                    self.versions.retain(|key, _| self.rows.contains_key(key));
                }
                changed
            }
        }
    }
}

/// What a watch notice asks of the app.
#[derive(Debug)]
pub enum Notice<T> {
    StartOver,
    Changes(Update<T>),
    /// A kind this app does not know, which it skips.
    Other(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNotice {
    kind: String,
    /// Where the notice's rows were observed. The fleet's notices carry it;
    /// a rooms notice's versions count in its cursor's feed instead.
    as_of: Option<Point>,
    cursor: Option<Point>,
    changed: Option<Vec<RawChanged>>,
    removed: Option<Vec<Value>>,
    ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct RawChanged {
    row: Value,
    version: u64,
}

/// A watch notice body. Rows are read with `row`, one at a time, and a
/// removal names its row by the field `key`; each row or removal this app
/// cannot read is reported as a line and skipped.
pub fn notice<T>(
    body: &[u8],
    key: &str,
    row: fn(Value) -> Result<T, String>,
) -> Result<(Notice<T>, Vec<String>), String> {
    let raw: RawNotice = serde_json::from_slice(body)
        .map_err(|error| format!("a notice this app cannot read: {error}"))?;
    match raw.kind.as_str() {
        "resync" => Ok((Notice::StartOver, Vec::new())),
        "changes" => {
            let at = raw.as_of.or(raw.cursor).ok_or(concat!(
                "a change notice without its point in ",
                crate::module_name!(PREFRONTAL),
                "'s feed"
            ))?;
            let mut unreadable = Vec::new();
            let mut changed = Vec::new();
            for entry in raw.changed.unwrap_or_default() {
                match row(entry.row) {
                    Ok(read) => changed.push((read, entry.version)),
                    Err(line) => unreadable.push(line),
                }
            }
            let mut removed = Vec::new();
            for entry in raw.removed.unwrap_or_default() {
                let id = entry.get(key).and_then(Value::as_str);
                match (id, entry.get("version").and_then(Value::as_u64)) {
                    (Some(id), Some(version)) => removed.push((id.to_string(), version)),
                    _ => unreadable.push(format!("a removal this app cannot read: {entry}")),
                }
            }
            Ok((
                Notice::Changes(Update::Changes {
                    at,
                    changed,
                    removed,
                    ids: raw.ids,
                }),
                unreadable,
            ))
        }
        other => Ok((Notice::Other(other.to_string()), Vec::new())),
    }
}

/// How a list is read and watched.
pub struct Source<T> {
    /// Names the list in the log.
    pub label: &'static str,
    /// What the person was trying to read.
    pub what: &'static str,
    pub watch: Op,
    pub read: Op,
    /// Reads a full read's reply body.
    pub full: fn(&[u8]) -> Result<Update<T>, String>,
    /// Reads one row, or says why it cannot.
    pub row: fn(Value) -> Result<T, String>,
    /// The field a removal names its row by.
    pub key: &'static str,
}

/// Follows `source`'s watch over `conn`, sending each update to `tx`, and
/// reading in full whenever the watch says to start over.
pub async fn follow<T: Send + 'static>(
    conn: Conn,
    source: Source<T>,
    tx: mpsc::UnboundedSender<Update<T>>,
) {
    follow_with(conn, source, tx, |update, _| Ok(update)).await;
}

type MapUpdate<T, U> = fn(Update<T>, Option<&[u8]>) -> Result<U, String>;

/// Follows a list whose rows and additional fields must arrive together.
/// The mapper also sees failures, which carry no reply bytes. `conn` is
/// this computer, or a paired one whose own list the app follows too.
pub async fn follow_with<T: Send + 'static, U: Send + 'static>(
    conn: Conn,
    source: Source<T>,
    tx: mpsc::UnboundedSender<U>,
    map: MapUpdate<T, U>,
) {
    use super::WatchFailure;

    let label = source.label;
    let describe = |error: &CallError| super::describe_core(error, source.what, true);
    let mut delay = Duration::from_secs(1);
    let mut last_failure: Option<String> = None;
    loop {
        let options = SubscribeOptions {
            event_buffer: 64,
            ..Default::default()
        };
        let outcome = match conn
            .watch(source.watch, &serde_json::json!({}), options)
            .await
        {
            Ok(mut watch) => {
                let mut outcome = Ok(());
                while let Some(bytes) = watch.next().await {
                    let update = match notice(&bytes, source.key, source.row) {
                        Ok((Notice::StartOver, _)) => {
                            match conn
                                .call(source.read, &serde_json::json!({}), full_read_options())
                                .await
                            {
                                Ok(bytes) => match (source.full)(&bytes) {
                                    Ok(update) => match map(update, Some(&bytes)) {
                                        Ok(update) => update,
                                        Err(reason) => {
                                            outcome = Err(WatchFailure::Failed(reason));
                                            break;
                                        }
                                    },
                                    Err(reason) => {
                                        outcome = Err(WatchFailure::Failed(reason));
                                        break;
                                    }
                                },
                                Err(error) => {
                                    outcome = Err(WatchFailure::Failed(describe(&error)));
                                    break;
                                }
                            }
                        }
                        Ok((Notice::Changes(update), unreadable)) => {
                            for line in unreadable {
                                log_line!("{label}: skipped {line}");
                            }
                            match map(update, Some(&bytes)) {
                                Ok(update) => update,
                                Err(reason) => {
                                    outcome = Err(WatchFailure::Failed(reason));
                                    break;
                                }
                            }
                        }
                        Ok((Notice::Other(kind), _)) => {
                            log_line!("{label}: skipped a notice of kind {kind}");
                            continue;
                        }
                        // A notice this app cannot read may have carried a
                        // change, so the watch starts over.
                        Err(reason) => {
                            outcome = Err(WatchFailure::Failed(reason));
                            break;
                        }
                    };
                    if last_failure.take().is_some() {
                        log_line!("{label}: following again");
                    }
                    delay = Duration::from_secs(1);
                    if tx.send(update).is_err() {
                        return;
                    }
                }
                match outcome {
                    Ok(()) => {
                        super::snapshot_end(watch.ended(), source.watch.module(), describe).await
                    }
                    failed => failed,
                }
            }
            Err(error) => Err(WatchFailure::of(source.watch.module(), &error, describe)),
        };
        if let Err(WatchFailure::Failed(reason)) = &outcome {
            // A failure that repeats with the same reason is logged once.
            if last_failure.as_ref() != Some(reason) {
                log_line!("{label}: {reason}");
                if let Ok(failed) = map(Update::Failed(reason.clone()), None)
                    && tx.send(failed).is_err()
                {
                    return;
                }
                last_failure = Some(reason.clone());
            }
        }
        if outcome.is_err() {
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(60));
        } else {
            // Prefrontal ended the watch, as when it restarts: open it again.
            tokio::time::sleep(super::REOPEN_AFTER).await;
        }
    }
}
