//! Reads the local removal review and follows an authorized command's receipt.
//! The receipt belongs to the project, not the window that sent the command.

use super::*;
use alfonso_core::{
    magic_context::removed::leftovers::{self, Answer, LocalReview, Progress},
    wire::{
        commands::magic_context::{MODULE, PROJECT_LEFTOVERS_DELETE},
        projects::{
            Request,
            removal::{reads, review, roster, status},
        },
    },
};

const WAKE: WakeKey = WakeKey::new(0x4D43_4C45_4654_4F56);
const STATUS_INTERVAL: f64 = 2.;
const REVIEW_FAILED: &str = "Couldn’t read what can be deleted on this computer.";
const DELETE_FAILED: &str = "Couldn’t finish deleting everything you reviewed.";
const CHECKING: &str = "Checking what was deleted…";

#[derive(Default)]
pub(in crate::source::magic_context) struct Driver {
    epoch: Option<u64>,
    asked: BTreeSet<String>,
    renewed: BTreeSet<String>,
    tracking: BTreeMap<String, Tracking>,
}

struct Tracking {
    review: LocalReview,
    id: String,
    next: Option<f64>,
    sent: bool,
}

pub(in crate::source::magic_context) enum Read {
    Computer {
        project: String,
        epoch: u64,
    },
    Review {
        project: String,
        computer: String,
        epoch: u64,
    },
    Status {
        project: String,
        id: String,
        epoch: u64,
    },
}

impl Read {
    pub(in crate::source::magic_context) fn epoch(&self) -> u64 {
        match self {
            Self::Computer { epoch, .. }
            | Self::Review { epoch, .. }
            | Self::Status { epoch, .. } => *epoch,
        }
    }

    pub(in crate::source::magic_context) fn request(&self) -> Request {
        match self {
            Self::Computer { .. } => roster::this_computer_read(),
            Self::Review { project, .. } => reads::magic_context_review(project),
            Self::Status { id, .. } => reads::magic_context_status(id),
        }
    }
}

fn driver(s: &mut App) -> &mut Driver {
    &mut s.data.magic_context_driver.removed.delete
}

fn epoch(s: &App) -> Option<u64> {
    #[cfg(test)]
    if s.data.magic_context_driver.calls.is_some() {
        return Some(0);
    }
    Some(s.live.as_ref()?.consumer.get()?.current_epoch())
}

pub(in crate::source::magic_context) fn link(s: &mut App) -> bool {
    let epoch = epoch(s);
    let driver = driver(s);
    if driver.epoch == epoch {
        return false;
    }
    driver.epoch = epoch;
    driver.asked.clear();
    driver.renewed.clear();
    for tracking in driver.tracking.values_mut() {
        tracking.sent = false;
    }
    // Neither a review nor a declaration from another connection can ready
    // the hold on the current one. Receipts, in contrast, are durable.
    for (_, plans) in &mut s.data.magic_context_driver.plans {
        plans.remove(&Slot::Leftovers);
    }
    for window in s.windows.ids() {
        let now = crate::gate::now(s);
        change_view(&mut s.windows, window, |view| {
            let Some(dispatch) = view.commands.get_mut(&Slot::Leftovers) else {
                return false;
            };
            dispatch.show(None, [], now);
            true
        });
    }
    apply_place(&mut s.data.magic_context, |held| {
        let mut changed = false;
        for page in held.leftovers.values_mut() {
            changed |= page.review.take().is_some();
        }
        changed
    })
}

pub(crate) fn declared(seen: Seen<'_>) -> bool {
    seen.view
        .commands
        .get(&Slot::Leftovers)
        .and_then(|dispatch| dispatch.list())
        .is_some_and(|list| {
            list.commands.iter().any(|row| {
                row.module == MODULE
                    && row.command.id == PROJECT_LEFTOVERS_DELETE
                    && row.command.effects == ["destroys"]
            })
        })
}

pub(in crate::source::magic_context) fn plan(seen: Seen<'_>) -> Option<Plan> {
    let project = seen.project()?;
    if !seen.held.removed.confirmed(project) {
        return None;
    }
    let request = seen
        .held
        .leftovers
        .get(project)
        .filter(|page| !page.busy)
        .and_then(|page| page.review.as_ref())
        .and_then(|review| review.request(project));
    Some((
        Target::Leftovers(project.into()),
        request.into_iter().collect(),
    ))
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) {
    let Some(epoch) = epoch(s) else { return };
    let mut due = Vec::new();
    for window in page_windows(s) {
        let seen = Seen {
            held: &s.data.magic_context,
            view: view_of(s, window),
        };
        let Some(project) = seen.project().filter(|id| seen.held.removed.confirmed(id)) else {
            continue;
        };
        if declared(seen) {
            let project = project.to_owned();
            let driver = driver(s);
            if !driver.tracking.contains_key(&project) && driver.asked.insert(project.clone()) {
                due.push(Read::Computer { project, epoch });
            }
        }
    }
    let now = shared_clock::now(s, tx);
    let mut wake = f64::INFINITY;
    for (project, track) in &mut driver(s).tracking {
        if let Some(at) = track.next.filter(|_| !track.sent) {
            if at <= now.seconds() {
                track.sent = true;
                due.push(Read::Status {
                    project: project.clone(),
                    id: track.id.clone(),
                    epoch,
                });
            } else {
                wake = wake.min(at);
            }
        }
    }
    tx.wake_at_key(WAKE, now.wake(wake));
    for read in due {
        send(s, Token::Leftovers(read));
    }
}

pub(in crate::source::magic_context) fn read_answered(
    s: &mut App,
    read: Read,
    reply: Result<Vec<u8>, CallError>,
    tx: &Tx,
) -> bool {
    if Some(read.epoch()) != epoch(s) {
        return false;
    }
    match read {
        Read::Computer { project, epoch } => {
            if let Some(computer) = reply
                .ok()
                .and_then(|bytes| roster::this_computer(&bytes).ok())
            {
                send(
                    s,
                    Token::Leftovers(Read::Review {
                        project,
                        computer: computer.id,
                        epoch,
                    }),
                );
                false
            } else {
                put_review(s, project, None)
            }
        }
        Read::Review {
            project, computer, ..
        } => {
            let review = reply
                .ok()
                .and_then(|bytes| {
                    review::decode(review::Owner::MagicContext, &bytes, &computer).ok()
                })
                .and_then(LocalReview::from_review);
            put_review(s, project, review)
        }
        Read::Status { project, id, .. } => {
            let next = shared_clock::now(s, tx).seconds() + STATUS_INTERVAL;
            let Some(track) = driver(s)
                .tracking
                .get_mut(&project)
                .filter(|track| track.id == id)
            else {
                return false;
            };
            track.sent = false;
            track.next = Some(next);
            match reply
                .ok()
                .and_then(|bytes| status::decode(&bytes, track.review.computer(), &id).ok())
                .map(|status| track.review.status(status))
            {
                Some(Progress::Finished { kept, refused }) => {
                    let shares = track.review.shares();
                    driver(s).tracking.remove(&project);
                    refresh_lists(s, &project);
                    driver(s).asked.remove(&project);
                    finish(
                        s,
                        &project,
                        shares,
                        match (kept, refused) {
                            (0, false) => None,
                            (0, true) => Some(DELETE_FAILED.into()),
                            (_, _) => Some(leftovers::kept_words(kept)),
                        },
                        true,
                    )
                }
                _ => false,
            }
        }
    }
}

fn put_review(s: &mut App, project: String, review: Option<LocalReview>) -> bool {
    if !s.data.magic_context.removed.confirmed(&project) {
        driver(s).asked.remove(&project);
        return false;
    }
    apply_place(&mut s.data.magic_context, |held| {
        let page = held.leftovers.entry(project).or_default();
        if review.is_none() {
            page.notice = Some(REVIEW_FAILED.into());
        }
        page.review = review;
        true
    })
}

pub(in crate::source::magic_context) fn preview_answered(
    s: &mut App,
    read: &PreviewRead,
    preview: &commands::Preview,
) -> bool {
    let commands::Subject::Project { project_id } = &read.params.subject else {
        return false;
    };
    let review = s
        .data
        .magic_context
        .leftovers
        .get(project_id)
        .and_then(|page| page.review.as_ref());
    if review
        .and_then(|review| review.request(project_id))
        .as_ref()
        != Some(&read.params)
    {
        return false;
    }
    match (preview.available, preview.reason.as_deref()) {
        (false, Some("project_exists")) => project_exists(s, project_id),
        (false, Some("review_expired")) => expired(s, project_id),
        (true, _) => {
            driver(s).renewed.remove(project_id);
            false
        }
        _ => false,
    }
}

fn expired(s: &mut App, project: &str) -> bool {
    let driver = driver(s);
    let retry = driver.renewed.insert(project.into());
    if retry {
        driver.asked.remove(project);
    }
    finish(
        s,
        project,
        false,
        (!retry).then(|| REVIEW_FAILED.into()),
        true,
    )
}

fn project_exists(s: &mut App, project: &str) -> bool {
    refresh_lists(s, project);
    crate::source::projects::outdated(&mut s.data);
    for window in s.windows.ids() {
        if crate::magic_context::is_leftovers_question(
            s.windows.get(window).dialog.as_ref(),
            project,
        ) {
            s.close_dialog(window);
        }
    }
    finish(
        s,
        project,
        false,
        Some(leftovers::PROJECT_EXISTS.into()),
        true,
    )
}

fn refresh_lists(s: &mut App, project: &str) {
    s.data.magic_context_driver.removed.read_again();
    let driver = &mut s.data.magic_context_driver;
    for hint in [
        WatchChange::Memories {
            level: memories::Level::Project,
            owner: project.into(),
        },
        WatchChange::Notes {
            project: project.into(),
            session: None,
        },
    ] {
        for read in driver.wanted.for_hint(&hint) {
            queue(driver, read);
        }
    }
    s.wake_for_poll();
}

pub(in crate::source::magic_context) fn begin(
    s: &mut App,
    window: WindowId,
    request: &AppRunRequest,
) -> Option<u64> {
    let commands::Subject::Project { project_id } = &request.subject else {
        return None;
    };
    let epoch = epoch(s)?;
    if Some(epoch) != driver(s).epoch || !s.data.magic_context.removed.confirmed(project_id) {
        return None;
    }
    let review = s
        .data
        .magic_context
        .leftovers
        .get(project_id)
        .and_then(|page| page.review.clone())?;
    let driver = driver(s);
    if driver.tracking.contains_key(project_id) {
        return None;
    }
    driver.tracking.insert(
        project_id.clone(),
        Tracking {
            review,
            id: request.request_id.clone(),
            next: None,
            sent: false,
        },
    );
    apply_place(&mut s.data.magic_context, |held| {
        let page = held.leftovers.entry(project_id.clone()).or_default();
        page.busy = true;
        page.notice = None;
        page.kept_shared = false;
        true
    });
    s.close_dialog(window);
    Some(epoch)
}

pub(in crate::source::magic_context) fn run_answered(
    s: &mut App,
    window: WindowId,
    run: &AppRunRequest,
    result: Result<&commands::RunReply, &commands::Failure>,
) -> bool {
    let commands::Subject::Project { project_id } = &run.subject else {
        return false;
    };
    let Some(track) = driver(s)
        .tracking
        .get_mut(project_id)
        .filter(|track| track.id == run.request_id)
    else {
        return false;
    };
    let answer = leftovers::answer(result);
    if matches!(answer, Answer::Applied | Answer::Follow) {
        track.next = Some(0.);
        if answer == Answer::Applied {
            refresh_lists(s, project_id);
            // The reply says it finished. Read the receipt for the number of
            // changed items kept, but don’t keep the page in progress for it.
            return finish(s, project_id, false, None, true);
        }
        return apply_place(&mut s.data.magic_context, |held| {
            let page = held.leftovers.entry(project_id.clone()).or_default();
            page.deleting = result.is_ok_and(|reply| reply.outcome == "started");
            page.notice = (!page.deleting).then(|| CHECKING.into());
            true
        });
    }
    driver(s).tracking.remove(project_id);
    match answer {
        Answer::Exists => project_exists(s, project_id),
        Answer::Expired => {
            let changed = expired(s, project_id);
            if s.windows.has(window)
                && visible(s, window)
                && s.windows.get(window).dialog.is_none()
                && s.magic_context(window).project() == Some(project_id.as_str())
                && let Some(question) =
                    crate::magic_context::delete_all_question(s.magic_context(window))
            {
                s.open_dialog(window, question);
            }
            changed
        }
        Answer::Declined => finish(s, project_id, false, None, false),
        Answer::Refused => finish(s, project_id, false, Some(DELETE_FAILED.into()), false),
        _ => unreachable!("an unsettled or applied outcome follows its receipt"),
    }
}

fn finish(s: &mut App, project: &str, shares: bool, notice: Option<String>, clear: bool) -> bool {
    apply_place(&mut s.data.magic_context, |held| {
        let page = held.leftovers.entry(project.into()).or_default();
        if clear {
            page.review = None;
        }
        page.busy = false;
        page.deleting = false;
        page.notice = notice;
        page.kept_shared = shares;
        true
    })
}

pub(in crate::source::magic_context) async fn call_once(
    consumer: &subc_client_rs::SubcConsumer,
    epoch: u64,
    params: &Value,
) -> Result<Vec<u8>, CallError> {
    let check = || {
        (consumer.current_epoch() == epoch)
            .then_some(())
            .ok_or_else(reads::another_connection)
    };
    check()?;
    let (target, identity, body) = wire::request(Op::OccipitalCommandsRun, params);
    let mut options = wire::call_options();
    options.timeout = commands::RUN_TIMEOUT;
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    check()?;
    consumer.request(&route, body, options).await
}
