//! Reads and saves the local user's speech model setting. The settings watch
//! invalidates the read a press rested on; it never sends a write itself.

use std::sync::Arc;
use std::time::Instant;

use alfonso_core::panes::settings::{review, speech_choice as rules};
use alfonso_core::panes::speech_model::Choice;
use alfonso_core::wire::settings::{
    DraftKey, Level, PlanView, WatchEvent, digest, plan_of, schema_of, show_of,
};
use subc_client_rs::{ConfigPlanView, ConfigThrough, SubcConsumer};

use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::{App, WindowId};

use super::{Data, Held};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Ticket {
    epoch: u64,
    serial: u64,
}

struct Pressed {
    ticket: Ticket,
    revision: u64,
    window: WindowId,
    opening: u64,
    id: String,
    deadline: Instant,
}

struct Planned {
    digest: String,
    editor_plan: bool,
    view: Option<PlanView>,
}

enum Save {
    Planning(Pressed, Option<Result<Box<Planned>, ()>>),
    Applying(Ticket, String),
    Checking { id: String, refused: bool },
}

#[derive(Default)]
pub(super) struct Settings {
    visible: bool,
    once: bool,
    due: bool,
    watching: bool,
    read: Option<(Ticket, bool)>,
    saved: Option<(Ticket, rules::Saved)>,
    saving: Option<Save>,
    failed: bool,
    serial: u64,
}

impl Settings {
    pub(super) fn checking(&self) -> bool {
        self.read.is_some() || self.due || self.saving.is_some()
    }

    pub(super) fn given_choice(&mut self) {
        self.serial += 1;
    }

    fn ticket(&mut self, epoch: u64) -> Ticket {
        self.given_choice();
        Ticket {
            epoch,
            serial: self.serial,
        }
    }

    fn wants_watch(&self) -> bool {
        self.visible
    }

    fn begin_read(&mut self, epoch: u64) -> Option<Ticket> {
        if self.read.is_some()
            || !self.due
            || !(self.visible || self.once || matches!(self.saving, Some(Save::Checking { .. })))
        {
            return None;
        }
        self.due = false;
        let ticket = self.ticket(epoch);
        self.read = Some((ticket, std::mem::take(&mut self.once)));
        Some(ticket)
    }
}

/// A control can retain this with what it drew and compare it before using
/// its press. Reading the same value again does not revive an older press.
pub(crate) fn choice_revision(s: &App) -> Option<u64> {
    let held = &*s.data.speech_models;
    if s.sample() && held.choice != Choice::NotDeclared {
        return Some(held.personal.serial);
    }
    #[cfg(test)]
    if held.sent.is_some() && held.choice != Choice::NotDeclared {
        return Some(held.personal.serial);
    }
    held.personal
        .saved
        .as_ref()
        .map(|(ticket, _)| ticket.serial)
}

/// Requests one read without keeping the settings watch open away from the dialog.
pub(crate) fn want_choice(s: &mut App) {
    if sends(s) {
        Shown::apply(&mut s.data.speech_models, |held| {
            held.personal.once = true;
            invalidate(held)
        });
    }
    s.wake_for_poll();
}

pub(crate) fn saving(s: &App) -> bool {
    s.data.speech_models.personal.saving.is_some()
}

pub(crate) fn choice_failure(s: &App) -> bool {
    s.data.speech_models.personal.failed
}

pub(in crate::source) fn wants_watch(data: &Data) -> bool {
    Shown::peek(&data.speech_models).personal.wants_watch()
}

pub(in crate::source) fn settings_watch(data: &mut Data, event: &WatchEvent) {
    let resync = matches!(event, WatchEvent::Resync(_));
    if resync
        || matches!(event, WatchEvent::Change { module_id, project_id: None, workspace_id: None, .. } if module_id == rules::MODULE)
    {
        Shown::apply(&mut data.speech_models, |held| {
            held.personal.watching |= resync;
            invalidate(held)
        });
    }
}

pub(in crate::source) fn settings_watch_lost(data: &mut Data) {
    Shown::apply(&mut data.speech_models, |held| {
        held.personal.watching = false;
        invalidate(held)
    });
}

fn invalidate(held: &mut Held) -> bool {
    let settings = &mut held.personal;
    settings.due = true;
    // Keep an explicit request through an invalidation that overtook its reply.
    settings.once |= settings.read.take().is_some_and(|(_, once)| once);
    if settings.saved.take().is_some() {
        held.choice = Choice::NotDeclared;
        return true;
    }
    false
}

pub(super) fn connection_changed(data: &mut Data) {
    settings_watch_lost(data);
    Shown::apply(&mut data.speech_models, |held| {
        let settings = &mut held.personal;
        match settings.saving.take() {
            Some(Save::Applying(_, id)) => {
                // Only a new read can tell what the old connection applied.
                settings.saving = Some(Save::Checking { id, refused: false });
            }
            Some(Save::Planning(..)) => settings.failed = true,
            other => {
                settings.saving = other;
                return false;
            }
        }
        true
    });
}

fn sends(s: &App) -> bool {
    !s.sample() && s.run().has_real_window() && !s.run().looks_only()
}

fn voiced_window(s: &App, window: WindowId, opening: u64) -> bool {
    s.windows.has(window)
        && super::opening_number(s, window) == Some(opening)
        && !s.windows.get(window).gate.looks_only()
        && *Shown::peek(&s.windows.get(window).window_active)
}

fn current(data: &Data, epoch: u64) -> bool {
    data.link.is_connected()
        && data.sign_ins_transport_epoch == Some(epoch)
        && Shown::peek(&data.settings_reads).reads_over(epoch)
}

fn consumer(s: &App) -> Option<(u64, Arc<SubcConsumer>)> {
    let (epoch, consumer) = Shown::peek(&s.live).as_ref()?.shared_consumer(&s.data)?;
    current(&s.data, epoch).then_some((epoch, consumer))
}

fn not_blocked(data: &Data, basis: &rules::Saved) -> bool {
    let state = Shown::peek(&data.settings);
    let watch = Shown::peek(&data.speech_models).personal.watching;
    !basis.pending
        && watch
        && state
            .modules
            .as_ref()
            .and_then(|list| list.as_ref().ok())
            .is_some_and(|list| {
                list.modules.iter().any(|row| {
                    row.module_id == rules::MODULE
                        && row.gated
                        && row.schema_digest.as_deref() == Some(&basis.schema_digest)
                        && (row.approved_generation == Some(basis.generation)
                            || !list.stamped
                                && row.approved_generation.is_none()
                                && basis.generation == 0)
                        && row.pending_plan.is_none()
                        && row.file_error.is_none()
                })
            })
        && !state.drafts.iter().any(|(key, draft)| {
            key.module_id == rules::MODULE && key.level == Level::User && !draft.is_empty()
        })
        && !other_review(data)
}

fn other_review(data: &Data) -> bool {
    let review = Driver::level_review(data);
    review.locked(&DraftKey::new(rules::MODULE, Level::User))
        || review.unsent().is_some_and(|review| {
            review.key.module_id == rules::MODULE && review.key.level == Level::User
        })
}

pub(super) fn poll(s: &mut App, visible: bool, came: bool) {
    if !sends(s) {
        return;
    }
    let watch_demand_changed = Shown::peek(&s.data.speech_models).personal.visible != visible;
    Shown::apply(&mut s.data.speech_models, |held| {
        held.personal.visible = visible;
        visible && came && invalidate(held)
    });
    if watch_demand_changed {
        // The settings driver already polled using the preceding demand.
        s.wake_for_poll();
    }
    let Some((epoch, consumer)) = consumer(s) else {
        return;
    };
    finish_plan(s, epoch, &consumer);
    let Some(ticket) = Shown::quiet(&mut s.data.speech_models)
        .personal
        .begin_read(epoch)
    else {
        return;
    };
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let read = read_choice(&consumer, epoch).await;
        out.change(move |data| {
            if consumer.current_epoch() == epoch {
                read_answered(data, ticket, read);
            }
        });
    });
}

async fn read_choice(consumer: &SubcConsumer, epoch: u64) -> Option<rules::Saved> {
    if consumer.current_epoch() != epoch {
        return None;
    }
    let (schema, show) = tokio::join!(
        consumer.config_schema(rules::MODULE),
        consumer.config_show(rules::MODULE, None, Some(ConfigThrough::User)),
    );
    rules::Saved::read(&schema_of(schema.ok()?).ok()?, &show_of(show.ok()?).ok()?)
}

fn read_answered(data: &mut Data, ticket: Ticket, read: Option<rules::Saved>) {
    if current(data, ticket.epoch) {
        Shown::apply(&mut data.speech_models, |held| {
            store_read(held, ticket, read)
        });
    }
}

fn store_read(held: &mut Held, ticket: Ticket, read: Option<rules::Saved>) -> bool {
    let settings = &mut held.personal;
    if settings.read.is_none_or(|(reading, _)| reading != ticket) {
        return false;
    }
    settings.read = None;
    let mut changed = false;
    if let Some(Save::Checking { id, refused }) = &settings.saving {
        settings.failed = *refused || read.as_ref().is_none_or(|read| read.selected != *id);
        settings.saving = None;
        changed = true;
    }
    let choice = read.as_ref().map_or(Choice::NotDeclared, |read| {
        Choice::Model(read.selected.clone())
    });
    // A new settings read retires a press even when its model name did not change.
    changed |= held.choice != choice || read.is_some();
    held.choice = choice;
    settings.saved = read.map(|read| (ticket, read));
    changed
}

pub(super) fn choose(s: &mut App, window: WindowId, opening: u64, id: &str) {
    if !sends(s) || super::saving(s) {
        return;
    }
    if !voiced_window(s, window, opening) {
        return;
    }
    let Some((epoch, consumer)) = consumer(s) else {
        return refuse(s, true);
    };
    let Some((basis, saved)) = Shown::peek(&s.data.speech_models).personal.saved.as_ref() else {
        return refuse(s, true);
    };
    if basis.epoch != epoch {
        return refuse(s, true);
    }
    if saved.selected == id {
        return;
    }
    if !saved.offers(id) {
        return refuse(s, false);
    }
    if !not_blocked(&s.data, saved) {
        return refuse(s, true);
    }
    let Some(edit) = saved.edit(id) else { return };
    let Some(revision) = super::choice_revision(s) else {
        return;
    };
    let bases = saved.bases();
    let deadline = crate::gate::now(s) + alfonso_core::gate::EXPIRY;
    let settings = &mut s.data.speech_models.personal;
    let ticket = settings.ticket(epoch);
    settings.failed = false;
    settings.saving = Some(Save::Planning(
        Pressed {
            ticket,
            revision,
            window,
            opening,
            id: id.to_owned(),
            deadline,
        },
        None,
    ));

    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        if consumer.current_epoch() != epoch {
            return;
        }
        let response = consumer
            .config_plan(Some(bases), Some(vec![edit.config_edit()]))
            .await;
        let answer = response.map(Planned::from).map(Box::new).map_err(|error| {
            alfonso_core::log_line!(
                "speech model: settings plan failed ({})",
                error.code().unwrap_or("no answer")
            );
        });
        out.change(move |data| {
            if consumer.current_epoch() == epoch {
                planned(data, ticket, answer);
            }
        });
    });
}

impl From<ConfigPlanView> for Planned {
    fn from(view: ConfigPlanView) -> Self {
        Self {
            digest: view.digest.to_string(),
            editor_plan: view
                .plan
                .changeset
                .apply_plan
                .pointer("/edit_plan/write_back")
                .is_some_and(|value| value.is_array()),
            view: plan_of(view).ok(),
        }
    }
}

fn refuse(s: &mut App, reread: bool) {
    if !super::choice_failure(s) {
        s.data.speech_models.personal.failed = true;
    }
    if reread {
        want_choice(s);
    }
}

fn planned(data: &mut Data, ticket: Ticket, answer: Result<Box<Planned>, ()>) {
    if !current(data, ticket.epoch) {
        return;
    }
    if let Some(Save::Planning(press, slot @ None)) =
        &mut Shown::quiet(&mut data.speech_models).personal.saving
        && press.ticket == ticket
    {
        *slot = Some(answer);
    }
}

fn finish_plan(s: &mut App, epoch: u64, consumer: &Arc<SubcConsumer>) {
    let settings = &mut Shown::quiet(&mut s.data.speech_models).personal;
    if !matches!(settings.saving, Some(Save::Planning(_, Some(_)))) {
        return;
    }
    let Some(Save::Planning(press, Some(answer))) = settings.saving.take() else {
        return;
    };
    let Ok(answer) = answer else {
        refuse(s, true);
        return;
    };
    let elsewhere = named_elsewhere(&s.data, &answer.digest);
    let admitted = press.ticket.epoch == epoch && !elsewhere && accepts(s, &press, &answer);
    let plan = digest(&answer.digest).ok();
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    if admitted && let Some(plan) = plan.clone() {
        let ticket = press.ticket;
        let deadline = press.deadline;
        Shown::quiet(&mut s.data.speech_models).personal.saving =
            Some(Save::Applying(ticket, press.id));
        let out = live.out.clone();
        let consumer = consumer.clone();
        live.runtime.spawn(async move {
            if consumer.current_epoch() != epoch {
                return;
            }
            let answer = if Instant::now() >= deadline {
                let _ = consumer.config_plan_discard(plan).await;
                review::ApplyAnswer::BaseChanged
            } else {
                crate::source::settings_reads::apply_answer(consumer.config_apply(plan).await)
            };
            out.change(move |data| {
                if consumer.current_epoch() == epoch {
                    applied(data, ticket, answer);
                }
            });
        });
    } else {
        if let Some(plan) =
            plan.filter(|_| answer.editor_plan && !elsewhere && press.ticket.epoch == epoch)
        {
            let consumer = consumer.clone();
            live.runtime.spawn(async move {
                if consumer.current_epoch() == epoch {
                    // Pending plans expire, so cleanup never needs a retry.
                    let _ = consumer.config_plan_discard(plan).await;
                }
            });
        }
        refuse(s, true);
    }
}

fn accepts(s: &App, press: &Pressed, plan: &Planned) -> bool {
    let now = crate::gate::now(s);
    voiced_window(s, press.window, press.opening)
        && now < press.deadline
        && s.windows
            .get(press.window)
            .gate
            .check_press(alfonso_core::gate::Press::Direct, now)
            .is_ok()
        && Shown::peek(&s.data.speech_models)
            .personal
            .saved
            .as_ref()
            .is_some_and(|(ticket, read)| {
                ticket.serial == press.revision
                    && ticket.epoch == press.ticket.epoch
                    && not_blocked(&s.data, read)
                    && plan
                        .view
                        .as_ref()
                        .is_some_and(|view| read.admits(&press.id, view))
            })
}

fn named_elsewhere(data: &Data, plan: &str) -> bool {
    // Equal plans share a digest. An open review of this user's settings
    // could own the same plan, even if the watch doesn't list it.
    other_review(data)
        || Driver::level_review(data).named_elsewhere(Shown::peek(&data.settings), plan)
        || Shown::peek(&data.settings_waiting)
            .waiting
            .named()
            .contains(plan)
}

fn applied(data: &mut Data, ticket: Ticket, answer: review::ApplyAnswer) {
    if current(data, ticket.epoch) {
        Shown::apply(&mut data.speech_models, |held| {
            finish_apply(held, ticket, &answer)
        });
    }
}

fn finish_apply(held: &mut Held, ticket: Ticket, answer: &review::ApplyAnswer) -> bool {
    let settings = &mut held.personal;
    if !matches!(&settings.saving, Some(Save::Applying(applying, _)) if *applying == ticket) {
        return false;
    }
    let Some(Save::Applying(_, id)) = settings.saving.take() else {
        return false;
    };
    settings.saving = Some(Save::Checking {
        id,
        refused: !matches!(
            answer,
            review::ApplyAnswer::Applied | review::ApplyAnswer::Lost
        ),
    });
    invalidate(held);
    true
}

#[cfg(test)]
tests_in! { source: mod tests; }
