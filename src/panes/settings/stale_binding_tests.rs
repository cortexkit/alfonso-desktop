//! What Atlas Web's Settings page drew for the person's own settings (a
//! control, Review… in the bar of unsaved changes under the page, and Apply
//! in the review's dialog), pressed once the window has gone to another
//! project, page or scope, another window has changed the draft, or the
//! project's name or place in the registry has changed. Each test names the
//! binding that has gone stale and checks that the presses change no draft
//! and that the settings driver, whose requests are recorded and not sent,
//! asks for no plan and sends no approval. Settings read again, which these
//! changes call for, are answered apart as they are asked for.

use std::collections::BTreeMap;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::levels::Half;
use alfonso_core::panes::settings::review::{PlanAnswer, PlanId};
use alfonso_core::wire::projects::Listing;
use alfonso_core::wire::settings::{Edit, Show, WatchEvent, decode_plan};

use super::scenes::project_rows::{self, ATLAS, ATLAS_NAME, MAP, MODULE, STUDIO, State, member};
use super::*;
use crate::dialog::settings_review;
use crate::panes::settings::pages::personal as owned;
use crate::source::settings_reads::{take_level_plan, take_registry, take_shows, take_watch};
use crate::state::FIRST;

/// Which of the page's two drafts can be changed, in two windows.
#[path = "page_claim_tests.rs"]
mod page_claims;
/// What the same page shows once the proof of its project has gone.
#[path = "stranded_tests.rs"]
mod stranded;

/// A second project named Atlas Web, in the same workspace.
const TWIN: &str = "pj-1111111111111111";
const SECOND: &str = "second";

fn personal(project: &str) -> DraftKey {
    DraftKey::personal_project(MODULE, project)
}

fn everywhere() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

fn maintenance(project: &str) -> String {
    member(project, "maintenance")
}

/// The registry's listing with both projects named Atlas Web.
fn with_twin() -> Listing {
    let mut listing = project_rows::listing();
    listing.projects.get_or_insert_default().push(
        serde_json::from_value(
            json!({"projectId": TWIN, "workspaceId": STUDIO, "name": ATLAS_NAME}),
        )
        .unwrap(),
    );
    listing
}

/// The daemon's plan for turning Atlas Web's own maintenance from the On it
/// has saved to Off: the pinned Everywhere plan with its module and its one
/// changed setting replaced. Its digest is well formed, as Apply sends no
/// other.
fn off_plan() -> PlanAnswer {
    plan_for(&maintenance(ATLAS), json!("on"), json!("off"))
}

/// [`off_plan`] for the change at `path` from the saved value `old` to `new`.
fn plan_for(path: &str, old: Value, new: Value) -> PlanAnswer {
    let mut reply: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut reply["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(MODULE);
    changeset["fields"] = json!([{
        "module_id": MODULE, "project_id": null, "path": path,
        "old": {"kind": "value", "value": old}, "old_source": "user",
        "new": {"kind": "value", "value": new}, "new_source": "user",
        "apply": "live", "reasons": []
    }]);
    let mut plan = decode_plan(&serde_json::to_vec(&reply["reply"]).unwrap()).unwrap();
    plan.digest = format!("sha256:{}", "0f".repeat(32));
    PlanAnswer::Plan(plan)
}

/// Names where the values in a read of the person's own file come from as
/// the daemon does: each member a project's entry saves, and not the entry
/// itself. The sample settings these tests start from name only the entry,
/// and a plan is checked against the source of each member.
fn name_sources(show: &mut Show) {
    let entries: Vec<(String, Vec<String>)> = show
        .layers
        .iter()
        .filter(|layer| layer.layer == "user")
        .filter_map(|layer| layer.document.pointer(MAP)?.as_object())
        .flatten()
        .filter_map(|(id, entry)| {
            let members = entry.as_object()?.keys().cloned().collect();
            Some((id.clone(), members))
        })
        .collect();
    for (id, members) in entries {
        show.sources.remove(&format!("{MAP}/{id}"));
        for name in members {
            show.sources.insert(member(&id, &name), "user".into());
        }
    }
}

/// Makes `show`, a read of the person's own file, one of a file that holds
/// `map` as its map of each project's settings.
fn hold(show: &mut Show, map: &Value) {
    let (parent, name) = MAP.rsplit_once('/').expect("the map is inside a section");
    show.effective.pointer_mut(parent).expect("its section")[name] = map.clone();
    show.sources.retain(|path, _| !path.starts_with(MAP));
    let file = show.layers.iter_mut().find(|layer| layer.layer == "user");
    let file = &mut file.expect("the person's own file").document;
    file[parent.trim_start_matches('/')][name] = map.clone();
}

/// What Atlas Web's page drew before the change a test makes.
struct Drawn {
    /// A control of a setting the person's own file saves, and the page's
    /// authority it and Review… were drawn under.
    control: owned::Bound,
    /// Apply in the review's dialog: the review and what a press authorizes.
    apply: Option<(PlanId, Operation)>,
}

/// A linked window on Atlas Web's page of Magic Context, whose own
/// maintenance is saved On beside two branches.
struct Bench {
    rt: Box<Runtime<App>>,
    listing: Listing,
    /// What the person's own file holds in the map of each project's
    /// settings, and the generation that made it so, once a test has had it
    /// saved.
    saved: Option<(u64, Value)>,
    /// How many of the recorded requests have been answered.
    answered: usize,
    /// How many had been recorded when the presses a test makes began.
    mark: usize,
}

impl Bench {
    fn new() -> Self {
        let mut rt = Box::new(window_of((1280., 800.)));
        rt.update(|s, _| {
            s.settings_reads.calls = Some(Vec::new());
            s.settings_reads.now = Some(Instant::now());
        });
        rt.update(|s, _| {
            project_rows::show(s, State::Override);
            take_registry(&mut s.data, Some(with_twin()));
            project_rows::project_pair(s, MODULE, TWIN);
        });
        settle(&mut rt, 6);
        rt.update(|s, _| {
            linked(s);
            let settled = Gate::settled(crate::gate::now(s));
            *s.windows.first_mut().gate = settled;
        });
        let mut bench = Self {
            rt,
            listing: with_twin(),
            saved: None,
            answered: 0,
            mark: 0,
        };
        bench.answer_reads();
        bench
    }

    /// Answers each read, schema, watch and registry request recorded and
    /// not answered yet as a daemon that still holds the same settings
    /// would, until nothing more is asked for.
    fn answer_reads(&mut self) {
        for _ in 0..12 {
            settle(&mut self.rt, 3);
            let mut reads = Vec::new();
            let mut schemas = Vec::new();
            let (mut watch, mut registry) = (false, false);
            for call in &calls(&self.rt)[self.answered..] {
                match call {
                    Request::Shows(read) => reads.push(read.clone()),
                    Request::Schema(module) => schemas.push(module.clone()),
                    Request::Watch => watch = true,
                    Request::Registry => registry = true,
                    _ => {}
                }
            }
            self.answered = calls(&self.rt).len();
            if reads.is_empty() && schemas.is_empty() && !watch && !registry {
                return;
            }
            let listing = registry.then(|| self.listing.clone());
            let saved = self.saved.clone();
            self.rt.update(move |s, _| {
                if watch {
                    let roster = s.data.settings.modules.clone();
                    let roster = roster.and_then(Result::ok).expect("the roster");
                    take_watch(&mut s.data, WatchEvent::Resync(roster));
                }
                if listing.is_some() {
                    take_registry(&mut s.data, listing);
                }
                // Every request gets its answer, or it would keep one of the
                // few places the driver has for reads. A declaration or
                // settings this bench holds none of can't be read.
                for module in schemas {
                    let held = s.data.settings.schemas.get(&module).cloned();
                    let reply = held.unwrap_or_else(|| Err("not held".into()));
                    take_schema(&mut s.data, module, reply);
                }
                for read in reads {
                    let Some(pair) = s.data.settings.show_pairs.get(read.key()).cloned() else {
                        take_shows(&mut s.data, &read, None, None);
                        continue;
                    };
                    let half = |show: &Show, half: Half| {
                        let target = read.target(half);
                        let mut show = show.clone();
                        show.project_id = target.project_id.clone();
                        show.through = target.through.map(str::to_owned);
                        if let Some((generation, map)) = &saved
                            && read.key().module_id == MODULE
                        {
                            show.base_generation = *generation;
                            if read.key().level == Level::User && half == Half::Shown {
                                hold(&mut show, map);
                            }
                        }
                        if read.key().level == Level::User {
                            name_sources(&mut show);
                        }
                        Some(show)
                    };
                    let shown = half(&pair.shown, Half::Shown);
                    let above = half(&pair.above, Half::Above);
                    take_shows(&mut s.data, &read, shown, above);
                }
            });
        }
        panic!(
            "the settings driver kept asking: {:?}",
            &calls(&self.rt)[self.answered..]
        );
    }

    /// The words of the element keyed `key`, as the window drawn now shows it.
    fn said(&self, key: &str) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    #[track_caller]
    fn click(&mut self, key: &str) {
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    /// Opens the second window, on Atlas Web's page too.
    fn open_second(&mut self) {
        self.go(|s, _| {
            s.open_test_window(SECOND);
            let settled = Gate::settled(crate::gate::now(s));
            *s.windows.get_mut(Some(SECOND)).gate = settled;
            opening_level(s, Some(SECOND), Some((ATLAS.into(), ATLAS_NAME.into())));
            views_mut(s, Some(SECOND)).page = Page::Module(MODULE.into());
        });
    }

    /// The plans asked for and approvals sent since the mark.
    fn acts(&self) -> Vec<&Request> {
        calls(&self.rt)[self.mark..]
            .iter()
            .filter(|call| matches!(call, Request::LevelPlan { .. } | Request::LevelApply { .. }))
            .collect()
    }

    /// The first window goes to `step`.
    fn go(&mut self, step: impl FnOnce(&mut App, &mut Tx)) {
        self.rt.update(step);
        self.answer_reads();
    }

    fn page(&self) -> &Page {
        &views(&self.rt.state, FIRST).page
    }

    /// The control the first window draws now for `path` of `project`'s own
    /// settings.
    fn draw(&self, project: &str, path: &str) -> Drawn {
        let window = self.rt.state.windows.first_id();
        let control = owned::Bound::new(&self.rt.state, window, &personal(project), path);
        assert!(control.press.is_some(), "drawn under the page's authority");
        Drawn {
            control,
            apply: None,
        }
    }

    /// A press of the control `which` window draws now for `path` of
    /// `project`'s own settings.
    fn press_now(
        &mut self,
        which: Option<&'static str>,
        project: &str,
        path: &str,
        action: EditAction,
    ) -> bool {
        let window = self.rt.state.windows.id_of(which);
        let control = owned::Bound::new(&self.rt.state, window, &personal(project), path);
        let mut staged = false;
        self.rt
            .update(|s, _| staged = owned::act_stage(s, window, &control, action));
        settle(&mut self.rt, 3);
        staged
    }

    /// Atlas Web's own maintenance turned off, held as an edit.
    #[track_caller]
    fn turn_off(&mut self) {
        let path = maintenance(ATLAS);
        assert!(self.press_now(FIRST, ATLAS, &path, EditAction::Set(json!("off"))));
    }

    /// Review… pressed on Atlas Web's draft and its plan answered: the
    /// dialog it shows, with Apply.
    #[track_caller]
    fn review(&mut self) -> (PlanId, Operation) {
        self.mark = calls(&self.rt).len();
        self.rt.update(|s, tx| {
            Driver::review_level(s, tx.window_key(), &personal(ATLAS));
            let pane = pane_id(s);
            settings_review::open(s, tx.window_key(), pane, &personal(ATLAS));
        });
        let id = match self.acts().as_slice() {
            [Request::LevelPlan { id, .. }] => id.clone(),
            sent => panic!("Review sends one plan request, not {sent:?}"),
        };
        let asked = id.clone();
        self.rt
            .update(move |s, _| take_level_plan(&mut s.data, &asked, off_plan()));
        settle(&mut self.rt, 3);
        let state = &self.rt.state;
        let owner = Driver::owner(state, FIRST);
        let review = Driver::level_review(&state.data);
        let approve = review
            .card(
                &state.data.settings,
                Driver::level_reads(&state.data),
                &personal(ATLAS),
                owner,
            )
            .and_then(|card| card.approve)
            .unwrap_or_else(|| {
                panic!(
                    "the plan of the edit is shown with Apply: {:?}",
                    review.set_aside(&personal(ATLAS))
                )
            });
        assert_eq!(approve.plan, id);
        (approve.plan, approve.operation)
    }

    /// Makes `step`'s change and presses what `drawn` offers, first at once,
    /// before the app has polled, and again after everything the change
    /// has read again is in. Neither edits, plans or approves anything.
    #[track_caller]
    fn press_after(&mut self, drawn: &Drawn, binding: &str, step: impl FnOnce(&mut App, &mut Tx)) {
        self.mark = calls(&self.rt).len();
        self.rt.update(|s, tx| {
            step(s, tx);
            press_held(s, tx, drawn, binding);
        });
        self.answer_reads();
        self.rt
            .update(|s, tx| press_held(s, tx, drawn, &format!("{binding}, read again")));
        self.answer_reads();
        assert!(self.acts().is_empty(), "{binding}: {:?}", self.acts());
    }

    /// The edits every draft holds.
    fn edits(&self) -> BTreeMap<DraftKey, Vec<Edit>> {
        let drafts = &self.rt.state.data.settings.drafts;
        drafts
            .iter()
            .map(|(key, draft)| (key.clone(), draft.held().to_vec()))
            .collect()
    }
}

/// Presses the control, Review… and Apply that `drawn` holds in the first
/// window. `binding` says what they are bound to that no longer holds.
#[track_caller]
fn press_held(s: &mut App, tx: &mut Tx, drawn: &Drawn, binding: &str) {
    let window = s.windows.first_id();
    let before = s.data.settings.drafts.clone();
    assert!(
        !owned::act_stage(s, window, &drawn.control, EditAction::Remove),
        "the control bound to {binding}"
    );
    let press = drawn.control.press.as_ref().unwrap();
    assert!(
        !owned::review_holds(s, window, press),
        "Review… bound to {binding}"
    );
    if let Some((plan, operation)) = &drawn.apply {
        Driver::approve_level(s, plan, settings_review::APPLY, operation.clone(), tx);
    }
    assert_eq!(s.data.settings.drafts, before, "a draft bound to {binding}");
}

/// One edit of the person's own settings file, routed to no project or
/// workspace.
fn edit(path: &str, action: EditAction) -> Vec<Edit> {
    vec![everywhere().edit(path.into(), action)]
}

fn to_scope(level: Level) -> impl FnOnce(&mut App, &mut Tx) {
    move |s, tx| {
        let pane = pane_id(s);
        select_level(s, pane, level, tx);
    }
}

/// The presses the other tests make do act while nothing has changed: the
/// control edits, and Apply sends its one approval.
#[test]
fn stale_binding_presses_act_while_the_page_stands() {
    let mut bench = Bench::new();
    bench.turn_off();
    let drawn = bench.draw(ATLAS, &maintenance(ATLAS));
    let mut staged = false;
    bench.rt.update(|s, _| {
        let window = s.windows.first_id();
        let press = drawn.control.press.as_ref().unwrap();
        assert!(owned::review_holds(s, window, press));
        staged = owned::act_stage(s, window, &drawn.control, EditAction::Set(json!("follow")));
    });
    assert!(staged);
    bench.turn_off();
    let (plan, operation) = bench.review();
    bench.mark = calls(&bench.rt).len();
    bench.rt.update(|s, tx| {
        Driver::approve_level(s, &plan, settings_review::APPLY, operation, tx);
    });
    settle(&mut bench.rt, 2);
    assert!(
        matches!(
            bench.acts().as_slice(),
            [Request::LevelApply { id, .. }] if *id.key() == plan.key
        ),
        "{:?}",
        bench.acts()
    );
}

/// Stale binding: one of two projects named Atlas Web in one workspace. The
/// window goes to the other, whose page looks the same.
#[test]
fn stale_binding_to_one_of_two_projects_of_one_name() {
    let mut bench = Bench::new();
    bench.turn_off();
    let drawn = Drawn {
        apply: Some(bench.review()),
        ..bench.draw(ATLAS, &maintenance(ATLAS))
    };
    let atlas = edit(&maintenance(ATLAS), EditAction::Set(json!("off")));
    bench.press_after(&drawn, "the other Atlas Web", |s, tx| {
        to_scope(Level::Project(TWIN.into()))(s, tx);
        // Review… for the first project's draft asks nothing
        // from a page of the second.
        Driver::review_level(s, tx.window_key(), &personal(ATLAS));
    });
    assert_eq!(
        bench.edits(),
        BTreeMap::from([(personal(ATLAS), atlas.clone())])
    );
    let path = maintenance(TWIN);
    assert!(bench.press_now(FIRST, TWIN, &path, EditAction::Set(json!("on"))));
    assert_eq!(
        bench.edits(),
        BTreeMap::from([
            (personal(ATLAS), atlas),
            (personal(TWIN), edit(&path, EditAction::Set(json!("on")))),
        ]),
        "a control the twin's page draws changes the twin's settings alone"
    );
}

/// Stale binding: the draft as the first window drew it, before the second
/// window, on the same project, changed it.
#[test]
fn stale_binding_to_a_draft_another_window_changed() {
    let mut bench = Bench::new();
    bench.open_second();
    bench.turn_off();
    let path = maintenance(ATLAS);
    let drawn = bench.draw(ATLAS, &path);
    assert!(bench.press_now(Some(SECOND), ATLAS, &path, EditAction::Set(json!("follow"))));
    bench.press_after(
        &drawn,
        "the draft before the other window's change",
        |_, _| (),
    );
    assert_eq!(
        bench.edits(),
        BTreeMap::from([(
            personal(ATLAS),
            edit(&path, EditAction::Set(json!("follow")))
        )])
    );
    bench.turn_off();
}

/// Atlas Web's page of branches, opened from its module's page, with its
/// maintenance held as an edit.
fn on_the_branches_page() -> (Bench, Page) {
    let mut bench = Bench::new();
    bench.turn_off();
    let list = Page::Values(MODULE.into(), member(ATLAS, "branches"));
    let to = list.clone();
    bench.go(move |s, tx| {
        let pane = pane_id(s);
        go(s, pane, to, tx);
    });
    assert_eq!(*bench.page(), list);
    (bench, list)
}

/// Stale binding: a page left by Back, and then the same page shown again by
/// Forward. While the review is open Back waits for it, so Apply is held
/// from a review closed first.
#[test]
fn stale_binding_to_a_page_left_by_back() {
    let (mut bench, list) = on_the_branches_page();
    let drawn = Drawn {
        apply: Some(bench.review()),
        ..bench.draw(ATLAS, &member(ATLAS, "branches"))
    };
    let held = bench.edits();
    bench.go(|s, tx| s.go(false, tx));
    assert_eq!(*bench.page(), list, "Back waits for the open review");
    push(&mut bench.rt, Key::Escape);
    assert!(
        Driver::level_review(&bench.rt.state.data)
            .unsent()
            .is_none()
    );
    bench.press_after(&drawn, "a page left by Back", |s, tx| s.go(false, tx));
    assert_eq!(*bench.page(), Page::Module(MODULE.into()));
    bench.press_after(&drawn, "a page Forward shows again", |s, tx| s.go(true, tx));
    assert_eq!(*bench.page(), list);
    assert_eq!(bench.edits(), held);
    assert!(bench.press_now(
        FIRST,
        ATLAS,
        &member(ATLAS, "branches"),
        EditAction::Set(json!(["stable"]))
    ));
}

/// Stale binding: a page left by Forward, and then the same page shown again
/// by Back.
#[test]
fn stale_binding_to_a_page_left_by_forward() {
    let (mut bench, list) = on_the_branches_page();
    bench.go(|s, tx| s.go(false, tx));
    assert_eq!(*bench.page(), Page::Module(MODULE.into()));
    let drawn = bench.draw(ATLAS, &maintenance(ATLAS));
    let held = bench.edits();
    bench.press_after(&drawn, "a page left by Forward", |s, tx| s.go(true, tx));
    assert_eq!(*bench.page(), list);
    bench.press_after(&drawn, "a page Back shows again", |s, tx| s.go(false, tx));
    assert_eq!(*bench.page(), Page::Module(MODULE.into()));
    assert_eq!(bench.edits(), held);
    let path = maintenance(ATLAS);
    assert!(bench.press_now(FIRST, ATLAS, &path, EditAction::Set(json!("follow"))));
}

/// Stale binding: Atlas Web's scope, left for Everywhere, whose own draft of
/// the same module and file is held. The presses reach neither draft, there
/// or once the window is back.
#[test]
fn stale_binding_to_a_project_left_for_everywhere_and_its_draft() {
    const STACK: &str = "/dreamer/enabled";
    let mut bench = Bench::new();
    bench.go(to_scope(Level::User));
    bench.rt.update(|s, _| {
        let window = s.windows.first_id();
        stage(
            s,
            window,
            &everywhere(),
            STACK,
            EditAction::Set(json!(false)),
        );
    });
    let ordinary = edit(STACK, EditAction::Set(json!(false)));
    assert_eq!(
        bench.edits(),
        BTreeMap::from([(everywhere(), ordinary.clone())])
    );
    bench.go(to_scope(Level::Project(ATLAS.into())));
    bench.turn_off();
    let drawn = Drawn {
        apply: Some(bench.review()),
        ..bench.draw(ATLAS, &maintenance(ATLAS))
    };
    let held = bench.edits();
    assert_eq!(held.len(), 2);
    bench.press_after(&drawn, "a project left for Everywhere", |s, tx| {
        to_scope(Level::User)(s, tx);
        Driver::review_level(s, tx.window_key(), &personal(ATLAS));
    });
    assert_eq!(bench.edits(), held);
    // Everywhere's own Review… plans its own edit, and nothing of the
    // project's beside it.
    bench.mark = calls(&bench.rt).len();
    bench
        .rt
        .update(|s, tx| Driver::review_level(s, tx.window_key(), &everywhere()));
    let plan = match bench.acts().as_slice() {
        [Request::LevelPlan { id, edits, .. }] => {
            assert_eq!(id.key, everywhere());
            assert_eq!(
                serde_json::to_value(edits).unwrap(),
                json!([{"module_id": MODULE, "layer": "user", "path": STACK, "set": false}])
            );
            id.clone()
        }
        sent => panic!("one plan of Everywhere's draft, not {sent:?}"),
    };
    bench.rt.update(|s, tx| Driver::cancel_level(s, &plan, tx));
    bench.press_after(
        &drawn,
        "a project come back to from Everywhere",
        to_scope(Level::Project(ATLAS.into())),
    );
    assert_eq!(bench.edits(), held);
}

/// Stale binding: the project's old name, under which its page, its review's
/// dialog and Apply were drawn.
#[test]
fn stale_binding_to_a_renamed_project() {
    let mut bench = Bench::new();
    bench.turn_off();
    let drawn = Drawn {
        apply: Some(bench.review()),
        ..bench.draw(ATLAS, &maintenance(ATLAS))
    };
    let held = bench.edits();
    let mut renamed = with_twin();
    for row in renamed.projects.iter_mut().flatten() {
        if row.id() == Some(ATLAS) {
            row.name = "Atlas Site".into();
        }
    }
    bench.listing = renamed.clone();
    bench.press_after(&drawn, "the project's old name", move |s, _| {
        take_registry(&mut s.data, Some(renamed));
    });
    let state = &bench.rt.state;
    let window = state.windows.first_id();
    assert!(!settings_review::held(state, window, &personal(ATLAS)));
    assert_eq!(bench.edits(), held);
    assert!(!state.data.settings.drafts[&personal(ATLAS)].personal_stranded());
    assert_eq!(
        review::draft_scope(state, window, &personal(ATLAS)),
        "your personal settings for Studio / Atlas Site"
    );
    let (plan, _) = bench.review();
    assert_ne!(Some(plan), drawn.apply.map(|(old, _)| old));
}

/// Stale binding: a project the registry has dropped, whose name the Projects
/// page still holds. The page may go on naming it; it draws none of its own
/// settings, and a control bound to it now acts no more than an old one.
#[test]
fn stale_binding_to_a_removed_project_whose_name_is_kept() {
    let note = "Saved in your personal settings for Atlas Web.";
    let mut bench = Bench::new();
    bench.turn_off();
    assert!(has(&bench.rt, note));
    let drawn = Drawn {
        apply: Some(bench.review()),
        ..bench.draw(ATLAS, &maintenance(ATLAS))
    };
    let held = bench.edits();
    let mut without = with_twin();
    without
        .projects
        .as_mut()
        .unwrap()
        .retain(|row| row.id() != Some(ATLAS));
    bench.listing = without.clone();
    bench.press_after(&drawn, "a removed project", move |s, _| {
        s.data.projects.registry = Some(with_twin());
        take_registry(&mut s.data, Some(without));
    });
    assert_eq!(
        project_name(&bench.rt.state, ATLAS).as_deref(),
        Some(ATLAS_NAME),
        "the kept name still names the scope"
    );
    let path = maintenance(ATLAS);
    let pane = pane_id(&bench.rt.state);
    assert!(!has(&bench.rt, note));
    assert!(rect_of(&bench.rt, &fields::control_key(pane, &path)).is_none());
    assert!(!bench.press_now(FIRST, ATLAS, &path, EditAction::Set(json!("on"))));
    assert_eq!(bench.edits(), held);
    assert!(bench.rt.state.data.settings.drafts[&personal(ATLAS)].personal_stranded());
}
