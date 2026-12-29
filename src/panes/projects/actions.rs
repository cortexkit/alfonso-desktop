use std::{collections::hash_map::RandomState, hash::BuildHasher};

use alfonso_core::wire::{
    Op, outbox,
    project_files::SavedPair,
    projects::{NewProject, NewWorkspace, PackState, Pending, Write},
};
use rune::{FileDialogOptions, TextEdit, Tx};

use crate::{
    menu,
    shown::Shown,
    source::project_files as files,
    source::projects::{self as source, Domains},
};

use super::*;

pub(super) fn activate(s: &mut App, action: Action, pane: u64, tx: &mut Tx) {
    match action {
        Action::AddWorkspace => super::entry::add_workspace(s, Some(pane), tx),
        Action::Import049 => crate::dialog::import049::open(s, tx),
        Action::AddProject { workspace, name } => super::entry::add_project(
            s,
            Some(super::entry::Destination {
                pane,
                workspace,
                name,
            }),
            tx,
        ),
        Action::FolderMenu(workspace) => {
            if !s.panes.projects.prompted_write_pending() {
                super::changes::folder_menu(s, pane, &workspace).show(s, tx);
            }
        }
        Action::More(project) => {
            if !s.panes.projects.prompted_write_pending()
                && let Some(menu) = super::changes::more_menu(s, pane, &project)
            {
                menu.show(s, tx);
            }
        }
        Action::WorkspaceMore(workspace) => {
            if !s.panes.projects.prompted_write_pending()
                && let Some(menu) = super::changes::workspace_menu(s, pane, &workspace)
            {
                menu.show(s, tx);
            }
        }
        Action::CancelRename => {
            super::changes::cancel_rename(s, pane, tx);
        }
        Action::SubmitRename => super::changes::submit_rename(s, pane, tx),
        Action::Approve(folder) => {
            if super::rebind::can_approve(s, &folder, pane, tx) {
                let write = Write::approve(&folder);
                send(s, Target::Approval(folder), Pending::one(write), tx);
            }
        }
        Action::Rebind(folder) => super::rebind::open(s, pane, folder, tx),
        Action::Locate(press) => locate::activate(s, pane, press, tx),
        Action::RebindCancel => {
            super::rebind::cancel(s, pane, tx);
        }
        Action::RebindConfirm(number) => super::rebind::confirm(s, pane, number, tx),
        Action::CheckFolder(_) => {
            if source::connected(s) && s.data.projects.list_pending.is_none() {
                Shown::quiet(&mut s.data.projects).check_due = true;
                super::poll::read_list(s);
            }
        }
        Action::ApproveThere(folder) => paired_approval::approve(s, pane, folder, tx),
        Action::DomainMenu { project, present } => {
            want_kinds(s);
            s.panes.projects.domain_menu = Some((project.clone(), present.clone()));
            domain_menu(s, &project, present.as_deref(), tx);
        }
        Action::Agent(id) => s.show_alfonso(&id, tx),
        Action::MoveHeadDetails(id) => crate::dialog::details::open(s, &id, tx),
        Action::Hire(project) => crate::dialog::hire::open_project(s, &project, tx),
        Action::HireAddedProject(attempt) => paired::hire_added(s, pane, attempt, tx),
        Action::HireCto(workspace) => crate::dialog::hire::open_cto(s, &workspace, tx),
        Action::PackOffer { project, offer } => pack_offer(s, pane, project, offer, tx),
        Action::PackCancel => {
            if close_pack_question(s, pane, tx) {
                crate::ui::focus_when_shown(tx, PACK_BUTTON);
            }
        }
        Action::PackConfirm(number) => pack_confirm(s, pane, number, tx),
        Action::KindCancel => {
            if super::kind::cancel(s, pane, tx) {
                crate::ui::focus_when_shown(tx, super::kind::ROW_BUTTON);
            }
        }
        Action::KindConfirm(number) => super::kind::confirm(s, pane, number, tx),
        Action::PackPicker { project, domain } => super::packs::open(s, pane, project, domain, tx),
        Action::PackChoose(pack) => super::packs::choose(s, pane, pack, tx),
        Action::PackUse(pack) => super::packs::use_picked(s, pane, pack, tx),
        Action::PackChooseDefault => super::packs::choose_default(s, pane, tx),
        Action::PackUseDefault => super::packs::use_default(s, pane, tx),
        Action::PackPickerCancel => {
            if super::packs::close(s, pane, tx) {
                crate::ui::focus_when_shown(tx, PACK_BUTTON);
            }
        }
        Action::FormKind => form_kind_menu(s, pane, tx),
        Action::FormNoFolder => super::no_folder::toggle(s, pane, tx),
        Action::WorkspaceProject { pick, .. } => show_pick(s, pick, true, pane, tx),
        Action::CancelForm => {
            back(s, pane, tx);
        }
        Action::AddMissingWorkspace(number) => paired::add_missing_workspace(s, pane, number, tx),
        Action::ChooseFormFolder { workspace } => choose(s, workspace, pane, tx),
        Action::ReadFormAgain => {
            let window = s.windows.id_of(tx.window_key());
            if s.panes.projects.form_in(window, pane).is_some() {
                let state = &mut *s.panes.projects;
                state.serial += 1;
                state.form.as_mut().expect("checked the form").read = state.serial;
                s.wake_for_poll();
            }
        }
        Action::SubmitForm(review) => {
            let window = s.windows.id_of(tx.window_key());
            // A press counts only for the change the form shows now, in a
            // window that shows the form uncovered.
            let Some(form) = s
                .panes
                .projects
                .form_in(window, pane)
                .filter(|form| form.review == review)
            else {
                return;
            };
            let paired = form.picked().is_some();
            let makes_folder = matches!(form.kind, FormKind::Project { .. })
                && form.new.draft.start().makes_folder();
            if !super::paired::shown_uncovered(s, window, pane) {
                return;
            }
            if makes_folder {
                super::folders::submit(s, pane, review, tx);
            } else if paired {
                super::paired::submit(s, pane, tx);
            } else {
                submit(s, pane, tx);
            }
        }
        Action::RetryPaired { target, review } => {
            super::paired::retry(s, target, review, pane, tx);
        }
        // A paired change is tried again only as drawn for its form's
        // review, never through this computer's own sending.
        Action::Retry(
            Target::PairedForm(..) | Target::PairedWorkspaceFolder(..) | Target::PairedApproval(_),
        ) => {}
        Action::Retry(target) => {
            if let Some(pending) = s
                .panes
                .projects
                .feedback
                .get(&target)
                .and_then(|f| f.retry.clone())
            {
                send(s, target, pending, tx);
            }
        }
        Action::Back => {
            back(s, pane, tx);
        }
        Action::ComputerMenu => super::paired::menu(s, pane, tx),
        Action::PeerFolderMenu { machine, workspace } => {
            super::paired_folders::menu(s, pane, &machine, &workspace, tx);
        }
        Action::FolderReviewCancel => {
            super::paired_folders::cancel(s, pane, tx);
        }
        Action::FolderReviewUse(review) => super::paired_folders::send(s, pane, review, tx),
        Action::BringOpen(choice) => bring_open(s, pane, *choice, tx),
        Action::BringView(press) => super::bring::activate(s, pane, press, tx),
        Action::BringRosterAgain(review) => bring_roster_again(s, pane, review, tx),
        Action::BringBackup(review, drawn) => bring_backup(s, pane, review, drawn, tx),
        Action::BringPreview { review, latest } => bring_preview(s, pane, review, latest, tx),
        Action::BringMore { review, list } => bring_more(s, pane, review, list, tx),
        Action::BringSend(review, drawn) => bring_send(s, pane, review, drawn, tx),
        Action::BringTryAgain(drawn, operation) => {
            bring_try_again(s, pane, drawn, operation, tx);
        }
        Action::BringExit(drawn) => bring_exit(s, pane, drawn, tx),
        Action::BringBack(review) => bring_back(s, pane, review, tx),
        Action::BringClose(review) => {
            bring_close(s, pane, review, tx);
        }
        Action::BringSourcesAgain(machine) => bring_sources_again(s, pane, &machine, tx),
        Action::StartMenu => super::folders::start_menu(s, pane, tx),
        Action::AccountMenu => super::folders::account_menu(s, pane, tx),
        Action::RepositoryMenu => super::folders::repository_menu(s, pane, tx),
        Action::VaultCheckAgain(review) => super::folders::check_vault(s, pane, review, tx),
        Action::FolderFailureProject(review) => {
            super::folders::open_failure_project(s, pane, review, tx)
        }
        Action::GithubConnection(action) => {
            crate::source::connect_github::press(
                s,
                &Action::GithubConnection(action).id(),
                action,
                tx,
            );
        }
        Action::WatchInChat(head) => watch_in_chat(s, &head, tx),
        Action::ChooseWorkspaceRoot => super::folders::choose_root(s, pane, tx),
        Action::FolderTryAgain(review) => super::folders::try_again(s, pane, review, tx),
        Action::JobCheckAgain(review) => super::folders::check_job(s, pane, review, tx),
        Action::ViewProject(review) => super::folders::view_project(s, pane, review, tx),
        Action::BackToForm(review) => super::folders::back_to_form(s, pane, review, tx),
    }
}

/// Opens the chat of `head` with what the person can ask of it for the
/// project's GitHub repository in its message box, which has the keyboard then.
/// Sending it is the person's own press there.
fn watch_in_chat(s: &mut App, head: &str, tx: &mut Tx) {
    if tx.key_repeat() || s.agent(head).is_none() {
        return;
    }
    crate::notices_panel::chat::show_own_chat(s, head, tx);
    s.write_in_chat(head, alfonso_core::sign_ins::connect_github::WATCH, tx);
    if let Some(pane) = crate::chat::going::chat_pane(s, tx.window_key(), head) {
        let key = crate::chat::moved_away::keyboard_key(s, pane, head);
        crate::ui::focus_when_shown(tx, key);
    }
}

/// The Kind menu's title.
const KIND_MENU: &str = "Project kind";
const READING_KINDS: &str = "Reading the kinds of project…";
const KINDS_FAILED: &str = "The kinds of project can’t be read right now.";

/// Asks for the kinds of project and the catalog defaults, once a visit,
/// for a Kind menu or a pack picker.
pub(super) fn want_kinds(s: &mut App) {
    if s.data.projects.domains == Domains::Closed {
        s.data.projects.domains = Domains::Due;
        s.wake_for_poll();
    }
}

/// A Kind menu: its lines, which one is the present kind, and the line
/// under each kind the signed defaults list describes.
struct KindMenu {
    items: Vec<menu::Item>,
    checked: Option<usize>,
    descriptions: Vec<(usize, String)>,
}

impl KindMenu {
    fn show(self, s: &mut App, anchor: String, tx: &mut Tx) {
        menu::Opened::new(anchor, KIND_MENU, self.items)
            .checked(self.checked)
            .descriptions(self.descriptions)
            .show(s, tx);
    }
}

/// The lines of a Kind menu: the kinds by name, each with what it is for
/// when the list says, then None, each made by `choice` from the kind and
/// its name; and which one is `present`. While Entorhinal gives no kinds
/// yet, a line says so and the catalog defaults stand in.
fn kind_items(
    s: &App,
    present: Option<&str>,
    choice: impl Fn(Option<&str>, String) -> menu::Item,
) -> KindMenu {
    use alfonso_core::wire::projects::kinds::Answer;
    let disabled = |text| {
        let mut item = menu::Item::action(text, |_, _| {});
        item.disabled = true;
        item
    };
    let held = &s.data.projects;
    let mut menu = KindMenu {
        items: Vec::new(),
        checked: None,
        descriptions: Vec::new(),
    };
    let kinds = match &held.kinds {
        None => {
            menu.items.push(disabled(READING_KINDS));
            return menu;
        }
        Some(Answer::Read(kinds)) => Some(kinds.as_slice()),
        Some(Answer::NotYet) => {
            menu.items.push(disabled(rules::KINDS_NOT_YET));
            None
        }
        Some(Answer::Failed) => None,
    };
    let defaults = match (kinds, &held.domains) {
        (Some(_), _) => None,
        (None, Domains::Ready(list)) => Some(list.as_slice()),
        (None, Domains::Failed) => {
            menu.items.push(disabled(KINDS_FAILED));
            return menu;
        }
        (None, _) => {
            menu.items.push(disabled(READING_KINDS));
            return menu;
        }
    };
    for id in rules::kind_choices(kinds, defaults, present) {
        let at = menu.items.len();
        if present == Some(id.as_str()) {
            menu.checked = Some(at);
        }
        if let Some(summary) = rules::kind_summary(&id, kinds) {
            menu.descriptions.push((at, summary.into()));
        }
        menu.items
            .push(choice(Some(id.as_str()), rules::kind_title(&id, kinds)));
    }
    if present.is_none() {
        menu.checked = Some(menu.items.len());
    }
    menu.items.push(choice(None, rules::NO_KIND.into()));
    menu
}

pub(super) fn domain_menu(s: &mut App, project: &str, present: Option<&str>, tx: &mut Tx) {
    let anchor = Action::DomainMenu {
        project: project.into(),
        present: None,
    }
    .id();
    kind_items(s, present, |domain, text| {
        domain_choice(project, domain, text)
    })
    .show(s, anchor, tx);
}

/// A kind in a project's Kind menu. Picking one only opens the review of
/// the change under the row; the review's own button makes it.
fn domain_choice(project: &str, domain: Option<&str>, text: String) -> menu::Item {
    let project = project.to_owned();
    let domain = domain.map(str::to_owned);
    menu::Item::action(text, move |s, tx| {
        super::kind::open(s, &project, domain.as_deref(), tx);
    })
}

/// The new project's Kind menu, under its field.
fn form_kind_menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    let number = form.number;
    let present = forms::kind(s, form).map(str::to_owned);
    kind_items(s, present.as_deref(), |domain, text| {
        let domain = domain.map(str::to_owned);
        menu::Item::action(text, move |s, tx| {
            let window = s.windows.id_of(tx.window_key());
            if let Some(form) = s.panes.projects.form.as_mut()
                && form.number == number
                && form.window == window
            {
                form.project_kind = Some(domain.clone());
                super::paired::touch(&mut s.panes.projects);
            }
        })
    })
    .show(s, Action::FormKind.id(), tx);
}

pub(super) fn form(s: &mut App, kind: FormKind, pane: u64, tx: &mut Tx) {
    form_with_draft(s, kind, pane, None, tx);
}

pub(super) fn form_with_draft(
    s: &mut App,
    kind: FormKind,
    pane: u64,
    draft: Option<super::entry::PairedDraft>,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    // A form elsewhere showing this workspace's job, or its Add whose
    // answer never came, is brought forward instead.
    if let FormKind::Project { workspace, .. } = &kind
        && let Some(open) = s.panes.projects.form.as_ref()
        && open.window != window
        && matches!(&open.kind, FormKind::Project { workspace: held, .. } if held == workspace)
        && super::folders::shows_job(s, open)
        && s.windows.has(open.window)
    {
        let key = s.windows.key(open.window).to_owned();
        let _ = tx.raise_and_focus(&key);
        return;
    }
    // One form at a time: one open in another pane or window stays there,
    // and this window says so.
    if super::entry::form_open(s, tx) || s.panes.projects.sending.is_some() {
        return;
    }
    let field = match (&kind, &draft) {
        (_, Some(draft)) if draft.picked.is_none() => Action::ComputerMenu.id(),
        (FormKind::Project { .. }, _) => forms::PROJECT_NAME.into(),
        (FormKind::Workspace, _) => forms::WORKSPACE_NAME.into(),
    };
    // A workspace with a job, or an Add whose answer never came, on a
    // paired computer opens on that computer, which shows it.
    let (place, workspace_name, project_name) = match draft {
        Some(draft) => (
            draft
                .picked
                .map_or(paired::Place::Here, paired::Place::Paired),
            TextEdit::new(&draft.workspace_name),
            TextEdit::new(&draft.project_name),
        ),
        None => (
            match &kind {
                FormKind::Project { workspace, .. } => super::folders::held_place(s, workspace),
                FormKind::Workspace => None,
            }
            .unwrap_or_default(),
            TextEdit::default(),
            TextEdit::default(),
        ),
    };
    let state = &mut *s.panes.projects;
    // Opening a form is the next thing the person does in the window:
    // what a paired computer made from the last one is said no longer.
    if state
        .made
        .as_ref()
        .is_some_and(|made| made.window == window)
    {
        state.made = None;
    }
    state.serial += 1;
    state.form = Some(Form {
        window,
        pane,
        number: state.serial,
        kind,
        read: state.serial,
        workspace_name,
        workspace_folder: None,
        project_name,
        project_folder: None,
        no_folder: false,
        partly_added: false,
        new_workspace: None,
        git: None,
        project_kind: None,
        place,
        suggested: None,
        plan: None,
        review: 0,
        reviewed: 0,
        chosen_on: None,
        new: Default::default(),
    });
    super::paired::touch(state);
    if matches!(
        state.form.as_ref().map(|form| &form.kind),
        Some(FormKind::Project { .. })
    ) {
        want_kinds(s);
    }
    crate::ui::focus_when_shown(tx, field);
    s.wake_for_poll();
}

fn choose(s: &mut App, workspace: bool, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if form.partly_added
        || form.plan.is_some()
        || s.panes.projects.sending.is_some()
        || s.windows.get(tx.window_key()).gate.looks_only()
    {
        return;
    }
    // A paired computer's folders are chosen in its own folder browser,
    // never in this computer's folder picker.
    if form.picked().is_some() {
        super::browse::open_for_form(s, pane, workspace, tx);
        return;
    }
    let number = form.number;
    let target = Target::Form(number);
    clear_folder_picker_problem(s, &target);
    tx.open_folder(
        FileDialogOptions {
            title: if workspace {
                "Choose a workspace folder"
            } else {
                "Choose a project folder"
            }
            .into(),
            ..Default::default()
        },
        // The picker answers in a later frame: what it picked goes to the
        // form in the window that asked, and nowhere once that has closed.
        move |s: &mut App, result, tx| {
            let result = picked_path(result);
            if s.windows.has(window)
                && visible(s, window).is_some()
                && s.panes.projects.form_in(window, pane).is_some_and(|form| {
                    form.number == number && form.picked().is_none() && form.plan.is_none()
                })
            {
                let path = match result {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(words) => {
                        folder_picker_problem(s, target, words);
                        return;
                    }
                };
                let form = s.panes.projects.form.as_mut().expect("checked the form");
                if workspace {
                    form.workspace_folder = Some(path);
                } else {
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default();
                    form.name_after(name);
                    // Read once, for the folder picked, when it is picked.
                    form.git = Some(rules::holds_git(std::path::Path::new(&path)));
                    form.project_folder = Some(path);
                    // A project with a folder isn't one without.
                    form.no_folder = false;
                    if s.windows.id(tx.window_key()) == Some(window) {
                        crate::ui::focus(tx, forms::PROJECT_NAME);
                    }
                }
                forms::changed(s);
            }
        },
    );
}

pub(crate) fn picked_path(result: rune::FileDialogResult) -> Result<Option<String>, &'static str> {
    use crate::ui::file_dialog::{Kind, answer};
    answer(result, Kind::Folder, "projects: folder picker")
        .map(|path| path.and_then(|path| path.into_os_string().into_string().ok()))
}

pub(super) fn folder_picker_problem(s: &mut App, target: Target, words: &'static str) {
    s.panes.projects.feedback.insert(
        target,
        super::Feedback {
            detail_agent: None,
            words: words.into(),
            retry: None,
            cannot_ask_first: None,
        },
    );
}

pub(super) fn clear_folder_picker_problem(s: &mut App, target: &Target) {
    use alfonso_core::panes::picker::Kind;
    if s.panes
        .projects
        .feedback
        .get(target)
        .is_some_and(|feedback| Kind::Folder.is_notice(&feedback.words))
    {
        s.panes.projects.feedback.remove(target);
    }
}

/// The random part of the ids of what the form numbered `form` makes. The same
/// for every press of that form: a press the person confirmed to the computer
/// must name the project the first one did.
pub(super) fn id_part(form: u64) -> String {
    // RandomState supplies process-local random keys without another dependency.
    static RANDOM: std::sync::LazyLock<RandomState> = std::sync::LazyLock::new(RandomState::new);
    format!("{:08x}", RANDOM.hash_one(form) as u32)
}

fn submit(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s
        .panes
        .projects
        .form_in(window, pane)
        .filter(|form| form.ready(s))
    else {
        return;
    };
    let Some(list) = form.list(s).and_then(Option::as_ref) else {
        return;
    };
    let name = form.project_name.text.trim();
    // A form ready to send has a folder, or makes a project with none.
    let folder = form.project_folder.as_deref().filter(|_| !form.no_folder);
    let Some(id) = rules::new_project_id(list, name, &id_part(form.number)) else {
        return;
    };
    let key = outbox::new_id();
    let kind_key = outbox::new_id();
    let mut created = None;
    let pending = match &form.kind {
        FormKind::Project { workspace, .. } => Pending::add_project(
            NewProject {
                id: &id,
                name,
                folder,
                key: &key,
            },
            workspace,
            forms::kind(s, form).map(|domain| (domain, kind_key.as_str())),
        ),
        FormKind::Workspace => {
            let name_workspace = form.workspace_name.text.trim();
            let Some(workspace) =
                rules::new_workspace_id(list, name_workspace, &id_part(form.number))
            else {
                return;
            };
            let folder_key = outbox::new_id();
            let pending = Pending::add_workspace(
                NewProject {
                    id: &id,
                    name,
                    folder,
                    key: &key,
                },
                NewWorkspace {
                    id: &workspace,
                    name: name_workspace,
                    key: &outbox::new_id(),
                    folder: form
                        .workspace_folder
                        .as_deref()
                        .map(|path| (path, folder_key.as_str())),
                },
            );
            created = Some(workspace);
            pending
        }
    };
    if send(s, Target::Form(form.number), pending, tx) {
        s.panes
            .projects
            .form
            .as_mut()
            .expect("checked the form")
            .new_workspace = created;
    }
}

/// Opens the question under the row, in `pane` of the window `tx` runs in.
/// Nothing changes yet: the poll step reads what the change would leave
/// behind, and only the question's own press sends it.
fn pack_offer(s: &mut App, pane: u64, project: String, offer: Offer, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let read = s.data.projects.facts.packs.get(&project);
    let offered = read.and_then(|read| rules::pack_offer(read, super::packs::back_to(s, &project)));
    if s.panes.projects.sending.is_some()
        || s.panes.projects.pack_question.is_some()
        || s.windows.get(window).panes.projects.cursor.as_ref()
            != Some(&Pick::Project(project.clone()))
        || offered.as_ref() != Some(&offer)
    {
        return;
    }
    let had = read
        .filter(|read| read.state == PackState::Set)
        .and_then(|read| read.pack.clone());
    let domain = s.data.projects.facts.domains.get(&project).cloned();
    let picked = offer.target().cloned();
    let state = &mut *s.panes.projects;
    state.serial += 1;
    state.pack_question = Some(PackQuestion {
        window,
        pane,
        number: state.serial,
        project,
        offer,
        had,
        domain,
        picked,
        asked: false,
        answer: None,
    });
    // The row's button gives way to the question, so the keyboard goes on
    // from the question's first button.
    crate::ui::focus_when_shown(tx, Action::PackCancel.id());
    crate::ui::sight::show(tx, super::DETAIL, super::draw::PACK_QUESTION);
    s.wake_for_poll();
}

/// Closes the question asked from `pane` in the window `tx` runs in, unless
/// its change is out.
fn close_pack_question(s: &mut App, pane: u64, tx: &Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(question) = s.panes.projects.pack_question_in(window, pane) else {
        return false;
    };
    if s.panes.projects.sending.as_ref() == Some(&Target::Pack(question.project.clone())) {
        return false;
    }
    s.panes.projects.pack_question = None;
    true
}

/// The question's change, pressed as drawn for the question numbered
/// `number`. Everything it rests on is read again first: the question must
/// still be that one, its project still shown with the kind and own pack it
/// had, a pack picked still the fleet's qualifying pin at the same version,
/// and the preview still answering for it. Otherwise nothing is sent.
fn pack_confirm(s: &mut App, pane: u64, number: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(question) = s
        .panes
        .projects
        .pack_question_in(window, pane)
        .filter(|question| question.number == number)
    else {
        return;
    };
    let aim = super::packs::aim(s, question);
    // The domain's words don't decide whether the change is offered.
    if aim == rules::Aim::Gone
        || rules::question(&question.offer, question.answer.as_ref(), None, aim)
            .action
            .is_none()
    {
        return;
    }
    let project = question.project.clone();
    let key = outbox::new_id();
    let (write, had) = match &question.offer {
        Offer::Default => (Write::clear_pack(&project, &key), question.had.clone()),
        Offer::Back(pack) | Offer::Pick(pack) => (
            Write::set_pack(&project, &pack.name, &pack.version, &key),
            None,
        ),
    };
    if send(s, Target::Pack(project.clone()), Pending::one(write), tx) {
        let visit = s.panes.projects.visit;
        s.panes.projects.pack_sent = Some(PackSent {
            project,
            had,
            visit,
        });
    }
}

pub(super) fn send(s: &mut App, target: Target, pending: Pending, tx: &Tx) -> bool {
    if s.panes.projects.sending.is_some() || !source::connected(s) {
        return false;
    }
    let Some(operation) = pending.operation() else {
        return false;
    };
    if !s.allows("Projects & Workspaces", &operation, tx) {
        return false;
    }
    start(s, target, pending);
    true
}

/// Sends what the system's folder picker, opened in the window `window`
/// and holding `token`, answered: only that picker's answer can spend what
/// the press that opened it authorized ([`App::spends_pick`]).
pub(super) fn send_picked(
    s: &mut App,
    window: WindowId,
    token: alfonso_core::gate::PickToken,
    target: Target,
    pending: Pending,
) -> bool {
    let Some(operation) = pending.operation() else {
        return false;
    };
    if s.panes.projects.sending.is_some() || !source::connected(s) {
        s.windows.get_mut(window).gate.cancel_pick(token);
        return false;
    }
    if !s.spends_pick(window, token, &operation) {
        return false;
    }
    start(s, target, pending);
    true
}

fn start(s: &mut App, target: Target, pending: Pending) {
    let state = &mut *s.panes.projects;
    state.feedback.remove(&target);
    state.sending = Some(target);
    source::send(s, pending);
}

pub(super) fn back(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    if tx.focused() == Some(SEARCH) {
        crate::ui::focus(tx, pane_key(pane));
    } else if s
        .panes
        .projects
        .form_in(s.windows.id_of(tx.window_key()), pane)
        .is_some()
    {
        if matches!(
            s.panes.projects.sending,
            Some(Target::Form(_) | Target::PairedForm(..))
        ) {
            return true;
        }
        let state = &mut *s.panes.projects;
        if let Some(form) = state.form.take() {
            state.feedback.remove(&Target::Form(form.number));
            if let Some(picked) = form.picked() {
                state
                    .feedback
                    .remove(&Target::PairedForm(picked.machine.clone(), form.number));
            }
        }
        crate::ui::focus(tx, pane_key(pane));
    } else if super::paired_folders::cancel(s, pane, tx) {
        // A paired workspace folder's review closed.
    } else if super::rebind::cancel(s, pane, tx) {
        // The replacement folder hasn't been accepted.
    } else if bring_escape(s, pane, tx) {
        // The Bring files review closed.
    } else if s
        .panes
        .projects
        .renaming_in(s.windows.id_of(tx.window_key()), pane)
        .is_some()
    {
        // While its name is on its way the field stays, as a form does.
        super::changes::cancel_rename(s, pane, tx);
    } else if super::kind::cancel(s, pane, tx) {
        // The kind review closed.
        crate::ui::focus_when_shown(tx, super::kind::ROW_BUTTON);
    } else if s
        .panes
        .projects
        .pack_picker_in(s.windows.id_of(tx.window_key()), pane)
        .is_some()
    {
        if super::packs::close(s, pane, tx) {
            crate::ui::focus_when_shown(tx, PACK_BUTTON);
        }
    } else if s
        .panes
        .projects
        .pack_question_in(s.windows.id_of(tx.window_key()), pane)
        .is_some()
    {
        // While its change is out the question stays, as a form does.
        if close_pack_question(s, pane, tx) {
            crate::ui::focus_when_shown(tx, PACK_BUTTON);
        }
    } else if narrow(s, tx.window_key(), pane)
        && s.windows.get(tx.window_key()).panes.projects.opened
    {
        s.windows.get_mut(tx.window_key()).panes.projects.opened = false;
        crate::ui::focus(tx, pane_key(pane));
    } else {
        return false;
    }
    true
}

// Bringing a project's files from its folder on one computer to its folder
// on another: what the place observes of each computer for the transfer
// rules (`alfonso_core::panes::project_transfer`), the controls a review
// offers, and what each press does. Every write goes through the input
// gate for exactly the operation the rules name for the review as it
// stands at the press, and is held app-wide in a record from then on.

/// The paired computer `fingerprint` as the transfer rules read it now: its
/// link, the catalog observed on that link, and its pairing's id with the
/// binding that id was read over. Without a link, what was last seen with
/// one stands.
pub(super) fn paired_now(s: &App, fingerprint: &str) -> transfer::Paired {
    let binding = s.data.computer_bindings.get(fingerprint);
    let remembered = Shown::peek(&s.data.project_files)
        .pairings
        .get(fingerprint)
        .copied()
        .unwrap_or_default();
    let (status_binding, last_binding) = match binding {
        Some(binding) => (
            s.data
                .approval_keys
                .status_current(fingerprint, Some(binding.number))
                .then_some(binding.number),
            Some(binding.number),
        ),
        None => (remembered.status_binding, remembered.last_binding),
    };
    transfer::Paired {
        fingerprint: fingerprint.to_owned(),
        link: binding.map(|binding| transfer::Link {
            binding: binding.number,
            catalog: catalog_now(s, fingerprint, binding),
        }),
        cached_pairing_id: s
            .data
            .approval_keys
            .pairing_id(fingerprint)
            .map(str::to_owned),
        status_binding,
        last_binding,
    }
}

/// The catalog the paired computer `fingerprint` gave over `binding`, its
/// link now, as the transfer rules read it; none while it hasn't said.
fn catalog_now(
    s: &App,
    fingerprint: &str,
    binding: &alfonso_core::wire::bindings::Binding,
) -> Option<transfer::Catalog> {
    use crate::source::project_computers::{listing_offer, offer_now};
    use alfonso_core::panes::details_dialog::remote_actions::Offer as Shared;
    let offers = &s.data.details_actions.offers;
    offers.catalog(fingerprint, binding)?;
    let token = match listing_offer(&s.data, fingerprint) {
        Shared::Shared => transfer::Token::Stands,
        Shared::Absent => transfer::Token::Withdrawn,
        Shared::Unknown => transfer::Token::Lapsed,
    };
    let offer = |op| offer_now(&s.data, fingerprint, op);
    Some(transfer::Catalog {
        token,
        offers: transfer::Offers {
            listing: offer(Op::ProjectsEnumerate),
            roster: offer(Op::BackupComputers),
            sources: offer(Op::ProjectFilesSources),
            preview: offer(Op::ProjectFilesPreview),
            run: offer(Op::BackupProjectRun),
            bring: offer(Op::ProjectFilesBring),
        },
        receipt: offers.receipt(fingerprint, binding).unwrap_or_default(),
    })
}

/// This computer's machine id and the paired computers the place can tell
/// apart.
pub(super) fn known(s: &App) -> alfonso_core::panes::projects::placement::Computers<'_> {
    alfonso_core::panes::projects::placement::Computers::new(
        Shown::peek(&s.data.project_computers).this_computer(),
        s.data.links.paired_entries(),
    )
}

fn saved_of<'a>(s: &'a App, machine: &str, project: &str) -> Option<&'a [SavedPair]> {
    Shown::peek(&s.data.project_files)
        .saved(machine, project)
        .and_then(files::Saved::pairs)
}

/// What the transfer rules read of each computer for `project`: this
/// computer, each paired computer the place can tell apart, and each other
/// computer the directory names for the project or `also` names, which the
/// account's paired inventory no longer lists.
pub(super) fn transfer_computers<'a>(
    s: &'a App,
    project: &str,
    also: &[&'a str],
) -> Vec<transfer::Computer<'a>> {
    let held = Shown::peek(&s.data.project_computers);
    let computers = known(s);
    let mut list = Vec::new();
    if let Some(here) = computers.this_computer() {
        list.push(transfer::Computer {
            machine: here,
            seen: transfer::Seen::Here,
            listing: s.data.projects.registry.as_ref(),
            saved: saved_of(s, here, project),
        });
    }
    for candidate in computers.candidates() {
        list.push(transfer::Computer {
            machine: candidate.machine,
            seen: transfer::Seen::Paired(paired_now(s, candidate.fingerprint)),
            listing: held.current(candidate.machine),
            saved: saved_of(s, candidate.machine, project),
        });
    }
    let named = held
        .directory()
        .and_then(|directory| directory.projects.get(project))
        .into_iter()
        .flatten()
        .map(|row| row.computer.machine.as_str());
    for machine in named.chain(also.iter().copied()) {
        if !list.iter().any(|computer| computer.machine == machine) {
            list.push(transfer::Computer {
                machine,
                seen: transfer::Seen::Unpaired,
                listing: None,
                saved: None,
            });
        }
    }
    list
}

/// What the app observes now, as the rules for the writes' records ask it.
pub(super) struct Sight<'a>(pub(super) &'a App);

impl transfer::Sight for Sight<'_> {
    fn paired(&self, fingerprint: &str) -> Option<transfer::Paired> {
        self.0
            .data
            .links
            .paired_entries()
            .iter()
            .any(|entry| entry.fingerprint == fingerprint)
            .then(|| paired_now(self.0, fingerprint))
    }

    fn listing(&self, machine: &str) -> Option<&Listing> {
        let held = Shown::peek(&self.0.data.project_computers);
        if held.this_computer() == Some(machine) {
            self.0.data.projects.registry.as_ref()
        } else {
            held.current(machine)
        }
    }

    fn saved(&self, destination: &str, project: &str) -> Option<&[SavedPair]> {
        saved_of(self.0, destination, project)
    }
}

/// How a request reaches the computer `machine` now: this computer, or a
/// paired one over its current link and the catalog observed on it. None
/// while the place can't tell the computer apart, or it has no link or
/// catalog.
pub(super) fn to(s: &App, machine: &str) -> Option<files::To> {
    let computers = known(s);
    if computers.this_computer() == Some(machine) {
        return Some(files::To::Here);
    }
    let fingerprint = computers.candidate(machine)?.fingerprint;
    let binding = s.data.computer_bindings.get(fingerprint)?.clone();
    let catalog = s
        .data
        .details_actions
        .offers
        .catalog(fingerprint, &binding)?
        .clone();
    Some(files::To::Paired(
        crate::source::projects::paired::Destination { binding, catalog },
    ))
}

/// The session the computer `machine` is asked over now: a paired one's
/// link and the latest catalog it gave over it, and whether the account can
/// give links. None while the place can't tell the computer apart or it
/// has no link.
pub(super) fn session_of(s: &App, machine: &str) -> Option<files::Session> {
    let account = s.data.links.can_link();
    let computers = known(s);
    if computers.this_computer() == Some(machine) {
        return Some(files::Session {
            link: None,
            account,
        });
    }
    let fingerprint = computers.candidate(machine)?.fingerprint;
    let binding = s.data.computer_bindings.get(fingerprint)?;
    let receipt = s
        .data
        .details_actions
        .offers
        .receipt(fingerprint, binding)?;
    Some(files::Session {
        link: Some((binding.number, receipt)),
        account,
    })
}

/// The project whose page pane `pane` of the window `which` shows, with
/// that pane: the place is in sight there, a project is picked, and its
/// detail is open beside the cards or in their place.
pub(super) fn detail_project(s: &App, which: WindowId) -> Option<(u64, String)> {
    let pane = visible(s, which)?;
    let own = &s.windows.get(which).panes.projects;
    let narrow = own.narrow_drawn.get().unwrap_or(true);
    if s.panes.projects.form_in(which, pane).is_some() || (narrow && !own.opened) {
        return None;
    }
    match selection(s, which)? {
        Selection::Project { row, .. } => Some((pane, row.project.id()?.to_owned())),
        _ => None,
    }
}

/// The review open in pane `pane` of the window `which`.
pub(super) fn bring_in(s: &App, which: WindowId, pane: u64) -> Option<&Bring> {
    s.windows
        .get(which)
        .panes
        .projects
        .bring
        .as_ref()
        .filter(|bring| bring.pane == pane)
}

/// Who presses in the review `review` of the window `which`, as the
/// records name an attempt's owner.
pub(super) fn owner(s: &App, which: WindowId, review: u64) -> transfer::Owner {
    transfer::Owner {
        window: s.windows.number(which),
        review,
    }
}

/// The lost write a review reaches, by either of its targets: shown there
/// with the record's own computers, path and point.
fn lost_record<'a>(
    held: &'a files::Held,
    review: &transfer::Review,
) -> Option<&'a transfer::Record> {
    [review.run_target(), review.bring_target()]
        .iter()
        .find_map(|target| held.records.lost(target, &held.marks))
}

/// Whether the attempt this review pressed ended so that it can press the
/// same write again with a new key: engram was busy, or the receiving
/// computer's confirmation wasn't given, and the review still holds what
/// that write needs.
pub(super) fn may_press_again(bring: &Bring, computers: &[transfer::Computer<'_>]) -> bool {
    match &bring.ended {
        None => true,
        Some(settlement) => match &settlement.end {
            transfer::End::Refused(refusal) => {
                matches!(
                    transfer::Class::of_refusal(refusal),
                    transfer::Class::Busy | transfer::Class::NotRun
                ) && bring.review.still_holds(&settlement.write, computers)
            }
            _ => false,
        },
    }
}

/// The controls for bringing files that pane `pane` of the window `which`
/// offers now, by key, in the order Tab reaches them: each only while a
/// press of it can act. Return on a focused one does what a pointer's
/// press does.
pub(super) fn transfer_controls(s: &App, which: WindowId, pane: u64) -> Vec<(String, Action)> {
    let mut controls = Vec::new();
    let Some((shown, project)) = detail_project(s, which) else {
        return controls;
    };
    if shown != pane {
        return controls;
    }
    let mut push = |action: Action| controls.push((action.id(), action));
    let held = Shown::peek(&s.data.project_files);
    let bring = bring_in(s, which, pane).filter(|bring| bring.review.choice().project == project);
    let also: Vec<&str> = bring
        .map(|bring| {
            let choice = bring.review.choice();
            vec![
                choice.source.machine.as_str(),
                choice.destination.machine.as_str(),
            ]
        })
        .unwrap_or_default();
    let computers = transfer_computers(s, &project, &also);
    for machine in transfer::receivers(&project, &computers) {
        if held
            .saved(&machine, &project)
            .is_some_and(|saved| saved.failed().is_some() && !saved.out())
        {
            push(Action::BringSourcesAgain(machine));
        }
    }
    let Some(bring) = bring else {
        let picker = transfer::picker(&project, &computers, &held.marks);
        controls.extend(super::bring::entries(s, which, pane, picker.choices));
        return controls;
    };
    let review = &bring.review;
    let id = review.id();
    if let Some(record) = lost_record(held, review) {
        if held
            .records
            .eligibility(&record.target(), &Sight(s), &held.marks)
            == Some(transfer::Eligibility::Ready)
        {
            push(Action::BringTryAgain(
                record.attempt(),
                record.try_again_operation(),
            ));
        }
        push(Action::BringExit(record.attempt()));
        return controls;
    }
    let invalid = matches!(review.stop(), Some(transfer::Stop::Invalid(_)));
    if !invalid
        && review
            .selection()
            .is_some_and(transfer::RosterCheck::retry_read)
    {
        push(Action::BringRosterAgain(id));
    }
    let ran = matches!(
        bring.ended.as_ref().map(|ended| &ended.end),
        Some(transfer::End::Ran(_))
    );
    if review.backup_ready()
        && !ran
        && !held.records.holds(&review.run_target())
        && may_press_again(bring, &computers)
        && let Some(operation) = review.run_operation(&computers)
    {
        push(Action::BringBackup(id, operation));
    }
    let can_send = !bring.spent && may_press_again(bring, &computers);
    if !invalid && (review.preview().is_none() || !can_send) {
        let latest = review.pin().is_none()
            || matches!(
                review.stop(),
                Some(transfer::Stop::PinMismatch | transfer::Stop::Expired)
            );
        push(Action::BringPreview { review: id, latest });
    }
    if let Some(preview) = review.preview()
        && review.stop().is_none()
    {
        for list in List::ALL {
            if preview.more(list) {
                push(Action::BringMore { review: id, list });
            }
        }
    }
    if review.preview().is_some() {
        push(Action::BringBack(id));
    }
    if can_send
        && !held.records.holds(&review.bring_target())
        && let Some(operation) = review.bring_operation(&computers, &held.marks)
    {
        push(Action::BringSend(id, operation));
    }
    push(Action::BringClose(id));
    controls
}

/// Tests capture a control before a reply changes the review.
/// Return itself must resolve only against the controls the pane draws.
#[cfg(test)]
pub(super) fn transfer_action(
    s: &App,
    which: WindowId,
    pane: u64,
    focused: Option<&str>,
) -> Option<Action> {
    let focused = focused?;
    transfer_controls(s, which, pane)
        .into_iter()
        .find(|(key, _)| key == focused)
        .map(|(_, action)| action)
}

/// The review `review` open in pane `pane` of the window the press `tx`
/// handles, while that pane shows its project's page uncovered.
fn pressed_in(s: &App, pane: u64, review: u64, tx: &Tx) -> Option<WindowId> {
    let window = s.windows.id_of(tx.window_key());
    let bring = bring_in(s, window, pane).filter(|bring| bring.review.id() == review)?;
    let project = &bring.review.choice().project;
    (super::paired::shown_uncovered(s, window, pane)
        && detail_project(s, window).is_some_and(|(_, shown)| shown == *project))
    .then_some(window)
}

/// Sends one read of the review `review` in the window `which` to the
/// computer `machine`.
fn review_read(
    s: &mut App,
    which: WindowId,
    review: u64,
    machine: &str,
    request: alfonso_core::wire::backup::Request,
    (read, step): (u64, files::Step),
) {
    let to = to(s, machine);
    let asked = files::Asked::Review {
        window: s.windows.number(which),
        review,
        read,
        step,
    };
    files::read(s, to, request, asked);
}

/// Opens a review of `choice` in pane `pane` of the window `which`, in
/// place of any review open there, and reads the destination's list of
/// backup computers for it.
fn open_review(s: &mut App, which: WindowId, pane: u64, choice: transfer::Choice) {
    let review = {
        let state = Shown::quiet(&mut s.panes.projects);
        state.reviews += 1;
        state.reviews
    };
    let (review, read) = {
        let computers = transfer_computers(s, &choice.project, &[]);
        transfer::Review::open(review, choice, &computers)
    };
    let id = review.id();
    let destination = review.choice().destination.machine.clone();
    let destination_session = session_of(s, &destination);
    s.windows.get_mut(which).panes.projects.bring = Some(Bring {
        pane,
        review,
        step: Default::default(),
        ended: None,
        spent: false,
        run_held: false,
        destination_session,
    });
    review_read(
        s,
        which,
        id,
        &destination,
        alfonso_core::wire::backup::computers(),
        (read, files::Step::Selection),
    );
}

/// "Bring files…": a review of `choice` opens, while the page still offers
/// that choice.
fn bring_open(s: &mut App, pane: u64, choice: transfer::Choice, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !super::paired::shown_uncovered(s, window, pane)
        || detail_project(s, window).is_none_or(|(_, project)| project != choice.project)
    {
        return;
    }
    let offered = {
        let computers = transfer_computers(s, &choice.project, &[]);
        let marks = &Shown::peek(&s.data.project_files).marks;
        transfer::picker(&choice.project, &computers, marks)
            .choices
            .contains(&choice)
    };
    if offered && choice.ready() {
        open_review(s, window, pane, choice);
    }
}

/// The review's roster read once more, after the last failed or didn't
/// find the source.
fn bring_roster_again(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(window) = pressed_in(s, pane, review, tx) else {
        return;
    };
    let projects = &mut s.windows.get_mut(window).panes.projects;
    let Some(bring) = projects.bring.as_mut() else {
        return;
    };
    if !bring
        .review
        .selection()
        .is_some_and(transfer::RosterCheck::retry_read)
    {
        return;
    }
    let destination = bring.review.choice().destination.machine.clone();
    if let Some(read) = bring.review.read_selection_again() {
        review_read(
            s,
            window,
            review,
            &destination,
            alfonso_core::wire::backup::computers(),
            (read, files::Step::Selection),
        );
    }
}

/// A Preview press: the destination's roster is read first, and the
/// preview follows only once it matches the source.
fn bring_preview(s: &mut App, pane: u64, review: u64, latest: bool, tx: &mut Tx) {
    let Some(window) = pressed_in(s, pane, review, tx) else {
        return;
    };
    let projects = &mut s.windows.get_mut(window).panes.projects;
    let Some(bring) = projects.bring.as_mut() else {
        return;
    };
    let Some(read) = bring.review.press_preview(latest) else {
        return;
    };
    bring.ended = None;
    bring.spent = false;
    let destination = bring.review.choice().destination.machine.clone();
    review_read(
        s,
        window,
        review,
        &destination,
        alfonso_core::wire::backup::computers(),
        (read, files::Step::Roster),
    );
}

/// Show more under `list`: its next page, read from the destination.
fn bring_more(s: &mut App, pane: u64, review: u64, list: List, tx: &mut Tx) {
    let Some(window) = pressed_in(s, pane, review, tx) else {
        return;
    };
    let projects = &mut s.windows.get_mut(window).panes.projects;
    let Some(bring) = projects.bring.as_mut() else {
        return;
    };
    let Some((read, request)) = bring.review.show_more(list) else {
        return;
    };
    let destination = bring.review.choice().destination.machine.clone();
    review_read(
        s,
        window,
        review,
        &destination,
        request,
        (read, files::Step::Page),
    );
}

/// Sends the first attempt of the write `new`, pressed in the review
/// `review` of the window `which`: a record holds its target from now on.
fn press_write(s: &mut App, which: WindowId, review: u64, new: transfer::NewWrite) {
    let owner = owner(s, which, review);
    let mut attempt = None;
    Shown::apply(&mut s.data.project_files, |held| {
        attempt = held.records.press(new, owner);
        attempt.is_some()
    });
    let Some(attempt) = attempt else {
        return;
    };
    if let Some(bring) = s.windows.get_mut(which).panes.projects.bring.as_mut() {
        bring.ended = None;
    }
    dispatch_write(s, attempt);
}

/// Hands the write of `attempt`, the current attempt of its record, to a
/// task for the computer it goes to.
pub(super) fn dispatch_write(s: &mut App, attempt: transfer::Attempt) {
    let Some((machine, request)) = Shown::peek(&s.data.project_files)
        .records
        .of(attempt)
        .map(|record| (record.request_target().to_owned(), record.request()))
    else {
        return;
    };
    let to = to(s, &machine);
    files::send(s, to, attempt, request);
}

/// "Back up now…": the backup of the review's project on its source, as
/// the press was drawn for it. A sibling folder added or removed there, or
/// the source's link or catalog replaced, since it was drawn makes it act
/// on nothing.
fn bring_backup(s: &mut App, pane: u64, review: u64, drawn: Operation, tx: &mut Tx) {
    let Some(window) = pressed_in(s, pane, review, tx) else {
        return;
    };
    let control = Action::BringBackup(review, drawn.clone()).id();
    let Some((operation, new)) = (|| {
        let bring = bring_in(s, window, pane)?;
        let held = Shown::peek(&s.data.project_files);
        let computers = transfer_computers(s, &bring.review.choice().project, &[]);
        let ran = matches!(
            bring.ended.as_ref().map(|ended| &ended.end),
            Some(transfer::End::Ran(_))
        );
        if ran || !may_press_again(bring, &computers) {
            return None;
        }
        let operation = bring
            .review
            .run_operation(&computers)
            .filter(|now| *now == drawn)?;
        let new = bring.review.run_write(&computers)?;
        (!held.records.holds(&new.target())).then_some((operation, new))
    })() else {
        return;
    };
    if s.allows(&control, &operation, tx) {
        press_write(s, window, review, new);
    }
}

/// Bring files, or Refresh: the copy of the review's preview, as the press
/// was drawn for it. A press drawn on an earlier review, preview, link,
/// catalog or pairing acts on nothing.
fn bring_send(s: &mut App, pane: u64, review: u64, drawn: Operation, tx: &mut Tx) {
    let Some(window) = pressed_in(s, pane, review, tx) else {
        return;
    };
    let control = Action::BringSend(review, drawn.clone()).id();
    let Some((operation, new)) = (|| {
        let bring = bring_in(s, window, pane)?;
        let held = Shown::peek(&s.data.project_files);
        let computers = transfer_computers(s, &bring.review.choice().project, &[]);
        if bring.spent || !may_press_again(bring, &computers) {
            return None;
        }
        let operation = bring
            .review
            .bring_operation(&computers, &held.marks)
            .filter(|now| *now == drawn)?;
        let new = bring.review.bring_write(&computers, &held.marks)?;
        (!held.records.holds(&new.target())).then_some((operation, new))
    })() else {
        return;
    };
    if s.allows(&control, &operation, tx) {
        press_write(s, window, review, new);
    }
}

/// Try again on the lost write this review reaches, as drawn for its
/// attempt: the record moves to its next attempt, owned by this review,
/// and first reads the roster of the record's own roster destination.
/// Nothing else is sent until that answers.
fn bring_try_again(
    s: &mut App,
    pane: u64,
    drawn: transfer::Attempt,
    operation: Operation,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = bring_in(s, window, pane).map(|bring| bring.review.id()) else {
        return;
    };
    if pressed_in(s, pane, review, tx).is_none() {
        return;
    }
    let ready = {
        let held = Shown::peek(&s.data.project_files);
        let review = &bring_in(s, window, pane)
            .expect("checked the review")
            .review;
        lost_record(held, review).is_some_and(|record| {
            record.attempt() == drawn
                && record.try_again_operation() == operation
                && held
                    .records
                    .eligibility(&record.target(), &Sight(s), &held.marks)
                    == Some(transfer::Eligibility::Ready)
        })
    };
    let control = Action::BringTryAgain(drawn, operation.clone()).id();
    if !ready || !s.allows(&control, &operation, tx) {
        return;
    }
    let owner = owner(s, window, review);
    let (records, attempt) = {
        let held = Shown::peek(&s.data.project_files);
        let mut records = held.records.clone();
        let attempt = records.try_again(drawn, owner, &Sight(s), &held.marks);
        (records, attempt)
    };
    let Some(attempt) = attempt else {
        return;
    };
    s.data.project_files.records = records;
    if let Some(bring) = s.windows.get_mut(window).panes.projects.bring.as_mut() {
        bring.ended = None;
    }
    let Some(destination) = Shown::peek(&s.data.project_files)
        .records
        .of(attempt)
        .map(|record| record.roster_destination().to_owned())
    else {
        return;
    };
    let to = to(s, &destination);
    files::read(
        s,
        to,
        alfonso_core::wire::backup::computers(),
        files::Asked::Roster(attempt),
    );
}

/// The way out of the lost write this review reaches, as drawn for its
/// attempt: the record is let go, and a new write needs a fresh preview, or
/// a fresh roster for a backup, and a new key.
fn bring_exit(s: &mut App, pane: u64, drawn: transfer::Attempt, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = bring_in(s, window, pane).map(|bring| bring.review.id()) else {
        return;
    };
    if pressed_in(s, pane, review, tx).is_none() {
        return;
    }
    let reached = {
        let held = Shown::peek(&s.data.project_files);
        let review = &bring_in(s, window, pane)
            .expect("checked the review")
            .review;
        lost_record(held, review).is_some_and(|record| record.attempt() == drawn)
    };
    if reached {
        Shown::apply(&mut s.data.project_files, |held| held.records.exit(drawn));
    }
}

/// Back from a preview: a new review of the same folders, with no preview,
/// no point of its own and its own roster read.
fn bring_back(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(window) = pressed_in(s, pane, review, tx) else {
        return;
    };
    let Some(choice) = bring_in(s, window, pane).map(|bring| bring.review.choice().clone()) else {
        return;
    };
    open_review(s, window, pane, choice);
}

/// Cancel or Done: the review closes, and the keyboard goes back to the
/// page. A write it pressed stays held.
fn bring_close(s: &mut App, pane: u64, review: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(bring) = bring_in(s, window, pane).filter(|bring| bring.review.id() == review) else {
        return false;
    };
    let entry = super::bring::entry_key(bring.review.choice());
    s.windows.get_mut(window).panes.projects.bring = None;
    crate::ui::focus_when_shown(tx, entry);
    true
}

/// Escape closes the review open in pane `pane`, as Cancel does.
fn bring_escape(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    match bring_in(s, window, pane).map(|bring| bring.review.id()) {
        Some(review) => bring_close(s, pane, review, tx),
        None => false,
    }
}

/// A computer's saved pairs read again, after its read failed: every
/// window showing the project asks for them afresh.
fn bring_sources_again(s: &mut App, pane: u64, machine: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((_, project)) = detail_project(s, window).filter(|(shown, _)| *shown == pane) else {
        return;
    };
    let receiver = {
        let computers = transfer_computers(s, &project, &[]);
        transfer::receivers(&project, &computers).contains(&machine.to_owned())
    };
    if receiver {
        Shown::apply(&mut s.data.project_files, |held| {
            held.stale(machine, &project);
            true
        });
        s.wake_for_poll();
    }
}
