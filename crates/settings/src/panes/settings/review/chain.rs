//! Apply for a Budgets review whose media rules start a new one-off amount.
//! Such an amount counts from the moment the person presses Apply, which the
//! reviewed plan can't know: its draft holds a provisional start, the time
//! the rule was confirmed, and that start is never the one saved. So the
//! press is one chain on the unchanged input gate:
//!
//! 1. The press authorizes the reviewed plan's approval at its window's gate
//!    without using it, and asks for one fresh `config.plan` of the reviewed
//!    edits on the same bases, with only the start of each of those rules
//!    moved to the press's time ([`LevelReview::chain`]). The review stays
//!    reserved meanwhile, and no other change is made to the draft.
//! 2. When that plan answers, the app checks, in the window that pressed,
//!    that everything the press stood on still holds; here, that the draft
//!    is as reviewed and that the fresh plan passes every check a plan
//!    passes and is the reviewed plan with only those starts changed
//!    ([`LevelReview::chain_check`]).
//! 3. Then the gate uses the press's authorization, and the one apply sent
//!    is of the fresh plan's own digest ([`LevelReview::chain_sent`]).
//!
//! Whatever stops the chain before its apply goes sends no apply, keeps the
//! draft and closes the review, so the person reviews again
//! ([`LevelReview::halt_chain`]). A review that starts no new one-off amount
//! is approved as before, by its own plan.

use serde_json::{Value, json};

use crate::gate::Operation;
use crate::panes::settings::state::SettingsState;
use crate::panes::spending::media::{self, PATH, record};
use crate::panes::spending::settings;
use crate::wire::settings::{Edit, EditAction, PlanView};

use super::admission::{self, Verdict};
use super::{
    ApplyId, Chained, DraftKey, LevelReview, Open, PlanAnswer, PlanId, PlanRequest, Refresh, Sent,
    Snapshot, levels, words,
};

/// One Apply press for a review that starts new one-off amounts, from the
/// press until its apply is sent or it stops.
pub(super) struct Chain {
    /// The review whose Apply was pressed.
    reviewed: PlanId,
    /// What the press authorized at its window's gate: the reviewed plan's
    /// approval, as the button showed it.
    operation: Operation,
    /// The reviewed draft with each new one-off amount starting at the
    /// press. Its id names the fresh plan's request.
    started: Snapshot,
    /// Each new one-off rule's value as reviewed, and as the fresh plan
    /// must write it.
    starts: Vec<(Value, Value)>,
    /// The fresh plan, once it has answered.
    answer: Option<PlanView>,
}

impl Chain {
    /// Whether the plan request `id` is this press's fresh plan.
    pub(super) fn asked_with(&self, id: &PlanId) -> bool {
        self.started.id == *id
    }

    /// The draft whose fresh plan hasn't answered yet.
    pub(super) fn waiting_for(&self) -> Option<&DraftKey> {
        self.answer.is_none().then_some(&self.reviewed.key)
    }

    /// The fresh plan, if it has answered.
    pub(super) fn into_answer(self) -> Option<PlanView> {
        self.answer
    }

    /// The fresh plan, while it is held for the check.
    pub(super) fn answered(&self) -> Option<&PlanView> {
        self.answer.as_ref()
    }
}

/// The view's members the daemon works out from the content it would write:
/// the plan's own digest, and the digest of each file the plan would write.
/// Everything else about a plan must be the same for the same change.
fn without_derived(raw: &Value) -> Value {
    let mut raw = raw.clone();
    if let Some(view) = raw.as_object_mut() {
        view.shift_remove("digest");
    }
    if let Some(files) = raw
        .pointer_mut("/plan/changeset/apply_plan/edit_plan/write_back")
        .and_then(Value::as_array_mut)
    {
        for file in files.iter_mut().filter_map(Value::as_object_mut) {
            file.shift_remove("candidate_digest");
        }
    }
    raw
}

/// Moves each entry of the list `list` that is the first of a pair in
/// `starts` to the second. Only the list's own entries move.
fn move_entries(list: Option<&mut Value>, starts: &[(Value, Value)]) {
    let Some(Value::Array(rules)) = list else {
        return;
    };
    for rule in rules {
        if let Some((_, to)) = starts.iter().find(|(from, _)| from == rule) {
            *rule = to.clone();
        }
    }
}

/// `plan` with the new one-off rules written as `starts` says in the two
/// places a plan writes Budgets' media list, and nowhere else: the new
/// side of its row for the list, and the list in the proposed contents of
/// the Spending Tracker's user file that the plan writes, as the plan's
/// snapshot of its inputs holds them. Old sides, the inputs as they were
/// before, other settings and other files are left exactly as they are.
fn move_starts(plan: &mut PlanView, starts: &[(Value, Value)]) {
    let module = settings::MODULE;
    for row in &mut plan.fields {
        if row.module_id == module && row.path == PATH && row.project_id.is_none() {
            move_entries(row.new.as_mut(), starts);
        }
    }
    let changeset = |pointer: &str| format!("/plan/changeset{pointer}");
    if let Some(rows) = plan
        .raw
        .pointer_mut(&changeset("/fields"))
        .and_then(Value::as_array_mut)
    {
        for row in rows {
            if row["module_id"] == module
                && row["path"] == PATH
                && row.get("project_id").is_none_or(Value::is_null)
            {
                move_entries(row.pointer_mut("/new/value"), starts);
            }
        }
    }
    let files: Vec<Value> = plan
        .raw
        .pointer(&changeset("/apply_plan/edit_plan/write_back"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|file| file["module_id"] == module)
        .map(|file| json!({"Layer": {"module": module, "path": file["path"]}}))
        .collect();
    if let Some(snapshot) = plan
        .raw
        .pointer_mut(&changeset("/apply_plan/snapshot"))
        .and_then(Value::as_object_mut)
    {
        for (input, held) in snapshot {
            let written =
                serde_json::from_str::<Value>(input).is_ok_and(|key| files.contains(&key));
            if written {
                move_entries(
                    held.pointer_mut(&format!("/value/value/value{PATH}")),
                    starts,
                );
            }
        }
    }
}

/// Whether `fresh` is the `reviewed` plan with only the new one-off rules
/// written as `starts` says: every row with its old value, sources and
/// timing, every refusal, transition and classification, the file it
/// writes and the state that file must be in, all the same. Only the
/// identities the daemon derives from what it writes may differ.
pub(super) fn same_but_starts(
    reviewed: &PlanView,
    fresh: &PlanView,
    starts: &[(Value, Value)],
) -> bool {
    let mut expected = reviewed.clone();
    move_starts(&mut expected, starts);
    without_derived(&expected.raw) == without_derived(&fresh.raw)
        && expected.base_revision == fresh.base_revision
        && expected.fields == fresh.fields
        && expected.refusals == fresh.refusals
        && expected.transitions == fresh.transitions
        && expected.unstamped == fresh.unstamped
        && expected.tightening_only == fresh.tightening_only
}

impl LevelReview {
    /// The media record of the open review `plan` and the saved list it
    /// was reviewed against, when its draft starts any new one-off amount.
    fn fresh_starts(
        &self,
        state: &SettingsState,
        plan: &PlanId,
    ) -> Option<(media::Saved, &record::Record)> {
        let open = self.open.as_ref().filter(|open| open.draft.id == *plan)?;
        let record = open.draft.media.as_ref()?;
        let schema = state.schemas.get(&plan.key.module_id)?.as_ref().ok()?;
        let saved = media::editable(open.draft.evidence.pair(), schema).ok()?;
        (!record.fresh_starts(&saved).is_empty()).then_some((saved, record))
    }

    /// Whether the open review `plan` starts a new one-off amount, by
    /// comparing its confirmed rules with the saved list: a new one, or a
    /// rule that becomes one. Its Apply is then a chain ([`Self::chain`]);
    /// any other review's Apply sends its own plan.
    pub fn starts_at_apply(&self, state: &SettingsState, plan: &PlanId) -> bool {
        self.fresh_starts(state, plan).is_some()
    }

    /// An Apply press on the review `plan`, whose gate authorized
    /// `operation` without using it, at `since_ms` on the clock: the
    /// request for the fresh plan, with each new one-off amount starting
    /// then. Nothing for a press that doesn't count, or for a clock reading
    /// no start can hold, which closes the review.
    pub fn chain(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        plan: &PlanId,
        operation: &Operation,
        since_ms: i64,
    ) -> Option<PlanRequest> {
        if self.applying.is_some() || self.chain.is_some() {
            return None;
        }
        let button = self.card(state, reads, &plan.key, plan.owner)?.approve?;
        if button.operation != *operation || button.plan != *plan {
            return None;
        }
        let (saved, record) = self.fresh_starts(state, plan)?;
        if !media::placeable(since_ms) {
            let key = plan.key.clone();
            self.close();
            self.set_aside.insert(key, words::PLAN_UNVERIFIED);
            return None;
        }
        let started = record.started_at(&saved, since_ms);
        let starts = record
            .fresh_starts(&saved)
            .into_iter()
            .filter_map(|id| {
                let was = record.change(id)?.after.clone()?;
                let now = started.change(id)?.after.clone()?;
                Some((was, now))
            })
            .collect();
        let list = record::apply(&saved, &started).ok()?;
        let schema = state.schemas.get(&plan.key.module_id)?.as_ref().ok()?;
        let Open { draft, .. } = self.open.as_ref()?;
        let edits: Vec<Edit> = draft
            .edits
            .iter()
            .map(|edit| {
                if edit.path == PATH {
                    Edit {
                        action: EditAction::Set(Value::Array(list.clone())),
                        ..edit.clone()
                    }
                } else {
                    edit.clone()
                }
            })
            .collect();
        let evidence = draft.evidence.for_edits(schema, &plan.key.level, &edits);
        if evidence.named().is_some()
            && let Err(verdict) = admission::budget_edits_fit(
                reads.pair(state, &plan.key)?,
                schema,
                &edits,
                Some(&started),
                evidence.named(),
            )
        {
            self.set_aside_open(verdict.notice().unwrap_or(words::PLAN_UNVERIFIED));
            return None;
        }
        let bases = draft.bases.clone();
        let (generation, schema_digest) = (draft.generation, draft.schema_digest.clone());
        let draft_generation = draft.draft_generation;
        self.serial += 1;
        let asked = PlanId {
            key: plan.key.clone(),
            owner: plan.owner,
            serial: self.serial,
        };
        let request = PlanRequest {
            id: asked.clone(),
            bases: bases.clone(),
            edits: edits.iter().map(Edit::config_edit).collect(),
        };
        // The press is a new try: what the last one ended with is over.
        self.notices.remove(&plan.key);
        self.declined.remove(&plan.key);
        self.chain = Some(Box::new(Chain {
            reviewed: plan.clone(),
            operation: operation.clone(),
            started: Snapshot {
                id: asked,
                generation,
                draft_generation,
                bases,
                edits,
                media: Some(started),
                schema_digest,
                evidence,
                void: None,
            },
            starts,
            answer: None,
        }));
        Some(request)
    }

    /// The review whose Apply press is under way, and what the press
    /// authorized at its window's gate.
    pub fn chained(&self) -> Option<(&PlanId, &Operation)> {
        self.chain
            .as_ref()
            .map(|chain| (&chain.reviewed, &chain.operation))
    }

    /// Whether the fresh plan of the Apply press under way has answered.
    pub fn chain_answered(&self) -> bool {
        self.chain
            .as_ref()
            .is_some_and(|chain| chain.answer.is_some())
    }

    /// The fresh plan's answer. A plan is kept for the app's check in the
    /// window that pressed. A refusal, or settings that changed under the
    /// review, end the press here, sending nothing: the review closes as a
    /// review that met them closes.
    pub(super) fn chain_answer(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        answer: PlanAnswer,
    ) -> Option<Refresh> {
        let changed = |plan: &PlanView| {
            plan.refusals
                .iter()
                .any(|r| r.code == "config_changed_since_review")
        };
        let chain = self.chain.as_ref()?;
        if chain.started.named()
            && let PlanAnswer::Plan(plan) = &answer
            && !changed(plan)
            && let Err(why) = self.check_chained_plan(state, reads, chain, plan)
        {
            let made_for = chain.started.id.clone();
            self.give_back(&made_for, plan.clone());
            if self
                .open
                .as_ref()
                .is_some_and(|open| open.draft.unsupported(state, reads).is_some())
            {
                self.set_aside_open(why);
            } else {
                self.halt_chain(why);
            }
            return None;
        }
        let chain = self.chain.as_mut()?;
        let fresh = match answer {
            PlanAnswer::Plan(plan) if !changed(&plan) => {
                match &chain.answer {
                    // The same answer again is the one already held.
                    Some(held) if held.digest == plan.digest => {}
                    Some(_) => {
                        let made_for = chain.started.id.clone();
                        self.discard_unshown(&made_for, plan.digest);
                    }
                    None => {
                        // A plan queued to go back under the same digest, made
                        // for a request this press replaced, is this one.
                        let digest = plan.digest.clone();
                        chain.answer = Some(plan);
                        self.discards.remove(&digest);
                    }
                }
                return None;
            }
            PlanAnswer::Refused(why) => {
                let key = chain.reviewed.key.clone();
                self.close();
                self.notices.insert(key, why);
                return None;
            }
            PlanAnswer::Plan(plan) => Some(plan),
            PlanAnswer::BaseChanged => None,
        };
        self.chain = None;
        let Open { draft, plan } = self.open.take()?;
        if let Some(fresh) = fresh.filter(|fresh| fresh.digest != plan.digest) {
            self.give_back(&draft.id, fresh);
        }
        self.give_back(&draft.id, plan);
        Some(self.base_changed(reads, &draft))
    }

    /// Checks the answered fresh plan of the Apply press under way against
    /// the settings as read now: the draft and its generation are as
    /// reviewed, the reviewed plan still passes its check, and the fresh
    /// plan passes every check a plan passes and is the reviewed plan with
    /// only the new one-off starts at the press. The approval to send, of
    /// the fresh plan's own digest, or what the page says once the review
    /// closes.
    pub fn chain_check(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
    ) -> Result<Operation, &'static str> {
        let chain = self.chain.as_ref().ok_or(words::PLAN_UNVERIFIED)?;
        let fresh = chain.answer.as_ref().ok_or(words::PLAN_UNVERIFIED)?;
        self.check_chained_plan(state, reads, chain, fresh)?;
        Ok(Operation {
            kind: "config.apply",
            target: fresh.digest.clone(),
            choice: "Approve".into(),
        })
    }

    fn check_chained_plan(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        chain: &Chain,
        fresh: &PlanView,
    ) -> Result<(), &'static str> {
        let open = self
            .open
            .as_ref()
            .filter(|open| open.draft.id == chain.reviewed)
            .ok_or(words::PLAN_UNVERIFIED)?;
        if !open.draft.matches(state) {
            return Err(words::REVIEW_DRAFT_CHANGED);
        }
        match self.admits(&open.draft, &open.plan, state, reads) {
            Verdict::Admitted => {}
            verdict => return Err(verdict.notice().unwrap_or(words::PLAN_UNVERIFIED)),
        }
        // The reviewed plan had no refusal, so a fresh one with one is not
        // the same plan.
        match self.admits(&chain.started, fresh, state, reads) {
            Verdict::Admitted => {}
            verdict => return Err(verdict.notice().unwrap_or(words::PLAN_MISMATCH)),
        }
        if !same_but_starts(&open.plan, fresh, &chain.starts) {
            return Err(words::PLAN_MISMATCH);
        }
        Ok(())
    }

    /// Records the apply of the fresh plan as sent, once the window's gate
    /// used the press's authorization: `operation` must be the approval
    /// [`Self::chain_check`] gives now. The sent approval is the fresh
    /// plan's, under its own digest; the reviewed plan's card stays until
    /// the answer.
    pub fn chain_sent(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        operation: &Operation,
    ) -> Option<ApplyId> {
        if self.applying.is_some() || self.chain_check(state, reads).ok()? != *operation {
            return None;
        }
        let chain = self.chain.take()?;
        let reviewed = self.open.as_ref()?.plan.digest.clone();
        let plan = chain.answer?;
        self.serial += 1;
        let id = ApplyId {
            plan: chain.reviewed,
            serial: self.serial,
        };
        self.notices.remove(id.key());
        self.declined.remove(id.key());
        self.applying = Some(Sent {
            id: id.clone(),
            digest: plan.digest.clone(),
            after_loss: None,
            retired: None,
            chained: Some(Box::new(Chained { plan, reviewed })),
        });
        Some(id)
    }

    /// Stops the Apply press under way before its apply is sent: the
    /// review closes, its plans are given back, the draft stays, and the
    /// page says `why` until the person reviews again. Says whether a
    /// press was under way.
    pub fn halt_chain(&mut self, why: &'static str) -> bool {
        let Some(key) = self.chain.as_ref().map(|chain| chain.reviewed.key.clone()) else {
            return false;
        };
        self.close();
        self.set_aside.insert(key, why);
        true
    }

    /// The plan a sent approval applies when an Apply press started new
    /// one-off amounts: the fresh plan, not the reviewed one.
    pub fn sent_plan(&self) -> Option<&PlanView> {
        self.applying
            .as_ref()
            .and_then(|sent| sent.chained.as_ref())
            .map(|chained| &chained.plan)
    }
}
