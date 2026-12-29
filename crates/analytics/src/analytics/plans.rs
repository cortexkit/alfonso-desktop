//! The Plans tab's table: each plan's fee and multiples from Astrocyte's
//! `spend.multiplier.report`, with the reasons a multiple isn't trusted yet
//! in words.
//!
//! Each observation covers the seven days before its UTC day, so a plan's
//! figures are its latest observation's and are never added across days.
//! The fee multiple is shown as Astrocyte serves it: its two money figures
//! cover different stretches of time, so dividing them would be wrong.
//!
//! A plan can have several limits: every model's calls each week, and one
//! family of models' calls each week. Astrocyte measures each limit apart
//! and serves a head for each. One call can count against several limits
//! (a call to a model with a limit of its own also counts against the
//! all-models one), so a plan's limits are listed under it and never added.

use crate::phrases::capitalized;
use crate::wire::analytics::multiplier::{Head, Point, Table};
use crate::wire::model_names::Names;

/// One plan: its fee once, and each limit Astrocyte measures for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// "Claude · Max 20x".
    pub title: String,
    /// The fee over the observation's seven days, in billionths of a dollar.
    /// None when it isn't known: the plan has no known price, or none of its
    /// limits has been measured yet.
    pub fee_nanos: Option<i64>,
    /// The all-models limit first, then the others in Astrocyte's order.
    pub limits: Vec<Limit>,
}

impl Plan {
    /// The plan's only limit when it counts every call: its figures are the
    /// plan's own, and the table gives the plan one line.
    pub fn whole(&self) -> Option<&Limit> {
        match &self.limits[..] {
            [only] if only.covers == Covers::All => Some(only),
            _ => None,
        }
    }
}

/// Which calls a limit counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Covers {
    /// Every call on the plan.
    All,
    /// The calls to these models, as catalog ids.
    Models(Vec<String>),
    /// Some models' calls, but Astrocyte doesn't say which.
    Some,
}

/// One limit of a plan and what Astrocyte measured for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub covers: Covers,
    /// How long the limit's period is, when Astrocyte says.
    pub window_minutes: Option<u64>,
    /// What the work this limit counts would have cost at API list prices,
    /// over the plan's fee. None when Astrocyte can't establish it.
    pub fee_multiple: Option<f64>,
    /// The same for the quota the work used. None until Astrocyte has
    /// measured enough of it, for the reasons below.
    pub quota_multiple: Option<f64>,
    pub low_resolution: bool,
    /// Why routing doesn't use the quota multiple yet, in words.
    pub reasons: Vec<String>,
    /// The fee multiple per observation day, oldest first; None where a
    /// day's couldn't be established.
    pub trend: Vec<Option<f64>>,
}

/// The table's plans, in Astrocyte's order, each with its limits. A head
/// with no plan is a pooled or diagnostic figure, not a plan, so it isn't
/// listed.
pub fn plans(report: &Table) -> Vec<Plan> {
    let mut plans: Vec<((&str, &str), Plan)> = Vec::new();
    for latest in &report.latest {
        let Some(plan) = latest.plan.as_deref() else {
            continue;
        };
        // A limit's days are its own heads: the same plan's other limits
        // have other figures for the same days. Days from before limits were
        // measured apart have no scope, and were worked out another way, so
        // they don't continue an all-models limit's line either.
        let mut days: Vec<&Point> = report
            .series
            .iter()
            .filter(|o| {
                o.quota_provider == latest.quota_provider
                    && o.plan.as_deref() == Some(plan)
                    && o.window_pool_key == latest.window_pool_key
                    && o.pool_scope == latest.pool_scope
            })
            .collect();
        days.sort_by(|a, b| a.observation_day.cmp(&b.observation_day));
        let limit = Limit {
            covers: covers(latest),
            window_minutes: latest.window_minutes,
            fee_multiple: latest.fee_multiplier,
            quota_multiple: latest.multiplier,
            low_resolution: latest.low_resolution,
            reasons: latest
                .eligibility_reasons
                .iter()
                .map(|code| reason_words(code))
                .collect(),
            trend: days.iter().map(|o| o.fee_multiplier).collect(),
        };
        let key = (latest.quota_provider.as_str(), plan);
        let at = plans.iter().position(|(held, _)| *held == key);
        let at = at.unwrap_or_else(|| {
            plans.push((
                key,
                Plan {
                    title: plan_title(&latest.quota_provider, plan),
                    fee_nanos: None,
                    limits: Vec::new(),
                },
            ));
            plans.len() - 1
        });
        let held = &mut plans[at].1;
        // Every measured limit of a plan carries the plan's whole fee; one
        // that isn't measured yet carries none.
        held.fee_nanos = held.fee_nanos.max(fee(latest));
        held.limits.push(limit);
    }
    plans
        .into_iter()
        .map(|(_, mut plan)| {
            // Stable, so limits on some models keep Astrocyte's order.
            plan.limits.sort_by_key(|limit| limit.covers != Covers::All);
            plan
        })
        .collect()
}

/// The plan's fee as one head gives it. Astrocyte must send a number, so it
/// sends 0 for a price it doesn't know and for a limit it hasn't measured. A
/// plan that really is free sends 0 as well, with the reason a measured limit
/// always has then: nothing was paid, so there is no multiple.
fn fee(head: &Head) -> Option<i64> {
    let because = |code: &str| head.eligibility_reasons.iter().any(|reason| reason == code);
    let free = because("nonpositive_ratio") && !because("unpriced_plan");
    (head.fee_paid_nanos > 0 || free).then_some(head.fee_paid_nanos)
}

/// Which calls a head's limit counts. A head with no scope is from before
/// Astrocyte measured limits apart: it counted every call on the plan, so
/// it is the plan's own figure, whichever counter it was measured against.
fn covers(head: &Head) -> Covers {
    match (head.pool_scope.as_deref(), &head.pool_models) {
        (Some("all") | None, _) => Covers::All,
        (Some("subset"), Some(models)) if !models.is_empty() => Covers::Models(models.clone()),
        _ => Covers::Some,
    }
}

/// The catalog ids of the models the plans' limits name, each once, for
/// reading their display names.
pub fn limit_models(report: &Table) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for head in &report.latest {
        if let Covers::Models(models) = covers(head) {
            for id in models {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    ids
}

/// How many models a limit's line names before it counts the rest. A plan
/// can put a dozen models under one limit, and the line has one row.
const NAMED: usize = 3;

/// What a limit counts and how often it starts again, in words: "All models,
/// each week". A model is named as the catalog names it in `names`, and by
/// the last part of its id until the catalog has answered or when it has no
/// name for it. A limit on more than [`NAMED`] models names the first two and
/// counts the others; [`limit_words_whole`] names them all.
pub fn limit_words(limit: &Limit, names: &Names) -> String {
    said(limit, names, true)
}

/// [`limit_words`] with every model named, for the line's hover text and
/// for a screen reader.
pub fn limit_words_whole(limit: &Limit, names: &Names) -> String {
    said(limit, names, false)
}

fn said(limit: &Limit, names: &Names, short: bool) -> String {
    let covers = match &limit.covers {
        Covers::All => "All models".to_string(),
        Covers::Models(models) => {
            let name = |id: &String| match names.get(id).and_then(Option::as_ref) {
                Some(held) => held.name.clone(),
                None => id.rsplit('/').next().unwrap_or(id).to_string(),
            };
            if short && models.len() > NAMED {
                format!(
                    "{}, {} and {} more",
                    name(&models[0]),
                    name(&models[1]),
                    models.len() - 2
                )
            } else {
                models.iter().map(name).collect::<Vec<_>>().join(", ")
            }
        }
        Covers::Some => "Some models".to_string(),
    };
    match limit.window_minutes.and_then(period_words) {
        Some(period) => format!("{covers}, {period}"),
        None => covers,
    }
}

/// "each week" for 10,080 minutes. A period that is no whole number of
/// hours has no words.
fn period_words(minutes: u64) -> Option<String> {
    const HOUR: u64 = 60;
    const DAY: u64 = 24 * HOUR;
    Some(match minutes {
        0 => return None,
        m if m == 7 * DAY => "each week".into(),
        m if m == DAY => "each day".into(),
        m if m % DAY == 0 => format!("every {} days", m / DAY),
        m if m == HOUR => "each hour".into(),
        m if m % HOUR == 0 => format!("every {} hours", m / HOUR),
        _ => return None,
    })
}

/// "anthropic/max_20x" of `claude` reads "Claude · Max 20x".
pub fn plan_title(provider: &str, plan: &str) -> String {
    let name = plan.rsplit('/').next().unwrap_or(plan).replace('_', " ");
    format!(
        "{} \u{b7} {}",
        super::provider_name(provider),
        capitalized(&name)
    )
}

/// A reason Astrocyte gives for not trusting a plan's quota multiple yet,
/// saying the rule it failed: Astrocyte trusts a multiple only with at least
/// 24 clean account-hours, 20 quota points and 3 days of use, the quota full
/// at most a quarter of the time, and an estimate that has settled. A reason
/// added later reads as its code until it is worded here.
pub fn reason_words(code: &str) -> String {
    match code {
        "insufficient_clean_hours" => "Fewer than 24 clean account-hours".into(),
        "saturation" => "Quota full for over a quarter of the hours".into(),
        "unknown_reset" => "Reset times missing for some readings".into(),
        "unconfigured_accounts" => "An account in use isn't set up".into(),
        "unpriced_plan" => "A plan's price isn't known".into(),
        "unattributed_plan_usage" => "Too many calls not tied to a plan".into(),
        "insufficient_points" => "Fewer than 20 quota points measured".into(),
        "insufficient_stability_days" => "Fewer than 3 days of use".into(),
        "unstable_estimate" => "Estimate still too uncertain".into(),
        "nonpositive_ratio" => "No positive multiple yet".into(),
        "source_backlog" => "Usage still being recorded".into(),
        "scope_unstated" => "Which models this limit counts isn't known".into(),
        "pool_list_missing" => "The list of models this limit counts is missing".into(),
        "pool_reading_conflict" => "The limit's readings disagree".into(),
        other => other.replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::analytics::multiplier::{self, full_table as report};

    #[test]
    fn a_plan_keeps_an_unestablished_quota_multiple_and_says_why() {
        let report = report(fixture_bytes!(
            "spend-multiplier-report-v1/quota-unestablished.json"
        ))
        .unwrap();
        let plans = plans(&report);
        // A reply from before limits were measured apart names none, so the
        // plan's one figure is the plan's own.
        let row = plans
            .first()
            .expect("a named plan")
            .whole()
            .expect("one figure for the whole plan");
        assert_eq!(row.quota_multiple, None, "not established is not zero");
        // Served as is; its money figures cover different stretches of time.
        assert_eq!(row.fee_multiple, report.latest[0].fee_multiplier);
        assert!(!row.reasons.is_empty());
        assert!(
            row.reasons.iter().all(|r| !r.contains('_')),
            "{:?}",
            row.reasons
        );
    }

    // Astrocyte serves a head for each limit of a plan. Listed as plans,
    // two limits of one plan read as the same plan twice, each with the
    // whole fee.
    #[test]
    fn a_plans_limits_are_listed_under_it_with_its_fee_once() {
        let report = report(fixture_bytes!("spend-multiplier-report-v3/pool-heads.json")).unwrap();
        let plans = plans(&report);
        let titles: Vec<&str> = plans.iter().map(|plan| plan.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Antigravity · Ultra", "Claude · Max 20x", "Codex · Pro 20x"],
            "each plan once"
        );

        // The all-models limit first, though Astrocyte serves it second.
        let claude = &plans[1];
        assert_eq!(claude.fee_nanos, Some(7_000_000_000));
        assert!(claude.whole().is_none(), "two limits are two lines");
        let said: Vec<(String, Option<f64>)> = claude
            .limits
            .iter()
            .map(|limit| (limit_words(limit, &Names::new()), limit.fee_multiple))
            .collect();
        assert_eq!(
            said,
            [
                ("All models, each week".to_string(), Some(2.0)),
                ("fable, each week".to_string(), Some(1.0)),
            ]
        );
        assert_eq!(
            limit_models(&report),
            [
                "google/gemini-pro",
                "google/gemini-flash",
                "anthropic/fable"
            ],
            "each model a limit names, once, in Astrocyte's order"
        );

        // A plan with no all-models limit has no figure of its own. A limit
        // that isn't measured yet carries no fee and is still listed, and one
        // whose models Astrocyte doesn't list says so.
        let antigravity = &plans[0];
        assert_eq!(antigravity.fee_nanos, Some(7_000_000_000));
        assert!(antigravity.whole().is_none());
        let said: Vec<String> = antigravity
            .limits
            .iter()
            .map(|limit| limit_words(limit, &Names::new()))
            .collect();
        assert_eq!(
            said,
            [
                "gemini-pro, each week",
                "gemini-flash, each week",
                "Some models, each week"
            ]
        );
        assert_eq!(antigravity.limits[2].fee_multiple, None);

        // One all-models limit is the plan's own figure, on the plan's line.
        assert!(plans[2].whole().is_some());
    }

    // Astrocyte's 0 means three things, and only a free plan costs nothing.
    #[test]
    fn a_fee_of_zero_is_only_shown_for_a_plan_that_is_free() {
        let fees = |edit: &dyn Fn(&mut Head)| -> Vec<Option<i64>> {
            let mut report =
                report(fixture_bytes!("spend-multiplier-report-v3/pool-heads.json")).unwrap();
            report
                .latest
                .retain(|head| head.plan.as_deref() == Some("anthropic/max_20x"));
            assert_eq!(report.latest.len(), 2, "two limits of one plan");
            report.latest.iter_mut().for_each(edit);
            plans(&report).iter().map(|plan| plan.fee_nanos).collect()
        };
        let zero = |reasons: &[&str]| {
            let reasons: Vec<String> = reasons.iter().map(|code| code.to_string()).collect();
            fees(&|head| {
                head.fee_paid_nanos = 0;
                head.fee_multiplier = None;
                head.eligibility_reasons = reasons.clone();
            })
        };
        assert_eq!(zero(&["unpriced_plan", "nonpositive_ratio"]), [None]);
        assert_eq!(zero(&["pool_list_missing"]), [None], "nothing measured");
        assert_eq!(zero(&["nonpositive_ratio"]), [Some(0)], "a free plan");
        // One limit still to be measured doesn't hide the plan's fee.
        assert_eq!(
            fees(&|head| {
                if head.pool_scope.as_deref() == Some("subset") {
                    head.fee_paid_nanos = 0;
                    head.eligibility_reasons = vec!["pool_list_missing".into()];
                }
            }),
            [Some(7_000_000_000)]
        );
    }

    // A limit's trend is its own days. The plan's other limit has a head for
    // the same day, and mixed in, the two would draw one zigzag.
    #[test]
    fn a_limits_trend_holds_only_its_own_days() {
        let mut report =
            report(fixture_bytes!("spend-multiplier-report-v3/pool-heads.json")).unwrap();
        for head in &mut report.series {
            if head.window_pool_key.as_deref() == Some("extra:5:Fable") {
                head.fee_multiplier = Some(9.0);
            }
        }
        // A day from before limits were measured apart: the same counter's
        // name, no scope, worked out another way.
        let mut before = report
            .series
            .iter()
            .find(|head| {
                head.plan.as_deref() == Some("anthropic/max_20x")
                    && head.window_pool_key.as_deref() == Some("primary")
            })
            .expect("the all-models head")
            .clone();
        before.pool_scope = None;
        before.observation_day = "1970-01-09".into();
        before.fee_multiplier = Some(5.0);
        report.series.push(before);
        let plans = plans(&report);
        let claude = &plans[1];
        assert_eq!(claude.limits[0].trend, [Some(2.0)], "all models");
        assert_eq!(claude.limits[1].trend, [Some(9.0)], "the Fable limit");
    }

    // A head with no scope is from before limits were measured apart, when
    // one figure counted every call on the plan. It is the plan's own figure
    // and not a limit on some models, whichever counter it names.
    #[test]
    fn a_head_from_before_limits_were_measured_apart_is_the_plans_own_figure() {
        let mut report = multiplier::report(fixture_bytes!(
            "spend-multiplier-report-v3/legacy-only.json"
        ))
        .unwrap();
        assert!(
            plans(&report.clone().into()).is_empty(),
            "history alone lists no plan"
        );
        let head = report.series[0].clone();
        assert_eq!(
            (head.pool_scope.as_deref(), head.window_pool_key.as_deref()),
            (None, Some("primary"))
        );
        report.latest.push(head);
        let plans = plans(&report.into());
        let whole = plans[0].whole().expect("one line for the plan");
        assert_eq!(limit_words(whole, &Names::new()), "All models, each week");
        assert_eq!(whole.trend, [Some(1.0)]);
    }

    #[test]
    fn a_limits_period_reads_in_whole_days_or_hours_or_not_at_all() {
        assert_eq!(period_words(10_080).as_deref(), Some("each week"));
        assert_eq!(period_words(1_440).as_deref(), Some("each day"));
        assert_eq!(period_words(300).as_deref(), Some("every 5 hours"));
        assert_eq!(period_words(43_200).as_deref(), Some("every 30 days"));
        assert_eq!(period_words(90), None);
        assert_eq!(period_words(0), None);
    }

    #[test]
    fn a_plan_is_titled_by_its_provider_and_name_and_unknown_reasons_stay_readable() {
        assert_eq!(
            plan_title("claude", "anthropic/max_20x"),
            "Claude \u{b7} Max 20x"
        );
        assert_eq!(reason_words("new_reason_code"), "new reason code");
    }
}

#[cfg(test)]
mod naming_tests {
    use super::*;
    use crate::wire::model_names::ModelName;

    fn limit(models: &[&str]) -> Limit {
        Limit {
            covers: Covers::Models(models.iter().map(|id| id.to_string()).collect()),
            window_minutes: Some(7 * 24 * 60),
            fee_multiple: None,
            quota_multiple: None,
            low_resolution: false,
            reasons: Vec::new(),
            trend: Vec::new(),
        }
    }

    /// A model takes the catalog's name once it is held. One the catalog
    /// hasn't answered for, or has no name for, keeps the end of its id.
    #[test]
    fn a_limits_models_are_named_by_the_catalog_when_it_has_names() {
        let mut names = Names::new();
        names.insert(
            "example/first-1".into(),
            Some(ModelName {
                name: "Example First".into(),
                provider: Some("Example".into()),
                variant: None,
            }),
        );
        names.insert("example/second-2".into(), None);
        let three = limit(&["example/first-1", "example/second-2", "example/third-3"]);
        assert_eq!(
            limit_words(&three, &names),
            "Example First, second-2, third-3, each week"
        );
        assert_eq!(
            limit_words_whole(&three, &names),
            limit_words(&three, &names),
            "three models are all named on the line"
        );
    }

    /// More than three models don't fit a line: two are named and the rest
    /// counted, and the whole list is kept for the hover and the reader.
    #[test]
    fn a_limit_on_many_models_names_two_and_counts_the_rest() {
        let five = limit(&["p/a", "p/b", "p/c", "p/d", "p/e"]);
        let names = Names::new();
        assert_eq!(limit_words(&five, &names), "a, b and 3 more, each week");
        assert_eq!(limit_words_whole(&five, &names), "a, b, c, d, e, each week");
    }
}
