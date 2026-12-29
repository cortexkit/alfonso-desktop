//! An Alfonso's model, effort and service tier on the runner that hosts it:
//! what it uses now (Prefrontal's `agent.details`, [`super::details`]), what
//! it may choose from (routing's `route.head_choices`), and changing it
//! (Prefrontal's `runner_head.set_model`).
//!
//! Only an Alfonso whose session a runner hosts, as Thalamus's runners do, has
//! a selection here; one in this computer's own OpenCode has none, and the app
//! offers it no choice. The runner applies a change from its next run, never
//! during one.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::model_change::{ModelFrom, Moment, Target};
use super::{Op, call, call_options, call_routing, out_of_reach, request};

/// A model choice: the model, its reasoning effort and its service tier.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Selection {
    pub provider: String,
    pub model: String,
    /// The reasoning effort, such as `high`; absent where the model has none
    /// or keeps its own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// `standard`, `fast` or `ultrafast`. Prefrontal states it on what it
    /// reports and takes an absent tier on a change as `standard`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
}

impl Selection {
    /// Picks the model itself, leaving its effort and speed to the service.
    pub fn plain(provider: &str, model: &str) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            variant: None,
            service_tier: None,
        }
    }

    /// The tier this selection names, `standard` when it names none.
    pub fn tier(&self) -> &str {
        self.service_tier.as_deref().unwrap_or(STANDARD)
    }

    /// Whether `other` runs the same way: a tier it doesn't name is the
    /// usual one.
    pub fn same_as(&self, other: &Self) -> bool {
        self.provider == other.provider
            && self.model == other.model
            && self.variant == other.variant
            && self.tier() == other.tier()
    }
}

/// The usual service tier, which a selection naming none runs at.
pub const STANDARD: &str = "standard";

/// The selection Prefrontal reports in an `agent.details` reply, and the runner
/// that applies it: `runnerModule` and `runnerHeadModel`. `None` for an
/// Alfonso no runner hosts, and for a reply that states either badly.
pub fn current(reply: &Value) -> Option<(String, Selection)> {
    let runner = reply.get("runnerModule")?.as_str()?.to_string();
    let selection = serde_json::from_value(reply.get("runnerHeadModel")?.clone()).ok()?;
    Some((runner, selection))
}

/// One model a runner's Alfonso may choose, with the efforts and tiers it may
/// run at.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Choice {
    pub provider: String,
    pub model: String,
    /// Weakest first (see [`choices`]); empty when the model has no efforts
    /// to pick.
    #[serde(default)]
    pub variants: Vec<String>,
    /// The effort that routing would start the model on: the one its quality
    /// was measured at, or else its vendor's default. It isn't what the model
    /// does when none is sent, which can be a lower one.
    #[serde(default)]
    pub default_variant: Option<String>,
    /// Always holds `standard`, and the faster tiers an account can run the
    /// model at through this runner, slowest first (see [`choices`]).
    pub service_tiers: Vec<String>,
    /// Routing runs an agent on this model only when the person picks it by
    /// hand, never on its own.
    #[serde(default)]
    pub pin_only: bool,
    /// How using the model is paid for. A routing without the mark reads as
    /// unknown.
    #[serde(default)]
    pub billing: Billing,
}

/// A model a setting can store as `provider/model`. Only the first slash
/// separates the pair. Later slashes and colons can be part of the id.
pub fn usable(provider: &str, model: &str) -> bool {
    let clean =
        |text: &str| !text.is_empty() && !text.chars().any(|c| c.is_whitespace() || c.is_control());
    clean(provider) && clean(model) && !provider.contains('/')
}

/// How a model's use is paid for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Billing {
    /// Covered by a subscription the account holds.
    Subscription,
    /// Charged for each token, from the account's balance.
    PayPerToken,
    /// Routing explicitly reports no charge, independently of any estimate.
    Free,
    /// Not said, or a value this app doesn't know.
    #[default]
    Unknown,
}

impl<'de> Deserialize<'de> for Billing {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "subscription" => Billing::Subscription,
            // Routing's 0.7.1 contract spells it `per_token`; the routing
            // running before it, `pay_per_token`.
            "per_token" | "pay_per_token" => Billing::PayPerToken,
            "free" => Billing::Free,
            _ => Billing::Unknown,
        })
    }
}

/// Why routing couldn't offer a model in an otherwise successful reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmptyReason {
    ListPending,
    NoLoginFits,
    SwitchedOff,
    /// The vault keeps these groups of keys from routing, which therefore
    /// can't tell whether one of them would fit. The groups have the vault's
    /// names, as routing sent them, also those this app doesn't know.
    KeysWithheld(Vec<String>),
}

impl EmptyReason {
    /// What an empty list means while a program may still be starting. Before
    /// Routing 0.1.1, an answer from before installation could say no sign-in
    /// fits even when one did. A newer Routing can say that for certain.
    pub fn for_program(reason: Option<Self>, just_ready: bool, routing: Option<&str>) -> Self {
        match reason {
            None if just_ready => Self::ListPending,
            Some(Self::NoLoginFits) if just_ready && !Self::definite_no_login_fits(routing) => {
                Self::ListPending
            }
            reason => reason.unwrap_or(Self::NoLoginFits),
        }
    }

    pub fn definite_no_login_fits(routing: Option<&str>) -> bool {
        routing
            .and_then(|version| semver::Version::parse(version).ok())
            .is_some_and(|version| version >= semver::Version::new(0, 1, 1))
    }

    /// `empty` of a reply. None for a reason this app doesn't know.
    fn read(empty: &Value) -> Option<Self> {
        Some(match empty.get("reason")?.as_str()? {
            "list_pending" => Self::ListPending,
            "no_login_fits" => Self::NoLoginFits,
            "switched_off" => Self::SwitchedOff,
            "keys_withheld" => Self::KeysWithheld(
                empty
                    .get("categories")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|group| Some(group.as_str()?.to_owned()))
                    .collect(),
            ),
            _ => return None,
        })
    }
}

/// What an agent on `runner_module` may choose from, as routing lists it:
/// only models an account reachable through that runner can serve and its
/// policy lets the person's agents use. [`choices`] sorts them by provider
/// then model, whatever order routing sent them in.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Choices {
    /// The model catalog the list was read from, as routing names it: a
    /// string under routing's 0.7.1 contract.
    pub catalog_version: String,
    pub runner_module: String,
    pub models: Vec<Choice>,
    /// Older routing versions, and answers that don't know why, omit this.
    #[serde(default, rename = "empty", deserialize_with = "decode_empty_reason")]
    pub empty_reason: Option<EmptyReason>,
}

impl Choices {
    /// Supplies routing’s recommendation to a new form that has no effort of
    /// its own. A recommendation by itself doesn’t mean the program offers it.
    pub fn with_recommended_effort(&self, mut selection: Selection) -> Selection {
        if selection.variant.is_none()
            && let Some(choice) = self.models.iter().find(|choice| {
                choice.provider == selection.provider && choice.model == selection.model
            })
        {
            selection.variant = choice
                .default_variant
                .as_ref()
                .filter(|variant| choice.variants.contains(variant))
                .cloned();
        }
        selection
    }
}

impl Choices {
    /// Whether routing offers no model because no sign-in fits the program.
    pub fn lacks_a_sign_in(&self) -> bool {
        self.models.is_empty() && matches!(self.empty_reason, None | Some(EmptyReason::NoLoginFits))
    }

    /// The groups of keys the vault keeps from routing, where that is why the
    /// list is empty.
    pub fn withheld(&self) -> Option<&[String]> {
        match &self.empty_reason {
            Some(EmptyReason::KeysWithheld(groups)) if self.models.is_empty() => Some(groups),
            _ => None,
        }
    }

    /// The answer for a program that was installed only just now
    /// ([`super::harness_programs::Programs::just_ready`]).
    pub fn of_a_new_program(mut self, routing: Option<&str>) -> Self {
        if self.models.is_empty() {
            self.empty_reason = Some(EmptyReason::for_program(self.empty_reason, true, routing));
        }
        self
    }
}

fn decode_empty_reason<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Option<EmptyReason>, D::Error> {
    Ok(EmptyReason::read(&Value::deserialize(decoder)?))
}

/// The lists routing last sent, by runner and harness, kept while the app
/// runs. The model dialog opens on the one it knows at once and reads again
/// behind it, since routing's list seldom changes between two openings.
#[derive(Default)]
pub struct KnownChoices(std::collections::HashMap<(String, Option<String>), Choices>);

impl KnownChoices {
    pub fn get(&self, runner: &str, harness: Option<&str>) -> Option<&Choices> {
        self.0
            .get(&(runner.to_string(), harness.map(str::to_string)))
    }

    pub fn remember(&mut self, runner: &str, harness: Option<&str>, choices: Choices) {
        self.0
            .insert((runner.to_string(), harness.map(str::to_string)), choices);
    }
}

/// The efforts the app knows, weakest first.
const EFFORTS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];
/// The service tiers the app knows, slowest first.
const TIERS: &[&str] = &["standard", "fast", "ultrafast"];

/// Sorts `names` by their place in `known`, with any name not there after
/// those, by name.
fn rank(names: &mut [String], known: &[&str]) {
    names.sort_by(|a, b| {
        let place = |name: &String| known.iter().position(|k| k == name).unwrap_or(known.len());
        (place(a), a).cmp(&(place(b), b))
    });
}

/// A `route.head_choices` success body. Routing sorts every list by its
/// bytes, which is no order to show, so the models come out by provider then
/// model, each model's efforts weakest first and its tiers slowest first.
pub fn choices(body: &[u8]) -> Result<Choices, String> {
    let mut choices: Choices = super::decode(body)
        .map_err(|error| format!("a model list this app cannot read: {error}"))?;
    if !choices.models.is_empty() {
        choices.empty_reason = None;
    }
    choices
        .models
        .sort_by(|a, b| (&a.provider, &a.model).cmp(&(&b.provider, &b.model)));
    for model in &mut choices.models {
        rank(&mut model.variants, EFFORTS);
        rank(&mut model.service_tiers, TIERS);
    }
    Ok(choices)
}

/// Reads what an Alfonso's harness on `runner_module` may choose from.
/// Without a reported harness, routing lists everything the runner can run.
pub async fn read_choices(
    consumer: &SubcConsumer,
    runner_module: &str,
    harness: Option<&str>,
) -> Result<Choices, String> {
    read_choices_using(runner_module, harness, |params| async move {
        call_routing(consumer, Op::RoutingHeadChoices, &params, call_options()).await
    })
    .await
}

fn choices_params(runner_module: &str, harness: Option<&str>) -> Value {
    let mut params = serde_json::json!({ "runner_module": runner_module });
    // A runner can host harnesses with different model support; asking only
    // for the runner would offer models this Alfonso cannot use.
    if let Some(harness) = harness {
        params["harness"] = harness.into();
    }
    params
}

/// Reads the choices through a supplied sender. A runner can host sessions
/// of several harnesses (the program an agent runs in, such as OpenCode);
/// the choices are asked for the session's own harness first, and for the
/// runner as a whole when routing answers that the runner has no such
/// harness.
pub async fn read_choices_using<F, Fut>(
    runner_module: &str,
    harness: Option<&str>,
    call: F,
) -> Result<Choices, String>
where
    F: FnMut(Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    read_choices_typed_using(runner_module, harness, call)
        .await
        .map_err(|why| match why {
            ChoicesError::Refused(refusal) => refusal.message,
            ChoicesError::Unreached(error) => out_of_reach("Routing", &error),
            ChoicesError::Unreadable(words) => words,
        })
}

/// Why routing gave no list of choices, told apart before any of it turns
/// into words, so a caller can choose its own words for each case without
/// matching text.
#[derive(Debug)]
pub enum ChoicesError {
    /// Routing was not asked or did not answer: no module provides it, it
    /// can't be reached, or the call ran out of time. The client's error, for
    /// [`out_of_reach`].
    Unreached(CallError),
    /// Routing answered with a refusal. Its message is written for the log,
    /// not for the person.
    Refused(subc_protocol::ErrorBody),
    /// Routing answered with a body this app can't read, as when a field the
    /// contract requires is missing. The decoder's words, for the log.
    Unreadable(String),
}

/// [`read_choices`], with the failure kept as a [`ChoicesError`].
pub async fn read_choices_typed(
    consumer: &SubcConsumer,
    runner_module: &str,
    harness: Option<&str>,
) -> Result<Choices, ChoicesError> {
    read_choices_typed_using(runner_module, harness, |params| async move {
        call_routing(consumer, Op::RoutingHeadChoices, &params, call_options()).await
    })
    .await
}

/// [`read_choices_using`], with the failure kept as a [`ChoicesError`].
pub async fn read_choices_typed_using<F, Fut>(
    runner_module: &str,
    harness: Option<&str>,
    mut call: F,
) -> Result<Choices, ChoicesError>
where
    F: FnMut(Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    let reply = call(choices_params(runner_module, harness)).await;
    // Prefrontal and routing can disagree about which harness a runner hosts
    // while their declarations change. Keep the picker usable with one
    // runner-wide read, but don't hide other refusals or retry a
    // failed fallback.
    let reply = match reply {
        Err(CallError::Module(refusal))
            if harness.is_some()
                && refusal.code == "no_route"
                && refusal.detail.as_ref().and_then(|d| d.get("reason"))
                    == Some(&Value::from("harness_unavailable")) =>
        {
            call(choices_params(runner_module, None)).await
        }
        other => other,
    };
    match reply {
        Ok(bytes) => choices(&bytes).map_err(ChoicesError::Unreadable),
        Err(CallError::Module(refusal)) => Err(ChoicesError::Refused(refusal)),
        Err(error) => Err(ChoicesError::Unreached(error)),
    }
}

/// What Prefrontal did with a change: the selection the agent's runner holds
/// now, whether it differs from the one before, and, when it does, how the
/// change reaches the agent's runs.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Changed {
    /// Older replies can update the picker without identifying the Fonso.
    /// They cannot release a message waiting in that Fonso's outbox.
    pub agent_id: Option<String>,
    pub model: Selection,
    pub changed: bool,
    /// None when nothing changed.
    #[serde(default)]
    pub refresh: Option<Refresh>,
    /// What the service accepted, which may be later than requested.
    #[serde(default)]
    pub model_from: Option<ModelFrom>,
}

/// How a change reaches the agent's runs: Prefrontal rebuilds the tools and
/// instructions the agent's runner holds, one generation at a time.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Refresh {
    /// The rebuild's number, counting from 1 for this agent.
    pub generation: u64,
    /// Whether Prefrontal took the rebuild, in Prefrontal's word, such as
    /// `accepted`.
    pub outcome: String,
    /// When the rebuild may apply, in Prefrontal's word, such as `immediately`.
    pub policy: String,
    /// The change takes effect from the agent's next run, not the one
    /// running now.
    pub applies_from_next_run: bool,
}

/// A `runner_head.set_model` success body.
pub fn changed(body: &[u8]) -> Result<Changed, String> {
    super::decode(body).map_err(|error| format!("an answer this app cannot read: {error}"))
}

/// Why a change didn't go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// This Alfonso's runner can't change its model at all yet. The app stops
    /// offering the choice for it.
    Unsupported(String),
    /// The runner or Prefrontal turned this choice down, with Prefrontal's
    /// message, which it writes for the person to read. The Alfonso keeps its
    /// selection.
    Declined(String),
    Move(super::change_move::Refusal),
    /// Prefrontal gave no answer, so the change may or may not have gone
    /// through; the Alfonso's details say which once read again.
    Unknown(String),
}

/// The refusal codes that say an Alfonso's runner can't change its model yet:
/// it doesn't offer choosing one, or can't take a change mid-session.
const UNSUPPORTED: &[&str] = &[
    "runner_head_head_selection_unadvertised",
    "runner_head_session_change_unadvertised",
    "runner_head_not_runner_head",
];

/// Prefrontal's refusal of a change, as [`Refused`].
pub fn refused(error: &CallError) -> Refused {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("prefrontal", Op::CoreRunnerHeadSetModel.name(), refusal);
            if UNSUPPORTED.contains(&refusal.code.as_str()) {
                Refused::Unsupported("This Fonso’s runner can’t change its model.".into())
            } else if let Some(refusal) = super::change_move::Refusal::from_error(error) {
                Refused::Move(refusal)
            } else {
                Refused::Declined(
                    super::refusal_words(
                        refusal.detail.as_ref(),
                        "The model was not changed: this computer refused.",
                    )
                    .into(),
                )
            }
        }
        error if super::maybe_sent(error) => Refused::Unknown(out_of_reach("prefrontal", error)),
        other => Refused::Declined(out_of_reach("prefrontal", other)),
    }
}

/// Asks Prefrontal to give `agent` the selection `to`, applied from its
/// next run.
pub async fn set(consumer: &SubcConsumer, agent: &str, to: &Selection) -> Result<Changed, Refused> {
    set_using(agent, to, |op, params| async move {
        let (target, identity, body) = request(op, &params);
        call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// Sends the model change through a supplied sender and reads its answer.
pub async fn set_using<F, Fut>(agent: &str, to: &Selection, send: F) -> Result<Changed, Refused>
where
    F: FnOnce(Op, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    set_at_using(agent, to, &Moment::Unspecified, send).await
}

/// Send exactly one selection, optionally naming when it takes effect.
pub async fn set_at_using<F, Fut>(
    agent: &str,
    to: &Selection,
    moment: &Moment,
    send: F,
) -> Result<Changed, Refused>
where
    F: FnOnce(Op, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    let (op, params) = Target::Fonso(agent).write(to, moment);
    match send(op, params).await {
        Ok(bytes) => changed(&bytes).map_err(Refused::Declined),
        Err(error) => Err(refused(&error)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recommended_effort_uses_only_the_offers_of_the_selected_model() {
        let selected = super::Selection::plain("zai", "glm-5.3");
        for (fields, expected) in [
            (
                r#""variants":["low","high"],"default_variant":"high""#,
                Some("high"),
            ),
            (r#""variants":["low","high"]"#, None),
            (r#""variants":["low"],"default_variant":"high""#, None),
        ] {
            let body = format!(
                r#"{{"result":{{"catalog_version":"1","runner_module":"broca","models":[
                {{"provider":"zai","model":"glm-5.3","service_tiers":["standard"],{fields}}},
                {{"provider":"other","model":"glm-5.3","service_tiers":["standard"],"variants":["low"],"default_variant":"low"}}
            ]}}}}"#
            );
            let choices = super::choices(body.as_bytes()).unwrap();
            let got = choices.with_recommended_effort(selected.clone());
            assert_eq!(got.variant.as_deref(), expected);
            assert_eq!(got.service_tier, None);
            assert_eq!(
                serde_json::to_value(got)
                    .unwrap()
                    .get("variant")
                    .and_then(serde_json::Value::as_str),
                expected
            );
            let unknown = super::Selection::plain("unknown", "glm-5.3");
            assert_eq!(choices.with_recommended_effort(unknown.clone()), unknown);
            let explicit = super::Selection {
                variant: Some("low".into()),
                ..selected.clone()
            };
            assert_eq!(choices.with_recommended_effort(explicit.clone()), explicit);
        }
    }

    use super::*;

    /// A sample of Prefrontal's set_model handler: its request, and its reply
    /// wrapped as the live route sends it.
    fn sample(name: &str) -> (Value, Value) {
        let path = format!(
            "{}/../../fixtures/runner-head-set-model-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let pair: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        (pair["request"].clone(), pair["reply"].clone())
    }

    fn wrapped(reply: &Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "result": reply })).unwrap()
    }

    fn routing_pair(name: &str) -> Value {
        let path = format!(
            "{}/../../fixtures/route-head-choices-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    fn routing_reply(pair: &Value) -> Result<Vec<u8>, CallError> {
        if let Some(refusal) = pair.get("refusal") {
            Err(CallError::Module(
                serde_json::from_value(refusal.clone()).unwrap(),
            ))
        } else {
            Ok(serde_json::to_vec(&pair["reply"]).unwrap())
        }
    }

    #[tokio::test]
    async fn empty_head_choices_replay() {
        let pairs: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/route-head-choices-empty-v1/empty.json"
        ))
        .unwrap();
        for (name, reason) in [
            ("list-pending", Some(EmptyReason::ListPending)),
            ("no-login-fits", Some(EmptyReason::NoLoginFits)),
            ("switched-off", Some(EmptyReason::SwitchedOff)),
            ("unknown-runner", None),
        ] {
            let pair = &pairs[name];
            let request = &pair["request"];
            assert_eq!(request["method"], Op::RoutingHeadChoices.name());
            let runner = request["params"]["runner_module"].as_str().unwrap();
            let listed = read_choices_using(runner, None, |params| {
                assert_eq!(params, request["params"]);
                std::future::ready(routing_reply(pair))
            })
            .await
            .unwrap();
            assert_eq!(listed.runner_module, runner);
            assert_eq!(listed.catalog_version, "41");
            assert!(listed.models.is_empty());
            assert_eq!(listed.empty_reason, reason, "{name}");
            assert_eq!(
                super::super::harness_switch::choices_reply(routing_reply(pair)).unwrap(),
                listed
            );
            // Of a program that was just installed, "no sign-in fits" says
            // nothing yet. The person's own settings do.
            let switched_off = listed.empty_reason == Some(EmptyReason::SwitchedOff);
            let expected = match switched_off {
                true => EmptyReason::SwitchedOff,
                false => EmptyReason::ListPending,
            };
            let new = listed.clone().of_a_new_program(Some("0.1.0"));
            assert_eq!(new.empty_reason, Some(expected.clone()), "{name}");
            let expected = if name == "no-login-fits" {
                EmptyReason::NoLoginFits
            } else {
                expected
            };
            assert_eq!(
                listed.of_a_new_program(Some("0.1.1")).empty_reason,
                Some(expected),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn withheld_keys_name_their_groups_and_are_no_missing_sign_in() {
        let pairs: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/route-keys-withheld-v1-pretag/withheld.json"
        ))
        .unwrap();
        let pair = &pairs["head-choices"];
        let request = &pair["request"];
        assert_eq!(request["method"], Op::RoutingHeadChoices.name());
        let listed = read_choices_using("thalamus-like", Some("claude-code"), |params| {
            assert_eq!(params, request["params"]);
            std::future::ready(routing_reply(pair))
        })
        .await
        .unwrap();
        let withheld = Some(EmptyReason::KeysWithheld(vec!["llm-gateway".into()]));
        assert_eq!(listed.empty_reason, withheld);
        assert_eq!(listed.withheld(), Some(&["llm-gateway".to_owned()][..]));
        assert_eq!(
            super::super::harness_switch::choices_reply(routing_reply(pair)).unwrap(),
            listed
        );
        assert!(!listed.lacks_a_sign_in());
        // A program that was just installed changes nothing about the
        // permission, so the list isn't one that is still to come.
        assert_eq!(listed.of_a_new_program(None).empty_reason, withheld);

        // The other recorded answer is a refusal of a run, not a list.
        let refused = &pairs["account-for"];
        assert_eq!(refused["reply"]["detail"]["cause"], "keys_withheld");
        assert_eq!(refused["request"]["method"], "route.account_for");
    }

    #[test]
    fn withheld_groups_are_kept_as_they_came() {
        let read = |empty: Value| {
            let result = serde_json::json!({
                "runner_module": "example-picker", "catalog_version": "41", "models": [],
                "empty": empty
            });
            choices(&serde_json::to_vec(&serde_json::json!({ "result": result })).unwrap())
                .unwrap()
                .empty_reason
        };
        let withheld = |groups: &[&str]| {
            Some(EmptyReason::KeysWithheld(
                groups.iter().map(|&group| group.to_owned()).collect(),
            ))
        };
        for (categories, groups) in [
            (
                serde_json::json!(["media-provider", "a-future-group", "llm-provider"]),
                &["media-provider", "a-future-group", "llm-provider"][..],
            ),
            (serde_json::json!(["llm-gateway", 5]), &["llm-gateway"][..]),
            (serde_json::json!([]), &[][..]),
            (Value::Null, &[][..]),
        ] {
            let empty = serde_json::json!({"reason": "keys_withheld", "categories": categories});
            assert_eq!(read(empty), withheld(groups));
        }
        assert_eq!(
            read(serde_json::json!({"reason": "keys_withheld"})),
            withheld(&[])
        );
    }

    #[test]
    fn empty_head_choices_ignores_unknown_reasons_and_reasons_beside_models() {
        let read = |result| {
            choices(&serde_json::to_vec(&serde_json::json!({"result": result})).unwrap()).unwrap()
        };
        let mut result = serde_json::json!({
            "runner_module": "example-picker", "catalog_version": "41", "models": [],
            "empty": {"reason": "a_future_reason"}
        });
        assert_eq!(read(result.clone()).empty_reason, None);
        result["empty"]["reason"] = "list_pending".into();
        result["models"] = serde_json::json!([
            {"provider": "example", "model": "model", "service_tiers": ["standard"]}
        ]);
        let listed = read(result);
        assert_eq!(listed.models.len(), 1);
        assert_eq!(listed.empty_reason, None);
    }

    #[test]
    fn details_report_the_runner_harness() {
        let (_, reply) = sample("details-runner-head");
        // The tagged handler reply omits the transport envelope; decode it
        // in the wrapped form agent.details sends live.
        let (details, _) = super::super::details::details(&wrapped(&reply)).unwrap();
        assert_eq!(details.runner_harness.as_deref(), Some("opencode2"));
        assert_eq!(details.head.as_ref().unwrap().0, "thalamus-harness");
        let mut older = reply;
        older.as_object_mut().unwrap().remove("runnerHarness");
        let (details, _) = super::super::details::details(&wrapped(&older)).unwrap();
        assert_eq!(details.runner_harness, None);
        assert!(details.head.is_some());
        let (_, plugin) = sample("details-plugin-head");
        let (details, _) = super::super::details::details(&wrapped(&plugin)).unwrap();
        assert_eq!(details.runner_harness, None);
        assert!(details.head.is_none());
    }

    #[test]
    fn details_keep_the_applied_selection_and_pending_plan_state() {
        let (_, model) = sample("details-pending-model");
        let (model, _) = super::super::details::details(&wrapped(&model)).unwrap();
        assert_eq!(model.pending_plan_changes, Some(0));
        assert_eq!(model.pending_plan_changes_since, None);
        assert_eq!(model.applied_head_model, None);

        let (_, non_model) = sample("details-pending-non-model");
        let (non_model, _) = super::super::details::details(&wrapped(&non_model)).unwrap();
        assert_eq!(non_model.pending_plan_changes, Some(1));
        assert_eq!(non_model.pending_plan_changes_since, Some(3));
        assert_eq!(non_model.applied_head_model.unwrap().tier(), "fast");
    }

    #[tokio::test]
    async fn head_choices_requests_include_only_known_harnesses() {
        for harness in [Some("claude-code"), Some("opencode2"), Some("pi"), None] {
            let mut sent = Vec::new();
            read_choices_using("harness-runner", harness, |params| {
                sent.push(params);
                std::future::ready(routing_reply(&routing_pair("harness-runner-wide")))
            })
            .await
            .unwrap();
            let expected = match harness {
                Some(harness) => serde_json::json!({
                    "runner_module": "harness-runner", "harness": harness
                }),
                None => serde_json::json!({ "runner_module": "harness-runner" }),
            };
            assert_eq!(sent, [expected]);
        }
    }

    #[tokio::test]
    async fn harness_narrowed_replay_lists_only_anthropic() {
        let narrowed = routing_pair("harness-narrowed");
        let wide = routing_pair("harness-runner-wide");
        let mut sent = Vec::new();
        let listed = read_choices_using("harness-runner", Some("claude-code"), |params| {
            // A runner-wide request really would return both providers, not
            // the narrowed reply a test happened to supply unconditionally.
            let reply = if params == narrowed["request"]["params"] {
                routing_reply(&narrowed)
            } else {
                routing_reply(&wide)
            };
            sent.push(params);
            std::future::ready(reply)
        })
        .await
        .unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(listed.models.len(), 1);
        assert_eq!(listed.models[0].provider, "anthropic");
        assert_eq!(listed.models[0].model, "claude");
        assert_eq!(listed.models[0].billing, Billing::Subscription);
        assert_eq!(
            listed.models[0].variants,
            ["low", "medium", "high", "xhigh"]
        );
    }

    #[tokio::test]
    async fn unavailable_harness_retries_runner_wide_once() {
        let unavailable = routing_pair("harness-unavailable");
        let wide = routing_pair("harness-runner-wide");
        let mut sent = Vec::new();
        let listed = read_choices_using("harness-runner", Some("pi"), |params| {
            sent.push(params);
            std::future::ready(routing_reply(if sent.len() == 1 {
                &unavailable
            } else {
                &wide
            }))
        })
        .await
        .unwrap();
        assert_eq!(
            sent,
            [
                unavailable["request"]["params"].clone(),
                serde_json::json!({ "runner_module": "harness-runner" })
            ]
        );
        assert_eq!(
            listed
                .models
                .iter()
                .map(|model| (model.provider.as_str(), model.model.as_str()))
                .collect::<Vec<_>>(),
            [
                ("anthropic", "claude"),
                ("openai", "a-head"),
                ("openai", "pinned")
            ]
        );
        assert!(listed.models[2].pin_only);
        assert_eq!(listed.models[2].billing, Billing::Subscription);

        // A second refusal is final, and unrelated refusals must not be
        // silently broadened into a runner-wide lookup.
        for (code, reason, harness, calls) in [
            ("no_route", "harness_unavailable", Some("pi"), 2),
            ("no_route", "harness_unavailable", None, 1),
            ("no_route", "other_reason", Some("pi"), 1),
            ("invalid_params", "harness_unavailable", Some("pi"), 1),
        ] {
            let mut pair = unavailable.clone();
            pair["refusal"]["code"] = code.into();
            pair["refusal"]["detail"]["reason"] = reason.into();
            let mut count = 0;
            let result = read_choices_using("harness-runner", harness, |_| {
                count += 1;
                assert!(count <= calls, "the fallback must not loop");
                std::future::ready(routing_reply(&pair))
            })
            .await;
            assert_eq!(
                result.unwrap_err(),
                pair["refusal"]["message"].as_str().unwrap()
            );
            assert_eq!(count, calls);
        }
    }

    /// The app's request is Prefrontal's, byte for byte in meaning: the agent
    /// and the whole selection, tier included.
    #[test]
    fn a_change_sends_what_core_recorded() {
        let (request, _) = sample("changed");
        let to: Selection = serde_json::from_value(request["params"]["model"].clone()).unwrap();
        let params = serde_json::json!({ "agent_id": "agent_00000011", "model": to });
        assert_eq!(params, request["params"]);
        assert_eq!(request["method"], Op::CoreRunnerHeadSetModel.name());
    }

    #[test]
    fn a_change_and_a_repeat_read_as_core_answers_them() {
        let (_, reply) = sample("changed");
        let done = changed(&wrapped(&reply)).unwrap();
        assert!(done.changed);
        assert_eq!(done.model.tier(), "fast");
        assert_eq!(done.model.variant.as_deref(), Some("medium"));
        let refresh = done.refresh.expect("a change says how it reaches the runs");
        assert!(refresh.applies_from_next_run);
        assert_eq!(
            (refresh.generation, refresh.outcome.as_str()),
            (1, "accepted")
        );
        let (_, reply) = sample("unchanged");
        let same = changed(&wrapped(&reply)).unwrap();
        assert!(!same.changed && same.refresh.is_none());
    }

    /// A runner that can't change models yet is told apart from one that
    /// turns a choice down; the two refusals use different app-chosen words.
    #[test]
    fn refusals_say_whether_the_runner_can_change_models_at_all() {
        let refusal = |name: &str| {
            let (_, reply) = sample(name);
            refused(&CallError::Module(serde_json::from_value(reply).unwrap()))
        };
        assert!(matches!(
            refusal("refused-head-selection-unadvertised"),
            Refused::Unsupported(words) if words == "This Fonso’s runner can’t change its model."
        ));
        assert!(matches!(
            refusal("refused-session-change-unadvertised"),
            Refused::Unsupported(_)
        ));
        assert!(matches!(
            refusal("refused-not-runner-head"),
            Refused::Unsupported(_)
        ));
        assert!(matches!(
            refusal("refused-unsupported-tier"),
            Refused::Declined(words) if words == "The model was not changed: this computer refused."
        ));
        assert!(matches!(
            refusal("refused-unsupported-model"),
            Refused::Declined(_)
        ));
    }

    /// A runner's Alfonso reports its runner and selection; one in this
    /// computer's own OpenCode reports neither.
    #[test]
    fn details_name_the_runner_and_its_selection() {
        let (_, reply) = sample("details-runner-head");
        let (runner, selection) = current(&reply).unwrap();
        assert_eq!(runner, "thalamus-harness");
        assert_eq!(selection.tier(), "fast");
        let (_, reply) = sample("details-plugin-head");
        assert_eq!(current(&reply), None);
    }

    #[test]
    fn choices_list_each_models_efforts_and_tiers() {
        let pair = |name: &str| -> Value {
            let path = format!(
                "{}/../../fixtures/route-head-choices-v1/{name}.json",
                env!("CARGO_MANIFEST_DIR")
            );
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
        };
        let read = |name: &str| choices(&serde_json::to_vec(&pair(name)["reply"]).unwrap());
        let with = read("with-tiers").unwrap();
        assert_eq!(with.runner_module, "thalamus-harness");
        assert_eq!(with.models[0].default_variant.as_deref(), Some("high"));
        // Routing sends both lists by their bytes; they come out in order.
        assert_eq!(with.models[0].service_tiers, ["standard", "fast"]);
        assert_eq!(with.models[0].variants, ["low", "medium", "high", "xhigh"]);
        let without = read("without-tiers").unwrap();
        assert!(
            without
                .models
                .iter()
                .all(|m| m.service_tiers == ["standard"])
        );
        // A model a person may only pin has no default effort to invent.
        let pinned = read("pin-only").unwrap();
        assert!(pinned.models.iter().any(|m| m.default_variant.is_none()));
        // Routing marks how each is paid for, and which it runs only when
        // picked by hand.
        assert!(
            with.models
                .iter()
                .any(|m| !m.pin_only && m.billing == Billing::Subscription)
        );
        let paid = read("pin-only-pay-per-token").unwrap();
        assert_eq!(paid.models[0].billing, Billing::PayPerToken);
        assert!(paid.models[0].pin_only);
        // A runner routing doesn't know, or one that can't start sessions,
        // has nothing to choose from: an answer, not a failure.
        for name in ["unknown-runner", "non-starting-runner"] {
            assert!(read(name).unwrap().models.is_empty(), "{name}");
        }
        // An effort or tier the app doesn't know goes after those it does.
        let mut unknown = vec!["turbo".to_string(), "fast".into(), "standard".into()];
        rank(&mut unknown, TIERS);
        assert_eq!(unknown, ["standard", "fast", "turbo"]);
        let other: Choice = serde_json::from_value(serde_json::json!({
            "provider": "p", "model": "m", "service_tiers": ["standard"], "billing": "credits"
        }))
        .unwrap();
        assert_eq!(other.billing, Billing::Unknown);
        let per_token: Choice = serde_json::from_value(serde_json::json!({
            "provider": "p", "model": "m", "service_tiers": ["standard"], "billing": "per_token"
        }))
        .unwrap();
        assert_eq!(
            per_token.billing,
            Billing::PayPerToken,
            "routing 0.7.1's spelling"
        );
        // The list comes out by provider then model, whatever routing's order.
        let mut reversed = pair("with-tiers")["reply"].clone();
        let models = reversed.pointer_mut("/result/models").unwrap();
        models.as_array_mut().unwrap().reverse();
        let sorted = choices(&serde_json::to_vec(&reversed).unwrap()).unwrap();
        assert_eq!(sorted.models, with.models);
        assert!(
            sorted
                .models
                .windows(2)
                .all(|w| (&w[0].provider, &w[0].model) <= (&w[1].provider, &w[1].model))
        );
        assert_eq!(
            pair("with-tiers")["request"]["method"],
            Op::RoutingHeadChoices.name()
        );
    }
}
