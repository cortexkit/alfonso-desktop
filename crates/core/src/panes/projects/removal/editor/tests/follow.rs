//! The status reads after the registry confirmed a removal, and the results
//! they make. Every removal here goes through the review the way the app
//! drives it: the recorded reviews of both services for Studio (serving)
//! and Workshop, the person's checks, the combined preview, one press and
//! the registry's receipt. The Chat Views counts and every status reply
//! are synthetic, in the shapes of the services' status recordings, for
//! this test's project and computers. Time is passed in; nothing reads a
//! clock and nothing is sent.

use super::{
    press::{RECEIPT, bytes, previewed, removed},
    *,
};
use crate::{
    panes::projects::removal::outcome::{
        Mark,
        words::{self, CLOSE_TIP, Heading, Summary},
    },
    wire::Op,
};

const MC: Owner = Owner::MagicContext;
const AC: Owner = Owner::AgentCoordination;
const CV: Owner = Owner::ChatViews;
const HERE: &str = "Studio · This computer";
const SHARED: &str = "all_computers";
const LOCAL: &str = "this_computer";
/// Chat Views' counts for the chats checked on a computer: 4 tool records
/// and 2 delivery records.
const TOOL_RECORDS: u64 = 4;
const DELIVERY_RECORDS: u64 = 2;

/// Chat Views' count of the records of the chats a read asks about, in the
/// shape of its recorded preview reply.
fn counted(read: &Read) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "computer": read.computer,
        "projectId": "notes",
        "reviewDigest": "e7".repeat(32),
        "groups": [
            {"group": "display", "chats": 1, "cards": TOOL_RECORDS, "outputs": 0,
                "outputBytes": 0, "notices": 0},
            {"group": "send_records", "chats": 1, "held": 0, "records": DELIVERY_RECORDS},
        ],
    }}))
    .unwrap()
}

/// The control the current draw shows for `group` on `computer`.
fn control(editor: &Editor, computer: &str, group: GroupId) -> Control {
    if group.owner() != CV {
        return Control::Group {
            computer: computer.into(),
            group,
        };
    }
    let Shown::Review {
        computers,
        sections,
        ..
    } = editor.draw(NOW).shown
    else {
        panic!("expected the review");
    };
    let label = &computers.iter().find(|c| c.id == computer).unwrap().label;
    let section = sections.iter().find(|s| &s.heading == label).unwrap();
    section
        .rows
        .iter()
        .find_map(|row| match row {
            Row::Records(Records::Counted { choices, .. }) => choices
                .iter()
                .find(|c| matches!(&c.control, Control::Records { group: g, .. } if *g == group))
                .map(|c| c.control.clone()),
            _ => None,
        })
        .expect("the record choice is offered")
}

/// Answers the Chat Views counts due now, and returns the preview read
/// once no count is outstanding.
fn preview_after_counts(editor: &mut Editor) -> Read {
    loop {
        let mut preview = None;
        let mut counting = false;
        for read in editor.reads() {
            if read.request.op().name() == "chats.removal_preview" {
                let reply = counted(&read);
                assert_eq!(
                    editor.answer(read.ticket, Ok(reply), NOW),
                    Answered::Accepted
                );
                counting = true;
            } else {
                preview = Some(read);
            }
        }
        if !counting {
            return preview.expect("the preview is due");
        }
    }
}

/// A removal of `picks`, confirmed by the registry. Chat Views groups need
/// the chats on their computer checked before them.
fn confirmed(picks: &[(&str, GroupId)]) -> Editor {
    confirmed_with(picks, |_| {})
}

/// Like [`confirmed`], with `in_flight` run on the editor after the press
/// sent the removal and before the registry's receipt comes back.
fn confirmed_with(picks: &[(&str, GroupId)], in_flight: impl FnOnce(&mut Editor)) -> Editor {
    let mut editor = reviewed();
    let mut preview = preview_after_counts(&mut editor);
    for &(computer, group) in picks {
        let press = Toggle {
            opening: OPENING,
            revision: editor.revision(),
            control: control(&editor, computer, group),
            checked: true,
        };
        assert_eq!(editor.toggle(press, NOW), Pressed::Changed);
        preview = preview_after_counts(&mut editor);
    }
    let reply = previewed(&preview.request);
    assert_eq!(
        editor.answer(preview.ticket, bytes(&reply), NOW),
        Answered::Accepted
    );
    let press = Confirm {
        opening: OPENING,
        revision: editor.revision(),
    };
    let write = editor.confirm(press, |_| true, NOW).unwrap();
    in_flight(&mut editor);
    assert_eq!(editor.complete(write.ticket, removed()), Completed::Removed);
    editor
}

fn owner(read: &Read) -> Owner {
    match read.request.op() {
        Op::McProjectRemovalStatus => MC,
        Op::CoreProjectRemovalStatus => AC,
        Op::OccipitalRemovalStatus => CV,
        other => panic!("not a status read: {other:?}"),
    }
}

/// The service and computer of each read, sorted.
fn targets(reads: &[Read]) -> Vec<(&'static str, String)> {
    let name = |owner| match owner {
        MC => "magic-context",
        AC => "prefrontal",
        CV => "chat-views",
    };
    let mut targets: Vec<_> = reads
        .iter()
        .map(|r| (name(owner(r)), r.computer.clone()))
        .collect();
    targets.sort();
    targets
}

/// A status reply from Magic Context or Agent Coordination that has the
/// removal's receipt.
fn known(computer: &str, groups: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "computer": computer, "groups": groups, "receipt": "known", "removal_id": RECEIPT,
    }}))
    .unwrap()
}

fn no_receipt(computer: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "computer": computer, "groups": [], "receipt": "none", "removal_id": RECEIPT,
    }}))
    .unwrap()
}

fn verdict(group: &str, status: &str) -> Value {
    json!({"group": group, "scope": LOCAL, "status": status})
}

fn done(group: &str, deleted: u64, kept_changed: u64) -> Value {
    json!({"group": group, "scope": LOCAL, "status": "done",
        "deleted": deleted, "kept_changed": kept_changed})
}

/// The shared memories' issuer: `[deleted, kept_changed, tombstones_sent,
/// not_sent]`, where tombstones are the deletion records it sends to the
/// other computers. "pending" with counts is still sending.
fn issuer(status: &str, counts: [u64; 4]) -> Value {
    let [deleted, kept_changed, tombstones_sent, not_sent] = counts;
    json!({"group": "memories_shared", "scope": SHARED, "status": status,
        "deleted": deleted, "kept_changed": kept_changed,
        "tombstones_sent": tombstones_sent, "not_sent": not_sent})
}

fn received(deleted: u64, kept_changed: u64) -> Value {
    json!({"group": "memories_shared", "scope": SHARED, "status": "received",
        "deleted": deleted, "kept_changed": kept_changed})
}

/// Chat Views' status with only tool records checked:
/// `[deleted, already_gone, changed, kept]` of the tool records, under the
/// group state `state`. The unchecked delivery records stay.
fn tool_records(state: &str, counts: [u64; 4]) -> Vec<u8> {
    let [deleted, gone, changed, kept] = counts;
    let waiting = state == "waiting";
    // While anything waits, every later group waits too, with no counts.
    let delivery = if waiting {
        json!({"group": "send_records", "state": "waiting", "selected": false,
            "deleted": 0, "alreadyGone": 0, "changed": 0, "kept": 0})
    } else {
        json!({"group": "send_records", "state": "none_removed", "selected": false,
            "deleted": 0, "alreadyGone": 0, "changed": 0, "kept": DELIVERY_RECORDS})
    };
    serde_json::to_vec(&json!({"result": {
        "removalId": RECEIPT,
        "state": if waiting { "waiting" } else { "done" },
        "groups": [
            {"group": "display", "state": state, "selected": true, "deleted": deleted,
                "alreadyGone": gone, "changed": changed, "kept": kept},
            delivery,
        ],
    }}))
    .unwrap()
}

fn results(editor: &Editor) -> Results {
    match editor.draw(NOW).shown {
        Shown::Removed(results) => results,
        other => panic!("expected the results, got {other:?}"),
    }
}

/// Each section's heading, with each group's label, mark and status line.
type Lines = Vec<(String, Vec<(&'static str, Mark, String)>)>;

fn lines(editor: &Editor) -> Lines {
    results(editor)
        .sections
        .iter()
        .map(|s| {
            let entries = s
                .entries
                .iter()
                .map(|e| (e.name.label, e.mark, words::status(e)))
                .collect();
            (s.heading.clone(), entries)
        })
        .collect()
}

fn section(
    heading: &str,
    entries: &[(&'static str, Mark, &str)],
) -> (String, Vec<(&'static str, Mark, String)>) {
    (
        heading.into(),
        entries
            .iter()
            .map(|&(label, mark, line)| (label, mark, line.to_owned()))
            .collect(),
    )
}

fn plain(heading: &str, working: bool) -> Summary {
    Summary {
        heading: Heading::Plain(heading.into()),
        tip: working.then_some(CLOSE_TIP),
    }
}

/// A confirmed removal followed through its status reads, with the time
/// and the reads handed out so far.
struct Run {
    editor: Editor,
    reads: Vec<Read>,
    now: u64,
}

impl Run {
    fn new(picks: &[(&str, GroupId)]) -> Self {
        let mut editor = confirmed(picks);
        let reads = editor.reads();
        Self {
            editor,
            reads,
            now: NOW,
        }
    }

    /// Takes the read out for `owner` on `computer`.
    fn take(&mut self, owner: Owner, computer: &str) -> Read {
        let at = self
            .reads
            .iter()
            .position(|r| self::owner(r) == owner && r.computer == computer)
            .expect("a read is out for this service and computer");
        self.reads.swap_remove(at)
    }

    /// Answers the read out for `owner` on `computer` with `result`.
    fn answer(
        &mut self,
        owner: Owner,
        computer: &str,
        result: Result<Vec<u8>, CallError>,
    ) -> Answered {
        let read = self.take(owner, computer);
        self.editor.answer(read.ticket, result, self.now)
    }

    fn reply(&mut self, owner: Owner, computer: &str, body: Vec<u8>) {
        assert_eq!(self.answer(owner, computer, Ok(body)), Answered::Accepted);
    }

    /// The read failed: no answer came.
    fn fail(&mut self, owner: Owner, computer: &str) {
        let lost = Err(CallError::NotSent("lost".into()));
        assert_eq!(self.answer(owner, computer, lost), Answered::Accepted);
    }

    /// Lets one interval pass and collects the reads that fall due.
    fn wait(&mut self) -> Vec<(&'static str, String)> {
        self.now += INTERVAL_MS;
        self.editor.tick(self.now);
        let due = self.editor.reads();
        let shown = targets(&due);
        self.reads.extend(due);
        shown
    }
}

mod reads;
mod replays;
