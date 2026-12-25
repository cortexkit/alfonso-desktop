use super::*;

const A: &str = "row-a";
const B: &str = "row-b";

/// A row that names the chat `chat`.
fn row_of(id: &str, chat: &str) -> Value {
    let mut row = row(COMPUTER, "P", id);
    row["session"] = json!(chat);
    row
}

fn with(mut row: Value, field: &str, value: &str) -> Value {
    row[field] = json!(value);
    row
}

fn chat(row: &Value) -> QuickChatKey {
    QuickChatKey::of_row(&decoded(row))
}

fn decoded(row: &Value) -> Row {
    serde_json::from_value(row.clone()).unwrap()
}

/// Deliver `rows` as a page that leaves another one to read.
fn partial(s: &mut Sessions, ticket: &PageTicket, rows: &[Value], next: &str) {
    let body = json!({"result": {"sessions": rows, "next_cursor": next}});
    let report = reply(s, ticket, &body).unwrap();
    assert!(report.rejected.is_empty() && report.dropped.is_empty());
}

fn receipt(s: &mut Sessions, owner: &OwnerKey, row: &Value) {
    let issued = s.issue();
    s.observe_open(owner, issued, decoded(row)).unwrap();
}

/// One owner with its first baseline, no page read yet.
struct Rig {
    s: Sessions,
    owner: OwnerKey,
    consumer: ConsumerId,
    watch: WatchId,
    version: u64,
}

impl Rig {
    fn new() -> Self {
        let (s, owner, consumer, watch) = start(None);
        Self {
            s,
            owner,
            consumer,
            watch,
            version: 0,
        }
    }

    /// A rig whose first page listed `rows`.
    fn listing(rows: impl IntoIterator<Item = Value>) -> Self {
        let mut rig = Self::new();
        rig.end_page(rows);
        rig
    }

    fn proves(&self, id: &str, chat: &QuickChatKey) -> bool {
        self.s.proves(&key(&self.owner, id), chat)
    }

    fn live(&self, id: &str) -> bool {
        self.s.row(&key(&self.owner, id)).is_some()
    }

    fn notice(&mut self, mut body: Value) {
        self.version += 1;
        body["version"] = json!(self.version);
        notice(&mut self.s, &self.watch, body);
    }

    fn take(&mut self) -> PageTicket {
        take(&mut self.s, &self.owner, None).0
    }

    /// Answer the waiting page with a clean, complete list.
    fn end_page(&mut self, rows: impl IntoIterator<Item = Value>) -> PageReport {
        let ticket = self.take();
        end(&mut self.s, &ticket, rows)
    }

    /// Have the watch ask for the list again, then answer it.
    fn relist(&mut self, rows: impl IntoIterator<Item = Value>) -> PageReport {
        self.notice(json!({"changed": []}));
        self.end_page(rows)
    }

    fn new_watch(&mut self) {
        self.watch = subscribe(&mut self.s, &self.owner);
    }

    fn baseline(&mut self) {
        self.version = 0;
        baseline(&mut self.s, &self.watch, 0);
    }
}

fn changed_evidence(report: &PageReport, id: &str) {
    assert_eq!(
        report.rejected,
        [RejectedRow {
            id: id.into(),
            reason: RowRejection::ChangedEvidence
        }]
    );
}

#[test]
fn a_row_kept_from_an_earlier_watch_is_proved_only_by_a_page_of_the_current_one() {
    let a = row_of(A, "chat-a");
    let chat = chat(&a);
    let mut rig = Rig::listing([a.clone()]);
    assert!(rig.proves(A, &chat));

    rig.s.watch_ended(&rig.watch);
    assert!(!rig.proves(A, &chat));
    rig.new_watch();
    assert!(!rig.proves(A, &chat));
    rig.baseline();
    assert!(!rig.proves(A, &chat));
    rig.notice(json!({"changed": [A]}));
    assert!(!rig.proves(A, &chat));
    assert!(rig.live(A));

    let page = rig.take();
    assert!(!rig.proves(A, &chat));
    partial(&mut rig.s, &page, &[a], "next");
    assert!(rig.proves(A, &chat));
}

#[test]
fn a_new_link_and_a_released_watch_start_without_proof() {
    let a = row_of(A, "chat-a");
    let chat = chat(&a);
    let mut rig = Rig::listing([a.clone()]);
    rig.s.link_lost(&rig.owner, generation(1));
    assert!(!rig.proves(A, &chat));
    rig.s.connect(&rig.owner, generation(2));
    assert!(!rig.proves(A, &chat));
    rig.new_watch();
    rig.baseline();
    assert!(!rig.proves(A, &chat));
    rig.end_page([a]);
    assert!(rig.proves(A, &chat));

    // A new link that replaces one never reported lost.
    rig.s.connect(&rig.owner, generation(3));
    assert!(!rig.proves(A, &chat));

    let mut rig = Rig::listing([row_of(A, "chat-a")]);
    rig.s.release(rig.consumer);
    assert!(rig.live(A));
    assert!(!rig.proves(A, &chat));
}

#[test]
fn an_open_receipt_is_no_proof_and_the_page_its_notice_asks_for_is() {
    let a = row_of(A, "chat-a");
    let chat = chat(&a);
    let mut rig = Rig::listing([]);
    receipt(&mut rig.s, &rig.owner, &a);
    assert!(rig.live(A));
    assert!(!rig.proves(A, &chat));
    rig.notice(json!({"changed": [A]}));
    assert!(!rig.proves(A, &chat));
    rig.end_page([a.clone()]);
    assert!(rig.proves(A, &chat));
    // Hearing the same receipt again is not a reason to doubt the page.
    receipt(&mut rig.s, &rig.owner, &a);
    assert!(rig.proves(A, &chat));
}

#[test]
fn a_page_read_for_check_again_proves_the_rows_it_lists() {
    let a = row_of(A, "chat-a");
    let mut rig = Rig::listing([]);
    receipt(&mut rig.s, &rig.owner, &a);
    let draft = OpenDraftId::new(1);
    assert!(
        rig.s
            .hold_check(&rig.owner, draft, Some("P".into()), "another-key".into())
    );
    let offer = demand(&rig.s, &rig.owner, Some("P"));
    assert_eq!(offer.purpose(), ListPurpose::CheckAgain(draft));
    let (page, _) = rig.s.take_list(&offer).unwrap();
    assert!(!rig.proves(A, &chat(&a)));
    end(&mut rig.s, &page, [a.clone()]);
    assert!(rig.proves(A, &chat(&a)));
}

#[test]
fn a_contradicting_page_withdraws_proof_until_a_later_page_accepts_the_row() {
    let a = row_of(A, "chat-a");
    let chat = chat(&a);
    let mut rig = Rig::listing([a.clone()]);

    let report = rig.relist([with(a.clone(), "folder", "/Other")]);
    changed_evidence(&report, A);
    assert!(rig.live(A));
    assert!(!rig.proves(A, &chat));
    rig.notice(json!({"changed": [A]}));
    assert!(!rig.proves(A, &chat));
    rig.end_page([a.clone()]);
    assert!(rig.proves(A, &chat));

    // Two scopes read at once, and the page asked for last contradicts the
    // row. The older page arrives after it but knows nothing newer.
    rig.notice(json!({"changed": []}));
    let older = rig.take();
    rig.s.acquire(&rig.owner, Some("P".into()));
    let (newer, _) = take(&mut rig.s, &rig.owner, Some("P"));
    let report = end(&mut rig.s, &newer, [with(a.clone(), "folder", "/Other")]);
    changed_evidence(&report, A);
    assert!(!rig.proves(A, &chat));
    assert!(end(&mut rig.s, &older, [a.clone()]).rejected.is_empty());
    assert!(!rig.proves(A, &chat));
    rig.relist([a]);
    assert!(rig.proves(A, &chat));
}

#[test]
fn two_live_rows_naming_one_chat_prove_neither_until_a_page_after_one_is_retired() {
    let (a, b) = (row_of(A, "shared"), row_of(B, "shared"));
    let chat = chat(&a);
    let mut rig = Rig::listing([a.clone()]);
    assert!(rig.proves(A, &chat));

    rig.relist([a.clone(), b.clone()]);
    assert!(!rig.proves(A, &chat));
    assert!(!rig.proves(B, &chat));

    // A rejected duplicate is still live, so it still disputes the chat.
    let report = rig.relist([a.clone(), with(b, "folder", "/Other")]);
    changed_evidence(&report, B);
    assert!(rig.live(B));
    assert!(!rig.proves(A, &chat));
    assert!(!rig.proves(B, &chat));

    // The notice that deletes B asks for the page that can prove A.
    assert_eq!(rig.s.list_demand().count(), 0);
    rig.notice(json!({"deleted": [B]}));
    assert!(!rig.live(B));
    assert!(!rig.proves(A, &chat));
    assert!(!rig.proves(B, &chat));
    assert_eq!(rig.s.list_demand().count(), 1);
    rig.end_page([a]);
    assert!(rig.proves(A, &chat));

    // The dispute ends once, however often the deletion is reported.
    rig.notice(json!({"deleted": [B]}));
    assert!(rig.proves(A, &chat));
    assert_eq!(rig.s.list_demand().count(), 0);
}

#[test]
fn a_changed_notice_does_not_prove_the_row_a_dispute_left() {
    let (a, b) = (row_of(A, "shared"), row_of(B, "shared"));
    let mut rig = Rig::listing([a.clone(), b]);
    rig.notice(json!({"deleted": [B]}));
    rig.notice(json!({"changed": [A]}));
    assert!(!rig.proves(A, &chat(&a)));
}

#[test]
fn only_the_end_of_a_dispute_asks_for_a_page() {
    // A deleted row whose chat no other row names.
    let (a, b, c) = (
        row_of(A, "shared"),
        row_of(B, "shared"),
        row_of("row-c", "shared"),
    );
    let mut rig = Rig::listing([a.clone(), row_of(B, "chat-b")]);
    rig.notice(json!({"deleted": [B]}));
    assert!(!rig.live(B));
    assert_eq!(rig.s.list_demand().count(), 0);

    // One of three rows for a chat: the other two still dispute it.
    let mut rig = Rig::listing([a.clone(), b, c]);
    rig.notice(json!({"deleted": ["row-c"]}));
    assert_eq!(rig.s.list_demand().count(), 0);
    rig.notice(json!({"deleted": [B]}));
    assert_eq!(rig.s.list_demand().count(), 1);
    rig.end_page([a.clone()]);
    assert!(rig.proves(A, &chat(&a)));

    // A contradiction would most likely be repeated by an immediate read.
    let report = rig.relist([with(a, "folder", "/Other")]);
    changed_evidence(&report, A);
    assert_eq!(rig.s.list_demand().count(), 0);
}

#[test]
fn a_duplicate_from_a_receipt_disputes_the_chat_until_the_page_after_its_absence() {
    let (a, b) = (row_of(A, "shared"), row_of(B, "shared"));
    let chat = chat(&a);
    let mut rig = Rig::listing([a.clone()]);
    receipt(&mut rig.s, &rig.owner, &b);
    assert!(!rig.proves(A, &chat));
    assert!(!rig.proves(B, &chat));

    // This list accepts A while B is still live; only its end retires B.
    rig.relist([a.clone()]);
    assert_eq!(
        rig.s.take_retired(),
        [Retired {
            key: key(&rig.owner, B),
            cause: RetirementCause::ConfirmedAbsence
        }]
    );
    assert!(!rig.proves(A, &chat));
    // The list that retired B asks for one more, which can prove A.
    assert_eq!(rig.s.list_demand().count(), 1);
    rig.end_page([a]);
    assert!(rig.proves(A, &chat));
    assert_eq!(rig.s.list_demand().count(), 0);
}

#[test]
fn a_chat_id_claimed_by_two_runners_of_one_computer_proves_neither_row() {
    let a = row_of(A, "shared");
    let b = with(row_of(B, "shared"), "runner", "other-runner");
    let mut rig = Rig::listing([a.clone(), b.clone()]);
    assert_ne!(chat(&a), chat(&b));
    assert!(!rig.proves(A, &chat(&a)));
    assert!(!rig.proves(B, &chat(&b)));
    rig.notice(json!({"deleted": [B]}));
    assert!(!rig.proves(A, &chat(&a)));
    rig.end_page([a.clone()]);
    assert!(rig.proves(A, &chat(&a)));

    // Another harness, or the same IDs on another computer, are other chats.
    let c = with(row_of("row-c", "shared"), "harness", "other-harness");
    rig.relist([a.clone(), c.clone()]);
    assert!(rig.proves(A, &chat(&a)));
    assert!(rig.proves("row-c", &chat(&c)));
    let elsewhere = OwnerKey::new("other-computer");
    rig.s.acquire(&elsewhere, None);
    rig.s.connect(&elsewhere, generation(1));
    let watch = subscribe(&mut rig.s, &elsewhere);
    baseline(&mut rig.s, &watch, 0);
    let (page, _) = take(&mut rig.s, &elsewhere, None);
    let mut same = a.clone();
    same["computer"]["id"] = json!(elsewhere.as_str());
    end(&mut rig.s, &page, [same.clone()]);
    assert!(rig.s.proves(&key(&elsewhere, A), &chat(&same)));
    assert!(rig.proves(A, &chat(&a)));
}

#[test]
fn a_proved_row_is_proof_of_its_own_exact_chat_only() {
    let a = row_of(A, "chat-a");
    let b = row_of(B, "chat-b");
    let rig = Rig::listing([a.clone(), b.clone()]);
    assert!(rig.proves(A, &chat(&a)));
    assert!(!rig.proves(A, &chat(&b)));
    for field in ["session", "runner", "harness"] {
        let other = with(a.clone(), field, "other");
        assert!(!rig.proves(A, &chat(&other)), "{field}");
    }
    let mut other = a.clone();
    other["computer"]["id"] = json!("other-computer");
    assert!(!rig.proves(A, &chat(&other)));
    assert!(!rig.proves("never-seen", &chat(&a)));
    let elsewhere = key(&OwnerKey::new("other-computer"), A);
    assert!(!rig.s.proves(&elsewhere, &chat(&a)));
}

#[test]
fn a_retired_row_is_no_proof_even_when_a_late_page_still_lists_it() {
    let a = row_of(A, "chat-a");
    let chat = chat(&a);
    let mut rig = Rig::listing([a.clone()]);
    rig.relist([]);
    assert!(!rig.proves(A, &chat));
    assert_eq!(rig.s.take_retired().len(), 1);

    let mut rig = Rig::listing([a.clone()]);
    rig.notice(json!({"deleted": [A]}));
    assert!(!rig.proves(A, &chat));
    rig.relist([a]);
    assert!(!rig.proves(A, &chat));
}

#[test]
fn lists_that_are_unfinished_failed_or_behind_take_no_proof_away() {
    let a = row_of(A, "chat-a");
    let chat = chat(&a);
    let mut rig = Rig::listing([a]);

    rig.notice(json!({"changed": [A]}));
    let first = rig.take();
    assert!(rig.proves(A, &chat));
    partial(&mut rig.s, &first, &[row_of(B, "chat-b")], "next");
    assert!(rig.proves(A, &chat));
    let last = rig.take();
    assert!(rig.proves(A, &chat));
    rig.s.list_reply(&last, Err(&refusal())).unwrap();
    assert_eq!(
        rig.s.status(rig.consumer),
        Some(ScopeStatus::IncompleteOrFailed)
    );
    assert!(rig.proves(A, &chat));

    // A missed version, then a frame that cannot be read, during a list.
    rig.notice(json!({"changed": []}));
    let dirty = rig.take();
    rig.version += 1;
    rig.notice(json!({"changed": []}));
    assert!(rig.proves(A, &chat));
    rig.notice(json!({"deleted": A}));
    assert!(rig.proves(A, &chat));
    end(&mut rig.s, &dirty, []);
    assert_eq!(
        rig.s.status(rig.consumer),
        Some(ScopeStatus::IncompleteOrFailed)
    );
    assert!(rig.live(A));
    assert!(rig.proves(A, &chat));
}
