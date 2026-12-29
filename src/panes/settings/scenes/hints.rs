use alfonso_core::wire::catalog::ModelEntry;

use super::*;

pub(in crate::panes::settings) const MODULE: &str = "sample-display-hints";

#[derive(Clone, Copy)]
pub(in crate::panes::settings) enum Scene {
    Table,
    PerModel,
    Picker,
    Folders,
    Ordered,
}

pub(in crate::panes::settings) fn show(s: &mut App, scene: Scene) {
    open_story_module(s, MODULE, "Sample display hints");
    let mut schema = decode_schema(include_bytes!(
        "../../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
    ))
    .unwrap();
    schema.fields.retain_mut(|field| match scene {
        Scene::Table => matches!(field.pointer.as_str(), "/output_limits" | "/streaming"),
        Scene::PerModel | Scene::Picker => {
            field.annotations.remove("x-ck-table");
            field.pointer == "/output_limits"
        }
        Scene::Folders => field.pointer == "/workspace_folders",
        Scene::Ordered => field.pointer == "/model_ladder",
    });
    // Each of these settings holds many values, so its values have a page
    // of their own, which the scene opens.
    let shown = match scene {
        Scene::Table | Scene::PerModel | Scene::Picker => "/output_limits",
        Scene::Folders => "/workspace_folders",
        Scene::Ordered => "/model_ladder",
    };
    s.windows.scene_mut().panes.settings.page = Page::Values(MODULE.into(), shown.into());
    let (schema, mut values) = sample::with_defaults(schema);
    match scene {
        Scene::Table | Scene::PerModel | Scene::Picker => {
            set_keys(
                &mut values,
                "/output_limits",
                json!({
                    "openai/gpt-5-5": 8192,
                    "openai/gpt-5-5-fast": 4096,
                    "anthropic/claude-sonnet-5": 16384,
                }),
            );
            if matches!(scene, Scene::Table) {
                set_keys(
                    &mut values,
                    "/streaming",
                    json!({
                        "openai/gpt-5-5": false, "google/gemini-pro": true,
                    }),
                );
            }
        }
        Scene::Folders => set(
            &mut values,
            "/workspace_folders",
            json!([
                "/workspace/notes",
                "/workspace/research/particularly-long-workspace-folder-name-with-no-natural-place-to-break"
            ]),
        ),
        Scene::Ordered => set(
            &mut values,
            "/model_ladder",
            json!([
                "sample/standard",
                "openai/gpt-5.5",
                "anthropic/claude-sonnet-5"
            ]),
        ),
    }
    sample::install(s, (schema, values));
    Driver::sample_models(
        &mut s.data,
        vec![
            entry("anthropic/claude-sonnet-5-5", "Anthropic", false),
            entry("google/antigravity-claude-sonnet-5-5", "Google", false),
            entry("openai/gpt-6-sonnet-preview", "OpenAI", true),
            entry("sample/standard", "Sample", false),
        ],
    );
    if matches!(scene, Scene::Picker) {
        super::super::models::scene_picker(
            s,
            DraftKey::new(MODULE, Level::User),
            "/output_limits",
            "son",
        );
        // A scene reads nothing: Routing's two lists are given to it.
        let listed = |pairs: &[(&str, &str)]| {
            alfonso_core::panes::settings::models::Settled::Listed(
                pairs
                    .iter()
                    .map(
                        |(provider, model)| alfonso_core::panes::settings::models::Offer {
                            provider: (*provider).into(),
                            model: (*model).into(),
                            billing: alfonso_core::wire::head_model::Billing::Subscription,
                            title: None,
                        },
                    )
                    .collect(),
            )
        };
        super::super::models::scene_answers(
            s,
            [
                listed(&[
                    ("anthropic", "claude-sonnet-5-5"),
                    ("google", "antigravity-claude-sonnet-5-5"),
                ]),
                listed(&[("sample", "standard")]),
            ],
            Some(("anthropic", "claude-sonnet-5-5")),
        );
    }
}

fn entry(id: &str, provider: &str, retired: bool) -> ModelEntry {
    ModelEntry {
        id: id.into(),
        name: None,
        provider: provider.into(),
        retired,
    }
}
