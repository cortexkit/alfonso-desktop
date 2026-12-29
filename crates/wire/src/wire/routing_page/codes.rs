//! The codes routing answers with. Core writes the sentence for each one; a
//! code this app doesn't know yet is kept as it came, so the page can say
//! something general in its place, and is named in the log.

use std::collections::BTreeSet;
use std::sync::Mutex;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Declares one kind of code: what the log calls it, and each code with its
/// name on the wire.
macro_rules! codes {
    ($(
        $(#[$doc:meta])*
        $name:ident, $kind:literal {
            $($(#[$code_doc:meta])* $code:ident = $wire:literal,)+
        }
    )+) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$code_doc])* $code,)+
            /// A code this app doesn't know, as it came.
            Unknown(String),
        }

        impl $name {
            /// The code as it stands on the wire.
            pub fn code(&self) -> &str {
                match self {
                    $(Self::$code => $wire,)+
                    Self::Unknown(code) => code,
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let code = String::deserialize(deserializer)?;
                Ok(match code.as_str() {
                    $($wire => Self::$code,)+
                    _ => {
                        note($kind, &code);
                        Self::Unknown(code)
                    }
                })
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.code())
            }
        }
    )+};
}

codes! {
    /// Whether the list of models that scores and picks come from can be
    /// used.
    CatalogState, "catalog state" {
        Ready = "ready",
        NotLoaded = "not_loaded",
        Withdrawn = "withdrawn",
    }

    /// How a task gets its model.
    ChoiceKind, "task choice" {
        Automatic = "automatic",
        /// By the person's own order of models.
        Order = "order",
        /// By several reviewers from different makers.
        Panel = "panel",
        /// The person picks in each chat.
        Chat = "chat",
    }

    /// Where a value comes from.
    SourceKind, "source" {
        /// Set for exactly this row.
        Own = "own",
        /// From a broader task.
        Task = "task",
        Plan = "plan",
        /// The general setting.
        All = "all",
        /// Set once for every computer.
        AllComputers = "all_computers",
        BuiltIn = "built_in",
    }

    /// Why a setting can't be changed here.
    Locked, "locked reason" {
        ChosenInChat = "chosen_in_chat",
        NoChoice = "no_choice",
        SetForAllComputers = "set_for_all_computers",
        CatalogUnavailable = "catalog_unavailable",
    }

    /// Whether a task may use a model.
    CellState, "model rule" {
        Automatic = "automatic",
        /// Only when somebody names it.
        Named = "named",
        Never = "never",
    }

    /// Why a model can't run whatever its rule says. A task's cell and an
    /// entry of a task's order both use these.
    Unavailable, "unavailable reason" {
        NoScore = "no_score",
        NoSignIn = "no_sign_in",
        NotServed = "not_served",
        Retired = "retired",
    }

    /// Whether an entry of a task's order can run now.
    EntryState, "order entry state" {
        Ready = "ready",
        OutOfQuota = "out_of_quota",
        Unavailable = "unavailable",
    }

    /// What happens to a job no allowed model is good enough for.
    BelowBar, "action below the bar" {
        Refuse = "refuse",
        /// The closest model takes it.
        BestEffort = "best_effort",
    }

    Speed, "speed" {
        Standard = "standard",
        Fast = "fast",
        Ultrafast = "ultrafast",
    }

    /// How a plan with several sign-ins uses them.
    Strategy, "sign-in strategy" {
        Sticky = "sticky",
        RoundRobin = "round_robin",
        Hybrid = "hybrid",
        Ordered = "ordered",
    }

    /// When a key with a price per use takes a job by itself.
    PaidKey, "paid keys" {
        /// Only when no plan can do the job.
        AfterPlans = "after_plans",
        /// Whenever it costs less than the plans.
        ByPrice = "by_price",
    }

    Billing, "billing" {
        Subscription = "subscription",
        PayPerToken = "pay_per_token",
        Free = "free",
    }

    /// Whether a sign-in can take work now. Any other word is the vault's own
    /// mark on it, such as `needs_reauth`.
    AccountState, "sign-in state" {
        Ready = "ready",
        OutOfQuota = "out_of_quota",
        Unavailable = "unavailable",
    }

    /// Why a sign-in is unavailable.
    AccountTrouble, "sign-in trouble" {
        /// Its paid balance is empty.
        NoCredit = "no_credit",
        /// The provider refuses the sign-in.
        Refused = "refused",
        /// Requests failed several times, and routing tries again soon.
        Paused = "paused",
    }

    /// What a notice on the page, or a warning about a draft, is about.
    NoticeCode, "notice" {
        NoModelLeft = "no_model_left",
        OneAccountLeft = "one_account_left",
        UsesPaidKey = "uses_paid_key",
        /// One rule for several tasks became a rule for each of them.
        RuleSplit = "rule_split",
        /// Quick setup switched a plan off, and its models left a task's
        /// order.
        OrderChanged = "order_changed",
        CatalogWithdrawn = "catalog_withdrawn",
        /// Quick setup was to keep a share of every plan free, and couldn't
        /// for this one.
        KeepFreeLeftOut = "keep_free_left_out",
    }

    /// Why nothing is kept free of a plan.
    LeftOutReason, "reason for keeping nothing free" {
        /// Nobody can read how much of it is left.
        NoQuotaReading = "no_quota_reading",
    }

    /// Why part of a draft's effect isn't known.
    UnknownReason, "reason for an unknown effect" {
        CatalogWithdrawn = "catalog_withdrawn",
        CatalogNotLoaded = "catalog_not_loaded",
        JobCountsUnavailable = "job_counts_unavailable",
        PriceUnknown = "price_unknown",
    }

    /// Why a panel has an empty seat.
    SeatMissing, "empty seat reason" {
        /// The seats that are left would all be from makers already on it.
        NoOtherMaker = "diversity_unmeetable",
        /// Too few models can run right now: out of quota, paused, without a
        /// sign-in, or switched off.
        SizeReduced = "size_reduced",
        /// Other models could run, but aren't good enough for this panel.
        BelowFloor = "floor_unmeetable",
        CatalogWithdrawn = "catalog_withdrawn",
        /// Routing has no list of models yet, as right after a start.
        CatalogNotLoaded = "catalog_not_loaded",
    }

    /// Why routing picked a model.
    Why, "reason for a pick" {
        CheapestGoodEnough = "cheapest_good_enough",
        FirstInOrder = "first_in_order",
        ClosestBelowBar = "closest_below_bar",
    }

    /// Why no model takes a job.
    NoPick, "reason for no pick" {
        NothingGoodEnough = "nothing_good_enough",
        OutOfQuota = "out_of_quota",
        NoModelAllowed = "no_model_allowed",
        CatalogWithdrawn = "catalog_withdrawn",
    }

    /// Why a model has no quota for a job.
    QuotaReason, "quota reason" {
        Exhausted = "quota_exhausted",
        /// The person took its plan out of the simulation.
        Simulated = "simulated",
    }

    /// Why routing refused a change.
    InvalidReason, "reason for an invalid change" {
        ModelNotAvailableForTask = "model_not_available_for_task",
    }
}

/// How many different unknown codes one run of the app logs.
const MOST_NOTED: usize = 200;

/// Logs an unknown code once per run: the page is read again every minute.
fn note(kind: &'static str, code: &str) {
    static NOTED: Mutex<BTreeSet<(&'static str, String)>> = Mutex::new(BTreeSet::new());
    let mut noted = NOTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if noted.len() < MOST_NOTED && noted.insert((kind, code.to_owned())) {
        drop(noted);
        if names_a_code(code) {
            log_line!("routing page: unrecognized {kind}: {code}");
        } else {
            log_line!("routing page: unrecognized {kind}, not a code");
        }
    }
}

/// Whether `code` is written like one. Anything else could be a sign-in's
/// label or other words of the person's, which the log never holds.
fn names_a_code(code: &str) -> bool {
    (1..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'))
}
