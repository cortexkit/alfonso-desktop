use std::time::{Duration, Instant};

use super::*;

fn key(caller: &str, read: VaultRead, installation: Option<u64>) -> CooldownKey {
    CooldownKey {
        caller: caller.into(),
        read,
        installation,
    }
}

#[test]
fn project_folders_wait_words_use_seconds_below_a_minute_and_whole_minutes_after() {
    let words = |millis| wait_words(Duration::from_millis(millis));
    assert_eq!(words(0), "Check again in 1 second");
    assert_eq!(words(1), "Check again in 1 second");
    assert_eq!(words(1_000), "Check again in 1 second");
    assert_eq!(words(1_001), "Check again in 2 seconds");
    assert_eq!(words(45_000), "Check again in 45 seconds");
    assert_eq!(words(59_999), "Check again in 60 seconds");
    assert_eq!(words(60_000), "Check again in 1 minute");
    assert_eq!(words(60_001), "Check again in 2 minutes");
    assert_eq!(words(120_000), "Check again in 2 minutes");
    assert_eq!(words(3_600_000), "Check again in 60 minutes");
}

#[test]
fn project_folders_a_wait_holds_its_own_caller_read_and_account_only() {
    let now = Instant::now();
    let mut cooldowns = Cooldowns::default();
    let held = key("ada", VaultRead::Repositories, Some(7));
    cooldowns.hold(held.clone(), Duration::from_secs(90), now);
    assert!(cooldowns.waiting(&held, now));
    assert_eq!(cooldowns.words(&held), Some("Check again in 2 minutes"));
    for other in [
        key("grace", VaultRead::Repositories, Some(7)),
        key("ada", VaultRead::Accounts, None),
        key("ada", VaultRead::Repositories, Some(8)),
    ] {
        assert!(!cooldowns.held(&other), "{other:?}");
    }
    assert_eq!(VaultRead::Accounts.op(), Op::GithubInstallations);
    assert_eq!(
        VaultRead::Repositories.op(),
        Op::GithubInstallationRepositories
    );
}

#[test]
fn project_folders_a_wait_wakes_once_at_its_deadline_and_stays_held_until_released() {
    let now = Instant::now();
    let mut cooldowns = Cooldowns::default();
    let held = key("ada", VaultRead::Accounts, None);
    cooldowns.hold(held.clone(), Duration::from_secs(30), now);
    let deadline = now + Duration::from_secs(30);
    assert_eq!(cooldowns.wake(now), Some(deadline));
    assert!(cooldowns.waiting(&held, deadline - Duration::from_millis(1)));
    assert!(!cooldowns.waiting(&held, deadline));
    assert_eq!(cooldowns.wake(deadline), None, "no wake after the one");
    assert!(
        cooldowns.held(&held),
        "past its deadline, nothing reads on its own"
    );
    cooldowns.release(&held);
    assert!(!cooldowns.held(&held));
}

#[test]
fn project_folders_a_shorter_wait_never_cuts_a_longer_one() {
    let now = Instant::now();
    let mut cooldowns = Cooldowns::default();
    let held = key("ada", VaultRead::Accounts, None);
    cooldowns.hold(held.clone(), Duration::from_secs(120), now);
    cooldowns.hold(held.clone(), Duration::from_secs(5), now);
    assert!(cooldowns.waiting(&held, now + Duration::from_secs(60)));
    assert_eq!(cooldowns.words(&held), Some("Check again in 2 minutes"));
}
