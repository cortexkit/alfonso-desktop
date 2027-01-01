//! What each Fonso of the import can run: routing's lists, the model a Fonso
//! starts on, and the person's pick with its effort and speed. A pick stays
//! exactly as it was made. Once the list no longer offers it, the person
//! chooses again, and nothing takes its place by itself.

use subc_client_rs::CatalogList;

use super::{Alfonso, BTreeMap, Setup};
use crate::panes::details_dialog::harness::{Label, Offered, label, offered as named};
use crate::panes::import049::{declares, runner_of};
use crate::panes::model_dialog::{Offers, chosen_model_words};
use crate::panes::paid_fold;
use crate::wire::head_model::{Billing, Choices, EmptyReason, STANDARD, Selection};
use crate::wire::import_run::{MODEL_SERVICE_TIER, RetryModel};
use crate::wire::model_names::Names;

/// In the Model field while the person has to choose ([`has_to_choose`]).
pub const CHOOSE_MODEL: &str = "Choose a model\u{2026}";

/// Whether an import can name a model's speed: only where the Prefrontal in
/// `catalog` declares that it takes one.
pub fn speeds_offered(catalog: &CatalogList) -> bool {
    declares(catalog, crate::wire::is_prefrontal, MODEL_SERVICE_TIER)
}

/// Routing's list for one harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listing {
    InFlight,
    Read(List),
    /// Routing's reason, or why it couldn't be reached.
    Failed(String),
}

/// The models of a list, each with its efforts and speeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    choices: Choices,
    names: Vec<Offered>,
}

impl List {
    /// Retrying replaces only the model and effort. Keep routing’s list, but
    /// don’t offer a speed that the retry request can’t carry.
    pub fn retry_choices(&self) -> Choices {
        let mut choices = self.choices.clone();
        for choice in &mut choices.models {
            choice.service_tiers.clear();
        }
        choices
    }

    pub fn offers_retry(&self, wanted: &RetryModel) -> bool {
        place(self, &retry_selection(wanted)).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn empty_reason(&self) -> Option<EmptyReason> {
        self.choices.empty_reason.clone()
    }

    /// Whether it is empty because routing may not see some keys.
    pub fn keys_withheld(&self) -> bool {
        self.choices.withheld().is_some()
    }

    /// Where the model stands that a Fonso starts on before the person picks
    /// one: a model that a subscription covers before one paid per use. A free
    /// one is never taken for them, since it may answer only in the program
    /// that offers it.
    fn first(&self) -> Option<usize> {
        let free = |at: &usize| self.names[*at].billing == Billing::Free;
        let places: Vec<usize> = (0..self.names.len()).filter(|at| !free(at)).collect();
        paid_fold::first(places.len(), |at| self.names[places[at]].paid()).map(|at| places[at])
    }

    /// Whether it leaves such a Fonso without a model.
    pub fn starts_none(&self) -> bool {
        self.first().is_none()
    }
}

impl Listing {
    /// A list that offers nothing.
    pub const EMPTY: Self = Self::Read(List {
        choices: Choices {
            catalog_version: String::new(),
            empty_reason: None,
            runner_module: String::new(),
            models: Vec::new(),
        },
        names: Vec::new(),
    });

    /// Routing's answer. Without `speeds` the import can't name one, so none
    /// but the usual is left to pick.
    pub fn read(mut choices: Choices, speeds: bool) -> Self {
        if !speeds {
            for choice in &mut choices.models {
                choice.service_tiers.retain(|tier| tier == STANDARD);
            }
        }
        Self::Read(List {
            names: named(choices.clone()),
            choices,
        })
    }

    /// A list of models that have no efforts or speeds.
    pub fn plain(models: &[Offered]) -> Self {
        Self::read(Offers::Named(models).choices(), false)
    }
}

/// Routing's model lists, by the harness an Alfonso runs on.
pub type Models = BTreeMap<String, Listing>;

pub fn retry_selection(model: &RetryModel) -> Selection {
    Selection {
        variant: model.variant.clone(),
        ..Selection::plain(&model.provider, &model.model)
    }
}

/// The failed effort may no longer be on the list, but the model’s label and
/// billing still apply. If the model is gone too, the row can name only its id.
pub fn retry_label(
    models: &Models,
    harness: &str,
    model: &RetryModel,
    names: &Names,
    effort: bool,
) -> Label {
    let listing = models.get(harness);
    let mut label = match listing {
        Some(Listing::Read(list)) => list
            .names
            .iter()
            .position(|one| one.model.provider == model.provider && one.model.model == model.model)
            .and_then(|at| label(&list.names, at, names)),
        _ => None,
    }
    .unwrap_or_else(|| Label {
        name: model.model.clone(),
        detail: None,
    });
    if effort {
        label.name = chosen_model_words(label.name, &retry_selection(model));
    }
    label
}

/// A sign-in made away from the sheet can make a previously empty list
/// usable. Reopen just those reads on return, never on every frame. Keep a
/// good list (and its selection) or a read that's still in flight.
pub fn revisit_models(models: &mut Models) -> bool {
    let before = models.len();
    models.retain(|_, list| match list {
        Listing::Failed(_) => false,
        Listing::Read(rows) => !rows.is_empty(),
        Listing::InFlight => true,
    });
    models.len() != before
}

fn list<'a>(models: &'a Models, alfonso: &Alfonso) -> Option<&'a List> {
    match models.get(runs_on(alfonso)?) {
        Some(Listing::Read(list)) => Some(list),
        _ => None,
    }
}

/// The model an Alfonso starts on: the person's pick while it is offered.
/// Before they pick one it is the list's first ([`List::first`]).
pub fn model(models: &Models, alfonso: &Alfonso) -> Option<Selection> {
    let list = list(models, alfonso)?;
    let picked = model_for_picker(models, alfonso)?;
    Some(list.choices.with_recommended_effort(picked))
}

/// The picker edits the choice, not the recommendation the form supplies.
pub fn model_for_picker(models: &Models, alfonso: &Alfonso) -> Option<Selection> {
    let list = list(models, alfonso)?;
    match &alfonso.model {
        Some(picked) => place(list, picked).map(|_| picked.clone()),
        None => Some(plain_at(list, list.first()?)),
    }
}

fn plain_at(list: &List, at: usize) -> Selection {
    let one = &list.names[at].model;
    Selection::plain(&one.provider, &one.model)
}

/// Where `list` offers exactly `wanted`, with its effort and speed. It is
/// found by provider and model, never by the name shown.
fn place(list: &List, wanted: &Selection) -> Option<usize> {
    let offers = |offered: &[String], picked: &Option<String>| {
        picked.as_ref().is_none_or(|one| offered.contains(one))
    };
    list.choices.models.iter().position(|choice| {
        choice.provider == wanted.provider
            && choice.model == wanted.model
            && offers(&choice.variants, &wanted.variant)
            && offers(&choice.service_tiers, &wanted.service_tier)
    })
}

/// Whether the person has to choose from the list: their pick isn't offered
/// any more and other models are, or it has only free ones.
pub fn has_to_choose(models: &Models, alfonso: &Alfonso) -> bool {
    model(models, alfonso).is_none() && list(models, alfonso).is_some_and(|list| !list.is_empty())
}

/// The model an Alfonso starts on, as its Model field names it.
pub fn model_label(models: &Models, alfonso: &Alfonso, names: &Names) -> Option<Label> {
    let list = list(models, alfonso)?;
    let model = model(models, alfonso)?;
    let mut label = label(&list.names, place(list, &model)?, names)?;
    label.name = chosen_model_words(label.name, &model);
    Some(label)
}

/// The routing harnesses whose model lists the pages need.
pub fn models_needed(setup: &Setup) -> Vec<&'static str> {
    let mut needed: Vec<&'static str> = Vec::new();
    for alfonso in setup.projects.iter().flat_map(|project| &project.alfonsos) {
        if let Some(runs) = runs_on(alfonso)
            && !needed.contains(&runs)
        {
            needed.push(runs);
        }
    }
    needed
}

/// The models offered to `alfonso`; none until the list is read.
pub fn offers<'a>(models: &'a Models, alfonso: &Alfonso) -> Option<&'a Choices> {
    list(models, alfonso).map(|list| &list.choices)
}

/// The harness `alfonso` will run on, by the name routing knows it by.
pub fn runs_on(alfonso: &Alfonso) -> Option<&'static str> {
    runner_of(&alfonso.chat.harness).map(|(_, runs)| runs)
}

/// Picks exactly `wanted` for `alfonso`, while it is offered. False when
/// nothing changed.
pub fn pick(models: &Models, alfonso: &mut Alfonso, wanted: &Selection) -> bool {
    let offered = list(models, alfonso).is_some_and(|list| place(list, wanted).is_some());
    if !offered || alfonso.model.as_ref() == Some(wanted) {
        return false;
    }
    alfonso.model = Some(wanted.clone());
    true
}
