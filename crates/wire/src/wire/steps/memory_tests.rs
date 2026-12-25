use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
};

use cortexkit_usage_steps::{ReadReply, StepRow};

use super::{Event, KEPT_FOR_MS, Steps};

thread_local! {
    // Other test threads and the test harness must not count toward the feed.
    static LIVE: Cell<Option<isize>> = const { Cell::new(None) };
}

fn account(delta: isize) {
    let _ = LIVE.try_with(|live| {
        if let Some(bytes) = live.get() {
            live.set(Some(bytes + delta));
        }
    });
}

struct Counting;

// The system allocator still owns every pointer; accounting never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            account(layout.size() as isize);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        account(-(layout.size() as isize));
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const ROWS: usize = 100_000;
const SESSIONS: usize = 300;
const RUNS: usize = 2_000;
// Allow about a quarter above the measured 26.5 MB with the summary built.
const MAX_LIVE_BYTES: usize = 33_200_000;

#[test]
fn steps_memory_holds_a_day_of_steps() {
    let mut page: ReadReply = serde_json::from_str(r#"{"rows":[],"through":"c100000"}"#).unwrap();
    let template: StepRow = serde_json::from_str(
        r#"{"cursor":"c0","harness":"pi","source":"file","step_ref":"step",
        "session":"session","occurred_at_ms":1792880033000,"prompt":150000,
        "cache_read":135000,"cache_write":12000,"input":3000,"output":800,
        "cache_write_5m":12000,"reasoning":900,"finish":"tool-calls",
        "retention":0.9,"prompt_dropped":false,"verdict":"stable",
        "account":"account-001","service_tier":"standard"}"#,
    )
    .unwrap();

    let synthetic = |i: usize| {
        let run = i % RUNS;
        let session = run % SESSIONS;
        let mut row = template.clone();
        row.harness = format!("harness-{}", session % 6);
        row.session = format!("ses_{session:026}");
        row.model = Some(format!("provider-model-v{:02}", run % 12));
        row.provider = Some(format!("provider-{}", run % 4));
        row.run_id = Some(format!("run_{run:026}"));
        row.step_ref = format!("step:{i:035}");
        row.message_id = Some(format!("message_{i:024}"));
        row.occurred_at_ms += i as u64 * 100;
        row
    };

    LIVE.set(Some(0));
    let mut steps = Steps::default();
    for start in (0..ROWS).step_by(1_000) {
        let end = start + 1_000;
        page.rows = (start..end).map(synthetic).collect();
        let mut reply = page.clone();
        page.rows = Vec::new();
        if end != ROWS {
            reply.next = Some(reply.through.clone());
        }
        steps.apply(Event::Reply(reply));
    }
    let bytes = usize::try_from(LIVE.replace(None).unwrap()).unwrap();
    assert_eq!(steps.len(), ROWS);
    assert_eq!(steps.summary.sessions.len(), SESSIONS);
    eprintln!(
        "steps memory: {bytes} live bytes for {ROWS} rows ({} bytes/step; Step {} B, Bar {} B)",
        bytes / ROWS,
        size_of::<super::Step>(),
        size_of::<super::Bar>(),
    );
    black_box(&steps);
    assert!(
        (1..MAX_LIVE_BYTES).contains(&bytes),
        "{ROWS} held steps use {bytes} live bytes (bound: {MAX_LIVE_BYTES})"
    );

    // Put only the last session outside the next read's time window. Holding
    // a previous summary must not keep the expired texts in the store.
    let expired = format!("ses_{:026}", SESSIONS - 1);
    let start = template.occurred_at_ms;
    let old_time = start - 1;
    let mut old_rows = page.clone();
    old_rows.rows = (0..ROWS)
        .filter(|i| i % RUNS % SESSIONS == SESSIONS - 1)
        .map(|i| {
            let mut row = synthetic(i);
            row.occurred_at_ms = old_time;
            row
        })
        .collect();
    steps.apply(Event::Reply(old_rows));
    let snapshot = steps.summary.clone();
    let (text_count, profile_count) = steps.store.shared.counts();
    let expired_run = format!("run_{:026}", SESSIONS - 1);
    assert!(steps.store.shared.holds(&expired));
    assert!(steps.store.shared.holds(&expired_run));
    let mut new = template;
    new.occurred_at_ms = start + KEPT_FOR_MS;
    page.rows = vec![new];
    steps.apply(Event::Reply(page));
    assert_eq!(steps.session_rows(&expired).count(), 0);
    assert!(
        snapshot
            .sessions
            .iter()
            .any(|session| session.session == expired)
    );
    assert!(!steps.store.shared.holds(&expired));
    assert!(!steps.store.shared.holds(&expired_run));
    let (texts_after, profiles_after) = steps.store.shared.counts();
    assert!(texts_after < text_count && profiles_after < profile_count);
    eprintln!(
        "steps memory: texts {text_count} -> {texts_after}; profiles {profile_count} -> {profiles_after}"
    );
}

/// Fifty thousand requests of one chat, read a page at a time, made up with
/// ids as long as the harnesses give and runs of twenty steps. The Cache page
/// adds a place and a turn's start for each, a megabyte in all, and keeps no
/// other copy.
#[test]
fn older_steps_memory_holds_a_long_chat() {
    use super::history::{Edge, Loaded, Session, decode};
    const STEPS: i64 = 50_000;
    const PAGE: i64 = 200;
    let session = Session::for_chat("pi", "ses_00000000000000000000000042").unwrap();
    let page = |from: i64, count: i64| {
        let steps: Vec<_> = (from..from + count)
            .map(|n| {
                serde_json::json!({
                    "cursor": n, "step_ref": format!("msg_{n:036}"),
                    "run_id": format!("run_{:026}", n / 20),
                    "occurred_at_ms": 1_790_000_000_000_i64 + n * 10_000,
                    "prompt": 150_000, "input": 3_000, "cache_read": 135_000,
                    "cache_write": 12_000, "output": 800, "reasoning": 900,
                    "verdict": "stable", "prompt_dropped": false, "retention": 0.9,
                    "provider": "anthropic", "model": "claude-opus-4-8",
                    "finish": "tool-calls"
                })
            })
            .collect();
        let reply = serde_json::json!({
            "harness": session.harness, "session": session.session,
            "earlier_steps": from > 0, "undated_steps": 0, "steps": steps
        });
        decode(reply.to_string().as_bytes()).unwrap()
    };
    LIVE.set(Some(0));
    let mut loaded = Loaded::new(&session, page(STEPS - 1_000, 1_000)).unwrap();
    let mut left = STEPS - 1_000;
    while loaded.begin_older() == Some(left) {
        left -= PAGE;
        loaded.add_older(&session, Ok(page(left, PAGE)));
    }
    let bytes = usize::try_from(LIVE.replace(None).unwrap()).unwrap();
    assert_eq!((left, loaded.edge()), (0, Edge::First));
    assert_eq!(loaded.older().len(), 49_000);
    eprintln!(
        "older steps memory: {bytes} live bytes for {STEPS} steps ({} bytes/step)",
        bytes / STEPS as usize
    );
    black_box(&loaded);
    assert!(
        bytes < 20_000_000,
        "{STEPS} steps of one chat use {bytes} live bytes"
    );
}
