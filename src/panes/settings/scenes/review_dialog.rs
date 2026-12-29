//! The review dialog over AI Model Routing's Preferred account order: the
//! person moved Personal above Work under Everywhere on an installation
//! without a release stamp. The plan is the recorded Everywhere edit plan
//! (`fixtures/config-settings-v1/plan-edit.json`) with its rows replaced by
//! this one change. In the comparison scene the daemon (Subconscious)
//! refuses the approval because the saved order changed, and the order read
//! since puts Backup second.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::review::ApplyAnswer;
use alfonso_core::wire::settings::{DraftKey, EditAction, Level, Show};
use serde_json::{Value, json};

use super::super::sample;
use crate::source::settings_reads::Driver;
use crate::state::App;

/// Which state of the dialog a scene shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::settings) enum Scene {
    /// The plan in, Apply ready.
    Review,
    /// One edit whose effect is the same in a registered project.
    Inherited,
    /// The saved order changed under the review: Now saved beside the draft.
    Changed,
    /// Many accounts whose names run past their column, and a second change.
    Long,
}

const MODULE: &str = "striatum";
const ORDER: &str = "/providers/anthropic/accounts/order";
const HOLD: &str = "/providers/anthropic/accounts/max_hold";

fn order(scene: Scene) -> (Value, Value) {
    match scene {
        Scene::Long => {
            let names: Vec<String> = [
                "Work",
                "Personal",
                "A shared research account whose name runs on past its column",
                "Backup",
                "Evenings",
                "Weekend batch jobs",
            ]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
            let mut reordered = names.clone();
            reordered.rotate_left(1);
            (json!(names), json!(reordered))
        }
        _ => (json!(["Work", "Personal"]), json!(["Personal", "Work"])),
    }
}

/// The settings the page reads: Routing's declared defaults with the
/// person's own order saved under Everywhere, at `generation`.
fn saved(schema: alfonso_core::wire::settings::Schema, order: Value, generation: u64) -> Show {
    let (_, mut show) = sample::with_user(
        schema,
        json!({"providers": {"anthropic": {"accounts": {"order": order, "max_hold": "60s"}}}}),
    );
    show.base_generation = generation;
    for path in [ORDER, HOLD] {
        show.sources.insert(path.into(), "user".into());
    }
    show
}

pub(in crate::panes::settings) fn show(s: &mut App, scene: Scene) {
    super::open_story_module(s, MODULE, "AI Model Routing");
    if let Some(Ok(modules)) = &mut s.data.settings.modules {
        modules.stamped = false;
    }
    s.windows.scene_mut().panes.settings.page = Page::Values(MODULE.into(), ORDER.into());
    let schema = super::census(
        MODULE,
        include_bytes!("../../../../fixtures/settings-census/striatum.schema.json"),
    );
    let (before, after) = order(scene);
    sample::install(
        s,
        (schema.clone(), saved(schema.clone(), before.clone(), 1)),
    );
    let key = DraftKey::new(MODULE, Level::User);
    if scene == Scene::Inherited {
        crate::source::settings_reads::take_registry(
            &mut s.data,
            Some(
                serde_json::from_value(json!({
                    "workspaces": [{"workspaceId":"W", "name":"Home"}],
                    "projects": [{"projectId":"P", "workspaceId":"W", "name":"plot"}]
                }))
                .unwrap(),
            ),
        );
    }
    let mut draft = s.data.settings.draft_forms(&key).expect("the draft opens");
    draft.stage(ORDER, EditAction::Set(after.clone()));
    let mut rows = vec![sample::row(
        MODULE,
        ORDER,
        (before.clone(), "user"),
        (after.clone(), "user"),
    )];
    if scene == Scene::Inherited {
        let mut inherited = rows[0].clone();
        inherited["project_id"] = json!("P");
        rows.push(inherited);
    }
    if scene == Scene::Long {
        draft.stage(HOLD, EditAction::Set(json!("5m")));
        rows.push(sample::row(
            MODULE,
            HOLD,
            (json!("60s"), "user"),
            (json!("5m"), "user"),
        ));
    }
    let mut plan = sample::everywhere_plan(MODULE, Value::Array(rows));
    plan.unstamped = true;
    let outcome = (scene == Scene::Changed).then_some(ApplyAnswer::BaseChanged);
    sample::show_review(s, &key, plan, outcome);
    if scene == Scene::Changed {
        // The read after the refusal: someone saved Backup in Personal's
        // place, at a newer generation.
        let now = saved(schema.clone(), json!(["Work", "Backup"]), 2);
        let (_, mut above) = sample::with_defaults(schema);
        above.base_generation = now.base_generation;
        above.through = Some("fleet".into());
        Driver::sample_shows(&mut s.data, &key, now, above);
    }
}
