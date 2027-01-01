//! Replays pinned Chat Views answers, keeping the identity of each window row
//! separate from its current place in the scrolling list.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use alfonso_chat::list::shared::Answer;
use alfonso_chat::list::thing::entry_of;

use super::listed::{Played, Plays, fault};
use super::*;

const FRAMES: usize = 4;
const NON_ROW_SETS: &[(&str, &str)] = &[(
    "chat-list-restoring-v1",
    "Only requests and refusals of reads and sends; the module returned no list or entries.",
)];

/// The message gains the reason it could not send and the choices for what
/// to do next, in the same row that previously said it was waiting.
const REFUSALS: &[&str] = &[
    "first_known_reset.json",
    "multiple_accounts_no_time.json",
    "no_snapshot.json",
    "one_account_no_time.json",
];

/// The producer records these states as separate reads. Only the named entry
/// advances, since the reads themselves have reused revisions.
const SNAPSHOT_PAIRS: &[(&str, &str, &str, &str)] = &[
    (
        "chat-list-account-wait-v1",
        "limit.json",
        "delivered.json",
        "c-1",
    ),
    (
        "chat-list-account-wait-v1",
        "sign-in.json",
        "delivered.json",
        "c-1",
    ),
    (
        "chat-list-asleep-v1",
        "an-hour-later.json",
        "awake.json",
        "c-1",
    ),
    (
        "chat-list-model-change-v1",
        "waiting.json",
        "failed.json",
        "chat",
    ),
    (
        "chat-list-pool-reset-v2",
        "first_known_reset.json.waiting",
        "first_known_reset.json.ended",
        "c-1",
    ),
    (
        "chat-list-pool-reset-v2",
        "multiple_accounts_no_time.json.waiting",
        "multiple_accounts_no_time.json.ended",
        "c-1",
    ),
    (
        "chat-list-pool-reset-v2",
        "one_account_no_time.json.waiting",
        "one_account_no_time.json.ended",
        "c-1",
    ),
    (
        "chat-list-pool-reset-v2",
        "no_snapshot.json.waiting",
        "no_snapshot.json.ended",
        "c-1",
    ),
    (
        "chat-list-spending-unsettled-v1",
        "queued.json",
        "stored.json",
        "c-1",
    ),
    (
        "chat-list-spending-unsettled-v1",
        "queued.json",
        "unsent.json",
        "c-1",
    ),
    (
        "chat-list-vault-wait-v1",
        "vault-wait.json.waiting",
        "vault-wait.json.refused",
        "c-first",
    ),
];

struct Recorded {
    name: String,
    file: String,
    value: Value,
    grows: Option<&'static str>,
}

impl Recorded {
    fn entries(&self) -> impl Iterator<Item = &Value> {
        self.value["entries"].as_array().into_iter().flatten()
    }
}

fn awaits_record(entry: &Value) -> bool {
    entry["awaitsRecord"] == true || entry["content"]["awaitsRecord"] == true
}

fn walk(file: &str, name: String, value: &Value, out: &mut Vec<Recorded>) {
    let answer = |value| Recorded {
        name: name.clone(),
        file: file.into(),
        value,
        grows: None,
    };
    if value["asOf"].is_number()
        && (value["entries"].is_array()
            || value["after"].is_number()
            || value["stretches"].is_array())
    {
        out.push(answer(value.clone()));
    } else if value["id"].is_string() && value["kind"].is_string() && value["rev"].is_number() {
        out.push(answer(opening(value.clone(), value["rev"].clone())));
    } else if value["lastRun"].is_object() || value["activity"].is_object() {
        out.push(answer(opening(
            json!({
                "id": "chat", "kind": "chat", "place": "~~", "rev": 1,
                "content": value,
            }),
            1.into(),
        )));
    } else if let Some(items) = value.as_array() {
        for (i, one) in items.iter().enumerate() {
            walk(file, format!("{name}[{i}]"), one, out);
        }
    } else if let Some(members) = value.as_object() {
        for (key, one) in members {
            // These describe inputs or the expected final screen, not answers.
            if !matches!(key.as_str(), "screen" | "params" | "detail") {
                walk(file, format!("{name}.{key}"), one, out);
            }
        }
    }
}

fn opening(entry: Value, rev: Value) -> Value {
    json!({"log": "example", "atMs": entry["atMs"].as_i64().unwrap_or(0),
        "asOf": rev, "view": "full", "stretches": [{}], "entries": [entry]})
}

fn files(path: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

/// A notice follows the answer with its cursor, not the file whose name sorts
/// just before it. A file can contain both a first watch and a reopened one.
fn predecessor(frames: &[Recorded], at: usize) -> Option<usize> {
    let next = &frames[at];
    let after = next.value["after"].as_u64();
    let before = next.value["stretches"][0]["before"].as_str();
    if after.is_none() && before.is_none() {
        return None;
    }
    let same = |other: &Recorded| {
        other.value["log"] == next.value["log"]
            && other.value["view"] == next.value["view"]
            && if let Some(after) = after {
                other.value["asOf"].as_u64() == Some(after)
            } else {
                other.file == next.file && other.value["stretches"][0]["from"].as_str() == before
            }
    };
    let matching = frames
        .iter()
        .enumerate()
        .filter(|(i, other)| *i != at && same(other));
    let local: Vec<_> = matching
        .clone()
        .filter(|(_, other)| other.file == next.file)
        .collect();
    if local.len() == 1 {
        return Some(local[0].0);
    }
    let found: Vec<_> = matching.collect();
    if found.len() == 1 {
        return Some(found[0].0);
    }
    // The two devices had the same cursor. Each received the next notice on
    // its own watch.
    if next.name.starts_with("chat-list-stopped-v2/stopped.json.") {
        let watch = if next.name.ends_with(".goesOn[0]") {
            ".stopped[0]"
        } else {
            ".secondDeviceOpened[0]"
        };
        if let Some((at, _)) = local.iter().find(|(_, other)| other.name.ends_with(watch)) {
            return Some(*at);
        }
    }
    // Both openings are pinned in the retry example. The notice follows the
    // live opening; the other is a copy shown before the watch answers.
    if next.name == "chat-list-retry-unsent-v3/changed.json" {
        return found
            .iter()
            .find(|(_, other)| other.file == "opening.json")
            .map(|(i, _)| *i);
    }
    // A standalone jump to an older page has no adjacent page in the recording.
    if after.is_none() && found.is_empty() {
        return None;
    }
    panic!(
        "{} has no unique previous answer at {after:?} / {before:?}",
        next.name
    );
}

struct Drawn {
    names: Vec<String>,
    mounted: Vec<(String, f32, f32)>,
    viewport: Option<[f32; 4]>,
}

impl Drawn {
    fn of(played: &Played, what: &str, faults: &mut BTreeSet<String>) -> Self {
        let rt = &played.rt;
        let names: Vec<_> = rt
            .state
            .chat_reader(crate::state::FIRST, 2, &played.agent)
            .into_iter()
            .flat_map(|chat| chat.row_names())
            .filter(|key| !FOOT.contains(key))
            .map(str::to_owned)
            .collect();
        let mut mounted = Vec::new();
        let list = list_of(rt);
        if let Some(list) = &list {
            let prefix = format!("{}/", list.path);
            let mut once = HashSet::new();
            for el in rt
                .elements()
                .into_iter()
                .filter(|el| !el.exiting || el.opacity > 0.)
            {
                let Some(path) = el.path.strip_prefix(&prefix) else {
                    continue;
                };
                let Some(key) = el.key.as_deref() else {
                    continue;
                };
                if path.contains('/') || FOOT.contains(&key) {
                    continue;
                }
                if !once.insert(key.to_owned()) {
                    faults.insert(format!("{what}: {key} drawn twice"));
                }
                if !el.exiting {
                    mounted.push((key.to_owned(), el.rect[1], el.rect[3]));
                }
            }
        }
        let positions: Vec<_> = mounted
            .iter()
            .filter_map(|(key, ..)| names.iter().position(|name| name == key))
            .collect();
        if positions.len() != mounted.len() || !positions.windows(2).all(|pair| pair[0] < pair[1]) {
            faults.insert(format!(
                "{what}: missing or out-of-order mounted rows: {mounted:?}"
            ));
        }
        Self {
            names,
            mounted,
            viewport: list.map(|list| list.rect),
        }
    }

    fn previous(&self, key: &str) -> Option<&(String, f32, f32)> {
        self.neighbor(key, -1)
    }

    fn neighbor(&self, key: &str, step: isize) -> Option<&(String, f32, f32)> {
        let index = self
            .names
            .iter()
            .position(|name| name == key)?
            .checked_add_signed(step)?;
        let name = self.names.get(index)?;
        self.mounted.iter().find(|row| &row.0 == name)
    }

    fn left_sight(&self, now: &Self, key: &str, y: f32, height: f32) -> bool {
        let Some([_, top, _, h]) = now.viewport else {
            return false;
        };
        for step in [-1, 1] {
            let Some((neighbor, old, old_height)) = self.neighbor(key, step) else {
                continue;
            };
            if let Some((_, new, new_height)) =
                now.neighbor(key, step).filter(|row| row.0 == *neighbor)
            {
                let expected = y + new - old
                    + if step < 0 {
                        new_height - old_height
                    } else {
                        0.
                    };
                return expected >= top + h - 2. || expected + height <= top + 2.;
            }
        }
        if let Some(at) = now.names.iter().position(|name| name == key)
            && now
                .mounted
                .iter()
                .any(|(name, ..)| now.names[..at].contains(name))
            && now
                .mounted
                .iter()
                .any(|(name, ..)| now.names[at + 1..].contains(name))
        {
            return false;
        }
        // A whole slice of the virtual list may have left the viewport.
        true
    }

    fn compare(
        &self,
        now: &Self,
        frame: &Recorded,
        must_hold: &HashSet<String>,
        faults: &mut BTreeSet<String>,
    ) {
        let what = &frame.name;
        let record_came = frame.entries().any(|entry| {
            entry["id"]
                .as_str()
                .is_some_and(|id| must_hold.contains(id))
                && !awaits_record(entry)
        });
        let removed = |key: &str| {
            // A stopped reply has a different presentation key, but it is
            // still the entry explicitly withdrawn by the next notice.
            let id = entry_of(key.strip_suffix(":stopped").unwrap_or(key));
            frame
                .entries()
                .any(|entry| entry["id"].as_str() == Some(id) && entry["state"] == "withdrawn")
        };
        for key in &self.names {
            if !now.names.contains(key) && !removed(key) {
                faults.insert(format!("{what}: {key} vanished"));
            }
        }
        let kept_before: Vec<_> = self
            .names
            .iter()
            .filter(|key| now.names.contains(key))
            .collect();
        let kept_now: Vec<_> = now
            .names
            .iter()
            .filter(|key| self.names.contains(key))
            .collect();
        if kept_before != kept_now {
            faults.insert(format!(
                "{what}: rows reordered: {kept_before:?} -> {kept_now:?}"
            ));
        }
        for (key, y, height) in &self.mounted {
            let Some((_, top, tall)) = now.mounted.iter().find(|row| row.0 == *key) else {
                if now.names.contains(key) && !self.left_sight(now, key, *y, *height) {
                    faults.insert(format!("{what}: {key} unmounted inside the viewport"));
                }
                continue;
            };
            if frame.grows.is_none()
                && !record_came
                && !must_hold.contains(entry_of(key))
                && (self.names.last() == Some(key) || now.names.last() == Some(key))
            {
                continue;
            }
            if (tall - height).abs() >= 2. && frame.grows != Some(entry_of(key)) {
                faults.insert(format!("{what}: {key} height {height:.0} -> {tall:.0}"));
            }
            let neighbors = self.previous(key).zip(now.previous(key));
            if let Some(((prev, py, ph), (next, ny, nh))) = neighbors
                && prev == next
                && ((y - py - ph) - (top - ny - nh)).abs() >= 2.
            {
                faults.insert(format!("{what}: {key} moved against {prev}"));
            }
        }
    }

    fn refusal(
        &self,
        now: &Self,
        frame: &Recorded,
        id: &str,
        faults: &mut BTreeSet<String>,
    ) -> bool {
        let what = &frame.name;
        if self.names != now.names {
            faults.insert(format!(
                "{what}: a refusal changed the list, not just its message"
            ));
        }
        let Some((at, (name, y, h))) = self
            .mounted
            .iter()
            .enumerate()
            .find(|(_, (name, ..))| entry_of(name) == id)
        else {
            faults.insert(format!("{what}: the waiting message was not drawn"));
            return false;
        };
        let Some((_, top, tall)) = now.mounted.iter().find(|row| row.0 == *name) else {
            faults.insert(format!("{what}: the refused message was not drawn"));
            return false;
        };
        let added = tall - h;
        let shift = top - y;
        if added < -1. || (shift.abs() >= 2. && (shift + added).abs() >= 2.) {
            faults.insert(format!(
                "{what}: the message shifted {shift:.0} points after adding {added:.0}"
            ));
        }
        for (i, (key, y, _)) in self.mounted.iter().enumerate() {
            if let Some((_, top, _)) = now.mounted.iter().find(|row| row.0 == *key)
                && (top - y - shift - if i > at { added } else { 0. }).abs() >= 2.
            {
                faults.insert(format!("{what}: {key} moved independently of the refusal"));
            }
        }
        added >= 2.
    }
}

fn play(frames: &[Recorded], path: &[usize], faults: &mut BTreeSet<String>) {
    if let Some(reason) = fault(|| play_frames(frames, path, faults)) {
        faults.insert(format!("{}: {reason}", frames[path[0]].name));
    }
}

fn play_frames(frames: &[Recorded], path: &[usize], faults: &mut BTreeSet<String>) {
    let (first, rest) = path.split_first().unwrap();
    let start = &frames[*first];
    let answer = |frame: &Recorded| -> Answer {
        let mut value = frame.value.clone();
        if value["log"].is_null() {
            value["log"] = "sample".into();
        }
        if value["view"].is_null() {
            value["view"] = "full".into();
        }
        serde_json::from_value(value).unwrap_or_else(|e| panic!("{}: {e}", frame.name))
    };
    let level = if start.value["view"] == "simple" {
        Level::Conversation
    } else {
        Level::Everything
    };
    let mut initial = answer(start);
    if start.value["stretches"].is_null() || start.value["stretches"][0]["before"].is_string() {
        // These examples are a standalone entry or page, not an opening watch.
        initial.stretches = serde_json::from_value(json!([{}])).unwrap();
    }
    let mut played = Played::sized(&initial, level, (1280., 960.));
    // Measure the row's layout, not the height of its entrance animation.
    // The glide has its own tests; the live words still reveal here.
    crate::chat::pane::ARRIVALS_GLIDE.set(false);
    let mut drawn = Drawn::of(&played, &start.name, faults);
    // A pending notice needs its own row even if it rode a tool result.
    if let Some(entry) = start.entries().find(|entry| awaits_record(entry))
        && start.entries().count() == 1
    {
        let id = entry["id"].as_str().unwrap();
        if !drawn.mounted.iter().any(|(key, ..)| entry_of(key) == id) {
            faults.insert(format!("{}: pending notice {id} had no row", start.name));
        }
    }
    let mut awaiting = HashSet::new();
    for (frame, send) in
        std::iter::once((start, false)).chain(rest.iter().map(|at| (&frames[*at], true)))
    {
        if send {
            played.hears(&answer(frame));
        }
        let mut grew = false;
        for _ in 0..FRAMES {
            tick(&mut played.rt);
            let next = Drawn::of(&played, &frame.name, faults);
            drawn.compare(&next, frame, &awaiting, faults);
            if let Some(id) = frame.grows
                && drawn.refusal(&next, frame, id, faults)
            {
                if grew {
                    faults.insert(format!("{}: the refused message grew twice", frame.name));
                }
                grew = true;
            }
            drawn = next;
        }
        for entry in frame.entries() {
            if let Some(id) = entry["id"].as_str() {
                if awaits_record(entry) {
                    awaiting.insert(id.to_owned());
                } else {
                    awaiting.remove(id);
                }
            }
        }
    }
}

fn play_pairs(set: &str, frames: &[Recorded], faults: &mut BTreeSet<String>) {
    for &(_, from, to, id) in SNAPSHOT_PAIRS.iter().filter(|(name, ..)| *name == set) {
        let find = |name| {
            frames
                .iter()
                .find(|frame| frame.name == format!("{set}/{name}"))
                .unwrap_or_else(|| panic!("{set}/{name}: named snapshot no longer pinned"))
        };
        let from = find(from);
        let to = find(to);
        let changed = to
            .entries()
            .find(|entry| entry["id"] == id)
            .unwrap_or_else(|| panic!("{}: missing {id}", to.name));
        play_pair(from, to, changed, faults);
    }
    if set == "chat-list-awaits-record-v1" {
        // The same notice first waits for its record and then has it. Do not
        // waive geometry for that transition, even at the end of the chat.
        let snapshots = || frames.iter().filter(|frame| frame.value["after"].is_null());
        for waiting in snapshots() {
            for entry in waiting.entries().filter(|entry| awaits_record(entry)) {
                for completed in snapshots() {
                    for changed in completed.entries().filter(|next| {
                        next["id"] == entry["id"]
                            && next["kind"] == entry["kind"]
                            && !awaits_record(next)
                    }) {
                        play_pair(waiting, completed, changed, faults);
                    }
                }
            }
        }
    }
}

fn play_pair(from: &Recorded, to: &Recorded, changed: &Value, faults: &mut BTreeSet<String>) {
    let id = &changed["id"];
    let before = from
        .entries()
        .find(|entry| &entry["id"] == id)
        .unwrap_or_else(|| panic!("{}: missing {id}", from.name));
    assert_ne!(before, changed, "{}: {id} did not change", to.name);
    let grows = (id == "c-1"
        && before["state"] == "waiting"
        && changed["state"] == "refused"
        && REFUSALS.iter().any(|file| {
            from.name == format!("chat-list-pool-reset-v2/{file}.waiting")
                && to.name == format!("chat-list-pool-reset-v2/{file}.ended")
        }))
    .then_some("c-1");
    let mut changed = changed.clone();
    let after = from.value["asOf"].as_u64().unwrap();
    changed["rev"] = (after + 1).into();
    let notice = Recorded {
        name: format!("{} -> {} ({id})", from.name, to.name),
        file: to.file.clone(),
        value: json!({"log": from.value["log"], "view": from.value["view"],
            "after": after, "asOf": after + 1, "atMs": to.value["atMs"], "entries": [changed]}),
        grows,
    };
    let opening = Recorded {
        name: from.name.clone(),
        file: from.file.clone(),
        value: from.value.clone(),
        grows: None,
    };
    play(&[opening, notice], &[0, 1], faults);
}

#[test]
fn a_call_getting_its_input_keeps_the_row_it_has_drawn() {
    let writing = json!({
        "id": "m3#0", "message": "m3", "part": "0", "turn": "turn",
        "kind": "call", "place": "0000000003.00000", "rev": 1, "state": "writing",
        "content": {"tool": "bash", "callKey": "example"},
    });
    let initial = serde_json::from_value(opening(writing.clone(), 1.into())).unwrap();
    let mut played = Played::sized(&initial, Level::Everything, (1280., 960.));
    crate::chat::pane::ARRIVALS_GLIDE.set(false);
    let wait_for = |played: &mut Played, label| {
        for _ in 0..60 {
            if played.in_sight().iter().any(|(_, words, _)| words == label) {
                return;
            }
            tick(&mut played.rt);
        }
        panic!("the call did not show {label}");
    };
    let mut faults = BTreeSet::new();
    wait_for(&mut played, "Command…");
    let before = Drawn::of(&played, "before input", &mut faults);

    let mut written = writing;
    written["rev"] = 2.into();
    written["state"] = "running".into();
    written["content"]["input"] =
        json!({"command": "echo Ready", "description": "Check readiness"});
    let notice = json!({"log": "example", "view": "full", "after": 1, "asOf": 2,
        "atMs": 0, "entries": [written]});
    played.hears(&serde_json::from_value(notice).unwrap());
    wait_for(&mut played, "Check readiness");
    let after = Drawn::of(&played, "with input", &mut faults);
    assert_eq!(before.names, after.names);
    assert_eq!(before.mounted, after.mounted);
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn a_long_notice_getting_its_record_keeps_the_row_it_has_drawn() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/chat-list-awaits-record-v1/awaits-record.json"
    ))
    .unwrap();
    let long = "Check every page of the returned record and report how it stands. ".repeat(12);
    let mut waiting = sample["notices"][1].clone();
    waiting["content"]["text"] = long.clone().into();
    let mut complete = sample["withTheirRecords"][1].clone();
    complete["content"]["text"] = long.clone().into();
    complete["content"]["noticeRecord"]["data"]["description"] = long.into();
    let snapshot = |name: &str, entry: Value| Recorded {
        name: name.into(),
        file: "awaits-record.json".into(),
        value: opening(entry, 2.into()),
        grows: None,
    };
    let mut faults = BTreeSet::new();
    play_pair(
        &snapshot("pending long notice", waiting),
        &snapshot("record of the long notice", complete.clone()),
        &complete,
        &mut faults,
    );
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn every_pinned_chat_keeps_the_rows_it_has_drawn() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let mut faults = BTreeSet::new();
    let mut sets = 0;
    for folder in files(&root).into_iter().filter(|path| path.is_dir()) {
        let name = folder.file_name().unwrap().to_str().unwrap();
        if !name.starts_with("chat-list-") {
            continue;
        }
        sets += 1;
        let mut frames = Vec::new();
        for file in files(&folder)
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        {
            let label = file.file_name().unwrap().to_str().unwrap();
            let value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            walk(label, format!("{name}/{label}"), &value, &mut frames);
        }
        let non_rows = NON_ROW_SETS.iter().find(|(set, _)| *set == name);
        assert_eq!(
            frames.is_empty(),
            non_rows.is_some(),
            "{name}: expected at least one answer or entry, or a named reason there is none"
        );
        let previous: Vec<_> = (0..frames.len())
            .map(|at| predecessor(&frames, at))
            .collect();
        let mut covered = HashSet::new();
        for at in (0..frames.len()).filter(|at| !previous.contains(&Some(*at))) {
            let mut path = vec![at];
            let mut at = at;
            while let Some(before) = previous[at] {
                assert!(
                    !path.contains(&before),
                    "{}: answer order loops",
                    frames[at].name
                );
                path.push(before);
                at = before;
            }
            path.reverse();
            covered.extend(path.iter().copied());
            play(&frames, &path, &mut faults);
        }
        assert_eq!(
            covered.len(),
            frames.len(),
            "{name}: some recorded frames have no opening"
        );
        play_pairs(name, &frames, &mut faults);
    }
    assert!(sets > 0, "no pinned Chat Views samples found");
    assert!(
        faults.is_empty(),
        "{} disagreements:\n{}",
        faults.len(),
        faults.into_iter().collect::<Vec<_>>().join("\n")
    );
}
