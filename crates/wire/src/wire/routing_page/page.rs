//! What `route.settings_page` answers: the settings, the plans and models
//! they are about, and who does the person's recent jobs under them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::values::{list, present};
use super::{
    AccountState, AccountTrouble, Added, BelowBar, Billing, CatalogState, CellState, Changes,
    ChoiceKind, Draft, EntryState, Locked, NoticeCode, Number, PaidKey, SeatMissing, SourceKind,
    Speed, Strategy, SuggestedChange, Unavailable,
};

/// The page for the settings as saved, or as a draft would leave them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Page {
    pub base: Base,
    pub edits: Edits,
    pub catalog: Catalog,
    pub quality_scale: QualityScale,
    /// Every top-level task, in the order the page shows them.
    pub tasks: Vec<Task>,
    pub plans: Vec<Plan>,
    /// Older versions apply the order on every turn. Only a page that says
    /// otherwise can promise that a chat keeps its current account.
    #[serde(default)]
    pub ordered_keeps_account: bool,
    pub models: Vec<Model>,
    /// What deserves attention, the most important first.
    pub notices: Vec<Notice>,
    /// What the edits change. Always given while there are any.
    pub changes: Option<Changes>,
    /// Whether tasks may use a key with a price per use by themselves, as
    /// long as nobody has decided it for some key. Left out otherwise: a
    /// subscription takes jobs, everything is decided, or the list of models
    /// isn't ready, which the catalog's state tells apart.
    pub paid_choice: Option<PaidChoice>,
    /// When a key with a price per use takes a job by itself. Left out by a
    /// routing that doesn't serve this setting yet.
    pub paid_keys: Option<Setting<PaidKey>>,
    /// The groups of keys the vault keeps from routing, by the vault's names,
    /// also beside plans that work. Left out while there are none, and by a
    /// routing that doesn't say.
    #[serde(default, deserialize_with = "list")]
    pub keys_withheld: Vec<String>,
}

/// The open question whether tasks may use a paid key by themselves.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PaidChoice {
    /// The plans nobody has decided about.
    pub plans: Vec<UndecidedPlan>,
    /// Whether no task can run by itself until somebody says yes.
    pub jobs_refused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UndecidedPlan {
    pub id: String,
    /// Why the question can't be answered on this computer, if it can't.
    pub locked: Option<Locked>,
}

impl Page {
    /// The draft this reply describes, to send with the next request.
    pub fn draft(&self) -> Draft {
        Draft {
            base: self.base.clone(),
            edits: self.edits.clone(),
        }
    }
}

/// The saved settings a draft starts from. Routing refuses a request whose
/// base is no longer the saved one.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Base {
    pub generation: u64,
    /// The digest of this computer's own settings. It also shows a change on
    /// a computer whose generation stays 0. Null while the person has no
    /// settings file, as on a new computer; a request then sends the null
    /// back, and the first save makes the file.
    #[serde(deserialize_with = "present")]
    pub digest: Option<String>,
}

/// The settings edits a draft holds, complete, in the form Subconscious
/// takes them to plan a save (`config.plan`). The app keeps and sends them
/// as they came and never makes, changes or merges one.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Edits(Vec<Value>);

impl Edits {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each edit as it came, to check it before it is saved.
    pub fn rows(&self) -> &[Value] {
        &self.0
    }
}

/// The list of models behind the page. Its id stays the same when the list
/// is withdrawn, so two pages rest on the same facts only when all three
/// members agree.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Catalog {
    pub state: CatalogState,
    pub id: Option<String>,
    pub version: Option<String>,
}

/// A value the person can change: what it is, where it comes from and what
/// it may become.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct Setting<T> {
    #[serde(deserialize_with = "present")]
    pub value: T,
    pub source: Source,
    /// The values that work here now. Empty for a number.
    #[serde(default = "Vec::new", deserialize_with = "list")]
    pub options: Vec<T>,
    /// Why it can't be changed here, if it can't.
    pub locked: Option<Locked>,
    /// The limits of a number.
    pub min: Option<Number>,
    pub max: Option<Number>,
    /// Where another value holds for one plan or one model. Only a task's
    /// speed has them, and older versions of routing leave them out.
    #[serde(default = "Vec::new", deserialize_with = "list")]
    pub exceptions: Vec<Exception<T>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct Exception<T> {
    pub target: OnlyFor,
    pub value: T,
}

/// The one plan or the one model an [`Exception`] is about. One about
/// anything else names neither, and the page says nothing of it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct OnlyFor {
    pub plan: Option<String>,
    pub model: Option<String>,
}

/// Where a value comes from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Source {
    pub from: SourceKind,
    /// The task or the plan it comes from, for those two.
    pub id: Option<String>,
}

/// Which quality score counts as a difficulty of 100.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "ServedScale")]
pub struct QualityScale {
    /// The score, or none while it follows the strongest model. Its limits
    /// are in it, wherever the reply gave them.
    pub top_score: Setting<Option<Number>>,
    pub strongest_score: Option<Number>,
    /// The models marked on the scale.
    pub marks: Vec<Mark>,
}

/// The scale as it comes. Its limits are inside `top_score` in the
/// module's samples and beside it in its contract, so either is read.
#[derive(Deserialize)]
struct ServedScale {
    top_score: Setting<Option<Number>>,
    strongest_score: Option<Number>,
    min: Option<Number>,
    max: Option<Number>,
    #[serde(default, deserialize_with = "list")]
    marks: Vec<Mark>,
}

impl From<ServedScale> for QualityScale {
    fn from(served: ServedScale) -> Self {
        let mut top_score = served.top_score;
        top_score.min = top_score.min.or(served.min);
        top_score.max = top_score.max.or(served.max);
        Self {
            top_score,
            strongest_score: served.strongest_score,
            marks: served.marks,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Mark {
    pub model: String,
    pub score: Number,
}

/// A kind of job that needs a model, such as research or chat summaries.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Task {
    pub id: String,
    /// The name its module gives it. The page shows the id without one.
    pub title: Option<String>,
    pub description: Option<String>,
    pub module: Option<String>,
    pub choice: Setting<ChoiceKind>,
    /// How many recent jobs it had, or none when they can't be counted.
    pub jobs: Option<Jobs>,
    /// Which model would get how many of those jobs.
    pub mix: Option<Vec<Share>>,
    /// Those jobs no model would take.
    pub refused: Option<Refused>,
    /// The judgment the task's jobs normally ask for. `ranges` is worked out
    /// at it.
    pub typical_eq: Option<Number>,
    /// Which model gets which difficulties.
    pub ranges: Option<Vec<Range>>,
    /// The recent jobs by difficulty. Null when they can't be counted.
    #[serde(default)]
    pub demand: Added<Vec<Demand>>,
    pub order: Option<Order>,
    pub below_bar: Option<Setting<BelowBar>>,
    pub speed: Option<Setting<Speed>>,
    /// The groups of reviewers, for a task that uses a panel.
    pub panels: Option<Vec<Panel>>,
    /// The parts of this task that have settings of their own.
    #[serde(default, deserialize_with = "list")]
    pub children: Vec<Task>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Jobs {
    /// How many days back the jobs are counted.
    pub days: u64,
    pub total: u64,
}

/// One model's part of a task's recent jobs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Share {
    pub model: String,
    pub jobs: u64,
    pub percent: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Refused {
    pub jobs: u64,
    pub percent: f64,
}

/// The difficulties one model gets, both limits included.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Range {
    pub from_iq: Number,
    pub to_iq: Number,
    /// None when no model qualifies there.
    #[serde(deserialize_with = "present")]
    pub model: Option<String>,
}

/// The recent jobs of one step of difficulty that one model would get. A
/// step can have several rows, and one without jobs has none.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Demand {
    pub from_iq: Number,
    pub to_iq: Number,
    pub jobs: u64,
    /// None when no model qualifies for them.
    #[serde(deserialize_with = "present")]
    pub model: Option<String>,
}

/// The person's own order of models for a task.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Order {
    pub source: Source,
    pub locked: Option<Locked>,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    /// What an order is sent back with. It is never taken apart or put
    /// together: `model` and `variant` are for showing.
    pub value: String,
    pub model: String,
    pub variant: Option<String>,
    pub state: EntryState,
    /// Why the entry can't run, when it can't.
    pub reason: Option<Unavailable>,
}

/// One group of reviewers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Panel {
    pub class: String,
    /// How many reviewers the person wants.
    pub wanted: Setting<u32>,
    pub seats: Vec<Seat>,
    /// Why a wanted seat is empty, when one is.
    pub missing: Option<SeatMissing>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Seat {
    pub model: String,
    pub variant: Option<String>,
}

/// One provider with a sign-in or a key on this computer. Routing gives it
/// no name: the app calls it what it calls that provider everywhere.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Plan {
    pub id: String,
    pub billing: Billing,
    pub accounts: Vec<Account>,
    /// How much of the week's quota automatic work leaves for the person.
    /// Shorter limits have no part that is left free.
    pub keep_free_percent: Option<Setting<Number>>,
    pub strategy: Setting<Strategy>,
    /// The order the person put the sign-ins in. None where routing doesn't
    /// say.
    pub account_order: Option<AccountOrder>,
    /// Whether automatic work may use a plan that charges for every call.
    /// None for one that doesn't.
    pub paid_automatic: Option<Setting<bool>>,
    /// The plan's rule for each task, by task id.
    pub tasks: BTreeMap<String, Cell>,
}

/// A plan's own order of sign-ins, or the one for every plan where it has
/// none. Which end routing reads it from is another setting, which this reply
/// doesn't carry.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AccountOrder {
    pub source: Source,
    pub locked: Option<Locked>,
    /// Empty while nobody set an order. The order for every plan names the
    /// accounts of all of them, so some may not be this plan's.
    #[serde(default, deserialize_with = "list")]
    pub account_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Account {
    pub account_id: String,
    pub label: Option<String>,
    /// None when the usage isn't known, which is not the same as unused.
    pub used_percent: Option<f64>,
    pub window: Option<String>,
    pub resets_at_ms: Option<i64>,
    pub state: AccountState,
    /// Why it is unavailable. Routing leaves it out when it doesn't know why,
    /// and before its settings page 1.3 always.
    #[serde(default)]
    pub reason: Option<AccountTrouble>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Model {
    pub id: String,
    /// None when the catalog doesn't know the model. The page shows the id.
    pub name: Option<String>,
    /// The id of its plan, which may have no row of its own on the page.
    pub plan: String,
    pub scores: Option<Scores>,
    /// The model's rule for each task, by task id.
    pub tasks: BTreeMap<String, Cell>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Scores {
    pub iq: Number,
    pub eq: Number,
}

/// Whether one task may use one model, or one plan's models.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Cell {
    pub state: CellState,
    pub source: Source,
    pub locked: Option<Locked>,
    /// Up to which difficulty the model is good enough for the task. None
    /// without a score, and on a plan.
    pub reach: Option<Reach>,
    /// Why the model can't run even when its rule allows it.
    pub fixed: Option<Unavailable>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Reach {
    pub iq: Number,
    pub eq: Number,
}

/// Something in the settings shown that deserves attention.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Notice {
    pub code: NoticeCode,
    pub task: Option<String>,
    pub from_iq: Option<Number>,
    /// The jobs it affects, never all of the task's.
    pub jobs: Option<u64>,
    pub percent: Option<f64>,
    pub account: Option<NoticeAccount>,
    pub suggestion: Option<Suggestion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NoticeAccount {
    pub plan: String,
    pub account_id: String,
    pub label: Option<String>,
}

/// A change routing offers against a notice.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Suggestion {
    pub change: SuggestedChange,
    /// The share of the task's jobs the notice would still affect after it.
    pub percent_after: Option<f64>,
}
