use alfonso_core::wire::Link;

use super::*;

#[test]
fn a_status_read_from_before_setup_or_a_reconnect_cannot_replace_the_new_answer() {
    for setup in [true, false] {
        let mut data = Data::new(Link::Unavailable(String::new()));
        let mut driver = Driver::default();
        let old = driver.status_out(None);
        if setup {
            driver.after_setup(&mut data, Run::current(), true, false);
        } else {
            driver.linked(&mut data);
        }
        let current = driver.status_out(None);
        assert!(current.change(|data| status_answered(data, Here::Running)));
        driver.take(&mut data);
        assert_eq!(data.stack.here, Here::Running);
        let _ = old.change(|data| status_answered(data, Here::NotSetUp));
        driver.take(&mut data);
        assert_eq!(data.stack.here, Here::Running, "setup={setup}");
    }
}

#[test]
fn a_cancelled_childs_late_failure_cannot_finish_a_different_start() {
    use alfonso_core::stack::Started;
    let mut data = Data::new(Link::Unavailable(String::new()));
    let mut driver = Driver {
        plays_starts: true,
        ..Driver::default()
    };
    assert!(driver.start(&mut data, None, Run::default()));
    let earlier = driver.start_out(None);
    driver.cancel(&mut data);
    // The child has exited but its report hasn't reached the window yet.
    assert!(driver.start(&mut data, None, Run::default()));
    let later = driver.start_out(None);
    let _ = earlier.change(|data| data.stack_started = Some(Started::Failed));
    driver.take(&mut data);
    assert_eq!(data.stack.start, Start::Waiting);
    assert!(later.change(|data| data.stack_started = Some(Started::Yes)));
    driver.take(&mut data);
    assert_eq!(data.stack.here, Here::Running);
    assert!(driver.connect_due);
}

#[test]
fn replacing_a_status_read_keeps_a_pending_start_and_its_success_wins() {
    use alfonso_core::stack::Started;
    let mut data = Data::new(Link::Unavailable(String::new()));
    let mut driver = Driver {
        plays_starts: true,
        ..Driver::default()
    };
    assert!(driver.start(&mut data, None, Run::default()));
    let start = driver.start_out(None);
    let old = driver.status_out(None);
    assert!(old.change(|data| status_answered(data, Here::NotSetUp)));
    let pending = driver.status_out(None);
    assert!(!driver.take(&mut data));
    assert_eq!(data.stack.here, Here::Unknown);
    assert!(start.change(|data| data.stack_started = Some(Started::Yes)));
    assert!(driver.take(&mut data));
    assert!(driver.connect_due);
    let _ = pending.change(|data| status_answered(data, Here::NotRunning));
    assert!(!driver.take(&mut data));
    assert_eq!(data.stack.here, Here::Running);
}

fn hint(data: &Data) -> Here {
    *Shown::peek(&data.stack_hint)
}

#[test]
fn the_files_hint_is_checked_again_before_each_status_read_and_when_setup_closes() {
    let mut driver = Driver::default();
    let mut data = Data::new(Link::Unavailable("CortexKit isn’t running.".into()));
    let run = Run::default();

    // A status read checks the files first, once for each time the link
    // is lost, as the read itself goes out once.
    driver.plays_hint = Some(Here::NotSetUp);
    driver.read_status(&mut data, None, run, std::time::Instant::now());
    assert_eq!((hint(&data), driver.hint_checks), (Here::NotSetUp, 1));
    driver.read_status(&mut data, None, run, std::time::Instant::now());
    assert_eq!(driver.hint_checks, 1, "a second check before one read");

    // The read's answer replaces the hint, even one that says nothing.
    status_answered(&mut data, Here::Unknown);
    assert_eq!(hint(&data), Here::Unknown);
    assert_eq!(data.stack.here, Here::Unknown);
    status_answered(&mut data, Here::NotSetUp);
    assert_eq!(
        (hint(&data), data.stack.here),
        (Here::Unknown, Here::NotSetUp)
    );

    // Setup closing checks again, whether it finished or stopped short.
    driver.plays_hint = Some(Here::NotInstalled);
    driver.after_setup(&mut data, Run::current(), false, false);
    assert_eq!((hint(&data), driver.hint_checks), (Here::NotInstalled, 2));
    driver.plays_hint = Some(Here::Unknown);
    driver.after_setup(&mut data, Run::current(), true, false);
    assert_eq!((hint(&data), driver.hint_checks), (Here::Unknown, 3));
    assert_eq!(
        data.stack.here,
        Here::Unknown,
        "a finished setup's old read"
    );

    // A link wins over the hint and drops it; the next lost link checks
    // the files again before its read.
    driver.plays_hint = None;
    *data.stack_hint = Here::NotSetUp;
    driver.linked(&mut data);
    assert_eq!(hint(&data), Here::Unknown);
    driver.plays_hint = Some(Here::NotSetUp);
    driver.read_status(&mut data, None, run, std::time::Instant::now());
    assert_eq!((hint(&data), driver.hint_checks), (Here::NotSetUp, 4));
}

#[test]
fn an_unchanged_hint_writes_nothing() {
    let mut data = Data::new(Link::Connecting);
    let before = Shown::version(&data.stack_hint);
    set_hint(&mut data, Here::Unknown);
    assert_eq!(Shown::version(&data.stack_hint), before);
    set_hint(&mut data, Here::NotSetUp);
    let changed = Shown::version(&data.stack_hint);
    assert_ne!(changed, before);
    set_hint(&mut data, Here::NotSetUp);
    assert_eq!(Shown::version(&data.stack_hint), changed);
}
