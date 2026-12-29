//! What one model choice in Settings holds besides the setting it was
//! opened on: the attempt at listing the models Routing offers, what the
//! person typed and filtered, and the model they picked. Only the current
//! attempt's models are ever offered, and the pick is always one of the
//! models in sight that the setting can take. Nothing is picked for the
//! person: a choice starts with no pick, and a pick a filter hides is
//! dropped, never moved to another model. The search, the provider filter
//! and the pay-per-token switch are the Fonso's model dialog's own
//! ([`Listing`]), so both lists find, group and count models alike.
//!
//! A setting that lists its own models offers exactly those, and Routing is
//! never asked about them. One that takes a single provider's offers that
//! provider's part of what Routing lists.

use alfonso_core::panes::model_dialog::{Empty, Group, Listing, Place, Provider};
use alfonso_core::panes::settings::editing::model_keys::Restriction;
use alfonso_core::panes::settings::models::kinds::Kind;
use alfonso_core::panes::settings::models::{Attempt, Offer, Outcome, Settled};
use alfonso_core::wire::model_names::Names;

#[derive(Clone)]
pub(super) struct Choice {
    /// What the setting takes, and so where its models come from.
    kind: Kind,
    /// Unanswered for good where the setting lists its own models.
    attempt: Attempt,
    /// Each model of the attempt once, for a setting that stores a model's
    /// id alone and names no provider. Empty for any other setting, and
    /// until the attempt has settled.
    once: Vec<Offer>,
    /// Why each of the attempt's models can't be picked, in the attempt's
    /// order. Empty until the attempt has settled and the setting's rules
    /// have been applied to its models.
    restrictions: Vec<Option<Restriction>>,
    query: String,
    /// The search, the provider filter and the pay-per-token switch, and
    /// the lines they leave in sight.
    listing: Listing,
    /// The exact provider and model picked.
    pick: Option<(String, String)>,
    /// An exact value from this task's answer, not a suffix inferred from an id.
    effort: Option<String>,
    /// Counts each change to what a press may act on: the list, the
    /// filters, the pick and what the setting's rules allow. A press that
    /// carries an older count was made on something no longer shown.
    generation: u64,
    /// Counts each time the models were named again, which changes their
    /// lines but nothing a press acts on.
    renamed: u64,
}

/// The models a setting of this kind offers: its own, or its part of what
/// Routing listed.
fn offered<'a>(kind: &'a Kind, attempt: &'a Attempt, once: &'a [Offer]) -> &'a [Offer] {
    match kind {
        Kind::Id => once,
        Kind::Any => attempt.offers(),
        Kind::Closed(offers) => offers,
        Kind::Of(provider) => attempt.offers_of(provider),
    }
}

impl Choice {
    pub(super) fn new(kind: Kind) -> Self {
        Self {
            attempt: Attempt::start(),
            once: Vec::new(),
            restrictions: Vec::new(),
            query: String::new(),
            listing: match kind {
                Kind::Any | Kind::Of(_) => Listing::exact(),
                Kind::Closed(_) => Listing::unpriced(),
                Kind::Id => Listing::once(),
            },
            kind,
            pick: None,
            effort: None,
            generation: 0,
            renamed: 0,
        }
    }

    pub(super) fn kind(&self) -> &Kind {
        &self.kind
    }

    pub(super) fn for_task(consumer: String) -> Self {
        Self {
            attempt: Attempt::for_task(consumer),
            ..Self::new(Kind::Any)
        }
    }

    pub(super) fn consumer(&self) -> Option<&str> {
        self.attempt.consumer()
    }

    pub(super) fn take_task(
        &mut self,
        id: u64,
        answer: Option<alfonso_core::wire::ladder_choices::Choices>,
    ) -> bool {
        if !self.attempt.settle_task(id, answer) {
            return false;
        }
        self.listing.paid_at_first(self.attempt.offers(), None);
        self.generation += 1;
        true
    }

    pub(super) fn efforts(&self) -> Option<&[alfonso_core::wire::ladder_choices::Choice]> {
        self.attempt.efforts(self.picked_at()?)
    }

    pub(super) fn step_effort(&mut self, by: isize) -> bool {
        let Some(levels) = self.efforts() else {
            return false;
        };
        let Some(at) = levels
            .iter()
            .position(|choice| Some(&choice.value) == self.effort.as_ref())
        else {
            return false;
        };
        let next = at.saturating_add_signed(by).min(levels.len() - 1);
        self.choose_effort(&levels[next].value.clone())
    }

    pub(super) fn choose_effort(&mut self, value: &str) -> bool {
        if self.effort.as_deref() == Some(value)
            || !self
                .efforts()
                .is_some_and(|choices| choices.iter().any(|c| c.value == value))
        {
            return false;
        }
        self.effort = Some(value.to_owned());
        self.generation += 1;
        true
    }

    /// The provider whose models alone are offered, where the setting names
    /// one by where it stands.
    pub(super) fn only(&self) -> Option<&str> {
        match &self.kind {
            Kind::Of(provider) => Some(provider),
            Kind::Any | Kind::Closed(_) | Kind::Id => None,
        }
    }

    /// Whether the list tells its models' providers apart, with a list of
    /// them beside it.
    pub(super) fn by_provider(&self) -> bool {
        matches!(self.kind, Kind::Any | Kind::Closed(_)) && !self.speech()
    }

    fn speech(&self) -> bool {
        matches!(&self.kind, Kind::Closed(offers) if offers.iter().any(|offer| offer.provider.is_empty()))
    }

    /// Whether the list says how its models are paid for.
    pub(super) fn priced(&self) -> bool {
        self.listing.priced()
    }

    /// What the setting stores for the model picked.
    pub(super) fn picked_value(&self) -> Option<String> {
        if self.consumer().is_some() {
            let value = self.effort.as_ref()?;
            return self
                .efforts()?
                .iter()
                .find(|c| c.value == *value)
                .map(|c| c.value.clone());
        }
        self.picked().map(|offer| self.kind.written(offer))
    }

    /// What the setting would store for each model offered, in their order.
    pub(super) fn values(&self) -> Vec<String> {
        self.offers()
            .iter()
            .map(|offer| self.kind.written(offer))
            .collect()
    }

    /// Whether every model offered is known, so one can be picked.
    pub(super) fn settled(&self) -> bool {
        matches!(self.kind, Kind::Closed(_)) || self.attempt.settled()
    }

    pub(super) fn attempt(&self) -> u64 {
        self.attempt.id()
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) fn query(&self) -> &str {
        &self.query
    }

    pub(super) fn outcome(&self) -> Outcome<'_> {
        match &self.kind {
            Kind::Any | Kind::Id => self.attempt.outcome(),
            Kind::Closed(offers) => Outcome::Listed(offers),
            Kind::Of(provider) => self.attempt.outcome_of(provider),
        }
    }

    /// Whether a request of the attempt is still unanswered.
    pub(super) fn waiting(&self) -> bool {
        !self.settled()
    }

    /// The models offered, in the order they are listed.
    pub(super) fn offers(&self) -> &[Offer] {
        offered(&self.kind, &self.attempt, &self.once)
    }

    /// The models in sight, by their place in [`Self::offers`], in the
    /// order the list draws them.
    #[cfg(test)]
    pub(super) fn shown(&self) -> &[usize] {
        self.listing.rows()
    }

    pub(super) fn restriction(&self, at: usize) -> Option<Restriction> {
        self.restrictions.get(at).copied().flatten()
    }

    /// Whether the setting's rules still have to be applied to the models
    /// of an attempt that has settled.
    pub(super) fn needs_rules(&self) -> bool {
        self.settled() && self.restrictions.len() != self.offers().len()
    }

    /// Starts listing the models again. Nothing the earlier attempt listed
    /// stays, the pick included; what the person typed does.
    pub(super) fn try_again(&mut self) {
        self.attempt = self
            .consumer()
            .map_or_else(Attempt::start, |id| Attempt::for_task(id.to_owned()));
        self.effort = None;
        self.once.clear();
        self.restrictions.clear();
        self.pick = None;
        self.listing.search(&self.query);
        self.generation += 1;
        self.relist();
    }

    /// Takes one runner's answer. An answer for an earlier attempt changes
    /// nothing; the return says whether this one counted. Once both have
    /// settled, the pay-per-token switch starts as the Fonso's model dialog
    /// starts it for a model not in use, unless the person turned it.
    pub(super) fn take(&mut self, attempt: u64, runner: &str, settled: Settled) -> bool {
        if !self.attempt.settle(attempt, runner, settled) {
            return false;
        }
        if self.attempt.settled() {
            if self.kind == Kind::Id {
                self.once = self.attempt.offers_once();
            }
            self.listing
                .paid_at_first(offered(&self.kind, &self.attempt, &self.once), None);
        }
        self.generation += 1;
        true
    }

    /// The setting's rules for each of the attempt's models, in its order.
    /// A pick the rules no longer allow is dropped. Says whether anything
    /// changed.
    pub(super) fn apply_rules(&mut self, restrictions: Vec<Option<Restriction>>) -> bool {
        if restrictions == self.restrictions {
            return false;
        }
        self.restrictions = restrictions;
        self.generation += 1;
        self.relist();
        true
    }

    /// Shows the models whose provider, name or exact id hold every word
    /// typed, across every provider. Says whether anything changed.
    pub(super) fn find(&mut self, query: &str) -> bool {
        if self.query == query {
            return false;
        }
        query.clone_into(&mut self.query);
        self.listing.search(query);
        self.generation += 1;
        self.relist();
        true
    }

    /// Shows only `provider`'s models, or every provider's, when the
    /// search and the switch leave it any.
    pub(super) fn show_provider(&mut self, provider: Option<&str>) -> bool {
        if !self
            .listing
            .choose_provider(offered(&self.kind, &self.attempt, &self.once), provider)
        {
            return false;
        }
        self.generation += 1;
        self.relist();
        true
    }

    /// Moves the provider shown `by` lines through the list of providers.
    pub(super) fn step_provider(&mut self, by: isize) -> bool {
        match self.listing.provider_after(self.offers(), by) {
            Some(next) => self.show_provider(next.as_deref()),
            None => false,
        }
    }

    /// Turns the pay-per-token switch.
    pub(super) fn show_paid(&mut self, shown: bool) -> bool {
        if !self.listing.turn_paid(shown) {
            return false;
        }
        self.generation += 1;
        self.relist();
        true
    }

    /// Whether models charged by the token show: as the person set the
    /// switch, else only when every model listed is charged by the token,
    /// so the list isn't empty.
    pub(super) fn paid_shown(&self) -> bool {
        self.listing.paid_shown()
    }

    /// Names the models again from `names`, after the list or the names
    /// changed, and works out the models in sight, which a search finds by
    /// those names. Says whether a name, what is in sight or the pick
    /// changed.
    pub(super) fn refilter(&mut self, names: &Names) -> bool {
        let renamed = self
            .listing
            .rename(offered(&self.kind, &self.attempt, &self.once), names);
        if renamed {
            self.renamed += 1;
        }
        self.relist() || renamed
    }

    /// Changes whenever any line of the list would read otherwise.
    pub(super) fn version(&self) -> (u64, u64) {
        (self.generation, self.renamed)
    }

    /// Works out the models in sight again, after the filters, the list or
    /// the rules changed. A pick no longer in sight, or no longer allowed,
    /// is dropped. Says whether what is in sight or the pick changed.
    fn relist(&mut self) -> bool {
        let before = self.listing.rows().to_vec();
        self.listing
            .refilter(offered(&self.kind, &self.attempt, &self.once));
        if self.speech() {
            self.listing
                .group_speech(offered(&self.kind, &self.attempt, &self.once));
        }
        let mut changed = before != self.listing.rows();
        if self.pick.is_some() && self.picked_at().is_none() {
            self.pick = None;
            self.generation += 1;
            changed = true;
        }
        changed
    }

    /// Whether the model at `at` of the list is in sight and the setting
    /// can take it.
    fn pickable(&self, at: usize) -> bool {
        self.restrictions.len() == self.offers().len()
            && self.restriction(at).is_none()
            && self.listing.rows().contains(&at)
    }

    fn position(&self, provider: &str, model: &str) -> Option<usize> {
        // A setting's own list keeps the order its schema gives it, and one
        // that names each model once goes by the models alone.
        if matches!(self.kind, Kind::Closed(_) | Kind::Id) {
            return self
                .offers()
                .iter()
                .position(|offer| offer.provider == provider && offer.model == model);
        }
        self.offers()
            .binary_search_by(|offer| {
                (offer.provider.as_str(), offer.model.as_str()).cmp(&(provider, model))
            })
            .ok()
    }

    /// Picks the exact model, when it is in sight and the setting can take
    /// it. Says whether the pick changed.
    pub(super) fn pick(&mut self, provider: &str, model: &str) -> bool {
        let Some(at) = self
            .position(provider, model)
            .filter(|at| self.pickable(*at))
        else {
            return false;
        };
        let offer = &self.offers()[at];
        if self.pick.as_ref() == Some(&(offer.provider.clone(), offer.model.clone())) {
            return false;
        }
        self.pick = Some((offer.provider.clone(), offer.model.clone()));
        self.effort = self.attempt.efforts(at).and_then(|levels| {
            levels
                .iter()
                .find(|l| l.variant.is_none())
                .or_else(|| {
                    levels
                        .iter()
                        .find(|l| l.variant.as_deref() == Some("medium"))
                })
                .or_else(|| levels.first())
                .map(|l| l.value.clone())
        });
        self.generation += 1;
        true
    }

    /// Moves the pick `by` models in sight that the setting can take, in
    /// the order drawn: from no pick, down starts at the first and up at
    /// the last. Stops at either end. Says whether the pick changed.
    pub(super) fn step(&mut self, by: isize) -> bool {
        let rows: Vec<usize> = self
            .listing
            .rows()
            .iter()
            .copied()
            .filter(|at| self.pickable(*at))
            .collect();
        if rows.is_empty() {
            return false;
        }
        let from = self
            .picked_at()
            .and_then(|at| rows.iter().position(|row| *row == at));
        let next = match from {
            Some(from) => from.saturating_add_signed(by).min(rows.len() - 1),
            None if by < 0 => rows.len() - 1,
            None => 0,
        };
        let offer = &self.offers()[rows[next]];
        let (provider, model) = (offer.provider.clone(), offer.model.clone());
        self.pick(&provider, &model)
    }

    /// Where the pick stands in the list, while it is in sight and allowed.
    pub(super) fn picked_at(&self) -> Option<usize> {
        let (provider, model) = self.pick.as_ref()?;
        self.position(provider, model)
            .filter(|at| self.pickable(*at))
    }

    /// The model picked, while it is in sight and the setting can take it.
    pub(super) fn picked(&self) -> Option<&Offer> {
        self.picked_at().map(|at| &self.offers()[at])
    }

    /// The line of the list the pick stands on, while it shows.
    pub(super) fn picked_line(&self) -> Option<usize> {
        self.listing.line_of(self.picked_at()?)
    }

    /// How many lines the list draws: its models and a heading over each
    /// group of one provider's models of one kind of billing.
    pub(super) fn line_count(&self) -> usize {
        self.listing.line_count()
    }

    pub(super) fn heading_lines(&self) -> Vec<usize> {
        self.listing.heading_lines()
    }

    /// What line `line` of the list stands for.
    pub(super) fn place(&self, line: usize) -> Option<Place> {
        self.listing.place(line)
    }

    /// The heading on line `line`, when that line is one.
    pub(super) fn group(&self, line: usize) -> Option<Group<'_>> {
        let mut group = self.listing.group(self.offers(), line)?;
        if self.speech() {
            group.provider = if group.provider_id == "local" {
                "On this computer · free"
            } else {
                "Online · paid, with your key"
            };
        }
        Some(group)
    }

    /// The provider and the model at `at`, as a person reads them.
    pub(super) fn label(&self, at: usize) -> Option<(&str, &str)> {
        self.listing.label(at)
    }

    /// The list of providers with their counts of models in sight, the
    /// models the setting refuses included.
    pub(super) fn providers(&self) -> Vec<Provider<'_>> {
        self.listing.providers(self.offers())
    }

    /// Why a list of models shows none, when the search or the switch
    /// leaves none in sight.
    pub(super) fn empty(&self) -> Option<Empty> {
        if self.offers().is_empty() {
            return None;
        }
        self.listing.empty(self.offers())
    }
}

#[cfg(test)]
tests_in! { settings: mod tests; }
