use subc_control::config::ConfigControlRequest;

use super::*;
use crate::panes::settings::editing::complete_add::Add;
use crate::panes::settings::editing::{DraftForms, ListEdit};
use crate::panes::settings::rows::{Above, Clear, LevelLine, Preview, Tag};
use crate::wire::projects::Listing;

pub(super) struct Case {
    pub(super) state: SettingsState,
    pub(super) reads: Reads,
    pub(super) key: DraftKey,
    generation: u64,
}

impl Case {
    fn new(saved: Value, effective: Value, sources: Value) -> Self {
        let mut case = Self {
            state: SettingsState::default(),
            reads: Reads::default(),
            key: DraftKey::personal_project(MODULE, PROJECT),
            generation: 1,
        };
        case.state.schemas.insert(MODULE.into(), Ok(mixed()));
        case.answer(saved, effective, sources);
        case
    }

    pub(super) fn saved(document: Value) -> Self {
        Self::new(document.clone(), document, json!({}))
    }

    fn answer(&mut self, saved: Value, effective: Value, sources: Value) {
        let listing: Listing = serde_json::from_value(json!({"projects":[
            {"projectId":PROJECT, "name":NAME},
            {"projectId":OTHER_PROJECT, "name":"Other project"}
        ]}))
        .unwrap();
        let projects = listing.projects.as_deref().unwrap();
        self.reads.listed(projects, 1);
        self.reads.personal_registry(Some(&listing));
        self.reads.personal_watch(true);
        let read = self
            .reads
            .begin(self.key.clone(), None, projects, 1)
            .unwrap();
        let mut shown = test_data::show(&read, Half::Shown, self.generation, effective, sources);
        test_data::layer(&mut shown, "user", None, None, saved);
        let above = test_data::show(&read, Half::Above, self.generation, json!({}), json!({}));
        assert!(
            self.reads
                .receive(&mut self.state, &read, Half::Shown, Some(shown))
        );
        assert!(
            self.reads
                .receive(&mut self.state, &read, Half::Above, Some(above))
        );
    }

    fn rows(&self) -> LevelRows<'_> {
        LevelRows::new(&self.state, &self.reads, &self.key, &[]).unwrap()
    }

    fn line(&self, path: &str) -> LevelLine {
        let field = editing::known_field(self.state.schemas[MODULE].as_ref().unwrap(), path)
            .expect("a declared field");
        self.rows()
            .line(field, path, RowRole::Field(Position::Row), MODULE)
    }

    pub(super) fn forms<R>(&mut self, edit: impl FnOnce(&mut DraftForms<'_>) -> R) -> R {
        let proof = self.reads.personal_proof(&self.state, &self.key).unwrap();
        self.reads
            .edit_personal(&mut self.state, &proof, edit)
            .unwrap()
    }

    pub(super) fn set(&mut self, path: &str, value: Value) {
        assert!(self.forms(|forms| forms.stage(path, EditAction::Set(value))));
    }

    fn reset(&mut self, path: &str, default: Value) {
        assert_eq!(
            self.line(path).clear,
            Some(Clear {
                value: Some(default),
                from: Above::Default
            })
        );
        assert!(self.forms(|forms| forms.stage(path, EditAction::Remove)));
    }

    fn assert_request(&self, edits: Value) {
        let plan = LevelReview::default()
            .begin(&self.state, &self.reads, &self.key, Owner(1))
            .expect("the edited page has a plan to request");
        assert_eq!(plan.id.key, self.key);
        let request = ConfigControlRequest::Plan {
            base_generations: Some(plan.bases),
            edits: Some(plan.edits),
        };
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            json!({"op":"config.plan", "base_generations":{MODULE:self.generation}, "edits":edits})
        );
    }

    fn assert_no_draft(&self) {
        assert!(
            self.state
                .drafts
                .get(&self.key)
                .is_none_or(|draft| draft.is_empty())
        );
        assert!(self.state.draft_plan_inputs(&self.key).is_none());
    }

    // The test supplies the daemon's next read; it doesn't merge the edit into
    // that reply on the client. The draft must not supply any displayed value.
    fn read_back(&mut self, document: Value, sources: Value) {
        assert!(LevelReview::default().discard_draft(&mut self.state, &self.key, Owner(1)));
        self.generation += 1;
        self.answer(document.clone(), document.clone(), sources);
        let pair = self.reads.pair(&self.state, &self.key).unwrap();
        assert_eq!(pair.shown.effective, document);
        assert_eq!(Level::User.document(&pair.shown), Some(&document));
        self.assert_no_draft();
    }
}

fn assert_default(line: LevelLine, value: Value) {
    assert_eq!(line.preview, Preview::Value(Some(value)));
    assert_eq!(line.tag, Some(Tag::Default));
    assert!(!line.dot);
    assert_eq!(line.source, None);
    assert_eq!(line.clear, None);
    assert_eq!(line.reset, None);
    assert!(!line.remove);
}

fn assert_saved(line: LevelLine, value: Value, default: Value) {
    assert_eq!(line.preview, Preview::Value(Some(value)));
    assert_eq!(line.tag, Some(Tag::SetHere));
    assert!(line.dot);
    assert_eq!(line.source, None);
    assert_eq!(
        line.clear,
        Some(Clear {
            value: Some(default),
            from: Above::Default
        })
    );
    assert!(line.remove);
}

#[test]
fn a_missing_entry_previews_one_sparse_child_set_and_reads_it_back() {
    let mut case = Case::saved(json!({"language":"en"}));
    assert_default(case.line(MAINTENANCE), json!("follow"));
    assert_default(case.line(BRANCHES), json!([]));
    case.set(MAINTENANCE, json!("on"));
    let line = case.line(MAINTENANCE);
    assert_eq!(line.preview, Preview::Value(Some(json!("on"))));
    assert_eq!(line.tag, Some(Tag::Edited));
    assert_eq!(line.clear, None);
    assert_default(case.line(BRANCHES), json!([]));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":MAINTENANCE, "set":"on"}
    ]));
    case.read_back(
        json!({"language":"en", "dreamer":{"project_settings":{PROJECT:{"maintenance":"on"}}}}),
        json!({(MAINTENANCE):"user"}),
    );
    assert_saved(case.line(MAINTENANCE), json!("on"), json!("follow"));
    assert_default(case.line(BRANCHES), json!([]));
}

#[test]
fn resetting_one_saved_member_leaves_its_sibling_and_other_projects() {
    let mut case = Case::saved(json!({"dreamer":{"project_settings":{
        PROJECT:{"maintenance":"on", "branches":["stable"]},
        OTHER_PROJECT:{"maintenance":"off", "branches":["release"]}
    }}}));
    case.reset(MAINTENANCE, json!("follow"));
    let line = case.line(MAINTENANCE);
    assert_eq!(line.preview, Preview::Value(Some(json!("follow"))));
    assert_eq!(line.tag, Some(Tag::Edited));
    assert_eq!(line.clear, None);
    assert_saved(case.line(BRANCHES), json!(["stable"]), json!([]));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":MAINTENANCE, "remove":true}
    ]));
    case.read_back(
        json!({"dreamer":{"project_settings":{
            PROJECT:{"branches":["stable"]},
            OTHER_PROJECT:{"maintenance":"off", "branches":["release"]}
        }}}),
        json!({(BRANCHES):"user"}),
    );
    assert_default(case.line(MAINTENANCE), json!("follow"));
    assert_saved(case.line(BRANCHES), json!(["stable"]), json!([]));
}

#[test]
fn resetting_the_last_member_reads_back_an_empty_entry_and_shows_defaults() {
    let mut case = Case::saved(entry(json!({"branches":["stable"]})));
    case.reset(BRANCHES, json!([]));
    assert_eq!(case.line(BRANCHES).preview, Preview::Value(Some(json!([]))));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":BRANCHES, "remove":true}
    ]));
    case.read_back(entry(json!({})), json!({}));
    assert_default(case.line(MAINTENANCE), json!("follow"));
    assert_default(case.line(BRANCHES), json!([]));
}

#[test]
fn choosing_follow_from_saved_on_sets_and_saves_the_default() {
    let mut case = Case::saved(entry(json!({"maintenance":"on", "branches":["stable"]})));
    case.set(MAINTENANCE, json!("follow"));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":MAINTENANCE, "set":"follow"}
    ]));
    case.read_back(
        entry(json!({"maintenance":"follow", "branches":["stable"]})),
        json!({}),
    );
    assert_saved(case.line(MAINTENANCE), json!("follow"), json!("follow"));
    assert_saved(case.line(BRANCHES), json!(["stable"]), json!([]));
}

#[test]
fn deleting_the_last_saved_branch_sets_and_saves_an_empty_list() {
    let mut case = Case::saved(entry(json!({"maintenance":"on", "branches":["stable"]})));
    assert!(case.forms(|forms| forms.list_edit(BRANCHES, ListEdit::Remove(0))));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":BRANCHES, "set":[]}
    ]));
    case.read_back(entry(json!({"maintenance":"on", "branches":[]})), json!({}));
    assert_saved(case.line(MAINTENANCE), json!("on"), json!("follow"));
    assert_saved(case.line(BRANCHES), json!([]), json!([]));
}

#[test]
fn choosing_follow_without_a_saved_member_holds_a_set_until_revert() {
    let mut case = Case::new(
        json!({}),
        entry(json!({"maintenance":"follow"})),
        json!({(MAINTENANCE):"default"}),
    );
    case.set(MAINTENANCE, json!("on"));
    case.set(MAINTENANCE, json!("follow"));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":MAINTENANCE, "set":"follow"}
    ]));
    assert_eq!(case.line(MAINTENANCE).tag, Some(Tag::Edited));
    assert_eq!(case.line(MAINTENANCE).clear, None);
    case.forms(|forms| forms.revert(MAINTENANCE));
    case.assert_no_draft();
    assert_default(case.line(MAINTENANCE), json!("follow"));
}

#[test]
fn deleting_the_first_unsaved_branch_holds_an_empty_set_until_discard() {
    let mut case = Case::new(
        entry(json!({})),
        entry(json!({"branches":["not-saved"]})),
        json!({"/dreamer/project_settings/pj-0123456789abcdef":"user"}),
    );
    let branch = json!("release/26.1");
    let item = editing::join(BRANCHES, "0");
    assert_eq!(
        case.forms(|forms| forms.complete_add(Add::Item {
            list: BRANCHES,
            value: Some(branch.clone())
        })),
        Ok(item.clone())
    );
    assert_eq!(case.rows().value(&item), Some(branch.clone()));
    assert_eq!(case.forms(|forms| forms.preview(&item)), Some(branch));
    assert!(case.forms(|forms| forms.list_edit(BRANCHES, ListEdit::Remove(0))));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":BRANCHES, "set":[]}
    ]));
    assert_eq!(case.line(BRANCHES).tag, Some(Tag::Edited));
    assert_eq!(case.line(BRANCHES).clear, None);
    assert!(LevelReview::default().discard_draft(&mut case.state, &case.key, Owner(1)));
    case.assert_no_draft();
    assert_default(case.line(BRANCHES), json!([]));
}

#[test]
fn saved_values_unchanged_do_not_hold_edits() {
    let mut case = Case::saved(entry(json!({"maintenance":"on", "branches":["stable"]})));
    case.set(MAINTENANCE, json!("on"));
    assert!(case.forms(|forms| forms.list_edit(BRANCHES, ListEdit::Set(0, json!("stable")))));
    case.assert_no_draft();
    assert_saved(case.line(MAINTENANCE), json!("on"), json!("follow"));
    assert_saved(case.line(BRANCHES), json!(["stable"]), json!([]));
}

#[test]
fn parent_sources_and_effective_values_do_not_save_an_absent_child() {
    let case = Case::new(
        entry(json!({"branches":["stable"]})),
        entry(json!({"maintenance":"on", "branches":["stable"]})),
        json!({
            "/dreamer/project_settings":"user",
            "/dreamer/project_settings/pj-0123456789abcdef":"user",
            (BRANCHES):"user"
        }),
    );
    assert_default(case.line(MAINTENANCE), json!("follow"));
    assert_saved(case.line(BRANCHES), json!(["stable"]), json!([]));
}

#[test]
fn an_empty_entry_has_no_saved_marks_or_reset() {
    let case = Case::saved(entry(json!({})));
    assert_default(case.line(MAINTENANCE), json!("follow"));
    assert_default(case.line(BRANCHES), json!([]));
}

#[test]
fn explicitly_saved_defaults_offer_reset_even_without_source_metadata() {
    let case = Case::saved(entry(json!({"maintenance":"follow", "branches":[]})));
    assert_saved(case.line(MAINTENANCE), json!("follow"), json!("follow"));
    assert_saved(case.line(BRANCHES), json!([]), json!([]));
}

#[test]
fn a_project_override_does_not_change_personal_values_marks_or_reset() {
    let user = entry(json!({"maintenance":"off"}));
    let mut case = Case::saved(user.clone());
    let project_file = entry(json!({"maintenance":"on", "branches":["release"]}));
    let key = DraftKey::new(MODULE, project());
    let read = case.reads.begin(key.clone(), None, &[], 0).unwrap();
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        1,
        project_file.clone(),
        json!({(MAINTENANCE):"project", (BRANCHES):"project"}),
    );
    test_data::layer(&mut shown, "user", None, None, user.clone());
    test_data::layer(&mut shown, "project", None, Some(PROJECT), project_file);
    let above = test_data::show(&read, Half::Above, 1, user, json!({}));
    assert!(
        case.reads
            .receive(&mut case.state, &read, Half::Shown, Some(shown))
    );
    assert!(
        case.reads
            .receive(&mut case.state, &read, Half::Above, Some(above))
    );
    let project_rows = LevelRows::new(&case.state, &case.reads, &key, &[]).unwrap();
    assert_eq!(project_rows.value(MAINTENANCE), Some(json!("on")));
    assert_eq!(project_rows.value(BRANCHES), Some(json!(["release"])));
    assert_saved(case.line(MAINTENANCE), json!("off"), json!("follow"));
    assert_default(case.line(BRANCHES), json!([]));
}

#[test]
fn a_personal_string_list_uses_ordinary_schema_validation() {
    let mut case = Case::saved(entry(json!({})));
    assert!(case.forms(|forms| forms.list_edit(BRANCHES, ListEdit::Append(json!(42)))));
    assert_eq!(
        case.state.drafts[&case.key].issues()[BRANCHES].path,
        format!("{BRANCHES}/0")
    );
    assert!(case.state.draft_plan_inputs(&case.key).is_none());
    assert!(case.forms(|forms| forms.list_edit(BRANCHES, ListEdit::Set(0, json!("release/26.1")))));
    case.assert_request(json!([
        {"module_id":MODULE, "layer":"user", "path":BRANCHES, "set":["release/26.1"]}
    ]));
}
