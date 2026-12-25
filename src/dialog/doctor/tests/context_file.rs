use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use alfonso_core::doctor::{FromContext, from_file};
use alfonso_core::wire::{
    outbox::{Outbox, SendState, Sent},
    transcript,
};

use super::*;
use crate::instance::Run;
use crate::source::doctor::Invocation;

struct Cache(PathBuf);

impl Cache {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("alfonso-doctor-context-{}-{n}", std::process::id()));
        Self(root)
    }

    fn doctor(&self) -> PathBuf {
        self.0.join("Alfonso").join("doctor")
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn refused_message() -> Sent {
    let page = transcript::page(include_bytes!(
        "../../../../fixtures/phone-reader-send-host-refused-v1/02-newest-page.json"
    ))
    .unwrap();
    let entry = &page.queued[0];
    let mut sent = Sent::for_test("Can you read this file?", SendState::Taken)
        .with_runner(Some("thalamus-pi"));
    sent.id = entry.client_message_id.clone();
    let mut outbox = Outbox {
        sent: vec![sent],
        ..Default::default()
    };
    outbox.apply_queue_entry(&entry.client_message_id, entry, 1_794_851_000_000);
    outbox.sent.pop().unwrap()
}

fn origin() -> CalledFrom {
    CalledFrom::RefusedMessage {
        alfonso: "Stella".into(),
        at: Some("10:12".into()),
    }
}

fn open_recorded(
    s: &mut App,
    cache: &Cache,
    run: Run,
    caller: CalledFrom,
    context: FromContext<'_>,
) {
    s.doctor_recording = Some((
        Recording::Stream {
            stdout: scenes::FINDINGS,
            lines: usize::MAX,
            exit: Some(1),
        },
        0,
    ));
    s.doctor_check.agent.record_next();
    s.open_doctor_in(
        crate::state::FIRST,
        caller,
        Some(context),
        None,
        run,
        || Some(cache.0.clone()),
    );
}

fn desktop() -> Run {
    // The explicit cache is a scratch directory; the recording still replaces both children.
    Run::classify(false, false, false, false, false)
}

fn check(s: &App) -> &Invocation {
    s.doctor_check.check_invocation.as_ref().unwrap()
}

fn talk(s: &App) -> &Invocation {
    s.doctor_check.agent.invocation.as_ref().unwrap()
}

fn from_arg(invocation: &Invocation) -> Option<&str> {
    invocation
        .args
        .windows(2)
        .find(|pair| pair[0] == "--from")
        .map(|pair| pair[1].as_str())
}

#[test]
fn doctor_refusal_file_reaches_both_recordings_and_check_again() {
    let cache = Cache::new();
    let refused = refused_message();
    let context = refused.refusal().unwrap().context();
    let core_bytes = from_file(context).unwrap().json;
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| open_recorded(s, &cache, desktop(), origin(), context));
    let path = from_arg(check(&rt.state))
        .expect("check's --from path")
        .to_owned();
    assert_eq!(from_arg(talk(&rt.state)), Some(path.as_str()));
    for invocation in [check(&rt.state), talk(&rt.state)] {
        assert_eq!(
            invocation.from_bytes.as_deref(),
            Some(core_bytes.as_slice())
        );
    }
    assert_eq!(Path::new(&path).parent(), Some(cache.doctor().as_path()));
    assert_eq!(fs::read(&path).unwrap(), core_bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(cache.doctor()).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    settle(&mut rt, 3);
    press(&mut rt, Key::Text("r".into()), false);
    assert_eq!(rt.state.doctor_check.recording_requests, 2);
    assert_eq!(from_arg(check(&rt.state)), Some(path.as_str()));
    assert_eq!(
        check(&rt.state).from_bytes.as_deref(),
        Some(core_bytes.as_slice())
    );
}

#[test]
fn doctor_refusal_file_is_removed_on_close_and_old_files_are_removed_on_open() {
    let cache = Cache::new();
    let refused = refused_message();
    let context = refused.refusal().unwrap().context();
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| open_recorded(s, &cache, desktop(), origin(), context));
    settle(&mut rt, 3);
    let first = from_arg(check(&rt.state)).unwrap().to_owned();
    press(&mut rt, Key::Escape, false);
    assert!(
        !Path::new(&first).exists(),
        "the doctor left its refusal file after close"
    );
    let leftover = cache.doctor().join("from-earlier-crash.json");
    fs::write(&leftover, b"left behind").unwrap();
    rt.update(|s, _| open_recorded(s, &cache, desktop(), origin(), context));
    assert!(
        !leftover.exists(),
        "the new doctor kept an earlier refusal file"
    );
    assert_ne!(from_arg(check(&rt.state)), Some(first.as_str()));
}

#[test]
fn doctor_command_and_notice_invocations_have_no_from() {
    let cache = Cache::new();
    let refused = refused_message();
    let context = refused.refusal().unwrap().context();
    let mut rt = window_of((1400., 1000.));
    for caller in [CalledFrom::CommandList, CalledFrom::CantReach] {
        rt.update(|s, _| open_recorded(s, &cache, desktop(), caller, context));
        assert_eq!(
            from_arg(check(&rt.state)),
            None,
            "check unexpectedly has a --from path"
        );
        assert_eq!(
            from_arg(talk(&rt.state)),
            None,
            "talk unexpectedly has a --from path"
        );
        assert!(fs::read_dir(cache.doctor()).unwrap().next().is_none());
        rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    }
}

#[test]
fn doctor_never_writes_context_in_a_sample_script_or_headless_window() {
    let cache = Cache::new();
    let refused = refused_message();
    let context = refused.refusal().unwrap().context();
    for run in [
        Run::classify(true, false, false, false, false),
        Run::classify(false, true, false, false, false),
        Run::classify(false, false, true, false, false),
        Run::classify(false, false, false, true, false),
    ] {
        let mut rt = window_of((1400., 1000.));
        rt.update(|s, _| open_recorded(s, &cache, run, origin(), context));
        assert_eq!(from_arg(check(&rt.state)), None);
        assert_eq!(from_arg(talk(&rt.state)), None);
        assert!(!cache.0.exists());
    }
}

#[test]
fn doctor_without_a_writable_cache_still_opens_without_from() {
    let cache = Cache::new();
    fs::write(&cache.0, b"not a directory").unwrap();
    let refused = refused_message();
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        open_recorded(
            s,
            &cache,
            desktop(),
            origin(),
            refused.refusal().unwrap().context(),
        )
    });
    assert_eq!(from_arg(check(&rt.state)), None);
    assert_eq!(from_arg(talk(&rt.state)), None);
    assert!(rt.state.windows.first().dialog.is_some());
    fs::remove_file(&cache.0).unwrap();
}
