//! What the model dialog shows and what changing its picks sends. The dialog
//! is about one Alfonso (one of the person's agents) whose session a runner
//! hosts: the runner applies the selection from that Alfonso's next run, never
//! during one.
//!
//! The same picker chooses a model for a form that starts or makes a chat
//! ([`Picker::for_form`]). Nothing is in use there yet, and a pick only goes
//! into the form. And it changes the model of a quick session that runs
//! ([`Picker::for_session`]), whose computer takes the pick.

pub use alfonso_wire::model_options::Options;
use std::collections::{BTreeSet, HashMap};

use crate::gate::Operation;
use crate::model::{Model, Source};
use crate::panes::chat_speed::Model as Counted;
use crate::panes::details_dialog::harness::Offered;
use crate::panes::model_gone::Gone;
use crate::wire::details::AgentDetails;
use crate::wire::head_model::{self, Billing, Changed, Choice, Choices, Refused, Selection};
use crate::wire::model_names::{self, Names};
use crate::wire::transcript::{FallbackRound, NextModel};

/// The width the model dialog asks for before the window limits it.
pub const WIDTH: f32 = 720.;
/// Explains when a change takes effect.
pub const SUBTITLE: &str = "Changes take effect on the next run.";
/// The title over the picker of a form that starts or makes a chat.
pub const CHOOSE_TITLE: &str = "Choose a model";
/// The title and the main button where the pick joins a task's own order.
pub const ADD_TITLE: &str = "Add a model";
pub const ADD: &str = "Add model";
/// The button that puts the pick into that form.
pub const USE: &str = "Use this model";
/// The search field's prompt and spoken label.
pub const SEARCH: &str = "Search models or providers";
/// The button in the search field that empties it.
pub const CLEAR_SEARCH: &str = "Clear search";
/// What a screen reader calls the list of providers.
pub const PROVIDERS: &str = "Providers";
/// What a screen reader calls the list of models.
pub const MODELS: &str = "Models";
/// The first line of the list of providers, which shows every provider's
/// models.
pub const ALL_PROVIDERS: &str = "All providers";
/// The switch that shows models charged by the token, and the button in an
/// empty list that turns it on.
pub const SHOW_PAID: &str = "Show pay-per-token models";
/// The mark on the model in use.
pub const IN_USE: &str = "In use";
/// The button that sends the pick, and its words while it is on its way.
pub const CHANGE: &str = "Change model";
pub const CHANGING: &str = "Changing…";
/// The button that closes the dialog without changing anything.
pub const CANCEL: &str = "Cancel";
/// An empty list when the search finds models only among those charged by
/// the token, which the switch hides.
pub const ONLY_PAID_MATCH: &str = "Only pay-per-token models match";
/// An empty list when the search finds no model, and what to try instead.
pub const NO_MATCH: &str = "No models match";
pub const NO_MATCH_HINT: &str = "Try a different name or provider.";
/// Up and Down move the selected model in the list.
pub const MOVE_MODEL_HINT: &str = "Model";
/// Left and Right change the selection in a focused option row.
pub const MOVE_OPTION_HINT: &str = "Effort / level";
/// What Esc does while the search field holds words: it empties the field
/// first, and closes the dialog only once the field is empty.
pub const ESC_CLEARS_HINT: &str = "Clear search";
/// The chat model line's spoken label when the line can open this dialog.
pub const CHAT_LABEL: &str = "Change the model";
/// The chat model line's explanation, depending on whether it can open a dialog.
pub fn chat_hint(changeable: bool) -> &'static str {
    if changeable {
        "The model this Fonso’s next message uses. Click to change it."
    } else {
        "The model this Fonso’s next message uses. It can’t be changed from the app for this Fonso."
    }
}

/// The line under a quick session's message box says this of its model where
/// that can be changed.
pub const SESSION_HINT: &str = "The model for your next message. Press to change it.";
/// Stands above the buttons of the picker over a quick session.
pub const SESSION_COUNTS: &str = "Counts from your next message.";

/// The title over the model picker for the named Alfonso.
pub fn title(name: &str) -> String {
    format!("Model for {name}")
}

/// The line under [`CHOOSE_TITLE`]: the name of what runs the chat, and the
/// computer where the form names one.
pub fn choose_subtitle(harness: &str, computer: Option<&str>) -> String {
    let runner = crate::model::harness_name(harness);
    match computer {
        Some(computer) => format!("{runner} on {computer}"),
        None => runner,
    }
}

/// The line under [`ADD_TITLE`]: the task whose order the model joins, and
/// where.
pub fn add_subtitle(task: &str) -> String {
    format!("{task} \u{b7} It joins at the end of your order")
}

/// The effort and the service level that `selection` names, as a form writes
/// them after the model: "High · Fast". None when it names neither.
pub fn chosen_words(selection: &Selection) -> Option<String> {
    let words: Vec<String> = [
        (Options::Effort, &selection.variant),
        (Options::Speed, &selection.service_tier),
    ]
    .into_iter()
    .filter_map(|(row, chosen)| Some(row.words(chosen.as_deref()?)))
    .collect();
    (!words.is_empty()).then(|| words.join(" \u{b7} "))
}

/// A Model field's name, followed by any effort and speed it will send.
pub fn chosen_model_words(name: String, selection: &Selection) -> String {
    match chosen_words(selection) {
        Some(chosen) => format!("{name} \u{b7} {chosen}"),
        None => name,
    }
}

/// A new form points out a choice the person can make, without implying
/// there's an effort to pick for models that don't offer one.
pub fn unchosen_effort(selection: &Selection, offered: &Choice) -> Option<&'static str> {
    (selection.variant.is_none() && !offered.variants.is_empty()).then_some("No effort chosen")
}

/// The runner and model selection reported for this Alfonso, if a runner hosts it.
pub fn hosted<'a>(details: &'a AgentDetails, agent: &str) -> Option<&'a (String, Selection)> {
    details.by_agent.get(agent)?.head.as_ref()
}

/// The model that answers a chat's next message, as the line in its message
/// box names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatModel {
    /// The provider's name as a person reads it ("Anthropic", "Claude
    /// Console"); none when no source names the provider.
    pub provider: Option<String>,
    pub mark: Option<ProviderMark>,
    /// The model, then its reasoning effort and its service tier where they
    /// are known: "Claude Opus 5.5 · high · fast".
    pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderMark {
    pub id: String,
    pub letter: String,
}

/// The mark drawn for the provider `provider`, by its exact id.
pub fn provider_mark(provider: &str) -> ProviderMark {
    // The API-key accounts use their vendor's mark; their name need not match it.
    let id = match provider {
        "anthropic-platform" => "anthropic",
        "openai-platform" => "openai",
        id => id,
    };
    let letter = provider
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".into(), |c| c.to_uppercase().collect());
    ProviderMark {
        id: id.into(),
        letter,
    }
}

struct ChatSelection<'a> {
    provider: &'a str,
    model: &'a str,
    variant: Option<&'a str>,
    tier: Option<&'a str>,
}

impl ChatSelection<'_> {
    fn id(&self) -> String {
        model_names::id(
            self.model,
            (!self.provider.is_empty()).then_some(self.provider),
        )
    }
}

/// The saved selection for a runner-hosted chat comes first so a pick takes
/// effect in the line at once. Otherwise use what the chat's server reports,
/// or the fleet's model id when neither source knows.
fn chat_selection<'a>(
    hosted: Option<&'a Selection>,
    reader: Option<&'a NextModel>,
    reported: &'a str,
) -> Option<ChatSelection<'a>> {
    let (provider, model, variant, tier) = match (hosted, reader) {
        (Some(next), _) => (
            next.provider.as_str(),
            next.model.as_str(),
            next.variant.as_deref(),
            next.service_tier.as_deref(),
        ),
        (None, Some(next)) => (
            next.provider.as_str(),
            next.model.as_str(),
            next.variant.as_deref(),
            next.service_tier.as_deref(),
        ),
        (None, None) => ("", reported, None, None),
    };
    (!model.is_empty()).then_some(ChatSelection {
        provider,
        model,
        variant,
        tier,
    })
}

/// The catalog id for the same model the composer is about to show.
pub fn chat_model_id(
    hosted: Option<&Selection>,
    reader: Option<&NextModel>,
    reported: &str,
) -> Option<String> {
    Some(chat_selection(hosted, reader, reported)?.id())
}

/// The model the composer is about to show as the Spending Tracker counts
/// it, with its name alone. None where only the fleet's words for the model
/// are known, which name no provider.
pub fn chat_counted(
    hosted: Option<&Selection>,
    reader: Option<&NextModel>,
    names: &Names,
) -> Option<(Counted, String)> {
    let chosen = chat_selection(hosted, reader, "")?;
    let id = chosen.id();
    let counted = Counted::new(chosen.provider, chosen.model, chosen.tier)?;
    Some((
        counted,
        model_name(&id, &model_names::made_of_id(&id), names),
    ))
}

/// The name alone of the model the composer is about to show, without its
/// effort and speed.
pub fn chat_model_name(
    hosted: Option<&Selection>,
    reader: Option<&NextModel>,
    reported: &str,
    names: &Names,
) -> Option<String> {
    let id = chat_model_id(hosted, reader, reported)?;
    Some(model_name(&id, &model_names::made_of_id(&id), names))
}

/// Names the model while keeping the effort and speed the runner reports.
/// The usual tier is left out, and a fallback effort is marked "(default)"
/// only when the reader reports it for this same model.
pub fn chat_model(
    hosted: Option<&Selection>,
    reader: Option<&NextModel>,
    reported: &str,
    names: &Names,
) -> Option<ChatModel> {
    let chosen = chat_selection(hosted, reader, reported)?;
    let id = chosen.id();
    let ChatSelection {
        provider,
        model,
        variant,
        tier,
    } = chosen;
    let display = model_name(&id, &model_names::made_of_id(&id), names);
    let default = match variant {
        Some(_) => None,
        None => reader
            .filter(|reader| reader.provider == provider && reader.model == model)
            .and_then(|reader| reader.default_variant.as_ref())
            .map(|effort| format!("{effort} (default)")),
    };
    let tier = tier.filter(|tier| !tier.is_empty() && *tier != "standard");
    let words = std::iter::once(display.as_str())
        .chain(variant.or(default.as_deref()))
        .chain(tier)
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
    Some(ChatModel {
        provider: (!provider.is_empty()).then(|| crate::analytics::provider_name(provider)),
        mark: (!provider.is_empty()).then(|| provider_mark(provider)),
        words,
    })
}

/// Until the catalog answers, format the id for display, and in the chat also
/// when the catalog has no name: the line names the provider itself. The
/// picker, where similar ids stand under each other, passes the model's own
/// id for that case.
fn model_name(id: &str, unnamed: &str, names: &Names) -> String {
    match names.get(id) {
        Some(Some(name)) => name.name.clone(),
        Some(None) => unnamed.to_owned(),
        None => model_names::made_of_id(id),
    }
}

/// The word on the badge after the model's name while a fallback round is
/// in force.
pub const FALLBACK: &str = "Fallback";

/// What the chat's model line says while a fallback round is in force: the
/// model answering for now in place of the plan's, and the explanation its
/// hover and keyboard focus show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatFallback {
    /// The model answering now: its provider, its mark and its name alone.
    /// The effort and speed the plan names are the plan's, so the line
    /// names neither.
    pub answering: ChatModel,
    /// The explanation's heading.
    pub heading: String,
    /// The explanation under the heading. A refusal is named only when the
    /// provider recorded a category for it; the category itself, and when
    /// the round might end, are never said.
    pub detail: String,
}

impl ChatFallback {
    /// The line's spoken label when a press opens the plan's model picker.
    pub fn label(&self) -> String {
        format!(
            "{FALLBACK}: {}. Choose the plan\u{2019}s model.",
            self.answering.words
        )
    }

    /// What a screen reader reads after the label: the provider of the
    /// model answering, which a narrow line leaves out, then the
    /// explanation the card shows.
    pub fn description(&self) -> String {
        let explained = format!("{}. {}", self.heading, self.detail);
        match &self.answering.provider {
            Some(provider) => format!("{provider}. {explained}"),
            None => explained,
        }
    }
}

/// The round a chat's line shows: only one that names the plan's model the
/// line would name now ([`chat_model_id`]) as the one it stands in for. A
/// round read before the plan changed to another model shows nothing.
pub fn shown_round<'a>(
    hosted: Option<&Selection>,
    reader: Option<&NextModel>,
    reported: &str,
    round: Option<&'a FallbackRound>,
) -> Option<&'a FallbackRound> {
    let round = round?;
    (chat_model_id(hosted, reader, reported)? == round.requested).then_some(round)
}

/// What the line says while `round` stands in for the plan's model, or
/// `None` when no round is in force for the plan it would name.
pub fn chat_fallback(
    hosted: Option<&Selection>,
    reader: Option<&NextModel>,
    reported: &str,
    round: Option<&FallbackRound>,
    names: &Names,
) -> Option<ChatFallback> {
    let round = shown_round(hosted, reader, reported, round)?;
    let answering = model_name(&round.answered, &round.answered, names);
    let requested = model_name(&round.requested, &round.requested, names);
    // A round's ids are the runner's catalog ids, the provider first.
    let provider = round
        .answered
        .split_once('/')
        .map(|(provider, _)| provider)
        .filter(|provider| !provider.is_empty());
    let detail = if round.category.is_some() {
        format!("{requested} refused a request. The plan hasn\u{2019}t changed.")
    } else {
        format!("The plan still uses {requested}.")
    };
    Some(ChatFallback {
        heading: format!("{answering} is answering for now"),
        detail,
        answering: ChatModel {
            provider: provider.map(crate::analytics::provider_name),
            mark: provider.map(provider_mark),
            words: answering,
        },
    })
}

/// The command to change the focused Alfonso's model, when a runner hosts it.
pub fn command(model: &Model, details: &AgentDetails, agent: &str) -> Option<String> {
    if model.source != Source::Live {
        return None;
    }
    let name = &model.agent(agent)?.name;
    hosted(details, agent)?;
    Some(format!("Change {name}’s model…"))
}

/// What routing has said the Alfonso may choose.
enum Listed {
    Reading,
    Read(Choices),
    Failed(String),
}

/// What to draw before a nonempty list is available.
pub enum Notice<'a> {
    /// An ordinary line while reading or when routing lists nothing.
    Quiet(&'static str),
    /// The reason the list could not be read.
    Failed(&'a str),
}

/// The words over a provider's models of one kind of billing, as routing
/// reports it. A model routing doesn't mark is said to be unknown: the
/// dialog never guesses how a model is paid for.
pub fn billing_words(billing: Billing) -> &'static str {
    match billing {
        Billing::Subscription => "Subscription",
        Billing::PayPerToken => "Pay per token",
        Billing::Free => "Free",
        Billing::Unknown => "Billing unknown",
    }
}

/// Where models of one kind of billing come among one provider's: those a
/// plan covers first, those charged by the token last.
fn billing_rank(billing: Billing) -> u8 {
    match billing {
        Billing::Subscription => 0,
        Billing::Free => 1,
        Billing::Unknown => 2,
        Billing::PayPerToken => 3,
    }
}

/// One model of a list the two columns show: its provider and model,
/// exactly as routing gives them, and how routing says it is paid for.
/// The Fonso's own list and the list Settings offers both show this way.
pub trait ListedModel {
    fn provider(&self) -> &str;
    fn model(&self) -> &str;
    fn billing(&self) -> Billing;
    /// The name the list itself gives the model, ahead of the catalog's.
    fn title(&self) -> Option<&str> {
        None
    }
}

impl ListedModel for Choice {
    fn provider(&self) -> &str {
        &self.provider
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn billing(&self) -> Billing {
        self.billing
    }
}

impl ListedModel for crate::panes::settings::models::Offer {
    fn provider(&self) -> &str {
        &self.provider
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn billing(&self) -> Billing {
        self.billing
    }

    fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

/// Whether routing marks `model` as charged by the token. Only these hide
/// while the pay-per-token switch is off; a model routing doesn't mark
/// always shows.
fn pay_per_token(model: &impl ListedModel) -> bool {
    model.billing() == Billing::PayPerToken
}

/// Whether the pay-per-token switch starts on: when the model in use is
/// charged by the token, so it shows picked, or when every model is, so
/// the list isn't empty.
fn paid_at_first<M: ListedModel>(models: &[M], in_use: Option<usize>) -> bool {
    in_use.is_some_and(|at| pay_per_token(&models[at]))
        || (!models.is_empty() && models.iter().all(pay_per_token))
}

/// How the dialog names one model of routing's list, and what a search
/// looks through for it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Label {
    /// The provider as a person reads it, with its id after it when
    /// another provider in the list reads alike.
    provider: String,
    /// The model's name, with its exact id after it when another model of
    /// the same provider reads alike.
    model: String,
    /// In lower case: both names, the provider's id, the model's id and
    /// the catalog's id for the pair.
    found_in: String,
}

/// Names every model of `models`. Two different ids never read the same: a
/// provider whose name another provider's id shares keeps its id beside
/// its name, and models of one provider whose names coincide keep their
/// exact ids beside theirs, so no two choices look like one. With `exact`,
/// a search also finds each model by "provider/model" exactly as written.
/// With `once`, models of different providers stand in one list with nothing
/// to tell the providers, so their names are kept apart as well.
fn labels<M: ListedModel>(models: &[M], names: &Names, exact: bool, once: bool) -> Vec<Label> {
    let group = |choice: &M| if once { "" } else { choice.provider() }.to_owned();
    let providers: Vec<String> = models
        .iter()
        .map(|choice| crate::analytics::provider_name(choice.provider()))
        .collect();
    let named: Vec<String> = models
        .iter()
        .map(|choice| {
            if let Some(title) = choice.title() {
                return title.to_owned();
            }
            let id = model_names::id(choice.model(), Some(choice.provider()));
            model_name(&id, choice.model(), names)
        })
        .collect();
    let mut ids_by_name: HashMap<String, BTreeSet<&str>> = HashMap::new();
    for (choice, name) in models.iter().zip(&providers) {
        ids_by_name
            .entry(name.to_lowercase())
            .or_default()
            .insert(choice.provider());
    }
    let mut alike: HashMap<(String, String), usize> = HashMap::new();
    for (choice, name) in models.iter().zip(&named) {
        *alike
            .entry((group(choice), name.to_lowercase()))
            .or_default() += 1;
    }
    models
        .iter()
        .zip(providers.iter().zip(&named))
        .map(|(choice, (provider, model))| {
            let provider = if ids_by_name[&provider.to_lowercase()].len() > 1 {
                format!("{provider} ({})", choice.provider())
            } else {
                provider.clone()
            };
            let model =
                if alike[&(group(choice), model.to_lowercase())] > 1 && *model != choice.model() {
                    format!("{model} ({})", choice.model())
                } else {
                    model.clone()
                };
            let mut found_in = format!(
                "{provider} {} {model} {} {}",
                choice.provider(),
                choice.model(),
                model_names::id(choice.model(), Some(choice.provider()))
            );
            if exact {
                found_in = format!("{found_in} {}/{}", choice.provider(), choice.model());
            }
            Label {
                provider,
                model,
                found_in: found_in.to_lowercase(),
            }
        })
        .collect()
}

/// One line of the list of models, by a model's place in routing's list:
/// the heading over a provider's models of one kind of billing, named by
/// its first model, or a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Group(usize),
    Model(usize),
}

/// The heading over one provider's models of one kind of billing.
pub struct Group<'a> {
    /// The provider's id, exactly as routing gives it.
    pub provider_id: &'a str,
    /// The provider as a person reads it.
    pub provider: &'a str,
    /// How the models under it are paid for. None in a list that says
    /// nothing of that for any model.
    pub billing: Option<Billing>,
    /// Whether it is the list's first line, which has no rule above it.
    pub first: bool,
}

impl Group<'_> {
    /// The words for its billing, at the heading's end, where the list says
    /// any.
    pub fn billing_words(&self) -> Option<&'static str> {
        self.billing.map(billing_words)
    }

    /// What a screen reader calls the heading: "OpenAI, Subscription".
    pub fn spoken(&self) -> String {
        match self.billing_words() {
            Some(billing) => format!("{}, {billing}", self.provider),
            None => self.provider.to_owned(),
        }
    }
}

/// A model in routing's list, as the dialog shows it.
pub struct Row<'a> {
    /// Its place in routing's list, unchanged by searches and filters.
    pub at: usize,
    /// The provider's id and the model's, exactly as routing gives them
    /// and as a change sends them.
    pub provider_id: &'a str,
    pub model_id: &'a str,
    /// The provider and the model as a person reads them.
    pub provider: &'a str,
    pub model: &'a str,
    pub billing: Billing,
    /// Whether the person has picked the model in this dialog.
    pub picked: bool,
    /// Whether the Alfonso is using this model now.
    pub in_use: bool,
}

impl Row<'_> {
    /// The exact provider and model the row stands for, which the pointer
    /// resting on it, the keyboard reaching it and a screen reader all
    /// give: "openrouter / google/gemini-4-carbon".
    pub fn exact(&self) -> String {
        format!("{} / {}", self.provider_id, self.model_id)
    }

    /// What a screen reader calls this row, before its [`Self::exact`] ids.
    pub fn spoken(&self) -> String {
        let mut spoken = format!(
            "{}, {}, {}",
            self.model,
            self.provider,
            billing_words(self.billing)
        );
        if self.in_use {
            spoken.push_str(", in use");
        }
        spoken
    }
}

/// A line of the list of models, as drawn.
pub enum Line<'a> {
    Group(Group<'a>),
    Model(Row<'a>),
}

/// One line of the list of providers: all of them, or one.
pub struct Provider<'a> {
    /// The provider's exact id; none for all providers.
    pub id: Option<&'a str>,
    /// What the line says.
    pub name: &'a str,
    /// How many models it holds that the search finds and the switch shows.
    pub count: usize,
    /// Whether the list of models shows only this provider's (or all).
    pub active: bool,
}

impl Provider<'_> {
    /// What a screen reader calls the line: "Google, 5 models".
    pub fn spoken(&self) -> String {
        format!(
            "{}, {} {}",
            self.name,
            self.count,
            if self.count == 1 { "model" } else { "models" }
        )
    }
}

/// Why the list of models shows no model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Empty {
    /// The search finds models only while pay-per-token ones show.
    OnlyPaid,
    /// The search finds no model at all.
    NoMatch,
}

impl Empty {
    /// The line in the middle of the empty list.
    pub fn words(self) -> &'static str {
        match self {
            Self::OnlyPaid => ONLY_PAID_MATCH,
            Self::NoMatch => NO_MATCH,
        }
    }
}

/// The keys the model list and search field take.
pub enum ListKey {
    /// Move the pick by one row.
    Step(isize),
    /// Submit the picked model.
    Change,
}

/// What this dialog does with a key in the list or search field.
pub fn list_key(key: &str) -> Option<ListKey> {
    match key {
        "down" => Some(ListKey::Step(1)),
        "up" => Some(ListKey::Step(-1)),
        "enter" => Some(ListKey::Change),
        _ => None,
    }
}

/// The search, the provider filter and the pay-per-token switch over a
/// list of models, and the lines they leave in sight: the two columns that
/// both the Fonso's model dialog and Settings' model choice show. It holds
/// models only by their place in the list it is given each time.
#[derive(Clone, Default)]
pub struct Listing {
    /// How each model of the list is named, by its place in it.
    labels: Vec<Label>,
    /// Whether a search also finds a model by its exact "provider/model".
    exact: bool,
    /// Whether the list says nothing of how its models are paid for, so no
    /// heading does either.
    unpriced: bool,
    /// Whether each model stands in the list once, whichever providers have
    /// it. No heading names a provider then.
    once: bool,
    /// The search's words, in lower case.
    words: Vec<String>,
    /// The provider whose models alone show; none shows every provider's.
    provider: Option<String>,
    /// Whether models charged by the token show.
    paid: bool,
    /// Whether the person has turned the pay-per-token switch; until they
    /// do, each new list sets it as [`paid_at_first`] says.
    paid_turned: bool,
    /// The models the search finds and the switch lets show, in the list's
    /// order: what the providers' counts count.
    candidates: Vec<usize>,
    /// Of those, the provider filter's, in the order drawn: each provider's
    /// in the list's order, its kinds of billing in [`billing_rank`]'s.
    rows: Vec<usize>,
    /// The lines drawn: the rows with a heading before each group.
    lines: Vec<Place>,
}

impl Listing {
    /// A listing whose search also finds a model by the exact
    /// "provider/model" a setting stores.
    pub fn exact() -> Self {
        Self {
            exact: true,
            ..Self::default()
        }
    }

    /// [`Self::exact`] over a list that doesn't say how its models are paid
    /// for: one that a setting's own schema gives.
    pub fn unpriced() -> Self {
        Self {
            unpriced: true,
            ..Self::exact()
        }
    }

    /// [`Self::exact`] over a list that names each model once, whichever
    /// providers have it.
    pub fn once() -> Self {
        Self {
            once: true,
            ..Self::exact()
        }
    }

    /// Whether the list says how its models are paid for.
    pub fn priced(&self) -> bool {
        !self.unpriced
    }

    /// Names `models` from `names`. Returns whether any name changed.
    pub fn rename<M: ListedModel>(&mut self, models: &[M], names: &Names) -> bool {
        let labels = labels(models, names, self.exact, self.once);
        if labels == self.labels {
            return false;
        }
        self.labels = labels;
        true
    }

    /// Takes the search's words, in any case. A search looks across every
    /// provider, so the provider filter goes back to all.
    pub fn search(&mut self, search: &str) {
        self.words = search
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        self.provider = None;
    }

    /// Sets the pay-per-token switch for a new list as [`paid_at_first`]
    /// says, unless the person has turned it.
    pub fn paid_at_first<M: ListedModel>(&mut self, models: &[M], in_use: Option<usize>) {
        if !self.paid_turned {
            self.paid = paid_at_first(models, in_use);
        }
    }

    /// Turns the pay-per-token switch as the person did. Returns whether
    /// that changed it.
    pub fn turn_paid(&mut self, shown: bool) -> bool {
        self.paid_turned = true;
        if self.paid == shown {
            return false;
        }
        self.paid = shown;
        true
    }

    /// Whether models charged by the token show.
    pub fn paid_shown(&self) -> bool {
        self.paid
    }

    /// Shows only the provider `id`'s models, or every provider's for
    /// none, when the search and the switch leave it any. Returns whether
    /// the filter changed; the caller works out the lines again.
    pub fn choose_provider<M: ListedModel>(&mut self, models: &[M], id: Option<&str>) -> bool {
        let held = id.is_none_or(|id| {
            self.candidates
                .iter()
                .any(|&at| models.get(at).is_some_and(|m| m.provider() == id))
        });
        if !held || self.provider.as_deref() == id {
            return false;
        }
        self.provider = id.map(str::to_owned);
        true
    }

    /// The provider `by` lines from the one shown in the list of
    /// providers, when there is one there: None for all providers.
    pub fn provider_after<M: ListedModel>(
        &self,
        models: &[M],
        by: isize,
    ) -> Option<Option<String>> {
        let ids: Vec<Option<String>> = self
            .providers(models)
            .into_iter()
            .map(|line| line.id.map(str::to_owned))
            .collect();
        let now = ids.iter().position(|id| *id == self.provider)?;
        let next = now.saturating_add_signed(by).min(ids.len() - 1);
        (next != now).then(|| ids[next].clone())
    }

    /// Whether the search holds words.
    fn searches(&self) -> bool {
        !self.words.is_empty()
    }

    fn found(&self, at: usize) -> bool {
        self.labels.get(at).is_some_and(|label| {
            self.words
                .iter()
                .all(|word| label.found_in.contains(word.as_str()))
        })
    }

    /// Works out what shows after the list, the search or a filter
    /// changed: the provider filter goes back to all when it would show
    /// nothing.
    pub fn refilter<M: ListedModel>(&mut self, models: &[M]) {
        let candidates: Vec<usize> = (0..models.len())
            .filter(|&at| self.found(at) && (self.paid || !pay_per_token(&models[at])))
            .collect();
        let provider = self.provider.clone().filter(|provider| {
            candidates
                .iter()
                .any(|&at| models[at].provider() == provider)
        });
        let mut rows: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|&at| provider.as_ref().is_none_or(|p| models[at].provider() == p))
            .collect();
        // Each provider's models together, in the order its first comes in
        // the list, and its kinds of billing apart.
        let mut order: HashMap<&str, usize> = HashMap::new();
        for &at in &rows {
            let next = order.len();
            order.entry(models[at].provider()).or_insert(next);
        }
        rows.sort_by_key(|&at| {
            if self.once {
                return (0, 0);
            }
            (
                order[models[at].provider()],
                billing_rank(models[at].billing()),
            )
        });
        let mut lines = Vec::with_capacity(rows.len() + order.len());
        let mut group = None;
        for &at in &rows {
            let this = Some((models[at].provider(), models[at].billing()));
            if group != this && !self.once {
                lines.push(Place::Group(at));
                group = this;
            }
            lines.push(Place::Model(at));
        }
        self.candidates = candidates;
        self.rows = rows;
        self.lines = lines;
        self.provider = provider;
    }

    /// The places in the list of the models drawn, in order.
    pub fn rows(&self) -> &[usize] {
        &self.rows
    }

    /// Keep the common search and keyboard order, but let a short list of
    /// speech models group by where the recording goes, not by provider.
    pub fn group_speech<M: ListedModel>(&mut self, models: &[M]) {
        self.lines.clear();
        let mut local = None;
        for &at in &self.rows {
            let provider = models[at].provider();
            if !provider.is_empty() && local != Some(provider == "local") {
                self.lines.push(Place::Group(at));
                local = Some(provider == "local");
            }
            self.lines.push(Place::Model(at));
        }
    }

    /// How many lines the list of models draws: its models and a heading
    /// over each group.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The lines that are headings, by their index among the lines.
    pub fn heading_lines(&self) -> Vec<usize> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, place)| matches!(place, Place::Group(_)))
            .map(|(line, _)| line)
            .collect()
    }

    /// What the line `line` of the list of models stands for.
    pub fn place(&self, line: usize) -> Option<Place> {
        self.lines.get(line).copied()
    }

    /// The line the model at `at` of the list stands on, while it shows.
    pub fn line_of(&self, at: usize) -> Option<usize> {
        self.lines
            .iter()
            .position(|place| *place == Place::Model(at))
    }

    /// The provider and the model at `at` of the list, as a person reads
    /// them.
    pub fn label(&self, at: usize) -> Option<(&str, &str)> {
        self.labels
            .get(at)
            .map(|label| (label.provider.as_str(), label.model.as_str()))
    }

    /// The heading on line `line`, when that line is one.
    pub fn group<'a, M: ListedModel>(&'a self, models: &'a [M], line: usize) -> Option<Group<'a>> {
        let Place::Group(at) = self.place(line)? else {
            return None;
        };
        let model = models.get(at)?;
        Some(Group {
            provider_id: model.provider(),
            provider: &self.labels.get(at)?.provider,
            billing: (!self.unpriced).then(|| model.billing()),
            first: line == 0,
        })
    }

    /// The list of providers: all of them first, then each provider with
    /// models the search finds and the switch shows, in the list's order.
    pub fn providers<'a, M: ListedModel>(&'a self, models: &'a [M]) -> Vec<Provider<'a>> {
        let mut lines = vec![Provider {
            id: None,
            name: ALL_PROVIDERS,
            count: self.candidates.len(),
            active: self.provider.is_none(),
        }];
        for &at in &self.candidates {
            let id = models[at].provider();
            if let Some(line) = lines.iter_mut().find(|line| line.id == Some(id)) {
                line.count += 1;
            } else {
                lines.push(Provider {
                    id: Some(id),
                    name: &self.labels[at].provider,
                    count: 1,
                    active: self.provider.as_deref() == Some(id),
                });
            }
        }
        lines
    }

    /// Why the list of models is empty, when it is.
    pub fn empty<M: ListedModel>(&self, models: &[M]) -> Option<Empty> {
        if !self.rows.is_empty() {
            return None;
        }
        let hidden_paid = !self.paid
            && models
                .iter()
                .enumerate()
                .any(|(at, model)| pay_per_token(model) && self.found(at));
        Some(if hidden_paid {
            Empty::OnlyPaid
        } else {
            Empty::NoMatch
        })
    }
}

/// The line shown when the daemon is not connected.
pub const DISCONNECTED: &str = "CortexKit isn’t connected.";

/// The models a form offers, as the form holds them.
#[derive(Clone, Copy)]
pub enum Offers<'a> {
    /// Routing's whole list, with each model's efforts and levels.
    Listed(&'a Choices),
    /// The models alone, for a form whose request names no effort or level.
    Named(&'a [Offered]),
}

impl Offers<'_> {
    pub fn is_empty(self) -> bool {
        match self {
            Self::Listed(choices) => choices.models.is_empty(),
            Self::Named(models) => models.is_empty(),
        }
    }

    /// These as the list a picker holds.
    pub fn choices(self) -> Choices {
        match self {
            Self::Listed(choices) => choices.clone(),
            Self::Named(models) => Choices {
                catalog_version: String::new(),
                empty_reason: None,
                runner_module: String::new(),
                models: models
                    .iter()
                    .map(|offered| Choice {
                        provider: offered.model.provider.clone(),
                        model: offered.model.model.clone(),
                        variants: Vec::new(),
                        default_variant: None,
                        service_tiers: vec![head_model::STANDARD.into()],
                        pin_only: false,
                        billing: offered.billing,
                    })
                    .collect(),
            },
        }
    }

    /// Whether `held` was made of exactly these.
    fn are(self, held: &Choices) -> bool {
        match self {
            Self::Listed(choices) => choices == held,
            Self::Named(models) => {
                models.len() == held.models.len()
                    && models.iter().zip(&held.models).all(|(offered, choice)| {
                        offered.model.provider == choice.provider
                            && offered.model.model == choice.model
                            && offered.billing == choice.billing
                    })
            }
        }
    }
}

/// What a picker chooses a model for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    /// An Alfonso, whose runner takes the pick.
    Alfonso,
    /// A form, which takes the pick.
    Form {
        /// Whether the form's request can name an effort and a level.
        options: bool,
    },
    /// A stopped import may have no known model. Its picker must not suggest
    /// that the first item is the one the import was using.
    ImportRetry,
    /// A quick session that runs, whose computer takes the pick. Its request
    /// names an effort and a level as a form's does: only those chosen.
    Session,
    /// A task's own order of models, which the pick joins with one effort. A
    /// model that can't join without one starts on its default.
    Order,
}

/// The dialog's current selection, search, filters, choices and change
/// status.
pub struct Picker {
    chooses: For,
    /// What the Alfonso uses now, or what the form holds, if anything.
    current: Option<Selection>,
    listed: Listed,
    /// The model picked, by its place in routing's list. It stays while a
    /// search or filter hides it, and is only sent while it shows.
    model: Option<usize>,
    /// The search, the filters and the lines they leave.
    listing: Listing,
    variant: Option<String>,
    /// The level picked. A form's is absent until the person picks another
    /// than the usual one, which a request that names none gets.
    tier: Option<String>,
    sending: bool,
    note: Option<String>,
    /// Why the model in use can't be used, which the first line says. Nothing
    /// is picked then until the person picks: a pick made for them would look
    /// like the model in use.
    gone: Option<Gone>,
    /// The person picked a model, an effort or a speed. A list that comes
    /// later picks for itself what is in use.
    chosen: bool,
}

#[cfg(test)]
#[test]
fn empty_model_reasons_in_model_change_require_a_returned_list() {
    for (choices, open) in super::empty_models::examples() {
        let mut picker = Picker::new(Selection::plain("example", "existing"));
        assert!(picker.empty_models("pi", None).is_none());
        picker.show_choices(choices, &Names::default());
        let notice = picker.empty_models("pi", None).unwrap();
        // Withheld keys are withheld from every program alike.
        assert_eq!(notice.words.contains("Pi"), !picker.keys_withheld());
        assert_eq!(notice.withheld.is_empty(), !picker.keys_withheld());
        assert_eq!(notice.open, open);
    }
}

impl Picker {
    /// Starts with the Alfonso's selection, before routing has answered.
    pub fn new(current: Selection) -> Self {
        Self {
            chooses: For::Alfonso,
            tier: Some(current.tier().into()),
            variant: current.variant.clone(),
            current: Some(current),
            listed: Listed::Reading,
            model: None,
            listing: Listing::default(),
            sending: false,
            note: None,
            gone: None,
            chosen: false,
        }
    }

    /// A picker for a form that offers `offers` and holds `held`. `options`
    /// says whether the form's request can name an effort and a level; where
    /// it can't, the picker offers neither.
    pub fn for_form(
        held: Option<Selection>,
        options: bool,
        offers: Offers<'_>,
        names: &Names,
    ) -> Self {
        Self::for_selection(held, options, For::Form { options }, offers, names)
    }

    pub fn for_import_retry(held: Option<Selection>, offers: Offers<'_>, names: &Names) -> Self {
        Self::for_selection(held, true, For::ImportRetry, offers, names)
    }

    fn for_selection(
        held: Option<Selection>,
        options: bool,
        chooses: For,
        offers: Offers<'_>,
        names: &Names,
    ) -> Self {
        let chosen = held.as_ref().filter(|_| options);
        let mut picker = Self {
            chooses,
            variant: chosen.and_then(|held| held.variant.clone()),
            tier: chosen.and_then(|held| held.service_tier.clone()),
            current: held,
            listed: Listed::Reading,
            model: None,
            listing: Listing::default(),
            sending: false,
            note: None,
            gone: None,
            chosen: false,
        };
        picker.show_choices(offers.choices(), names);
        picker
    }

    /// A picker for a model that joins a task's own order, among `choices`.
    pub fn for_order(choices: Choices, names: &Names) -> Self {
        let mut picker = Self {
            chooses: For::Order,
            variant: None,
            tier: None,
            current: None,
            listed: Listed::Reading,
            model: None,
            listing: Listing::default(),
            sending: false,
            note: None,
            gone: None,
            chosen: false,
        };
        picker.show_choices(choices, names);
        picker
    }

    /// A picker for a quick session that uses `current` now, before its
    /// computer has said which models there are.
    pub fn for_session(current: Selection) -> Self {
        Self {
            chooses: For::Session,
            variant: current.variant.clone(),
            tier: current.service_tier.clone(),
            current: Some(current),
            listed: Listed::Reading,
            model: None,
            listing: Listing::default(),
            sending: false,
            note: None,
            gone: None,
            chosen: false,
        }
    }

    /// Says in the first line why the model in use can't be used, or stops
    /// saying so. Returns whether that changed.
    pub fn say_gone(&mut self, gone: Option<Gone>) -> bool {
        if self.gone == gone {
            return false;
        }
        self.gone = gone;
        if !self.chosen {
            self.model = self
                .choices()
                .and_then(|choices| choices.models.iter().position(|m| self.is_current(m)));
            self.check_options(false);
        }
        self.settle();
        true
    }

    /// Why the model in use can't be used, where that is known.
    pub fn gone(&self) -> Option<Gone> {
        self.gone
    }

    /// The model the picker was opened for, and the list it holds, once read.
    pub fn in_question(&self) -> Option<(&Selection, &Choices)> {
        match &self.listed {
            Listed::Read(choices) => Some((self.current.as_ref()?, choices)),
            Listed::Reading | Listed::Failed(_) => None,
        }
    }

    /// Whether the list held was made of exactly `offers`. One that wasn't
    /// is taken with [`Self::refresh_choices`].
    pub fn holds(&self, offers: Offers<'_>) -> bool {
        matches!(&self.listed, Listed::Read(held) if offers.are(held))
    }

    /// Whether the picker offers an effort and a level at all.
    pub fn has_options(&self) -> bool {
        self.chooses != For::Form { options: false }
    }

    /// Whether the pick leaves an effort or a level nobody chose out, as the
    /// request of a form or of a quick session does.
    fn names_only_chosen(&self) -> bool {
        self.chooses != For::Alfonso
    }

    fn tier(&self) -> &str {
        self.tier.as_deref().unwrap_or(head_model::STANDARD)
    }

    fn is_current(&self, choice: &Choice) -> bool {
        self.current.as_ref().is_some_and(|current| {
            choice.provider == current.provider && choice.model == current.model
        })
    }

    /// Shows routing's list, named from `names`, picking the model in use
    /// when it lists it, and otherwise the first model the list shows.
    pub fn show_choices(&mut self, choices: Choices, names: &Names) {
        let in_use = choices.models.iter().position(|m| self.is_current(m));
        self.listing.paid_at_first(&choices.models, in_use);
        self.listing.rename(&choices.models, names);
        self.listed = Listed::Read(choices);
        self.model = in_use;
        self.check_options(false);
        self.settle();
    }

    /// Replaces the list, keeping the search, the provider filter while the
    /// new list holds its models, and the pick while the new list holds the
    /// exact same provider and model. Returns whether the list changed.
    pub fn refresh_choices(&mut self, choices: Choices, names: &Names) -> bool {
        let picked = match &self.listed {
            Listed::Read(old) if *old == choices => return false,
            Listed::Read(old) => self
                .model
                .and_then(|at| old.models.get(at))
                .map(|m| (m.provider.clone(), m.model.clone())),
            _ => {
                self.show_choices(choices, names);
                return true;
            }
        };
        let in_use = choices.models.iter().position(|m| self.is_current(m));
        self.listing.paid_at_first(&choices.models, in_use);
        self.listing.rename(&choices.models, names);
        self.model = picked.and_then(|(provider, model)| {
            choices
                .models
                .iter()
                .position(|m| m.provider == provider && m.model == model)
        });
        self.listed = Listed::Read(choices);
        self.check_options(false);
        self.settle();
        true
    }

    // The same model can return with fewer speeds or efforts. A missing
    // effort already means the runner's default, not an explicit choice. A
    // form gets no default put in for the person: what a model doesn't
    // offer is just no longer chosen.
    fn check_options(&mut self, picking: bool) {
        let (Listed::Read(list), Some(at)) = (&self.listed, self.model) else {
            return;
        };
        let choice = &list.models[at];
        if self.chooses != For::Alfonso {
            self.variant = self.variant.take().filter(|v| choice.variants.contains(v));
            self.tier = self
                .tier
                .take()
                .filter(|tier| choice.service_tiers.contains(tier));
            if self.chooses == For::Order && self.variant.is_none() {
                self.variant = choice.default_variant.clone();
            }
            return;
        }
        if self
            .variant
            .as_ref()
            .map_or(picking, |v| !choice.variants.contains(v))
        {
            self.variant = choice
                .default_variant
                .clone()
                .filter(|v| choice.variants.contains(v))
                .or_else(|| choice.variants.last().cloned());
        }
        if self
            .tier
            .as_ref()
            .is_none_or(|tier| !choice.service_tiers.contains(tier))
        {
            self.tier = Some(head_model::STANDARD.into());
        }
    }

    /// Names the list again from `names`, which the catalog answered since.
    /// Returns whether any name changed.
    pub fn rename(&mut self, names: &Names) -> bool {
        let Listed::Read(choices) = &self.listed else {
            return false;
        };
        if !self.listing.rename(&choices.models, names) {
            return false;
        }
        self.settle();
        true
    }

    /// The catalog ids of every model listed, whose names the dialog shows
    /// and searches.
    pub fn catalog_ids(&self) -> Vec<String> {
        self.choices().map_or_else(Vec::new, |choices| {
            choices
                .models
                .iter()
                .map(|m| model_names::id(&m.model, Some(&m.provider)))
                .collect()
        })
    }

    /// Keeps an already read list if the read fails. Returns whether the
    /// dialog kept the old list, so the app can log a failure it doesn't show.
    pub fn read_failed(&mut self, reason: &str) -> bool {
        if matches!(self.listed, Listed::Read(_)) {
            return true;
        }
        self.listed = Listed::Failed(reason.into());
        false
    }

    /// Whether the picker has a list, or says already that reading one failed
    /// with `reason`, so a failed read changes nothing in it.
    pub fn says_failed(&self, reason: &str) -> bool {
        match &self.listed {
            Listed::Read(_) => true,
            Listed::Failed(said) => said == reason,
            Listed::Reading => false,
        }
    }

    /// The dialog's notice until there is a nonempty list to draw.
    pub fn notice(&self) -> Option<Notice<'_>> {
        match &self.listed {
            Listed::Reading => Some(Notice::Quiet("Reading the models it may use…")),
            Listed::Failed(reason) => Some(Notice::Failed(reason)),
            Listed::Read(choices) if choices.models.is_empty() => {
                Some(Notice::Quiet("Routing lists no model this Fonso may use."))
            }
            Listed::Read(_) => None,
        }
    }

    pub fn empty_models(
        &self,
        harness: &str,
        computer: Option<&str>,
    ) -> Option<super::empty_models::Notice> {
        let Listed::Read(choices) = &self.listed else {
            return None;
        };
        super::empty_models::for_list(choices, harness, computer)
    }

    pub fn pending_models(&self) -> bool {
        matches!(&self.listed, Listed::Read(choices)
            if choices.empty_reason == Some(head_model::EmptyReason::ListPending))
    }

    /// Whether the list is empty because routing may not see some keys.
    pub fn keys_withheld(&self) -> bool {
        matches!(&self.listed, Listed::Read(choices) if choices.withheld().is_some())
    }

    fn choices(&self) -> Option<&Choices> {
        match &self.listed {
            Listed::Read(choices) if !choices.models.is_empty() => Some(choices),
            _ => None,
        }
    }

    /// Shows models whose provider, name or exact id contain every word
    /// typed, in any case, across every provider: the provider filter goes
    /// back to all. A pick the search hides moves to the first model it
    /// shows. Returns whether the list is available and its scroll position
    /// should reset.
    pub fn find(&mut self, search: &str) -> bool {
        self.listing.search(search);
        if self.choices().is_none() {
            return false;
        }
        self.settle();
        true
    }

    /// Shows only the models of the provider `id`, or every provider's for
    /// none, when the search and the switch leave it any. Returns whether the
    /// list of models changed, so its view can go back to its top.
    pub fn show_provider(&mut self, id: Option<&str>) -> bool {
        let Listed::Read(choices) = &self.listed else {
            return false;
        };
        if choices.models.is_empty() || !self.listing.choose_provider(&choices.models, id) {
            return false;
        }
        self.settle();
        true
    }

    /// Moves the provider filter `by` lines through the list of providers.
    /// Returns whether it moved.
    pub fn step_provider(&mut self, by: isize) -> bool {
        let Some(choices) = self.choices() else {
            return false;
        };
        let Some(next) = self.listing.provider_after(&choices.models, by) else {
            return false;
        };
        self.show_provider(next.as_deref())
    }

    /// Shows or hides the models charged by the token. Returns whether that
    /// changed what the list shows.
    pub fn show_paid(&mut self, shown: bool) -> bool {
        if !self.listing.turn_paid(shown) {
            return false;
        }
        self.settle();
        true
    }

    /// Whether models charged by the token show.
    pub fn paid_shown(&self) -> bool {
        self.listing.paid_shown()
    }

    /// Works out what shows after the list, the search or a filter changed:
    /// the provider filter goes back to all when it would show nothing, and a
    /// pick that no longer shows moves to the first model that does. Nothing
    /// is sent.
    fn settle(&mut self) {
        self.refilter();
        // A search still picks its first find, which Return then takes.
        if (self.gone.is_some() || self.chooses == For::ImportRetry)
            && self.model.is_none()
            && !self.listing.searches()
        {
            return;
        }
        if let Some(&first) = self.listing.rows().first()
            && !self
                .model
                .is_some_and(|at| self.listing.rows().contains(&at))
        {
            self.pick_first(first);
        }
    }

    fn refilter(&mut self) {
        let models: &[Choice] = match &self.listed {
            Listed::Read(choices) => &choices.models,
            _ => &[],
        };
        self.listing.refilter(models);
    }

    /// The places in routing's list of the models drawn, in order.
    pub fn rows(&self) -> &[usize] {
        self.listing.rows()
    }

    /// How many lines the list of models draws: its models and a heading
    /// over each group.
    pub fn line_count(&self) -> usize {
        self.listing.line_count()
    }

    /// The lines that are headings, by their index among the lines.
    pub fn heading_lines(&self) -> Vec<usize> {
        self.listing.heading_lines()
    }

    /// The line `line` of the list of models.
    pub fn line(&self, line: usize) -> Option<Line<'_>> {
        let choices = self.choices()?;
        Some(match self.listing.place(line)? {
            Place::Group(_) => Line::Group(self.listing.group(&choices.models, line)?),
            Place::Model(at) => Line::Model(self.row(at)?),
        })
    }

    fn row(&self, at: usize) -> Option<Row<'_>> {
        let choice = self.choices()?.models.get(at)?;
        let (provider, model) = self.listing.label(at)?;
        Some(Row {
            at,
            provider_id: &choice.provider,
            model_id: &choice.model,
            provider,
            model,
            billing: choice.billing,
            picked: self.model == Some(at),
            in_use: !matches!(self.chooses, For::Form { .. }) && self.is_current(choice),
        })
    }

    /// The picked model's line among the lines, while it shows.
    pub fn picked_line(&self) -> Option<usize> {
        self.listing.line_of(self.model?)
    }

    /// The picked model, while it shows.
    pub fn picked_row(&self) -> Option<Row<'_>> {
        self.row(self.model.filter(|at| self.listing.rows().contains(at))?)
    }

    /// The list of providers: all of them first, then each provider with
    /// models the search finds and the switch shows, in routing's order.
    pub fn providers(&self) -> Vec<Provider<'_>> {
        self.choices()
            .map_or_else(Vec::new, |choices| self.listing.providers(&choices.models))
    }

    /// Why the list of models is empty, when it is.
    pub fn empty(&self) -> Option<Empty> {
        self.listing.empty(&self.choices()?.models)
    }

    /// Moves the pick one row `by` through the models shown. Returns the
    /// line reached, so the view can scroll to it.
    pub fn step(&mut self, by: isize) -> Option<usize> {
        let rows = self.listing.rows();
        let now = self
            .model
            .and_then(|at| rows.iter().position(|&row| row == at));
        let last = rows.len().checked_sub(1)?;
        let next = now.map_or(0, |now| now.saturating_add_signed(by).min(last));
        if Some(next) == now {
            return None;
        }
        let at = rows[next];
        self.pick(at);
        self.chosen = true;
        self.picked_line()
    }

    /// Picks the model routing lists as exactly `provider` and `model`, when
    /// it shows. A press on a row built from an older list or search does
    /// nothing rather than pick whatever now stands in its place. Returns
    /// whether it picked.
    pub fn pick_shown(&mut self, provider: &str, model: &str) -> bool {
        let Some(choices) = self.choices() else {
            return false;
        };
        let Some(at) = self.listing.rows().iter().copied().find(|&at| {
            let choice = &choices.models[at];
            choice.provider == provider && choice.model == model
        }) else {
            return false;
        };
        self.pick(at);
        self.chosen = true;
        true
    }

    /// Picks model `at`, checking which options still apply to the new model.
    pub fn pick(&mut self, at: usize) {
        self.chosen = true;
        self.pick_first(at);
    }

    /// The same for a model the list picks because it stands first.
    fn pick_first(&mut self, at: usize) {
        if self.choices().and_then(|c| c.models.get(at)).is_none() {
            return;
        }
        // An effort on the previous model wasn’t a choice for this one.
        if matches!(self.chooses, For::Form { .. } | For::ImportRetry) && self.model != Some(at) {
            self.variant = None;
        }
        self.model = Some(at);
        self.check_options(true);
        self.note = None;
    }
}

impl Picker {
    /// The picked model, while it shows.
    fn shown_choice(&self) -> Option<&Choice> {
        let at = self.model.filter(|at| self.listing.rows().contains(at))?;
        self.choices()?.models.get(at)
    }

    /// The available options and the one picked, while the model is shown.
    pub fn options(&self, row: Options) -> Option<(&[String], &str)> {
        if !self.has_options() {
            return None;
        }
        self.shown_choice()?;
        let (options, picked) = self.row_options(row)?;
        let shown = match row {
            Options::Effort => !options.is_empty(),
            Options::Speed => options.len() > 1,
        };
        shown.then_some((options, picked))
    }

    fn row_options(&self, row: Options) -> Option<(&[String], &str)> {
        let choice = self.choices()?.models.get(self.model?)?;
        Some(match row {
            Options::Effort => (
                &choice.variants,
                self.variant.as_deref().unwrap_or_default(),
            ),
            Options::Speed => (&choice.service_tiers, self.tier()),
        })
    }

    /// Picks an effort or a speed, without changing the model.
    pub fn pick_option(&mut self, row: Options, option: &str) {
        if !self
            .options(row)
            .is_some_and(|(available, _)| available.iter().any(|v| v == option))
        {
            return;
        }
        self.chosen = true;
        match row {
            Options::Effort => self.variant = Some(option.into()),
            Options::Speed => {
                // A form's request that names no level runs at the usual one.
                self.tier = Some(option.to_owned())
                    .filter(|tier| !self.names_only_chosen() || tier != head_model::STANDARD);
            }
        }
    }

    /// Moves the pick on Left and Right; returns whether the row took the key.
    pub fn option_key(&mut self, row: Options, key: &str) -> bool {
        let Some((options, picked)) = self.row_options(row) else {
            return false;
        };
        if options.is_empty() {
            return false;
        }
        let at = options.iter().position(|o| o == picked);
        let next = match key {
            // A form starts with no effort picked: either key picks the first.
            "right" | "left" if at.is_none() && self.names_only_chosen() => 0,
            "right" => (at.unwrap_or(0) + 1).min(options.len() - 1),
            "left" => at.unwrap_or(0).saturating_sub(1),
            _ => return false,
        };
        let option = options[next].clone();
        self.pick_option(row, &option);
        true
    }

    /// The selection the dialog would send, while the list shows the pick. A
    /// form's names an effort or a level only where the person chose one.
    pub fn selection(&self) -> Option<Selection> {
        let choice = self.shown_choice()?;
        if self
            .tier
            .as_ref()
            .is_some_and(|tier| !choice.service_tiers.contains(tier))
        {
            return None;
        }
        Some(Selection {
            provider: choice.provider.clone(),
            model: choice.model.clone(),
            variant: self.variant.clone().filter(|v| choice.variants.contains(v)),
            service_tier: self.tier.clone(),
        })
    }

    /// Whether the person picked something other than what is in use, and it
    /// isn't on its way.
    pub fn holds_a_pick(&self) -> bool {
        self.chosen && !self.sending && self.differs()
    }

    /// Whether the pick differs from what the Alfonso is already using.
    pub fn differs(&self) -> bool {
        self.selection().is_some_and(|to| Some(to) != self.current)
    }

    /// An Alfonso's runner is sent only a different selection the list
    /// shows, one change at a time. A form takes any pick the list shows, and
    /// so does the picker of a quick session while no change is out: the
    /// model it has only closes the dialog.
    pub fn can_change(&self) -> bool {
        match self.chooses {
            For::Alfonso => !self.sending && self.differs(),
            For::Form { .. } | For::ImportRetry | For::Order => self.selection().is_some(),
            For::Session => !self.sending && self.selection().is_some(),
        }
    }

    /// What the main button would act on now, if it takes a press.
    pub fn offered_change(&self) -> Option<Selection> {
        self.selection().filter(|_| self.can_change())
    }

    /// The change button's visible and spoken words, if the list has models.
    /// Unchanged, or with nothing picked in sight, it shows but takes no press.
    pub fn button(&self) -> Option<&'static str> {
        self.choices()?;
        Some(match self.chooses {
            For::Form { .. } | For::ImportRetry => USE,
            For::Order => ADD,
            For::Alfonso | For::Session if self.sending => CHANGING,
            For::Session => USE,
            For::Alfonso => CHANGE,
        })
    }

    /// The words under the list after a change could not be confirmed.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The picked selection, and the operation the input gate (`crate::gate`)
    /// must authorize before the change is sent. Nothing when the button
    /// takes no press.
    pub fn change(&self, agent: &str) -> Option<(Operation, Selection)> {
        if self.chooses != For::Alfonso {
            return None;
        }
        let to = self.offered_change()?;
        let operation = Operation {
            kind: "runner_head.set_model",
            target: agent.into(),
            choice: format!(
                "{}/{}:{}:{}",
                to.provider,
                to.model,
                to.variant.as_deref().unwrap_or(""),
                to.tier()
            ),
        };
        Some((operation, to))
    }

    /// Whether a change was sent whose answer hasn't come, or came as a
    /// refusal or as unknown.
    pub fn unsettled(&self) -> bool {
        self.sending || self.note.is_some()
    }

    /// What to draw once the gate has let the change through and it is sent.
    pub fn start(&mut self) {
        self.sending = true;
        self.note = None;
    }

    /// Records that the change could not be sent because there is no link.
    pub fn disconnected(&mut self) {
        self.sending = false;
        self.note = Some(DISCONNECTED.into());
    }

    /// How the change of a quick session's model stands now: whether one is
    /// on its way, and what became of the last one, where it changed nothing.
    pub fn stands(&mut self, sending: bool, note: Option<String>) {
        self.sending = sending;
        self.note = note;
    }

    /// Whether the model a quick session has is `current`.
    pub fn uses(&self, current: &Selection) -> bool {
        self.current.as_ref() == Some(current)
    }

    /// The model a quick session has now, which another window may have
    /// changed.
    pub fn has_now(&mut self, current: &Selection) {
        self.current = Some(current.clone());
    }

    /// Records a refusal, or returns the selection to show until the
    /// Alfonso's details are next read. The reply also says how Prefrontal
    /// rebuilds the Alfonso's tools and instructions for its later runs
    /// ([`Changed`]'s `refresh`); the dialog acts on none of that and starts
    /// no read.
    pub fn finish(&mut self, result: Result<Changed, Refused>) -> Option<Selection> {
        self.sending = false;
        match result {
            Ok(changed) => Some(changed.model),
            Err(Refused::Unsupported(words) | Refused::Declined(words)) => {
                self.note = Some(words);
                None
            }
            Err(Refused::Move(refusal)) => {
                self.note = Some(super::change_move::words("This Fonso", &refusal, None));
                None
            }
            Err(Refused::Unknown(words)) => {
                self.note = Some(format!(
                    "{words} The change may have gone through; press Change again to make sure."
                ));
                None
            }
        }
    }
}

/// Shows the selection the runner now holds until the details are read again.
pub fn apply(details: &mut AgentDetails, agent: &str, runner: String, model: Selection) {
    if let Some(read) = details.by_agent.get_mut(agent) {
        read.head = Some((runner, model));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(
        provider: &str,
        model: &str,
        variant: Option<&str>,
        tier: Option<&str>,
    ) -> Selection {
        Selection {
            provider: provider.into(),
            model: model.into(),
            variant: variant.map(Into::into),
            service_tier: tier.map(Into::into),
        }
    }

    fn reader(
        provider: &str,
        model: &str,
        variant: Option<&str>,
        default: Option<&str>,
    ) -> NextModel {
        NextModel {
            provider: provider.into(),
            model: model.into(),
            variant: variant.map(Into::into),
            default_variant: default.map(Into::into),
            service_tier: None,
        }
    }

    #[test]
    fn a_chats_model_line_names_the_provider_the_effort_and_an_unusual_tier() {
        let names = Names::new();
        let hosted = selection("anthropic", "claude-opus-5-5", Some("high"), Some("fast"));
        assert_eq!(
            chat_model(Some(&hosted), None, "claude-opus-5-5", &names),
            Some(ChatModel {
                provider: Some("Anthropic".into()),
                mark: Some(provider_mark("anthropic")),
                words: "Claude Opus 5.5 · high · fast".into(),
            })
        );
        // The usual tier is not named.
        let usual = selection(
            "claude-console",
            "claude-opus-5-5",
            Some("high"),
            Some("standard"),
        );
        assert_eq!(
            chat_model(Some(&usual), None, "", &names),
            Some(ChatModel {
                provider: Some("Claude Console".into()),
                mark: Some(provider_mark("claude-console")),
                words: "Claude Opus 5.5 · high".into(),
            })
        );
    }

    #[test]
    fn with_no_effort_chosen_the_runners_default_is_named_for_the_same_model_only() {
        let names = Names::new();
        let hosted = selection("openai", "gpt-6.2-sol", None, None);
        let same = reader("openai", "gpt-6.2-sol", None, Some("medium"));
        assert_eq!(
            chat_model(Some(&hosted), Some(&same), "", &names)
                .unwrap()
                .words,
            "GPT-6.2 Sol · medium (default)"
        );
        // The reader still names the model before a change: its default
        // says nothing about the model picked since.
        let other = reader("openai", "gpt-6.1-terra", None, Some("low"));
        assert_eq!(
            chat_model(Some(&hosted), Some(&other), "", &names)
                .unwrap()
                .words,
            "GPT-6.2 Sol"
        );
        // A chosen effort is never replaced by a default.
        let chosen = selection("openai", "gpt-6.2-sol", Some("xhigh"), None);
        assert_eq!(
            chat_model(Some(&chosen), Some(&same), "", &names)
                .unwrap()
                .words,
            "GPT-6.2 Sol · xhigh"
        );
    }

    #[test]
    fn the_reader_then_the_fleets_row_name_the_model_when_no_runner_record_does() {
        let names = Names::new();
        let read = reader("anthropic", "claude-opus-4-1", Some("thinking"), None);
        assert_eq!(
            chat_model_id(None, Some(&read), "something-older").as_deref(),
            Some("anthropic/claude-opus-4-1")
        );
        assert_eq!(
            chat_model(None, Some(&read), "something-older", &names),
            Some(ChatModel {
                provider: Some("Anthropic".into()),
                mark: Some(provider_mark("anthropic")),
                words: "Claude Opus 4.1 · thinking".into(),
            })
        );
        assert_eq!(
            chat_model(None, None, "claude-opus-5-5", &names),
            Some(ChatModel {
                provider: None,
                mark: None,
                words: "Claude Opus 5.5".into(),
            })
        );
        assert_eq!(chat_model(None, None, "", &names), None);
    }

    const NAMES_SAMPLE: &[u8] =
        include_bytes!("../../../../fixtures/phone-reader-model-names-v1/01-names.json");

    #[test]
    fn chat_model_uses_the_catalog_name_without_changing_provider_or_effort() {
        let hosted = selection(
            "anthropic-platform",
            "claude-sonnet-4-5:high",
            Some("xhigh"),
            None,
        );
        let names = model_names::names(NAMES_SAMPLE).unwrap();
        let row = chat_model(Some(&hosted), None, "", &names).unwrap();
        assert_eq!(row.words, "Claude Sonnet 4.5 (latest) · xhigh");
        assert_eq!(row.provider.as_deref(), Some("Anthropic Platform"));
    }

    #[test]
    fn chat_model_without_a_name_in_the_catalog_reads_as_words() {
        let hosted = selection("poe", "google/veo-3", None, None);
        let names = model_names::names(NAMES_SAMPLE).unwrap();
        let row = chat_model(Some(&hosted), None, "", &names).unwrap();
        assert_eq!(row.words, "Veo 3");
        assert_eq!(row.provider.as_deref(), Some("Poe"));
    }

    #[test]
    fn chat_model_unanswered_ids_read_like_the_phones_full_model_names() {
        let names = model_names::names(NAMES_SAMPLE).unwrap();
        for (provider, model, words) in [
            (
                "anthropic-platform",
                "claude-sonnet-4-5",
                "Claude Sonnet 4.5",
            ),
            ("openai", "openai/gpt-6.1-sol", "GPT-6.1 Sol"),
            ("openai", "GPT-6-1-sol", "GPT-6.1 Sol"),
            (
                "meta",
                "muse-spark-1.3-contributor",
                "Muse Spark 1.3 Contributor",
            ),
            ("", "kimi-k2", "Kimi K2"),
            (
                "workers-ai",
                "@cf/meta/llama-3.1-8b-instruct",
                "Llama 3.1 8b Instruct",
            ),
            (
                "fireworks",
                "accounts/fireworks/models/deepseek-v3",
                "Deepseek V3",
            ),
        ] {
            let hosted = selection(provider, model, None, None);
            assert_eq!(
                chat_model(Some(&hosted), None, "", &names).unwrap().words,
                words
            );
        }
    }

    #[test]
    fn chat_model_api_key_accounts_use_the_vendors_mark() {
        for (provider, id, letter) in [
            ("anthropic-platform", "anthropic", "A"),
            ("openai-platform", "openai", "O"),
            ("sakana", "sakana", "S"),
            ("--2api", "--2api", "2"),
            ("--", "--", "?"),
        ] {
            let hosted = selection(provider, "model", None, None);
            let mark = chat_model(Some(&hosted), None, "", &Names::new())
                .unwrap()
                .mark
                .unwrap();
            assert_eq!(mark.id, id, "mark for {provider}");
            assert_eq!(mark.letter, letter, "fallback letter for {provider}");
        }
    }

    use crate::wire::model_names::ModelName;

    fn choice(provider: &str, model: &str, billing: Billing) -> Choice {
        Choice {
            provider: provider.into(),
            model: model.into(),
            variants: vec!["low".into(), "medium".into(), "high".into()],
            default_variant: Some("high".into()),
            service_tiers: vec!["standard".into()],
            pin_only: false,
            billing,
        }
    }

    fn list(models: Vec<Choice>) -> Choices {
        Choices {
            catalog_version: "41".into(),
            empty_reason: None,
            runner_module: "thalamus-harness".into(),
            models,
        }
    }

    /// The sample: three providers on a plan and OpenRouter's
    /// models charged by the token, one of them named like a plan model.
    fn sample() -> Choices {
        use Billing::{PayPerToken as Paid, Subscription as Plan};
        list(vec![
            choice("openai", "gpt-5.5", Plan),
            choice("openai", "gpt-5.4", Plan),
            choice("openai", "gpt-5.4-mini", Plan),
            choice("anthropic", "claude-opus-5-5", Plan),
            choice("anthropic", "claude-sonnet-5-5", Plan),
            choice("google", "antigravity-claude-opus-5-5", Plan),
            choice("google", "antigravity-gemini-4-carbon", Plan),
            choice("openrouter", "google/gemini-4-carbon", Paid),
            choice("openrouter", "anthropic/claude-opus-5-5", Paid),
        ])
    }

    fn named(pairs: &[(&str, &str)]) -> Names {
        pairs
            .iter()
            .map(|(id, name)| {
                (
                    (*id).to_owned(),
                    Some(ModelName {
                        name: (*name).into(),
                        provider: None,
                        variant: None,
                    }),
                )
            })
            .collect()
    }

    /// The sample's catalog names for [`sample`].
    fn sample_names() -> Names {
        named(&[
            ("google/antigravity-claude-opus-5-5", "Claude Opus 5.5"),
            ("google/antigravity-gemini-4-carbon", "Gemini 4 Carbon"),
            ("openrouter/google/gemini-4-carbon", "Gemini 4 Carbon"),
            ("openrouter/anthropic/claude-opus-5-5", "Claude Opus 5.5"),
        ])
    }

    fn open(current: (&str, &str), choices: Choices) -> Picker {
        let mut picker = Picker::new(selection(
            current.0,
            current.1,
            Some("high"),
            Some("standard"),
        ));
        picker.show_choices(choices, &sample_names());
        picker
    }

    /// The lines as words: a heading's spoken label, or a model's
    /// provider id and name, with a check on the pick.
    fn lines(picker: &Picker) -> Vec<String> {
        (0..picker.line_count())
            .map(|at| match picker.line(at).unwrap() {
                Line::Group(group) => format!("# {}", group.spoken()),
                Line::Model(row) => format!(
                    "{} {}{}",
                    row.provider_id,
                    row.model,
                    if row.picked { " *" } else { "" }
                ),
            })
            .collect()
    }

    fn providers(picker: &Picker) -> Vec<String> {
        picker
            .providers()
            .iter()
            .map(|line| {
                format!(
                    "{} {}{}",
                    line.name,
                    line.count,
                    if line.active { " *" } else { "" }
                )
            })
            .collect()
    }

    fn picked(picker: &Picker) -> Option<String> {
        picker
            .selection()
            .map(|to| format!("{}/{}", to.provider, to.model))
    }

    #[test]
    fn an_unchanged_pick_shows_change_model_but_takes_no_press() {
        let pair: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/route-head-choices-v1/with-tiers.json"
        ))
        .unwrap();
        let choices =
            crate::wire::head_model::choices(&serde_json::to_vec(&pair["reply"]).unwrap()).unwrap();
        let mut picker = Picker::new(Selection {
            provider: "openai".into(),
            model: "pinned".into(),
            variant: Some("medium".into()),
            service_tier: Some("fast".into()),
        });
        picker.show_choices(choices, &Names::new());
        assert_eq!(picker.button(), Some(CHANGE));
        assert!(!picker.can_change());
        assert!(picker.change("example").is_none());
        picker.step(-1).unwrap();
        assert_eq!(picker.button(), Some(CHANGE));
        assert!(picker.can_change());
        assert!(picker.change("example").is_some());
        picker.start();
        assert_eq!(picker.button(), Some(CHANGING));
        assert!(!picker.can_change());
        assert!(picker.change("example").is_none());
    }

    /// While the model in use can't be used, the list picks nothing for the
    /// person: a pick made for them would look like the model in use.
    #[test]
    fn nothing_is_picked_while_the_model_in_use_is_gone_until_the_person_picks() {
        let mut picker = open(("deepseek", "deepseek-v4"), sample());
        assert!(picked(&picker).is_some(), "as every list does otherwise");
        assert!(picker.say_gone(Some(Gone::NotSignedIn)));
        assert!(!picker.say_gone(Some(Gone::NotSignedIn)));
        assert_eq!(picked(&picker), None);
        assert!(lines(&picker).iter().all(|line| !line.ends_with('*')));
        assert_eq!(picker.button(), Some(CHANGE));
        assert!(picker.offered_change().is_none());
        assert!(
            (0..picker.line_count()).all(|at| match picker.line(at).unwrap() {
                Line::Model(row) => !row.in_use,
                Line::Group(_) => true,
            })
        );

        // A new list and the filters pick none either.
        let mut fewer = sample();
        fewer.models.pop();
        assert!(picker.refresh_choices(fewer, &sample_names()));
        picker.show_paid(true);
        assert_eq!(picked(&picker), None);

        // The arrows begin at the first line, and a search picks its find.
        picker.step(1).unwrap();
        let first = picked(&picker).expect("the first model");
        assert!(picker.say_gone(None));
        assert_eq!(picked(&picker), Some(first), "the person's own pick stays");

        let mut picker = open(("deepseek", "deepseek-v4"), sample());
        picker.say_gone(Some(Gone::NotSignedIn));
        picker.find("sonnet");
        assert_eq!(
            picked(&picker).as_deref(),
            Some("anthropic/claude-sonnet-5-5")
        );
        // Known to work after all, the list shows as it does for any model.
        picker.find("");
        assert!(picker.say_gone(None));
        assert!(picked(&picker).is_some());
    }

    #[test]
    fn models_group_by_provider_and_billing_under_their_headings() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        assert!(!picker.paid_shown(), "a plan model in use: paid ones hide");
        assert_eq!(
            lines(&picker),
            [
                "# OpenAI, Subscription",
                "openai GPT-5.5 *",
                "openai GPT-5.4",
                "openai GPT-5.4 Mini",
                "# Anthropic, Subscription",
                "anthropic Claude Opus 5.5",
                "anthropic Claude Sonnet 5.5",
                "# Google, Subscription",
                "google Claude Opus 5.5",
                "google Gemini 4 Carbon",
            ]
        );
        assert_eq!(picker.heading_lines(), [0, 4, 7]);
        assert_eq!(
            providers(&picker),
            ["All providers 7 *", "OpenAI 3", "Anthropic 2", "Google 2"]
        );
        // The switch shows OpenRouter's under their own billing, and its
        // provider joins the list.
        assert!(picker.show_paid(true));
        assert_eq!(
            lines(&picker)[10..],
            [
                "# OpenRouter, Pay per token",
                "openrouter Gemini 4 Carbon",
                "openrouter Claude Opus 5.5",
            ]
        );
        assert_eq!(providers(&picker)[0], "All providers 9 *");
        assert_eq!(providers(&picker)[4], "OpenRouter 2");
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.5"));
    }

    #[test]
    fn free_and_unknown_billing_always_show_and_say_so() {
        let mut choices = sample();
        choices
            .models
            .push(choice("groq", "llama-4", Billing::Free));
        choices
            .models
            .push(choice("groq", "kimi-k3", Billing::Unknown));
        let picker = open(("openai", "gpt-5.5"), choices);
        assert!(!picker.paid_shown());
        assert_eq!(
            lines(&picker)[10..],
            [
                "# Groq, Free",
                "groq Llama 4",
                "# Groq, Billing unknown",
                "groq Kimi K3",
            ],
            "only a model marked pay-per-token hides"
        );
    }

    #[test]
    fn the_pay_per_token_switch_starts_on_for_a_paid_model_in_use_or_an_all_paid_list() {
        let picker = open(("openrouter", "google/gemini-4-carbon"), sample());
        assert!(picker.paid_shown(), "the paid model in use shows");
        assert_eq!(
            picked(&picker).as_deref(),
            Some("openrouter/google/gemini-4-carbon")
        );
        assert!(!picker.can_change());

        let mut all_paid = sample();
        all_paid.models.retain(pay_per_token);
        let picker = open(("openai", "gpt-5.5"), all_paid);
        assert!(picker.paid_shown(), "every model is paid: none would show");
        assert_eq!(
            picked(&picker).as_deref(),
            Some("openrouter/google/gemini-4-carbon")
        );

        // A model in use routing no longer lists says nothing of billing.
        let picker = open(("openai", "gone"), sample());
        assert!(!picker.paid_shown());
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.5"));
    }

    #[test]
    fn the_switch_turned_by_the_person_stays_turned_across_a_new_list() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        assert!(picker.show_paid(true));
        assert!(!picker.show_paid(true), "already shown");
        let mut fewer = sample();
        fewer.models.pop();
        assert!(picker.refresh_choices(fewer.clone(), &sample_names()));
        assert!(picker.paid_shown());
        assert!(picker.show_paid(false));
        let mut all_paid = fewer;
        all_paid.models.retain(pay_per_token);
        assert!(picker.refresh_choices(all_paid, &sample_names()));
        assert!(!picker.paid_shown(), "the person's choice holds");
        assert_eq!(picker.empty(), Some(Empty::OnlyPaid));

        // Untouched, a new list sets it again.
        let mut picker = open(("openai", "gpt-5.5"), sample());
        let mut all_paid = sample();
        all_paid.models.retain(pay_per_token);
        assert!(picker.refresh_choices(all_paid, &sample_names()));
        assert!(picker.paid_shown());
    }

    #[test]
    fn a_search_matches_names_raw_ids_and_providers_across_every_provider() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        assert!(picker.show_provider(Some("anthropic")));
        // The catalog's name.
        assert!(picker.find("gemini CARBON"));
        assert_eq!(providers(&picker), ["All providers 1 *", "Google 1"]);
        assert_eq!(lines(&picker)[1], "google Gemini 4 Carbon *");
        // The raw id, and the provider's id or name.
        picker.find("antigravity-claude");
        assert_eq!(lines(&picker)[1..], ["google Claude Opus 5.5 *"]);
        picker.find("goog");
        assert_eq!(providers(&picker), ["All providers 2 *", "Google 2"]);
        picker.find("openrouter/google");
        assert_eq!(picker.empty(), Some(Empty::OnlyPaid));
        picker.find("gpt-5.4-mini");
        assert_eq!(lines(&picker)[1..], ["openai GPT-5.4 Mini *"]);
    }

    #[test]
    fn a_search_that_finds_only_hidden_paid_models_blocks_the_change() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        picker.step(1);
        assert!(picker.can_change());
        picker.find("openrouter");
        assert_eq!(picker.empty(), Some(Empty::OnlyPaid));
        assert_eq!(picker.line_count(), 0);
        assert_eq!(providers(&picker), ["All providers 0 *"]);
        assert_eq!(picker.selection(), None);
        assert!(!picker.can_change());
        assert!(picker.change("example").is_none());
        assert!(picker.options(Options::Effort).is_none());
        assert_eq!(picker.step(1), None);
        // Showing them picks the first, which a press may then send.
        assert!(picker.show_paid(true));
        assert_eq!(picker.empty(), None);
        assert_eq!(
            picked(&picker).as_deref(),
            Some("openrouter/google/gemini-4-carbon")
        );

        picker.find("nothing like it");
        assert_eq!(picker.empty(), Some(Empty::NoMatch));
        assert_eq!(Empty::NoMatch.words(), NO_MATCH);
        assert!(picker.change("example").is_none());
    }

    #[test]
    fn a_pick_still_shown_stays_and_one_hidden_moves_to_the_first_shown() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        picker.step(1);
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.4"));
        picker.find("gpt");
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.4"));
        picker.find("claude");
        assert_eq!(
            picked(&picker).as_deref(),
            Some("anthropic/claude-opus-5-5"),
            "the first model the search shows"
        );
        assert!(picker.show_provider(Some("google")));
        assert_eq!(
            picked(&picker).as_deref(),
            Some("google/antigravity-claude-opus-5-5")
        );
        picker.find("");
        assert_eq!(providers(&picker)[0], "All providers 7 *");
        assert_eq!(
            picked(&picker).as_deref(),
            Some("google/antigravity-claude-opus-5-5"),
            "found again, the pick stays"
        );
        assert!(
            !picker.show_provider(Some("openrouter")),
            "hidden by the switch"
        );
        assert!(!picker.show_provider(None), "already all");
    }

    #[test]
    fn presses_pick_only_the_exact_model_shown() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        assert!(picker.pick_shown("google", "antigravity-gemini-4-carbon"));
        assert_eq!(
            picked(&picker).as_deref(),
            Some("google/antigravity-gemini-4-carbon")
        );
        assert!(
            !picker.pick_shown("openrouter", "google/gemini-4-carbon"),
            "hidden by the switch"
        );
        assert!(!picker.pick_shown("google", "gemini-4-carbon"), "not exact");
        picker.find("gpt");
        assert!(
            !picker.pick_shown("anthropic", "claude-opus-5-5"),
            "a row the search no longer shows"
        );
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.5"));
    }

    #[test]
    fn the_arrows_step_through_the_rows_shown_and_stop_at_either_end() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        assert_eq!(picker.step(-1), None, "already the first");
        assert_eq!(picker.step(1), Some(2), "the second model, after a heading");
        assert_eq!(picker.step(2), Some(5), "past the next heading");
        for _ in 0..10 {
            picker.step(1);
        }
        assert_eq!(
            picked(&picker).as_deref(),
            Some("google/antigravity-gemini-4-carbon")
        );
        assert_eq!(picker.step(1), None, "already the last");
        assert_eq!(picker.picked_line(), Some(9));
        // The provider list steps too, and stops at its ends.
        assert!(!picker.step_provider(-1));
        assert!(picker.step_provider(1));
        assert_eq!(providers(&picker)[1], "OpenAI 3 *");
        assert!(picker.step_provider(5));
        assert_eq!(providers(&picker)[3], "Google 2 *");
        assert!(!picker.step_provider(1));
    }

    #[test]
    fn a_new_list_keeps_the_exact_pick_and_the_provider_shown() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        assert!(picker.show_provider(Some("google")));
        picker.step(1);
        assert_eq!(
            picked(&picker).as_deref(),
            Some("google/antigravity-gemini-4-carbon")
        );
        let mut moved = sample();
        moved.models.insert(
            0,
            choice("anthropic", "claude-haiku-5", Billing::Subscription),
        );
        assert!(!picker.refresh_choices(picker_choices(&picker), &sample_names()));
        assert!(picker.refresh_choices(moved, &sample_names()));
        assert_eq!(
            picked(&picker).as_deref(),
            Some("google/antigravity-gemini-4-carbon"),
            "the same model, now at another place"
        );
        assert_eq!(providers(&picker)[3], "Google 2 *");
        // A list without the pick or the provider: all providers, first model.
        let mut gone = sample();
        gone.models.retain(|m| m.provider != "google");
        assert!(picker.refresh_choices(gone, &sample_names()));
        assert_eq!(providers(&picker)[0], "All providers 5 *");
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.5"));
    }

    fn picker_choices(picker: &Picker) -> Choices {
        match &picker.listed {
            Listed::Read(choices) => choices.clone(),
            _ => panic!("a list"),
        }
    }

    #[test]
    fn a_new_list_withdrawing_fast_cannot_send_the_hidden_fast_tier() {
        let mut old = sample();
        old.models[1].service_tiers.push("fast".into());
        let mut picker = open(("openai", "gpt-5.5"), old);
        picker.step(1);
        picker.pick_option(Options::Speed, "fast");
        assert_eq!(picker.selection().unwrap().tier(), "fast");
        assert!(picker.refresh_choices(sample(), &sample_names()));
        assert!(picker.options(Options::Speed).is_none());
        picker.pick_option(Options::Speed, "fast");
        let (_, to) = picker.change("agent-one").unwrap();
        assert_eq!(to.model, "gpt-5.4");
        assert_eq!(to.tier(), "standard", "no longer offered");
    }

    #[test]
    fn a_list_refresh_does_not_replace_an_implicit_effort_with_an_explicit_one() {
        let mut picker = Picker::new(selection("openai", "gpt-5.5", None, Some("standard")));
        picker.show_choices(sample(), &sample_names());
        let mut new = sample();
        new.models[0].service_tiers.push("fast".into());
        assert!(picker.refresh_choices(new, &sample_names()));
        assert!(picker.change("agent-one").is_none());
        assert!(picker.selection().unwrap().variant.is_none());
    }

    #[test]
    fn names_that_coincide_keep_exact_ids_apart_and_never_merge() {
        use Billing::Subscription as Plan;
        let choices = list(vec![
            choice("openai", "gpt-5.5", Plan),
            choice("openai-platform", "gpt-5.5", Plan),
            choice("openrouter", "google/gemini-4-carbon", Plan),
            choice("openrouter", "google/gemini-4-carbon:free", Plan),
            choice("custom", "a", Plan),
            choice("Custom", "a", Plan),
        ]);
        let names = named(&[
            ("openrouter/google/gemini-4-carbon", "Gemini 4 Carbon"),
            ("openrouter/google/gemini-4-carbon:free", "Gemini 4 Carbon"),
        ]);
        let mut picker = Picker::new(selection("openai", "gpt-5.5", None, None));
        picker.show_choices(choices, &names);
        assert_eq!(
            lines(&picker),
            [
                "# OpenAI, Subscription",
                "openai GPT-5.5 *",
                "# OpenAI Platform, Subscription",
                "openai-platform GPT-5.5",
                "# OpenRouter, Subscription",
                "openrouter Gemini 4 Carbon (google/gemini-4-carbon)",
                "openrouter Gemini 4 Carbon (google/gemini-4-carbon:free)",
                "# Custom (custom), Subscription",
                "custom A",
                "# Custom (Custom), Subscription",
                "Custom A",
            ]
        );
        assert_eq!(providers(&picker).len(), 6, "every provider id apart");
        assert!(picker.show_provider(Some("openai-platform")));
        assert_eq!(lines(&picker)[1..], ["openai-platform GPT-5.5 *"]);
        assert_eq!(
            picker.selection().unwrap().provider,
            "openai-platform",
            "the exact provider is sent"
        );
        picker.find("openai-platform");
        assert_eq!(
            providers(&picker),
            ["All providers 1 *", "OpenAI Platform 1"]
        );
    }

    #[test]
    fn rows_name_their_exact_ids_and_names_follow_the_catalog_as_it_answers() {
        let mut picker = open(("openai", "gpt-5.5"), sample());
        let Some(Line::Model(row)) = picker.line(1) else {
            panic!("the first model");
        };
        assert_eq!(row.exact(), "openai / gpt-5.5");
        assert_eq!(row.spoken(), "GPT-5.5, OpenAI, Subscription, in use");
        assert!(!picker.rename(&sample_names()), "nothing new");
        let names = named(&[("openai/gpt-5.5", "GPT-5.5 Thinking")]);
        assert!(picker.rename(&names));
        assert_eq!(lines(&picker)[1], "openai GPT-5.5 Thinking *");
        picker.find("thinking");
        assert_eq!(lines(&picker)[1..], ["openai GPT-5.5 Thinking *"]);
        // A catalog without a name for it: the exact id.
        let unnamed: Names = [("openai/gpt-5.4".to_owned(), None)].into();
        picker.find("");
        assert!(picker.rename(&unnamed));
        assert_eq!(lines(&picker)[2], "openai gpt-5.4");
        assert!(
            picker
                .catalog_ids()
                .contains(&"openrouter/google/gemini-4-carbon".into())
        );
    }

    #[test]
    fn a_long_list_draws_one_line_per_model_and_a_heading_per_group() {
        use Billing::{PayPerToken as Paid, Subscription as Plan};
        let mut models = vec![choice("openai", "gpt-5.5", Plan)];
        models
            .extend((0..120).map(|n| choice("openrouter", &format!("vendor/model-{n:03}"), Paid)));
        let mut picker = open(("openai", "gpt-5.5"), list(models));
        assert_eq!(picker.line_count(), 2);
        picker.show_paid(true);
        assert_eq!(picker.line_count(), 123);
        assert_eq!(picker.heading_lines(), [0, 2]);
        assert_eq!(providers(&picker)[2], "OpenRouter 120");
        picker.show_provider(Some("openrouter"));
        assert_eq!(picker.line_count(), 121);
        assert_eq!(
            picked(&picker).as_deref(),
            Some("openrouter/vendor/model-000")
        );
    }

    /// The idle round Model Runner recorded, as Occipital's samples in
    /// `fixtures/phone-reader-fallback-round-v2` serve it, with or without
    /// the provider's category.
    fn idle_round(category: Option<&str>) -> FallbackRound {
        FallbackRound {
            requested: "anthropic/claude-opus-5".into(),
            answered: "anthropic/claude-opus-4-8".into(),
            since_ms: 1_800_000_000_000,
            end: crate::wire::transcript::RoundEnd::Idle {
                until_ms: 1_800_000_300_000,
            },
            category: category.map(Into::into),
            remaining_replies: Some(9),
        }
    }

    #[test]
    fn a_fallback_line_names_the_model_answering_without_the_plans_effort() {
        let names = Names::new();
        let plan = selection("anthropic", "claude-opus-5", Some("xhigh"), Some("fast"));
        let round = idle_round(Some("cyber"));
        let line = chat_fallback(Some(&plan), None, "", Some(&round), &names).unwrap();
        assert_eq!(
            line.answering,
            ChatModel {
                provider: Some("Anthropic".into()),
                mark: Some(provider_mark("anthropic")),
                words: "Claude Opus 4.8".into(),
            }
        );
        assert_eq!(line.heading, "Claude Opus 4.8 is answering for now");
        assert_eq!(
            line.detail,
            "Claude Opus 5 refused a request. The plan hasn\u{2019}t changed."
        );
        assert_eq!(
            line.label(),
            "Fallback: Claude Opus 4.8. Choose the plan\u{2019}s model."
        );
        assert_eq!(
            line.description(),
            "Anthropic. Claude Opus 4.8 is answering for now. \
             Claude Opus 5 refused a request. The plan hasn\u{2019}t changed."
        );
        // Neither the plan's effort and speed, nor the provider's category,
        // nor when the round might end, is said anywhere.
        for words in [
            &line.answering.words,
            &line.heading,
            &line.detail,
            &line.label(),
            &line.description(),
        ] {
            for never in ["xhigh", "fast", "cyber", "idle", "until", "minute"] {
                assert!(!words.contains(never), "{words:?} says {never}");
            }
        }
        // The plan's own line still names its effort.
        assert_eq!(
            chat_model(Some(&plan), None, "", &names).unwrap().words,
            "Claude Opus 5 \u{b7} xhigh \u{b7} fast"
        );
    }

    #[test]
    fn a_round_without_a_category_keeps_to_what_is_known() {
        let names = Names::new();
        let plan = selection("anthropic", "claude-opus-5", None, None);
        for category in [None, Some("")] {
            let mut round = idle_round(None);
            round.category = category.map(Into::into).filter(|c: &String| !c.is_empty());
            let line = chat_fallback(Some(&plan), None, "", Some(&round), &names).unwrap();
            assert_eq!(line.heading, "Claude Opus 4.8 is answering for now");
            assert_eq!(line.detail, "The plan still uses Claude Opus 5.");
        }
    }

    #[test]
    fn a_round_shows_only_for_the_plan_it_stands_in_for() {
        let names = Names::new();
        let round = idle_round(Some("cyber"));
        // A plan changed to another model since: the round says nothing of it.
        let changed = selection("anthropic", "claude-sonnet-5", None, None);
        assert_eq!(
            chat_fallback(Some(&changed), None, "", Some(&round), &names),
            None
        );
        assert_eq!(shown_round(Some(&changed), None, "", Some(&round)), None);
        // The same model through another account is another plan.
        let other_account = selection("anthropic-platform", "claude-opus-5", None, None);
        assert_eq!(
            chat_fallback(Some(&other_account), None, "", Some(&round), &names),
            None
        );
        // No round, no badge.
        let plan = selection("anthropic", "claude-opus-5", None, None);
        assert_eq!(chat_fallback(Some(&plan), None, "", None, &names), None);
        // With no runner record, the reader's model is the plan.
        let read = reader("anthropic", "claude-opus-5", None, Some("high"));
        let line = chat_fallback(None, Some(&read), "", Some(&round), &names).unwrap();
        assert_eq!(line.answering.words, "Claude Opus 4.8", "no default effort");
        // The fleet's bare id names no provider, so it can't be matched.
        assert_eq!(
            chat_fallback(None, None, "claude-opus-5", Some(&round), &names),
            None
        );
    }

    #[test]
    fn a_fallback_line_names_its_models_as_the_catalog_does_and_marks_their_provider() {
        let mut names = Names::new();
        names.insert(
            "openai/gpt-6.1-sol".into(),
            Some(model_names::ModelName {
                name: "GPT-6.1 Sol".into(),
                provider: Some("OpenAI".into()),
                variant: Some("thinking".into()),
            }),
        );
        names.insert("anthropic/claude-opus-5".into(), None);
        let plan = selection("anthropic", "claude-opus-5", None, None);
        let round = FallbackRound {
            answered: "openai/gpt-6.1-sol".into(),
            ..idle_round(Some("cyber"))
        };
        let line = chat_fallback(Some(&plan), None, "", Some(&round), &names).unwrap();
        assert_eq!(line.answering.words, "GPT-6.1 Sol");
        assert_eq!(line.answering.provider.as_deref(), Some("OpenAI"));
        assert_eq!(line.answering.mark, Some(provider_mark("openai")));
        // The catalog says it has no name for the plan's model: its id.
        assert_eq!(
            line.detail,
            "anthropic/claude-opus-5 refused a request. The plan hasn\u{2019}t changed."
        );
        // An id with no provider before it names no provider and no mark.
        let bare = FallbackRound {
            answered: "kimi-k2".into(),
            ..idle_round(None)
        };
        let line = chat_fallback(Some(&plan), None, "", Some(&bare), &names).unwrap();
        assert_eq!(line.answering.provider, None);
        assert_eq!(line.answering.mark, None);
        assert_eq!(line.answering.words, "Kimi K2");
    }

    /// A picker for a form that holds `held`, on the sample's list.
    fn form_picker(held: Option<Selection>, options: bool) -> Picker {
        Picker::for_form(held, options, Offers::Listed(&sample()), &sample_names())
    }

    /// The `model` a quick session's request names for the pick.
    fn requested(picker: &Picker) -> serde_json::Value {
        use crate::wire::quick_sessions::{Open, open};
        let model = picker.selection().expect("a pick");
        let request = open(
            &Open {
                runner: "broca",
                harness: "broca",
                text: "Hello",
                client_message_id: "message",
                model: &model,
                persona: "persona",
                project_id: Some("project"),
                folder: None,
            },
            "key",
        );
        request.params()["model"].clone()
    }

    #[test]
    fn a_form_opens_on_the_model_it_holds_and_can_keep_it() {
        let held = selection("anthropic", "claude-sonnet-5-5", None, None);
        let picker = form_picker(Some(held.clone()), true);
        let row = picker.picked_row().unwrap();
        assert_eq!(row.model_id, "claude-sonnet-5-5");
        assert!(row.picked && !row.in_use, "nothing is in use yet");
        assert!(!row.spoken().contains("in use"));
        assert_eq!(picker.picked_line(), Some(6));
        assert_eq!(picker.button(), Some(USE));
        assert_eq!(picker.offered_change(), Some(held), "also unchanged");
        assert!(picker.change("agent").is_none(), "no Fonso is changed");

        // A form that holds none starts on the first model shown.
        let picker = form_picker(None, true);
        assert_eq!(picked(&picker).as_deref(), Some("openai/gpt-5.5"));
        assert!(picker.offered_change().is_some());
    }

    #[test]
    fn a_form_sends_only_the_effort_and_the_level_the_person_chose() {
        let mut list = sample();
        list.models[1].service_tiers.push("fast".into());
        let held = selection("openai", "gpt-5.5", None, None);
        let mut picker = Picker::for_form(Some(held), true, Offers::Listed(&list), &sample_names());
        assert_eq!(picker.options(Options::Effort).unwrap().1, "");
        assert!(picker.pick_shown("openai", "gpt-5.4"));
        assert_eq!(
            requested(&picker),
            serde_json::json!({"provider": "openai", "model": "gpt-5.4"}),
            "the model's own default effort isn't put in for the person"
        );
        assert_eq!(chosen_words(&picker.selection().unwrap()), None);

        assert!(picker.option_key(Options::Effort, "right"));
        assert_eq!(picker.options(Options::Effort).unwrap().1, "low");
        picker.pick_option(Options::Effort, "high");
        assert_eq!(picker.options(Options::Speed).unwrap().1, "standard");
        picker.pick_option(Options::Speed, "fast");
        assert_eq!(
            requested(&picker),
            serde_json::json!({
                "provider": "openai", "model": "gpt-5.4",
                "variant": "high", "service_tier": "fast",
            })
        );
        let chosen = picker.selection().unwrap();
        assert_eq!(chosen_words(&chosen).as_deref(), Some("High \u{b7} Fast"));

        // Opened again, the form's own choice shows.
        let mut again = Picker::for_form(
            Some(chosen.clone()),
            true,
            Offers::Listed(&list),
            &sample_names(),
        );
        assert_eq!(again.offered_change(), Some(chosen));
        // The usual level is the one a request that names none gets.
        again.pick_option(Options::Speed, "standard");
        assert_eq!(again.selection().unwrap().service_tier, None);
        // An effort the next model doesn't have goes, with none in its place.
        list.models[2].variants = vec!["max".into()];
        assert!(!again.holds(Offers::Listed(&list)));
        assert!(again.refresh_choices(Offers::Listed(&list).choices(), &sample_names()));
        assert!(again.holds(Offers::Listed(&list)));
        assert!(again.pick_shown("openai", "gpt-5.4-mini"));
        assert_eq!(again.selection().unwrap().variant, None);
    }

    #[test]
    fn a_quick_sessions_picker_opens_on_its_model_and_waits_for_its_change() {
        let held = selection("openai", "gpt-5.4", Some("high"), None);
        let mut picker = Picker::for_session(held.clone());
        assert!(matches!(picker.notice(), Some(Notice::Quiet(_))));
        assert!(picker.button().is_none(), "nothing to press before a list");
        assert!(picker.refresh_choices(sample(), &sample_names()));
        let row = picker.picked_row().unwrap();
        assert!(row.model_id == "gpt-5.4" && row.in_use);
        assert_eq!(picker.options(Options::Effort).unwrap().1, "high");
        assert_eq!(picker.button(), Some(USE));
        assert_eq!(
            picker.offered_change(),
            Some(held.clone()),
            "also unchanged"
        );
        assert!(picker.change("agent").is_none(), "no Fonso is changed");

        // As in a form, no effort is put in for the person.
        assert!(picker.pick_shown("anthropic", "claude-sonnet-5-5"));
        let to = picker.selection().unwrap();
        assert_eq!(to.service_tier, None);
        picker.stands(true, None);
        assert_eq!(picker.button(), Some(CHANGING));
        assert_eq!(picker.offered_change(), None, "one change at a time");
        picker.stands(false, Some("Not now.".into()));
        assert_eq!(picker.note(), Some("Not now."));
        assert_eq!(picker.offered_change(), Some(to.clone()), "the pick stays");
        // Another window changed it: the mark moves, the pick stays.
        assert!(picker.uses(&held));
        picker.has_now(&to);
        assert!(picker.uses(&to) && picker.picked_row().unwrap().in_use);

        // A read that failed is told only where there is no list.
        assert!(picker.says_failed("No list."));
        let mut empty = Picker::for_session(held);
        assert!(!empty.says_failed("No list."));
        empty.read_failed("No list.");
        assert!(empty.says_failed("No list."));
    }

    #[test]
    fn a_form_whose_request_names_no_effort_offers_none() {
        let offered: Vec<Offered> = crate::panes::details_dialog::harness::offered(sample());
        let held = selection("openai", "gpt-5.4", Some("high"), Some("fast"));
        let mut picker =
            Picker::for_form(Some(held), false, Offers::Named(&offered), &sample_names());
        assert!(!picker.has_options());
        assert!(picker.options(Options::Effort).is_none());
        assert!(picker.options(Options::Speed).is_none());
        assert_eq!(
            picker.selection(),
            Some(selection("openai", "gpt-5.4", None, None))
        );
        assert!(picker.holds(Offers::Named(&offered)));
        assert!(!picker.holds(Offers::Named(&offered[1..])));
        assert!(picker.refresh_choices(Offers::Named(&offered[1..]).choices(), &sample_names()));
        assert_eq!(
            picked(&picker).as_deref(),
            Some("openai/gpt-5.4"),
            "a new list keeps the pick it still holds"
        );
    }

    /// A list that a setting's schema gives names its models itself, ahead of
    /// the catalog, and says nothing of what they cost.
    #[test]
    fn a_list_with_titles_of_its_own_reads_by_them_and_says_no_billing() {
        use crate::panes::settings::models::Offer;
        let offer = |model: &str, title: Option<&str>| Offer {
            provider: "openai".into(),
            model: model.into(),
            billing: Billing::Unknown,
            title: title.map(str::to_owned),
        };
        let offers = [
            offer("gpt-5.4", Some("The setting's name")),
            offer("x", None),
        ];
        let mut listing = Listing::unpriced();
        listing.rename(&offers, &sample_names());
        listing.refilter(&offers);
        assert!(!listing.priced());
        let group = listing.group(&offers, 0).unwrap();
        assert_eq!(
            (group.billing_words(), group.spoken()),
            (None, "OpenAI".into())
        );
        let name = |at: usize| listing.label(at).unwrap().1.to_owned();
        assert_eq!([name(0), name(1)], ["The setting's name", "X"]);
        listing.search("setting's gpt-5.4");
        listing.refilter(&offers);
        assert_eq!(listing.rows(), [0], "found by its title and by its id");

        let mut priced = Listing::exact();
        priced.rename(&offers, &sample_names());
        priced.refilter(&offers);
        let group = priced.group(&offers, 0).unwrap();
        assert_eq!(group.spoken(), "OpenAI, Billing unknown");
    }

    #[test]
    fn the_paid_switch_starts_on_where_the_form_holds_a_paid_model() {
        let paid = selection("openrouter", "google/gemini-4-carbon", None, None);
        let picker = form_picker(Some(paid), true);
        assert!(picker.paid_shown());
        assert_eq!(
            picked(&picker).as_deref(),
            Some("openrouter/google/gemini-4-carbon")
        );
        let plan = selection("openai", "gpt-5.5", None, None);
        assert!(!form_picker(Some(plan), true).paid_shown());
    }

    #[test]
    fn a_forms_picker_names_what_runs_the_chat_and_where() {
        assert_eq!(
            choose_subtitle("opencode2", Some("mac-garden")),
            "OpenCode 2 on mac-garden"
        );
        assert_eq!(choose_subtitle("broca", None), "Model Runner");
    }
}
