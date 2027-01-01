use alfonso_core::wire::{
    Op,
    projects::{ApprovalState, Failure, FolderProblem, Listing, PackState},
};

use crate::{
    shown::Shown,
    source::first_reads::Place as First,
    source::project_files::{self as files, Asked, Event as FilesEvent, Pairing, Step},
    source::projects::{self as source, Domains, Event, ListRead, Owed, Read},
};

use super::actions::{
    Sight, detail_project, dispatch_write, known, owner, session_of, to, transfer_computers,
};
use super::*;

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    // The form goes with the window it was open in, unless it is sending.
    if s.panes
        .projects
        .form
        .as_ref()
        .is_some_and(|form| !s.windows.has(form.window))
        && !matches!(
            s.panes.projects.sending,
            Some(Target::Form(_) | Target::PairedForm(..))
        )
    {
        s.panes.projects.form = None;
    }
    // A paired workspace folder's review goes with its window too, unless
    // its change is out.
    if s.panes
        .projects
        .folder_review
        .as_ref()
        .is_some_and(|review| !s.windows.has(review.window))
        && s.panes.projects.paired_out.is_none()
    {
        s.panes.projects.folder_review = None;
    }
    // The pack question goes with its window too, unless its change is out.
    if let Some(question) = s.panes.projects.pack_question.as_ref()
        && !s.windows.has(question.window)
        && s.panes.projects.sending.as_ref() != Some(&Target::Pack(question.project.clone()))
    {
        s.panes.projects.pack_question = None;
    }
    if s.panes
        .projects
        .rebind_review
        .as_ref()
        .is_some_and(|review| {
            !s.windows.has(review.window) || super::visible(s, review.window) != Some(review.pane)
        })
    {
        s.panes.projects.rebind_review = None;
    }
    // And the pack picker, which sends nothing itself.
    if s.panes
        .projects
        .pack_picker
        .as_ref()
        .is_some_and(|picker| !s.windows.has(picker.window))
    {
        s.panes.projects.pack_picker = None;
    }
    // The list stays visible while any window shows it, whichever window's
    // frame runs this poll: asking the polling window alone marked it
    // hidden on every frame of a window that shows something else, which
    // started a new visit and dropped a folder the person had picked.
    let visible = s
        .windows
        .ids()
        .into_iter()
        .any(|window| visible(s, window).is_some());
    // The Artifacts place's No workspace bucket reads the projects that the
    // registry places in no workspace. When a window begins to show it, the
    // registry is read again, once for every window, so a project moved
    // since or a read that failed is caught. Nothing reads it again while
    // it stays in sight beyond the reads that already follow a change the
    // person makes to a project or workspace.
    if crate::panes::artifacts::registry_entered(s) && source::connected(s) {
        let held = &s.data.projects;
        if held.list_pending.is_none() && (held.registry.is_some() || held.failed) {
            Shown::quiet(&mut s.data.projects).refresh_due = true;
        }
    }
    let changed = arrivals(s, tx)
        | super::removal::settle(s)
        | super::removal::live::poll(s, tx)
        | super::kind::settle(s)
        | rebuild_domain_menu(s, tx)
        | super::computers::poll(s)
        | super::paired::settle(s)
        | super::paired_folders::settle(s)
        | super::paired::keep_review(s)
        | super::paired::forget_made(s)
        | super::browse::poll(s, tx)
        | super::locate::settle(s)
        | transfer_settle(s)
        | super::folders::poll(s, tx)
        // Last, over what the others left.
        | super::paired::follow_offers(s);
    super::come_back::poll(s);
    if !visible {
        if s.panes.projects.visible {
            let held = Shown::quiet(&mut s.panes.projects);
            held.visible = false;
            held.visit += 1;
            if held.folder_sent.is_some() {
                s.panes.projects.folder_sent = None;
            }
            // A rename field belongs to one visit too, unless its name is
            // on its way.
            if s.panes.projects.renaming.as_ref().is_some_and(|renaming| {
                s.panes.projects.sending != Some(Target::Name(renaming.project.clone()))
            }) {
                s.panes.projects.renaming = None;
            }
            // A question and the packs to go back to belong to one visit.
            if s.panes.projects.pack_question.is_some() || !s.panes.projects.had_packs.is_empty() {
                let state = &mut *s.panes.projects;
                state.pack_question = None;
                state.had_packs.clear();
            }
            if s.data.projects.domains != Domains::Closed {
                s.data.projects.domains = Domains::Closed;
            }
            if s.panes.projects.pack_picker.is_some() {
                s.panes.projects.pack_picker = None;
            }
            if s.panes.projects.handover.is_some() {
                s.panes.projects.handover = None;
            }
        }
        // New Alfonso's steps list the workspaces and their projects from the
        // registry while no window shows this place, Analytics' Budgets names
        // every project from it, as Overview and Explore do, a hire form
        // waits on it for the folders its project's Alfonso can start in, the
        // Artifacts place reads the projects it lists with no workspace, and
        // the rail's Filter and sort names the workspaces and projects no
        // Alfonso works in yet. A card that asks to change one project's
        // settings names that project.
        if (s.data.first_reads.needs_call(First::Projects)
            || crate::panes::commands::new_alfonso::wants_registry(s)
            || crate::panes::analytics::budgets::in_sight(s)
            || crate::panes::analytics::wants_registry(s)
            || crate::dialog::hire::wants_registry(s)
            || crate::panes::artifacts::wants_registry(s)
            || crate::rail::panel::wants_registry(s)
            || crate::panes::ask_dialog::settings_card::wants_registry(s))
            && source::connected(s)
        {
            read_list(s);
        }
        return changed;
    }
    if !s.panes.projects.visible {
        Shown::quiet(&mut s.panes.projects).visible = true;
    }
    // A window driven by a script still reads when it has a link, so what it shows
    // is the list the computer really has. Its writes are stopped at the input
    // gate, not here.
    if !source::connected(s) {
        return changed;
    }

    read_list(s);
    transfer_reads(s);
    if s.data.projects.domains == Domains::Due {
        let visit = s.panes.projects.visit;
        s.data.projects.domains = Domains::Waiting(visit);
        source::read(s, Read::Defaults(visit));
        source::read(s, Read::Kinds(visit));
    }
    if let Some(Selection::Project { row, .. }) = selection(s, tx.window_key())
        && let Some(id) = row.project.id().map(str::to_owned)
    {
        let project_folder = rules::folders(row.project)
            .first()
            .map(|folder| folder.path.to_owned());
        let now = crate::gate::now(s);
        let held = Shown::quiet(&mut s.data.projects);
        let epoch = held.facts_epoch;
        // Each is read once a list, and again after a pause when that failed.
        let mut goes = |first: bool, owed: Owed| {
            let goes = first || held.again.is_due(&owed, now);
            if goes {
                held.again.begin(&owed);
            }
            goes
        };
        let domain = project_folder.filter(|_| {
            let first = held.requested_domains.insert(id.clone());
            goes(first, Owed::Domain(id.clone()))
        });
        let first = held.requested_packs.insert(id.clone());
        let pack = goes(first, Owed::Pack(id.clone()));
        // A project with no pack of its own shows the pack it falls back to,
        // which only the preview of a clear names.
        let unset = held.facts.packs.get(&id);
        let default = unset.is_some_and(|read| read.state == PackState::Unset) && {
            let first = held.requested_defaults.insert(id.clone());
            goes(first, Owed::Default(id.clone()))
        };
        if let Some(folder) = domain {
            source::read(s, Read::Domain(epoch, id.clone(), folder));
        }
        if default {
            source::read(s, Read::Default(epoch, id.clone()));
        }
        if pack {
            source::read(s, Read::Pack(epoch, id));
        }
    }
    super::packs::handed_over(s, tx);
    if let Some(question) = s
        .panes
        .projects
        .pack_question
        .as_ref()
        .filter(|question| !question.asked)
    {
        let target = question.offer.target().cloned();
        let read = Read::Preview(question.number, question.project.clone(), target);
        Shown::quiet(&mut s.panes.projects)
            .pack_question
            .as_mut()
            .expect("checked the question")
            .asked = true;
        source::read(s, read);
    }
    super::kind::ask(s);
    changed
}

/// Starts the registry's read when one is due and none is on its way: the
/// first one, one a change asked for, and after a failure, over a new
/// connection or when the person comes back to it the same list once more. Every place that needs the list
/// calls this while it is in sight, so a read that failed is made again for
/// all of them by one rule.
pub(super) fn read_list(s: &mut App) {
    let held = &s.data.projects;
    if held.list_pending.is_some() {
        return;
    }
    let again = held.outdated
        || s.data.first_reads.needs_call(First::Projects)
        || held.again.is_due(&Owed::List, crate::gate::now(s));
    let next = if held.refresh_due {
        Some(ListRead::Refresh)
    } else if let Some(form) = s.panes.projects.form.as_ref()
        && form.list(s).is_none()
    {
        Some(ListRead::Form(form.read))
    } else if held.registry.is_none() && !held.failed {
        Some(ListRead::Initial)
    } else if again {
        Some(ListRead::Again)
    } else if held.check_due {
        Some(ListRead::Check)
    } else {
        None
    };
    if let Some(next) = next {
        s.data.first_reads.asked(First::Projects);
        let now = crate::gate::now(s);
        Shown::quiet(&mut s.panes.projects).looks.reading();
        // The folder's Check again button dims while this read is out.
        let held = if next == ListRead::Check {
            &mut *s.data.projects
        } else {
            Shown::quiet(&mut s.data.projects)
        };
        held.list_begun = Some(now);
        held.list_pending = Some(next);
        held.outdated = false;
        held.check_due = false;
        held.again.begin(&Owed::List);
        if next == ListRead::Refresh {
            held.refresh_due = false;
        }
        source::read(s, Read::List(next));
    }
}

/// Rebuilds the domain menu with the list that arrived, in the window
/// whose menu waits on it; drops the request once no window shows one.
fn rebuild_domain_menu(s: &mut App, tx: &mut Tx) -> bool {
    if !s.panes.projects.domain_menu_due {
        return false;
    }
    let anchored = |window: &crate::state::window::WindowState| {
        window
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to("projects-button-domain"))
    };
    let held_by = s
        .windows
        .ids()
        .into_iter()
        .find(|&window| anchored(s.windows.get(window)));
    if held_by.is_some() && held_by != s.windows.id(tx.window_key()) {
        return false;
    }
    // No draw reads the request.
    Shown::quiet(&mut s.panes.projects).domain_menu_due = false;
    if held_by.is_some()
        && let Some((id, present)) = s.panes.projects.domain_menu.clone()
    {
        actions::domain_menu(s, &id, present.as_deref(), tx);
    }
    true
}

fn arrivals(s: &mut App, tx: &mut Tx) -> bool {
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.projects).events);
    let changed = !events.is_empty();
    for event in events {
        match event {
            Event::RemovalPreview(number, result) => super::removal::previewed(s, number, result),
            Event::Removed(number, result) => super::removal::finished(s, number, result),
            Event::Review(event) => super::removal::live::arrived(s, event),
            Event::List(reason, result) => list_arrived(s, reason, result),
            Event::MayLocate(number, answer) => {
                let _ = answer.send(super::locate::may_send(s, number));
            }
            Event::Located(number, outcome) => super::locate::answered(s, number, outcome),
            Event::Domain(epoch, id, result) => {
                let reply = result.filter(|reply| reply.project_id == id);
                if fact_answered(s, epoch, Owed::Domain(id.clone()), reply.is_some())
                    && let Some(domain) = reply.and_then(|reply| reply.domain)
                    && s.data.projects.facts.domains.get(&id) != Some(&domain)
                {
                    s.data.projects.facts.domains.insert(id, domain);
                }
            }
            Event::Pack(epoch, id, result) => {
                let reply = result.filter(|reply| reply.project_id == id);
                if fact_answered(s, epoch, Owed::Pack(id.clone()), reply.is_some())
                    && let Some(reply) = reply
                    && s.data.projects.facts.packs.get(&id) != Some(&reply)
                {
                    s.data.projects.facts.packs.insert(id, reply);
                }
            }
            Event::Default(epoch, id, result) => {
                let reply = result.filter(|reply| reply.project_id == id);
                let answered = reply.is_some();
                let default = reply.and_then(|reply| reply.default);
                if fact_answered(s, epoch, Owed::Default(id.clone()), answered)
                    && s.data.projects.facts.defaults.get(&id) != Some(&default)
                {
                    s.data.projects.facts.defaults.insert(id, default);
                }
            }
            Event::Preview(number, id, result) => {
                if s.panes
                    .projects
                    .pack_question
                    .as_ref()
                    .is_some_and(|question| question.number == number && question.project == id)
                {
                    let answer = result.filter(|reply| reply.project_id == id);
                    s.panes
                        .projects
                        .pack_question
                        .as_mut()
                        .expect("checked the question")
                        .answer = Some(answer);
                }
            }
            Event::KindPreview(asked, reply) => super::kind::arrived(s, asked, reply),
            Event::Defaults(visit, list) => {
                let shown = s
                    .windows
                    .ids()
                    .into_iter()
                    .any(|window| visible(s, window).is_some());
                if s.data.projects.domains == Domains::Waiting(visit) && shown {
                    s.data.projects.domains = list.map_or(Domains::Failed, Domains::Ready);
                    // The domain menu that waited for the list is rebuilt
                    // by the poll of the window that shows it.
                    if s.panes.projects.domain_menu.is_some() {
                        Shown::quiet(&mut s.panes.projects).domain_menu_due = true;
                    }
                }
            }
            Event::Kinds(visit, answer) => {
                // The Catalog place reads the kinds too, for the kinds of
                // project its memory packs are for, so the answer is kept
                // whichever place is shown.
                if visit == s.panes.projects.visit {
                    s.data.projects.kinds = Some(answer);
                    if s.panes.projects.domain_menu.is_some() {
                        Shown::quiet(&mut s.panes.projects).domain_menu_due = true;
                    }
                }
            }
            Event::Written(pending, result) => written(s, pending, result),
            // A paired computer's change, and the folder browser's reads
            // there: what its reply says of folder approval stays with that
            // computer's own outcome, never with this computer's folders.
            Event::PairedWritten(attempt, pending, result) => {
                super::paired::written(s, attempt, pending, result, tx);
            }
            Event::MaySend(attempt, step, answer) => {
                // A workspace folder a new project's form asked for is
                // read afresh on that computer before it is set.
                let Some(answer) = super::folders::last_check(s, attempt, step, answer) else {
                    continue;
                };
                let may = super::paired::may_send(s, attempt, step);
                // A change no longer waiting takes no answer.
                let _ = answer.send(may);
            }
            Event::Browsed(browser, request, answer) => {
                super::browse::browsed(s, browser, request, answer, tx);
            }
        }
    }
    changed
}

/// Whether an answer about one project is to the read asked for with the list
/// of `epoch`, which is still the one held. `answered` false has it read again
/// after its pause.
fn fact_answered(s: &mut App, epoch: u64, owed: Owed, answered: bool) -> bool {
    if epoch != s.data.projects.facts_epoch {
        return false;
    }
    if answered {
        Shown::quiet(&mut s.data.projects).again.answered(&owed);
    } else {
        source::failed(s, owed);
    }
    true
}

fn list_arrived(s: &mut App, reason: ListRead, list: Option<Listing>) {
    if s.data.projects.list_pending == Some(ListRead::Check) {
        s.data.projects.list_pending = None;
    } else {
        Shown::quiet(&mut s.data.projects).list_pending = None;
    }
    if let ListRead::Form(read) = reason
        && s.panes
            .projects
            .form
            .as_ref()
            .is_some_and(|form| form.read == read)
    {
        s.data.projects.form_list = Some((read, list.clone().filter(complete)));
    }
    let answered = list.is_some();
    s.data.first_reads.answered(First::Projects, answered);
    if let Some(list) = list {
        let held = Shown::quiet(&mut s.data.projects);
        held.again.answered(&Owed::List);
        // An answer to a question from before the link changed, or before
        // something made the list out of date, says nothing about since.
        if !held.outdated {
            held.taken = held.list_begun;
        }
        if s.data.projects.failed {
            s.data.projects.failed = false;
        }
        if let Some(old) = s.data.projects.registry.as_ref() {
            let changed: Vec<_> = s
                .panes
                .projects
                .feedback
                .keys()
                .filter(|target| match target {
                    Target::Approval(path) => !approved(old, path) && approved(&list, path),
                    Target::Rebind(path) => list
                        .projects
                        .iter()
                        .flatten()
                        .flat_map(rules::folders)
                        .any(|folder| {
                            folder.path == path
                                && folder.record.is_some_and(|record| {
                                    record.identity
                                        == Some(alfonso_core::wire::projects::RootIdentity::Bound)
                                })
                        }),
                    Target::WorkspaceFolder(id) => {
                        workspace_root(old, id) != workspace_root(&list, id)
                            && workspace_root(&list, id).is_some()
                    }
                    _ => false,
                })
                .cloned()
                .collect();
            if !changed.is_empty() {
                let state = &mut *s.panes.projects;
                for key in changed {
                    state.feedback.remove(&key);
                }
            }
        }
        if s.data.projects.registry.as_ref() != Some(&list) {
            s.data.projects.registry = Some(list);
            Shown::quiet(&mut s.data.projects).lists += 1;
        }
        // The list now says what the workspace's folder is.
        if s.panes.projects.folder_sent.is_some()
            && !matches!(s.panes.projects.sending, Some(Target::WorkspaceFolder(_)))
        {
            s.panes.projects.folder_sent = None;
        }
    } else {
        source::failed(s, Owed::List);
        if !s.data.projects.failed {
            s.data.projects.failed = true;
        }
    }
    if reason == ListRead::Refresh || (reason == ListRead::Again && answered) {
        let held = Shown::quiet(&mut s.data.projects);
        held.facts_epoch += 1;
        held.requested_domains.clear();
        held.requested_packs.clear();
        held.requested_defaults.clear();
    }
    if reason == ListRead::Refresh {
        let held = Shown::quiet(&mut s.data.projects);
        if !held.facts.domains.is_empty()
            || !held.facts.packs.is_empty()
            || !held.facts.defaults.is_empty()
        {
            s.data.projects.facts.domains.clear();
            s.data.projects.facts.packs.clear();
            s.data.projects.facts.defaults.clear();
        }
    }
}

fn complete(list: &Listing) -> bool {
    list.projects.is_some() && list.workspaces.is_some()
}

fn approved(list: &Listing, path: &str) -> bool {
    list.projects
        .iter()
        .flatten()
        .flat_map(rules::folders)
        .any(|folder| folder.path == path && folder.state() == Some(ApprovalState::Approved))
}

fn workspace_root<'a>(list: &'a Listing, id: &str) -> Option<&'a str> {
    list.workspaces
        .iter()
        .flatten()
        .find(|row| row.workspace_id.as_deref() == Some(id))?
        .root
        .as_ref()?
        .as_deref()
}

fn written(s: &mut App, pending: Pending, result: Result<(), Failure>) {
    let Some(target) = s.panes.projects.sending.clone() else {
        return;
    };
    s.panes.projects.sending = None;
    if let Some(project) = pending.registered() {
        for folder in project.folder_approvals.iter().flatten() {
            if let Some(reason) = folder.reason.as_ref() {
                let key = (project.project_id.clone(), folder.root.clone());
                if s.data.projects.facts.folder_reasons.get(&key) != Some(reason) {
                    s.data
                        .projects
                        .facts
                        .folder_reasons
                        .insert(key, reason.clone());
                }
            }
        }
    }
    let succeeded = result.is_ok();
    let folder_missing = matches!(
        &result,
        Err(Failure::FolderNotApproved(FolderProblem::FolderMissing))
    );
    let cannot_ask_local = result.as_ref().is_err_and(Failure::cannot_ask);
    let unanswered = matches!(result, Err(Failure::Unanswered));
    let rebind = matches!(&target, Target::Rebind(_));
    let replaced = matches!(&result, Err(Failure::Refusal(code)) if code == "root_replaced");
    let prompt = s
        .data
        .operator_prompt_after_refusal(cannot_ask_local)
        .cloned();
    if cannot_ask_local {
        s.wake_for_poll();
    }
    let mut advanced = succeeded;
    let mut case_message = None;
    let mut case_first = None;
    let mut kind_message = None;
    let mut kind_first = None;
    let mut no_folder_message = None;
    if let Target::Form(number) = &target
        && let Some(form) = s
            .panes
            .projects
            .form
            .as_ref()
            .filter(|form| form.number == *number)
    {
        let is_workspace = matches!(form.kind, FormKind::Workspace);
        let step = pending.next_op();
        // A project with no folder that wasn't registered: the refusal says
        // whom and what it is about, by names the app holds.
        if form.no_folder
            && step == Some(Op::ProjectRegister)
            && let Err(failure) = &result
        {
            let id = pending.operation().map(|operation| operation.target);
            no_folder_message = super::no_folder::form_refusal(
                s,
                failure,
                form.project_name.text.trim(),
                id.as_deref(),
            );
        }
        let folder_refused = is_workspace
            && step == Some(Op::ProjectSetWorkspaceRoot)
            && matches!(result, Err(Failure::Refusal(_)));
        if succeeded || folder_refused {
            let owner = form.window;
            let pick = form.new_workspace.clone().map(Pick::Workspace).or_else(|| {
                pending
                    .registered()
                    .map(|row| Pick::Project(row.project_id.clone()))
            });
            if let Some(pick) = pick {
                if folder_refused && let Pick::Workspace(id) = &pick {
                    let first = format!(
                        "Workspace {} was added without its folder.",
                        form.workspace_name.text.trim()
                    );
                    let words =
                        alfonso_core::wire::projects::cannot_ask_words(&first, prompt.as_ref())
                            .into_owned();
                    let cannot_ask_first = cannot_ask_local.then(|| first.clone());
                    s.panes.projects.feedback.insert(
                        Target::WorkspaceFolder(id.clone()),
                        Feedback {
                            words,
                            detail_agent: None,
                            retry: None,
                            cannot_ask_first,
                        },
                    );
                }
                // The row the form added opens in the window the form was
                // open in.
                if let Some(window) = s.windows.find_mut(owner) {
                    let own = &mut window.panes.projects;
                    own.cursor = Some(pick.clone());
                    own.opened = true;
                }
            }
            s.panes.projects.form = None;
            advanced = true;
        } else if is_workspace && step == Some(Op::ProjectAssignWorkspace) {
            let first = format!(
                "{} was added, but workspace {} wasn’t created.",
                form.project_name.text.trim(),
                form.workspace_name.text.trim()
            );
            case_first = Some(first.clone());
            case_message = Some(
                alfonso_core::wire::projects::cannot_ask_words(&first, prompt.as_ref())
                    .into_owned(),
            );
            advanced = !form.partly_added;
            s.panes
                .projects
                .form
                .as_mut()
                .expect("checked the form")
                .partly_added = true;
        } else if is_workspace && step == Some(Op::ProjectSetWorkspaceRoot) {
            advanced = true;
            s.panes
                .projects
                .form
                .as_mut()
                .expect("checked the form")
                .partly_added = true;
        } else if !is_workspace
            && step == Some(Op::ProjectSetDomain)
            && let Err(failure) = &result
        {
            // The project was added; only its kind is missing, which its
            // own Kind row changes, so the form offers no second try.
            kind_first = Some(format!(
                "Added {}, but its kind wasn’t set: {} Change it on the project’s Kind row.",
                form.project_name.text.trim(),
                failure.words()
            ));
            kind_message = Some(format!(
                "Added {}, but its kind wasn’t set: {} Change it on the project’s Kind row.",
                form.project_name.text.trim(),
                failure.words_with_prompt(prompt.as_ref())
            ));
            advanced = true;
            s.panes
                .projects
                .form
                .as_mut()
                .expect("checked the form")
                .partly_added = true;
        }
    }
    if let Target::WorkspaceFolder(_) = &target
        && !succeeded
        && s.panes.projects.folder_sent.is_some()
    {
        s.panes.projects.folder_sent = None;
    }
    // A workspace folder a new project's form asked for goes back to it.
    super::folders::root_written(s, &target, succeeded);
    if let Target::Name(project) = &target
        && succeeded
        && s.panes
            .projects
            .renaming
            .as_ref()
            .is_some_and(|renaming| renaming.project == *project)
    {
        s.panes.projects.renaming = None;
    }
    let move_words = match (&target, &result) {
        (Target::Move(_), Err(failure)) if !failure.cannot_ask() => {
            Some(super::changes::move_refused(s, failure))
        }
        _ => None,
    };
    if let Target::Pack(project) = &target {
        // The question is answered either way: a refusal or a lost reply
        // shows under the row, where "Try again" sends the same change.
        let state = &mut *s.panes.projects;
        if state
            .pack_question
            .as_ref()
            .is_some_and(|question| question.project == *project)
        {
            state.pack_question = None;
        }
        let visit = state.visit;
        if succeeded
            && let Some(sent) = state.pack_sent.take_if(|sent| sent.project == *project)
            && sent.visit == visit
        {
            match sent.had {
                Some(pack) => {
                    state.had_packs.insert(project.clone(), pack);
                }
                None => {
                    state.had_packs.remove(project);
                }
            }
        }
    }
    if let Err(failure) = result
        && !(matches!(target, Target::Form(_)) && s.panes.projects.form.is_none())
    {
        let detail_agent = matches!(target, Target::Move(_))
            .then(|| super::changes::first_move_head(s, &failure))
            .flatten();
        let retry = !rebind
            && kind_message.is_none()
            && (matches!(failure, Failure::Unanswered) || case_message.is_some());
        let cannot_ask_first = if cannot_ask_local {
            Some(
                kind_first
                    .or(case_first)
                    .unwrap_or_else(|| failure.words().to_owned()),
            )
        } else {
            None
        };
        s.panes.projects.feedback.insert(
            target,
            Feedback {
                words: kind_message
                    .or(case_message)
                    .or(no_folder_message)
                    .or(move_words)
                    .unwrap_or_else(|| failure.words_with_prompt(prompt.as_ref()).into_owned()),
                retry: retry.then_some(pending),
                detail_agent,
                cannot_ask_first,
            },
        );
    }
    let held = Shown::quiet(&mut s.data.projects);
    held.refresh_due |= advanced;
    held.check_due |= folder_missing || replaced || rebind;
    // A change whose answer was lost may have been made, and its words send
    // the person to the list.
    held.outdated |= unanswered;
}

// Bringing a project's files between computers: what the reads and writes
// answered, and holding the records, the withdrawal marks and each window's
// review to what the app observes now. This runs on every poll, whether or
// not the place is in sight, since a write's last check waits on it.

/// A request an answer leads to, sent only once the whole batch of answers
/// is in and the reviews are held to what the app observes: a review
/// closed, replaced or left meanwhile sends nothing.
enum Handoff {
    /// A read of the review `review` in the window numbered `window`.
    Read {
        window: u64,
        review: u64,
        read: u64,
        step: Step,
        request: alfonso_core::wire::backup::Request,
    },
    /// The write of a Try again whose roster matched.
    Write(transfer::Attempt),
}

/// Applies what came back and holds everything to what the app observes.
/// True when what a page draws changed.
pub(super) fn transfer_settle(s: &mut App) -> bool {
    let events = Shown::quiet(&mut s.data.project_files).take_events();
    let mut changed = false;
    let mut handoffs = Vec::new();
    for event in events {
        changed |= match event {
            FilesEvent::Read(
                Asked::Sources {
                    machine,
                    project,
                    read,
                },
                result,
            ) => sources_answered(s, (&machine, &project), read, result),
            FilesEvent::Read(
                Asked::Review {
                    window,
                    review,
                    read,
                    step,
                },
                result,
            ) => review_answered(s, (window, review), (read, step), result, &mut handoffs),
            FilesEvent::Read(Asked::Roster(attempt), result) => {
                roster_answered(s, attempt, result, &mut handoffs)
            }
            FilesEvent::Written(attempt, result) => {
                transfer_written(s, attempt, result, &mut handoffs)
            }
            FilesEvent::MaySend(attempt, answer) => {
                // A write no longer waiting takes no answer.
                let _ = answer.send(may_send(s, attempt));
                false
            }
        };
    }
    // A window that no longer shows a project's page ends that showing,
    // whether or not the place is still in sight anywhere: showing the
    // page again reads its saved pairs again. Its review goes too.
    for which in s.windows.ids() {
        let shown = detail_project(s, which);
        let (showing, gone) = {
            let views = &s.windows.get(which).panes.projects;
            (
                views.showing.is_some(),
                views.bring.as_ref().is_some_and(|bring| {
                    shown.as_ref() != Some(&(bring.pane, bring.review.choice().project.clone()))
                }),
            )
        };
        if showing && shown.is_none() {
            Shown::quiet(&mut s.windows.get_mut(which).panes.projects).showing = None;
        }
        if gone {
            s.windows.get_mut(which).panes.projects.bring = None;
            changed = true;
        }
    }
    // The rest only moves when something it reads moved.
    let now = stamp(s);
    if changed || Shown::peek(&s.data.project_files).observed != Some(now) {
        observe_pairings(s);
        changed |= observe_marks(s);
        changed |= observe_records(s);
        hold_back_withdrawn(s);
        changed |= observe_reviews(s);
        let observed = stamp(s);
        Shown::quiet(&mut s.data.project_files).observed = Some(observed);
    }
    for handoff in handoffs {
        hand_off(s, handoff);
    }
    changed
}

/// The versions of everything the transfer rules read of the app.
fn stamp(s: &App) -> files::Stamp {
    [
        s.data.links.revision(),
        u64::from(s.data.links.can_link()),
        Shown::version(&s.data.computer_bindings),
        Shown::version(&s.data.details_actions),
        Shown::version(&s.data.project_computers),
        Shown::version(&s.data.projects),
        Shown::version(&s.data.project_files),
        s.data.approval_keys.seen(),
    ]
}

/// The answer to saved-pairs read `read` of `machine` for `project`. It is
/// kept only while the computer is still asked over the session the read
/// went over and still holds a current folder of the project.
fn sources_answered(
    s: &mut App,
    (machine, project): (&str, &str),
    read: u64,
    result: Result<Vec<u8>, subc_client_rs::CallError>,
) -> bool {
    let Some(latest) = Shown::peek(&s.data.project_files)
        .saved(machine, project)
        .and_then(files::Saved::latest)
        .filter(|latest| latest.number == read)
    else {
        return false;
    };
    let keep = session_of(s, machine) == Some(latest.session) && {
        let computers = transfer_computers(s, project, &[]);
        transfer::receivers(project, &computers)
            .iter()
            .any(|receiver| receiver == machine)
    };
    let mut changed = false;
    Shown::apply(&mut s.data.project_files, |held| {
        changed = held.sources_answered((machine, project), read, result, keep);
        changed
    });
    changed
}

/// Whether the review the attempt's owner names is still open in its
/// window, on its project's page there, and able to go on.
fn review_current(s: &App, owner: transfer::Owner) -> bool {
    s.windows.numbered_id(owner.window).is_some_and(|which| {
        s.windows
            .get(which)
            .panes
            .projects
            .bring
            .as_ref()
            .is_some_and(|bring| {
                bring.review.id() == owner.review
                    && !matches!(bring.review.stop(), Some(transfer::Stop::Invalid(_)))
                    && detail_project(s, which).is_some_and(|(pane, project)| {
                        pane == bring.pane && project == bring.review.choice().project
                    })
            })
    })
}

/// Sends what an answer led to, once the batch is in: only for a review
/// still current. A Try again's write whose review went is not sent; its
/// record stays held as an answer that never came, with the request key it
/// was made with, so only another Try again on it can send it.
fn hand_off(s: &mut App, handoff: Handoff) {
    match handoff {
        Handoff::Read {
            window,
            review,
            read,
            step,
            request,
        } => {
            let owner = transfer::Owner { window, review };
            if !review_current(s, owner) {
                return;
            }
            let Some(destination) = s
                .windows
                .numbered_id(window)
                .and_then(|which| s.windows.get(which).panes.projects.bring.as_ref())
                .map(|bring| bring.review.choice().destination.machine.clone())
            else {
                return;
            };
            let to = to(s, &destination);
            let asked = Asked::Review {
                window,
                review,
                read,
                step,
            };
            files::read(s, to, request, asked);
        }
        Handoff::Write(attempt) => {
            let held = Shown::peek(&s.data.project_files);
            let Some(record) = held.records.of(attempt) else {
                return;
            };
            if held.records.may_send(attempt) && review_current(s, record.owner()) {
                dispatch_write(s, attempt);
            } else {
                let request = record.request();
                files::send(s, None, attempt, request);
            }
        }
    }
}

/// The answer to read `read` of review `review` in the window numbered
/// `window`: taken only while that review is still open there. A preview
/// its roster lets through waits for the batch to end.
fn review_answered(
    s: &mut App,
    (window, review): (u64, u64),
    (read, step): (u64, Step),
    result: Result<Vec<u8>, subc_client_rs::CallError>,
    handoffs: &mut Vec<Handoff>,
) -> bool {
    let Some(which) = s.windows.numbered_id(window) else {
        return false;
    };
    let Some(mut bring) = Shown::quiet(&mut s.windows.get_mut(which).panes.projects)
        .bring
        .take_if(|bring| bring.review.id() == review)
    else {
        return false;
    };
    let taken = match step {
        Step::Selection => bring.review.selection_answered(read, result),
        Step::Roster => {
            if let Some((read, request)) = bring.review.preview_roster_answered(read, result) {
                handoffs.push(Handoff::Read {
                    window,
                    review,
                    read,
                    step: Step::Preview,
                    request,
                });
            }
            // A roster that didn't match stopped the review, which shows why.
            true
        }
        Step::Preview => bring.review.previewed(read, result),
        Step::Page => bring.review.page_answered(read, result),
    };
    put_back(s, which, bring, taken);
    taken
}

/// Puts the review taken out of the window `which` back, marking the
/// window's views changed when it did.
fn put_back(s: &mut App, which: WindowId, bring: Bring, changed: bool) {
    let views = &mut s.windows.get_mut(which).panes.projects;
    if changed {
        Shown::apply(views, |views| {
            views.bring = Some(bring);
            true
        });
    } else {
        Shown::quiet(views).bring = Some(bring);
    }
}

/// The answer to the roster read of Try again's `attempt`: a roster that
/// still matches the record's source lets its write go, under its key,
/// once the batch is in.
fn roster_answered(
    s: &mut App,
    attempt: transfer::Attempt,
    result: Result<Vec<u8>, subc_client_rs::CallError>,
    handoffs: &mut Vec<Handoff>,
) -> bool {
    let mut step = None;
    Shown::apply(&mut s.data.project_files, |held| {
        step = held.records.roster_answered(attempt, result);
        step.is_some()
    });
    if step == Some(transfer::RosterStep::Send) {
        handoffs.push(Handoff::Write(attempt));
    }
    step.is_some()
}

/// How the write of `attempt` ended. Only the review that pressed that
/// attempt shows it, while it is open; every other review sees only the
/// target held no longer, and the destination's saved pairs are read again.
fn transfer_written(
    s: &mut App,
    attempt: transfer::Attempt,
    result: Result<Vec<u8>, subc_client_rs::CallError>,
    handoffs: &mut Vec<Handoff>,
) -> bool {
    let reread = Shown::peek(&s.data.project_files)
        .records
        .of(attempt)
        .map(|record| (record.roster_destination().to_owned(), project_of(record)));
    Shown::quiet(&mut s.data.project_files).written(attempt);
    let mut settlement = None;
    Shown::apply(&mut s.data.project_files, |held| {
        settlement = held.records.answered(attempt, result);
        if settlement
            .as_ref()
            .is_some_and(transfer::Settlement::released)
            && let Some((destination, project)) = &reread
        {
            // What the write may have changed is read again, by every
            // window showing the project, in place of any read on its way.
            held.stale(destination, project);
        }
        settlement.is_some()
    });
    let Some(settlement) = settlement else {
        return false;
    };
    if let Some(which) = s.windows.numbered_id(settlement.owner.window)
        && let Some(mut bring) = Shown::quiet(&mut s.windows.get_mut(which).panes.projects)
            .bring
            .take_if(|bring| bring.review.id() == settlement.owner.review)
    {
        if let transfer::End::Ran(run) = &settlement.end {
            bring.review.ran(run);
        }
        bring.ended = Some(settlement.clone());
        let again = {
            let computers = transfer_computers(s, &bring.review.choice().project, &[]);
            super::actions::may_press_again(&bring, &computers)
        };
        match settlement.write {
            transfer::Write::Bring { .. } => bring.spent |= !again,
            // A backup that ended without a point to preview, and can't be
            // pressed again as it stands, needs the roster read again first.
            transfer::Write::Run { .. }
                if settlement.released()
                    && !again
                    && !matches!(settlement.end, transfer::End::Ran(_)) =>
            {
                if let Some(read) = bring.review.read_selection_again() {
                    handoffs.push(Handoff::Read {
                        window: settlement.owner.window,
                        review: bring.review.id(),
                        read,
                        step: Step::Selection,
                        request: alfonso_core::wire::backup::computers(),
                    });
                }
            }
            transfer::Write::Run { .. } => {}
        }
        put_back(s, which, bring, true);
    }
    true
}

/// The project a record's write is of.
fn project_of(record: &transfer::Record) -> String {
    match record.write() {
        transfer::Write::Run { project, .. } => project.clone(),
        transfer::Write::Bring { pair, .. } => pair.project_id.clone(),
    }
}

/// The last check before the write of `attempt` is handed over: it is
/// still its record's current attempt and out, the review that pressed it
/// is still open and current on its project's page, and the computer it
/// goes to is still on the link and session the write was handed to a task
/// for and still offers the write.
fn may_send(s: &App, attempt: transfer::Attempt) -> bool {
    let held = Shown::peek(&s.data.project_files);
    let (Some(record), Some(sent_over)) = (held.records.of(attempt), held.sent_over(attempt))
    else {
        return false;
    };
    if !held.records.may_send(attempt) || !review_current(s, record.owner()) {
        return false;
    }
    let target = record.request_target();
    match sent_over {
        None => Shown::peek(&s.data.project_computers).this_computer() == Some(target),
        Some(link) => match to(s, target) {
            Some(files::To::Paired(to)) => {
                use alfonso_core::panes::details_dialog::remote_actions::Offer::Shared;
                // The computer still lists its projects there, and still
                // offers the write itself, over the session it was
                // handed over for.
                files::link_of(&s.data, &to.binding) == link
                    && to.catalog.offer(&to.binding, Op::ProjectsEnumerate) == Shared
                    && to.catalog.offer(&to.binding, record.write().op()) == Shared
            }
            _ => false,
        },
    }
}

/// Holds back each write a paired computer's link still holds once that
/// computer withdrew its listing of projects or the write itself, or can no
/// longer be told apart: the write was checked against both before it was
/// handed to the link, and they no longer stand. A write the link already
/// handed over goes on, and its own answer settles it.
fn hold_back_withdrawn(s: &App) {
    use crate::source::project_computers::{listing_offer, offer_now};
    use alfonso_core::panes::details_dialog::remote_actions::Offer::Absent;
    let held = Shown::peek(&s.data.project_files);
    let computers = known(s);
    for attempt in held.paired_out() {
        let Some(record) = held.records.of(attempt) else {
            continue;
        };
        let withdrawn = computers
            .candidate(record.request_target())
            .is_none_or(|candidate| {
                listing_offer(&s.data, candidate.fingerprint) == Absent
                    || [Op::ProjectsEnumerate, record.write().op()]
                        .into_iter()
                        .any(|op| offer_now(&s.data, candidate.fingerprint, op) == Absent)
            });
        if withdrawn {
            held.hold_back(attempt);
        }
    }
}

/// Keeps, for each paired computer with a link, the newest binding seen
/// and whether its pairing's id was read over it, for when its link drops.
fn observe_pairings(s: &mut App) {
    let seen: Vec<(String, Pairing)> = s
        .data
        .links
        .paired_entries()
        .iter()
        .filter_map(|entry| {
            let number = s.data.computer_bindings.get(entry.fingerprint)?.number;
            let status = s
                .data
                .approval_keys
                .status_current(entry.fingerprint, Some(number))
                .then_some(number);
            Some((
                entry.fingerprint.to_owned(),
                Pairing {
                    last_binding: Some(number),
                    status_binding: status,
                },
            ))
        })
        .collect();
    for (fingerprint, pairing) in seen {
        if Shown::peek(&s.data.project_files)
            .pairings
            .get(&fingerprint)
            != Some(&pairing)
        {
            Shown::quiet(&mut s.data.project_files)
                .pairings
                .insert(fingerprint, pairing);
        }
    }
}

/// Marks what each paired computer withdrew: its whole listing when its
/// listing's offer is withdrawn, and each saved pair's source folder a
/// current listing of it lacks. A current listing over an offer that
/// stands clears the marks of the folders it holds.
fn observe_marks(s: &mut App) -> bool {
    use crate::source::project_computers::{listing_offer, offer_now};
    use alfonso_core::panes::details_dialog::remote_actions::Offer as Shared;
    let held = Shown::peek(&s.data.project_files);
    let listings = Shown::peek(&s.data.project_computers);
    let computers = alfonso_core::panes::projects::placement::Computers::new(
        listings.this_computer(),
        s.data.links.paired_entries(),
    );
    let mut marks = held.marks.clone();
    let mut changed = false;
    for candidate in computers.candidates() {
        let Some(binding) = s.data.computer_bindings.get(candidate.fingerprint) else {
            continue;
        };
        if s.data
            .details_actions
            .offers
            .catalog(candidate.fingerprint, binding)
            .is_none()
        {
            continue;
        }
        let withdrawn = listing_offer(&s.data, candidate.fingerprint) == Shared::Absent
            || offer_now(&s.data, candidate.fingerprint, Op::ProjectsEnumerate) == Shared::Absent;
        if withdrawn {
            changed |= marks.listing_withdrawn(candidate.machine);
        } else if listing_offer(&s.data, candidate.fingerprint) == Shared::Shared
            && let Some(listing) = listings.current(candidate.machine)
        {
            let known = held.sources_from(candidate.machine);
            changed |= marks.listed(
                candidate.machine,
                listing,
                known
                    .iter()
                    .map(|(project, path)| (project.as_str(), path.as_str())),
            );
        }
    }
    if changed {
        s.data.project_files.marks = marks;
    }
    changed
}

/// Holds every record to what the app observes now: a terminal event lets
/// a record go, or retires the attempt that may have left. The saved pairs
/// of a released write's destination are read again.
fn observe_records(s: &mut App) -> bool {
    let held = Shown::peek(&s.data.project_files);
    if held.records.iter().next().is_none() {
        return false;
    }
    let destinations: Vec<(transfer::Target, String, String)> = held
        .records
        .iter()
        .map(|record| {
            (
                record.target(),
                record.roster_destination().to_owned(),
                project_of(record),
            )
        })
        .collect();
    let mut records = held.records.clone();
    let mut marks = held.marks.clone();
    let released = records.observe(&Sight(s), &mut marks);
    if records == held.records && marks == held.marks {
        return false;
    }
    let kept = &mut *s.data.project_files;
    kept.records = records;
    kept.marks = marks;
    for target in released {
        if let Some((_, destination, project)) =
            destinations.iter().find(|(held, ..)| *held == target)
        {
            kept.stale(destination, project);
        }
    }
    true
}

/// Holds each window's review to what the app observes now. A write
/// another review pressed, held against this review's copy, spends this
/// review's preview; one held against its backup has the roster read again
/// once it is let go, and so does a new session with the destination.
fn observe_reviews(s: &mut App) -> bool {
    let mut changed = false;
    for which in s.windows.ids() {
        let Some(mut bring) = Shown::quiet(&mut s.windows.get_mut(which).panes.projects)
            .bring
            .take()
        else {
            continue;
        };
        let project = bring.review.choice().project.clone();
        let own = owner(s, which, bring.review.id());
        let mut differs = {
            let choice = bring.review.choice().clone();
            let computers = transfer_computers(
                s,
                &project,
                &[&choice.source.machine, &choice.destination.machine],
            );
            let marks = &Shown::peek(&s.data.project_files).marks;
            bring.review.observe(&computers, marks)
        };
        let held = Shown::peek(&s.data.project_files);
        let foreign = |target: &transfer::Target| {
            held.records
                .get(target)
                .is_some_and(|record| record.owner() != own)
        };
        if foreign(&bring.review.bring_target()) && !bring.spent {
            bring.spent = true;
            differs = true;
        }
        let run_held = foreign(&bring.review.run_target());
        let mut selection = None;
        if run_held != bring.run_held {
            if bring.run_held && !held.records.holds(&bring.review.run_target()) {
                selection = bring.review.read_selection_again();
            }
            bring.run_held = run_held;
            differs = true;
        }
        let destination = bring.review.choice().destination.machine.clone();
        // A new link or session with the destination: its list of backup
        // computers is read again, since what it said over the old one may
        // be out of date. One that dropped waits for the next.
        let session = session_of(s, &destination);
        if session.is_some() && session != bring.destination_session {
            if bring.destination_session.is_some() {
                selection = bring.review.read_selection_again().or(selection);
                differs = true;
            }
            bring.destination_session = session;
        }
        let review = bring.review.id();
        put_back(s, which, bring, differs);
        changed |= differs;
        if let Some(read) = selection {
            let to = to(s, &destination);
            let asked = Asked::Review {
                window: s.windows.number(which),
                review,
                read,
                step: Step::Selection,
            };
            files::read(s, to, alfonso_core::wire::backup::computers(), asked);
        }
    }
    changed
}

/// Reads the saved pairs each project page in sight needs, from every
/// computer that holds a current folder of the project and can be asked,
/// this one included: once each time a window shows the page, again over a
/// new session with the computer or after the account changed, and again
/// once a write that may have changed them settled. A read asked for a
/// showing serves every window that asked in that poll or before; one
/// asked earlier is replaced, and its answer is never taken.
pub(super) fn transfer_reads(s: &mut App) {
    let clock = Shown::quiet(&mut s.data.project_files).tick();
    let now = stamp(s);
    for which in s.windows.ids() {
        let Some((_, project)) = detail_project(s, which) else {
            continue;
        };
        let views = Shown::quiet(&mut s.windows.get_mut(which).panes.projects);
        match views.showing.as_mut() {
            Some(showing) if showing.project == project => {
                // Nothing the reads depend on moved since this showing
                // last asked.
                if showing.checked == Some(now) {
                    continue;
                }
                showing.checked = Some(now);
            }
            _ => {
                views.showing = Some(Showing {
                    project: project.clone(),
                    since: clock,
                    checked: Some(now),
                });
            }
        }
        let since = views
            .showing
            .as_ref()
            .map_or(clock, |showing| showing.since);
        let due: Vec<(String, files::Session)> = {
            let computers = transfer_computers(s, &project, &[]);
            let held = Shown::peek(&s.data.project_files);
            transfer::receivers(&project, &computers)
                .into_iter()
                .filter_map(|machine| {
                    let session = session_of(s, &machine)?;
                    (!held.asked_since(&machine, &project, session, since))
                        .then_some((machine, session))
                })
                .collect()
        };
        for (machine, session) in due {
            let to = to(s, &machine);
            files::read_sources(s, to, (&machine, &project), session);
        }
    }
}
