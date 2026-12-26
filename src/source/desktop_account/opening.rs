//! Opening the saved account as the app starts. A disk with no room left, or
//! a file that a newer version of Alfonso wrote, can't be opened. The account's
//! card says so then, and the app goes on trying: after a pause that grows,
//! and at once when the person presses Try again.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::panes::computers::desktop::NotOpened;
use alfonso_fed::FedStore;
use tokio::sync::Notify;

use super::{Event, Out};

const FIRST_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct Opening {
    /// Why the saved account isn't open, while it can't be opened.
    pub(super) failed: Option<NotOpened>,
    /// Ends the pause before the next try.
    pub(super) now: Arc<Notify>,
}

/// Opens the account saved in `config`, however long that takes, and reports
/// to `out` why it couldn't after each try that failed.
pub(super) async fn store(config: PathBuf, now: &Notify, out: Out) -> FedStore {
    let mut logged = None;
    let open = move || {
        FedStore::open_desktop(&config).map_err(|error| {
            let said = error.to_string();
            if logged.as_ref() != Some(&said) {
                alfonso_core::log_line!("account: can't open the account store: {said}");
                logged = Some(said);
            }
            if FedStore::written_by_newer(&error) {
                NotOpened::Newer
            } else {
                NotOpened::Unusable
            }
        })
    };
    until_open(now, FIRST_PAUSE, open, move |why| {
        out.send(Event::NotOpened(why));
    })
    .await
}

async fn until_open<T>(
    now: &Notify,
    first: Duration,
    mut open: impl FnMut() -> Result<T, NotOpened>,
    failed: impl Fn(NotOpened),
) -> T {
    let mut pause = first;
    loop {
        match open() {
            Ok(store) => return store,
            Err(why) => failed(why),
        }
        tokio::select! {
            () = now.notified() => pause = first,
            () = tokio::time::sleep(pause) => pause = longer(pause),
        }
    }
}

fn longer(pause: Duration) -> Duration {
    (pause * 2).min(LONGEST_PAUSE)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Opens on try `at` with pauses that start at `first`, and gives what was
    /// said before. The person presses Try again `presses` times.
    fn opened_on(at: usize, first: Duration, presses: usize) -> Vec<NotOpened> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (now, said) = (Notify::new(), RefCell::new(Vec::new()));
        let mut tries = 0;
        let mut left = presses;
        let open = || {
            tries += 1;
            if left > 0 {
                left -= 1;
                now.notify_one();
            }
            if tries == at {
                Ok(())
            } else {
                Err(NotOpened::Unusable)
            }
        };
        let opened = until_open(&now, first, open, |why| said.borrow_mut().push(why));
        runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(20), opened).await })
            .expect("it stopped trying");
        said.into_inner()
    }

    #[test]
    fn a_saved_account_that_cant_be_opened_is_tried_again_until_it_can() {
        assert!(opened_on(1, FIRST_PAUSE, 0).is_empty());
        let by_itself = opened_on(4, Duration::from_millis(1), 0);
        assert_eq!(by_itself, [NotOpened::Unusable; 3], "each try says so");
        // Pauses of an hour: only the person's presses end them.
        let pressed = opened_on(3, Duration::from_secs(3600), 2);
        assert_eq!(pressed, [NotOpened::Unusable; 2]);
    }

    #[test]
    fn the_pause_grows_to_five_minutes() {
        let pauses: Vec<_> = std::iter::successors(Some(FIRST_PAUSE), |pause| Some(longer(*pause)))
            .take(8)
            .map(|pause| pause.as_secs())
            .collect();
        assert_eq!(pauses, [5, 10, 20, 40, 80, 160, 300, 300]);
    }
}
