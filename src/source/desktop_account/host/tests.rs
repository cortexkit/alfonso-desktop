use std::collections::VecDeque;

use tokio::{sync::mpsc, time::timeout};

use super::*;

struct Service {
    reads: VecDeque<oneshot::Sender<Read>>,
    posts: VecDeque<(String, String, oneshot::Sender<Post>)>,
    wake: Waker,
    wakes: mpsc::UnboundedReceiver<()>,
}

impl Service {
    fn new() -> Self {
        let (send, wakes) = mpsc::unbounded_channel();
        Self {
            reads: VecDeque::new(),
            posts: VecDeque::new(),
            wake: std::sync::Arc::new(move || {
                let _ = send.send(());
            }),
            wakes,
        }
    }

    fn poll(
        &mut self,
        driver: &mut Registration,
        now: Instant,
        epoch: Option<u64>,
    ) -> Option<Duration> {
        driver.poll(
            now,
            epoch,
            &Tasks {
                handle: &Handle::current(),
                wake: &self.wake,
            },
            || {
                let (send, reply) = oneshot::channel();
                self.reads.push_back(send);
                async { reply.await.unwrap() }
            },
            |account, host| {
                let (send, reply) = oneshot::channel();
                self.posts.push_back((account, host, send));
                async { reply.await.unwrap() }
            },
        )
    }

    async fn read(&mut self, outcome: Read) {
        self.reads.pop_front().unwrap().send(outcome).unwrap();
        self.woken().await;
    }

    async fn post(&mut self, account: &str, outcome: Post) {
        let (actual, host, answer) = self.posts.pop_front().unwrap();
        assert_eq!(actual, account);
        assert_eq!(host, "ab".repeat(32));
        answer.send(outcome).unwrap();
        self.woken().await;
    }

    async fn woken(&mut self) {
        assert_eq!(
            timeout(Duration::from_secs(2), self.wakes.recv())
                .await
                .unwrap(),
            Some(())
        );
    }

    fn quiet(&self) {
        assert!(self.reads.is_empty());
        assert!(self.posts.is_empty());
    }
}

fn local_identity() -> identity::Identity {
    identity::Identity {
        x25519_pubkey_hex: "ab".repeat(32),
        ed25519_pubkey_hex: "fe".repeat(32),
        fingerprint_hex: "89".repeat(16),
        account_name: None,
    }
}

#[tokio::test]
async fn host_acceptance_and_terminal_refusals_each_stop_for_this_start() {
    for outcome in [
        Ok(Outcome::Stored),
        Ok(Outcome::HostNotFound),
        Ok(Outcome::NotSupported),
        Ok(Outcome::HostAlreadySet),
        Ok(Outcome::HostNotAllowed),
        Err(Failure::Revoked),
        Err(Failure::SelfHost),
    ] {
        let mut driver = Registration::default();
        let mut service = Service::new();
        let now = Instant::now();
        driver.observe(Some("account"));
        service.poll(&mut driver, now, Some(1));
        service.read(Ok(local_identity())).await;
        service.poll(&mut driver, now, Some(1));
        service.post("account", outcome).await;
        service.poll(&mut driver, now, Some(1));

        driver.observe(Some("account"));
        service.poll(&mut driver, now + Duration::from_secs(3600), Some(2));
        service.quiet();
    }
}

#[tokio::test]
async fn host_retries_connection_loss_only_after_growing_pauses_and_stops_at_six() {
    let mut driver = Registration::default();
    let mut service = Service::new();
    let mut now = Instant::now();
    driver.observe(Some("account"));
    for (attempt, pause) in [30, 60, 120, 240, 480, 0].into_iter().enumerate() {
        let epoch = Some(attempt as u64 + 1);
        service.poll(&mut driver, now, epoch);
        service.read(Err(identity::Failure::Unreachable)).await;
        let next = service.poll(&mut driver, now, epoch);
        if pause == 0 {
            assert_eq!(next, None);
            break;
        }
        assert_eq!(next, Some(Duration::from_secs(pause)));
        assert_eq!(
            service.poll(&mut driver, now + Duration::from_secs(pause - 1), epoch),
            Some(Duration::from_secs(1))
        );
        service.quiet();
        now += Duration::from_secs(pause);
    }
    service.poll(&mut driver, now + Duration::from_secs(3600), Some(7));
    service.quiet();
}

#[tokio::test]
async fn host_needs_an_account_and_live_link_and_can_join_later() {
    let mut driver = Registration::default();
    let mut service = Service::new();
    let now = Instant::now();
    service.poll(&mut driver, now, Some(1));
    service.quiet();
    driver.observe(Some("later"));
    service.poll(&mut driver, now, None);
    service.quiet();
    service.poll(&mut driver, now, Some(1));
    service.read(Ok(local_identity())).await;
    service.poll(&mut driver, now, Some(1));
    service.post("later", Ok(Outcome::Stored)).await;
    service.poll(&mut driver, now, Some(1));
    service.quiet();
}

#[tokio::test]
async fn leaving_cancels_the_host_attempt_and_another_account_starts_fresh() {
    let mut driver = Registration::default();
    let mut service = Service::new();
    let now = Instant::now();
    driver.observe(Some("first"));
    service.poll(&mut driver, now, Some(1));
    service.read(Ok(local_identity())).await;
    service.poll(&mut driver, now, Some(1));
    let (account, _, mut slow) = service.posts.pop_front().unwrap();
    assert_eq!(account, "first");
    // The host request has not answered. Polling still returns, and the
    // account can leave and cancel the outstanding request immediately.
    assert_eq!(service.poll(&mut driver, now, Some(1)), None);
    assert!(!slow.is_closed());
    driver.stop();
    service.poll(&mut driver, now, Some(1));
    service.quiet();
    timeout(Duration::from_secs(2), slow.closed())
        .await
        .unwrap();
    driver.observe(None);
    service.poll(&mut driver, now, Some(1));
    service.quiet();

    driver.observe(Some("second"));
    service.poll(&mut driver, now, Some(1));
    service.read(Ok(local_identity())).await;
    service.poll(&mut driver, now, Some(1));
    service.post("second", Ok(Outcome::Stored)).await;
    service.poll(&mut driver, now, Some(1));
    service.quiet();
}

#[tokio::test]
async fn host_discards_identity_read_over_a_replaced_connection() {
    let mut driver = Registration::default();
    let mut service = Service::new();
    let now = Instant::now();
    driver.observe(Some("account"));
    service.poll(&mut driver, now, Some(1));
    service.read(Ok(local_identity())).await;
    assert_eq!(
        service.poll(&mut driver, now, Some(2)),
        Some(Duration::from_secs(30))
    );
    service.quiet();
    service.poll(&mut driver, now + Duration::from_secs(30), Some(2));
    service.read(Ok(local_identity())).await;
    service.poll(&mut driver, now + Duration::from_secs(30), Some(2));
    service.post("account", Ok(Outcome::Stored)).await;
}

#[tokio::test]
async fn host_retries_not_ready_server_error_expiry_and_waits_for_retry_after() {
    let mut driver = Registration::default();
    let mut service = Service::new();
    let mut now = Instant::now();
    driver.observe(Some("account"));
    service.poll(&mut driver, now, Some(1));
    service.read(Err(identity::Failure::NotReady)).await;
    assert_eq!(
        service.poll(&mut driver, now, Some(1)),
        Some(Duration::from_secs(30))
    );
    now += Duration::from_secs(30);

    let long = Duration::from_secs(900);
    for (failure, wait) in [
        (Failure::Server, Duration::from_secs(60)),
        (Failure::Expired, Duration::from_secs(120)),
        (Failure::RateLimited(Some(RetryAfter::Delay(long))), long),
    ] {
        service.poll(&mut driver, now, Some(1));
        service.read(Ok(local_identity())).await;
        service.poll(&mut driver, now, Some(1));
        service.post("account", Err(failure)).await;
        assert_eq!(service.poll(&mut driver, now, Some(1)), Some(wait));
        assert_eq!(
            service.poll(&mut driver, now + wait - Duration::from_secs(1), Some(1)),
            Some(Duration::from_secs(1))
        );
        service.quiet();
        now += wait;
    }
    service.poll(&mut driver, now, Some(1));
    service.read(Ok(local_identity())).await;
    service.poll(&mut driver, now, Some(1));
    service.post("account", Ok(Outcome::Stored)).await;
    service.poll(&mut driver, now, Some(1));
    service.quiet();
}

#[test]
fn host_only_runs_for_a_recognised_live_desktop_outside_setup() {
    let live = Run::classify(false, false, false, false, false);
    let script = Run::classify(false, false, true, false, false);
    let headless = Run::classify(false, true, false, false, false);
    let review = Run::classify(false, false, false, false, true);
    let sample = Run::classify(true, false, false, false, false);
    assert!(allowed(live, false, false, true));
    for run in [
        script,
        headless,
        review,
        sample,
        live.with_pictures(true),
        live.with_setup(true),
    ] {
        assert!(!allowed(run, false, false, true));
    }
    assert!(!allowed(live, true, false, true));
    assert!(!allowed(live, false, true, true));
    assert!(!allowed(live, false, false, false));
}

#[test]
fn host_retry_after_date_is_relative_to_the_wall_clock() {
    let wall = chrono::DateTime::parse_from_rfc3339("1994-11-06T08:48:37Z")
        .unwrap()
        .to_utc();
    assert_eq!(
        wait_for(
            RetryAfter::Date("Sun, 06 Nov 1994 08:49:37 GMT".into()),
            wall
        ),
        Some(Duration::from_secs(60))
    );
}
