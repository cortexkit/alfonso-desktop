//! The installed command’s offline list of ways to sign in a computer.

use std::future::Future;
use std::time::Duration;

use super::{App, Arrived, Out, Shown, ck, said};

#[cfg(test)]
tests_in! { source: mod tests; }

const WAIT: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub(super) struct Checked {
    version: Option<Vec<u8>>,
    pub(super) email: bool,
}

#[derive(Default)]
pub(super) struct Probe {
    pub(super) offered: Option<bool>,
    pub(super) pending: Option<u64>,
    pub(super) checked: Option<Checked>,
}

pub(super) fn read(s: &mut App) {
    let driver = &s.panes.computers.add_here;
    if driver.methods.pending.is_some() {
        return;
    }
    let link = s
        .live
        .as_ref()
        .map(|live| (live.runtime.handle().clone(), live.poll_waker()));
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    let number = driver.next_number();
    let previous = driver.methods.checked.clone();
    #[cfg(test)]
    if let Some(script) = &driver.script {
        driver.methods.pending = Some(number);
        let email = script
            .methods
            .and_then(|stdout| said::email_offered(Some(0), stdout.as_bytes()));
        let _ = driver.send.send(Arrived::Methods(
            number,
            Checked {
                version: None,
                email: email.unwrap_or(false),
            },
        ));
        return;
    }
    let Some((runtime, waker)) = link else {
        return;
    };
    driver.methods.pending = Some(number);
    let out = Out(driver.send.clone(), waker);
    runtime.spawn(async move {
        let checked = probe(
            previous,
            |args| async move { ck::answer(args, true).await.ok() },
        )
        .await;
        out.send(Arrived::Methods(number, checked));
    });
}

pub(super) fn take(s: &mut App, number: u64, checked: Checked) -> bool {
    let probe = &mut Shown::quiet(&mut s.panes.computers).add_here.methods;
    if probe.pending != Some(number) {
        return false;
    }
    probe.pending = None;
    let email = checked.email;
    probe.checked = Some(checked);
    if probe.offered.is_some() {
        // A refresh must not add or remove a choice while someone is using it.
        return false;
    }
    s.panes.computers.add_here.methods.offered = Some(email);
    true
}

type Output = Option<(Option<i32>, Vec<u8>)>;

async fn probe<F>(previous: Option<Checked>, answer: impl Fn(Vec<String>) -> F) -> Checked
where
    F: Future<Output = Output>,
{
    let until = tokio::time::Instant::now() + WAIT;
    let read = |args| {
        let answer = answer(args);
        async move { tokio::time::timeout_at(until, answer).await.ok().flatten() }
    };
    let version = async {
        let (exit, mut stdout) = read(vec!["--version".into()]).await?;
        stdout.truncate(stdout.trim_ascii_end().len());
        (exit == Some(0) && !stdout.is_empty()).then_some(stdout)
    };
    let methods = || async {
        let offered = read(said::methods_args())
            .await
            .and_then(|(exit, stdout)| said::email_offered(exit, &stdout));
        if offered.is_none() {
            alfonso_core::log_line!("account login: sign-in methods could not be read");
        }
        offered.unwrap_or(false)
    };
    match previous {
        None => {
            let (version, email) = tokio::join!(version, methods());
            Checked { version, email }
        }
        Some(previous) => {
            let version = version.await;
            if version.is_none() || version == previous.version {
                previous
            } else {
                Checked {
                    version,
                    email: methods().await,
                }
            }
        }
    }
}
