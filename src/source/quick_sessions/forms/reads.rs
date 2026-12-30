//! What the forms choose from, read over each computer's own link: its
//! projects with the folders approved there (`enumerate`), and the
//! models its runners offer (`route.head_choices`), the same reads Hire
//! makes.
//!
//! Everything here belongs to the link it was read over. Once that link is
//! replaced or gone it is all dropped, and an answer still on its way over
//! it is never taken. While a list is being read again the form keeps
//! showing the last one, but nothing is sent on it: core is told the list is
//! still to come.

use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::log_line;
use alfonso_core::panes::details_dialog::harness::{self, Label, Offered, offered};
use alfonso_core::panes::model_dialog::{Offers, unchosen_effort};
use alfonso_core::panes::paid_fold;
use alfonso_core::panes::projects::{folders, groups, missing_folder_summary};
use alfonso_core::panes::quick_sessions::{
    FolderSnapshot, ModelRead, ModelSnapshot, OpenSnapshots, OwnerKey,
};
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::harness_switch::{choices_params_under, choices_reply};
use alfonso_core::wire::head_model::{Choices, Selection};
use alfonso_core::wire::model_names::Names;
use alfonso_core::wire::projects::{self as wire, ApprovalState, Listing};
use alfonso_core::wire::{Op, call_options, call_routing, full_read_options};

use super::super::proof::runner_of;
use super::super::readiness::exact_transport;
use super::super::{Binding, Live};
use super::{NewPrograms, Picks};

/// A project a form may choose.
#[derive(Clone, Debug)]
pub(crate) struct Project {
    pub(crate) id: String,
    /// "Workspace / project", or the project's name alone.
    pub(crate) name: String,
    /// The folders approved on that computer, exactly as it spells them, in
    /// the project's own order.
    pub(crate) folders: Vec<String>,
    pub(crate) missing: Vec<String>,
    pub(crate) missing_summary: Option<&'static str>,
    /// Changes only when its folders do.
    pub(super) revision: u64,
}

/// The models one runner offers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Models {
    choices: Choices,
    offered: Vec<Offered>,
}

impl Models {
    fn new(choices: Choices) -> Self {
        Self {
            offered: offered(choices.clone()),
            choices,
        }
    }

    fn selection(&self, at: usize) -> Option<Selection> {
        let model = &self.offered.get(at)?.model;
        Some(Selection {
            provider: model.provider.clone(),
            model: model.model.clone(),
            variant: None,
            service_tier: None,
        })
    }

    fn at(&self, model: &Selection) -> Option<usize> {
        self.choices.models.iter().position(|choice| {
            choice.provider == model.provider
                && choice.model == model.model
                && model
                    .variant
                    .as_ref()
                    .is_none_or(|variant| choice.variants.contains(variant))
                && model
                    .service_tier
                    .as_ref()
                    .is_none_or(|tier| choice.service_tiers.contains(tier))
        })
    }

    /// Whether the runner offers exactly `model`, with its effort and speed.
    pub(crate) fn offers(&self, model: &Selection) -> bool {
        self.at(model).is_some()
    }

    pub(super) fn with_recommended_effort(&self, model: Selection) -> Selection {
        self.choices.with_recommended_effort(model)
    }

    /// The model a new form starts with: the first an account's plan covers,
    /// as in Hire.
    pub(super) fn first(&self) -> Option<Selection> {
        let at = paid_fold::first(self.offered.len(), |at| self.offered[at].paid())?;
        self.selection(at)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.offered.is_empty()
    }

    pub(crate) fn empty_notice(
        &self,
        harness: &str,
        computer: Option<&str>,
    ) -> Option<alfonso_core::panes::empty_models::Notice> {
        alfonso_core::panes::empty_models::for_list(&self.choices, harness, computer)
    }

    /// `model` as the Model field names it.
    pub(crate) fn label(&self, model: &Selection, names: &Names) -> Option<Label> {
        harness::label(&self.offered, self.at(model)?, names)
    }

    pub(crate) fn effort_note(&self, model: &Selection) -> Option<&'static str> {
        unchosen_effort(model, &self.choices.models[self.at(model)?])
    }

    /// The provider of `model`, when another model offered reads the same.
    pub(crate) fn shared_name_provider(&self, model: &Selection, names: &Names) -> Option<String> {
        harness::shared_name_provider(&self.offered, self.at(model)?, names)
    }

    /// The whole list, for the dialog the model is chosen in.
    pub(crate) fn offers_listed(&self) -> Offers<'_> {
        Offers::Listed(&self.choices)
    }
}

/// One list, as far as it was read over the link now.
struct Read<T> {
    known: Option<T>,
    /// Why the last read gave no list.
    failed: Option<String>,
    /// Changes whenever what the last read gave does.
    revision: u64,
    /// The number of the read on its way.
    out: Option<u64>,
    /// Another read is due once none is on its way.
    due: bool,
    pending_retry: Option<(std::time::Instant, bool)>,
}

impl<T> Default for Read<T> {
    fn default() -> Self {
        Self {
            known: None,
            failed: None,
            revision: 0,
            out: None,
            due: true,
            pending_retry: None,
        }
    }
}

impl<T> Read<T> {
    /// The list, unless the last read failed.
    fn list(&self) -> Option<&T> {
        self.known.as_ref().filter(|_| self.failed.is_none())
    }

    /// Whether what the last read gave is what core may be told: no other
    /// read is due or on its way.
    fn settled(&self) -> bool {
        self.out.is_none() && !self.due && (self.known.is_some() || self.failed.is_some())
    }

    /// Whether a read answers now in place of number `number`.
    fn answers(&mut self, number: u64) -> bool {
        let awaited = self.out == Some(number);
        if awaited {
            self.out = None;
        }
        awaited
    }
}

/// What one computer's link gave.
struct Lists {
    route: Binding,
    projects: Read<Vec<Project>>,
    models: BTreeMap<&'static str, Read<Models>>,
}

#[cfg(test)]
#[test]
fn empty_model_reasons_in_quick_session_lists_are_distinct() {
    use alfonso_core::panes::empty_models::Open;
    for (reason, open) in [
        ("", Some(Open::SignIns)),
        ("list_pending", Some(Open::SignIns)),
        ("no_login_fits", Some(Open::SignIns)),
        ("switched_off", Some(Open::Routing)),
        ("keys_withheld", None),
    ] {
        let reply = serde_json::json!({"result": {
            "catalog_version": "41", "runner_module": "broca", "models": [], "empty": {"reason": reason}
        }});
        let models = Models::new(choices_reply(Ok(reply.to_string().into_bytes())).unwrap());
        let here = models.empty_notice("broca", None).unwrap();
        assert_eq!(here.open, open);
        assert_eq!(
            here.words.contains("isn’t allowed"),
            reason == "keys_withheld"
        );
        assert_eq!(
            models.empty_notice("broca", Some("Birch")).unwrap().open,
            None
        );
    }
}

/// An answer on its way to the pass.
struct Answer {
    owner: OwnerKey,
    number: u64,
    list: List,
}

enum List {
    Projects(Result<Listing, String>),
    Models(&'static str, Result<Choices, String>),
}

/// The lists of every computer a form is on, and the models of those whose
/// running session a model picker is open over.
#[derive(Default)]
pub(crate) struct Reads {
    owners: BTreeMap<OwnerKey, Lists>,
    /// Numbers every read and every change of a list.
    serial: u64,
    answers: Vec<Answer>,
}

impl Reads {
    /// `owner`'s projects, unless the last read of them failed.
    pub(crate) fn projects(&self, owner: &OwnerKey) -> Option<&[Project]> {
        self.owners.get(owner)?.projects.list().map(Vec::as_slice)
    }

    /// The project `picks` names, as its computer lists it.
    pub(crate) fn project(&self, picks: &Picks) -> Option<&Project> {
        let wanted = picks.project.as_ref()?;
        self.projects(picks.owner.as_ref()?)?
            .iter()
            .find(|project| &project.id == wanted)
    }

    /// The models `owner`'s runner for `harness` offers, unless the last
    /// read of them failed.
    pub(crate) fn models(&self, owner: &OwnerKey, harness: &str) -> Option<&Models> {
        self.owners.get(owner)?.models.get(harness)?.list()
    }

    pub(crate) fn projects_failed(&self, owner: &OwnerKey) -> bool {
        self.owners
            .get(owner)
            .is_some_and(|lists| lists.projects.failed.is_some())
    }

    pub(crate) fn models_failed(&self, owner: &OwnerKey, harness: &str) -> bool {
        self.owners
            .get(owner)
            .and_then(|lists| lists.models.get(harness))
            .is_some_and(|read| read.failed.is_some())
    }

    /// Whether the models' list is settled, and at which revision.
    pub(super) fn models_at(&self, owner: &OwnerKey, harness: &str) -> Option<(bool, u64)> {
        let read = self.owners.get(owner)?.models.get(harness)?;
        Some((read.settled(), read.revision))
    }

    /// Whether the list the project of `picks` is in is settled, and at
    /// which revision its folders are. None without a project.
    pub(super) fn folders_at(&self, picks: &Picks) -> Option<(bool, u64)> {
        let settled = self.owners.get(picks.owner.as_ref()?)?.projects.settled();
        Some((settled, self.project(picks)?.revision))
    }

    /// What core checks `picks` against: the lists as last read, and only
    /// while no newer read of them is still to answer.
    pub(super) fn snapshots<'a>(
        &'a self,
        owner: &'a OwnerKey,
        picks: &'a Picks,
    ) -> OpenSnapshots<'a> {
        let lists = self.owners.get(owner);
        let harness = picks.harness.unwrap_or_default();
        let models = lists
            .and_then(|lists| lists.models.get(harness))
            .filter(|read| read.settled());
        let project = lists
            .filter(|lists| lists.projects.settled())
            .and_then(|_| self.project(picks));
        OpenSnapshots {
            models: ModelSnapshot {
                owner,
                runner: picks.runner().unwrap_or_default(),
                harness,
                revision: models.map_or(0, |read| read.revision),
                read: match models {
                    None => ModelRead::Pending,
                    Some(read) => match (&read.failed, &read.known) {
                        (Some(why), _) => ModelRead::Failed(why),
                        (None, Some(models)) => ModelRead::Read(&models.choices),
                        (None, None) => ModelRead::Pending,
                    },
                },
            },
            folders: FolderSnapshot {
                owner,
                project_id: picks.project.as_deref().unwrap_or_default(),
                revision: project.map_or(0, |project| project.revision),
                approved: project.map_or(&[], |project| &project.folders),
            },
        }
    }

    /// Reads `owner`'s lists again: its projects, and the models of
    /// `harness`. The other runners' models are read again when picked.
    pub(super) fn see(&mut self, owner: &OwnerKey, harness: Option<&'static str>) {
        let Some(lists) = self.owners.get_mut(owner) else {
            return;
        };
        lists.projects.due = true;
        lists.models.retain(|held, _| harness == Some(*held));
        for read in lists.models.values_mut() {
            read.due = true;
        }
    }

    /// Wants the models of `owner`'s runner for `harness` read, if they
    /// weren't yet.
    pub(super) fn want(&mut self, owner: &OwnerKey, harness: Option<&'static str>) {
        if let (Some(lists), Some(harness)) = (self.owners.get_mut(owner), harness) {
            lists.models.entry(harness).or_default();
        }
    }

    /// Reads the models of `owner`'s runner for `harness` again, for a model
    /// picker that opened over a running session. The last list stays until
    /// the new one comes. A computer nothing was read of yet is read from as
    /// soon as the picker wants its models ([`Self::want`]).
    pub(super) fn reread_models(&mut self, owner: &OwnerKey, harness: &'static str) {
        if let Some(lists) = self.owners.get_mut(owner) {
            lists.models.entry(harness).or_default().due = true;
        }
    }

    /// Whether nothing is held of any computer.
    pub(super) fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }

    pub(super) fn retry_pending(
        &mut self,
        owner: &OwnerKey,
        harness: Option<&str>,
        now: std::time::Instant,
        tx: &mut rune::Tx,
    ) {
        let Some(read) = self
            .owners
            .get_mut(owner)
            .and_then(|lists| lists.models.get_mut(harness?))
        else {
            return;
        };
        let Some((at, armed)) = &mut read.pending_retry else {
            return;
        };
        let wait = at.saturating_duration_since(now);
        if wait.is_zero() {
            read.due = true;
            read.pending_retry = None;
        } else if !*armed {
            *armed = true;
            tx.wake_after(wait);
        }
    }

    /// Reads the list for `harness` on `owner` at once if it says that no
    /// sign-in fits: the program was installed since.
    pub(super) fn read_for_a_new_program(&mut self, owner: &OwnerKey, harness: &str) {
        if let Some(lists) = self.owners.get_mut(owner)
            && let Some(read) = lists.models.get_mut(harness)
        {
            let known = read.known.as_ref();
            read.due |= read.pending_retry.is_none()
                && known.is_some_and(|models| models.choices.lacks_a_sign_in());
        }
    }

    /// Reads the lists of `owner` again that are empty because its routing may
    /// not see some keys. Each stays until its new one comes.
    pub(super) fn reread_withheld(&mut self, owner: &OwnerKey) {
        let lists = self.owners.get_mut(owner);
        for read in lists
            .into_iter()
            .flat_map(|lists| lists.models.values_mut())
        {
            let known = read.known.as_ref();
            read.due |= known.is_some_and(|models| models.choices.withheld().is_some());
        }
    }

    /// Takes the links as they stand now, dropping whatever was read over
    /// another, then the answers that came over them. Whether a list a form
    /// shows changed.
    pub(super) fn take(
        &mut self,
        routes: &BTreeMap<OwnerKey, Binding>,
        new_programs: &NewPrograms,
        now: std::time::Instant,
    ) -> bool {
        let before = self.owners.len();
        self.owners.retain(|owner, lists| {
            routes
                .get(owner)
                .is_some_and(|route| same_route(route, &lists.route))
        });
        let mut changed = self.owners.len() != before;
        for (owner, route) in routes {
            self.owners.entry(owner.clone()).or_insert_with(|| Lists {
                route: route.clone(),
                projects: Read::default(),
                models: BTreeMap::new(),
            });
        }
        for answer in std::mem::take(&mut self.answers) {
            changed |= self.answered(answer, new_programs, now);
        }
        changed
    }

    fn answered(
        &mut self,
        answer: Answer,
        new_programs: &NewPrograms,
        now: std::time::Instant,
    ) -> bool {
        let Answer {
            owner,
            number,
            list,
        } = answer;
        let Some(lists) = self.owners.get_mut(&owner) else {
            return false;
        };
        self.serial += 1;
        let revision = self.serial;
        match list {
            List::Projects(read) => {
                if !lists.projects.answers(number) {
                    return false;
                }
                match read.and_then(|listing| {
                    projects(&listing, lists.projects.known.as_deref(), revision)
                        .ok_or_else(|| "no list of projects".to_owned())
                }) {
                    Ok(list) => {
                        lists.projects.known = Some(list);
                        lists.projects.failed = None;
                    }
                    Err(why) => {
                        log_line!("quick sessions: projects not read: {why}");
                        lists.projects.failed = Some(why);
                    }
                }
                lists.projects.revision = revision;
            }
            List::Models(harness, read) => {
                let Some(held) = lists.models.get_mut(harness) else {
                    return false;
                };
                if !held.answers(number) {
                    return false;
                }
                let new_program = new_programs.has(&owner, harness);
                let read = match new_program {
                    true => read.map(|list| list.of_a_new_program(new_programs.routing.as_deref())),
                    false => read,
                };
                held.pending_retry = read
                    .as_ref()
                    .ok()
                    .filter(|choices| {
                        choices.empty_reason
                            == Some(alfonso_core::wire::head_model::EmptyReason::ListPending)
                            || new_program && choices.lacks_a_sign_in()
                    })
                    .map(|_| (now + alfonso_core::panes::empty_models::RETRY, false));
                match read.map(Models::new) {
                    Ok(models) => {
                        // The same list again leaves a review of it standing.
                        if held.failed.take().is_some() || held.known.as_ref() != Some(&models) {
                            held.known = Some(models);
                            held.revision = revision;
                        }
                    }
                    Err(why) => {
                        log_line!("quick sessions: models not read: {why}");
                        held.failed = Some(why);
                        held.revision = revision;
                    }
                }
            }
        }
        true
    }

    /// Has a picture's form hold `projects`, and `models` for the harness
    /// named beside them, as if `route`'s computer had answered with them.
    pub(in crate::source::quick_sessions) fn scene(
        &mut self,
        route: &Binding,
        listing: &Listing,
        (harness, models): (&'static str, Choices),
    ) {
        fn read<T>(known: Option<T>) -> Read<T> {
            Read {
                known,
                due: false,
                ..Read::default()
            }
        }
        let lists = Lists {
            route: route.clone(),
            projects: read(projects(listing, None, 1)),
            models: BTreeMap::from([(harness, read(Some(Models::new(models))))]),
        };
        self.owners.insert(route.owner.clone(), lists);
    }

    /// Sends each read that is due, over the link its computer has now. The
    /// projects are read only of the computers `forms` are on: a session that
    /// runs chooses none.
    pub(super) fn start(
        &mut self,
        live: &Live,
        routes: &BTreeMap<OwnerKey, Binding>,
        forms: &BTreeSet<OwnerKey>,
    ) {
        let serial = &mut self.serial;
        for (owner, lists) in &mut self.owners {
            let Some(route) = routes.get(owner) else {
                continue;
            };
            if forms.contains(owner) && lists.projects.due && lists.projects.out.is_none() {
                *serial += 1;
                lists.projects.due = false;
                lists.projects.out = Some(*serial);
                send(live, route, *serial, None);
            }
            for (harness, read) in &mut lists.models {
                if read.due && read.out.is_none() {
                    *serial += 1;
                    read.due = false;
                    read.pending_retry = None;
                    read.out = Some(*serial);
                    send(live, route, *serial, Some(harness));
                }
            }
        }
    }
}

/// Whether two links are the very same one.
pub(in crate::source::quick_sessions) fn same_route(a: &Binding, b: &Binding) -> bool {
    a.owner == b.owner && a.generation == b.generation && exact_transport(&a.conn, &b.conn)
}

/// Reads the models of `harness`, or the projects for none, over `route`.
fn send(live: &Live, route: &Binding, number: u64, harness: Option<&'static str>) {
    let (out, conn, owner) = (live.out.clone(), route.conn.clone(), route.owner.clone());
    live.runtime.spawn(async move {
        let list = match harness {
            None => List::Projects(read_projects(&conn).await),
            Some(harness) => List::Models(harness, read_models(&conn, harness).await),
        };
        out.change(move |data| {
            data.quick_sessions.forms.reads.answers.push(Answer {
                owner,
                number,
                list,
            });
        });
    });
}

async fn read_projects(conn: &Conn) -> Result<Listing, String> {
    let request = wire::enumerate();
    let reply = conn
        .call(request.op(), request.params(), full_read_options())
        .await
        .map_err(|error| error.to_string())?;
    wire::listing(&reply).map_err(|error| error.to_string())
}

async fn read_models(conn: &Conn, harness: &str) -> Result<Choices, String> {
    let runner = runner_of(harness).ok_or_else(|| format!("no runner runs {harness}"))?;
    let params = choices_params_under(runner, harness);
    let reply = match conn {
        // This computer's daemon says which module does its routing.
        Conn::Here(consumer) => {
            call_routing(consumer, Op::RoutingHeadChoices, &params, call_options()).await
        }
        Conn::Paired { .. } => {
            conn.call(Op::RoutingHeadChoices, &params, call_options())
                .await
        }
    };
    choices_reply(reply)
}

/// The projects of `listing` a form may choose, in the order the Projects
/// place lists them, each with the folders approved there. A project keeps
/// its revision from `before` while its folders are the same. One with no
/// id, or an id another row also has, can't be named exactly and is left
/// out. None when the reply gave no list of projects at all.
fn projects(listing: &Listing, before: Option<&[Project]>, revision: u64) -> Option<Vec<Project>> {
    let rows = listing.projects.as_ref()?;
    let mut ordered: Vec<(Option<&str>, &wire::Project)> = Vec::new();
    for group in groups(listing, "") {
        let workspace = group
            .group
            .workspace
            .map(|workspace| workspace.name.as_str());
        ordered.extend(group.projects.iter().map(|row| (workspace, row.project)));
    }
    // A project whose workspace isn't listed is still a project.
    for row in rows {
        if !ordered.iter().any(|(_, listed)| std::ptr::eq(*listed, row)) {
            ordered.push((None, row));
        }
    }
    let list = ordered
        .into_iter()
        .filter_map(|(workspace, project)| {
            let id = project.id()?;
            if rows.iter().filter(|row| row.id() == Some(id)).count() != 1 {
                return None;
            }
            let approved: Vec<String> = folders(project)
                .into_iter()
                .filter(|folder| {
                    folder.state() == Some(ApprovalState::Approved)
                        && !folder.path.trim().is_empty()
                })
                .map(|folder| folder.path.to_owned())
                .collect();
            let revision = before
                .into_iter()
                .flatten()
                .find(|held| held.id == id && held.folders == approved)
                .map_or(revision, |held| held.revision);
            Some(Project {
                id: id.to_owned(),
                name: match workspace {
                    Some(workspace) => format!("{workspace} / {}", project.name),
                    None => project.name.clone(),
                },
                folders: approved,
                missing: folders(project)
                    .into_iter()
                    .filter(|folder| folder.missing())
                    .map(|folder| folder.path.to_owned())
                    .collect(),
                missing_summary: missing_folder_summary(project),
                revision,
            })
        })
        .collect();
    Some(list)
}
