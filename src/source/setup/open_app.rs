//! Opens the installed Alfonso from the setup program: right after a first
//! install through the `ck` that the program fetched, and on a computer that
//! had CortexKit already through the installed `ck`, or on macOS through the
//! system. What was started carries on if the program closes, but its answer
//! only belongs to the page and window that asked for it.

use std::io;
#[cfg(any(not(test), unix))]
use std::process::Stdio;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use alfonso_core::doctor::inputs::System;
use alfonso_core::panes::setup::open_app::Page;
#[cfg(not(test))]
use alfonso_core::setup::inputs::Ck;
#[cfg(not(test))]
use alfonso_core::setup::open_app::LIMIT;
use alfonso_core::setup::open_app::{self, Answer, Start, Way};
use tokio::io::{AsyncRead, AsyncReadExt};
#[cfg(any(not(test), unix))]
use tokio::process::{Child, Command};
#[cfg(any(not(test), unix))]
use tokio::time::{Instant, timeout_at};

#[cfg(not(test))]
use super::live_only;
use super::{Data, Driver, Live, Run, Shown, WindowId};
#[cfg(not(test))]
use crate::source::ck;
use crate::source::place::{SYSTEM, homes};

const MAX_OUTPUT: u64 = 64 * 1024;

/// The page a try to open Alfonso was pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    /// The last page of the setup run with this number.
    Run(u64),
    /// The page of a computer that has CortexKit already.
    SetUpAlready,
}

pub(super) struct Opening {
    owner: WindowId,
    on: On,
    answers: Receiver<Answer>,
}

/// What a test sees started, and how it answers in its place.
#[cfg(test)]
pub(crate) struct OpenRequest {
    pub(crate) start: Start,
    pub(crate) reply: tokio::sync::oneshot::Sender<Reply>,
}

#[cfg(test)]
pub(crate) enum Reply {
    /// What was started wrote these bytes and ended with this exit code.
    /// macOS, opening the app itself, gives 0 once it is open.
    Ended(Vec<u8>, Option<i32>),
    /// There is no installed `ck` to start.
    NoCk,
}

impl Driver {
    #[cfg(test)]
    pub(crate) fn open_pending(&self) -> bool {
        self.opening.is_some()
    }

    fn system(&self) -> System {
        #[cfg(test)]
        if let Some(system) = self.plays_system {
            return system;
        }
        SYSTEM
    }

    /// Starts once per admitted press, for the last page while a setup is
    /// shown and else for the page of a computer that has CortexKit already.
    /// Keep the receiver even if the page goes away, so a new page can't
    /// start a second open while one runs.
    pub(crate) fn start_open(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        owner: WindowId,
    ) -> bool {
        if self.opening.is_some() || !run.is_setup() || run.looks_only() {
            return false;
        }
        let Some(live) = live else { return false };
        let (on, way, page) = match Shown::peek(&data.setup).as_ref() {
            Some(read) => {
                let Some(way) = read.way_to_open() else {
                    return false;
                };
                (On::Run(read.run), way, &read.open_app)
            }
            None => (
                On::SetUpAlready,
                Way::Installed,
                Shown::peek(&data.open_installed),
            ),
        };
        if page.open_label().is_none() {
            return false;
        }
        let system = self.system();
        let (data_home, home) = homes();
        let there = |path: &str| std::path::Path::new(path).exists();
        let start = way.start(system, data_home.as_deref(), home.as_deref(), there);
        let (send, answers) = channel();
        let wake = live.poll_waker();
        if !self.launch(live, run, system, start, move |answer| {
            let _ = send.send(answer);
            wake();
        }) {
            return false;
        }
        self.opening = Some(Opening { owner, on, answers });
        show(data, on, Page::Opening);
        true
    }

    #[cfg(test)]
    fn launch(
        &self,
        live: &Live,
        _run: Run,
        system: System,
        start: Option<Start>,
        deliver: impl FnOnce(Answer) + Send + 'static,
    ) -> bool {
        let (Some(stub), Some(start)) = (&self.open_stub, start) else {
            return false;
        };
        let after_setup = matches!(start, Start::FetchedCk(_));
        let (reply, result) = tokio::sync::oneshot::channel();
        let _ = stub.send(OpenRequest { start, reply });
        live.runtime.spawn(async move {
            let answer = match result.await {
                Ok(Reply::Ended(bytes, code)) if after_setup => {
                    decode(read_stdout(bytes.as_slice()).await.ok(), code)
                }
                Ok(Reply::Ended(_, code)) => Answer::installed(system, code == Some(0)),
                Ok(Reply::NoCk) => Answer::not_complete(),
                Err(_) => open_app::read(&[], None),
            };
            deliver(answer);
        });
        true
    }

    #[cfg(not(test))]
    fn launch(
        &self,
        live: &Live,
        run: Run,
        system: System,
        start: Option<Start>,
        deliver: impl FnOnce(Answer) + Send + 'static,
    ) -> bool {
        live_only(run, || {
            // Start the child before handling another press, so Close cannot
            // quit the program with an admitted open still waiting to start.
            let spawn = |mut command: Command, stdout| {
                let _enter = live.runtime.enter();
                ck::spawn(pipes(&mut command, stdout)).ok()
            };
            let deadline = Instant::now() + LIMIT;
            match start {
                Some(Start::FetchedCk(args)) => {
                    // It opens Alfonso from the folder that goes with it.
                    let fetched = ck::fetched::here();
                    let child = fetched
                        .as_ref()
                        .and_then(|ck| spawn(ck.command(args), Stdio::piped()));
                    live.runtime.spawn(async move {
                        let reply = match child {
                            Some(child) => wait_for_reply(child, deadline).await,
                            None => open_app::read(&[], None),
                        };
                        drop(fetched);
                        #[cfg(windows)]
                        if reply == Answer::Opened {
                            finish_windows_setup().await;
                        }
                        deliver(reply);
                    });
                }
                Some(Start::InstalledCk(args)) => {
                    let child = ck::find_the(Ck::Installed)
                        .ok()
                        .and_then(|path| spawn(ck::command(&path, args), Stdio::null()));
                    live.runtime.spawn(async move {
                        deliver(match child {
                            Some(child) => {
                                Answer::installed(system, wait_for_exit(child, deadline).await)
                            }
                            None => Answer::not_complete(),
                        });
                    });
                }
                #[cfg(target_os = "macos")]
                Some(Start::Bundle(path)) => {
                    // The request goes out here, before another press; only
                    // its answer is waited for.
                    let answer = alfonso_open_with::open_app(std::path::Path::new(&path));
                    std::thread::spawn(move || {
                        let opened = match answer.recv_timeout(LIMIT) {
                            Ok(Ok(())) => true,
                            Ok(Err(error)) => {
                                alfonso_core::log_line!("setup: open the installed app: {error}");
                                false
                            }
                            Err(error) => {
                                alfonso_core::log_line!(
                                    "setup: macOS gave no answer to opening the app: {error}"
                                );
                                false
                            }
                        };
                        deliver(Answer::installed(system, opened));
                    });
                }
                // Only macOS opens the bundle itself.
                _ => deliver(Answer::installed(system, false)),
            }
        })
        .is_some()
    }

    /// Applies a refusal to the page that asked. Returns true if that page
    /// opened Alfonso and can quit instead. `shown` is whether the window
    /// shows the sheet of a setup.
    pub(crate) fn take_open(&mut self, data: &mut Data, owner: WindowId, shown: bool) -> bool {
        let Some(opening) = &self.opening else {
            return false;
        };
        if opening.owner != owner {
            return false;
        }
        let answer = match opening.answers.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => open_app::read(&[], None),
        };
        let on = opening.on;
        self.opening = None;
        let waiting = match on {
            On::Run(run) => {
                shown
                    && Shown::peek(&data.setup)
                        .as_ref()
                        .is_some_and(|read| read.run == run && read.open_app == Page::Opening)
            }
            On::SetUpAlready => !shown && *Shown::peek(&data.open_installed) == Page::Opening,
        };
        if let Answer::NotOpened(refusal) = &answer {
            alfonso_core::log_line!(
                "setup: Alfonso wasn't opened: {}",
                refusal.said.as_ref().unwrap_or(&refusal.sentence)
            );
        }
        if !waiting {
            return false;
        }
        match answer {
            Answer::Opened => true,
            Answer::NotOpened(refusal) => {
                show(
                    data,
                    on,
                    Page::NotOpened {
                        sentence: refusal.sentence,
                        next: refusal.next,
                    },
                );
                false
            }
        }
    }
}

fn show(data: &mut Data, on: On, page: Page) {
    match on {
        On::Run(_) => data.setup.as_mut().expect("setup is shown").open_app = page,
        On::SetUpAlready => *data.open_installed = page,
    }
}

#[cfg(any(not(test), unix))]
fn pipes(command: &mut Command, stdout: Stdio) -> &mut Command {
    command
        .stdin(Stdio::null())
        .stdout(stdout)
        // Close quits Setup without cancelling the open. The command ends
        // on its own and writes its answer last, after opening Alfonso.
        .kill_on_drop(false)
}

#[cfg(any(not(test), unix))]
async fn wait_for_reply(mut child: Child, deadline: Instant) -> Answer {
    let answer = timeout_at(deadline, async {
        let stdout = read_stdout(child.stdout.take().expect("ck's stdout is piped")).await?;
        let status = child.wait().await?;
        Ok::<_, io::Error>(decode(Some(stdout), status.code()))
    })
    .await;
    if let Ok(Ok(answer)) = answer {
        answer
    } else {
        // Reap the child before letting the page offer another open.
        let _ = child.kill().await;
        open_app::read(&[], None)
    }
}

/// Whether the installed `ck` ended by itself in time and says it opened
/// the app, which is all its exit code tells.
#[cfg(any(not(test), unix))]
async fn wait_for_exit(mut child: Child, deadline: Instant) -> bool {
    match timeout_at(deadline, child.wait()).await {
        Ok(status) => {
            let code = status.ok().and_then(|status| status.code());
            alfonso_core::log_line!("setup: ck app open ended (exit {code:?})");
            code == Some(0)
        }
        Err(_) => {
            // Reap the child before letting the page offer another open.
            let _ = child.kill().await;
            false
        }
    }
}

async fn read_stdout(stdout: impl AsyncRead + Unpin) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stdout.take(MAX_OUTPUT).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

#[cfg(all(windows, not(test)))]
async fn finish_windows_setup() {
    use alfonso_core::setup::program;
    let (data, home) = homes();
    let places = program::app_places(System::Windows, data.as_deref(), home.as_deref());
    if let Some(path) = places.into_iter().next() {
        // Window enumeration reads program paths. Neither the UI nor the
        // daemon reader should have to wait for the filesystem.
        let _ = tokio::task::spawn_blocking(move || {
            alfonso_launcher::finish_setup(std::path::Path::new(&path));
        })
        .await;
    }
}

fn decode(bytes: Option<Vec<u8>>, code: Option<i32>) -> Answer {
    // At the cap we may have only a prefix, which must not count as a reply.
    let bytes = bytes.filter(|bytes| (bytes.len() as u64) < MAX_OUTPUT);
    open_app::read(bytes.as_deref().unwrap_or_default(), code)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn run(test: impl Future<Output = ()>) {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(test);
    }

    fn sh(script: &str, stdout: Stdio) -> Child {
        pipes(Command::new("/bin/sh").args(["-c", script]), stdout)
            .spawn()
            .unwrap()
    }

    #[test]
    fn setup_open_app_deadline_kills_a_child_with_stdout_still_open() {
        run(async {
            let child = sh("exec sleep 30", Stdio::piped());
            let start = Instant::now();
            let answer = wait_for_reply(child, start).await;
            assert_eq!(answer, open_app::read(&[], None));
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "the deadline didn't stop the child"
            );
        });
    }

    #[test]
    fn setup_open_app_only_a_clean_exit_in_time_opened_the_installed_app() {
        run(async {
            let soon = || Instant::now() + std::time::Duration::from_secs(20);
            assert!(wait_for_exit(sh("exit 0", Stdio::null()), soon()).await);
            assert!(!wait_for_exit(sh("exit 1", Stdio::null()), soon()).await);
            let start = Instant::now();
            assert!(!wait_for_exit(sh("exec sleep 30", Stdio::null()), start).await);
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "the deadline didn't stop the child"
            );
        });
    }
}
