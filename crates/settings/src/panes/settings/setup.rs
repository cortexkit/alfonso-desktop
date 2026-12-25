//! Features and key choices on a module's settings pages.
//!
//! A module can mark a settings group as a feature with recommended values
//! (`x-ck-setup` in its schema). Turning it on stages the recommendations for
//! review and approval on the same page as the settings they affect.

use serde_json::{Value, json};

use super::editing::{FeatureDraftRefusal, split};
use super::forms::{self, Form, Position};
use super::label_of;
use super::{levels, rows as setting_rows, words};
use crate::panes::settings::state::SettingsState;
use crate::wire::connectors::{Connector, Kind};
use crate::wire::settings::{DraftKey, EditAction, Field, Schema, Setup, ShowPair};

/// A top-level group's feature, placed on General when it spans groups.
pub struct GroupFeature {
    pub group: String,
    pub id: String,
    pub title: String,
    pub setup: Setup,
    pub folds: bool,
}

pub fn group_features(fields: &[Field]) -> impl Iterator<Item = GroupFeature> + '_ {
    fields.iter().filter_map(|section| {
        let setup = section.setup.as_ref()?;
        if forms::form(section, Position::TopLevel) != Form::Group {
            return None;
        }
        let mut pages = setup.recommended.keys().filter_map(|path| {
            let (top, _, _) = split(path)?;
            let field = fields.iter().find(|f| f.pointer == top)?;
            Some(if forms::form(field, Position::TopLevel) == Form::Group {
                top
            } else {
                ""
            })
        });
        let spans = pages
            .next()
            .is_some_and(|first| pages.any(|page| page != first));
        Some(GroupFeature {
            group: if spans {
                String::new()
            } else {
                section.pointer.clone()
            },
            id: section.pointer.clone(),
            title: label_of(section),
            setup: setup.clone(),
            folds: !spans && !setup.recommended.is_empty(),
        })
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum GroupSwitch<'a> {
    None,
    Reading,
    Editable { on: bool },
    ReadOnly { on: bool, why: SwitchRefusal<'a> },
}

#[derive(Debug, PartialEq, Eq)]
pub enum SwitchRefusal<'a> {
    ChangeAt(Option<&'static str>),
    /// The recommended values stay on because the levels above this one still provide them.
    ProvidedAbove(Vec<&'a str>),
    Unavailable,
}

impl GroupFeature {
    pub fn switch<'a>(
        &self,
        state: &'a SettingsState,
        reads: &'a levels::Reads,
        key: &DraftKey,
    ) -> GroupSwitch<'a> {
        if self.setup.recommended.is_empty() {
            return GroupSwitch::None;
        }
        let Some((schema, pair)) = feature_inputs(state, reads, key) else {
            return GroupSwitch::Reading;
        };
        let on = self.is_on(state, key, schema, pair);
        match state.proposed_feature_draft(key, pair, &self.setup.recommended, !on) {
            Ok(_) => GroupSwitch::Editable { on },
            Err(error) => GroupSwitch::ReadOnly {
                on,
                why: match error {
                    FeatureDraftRefusal::Disallowed(path) => {
                        SwitchRefusal::ChangeAt(setting_rows::change_at(schema, &key.level, &path))
                    }
                    FeatureDraftRefusal::StillOn => {
                        let mut sources: Vec<_> = self
                            .setup
                            .recommended
                            .keys()
                            .map(|path| {
                                setting_rows::field_source(&pair.above, path).unwrap_or("default")
                            })
                            .collect();
                        sources.sort_unstable();
                        sources.dedup();
                        SwitchRefusal::ProvidedAbove(sources)
                    }
                    FeatureDraftRefusal::Unavailable => SwitchRefusal::Unavailable,
                },
            },
        }
    }

    fn is_on(
        &self,
        state: &SettingsState,
        key: &DraftKey,
        schema: &Schema,
        pair: &ShowPair,
    ) -> bool {
        self.setup.recommended.iter().all(|(path, value)| {
            let current = match state.drafts.get(key) {
                Some(draft) => draft.preview(schema, pair, path),
                None => pair.shown.value_at(path).cloned(),
            };
            current.as_ref() == Some(value)
        })
    }

    pub fn turn(
        &self,
        state: &mut SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        on: bool,
    ) -> bool {
        if self.setup.recommended.is_empty() {
            return false;
        }
        let Some((schema, pair)) = feature_inputs(state, reads, key) else {
            return false;
        };
        if self.is_on(state, key, schema, pair) == on {
            return false;
        }
        let Ok(draft) = state.proposed_feature_draft(key, pair, &self.setup.recommended, on) else {
            return false;
        };
        // The new draft replaces the old one whole, so each open Add form
        // whose watched edits it changes ends.
        state.latching(key, |state| state.drafts.insert(key.clone(), draft));
        true
    }
}

fn feature_inputs<'a>(
    state: &'a SettingsState,
    reads: &'a levels::Reads,
    key: &DraftKey,
) -> Option<(&'a Schema, &'a ShowPair)> {
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    Some((schema, reads.pair(state, key)?))
}

/// A page's fold only follows the feature on entry and on a successful press.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FeatureFold {
    pub folded: bool,
}

impl FeatureFold {
    pub fn enter(&mut self, feature: &GroupFeature, switch: &GroupSwitch<'_>) {
        self.folded = feature.folds
            && matches!(
                switch,
                GroupSwitch::Editable { on: false } | GroupSwitch::ReadOnly { on: false, .. }
            );
    }

    pub fn press(
        &mut self,
        feature: &GroupFeature,
        state: &mut SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        on: bool,
    ) -> bool {
        if !feature.turn(state, reads, key, on) {
            return false;
        }
        self.folded = feature.folds && !on;
        true
    }

    /// A fix link reveals the setting without turning the feature on.
    pub fn reveal(&mut self) {
        self.folded = false;
    }
}

/// A vault read can fail without invalidating the names from the last good list.
#[derive(Default)]
pub struct CredentialKeys {
    list: Option<Vec<Connector>>,
    failed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyLine<'a> {
    Key {
        /// The value's name or status. Absent when a first read failed.
        text: Option<&'a str>,
        warning: Option<&'static str>,
        can_pick: bool,
    },
    ReadOnly {
        value: &'a Value,
        notice: &'static str,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct KeyChoices<'a> {
    pub rows: Vec<&'a Connector>,
    pub empty: Option<&'static str>,
}

impl CredentialKeys {
    pub fn receive<E>(&mut self, result: Result<Vec<Connector>, E>) {
        self.failed = result.is_err();
        if let Ok(list) = result {
            self.list = Some(list);
        }
    }

    /// The vault's sign-ins and keys as last read, none before a read
    /// answered.
    pub fn list(&self) -> Option<&[Connector]> {
        self.list.as_deref()
    }

    pub fn line<'a>(&'a self, value: Option<&'a Value>) -> KeyLine<'a> {
        let id = match value {
            None | Some(Value::Null) => None,
            Some(value) => {
                let id = value
                    .as_object()
                    .filter(|value| value.len() == 1)
                    .and_then(|value| value.get("vault_ref"))
                    .and_then(Value::as_str);
                if id.is_none() {
                    return KeyLine::ReadOnly {
                        value,
                        notice: words::NOT_HERE_YET,
                    };
                }
                id
            }
        };
        let text = match (&self.list, self.failed, id) {
            (None, true, _) => None,
            (_, _, None) => Some(words::NO_KEY),
            (None, false, Some(_)) => Some(words::KEY_LOADING),
            (Some(list), _, Some(id)) => Some(
                list.iter()
                    .find(|row| row.id == id)
                    .map_or(words::KEY_UNLISTED, |row| row.name.as_str()),
            ),
        };
        KeyLine::Key {
            text,
            warning: self.failed.then_some(words::VAULT_FAILED),
            can_pick: !self.failed || self.list.is_some(),
        }
    }

    pub fn choices(&self) -> Option<KeyChoices<'_>> {
        let mut rows: Vec<_> = self
            .list
            .as_ref()?
            .iter()
            .filter(|row| row.kind == Kind::ApiKey)
            .collect();
        // Stable sorting keeps identically named keys in the vault's list order.
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Some(KeyChoices {
            empty: rows.is_empty().then_some(words::NO_API_KEYS),
            rows,
        })
    }

    /// Staged through the same level-aware form action as other value controls.
    pub fn choice(&self, id: &str) -> Option<EditAction> {
        self.list
            .as_ref()?
            .iter()
            .any(|row| row.id == id && row.kind == Kind::ApiKey)
            .then(|| EditAction::Set(json!({"vault_ref": id})))
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;
    use crate::panes::settings::{form_sections, levels::Half, validation::test_data};
    use crate::wire::settings::plan_request;

    fn properties() -> Value {
        json!({
            "feature":{"type":"object","x-ck-setup":{
                "feature":"example", "order":0, "recommended":{
                    "/feature/a":"recommended", "/feature/b":"recommended"
                }},"properties":{
                "a":{"type":"string"}, "b":{"type":"string","minLength":2,"default":"default"}
            }},
            "unrelated":{"type":"boolean"}
        })
    }

    fn feature(state: &SettingsState) -> GroupFeature {
        group_features(&state.schemas["demo"].as_ref().unwrap().fields)
            .next()
            .unwrap()
    }

    fn held(state: &SettingsState, key: &DraftKey) -> Vec<(String, EditAction)> {
        state.drafts[key]
            .held()
            .iter()
            .map(|edit| (edit.path.clone(), edit.action.clone()))
            .collect()
    }

    #[test]
    fn features_replace_hand_edits_and_invalid_text_then_take_back_only_recommendations() {
        let (mut state, reads, key) = test_data::project(
            properties(),
            json!({}),
            json!({"feature":{"a":"before","b":"before"}}),
            json!({}),
            json!({}),
        );
        let feature = feature(&state);
        let mut forms = state.draft_forms(&key).unwrap();
        assert!(forms.type_value("/feature/a", "hand edit"));
        assert!(forms.type_value("/feature/b", "valid"));
        assert!(forms.type_value("/feature/b", "x"));
        assert!(forms.stage("/unrelated", EditAction::Set(json!(true))));
        assert_eq!(forms.draft().issues().len(), 1);
        let mut fold = FeatureFold::default();
        let off = feature.switch(&state, &reads, &key);
        assert_eq!(off, GroupSwitch::Editable { on: false });
        fold.enter(&feature, &off);
        assert!(fold.folded);
        assert!(fold.press(&feature, &mut state, &reads, &key, true));
        assert!(!fold.folded);
        assert_eq!(
            feature.switch(&state, &reads, &key),
            GroupSwitch::Editable { on: true }
        );
        assert!(state.drafts[&key].typed_text("/feature/b").is_none());
        assert!(state.drafts[&key].issues().is_empty());
        let unrelated = ("/unrelated".into(), EditAction::Set(json!(true)));
        let proposals = vec![
            unrelated.clone(),
            ("/feature/a".into(), EditAction::Set(json!("recommended"))),
            ("/feature/b".into(), EditAction::Set(json!("recommended"))),
        ];
        assert_eq!(held(&state, &key), proposals);
        assert!(fold.press(&feature, &mut state, &reads, &key, false));
        assert!(fold.folded);
        assert_eq!(held(&state, &key), vec![unrelated]);

        assert!(fold.press(&feature, &mut state, &reads, &key, true));
        assert!(
            state
                .draft_forms(&key)
                .unwrap()
                .type_value("/feature/b", "different")
        );
        assert_eq!(
            feature.switch(&state, &reads, &key),
            GroupSwitch::Editable { on: false }
        );
        assert!(
            !fold.folded,
            "editing a recommended field must not fold the group"
        );
    }

    #[test]
    fn features_stage_only_values_not_already_in_force_but_clear_invalid_text() {
        let upper = json!({"feature":{"a":"recommended", "b":"before"}});
        let mut props = properties();
        props["feature"]["properties"]["a"]["x-ck-kind"] = json!("json");
        let (mut state, reads, key) = test_data::project(
            props,
            json!({}),
            upper.clone(),
            upper,
            json!({"/feature/a":"user"}),
        );
        let feature = feature(&state);
        let mut forms = state.draft_forms(&key).unwrap();
        assert!(forms.open_json("/feature/a"));
        assert!(forms.type_json("/feature/a", "[".into()));
        assert!(feature.turn(&mut state, &reads, &key, true));
        assert_eq!(
            held(&state, &key),
            [("/feature/b".into(), EditAction::Set(json!("recommended")))]
        );
        assert!(state.drafts[&key].issues().is_empty());
        assert!(state.drafts[&key].json_text("/feature/a").is_none());
        assert!(feature.turn(&mut state, &reads, &key, false));
        assert!(held(&state, &key).is_empty());
    }

    #[test]
    fn features_remove_applied_values_only_when_some_recommendation_will_stop_holding() {
        let on = json!({"feature":{"a":"recommended", "b":"recommended"}});
        let upper = json!({"feature":{"a":"recommended", "b":"above"}});
        let (mut state, reads, key) = test_data::project(
            properties(),
            on.clone(),
            on,
            upper,
            json!({"/feature/a":"user", "/feature/b":"workspace"}),
        );
        let feature = feature(&state);
        assert_eq!(
            feature.switch(&state, &reads, &key),
            GroupSwitch::Editable { on: true }
        );
        assert!(feature.turn(&mut state, &reads, &key, false));
        assert_eq!(
            held(&state, &key),
            [
                ("/feature/a".into(), EditAction::Remove),
                ("/feature/b".into(), EditAction::Remove)
            ]
        );
        assert_eq!(
            state.draft_forms(&key).unwrap().preview("/feature/a"),
            Some(json!("recommended"))
        );
        assert_eq!(
            state.draft_forms(&key).unwrap().preview("/feature/b"),
            Some(json!("above"))
        );
        assert_eq!(
            feature.switch(&state, &reads, &key),
            GroupSwitch::Editable { on: false }
        );
    }

    #[test]
    fn features_kept_on_from_above_or_defaults_are_read_only() {
        let on = json!({"feature":{"a":"recommended", "b":"recommended"}});
        for (here, above, sources, expected) in [
            (
                json!({}),
                on.clone(),
                json!({"/feature/a":"user", "/feature/b":"workspace"}),
                vec!["user", "workspace"],
            ),
            (
                on.clone(),
                on.clone(),
                json!({"/feature/a":"user", "/feature/b":"user"}),
                vec!["user"],
            ),
            (on.clone(), json!({}), json!({}), vec!["default"]),
        ] {
            let mut props = properties();
            for name in ["a", "b"] {
                props["feature"]["properties"][name]["default"] = json!("recommended");
            }
            let (mut state, reads, key) =
                test_data::project(props, here, on.clone(), above, sources);
            let feature = feature(&state);
            assert_eq!(
                feature.switch(&state, &reads, &key),
                GroupSwitch::ReadOnly {
                    on: true,
                    why: SwitchRefusal::ProvidedAbove(expected)
                }
            );
            let before = state.drafts.clone();
            assert!(!feature.turn(&mut state, &reads, &key, false));
            assert_eq!(state.drafts, before);
        }
    }

    #[test]
    fn features_do_not_stage_any_change_when_a_later_recommendation_is_disallowed() {
        let mut props = properties();
        props["feature"]["properties"]["b"] = json!({
            "type":"object", "properties":{
                "narrow/member":{"type":"boolean", "x-ck-layers":["user"]}
            }
        });
        props["feature"]["x-ck-setup"]["recommended"]["/feature/b"] = json!({"narrow/member":true});
        let (mut state, reads, key) =
            test_data::project(props, json!({}), json!({}), json!({}), json!({}));
        assert!(
            state
                .draft_forms(&key)
                .unwrap()
                .type_value("/feature/a", "hand edit")
        );
        let before = held(&state, &key);
        let feature = feature(&state);
        assert_eq!(
            feature.switch(&state, &reads, &key),
            GroupSwitch::ReadOnly {
                on: false,
                why: SwitchRefusal::ChangeAt(Some(words::ONLY_EVERYWHERE))
            }
        );
        assert!(!feature.turn(&mut state, &reads, &key, true));
        assert_eq!(held(&state, &key), before);
    }

    #[test]
    fn features_need_a_fresh_pair_even_when_an_older_pair_is_held() {
        let (mut state, mut reads, key) =
            test_data::project(properties(), json!({}), json!({}), json!({}), json!({}));
        let feature = feature(&state);
        for fail in [false, true] {
            let read = reads.begin(key.clone(), None, &[], 0).unwrap();
            let shown = levels::test_data::show(&read, Half::Shown, 4, json!({}), json!({}));
            let above = (!fail)
                .then(|| levels::test_data::show(&read, Half::Above, 3, json!({}), json!({})));
            assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
            assert!(reads.receive(&mut state, &read, Half::Above, above));
            assert!(state.show_pairs.contains_key(&key));
            assert_eq!(feature.switch(&state, &reads, &key), GroupSwitch::Reading);
            assert!(!feature.turn(&mut state, &reads, &key, true));
        }
        assert!(state.drafts.is_empty());
    }

    #[test]
    fn features_with_no_recommendations_leave_their_fields_open_and_in_page_order() {
        let mut props = properties();
        props["feature"]["x-ck-setup"]["recommended"] = json!({});
        props["feature"]["properties"]["a"]["x-ck-setup"] = props["feature"]["x-ck-setup"].clone();
        let (mut state, reads, key) =
            test_data::project(props, json!({}), json!({}), json!({}), json!({}));
        let fields = &state.schemas["demo"].as_ref().unwrap().fields;
        assert_eq!(
            group_features(fields).count(),
            1,
            "nested marks must not get a switch"
        );
        let feature = feature(&state);
        let sections = form_sections(fields);
        let group = sections
            .iter()
            .find(|section| section.key == feature.group)
            .unwrap();
        assert_eq!(
            group
                .fields
                .iter()
                .map(|f| f.pointer.as_str())
                .collect::<Vec<_>>(),
            ["/feature/a", "/feature/b"]
        );
        let mut fold = FeatureFold { folded: true };
        let switch = feature.switch(&state, &reads, &key);
        assert_eq!(switch, GroupSwitch::None);
        fold.enter(&feature, &switch);
        assert!(!fold.folded);
        assert!(!fold.press(&feature, &mut state, &reads, &key, true));
        assert!(state.drafts.is_empty());
    }

    #[test]
    fn features_spanning_groups_get_general_with_or_without_loose_settings() {
        for loose in [false, true] {
            let mut props = properties();
            props["other"] = json!({"type":"object","properties":{"b":{"type":"boolean"}}});
            props["feature"]["x-ck-setup"]["recommended"] =
                json!({"/feature/a":"recommended", "/other/b":true});
            if !loose {
                props.as_object_mut().unwrap().remove("unrelated");
            }
            let (mut state, reads, key) =
                test_data::project(props, json!({}), json!({}), json!({}), json!({}));
            let schema = state.schemas["demo"].as_ref().unwrap();
            let sections = form_sections(&schema.fields);
            assert_eq!(sections[0].key, "");
            assert_eq!(sections[0].fields.len(), usize::from(loose));
            let feature = feature(&state);
            assert_eq!(feature.group, "");
            let mut fold = FeatureFold::default();
            fold.enter(&feature, &feature.switch(&state, &reads, &key));
            assert!(!fold.folded);
            assert!(fold.press(&feature, &mut state, &reads, &key, true));
            assert_eq!(
                held(&state, &key),
                [
                    ("/feature/a".into(), EditAction::Set(json!("recommended"))),
                    ("/other/b".into(), EditAction::Set(json!(true)))
                ]
            );
            assert!(fold.press(&feature, &mut state, &reads, &key, false));
            assert!(!fold.folded);
            assert!(held(&state, &key).is_empty());
        }
    }

    /// Turning a feature on replaces the draft whole: an Add form watching
    /// a setting it changes ends, and one watching another stays open.
    #[test]
    fn turning_a_feature_on_ends_add_forms_on_the_settings_it_changes() {
        let (mut state, reads, key) =
            test_data::project(properties(), json!({}), json!({}), json!({}), json!({}));
        let feature = feature(&state);
        let watched = state.add_sheets.open(key.clone(), vec!["/feature".into()]);
        let unrelated = state
            .add_sheets
            .open(key.clone(), vec!["/unrelated".into()]);
        assert!(feature.turn(&mut state, &reads, &key, true));
        assert!(state.add_sheets.stale(watched));
        assert!(!state.add_sheets.stale(unrelated));
    }

    #[test]
    fn key_rows_distinguish_initial_loading_missing_failure_and_read_only() {
        use crate::wire::connectors::decode_list;

        let mut keys = CredentialKeys::default();
        let known = json!({"vault_ref":"oauth:anthropic:copy"});
        let missing = json!({"vault_ref":"absent"});
        let invalid = json!({"vault_ref": 2});
        let available = |text| KeyLine::Key {
            text: Some(text),
            warning: None,
            can_pick: true,
        };
        assert_eq!(keys.line(None), available(words::NO_KEY));
        assert_eq!(keys.line(Some(&Value::Null)), available(words::NO_KEY));
        assert_eq!(keys.line(Some(&known)), available(words::KEY_LOADING));
        assert!(keys.choices().is_none());
        assert_eq!(
            keys.line(Some(&invalid)),
            KeyLine::ReadOnly {
                value: &invalid,
                notice: words::NOT_HERE_YET
            }
        );
        keys.receive(decode_list(include_bytes!(
            "../../../../../fixtures/connectors-v1/phone-access-off.json"
        )));
        assert_eq!(
            keys.line(Some(&known)),
            KeyLine::Key {
                text: None,
                warning: Some(words::VAULT_FAILED),
                can_pick: false
            }
        );
        assert!(keys.choices().is_none());
        keys.receive(decode_list(include_bytes!(
            "../../../../../fixtures/connectors-v1/inventory.json"
        )));
        assert_eq!(keys.line(Some(&known)), available("Claude"));
        assert_eq!(keys.line(Some(&missing)), available(words::KEY_UNLISTED));
        assert_eq!(
            keys.choices()
                .unwrap()
                .rows
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["apikey:openai", "opaque:id-is-not-kind"]
        );
        keys.receive(Err("the read failed"));
        assert_eq!(
            keys.line(Some(&known)),
            KeyLine::Key {
                text: Some("Claude"),
                warning: Some(words::VAULT_FAILED),
                can_pick: true
            }
        );
        assert_eq!(
            keys.line(Some(&missing)),
            KeyLine::Key {
                text: Some(words::KEY_UNLISTED),
                warning: Some(words::VAULT_FAILED),
                can_pick: true
            }
        );
        keys.receive(decode_list(include_bytes!(
            "../../../../../fixtures/connectors-v1/empty.json"
        )));
        assert_eq!(keys.line(Some(&known)), available(words::KEY_UNLISTED));
        assert_eq!(
            keys.choices(),
            Some(KeyChoices {
                rows: vec![],
                empty: Some(words::NO_API_KEYS)
            })
        );
    }

    #[test]
    fn key_picker_keeps_same_name_order_and_stages_the_chosen_id_at_the_level() {
        let (mut state, _, key) = test_data::project(
            json!({
                "key":{"type":"object", "x-ck-kind":"credential_ref"}
            }),
            json!({}),
            json!({}),
            json!({}),
            json!({}),
        );
        state
            .credential_keys
            .receive(crate::wire::connectors::decode_list(
                br#"{"rows":[
             {"id":"second-by-id","kind":"api_key","name":"Same",
              "incarnation":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","status":{"state":"ok"},
              "setup":[{"step":"key","state":"done","where":"computer"}],"permissions":[]},
             {"id":"first-by-id","kind":"api_key","name":"Same",
              "incarnation":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","status":{"state":"ok"},
              "setup":[{"step":"key","state":"done","where":"computer"}],"permissions":[]},
             {"id":"account","kind":"account","name":"Account",
              "incarnation":"cccccccccccccccccccccccccccccccc","status":{"state":"ok"},
              "setup":[{"step":"sign_in","state":"done","where":"computer"}],"permissions":[]}
        ]}"#,
            ));
        let keys = &state.credential_keys;
        let choices = keys.choices().unwrap();
        assert_eq!(
            choices
                .rows
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["second-by-id", "first-by-id"]
        );
        assert!(keys.choice("account").is_none());
        let set = keys.choice(&choices.rows[1].id).unwrap();
        let mut forms = state.draft_forms(&key).unwrap();
        assert!(forms.stage("/key", set));
        let plan = plan_request(forms.draft().held(), Default::default());
        assert_eq!(
            plan["edits"],
            json!([{
                "module_id":"demo", "layer":"project", "project_id":"test-project",
                "path":"/key", "set":{"vault_ref":"first-by-id"}
            }])
        );
    }
}
