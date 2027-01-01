//! Recorded spend, kept separate by currency and by the requested dimensions.
//! The module owns bucket widening and totals; the app must not rebuild them
//! from displayed rows, which may omit unknown quantities or unreadable rows.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use super::Failure;
use super::computers::{Computers, Coverage, scoped_result};
use crate::wire::{Op, full_read_options, request};

pub const WORKER_FOLDERS_CAPABILITY: &str = "report-worker-folders/v1";
pub const UNKNOWN_WORKER_REPOSITORY: &str = "worker_checkouts:unknown";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    Hour,
    Day,
    Week,
    Month,
    /// One bucket per group, with the request edges widened to whole days.
    Range,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    Provider,
    Model,
    Account,
    AuthSelection,
    ChargeBasis,
    WorkClass,
    Project,
    Producer,
    /// What ran the call: `broca`, `thalamus`, `colliculus`, or null for a
    /// person's own sessions that no runner holds.
    Runner,
    /// The program that made the call (`opencode`, `pi`, `claude-code`,
    /// `broca`…), the real one also for calls Thalamus's runner recorded.
    Harness,
    Plan,
    PlanAccount,
    Alfonso,
    ParentAlfonso,
    Workload,
    /// The publisher's project identity, not the call's project folder.
    ProjectId,
    Workspace,
}

/// Astrocyte widens the half-open range to whole buckets. Hour requires a range
/// and at most 744 UTC hours after widening, with whole-hour zone offsets
/// throughout. Day allows 400 elapsed days after widening; week/month allow
/// 400 days before widening and less than one extra bucket at either edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Range {
    pub from_ms: i64,
    pub to_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    grouping: Vec<Grouping>,
    grain: Grain,
    timezone: String,
    #[serde(flatten)]
    range: Option<Range>,
    #[serde(rename = "where", skip_serializing_if = "Filters::empty")]
    filters: Filters,
    #[serde(
        skip_serializing_if = "is_this",
        serialize_with = "serialize_computers"
    )]
    computers: Computers,
    #[serde(skip)]
    shared_credit_history: bool,
    #[serde(skip)]
    worker_folders: bool,
}

/// Origin is a filter, not an axis. Unlike a dimension it accepts exactly
/// one value and that value cannot be null.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct Filters {
    #[serde(flatten)]
    groups: BTreeMap<Grouping, Vec<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<[super::first_recorded::Origin; 1]>,
}

impl Filters {
    fn empty(&self) -> bool {
        self.groups.is_empty() && self.origin.is_none()
    }
}

fn is_this(computers: &Computers) -> bool {
    *computers == Computers::This
}

fn serialize_computers<S: Serializer>(computers: &Computers, s: S) -> Result<S::Ok, S::Error> {
    match computers {
        Computers::All => s.serialize_str("fleet"),
        Computers::This => s.serialize_none(),
    }
}

impl Request {
    /// No grouping combines the whole selected population within each bucket.
    /// Without request edges, all grains except hour cover all history.
    pub fn new(grain: Grain, timezone: impl Into<String>) -> Self {
        Self {
            grouping: vec![],
            grain,
            timezone: timezone.into(),
            range: None,
            filters: Filters::default(),
            computers: Computers::This,
            shared_credit_history: false,
            worker_folders: false,
        }
    }

    pub fn grain(&self) -> Grain {
        self.grain
    }

    /// Which computers' figures the request asks for.
    pub fn scope(&self) -> Computers {
        self.computers
    }

    pub fn by_day(mut self) -> Self {
        self.grain = Grain::Day;
        self
    }

    pub fn range(mut self, range: Range) -> Self {
        self.range = Some(range);
        self
    }

    pub fn computers(mut self, computers: Computers) -> Self {
        self.computers = computers;
        self
    }

    pub fn with_shared_credit_history(mut self, supported: bool) -> Self {
        self.shared_credit_history = supported;
        self
    }

    pub fn with_worker_folders(mut self, fold: bool) -> Self {
        self.worker_folders = fold;
        self
    }

    pub fn group_by(mut self, first: Grouping, second: Option<Grouping>) -> Self {
        self.grouping = std::iter::once(first).chain(second).collect();
        self
    }

    /// None within a list means an unknown value, not no filter. Values are
    /// ORed within a dimension and dimensions are ANDed. An empty list is sent
    /// unchanged so the module can refuse it rather than broaden the read.
    pub fn filter(mut self, dimension: Grouping, values: Vec<Option<String>>) -> Self {
        self.filters.groups.insert(dimension, values);
        self
    }

    pub fn origin(mut self, origin: super::first_recorded::Origin) -> Self {
        self.filters.origin = Some([origin]);
        self
    }

    pub fn params(&self) -> Value {
        let mut params = json!(self);
        super::credit_history::request(self.computers, self.shared_credit_history, &mut params);
        if self.worker_folders {
            params["worker_folders"] = "in_repository".into();
        }
        params
    }
}

/// A role without an exact whole-token measurement is absent, not zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Tokens {
    pub input: Option<u64>,
    /// Includes reasoning only when output itself was stated. Reasoning is a
    /// breakdown, never another count to add to output.
    pub output: Option<u64>,
    pub reasoning: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    /// These lifetimes are parts of cache_write, not additional tokens.
    pub cache_write_5m: Option<u64>,
    pub cache_write_1h: Option<u64>,
}

/// Exact base-10 quantity: keep both members until a drawing needs a float.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Quantity {
    pub units: i64,
    pub exponent: i32,
}

impl Quantity {
    /// Approximation for plotting only, not for summing or storing quantities.
    pub fn for_drawing(self) -> f64 {
        self.units as f64 * 10_f64.powi(self.exponent)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Unit {
    pub role: String,
    pub unit: String,
    /// Omitted when every measurement of this role/unit had unknown quantity.
    pub quantity: Option<Quantity>,
    /// A present count makes the measured quantity a lower bound.
    pub unknown_quantities: Option<u64>,
}

/// Published USD API value, independent of the recorded payment basis.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ListValue {
    pub currency: String,
    pub nanos: i64,
    pub unvalued: Unvalued,
    pub not_yet_valued_hours: u64,
    /// The producer omits this counter when zero; absence is not a missing value.
    #[serde(default)]
    pub base_rate_tier_untested_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Unvalued {
    pub measurements: u64,
    pub tokens: i64,
    pub by_reason: BTreeMap<String, u64>,
}

/// Recorded USD spend plus the producer's share of whole subscription fees.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Deduced {
    pub currency: String,
    pub nanos: i64,
    pub pending_days: u64,
}

/// Shared row and currency-total figures. A null currency means no currency
/// was recorded, not USD. Zero nanos with unpriced events is not free work.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Amounts {
    pub currency: Option<String>,
    /// Paid plan extras before adjustments, already counted. Older reports omit them.
    #[serde(default, deserialize_with = "crate::wire::paid_extras::subset")]
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    pub total_nanos: i64,
    pub metered_nanos: i64,
    pub cost_sample_n: u64,
    pub events_total: u64,
    pub events_priced: u64,
    pub events_unpriced: u64,
    pub zero_measurement_events: u64,
    pub tokens: Tokens,
    pub units: Vec<Unit>,
    /// Missing in fully measured rows; counts unknown token quantities by role.
    pub unknown_quantities: Option<BTreeMap<String, u64>>,
    /// Older reports omit valuation altogether; never treat that as computed zero.
    pub list_value: Option<ListValue>,
    /// The deduced cost: on a USD total, on a row with recorded USD, and on
    /// a row with no recorded currency whose work a plan covered, which
    /// carries its share of that plan's fee. A row in another currency has
    /// none. Astrocyte before `analytics-reads-v6` gave rows with no
    /// currency none either, so tables that add up rows fell short of the
    /// served total.
    pub deduced: Option<Deduced>,
    /// Only USD totals carry fee diagnostics. Other-dimension filters also omit
    /// unspread fees because their share cannot be assigned to those dimensions.
    pub deduced_unspread_nanos: Option<i64>,
    /// Absent on rows and non-USD totals, not a known count of zero.
    pub deduced_non_usd_plans: Option<u64>,
    /// Absent on rows and non-USD totals, not a known count of zero.
    pub deduced_conflict_plans: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Row {
    pub bucket_start_ms: i64,
    pub bucket_end_ms: i64,
    pub measurements_total: u64,
    pub unpriced_events_by_reason: BTreeMap<String, u64>,
    pub unpriced_measurements_by_reason: BTreeMap<String, u64>,
    /// Distinct worker checkouts in this bucket and group. Older replies and
    /// groups without worker checkouts leave the member out.
    pub worker_checkouts: Option<u64>,
    #[serde(flatten)]
    pub amounts: Amounts,
    /// Only requested dimensions are present. A present None is an unknown
    /// group key, distinct from a dimension the request did not group by.
    /// Members that name no grouping are passed over, so a member Astrocyte
    /// adds to every row later can't make every row unreadable.
    #[serde(flatten, deserialize_with = "groups")]
    pub groups: BTreeMap<Grouping, Option<String>>,
}

/// The row's group keys among everything its own fields left, which are the
/// requested dimensions and any member this app doesn't know yet.
fn groups<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<Grouping, Option<String>>, D::Error> {
    let rest = BTreeMap::<String, Value>::deserialize(d)?;
    Ok(rest
        .into_iter()
        .filter_map(|(name, value)| {
            let grouping = serde_json::from_value::<Grouping>(Value::String(name)).ok()?;
            match value {
                Value::Null => Some((grouping, None)),
                Value::String(key) => Some((grouping, Some(key))),
                _ => None,
            }
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Undated {
    pub events_report_total: u64,
    /// Selected population only: zero in a ranged read says nothing about
    /// undated events elsewhere in the ledger.
    pub events_undated: u64,
    pub reasons: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct IngestFreshness {
    pub status: String,
    pub reason: Option<String>,
    pub producers: Vec<ProducerFreshness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProducerFreshness {
    pub source_key: String,
    pub source_module: String,
    pub lineage: Option<String>,
    pub consumed_ordinal: Option<u64>,
    pub high_water_ordinal: Option<u64>,
    pub lag: Option<u64>,
    pub last_success_ms: Option<i64>,
    pub pending_known: u64,
    pub pending_unknown: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RateStaleness {
    pub as_of_ms: i64,
    pub measurements_total: u64,
    pub priced_measurements: u64,
    pub oldest_resolved_at_ms: Option<i64>,
    pub age_ms: Option<u64>,
}

/// How many calls in the report's range a publisher attributed, and how many
/// it couldn't, which the Analytics place shows beside an attribution split.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AttributionCoverage {
    pub attributed_calls: u64,
    pub unattributed_calls: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Report {
    #[serde(deserialize_with = "rows")]
    pub rows: Vec<Row>,
    /// The earliest dated call for the included computers, regardless of report filters.
    #[serde(default, deserialize_with = "first_recorded_ms")]
    pub first_recorded_ms: Option<i64>,
    /// Served totals aggregate stored roles before inclusive output, so a
    /// reasoning-only row can contribute to a total's output without its own.
    pub totals: Vec<Amounts>,
    pub undated: Undated,
    /// Source freshness is global, even when the report selects a small range.
    pub ingest_freshness: IngestFreshness,
    /// Rate staleness, unlike source freshness, covers the selected population.
    pub rate_staleness: RateStaleness,
    /// The module sends this only for project grouping, whose hierarchy is not
    /// yet resolved; the raw project keys still identify the returned groups.
    pub hierarchy_resolution: Option<String>,
    /// Only attribution requests carry coverage; its counts ignore attribution
    /// filters, so filtered rows need not cover the whole counted population.
    pub attribution_coverage: Option<AttributionCoverage>,
}

fn first_recorded_ms<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<i64>, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(value
        .as_i64()
        .filter(|&at| chrono::DateTime::from_timestamp_millis(at).is_some()))
}

pub fn report(body: &[u8]) -> Result<Report, Failure> {
    super::decode_reply(body)
}

/// Figures the module returned for one included computer, not a share computed
/// from the combined report.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputerReport {
    pub totals: Vec<Amounts>,
    pub ingest_freshness: IngestFreshness,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScopedReport {
    report: Report,
    computers: Computers,
    coverage: Option<Coverage<ComputerReport>>,
}

impl ScopedReport {
    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn computers(&self) -> Computers {
        self.computers
    }

    pub fn coverage(&self) -> Option<&Coverage<ComputerReport>> {
        self.coverage.as_ref()
    }

    /// Move the report and its coverage into the same cache entry without
    /// copying either on the window thread.
    pub fn into_parts(self) -> (Report, Option<Coverage<ComputerReport>>) {
        (self.report, self.coverage)
    }
}

pub fn report_scoped(body: &[u8], computers: Computers) -> Result<ScopedReport, Failure> {
    let mut result = scoped_result(body)?;
    let member = result
        .as_object_mut()
        .and_then(|map| map.remove("computers"));
    let mut coverage = Coverage::decode_report(computers, member, |totals, freshness| {
        Some(ComputerReport {
            totals: serde_json::from_value(totals).ok()?,
            ingest_freshness: serde_json::from_value(freshness).ok()?,
        })
    })
    .map_err(|_| Failure::Unreadable("invalid computer coverage".into()))?;
    if let Some(coverage) = &mut coverage {
        coverage
            .read_credits(
                result
                    .as_object_mut()
                    .and_then(|map| map.remove("credit_warnings")),
            )
            .map_err(|reason| Failure::Unreadable(reason.into()))?;
    }
    let report =
        serde_json::from_value(result).map_err(|error| Failure::Unreadable(error.to_string()))?;
    Ok(ScopedReport {
        report,
        computers,
        coverage,
    })
}

/// Name an incompatible pair without exposing wire dimension names. Other
/// refusals and messages without a pair keep the caller's usual fallback.
pub fn combination_reason(failure: &Failure) -> Option<String> {
    let Failure::Refused { code, message, .. } = failure else {
        return None;
    };
    if code != "combination_unavailable" {
        return None;
    }
    let pair = message.strip_prefix("dimension combination is not available: ")?;
    let mut dimensions = pair.split(',').map(str::trim);
    let first = dimensions.next().filter(|name| !name.is_empty())?;
    let second = dimensions.next().filter(|name| !name.is_empty())?;
    if dimensions.next().is_some() {
        return None;
    }
    Some(format!(
        concat!(
            crate::module_name!(ASTROCYTE),
            " can’t split by {} and {} together."
        ),
        dimension_words(first),
        dimension_words(second)
    ))
}

/// The size information Astrocyte could provide for a reply that did not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyTooLarge {
    /// Absent if the refusal does not report the encoded reply size.
    pub reply_bytes: Option<u64>,
    /// Absent if the refusal does not report the frame's byte limit.
    pub limit_bytes: Option<u64>,
    /// Absent for replies without rows or if the refusal omits the count.
    pub rows: Option<u64>,
}

/// The refusal code identifies the failure even if its size details are missing.
pub fn reply_too_large(failure: &Failure) -> Option<ReplyTooLarge> {
    let Failure::Refused { code, detail, .. } = failure else {
        return None;
    };
    if code != "reply_too_large" {
        return None;
    }
    let count = |field: &str| detail.as_ref()?.get(field)?.as_u64();
    Some(ReplyTooLarge {
        reply_bytes: count("reply_bytes"),
        limit_bytes: count("limit_bytes"),
        rows: count("rows"),
    })
}

fn dimension_words(name: &str) -> String {
    match name {
        "alfonso" => "Fonso".into(),
        "parent_alfonso" => "delegating Fonso".into(),
        "project_id" => "project".into(),
        "project" => "project folder".into(),
        other => other.replace('_', " "),
    }
}

/// Keep good rows even when one row's fields cannot be read. Do not log group
/// keys: account and project values can identify the person's work.
fn rows<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Row>, D::Error> {
    let values = Vec::<Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|value| match serde_json::from_value::<Row>(value) {
            Ok(row) => Some(row),
            Err(error) => {
                crate::log_line!("analytics: skipped unreadable spend row: {error}");
                None
            }
        })
        .collect())
}

pub async fn read(consumer: &SubcConsumer, params: &Request) -> Result<Report, Failure> {
    let (target, identity, body) = request(Op::SpendReport, &params.params());
    let bytes = crate::wire::call(consumer, target, identity, body, full_read_options())
        .await
        .map_err(|error| Failure::from_call(&error))?;
    report(&bytes)
}

pub(crate) fn prepare_scoped(params: &Request) -> (Op, Value) {
    (Op::SpendReport, params.params())
}

pub async fn read_scoped(
    consumer: &SubcConsumer,
    params: &Request,
) -> Result<ScopedReport, Failure> {
    let (op, params_value) = prepare_scoped(params);
    let (target, identity, body) = request(op, &params_value);
    let bytes = crate::wire::call(consumer, target, identity, body, full_read_options())
        .await
        .map_err(|error| Failure::from_call(&error))?;
    report_scoped(&bytes, params.computers)
}

#[cfg(test)]
mod worker_folders_tests;

#[cfg(test)]
mod spend_fleet_scoped {
    use super::*;
    use subc_protocol::RouteTarget;

    #[test]
    fn report_origin_is_a_single_filter_even_with_a_null_runner() {
        use crate::wire::analytics::first_recorded::Origin;
        let samples: Vec<Value> =
            serde_json::from_slice(fixture_bytes!("analytics-origin-v1-pretag/cases.json"))
                .unwrap();
        let case = |name| samples.iter().find(|row| row["name"] == name).unwrap();
        let outside = Request::new(Grain::Day, "UTC")
            .group_by(Grouping::Model, None)
            .origin(Origin::Unmanaged)
            .filter(Grouping::Runner, vec![None]);
        assert_eq!(outside.params(), case("public-unmanaged")["params"]);
        let fleet = outside.computers(Computers::All).by_day();
        assert_eq!(
            fleet.params()["where"],
            case("public-unmanaged")["params"]["where"]
        );
        assert_eq!(fleet.params()["computers"], "fleet");
        let managed = fleet.origin(Origin::CortexKit).params();
        assert_eq!(
            managed["where"]["origin"],
            case("report-cortexkit")["params"]["where"]["origin"]
        );
        assert!(managed.get("origin").is_none());
    }

    #[test]
    fn monthly_allowance_is_already_in_the_billed_total() {
        use crate::wire::analytics::computers::{Reason, Status};
        for (scope, bytes, list, credit, billed) in [
            (
                Computers::This,
                fixture_bytes!("analytics-allowance-v1/local-report.json").as_slice(),
                6_000_000,
                6_000_000,
                0,
            ),
            (
                Computers::All,
                fixture_bytes!("analytics-allowance-v1/fleet-report.json").as_slice(),
                12_000_000,
                10_000_000,
                2_000_000,
            ),
        ] {
            let served: Value = serde_json::from_slice(bytes).unwrap();
            assert_eq!(
                served["result"]["totals"][0]["allowance_credit"],
                json!({"currency":"USD", "nanos":credit})
            );
            let read = report_scoped(bytes, scope).unwrap();
            let report = read.report();
            assert_eq!(report.rows.len(), 1);
            assert_eq!(report.totals.len(), 1);
            for amounts in [&report.rows[0].amounts, &report.totals[0]] {
                assert_eq!(amounts.currency.as_deref(), Some("USD"));
                assert_eq!(amounts.list_value.as_ref().unwrap().nanos, list);
                assert_eq!(amounts.total_nanos, billed);
                assert_eq!(amounts.metered_nanos, billed);
                assert_eq!(amounts.deduced.as_ref().unwrap().nanos, billed);
            }
            if scope == Computers::This {
                assert!(read.coverage().is_none());
                continue;
            }
            let coverage = read.coverage().unwrap();
            assert!(coverage.partial());
            let entries = coverage.entries();
            assert_eq!(entries.len(), 3);
            for entry in &entries[..2] {
                let Status::Included { detail, .. } = &entry.status else {
                    panic!("expected a contributing computer")
                };
                assert_eq!(detail.totals.len(), 1);
                assert_eq!(detail.totals[0].total_nanos, 1_000_000);
                assert_eq!(
                    detail.totals[0].list_value.as_ref().unwrap().nanos,
                    6_000_000
                );
            }
            assert!(matches!(
                entries[2].status,
                Status::Excluded {
                    reason: Reason::OlderBuild,
                    ..
                }
            ));
        }
    }

    #[test]
    fn scoped_preparation_keeps_the_local_route_and_request_parameters() {
        // Synthetic request with both missing-value and empty-list filters.
        let report_request = Request::new(Grain::Range, "UTC")
            .group_by(Grouping::Model, Some(Grouping::Provider))
            .range(Range {
                from_ms: 12,
                to_ms: 34,
            })
            .filter(Grouping::Model, vec![Some("example-model".into()), None])
            .filter(Grouping::Provider, vec![]);
        let this = json!({
            "grouping": ["model", "provider"], "grain": "range", "timezone": "UTC",
            "from_ms": 12, "to_ms": 34,
            "where": {"model": ["example-model", null], "provider": []}
        });
        let mut all = this.clone();
        all["computers"] = json!("fleet");
        let all_request = report_request.clone().computers(Computers::All);

        for (report_request, expected) in [
            (report_request, this.clone()),
            (all_request.clone(), all),
            (all_request.computers(Computers::This), this),
        ] {
            for (report_request, expected) in [
                (report_request.clone(), expected.clone()),
                (report_request.by_day(), {
                    let mut day = expected;
                    day["grain"] = json!("day");
                    day
                }),
            ] {
                let (op, params) = prepare_scoped(&report_request);
                assert_eq!(op, Op::SpendReport);
                let (target, _, bytes) = request(op, &params);
                assert_eq!(
                    target,
                    RouteTarget::ManagementSurface {
                        module_id: "astrocyte".into(),
                    }
                );
                assert_eq!(
                    serde_json::from_slice::<Value>(&bytes).unwrap(),
                    json!({"method": "spend.report", "params": expected})
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../../../fixtures/analytics-reads-v4/",
                $name,
                ".json"
            ))
        };
    }

    macro_rules! v5_sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../../../fixtures/analytics-reads-v5/",
                $name,
                ".json"
            ))
        };
    }

    macro_rules! v7_sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../../../fixtures/analytics-reads-v7/",
                $name,
                ".json"
            ))
        };
    }

    /// Astrocyte once assigned part of a plan's fee by a matching rule and
    /// said how much in `by_rule_share`. It dropped the rule and the member
    /// (`analytics-reads-v7`). The frame that carried it reads as before,
    /// with its fee share on the row and on the total.
    #[test]
    fn a_fee_share_reads_without_the_rule_share_astrocyte_dropped() {
        let raw: Value = serde_json::from_slice(v7_sample!("range-attribution-where")).unwrap();
        assert!(
            raw["result"]["totals"][0]["deduced"]
                .get("by_rule_share")
                .is_none()
        );
        let reply = report(v7_sample!("range-attribution-where")).unwrap();
        let share = reply.totals[0].deduced.as_ref().unwrap();
        assert_eq!(
            (share.currency.as_str(), share.nanos, share.pending_days),
            ("USD", 430_107_527, 0)
        );
        assert_eq!(
            reply.rows[0].amounts.deduced.as_ref().unwrap().nanos,
            430_107_527
        );
    }

    /// The first recorded call stands on every reply, whatever its range, and
    /// a fleet's leaves out the computer that couldn't answer.
    #[test]
    fn every_recorded_reply_names_the_first_recorded_call() {
        let cases: Value = serde_json::from_str(fixture!("analytics-reads-v8/cases.json")).unwrap();
        for (name, computers, partial) in [
            ("this", Computers::This, None),
            ("fleet-one-offline", Computers::All, Some(true)),
        ] {
            let case = cases["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|case| case["name"] == name)
                .unwrap();
            let exchange = &case["exchanges"][0];
            let reply = report_scoped(exchange["reply"].to_string().as_bytes(), computers).unwrap();
            let first = reply.report().first_recorded_ms.unwrap();
            assert_eq!(first, 21_600_000, "{name}");
            assert!(first < exchange["request"]["params"]["from_ms"].as_i64().unwrap());
            assert_eq!(reply.coverage().map(|it| it.partial()), partial, "{name}");
        }
    }

    #[test]
    fn range_replies_keep_the_widened_bucket_and_group_totals() {
        let attributed = report(v5_sample!("range-attribution-where")).unwrap();
        let today = report(v5_sample!("range-ends-today")).unwrap();
        for (reply, calls, output) in [(&attributed, 1, 50), (&today, 4, 126)] {
            let [row] = reply.rows.as_slice() else {
                panic!("expected one range row");
            };
            assert_eq!((row.bucket_start_ms, row.bucket_end_ms), (0, 172_800_000));
            assert_eq!(row.amounts.events_total, calls);
            assert_eq!(row.amounts.tokens.output, Some(output));
            assert_eq!(reply.totals[0].events_total, calls);
        }
        let row = &attributed.rows[0];
        assert_eq!(row.groups.len(), 2);
        assert_eq!(row.groups[&Grouping::Workload].as_deref(), Some("summary"));
        assert_eq!(
            row.groups[&Grouping::ParentAlfonso].as_deref(),
            Some("agent_fixture")
        );
        assert!(today.rows[0].groups.is_empty());
    }

    #[test]
    fn oversized_reply_refusal_keeps_its_size_limit_and_row_count() {
        let bytes = v5_sample!("reply-too-large");
        let failure = report(bytes).unwrap_err();
        let expected = Some(ReplyTooLarge {
            reply_bytes: Some(3426),
            limit_bytes: Some(3425),
            rows: Some(4),
        });
        assert_eq!(reply_too_large(&failure), expected);
        assert_eq!(
            reply_too_large(&report(sample!("range-too-large")).unwrap_err()),
            None
        );

        // The client can deliver the same error as a call refusal, not bytes.
        let frame: Value = serde_json::from_slice(bytes).unwrap();
        let error = subc_client_rs::CallError::Module(
            serde_json::from_value(frame["error"].clone()).unwrap(),
        );
        assert_eq!(reply_too_large(&Failure::from_call(&error)), expected);
    }

    #[test]
    fn oversized_reply_does_not_need_every_size_field() {
        let failure = report(
            br#"{"error":{"code":"reply_too_large","message":"too large","detail":{"reply_bytes":"unknown","limit_bytes":3425}}}"#,
        )
        .unwrap_err();
        assert_eq!(
            reply_too_large(&failure),
            Some(ReplyTooLarge {
                reply_bytes: None,
                limit_bytes: Some(3425),
                rows: None,
            })
        );
    }

    #[test]
    fn ordinary_v4_successes_keep_all_rows_and_served_totals() {
        for (bytes, row_count) in [
            (sample!("one-grouping").as_slice(), 4),
            (sample!("two-groupings").as_slice(), 4),
            (sample!("runner-harness").as_slice(), 4),
            (sample!("hour").as_slice(), 2),
            (sample!("where-null").as_slice(), 3),
            (sample!("range").as_slice(), 1),
            (sample!("plan").as_slice(), 1),
            (sample!("plan-account").as_slice(), 1),
            (sample!("where-plan").as_slice(), 2),
            (sample!("pending").as_slice(), 2),
            (sample!("no-usd-fees").as_slice(), 1),
        ] {
            let reply = report(bytes).unwrap();
            assert_eq!(reply.rows.len(), row_count);
            assert_eq!(reply.totals.len(), 1);
            assert_eq!(reply.attribution_coverage, None);
            for amounts in reply
                .rows
                .iter()
                .map(|row| &row.amounts)
                .chain(&reply.totals)
            {
                let value = amounts.list_value.as_ref().unwrap();
                assert_eq!(value.currency, "USD");
                assert_eq!(value.base_rate_tier_untested_tokens, 0);
            }
        }
    }

    #[test]
    fn every_attribution_success_keeps_its_requested_group_keys() {
        use Grouping::*;

        for (bytes, expected) in [
            (
                sample!("attribution-alfonso").as_slice(),
                vec![
                    vec![(Alfonso, None)],
                    vec![(Alfonso, Some("agent_fixture"))],
                ],
            ),
            (
                sample!("attribution-parent").as_slice(),
                vec![
                    vec![(ParentAlfonso, None)],
                    vec![(ParentAlfonso, Some("agent_fixture"))],
                ],
            ),
            (
                sample!("attribution-workload").as_slice(),
                vec![
                    vec![(Workload, Some("mason"))],
                    vec![(Workload, Some("summary"))],
                ],
            ),
            (
                sample!("attribution-project-id").as_slice(),
                vec![vec![(ProjectId, Some("project_fixture"))]],
            ),
            (
                sample!("attribution-workspace").as_slice(),
                vec![vec![(Workspace, Some("workspace_fixture"))]],
            ),
            (
                sample!("attribution-alfonso-model").as_slice(),
                vec![
                    vec![(Alfonso, None), (Model, Some("beta"))],
                    vec![(Alfonso, Some("agent_fixture")), (Model, Some("alpha"))],
                ],
            ),
            (
                sample!("attribution-workload-parent").as_slice(),
                vec![
                    vec![(Workload, Some("mason")), (ParentAlfonso, None)],
                    vec![
                        (Workload, Some("summary")),
                        (ParentAlfonso, Some("agent_fixture")),
                    ],
                ],
            ),
            (
                sample!("attribution-filter").as_slice(),
                vec![vec![(Workload, Some("mason"))]],
            ),
            (
                sample!("attribution-null").as_slice(),
                vec![vec![(Alfonso, None)]],
            ),
            (
                sample!("attribution-unattributed").as_slice(),
                vec![vec![(Alfonso, None)]],
            ),
        ] {
            let reply = report(bytes).unwrap();
            let keys: Vec<BTreeMap<_, _>> = reply
                .rows
                .iter()
                .map(|row| {
                    row.groups
                        .iter()
                        .map(|(&dimension, key)| (dimension, key.as_deref()))
                        .collect()
                })
                .collect();
            let expected: Vec<BTreeMap<_, _>> =
                expected.into_iter().map(BTreeMap::from_iter).collect();
            assert_eq!(keys, expected);
        }
    }

    #[test]
    fn attribution_null_keys_stay_distinct_from_absent_dimensions() {
        for bytes in [
            sample!("attribution-alfonso").as_slice(),
            sample!("attribution-unattributed").as_slice(),
        ] {
            let mut frame: Value = serde_json::from_slice(bytes).unwrap();
            frame["result"]["rows"][0]["future_dimension"] = json!("future key");
            let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
            assert_eq!(reply.rows[0].groups.get(&Grouping::Alfonso), Some(&None));
            assert!(!reply.rows[0].groups.contains_key(&Grouping::ProjectId));
            assert_eq!(reply.rows[0].groups.len(), 1);
        }
    }

    #[test]
    fn attribution_coverage_keeps_served_counts_and_population() {
        for (bytes, attributed_calls, unattributed_calls, has_attribution_filter) in [
            (sample!("attribution-alfonso").as_slice(), 2, 0, false),
            (sample!("attribution-parent").as_slice(), 2, 0, false),
            (sample!("attribution-workload").as_slice(), 2, 0, false),
            (sample!("attribution-project-id").as_slice(), 2, 0, false),
            (sample!("attribution-workspace").as_slice(), 2, 0, false),
            (sample!("attribution-alfonso-model").as_slice(), 2, 0, false),
            (
                sample!("attribution-workload-parent").as_slice(),
                2,
                0,
                false,
            ),
            (sample!("attribution-filter").as_slice(), 1, 0, true),
            (sample!("attribution-null").as_slice(), 2, 0, true),
            (sample!("attribution-unattributed").as_slice(), 0, 3, false),
        ] {
            let reply = report(bytes).unwrap();
            assert_eq!(
                reply.attribution_coverage,
                Some(AttributionCoverage {
                    attributed_calls,
                    unattributed_calls,
                })
            );
            if !has_attribution_filter {
                assert_eq!(
                    attributed_calls + unattributed_calls,
                    reply
                        .totals
                        .iter()
                        .map(|total| total.events_total)
                        .sum::<u64>()
                );
            }
        }

        // Coverage ignores attribution filters, per the producer README, so
        // selecting only the null Alfonso key leaves a larger coverage population.
        let filtered = report(sample!("attribution-null")).unwrap();
        assert_eq!(filtered.totals[0].events_total, 1);
        assert_eq!(filtered.rows.len(), 1);
    }

    #[test]
    fn attribution_rows_keep_served_rounding_instead_of_rebuilding_totals() {
        let reply = report(sample!("attribution-alfonso")).unwrap();
        assert_eq!(
            reply.rows[0].amounts.deduced.as_ref().unwrap().nanos,
            430_107_527
        );
        assert_eq!(
            reply.rows[1].amounts.deduced.as_ref().unwrap().nanos,
            215_053_763
        );
        assert_eq!(reply.totals[0].deduced.as_ref().unwrap().nanos, 645_161_290);
        assert_eq!(reply.totals[0].list_value.as_ref().unwrap().nanos, 600_000);
        assert_eq!(reply.totals[0].total_nanos, 0);
        assert_eq!(
            report(sample!("attribution-workload")).unwrap().totals,
            reply.totals
        );
    }

    #[test]
    fn plan_and_plan_account_keys_are_decoded() {
        let plan = report(sample!("plan")).unwrap();
        assert_eq!(
            plan.rows[0].groups.get(&Grouping::Plan),
            Some(&Some("provider".into()))
        );
        assert_eq!(plan.rows[0].groups.len(), 1);
        let account = report(sample!("plan-account")).unwrap();
        assert_eq!(
            account.rows[0].groups.get(&Grouping::Plan),
            Some(&Some("provider".into()))
        );
        assert_eq!(
            account.rows[0].groups.get(&Grouping::PlanAccount),
            Some(&Some("account".into()))
        );
        assert_eq!(account.rows[0].groups.len(), 2);
        let pending = report(sample!("pending")).unwrap();
        assert_eq!(
            pending.rows[0].groups.get(&Grouping::Plan),
            Some(&Some("pending".into()))
        );
        assert_eq!(
            pending.rows[0].groups.get(&Grouping::PlanAccount),
            Some(&None)
        );
    }

    #[test]
    fn plan_values_and_deduced_fees_are_exact_despite_zero_recorded_spend() {
        for bytes in [
            sample!("plan").as_slice(),
            sample!("plan-account").as_slice(),
        ] {
            let reply = report(bytes).unwrap();
            for amounts in [&reply.rows[0].amounts, &reply.totals[0]] {
                assert_eq!(amounts.total_nanos, 0);
                assert_eq!(amounts.metered_nanos, 0);
                assert_eq!(amounts.list_value.as_ref().unwrap().nanos, 600_000);
                assert_eq!(amounts.deduced.as_ref().unwrap().nanos, 645_161_290);
                assert_eq!(amounts.deduced.as_ref().unwrap().currency, "USD");
                assert_eq!(amounts.deduced.as_ref().unwrap().pending_days, 0);
            }
            assert_eq!(reply.rows[0].amounts.deduced_unspread_nanos, None);
            assert_eq!(reply.totals[0].deduced_unspread_nanos, Some(0));
            assert_eq!(reply.totals[0].deduced_non_usd_plans, Some(0));
            assert_eq!(reply.totals[0].deduced_conflict_plans, Some(0));
        }
        let filtered = report(sample!("where-plan")).unwrap();
        for (row, model, list, deduced) in [
            (&filtered.rows[0], "alpha", 200_000, 215_053_763),
            (&filtered.rows[1], "beta", 400_000, 430_107_527),
        ] {
            assert_eq!(row.groups[&Grouping::Model].as_deref(), Some(model));
            assert_eq!(row.groups.len(), 1);
            assert_eq!(row.amounts.total_nanos, 0);
            assert_eq!(row.amounts.list_value.as_ref().unwrap().nanos, list);
            assert_eq!(row.amounts.deduced.as_ref().unwrap().nanos, deduced);
        }
        // Served totals round exact shares once, not once per displayed row.
        assert_eq!(
            filtered.totals[0].deduced.as_ref().unwrap().nanos,
            645_161_290
        );
    }

    #[test]
    fn optional_valuation_members_preserve_absence_and_exact_nested_values() {
        let mut frame: Value = serde_json::from_slice(sample!("plan")).unwrap();
        let total = &mut frame["result"]["totals"][0];
        total["list_value"]["base_rate_tier_untested_tokens"] = json!(123);
        total["list_value"]["unvalued"] = json!({
            "measurements": 2, "tokens": 17, "by_reason": {"no_rate": 1, "non_usd": 1}
        });
        total["deduced_non_usd_plans"] = json!(3);
        total["deduced_conflict_plans"] = json!(2);
        total
            .as_object_mut()
            .unwrap()
            .remove("deduced_unspread_nanos");
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        let total = &reply.totals[0];
        let value = total.list_value.as_ref().unwrap();
        assert_eq!(value.base_rate_tier_untested_tokens, 123);
        assert_eq!(value.unvalued.measurements, 2);
        assert_eq!(value.unvalued.tokens, 17);
        assert_eq!(value.unvalued.by_reason["no_rate"], 1);
        assert_eq!(value.unvalued.by_reason["non_usd"], 1);
        assert_eq!(total.deduced_non_usd_plans, Some(3));
        assert_eq!(total.deduced_conflict_plans, Some(2));
        assert_eq!(total.deduced_unspread_nanos, None);

        let mut older: Value = serde_json::from_slice(sample!("plan")).unwrap();
        for member in [
            "list_value",
            "deduced",
            "deduced_unspread_nanos",
            "deduced_non_usd_plans",
            "deduced_conflict_plans",
        ] {
            older["result"]["totals"][0]
                .as_object_mut()
                .unwrap()
                .remove(member);
        }
        let reply = report(&serde_json::to_vec(&older).unwrap()).unwrap();
        assert_eq!(reply.totals[0].list_value, None);
        assert_eq!(reply.totals[0].deduced, None);
        for member in ["nanos", "not_yet_valued_hours", "unvalued"] {
            let mut incomplete = frame.clone();
            incomplete["result"]["totals"][0]["list_value"]
                .as_object_mut()
                .unwrap()
                .remove(member);
            assert!(matches!(
                report(&serde_json::to_vec(&incomplete).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
    }

    #[test]
    fn plan_dimensions_serialize_in_grouping_and_filters() {
        assert_eq!(
            Request::new(Grain::Day, "UTC")
                .group_by(Grouping::Plan, Some(Grouping::PlanAccount))
                .filter(Grouping::Plan, vec![Some("provider".into())])
                .filter(Grouping::PlanAccount, vec![None])
                .params(),
            json!({"grouping": ["plan", "plan_account"], "grain": "day", "timezone": "UTC",
                "where": {"plan": ["provider"], "plan_account": [null]}})
        );
    }

    #[test]
    fn one_grouping_keeps_tokens_units_and_currency_totals() {
        let reply = report(sample!("one-grouping")).unwrap();
        assert_eq!(reply.rows.len(), 4);
        let row = &reply.rows[0];
        assert_eq!(row.groups[&Grouping::Producer].as_deref(), Some("broca"));
        assert_eq!(row.groups.len(), 1);
        assert_eq!(row.amounts.currency, None);
        assert_eq!(row.amounts.total_nanos, 0);
        assert_eq!(row.amounts.metered_nanos, 0);
        assert_eq!(row.measurements_total, 6);
        assert_eq!(row.amounts.events_total, 1);
        assert_eq!(row.amounts.events_priced, 0);
        assert_eq!(row.amounts.events_unpriced, 1);
        assert_eq!(row.amounts.cost_sample_n, 0);
        assert_eq!(row.amounts.zero_measurement_events, 0);
        assert_eq!(row.unpriced_events_by_reason["not_yet_priced"], 1);
        assert!(row.unpriced_measurements_by_reason.is_empty());
        assert_eq!(
            row.amounts.tokens,
            Tokens {
                input: Some(100),
                output: Some(42),
                reasoning: Some(12),
                cache_read: None,
                cache_write: Some(8),
                cache_write_5m: Some(3),
                cache_write_1h: Some(5),
            }
        );
        assert_eq!(
            row.amounts.units,
            vec![Unit {
                role: "duration".into(),
                unit: "second".into(),
                quantity: Some(Quantity {
                    units: 2,
                    exponent: 0
                }),
                unknown_quantities: None,
            }]
        );
        assert_eq!(row.amounts.unknown_quantities, None);
        assert_eq!(reply.totals.len(), 1);
        let total = &reply.totals[0];
        assert_eq!(total.events_total, 4);
        assert_eq!(total.events_unpriced, 4);
        assert_eq!(total.tokens.input, Some(300));
        assert_eq!(total.tokens.output, Some(126));
        assert_eq!(total.tokens.reasoning, Some(36));
        assert_eq!(total.tokens.cache_write, Some(24));
        assert_eq!(total.tokens.cache_write_5m, Some(9));
        assert_eq!(total.tokens.cache_write_1h, Some(15));
        assert_eq!(
            total.units[0].quantity,
            Some(Quantity {
                units: 6,
                exponent: 0
            })
        );
        assert_eq!(total.unknown_quantities.as_ref().unwrap()["input"], 1);
        assert_eq!(reply.undated.events_report_total, 4);
        assert_eq!(reply.undated.events_undated, 0);
        assert!(reply.undated.reasons.is_empty());
    }

    #[test]
    fn two_groupings_keep_unknown_keys_distinct_from_unrequested_dimensions() {
        let reply = report(sample!("two-groupings")).unwrap();
        assert_eq!(reply.rows.len(), 4);
        let row = &reply.rows[1];
        assert_eq!(row.groups[&Grouping::Producer].as_deref(), Some("opencode"));
        assert_eq!(row.groups[&Grouping::Model].as_deref(), Some("beta"));
        assert_eq!(row.amounts.tokens.output, Some(42));
        assert_eq!(
            reply.rows[0].groups[&Grouping::Model].as_deref(),
            Some("alpha")
        );
        let unknown = &reply.rows[2];
        assert_eq!(unknown.groups[&Grouping::Producer].as_deref(), Some("pi"));
        assert_eq!(unknown.groups[&Grouping::Model], None);
        assert!(!unknown.groups.contains_key(&Grouping::Project));
        assert_eq!(unknown.amounts.tokens.input, None);
        assert_eq!(unknown.amounts.tokens.output, None);
        assert!(unknown.amounts.units.is_empty());
        assert_eq!(
            unknown.amounts.unknown_quantities.as_ref().unwrap()["input"],
            1
        );
        assert_eq!(reply.hierarchy_resolution, None);
    }

    #[test]
    fn hourly_buckets_and_widened_range_keep_served_edges() {
        let hourly = report(sample!("hour")).unwrap();
        assert_eq!(hourly.rows.len(), 2);
        assert_eq!(
            (hourly.rows[0].bucket_start_ms, hourly.rows[0].bucket_end_ms),
            (0, 3_600_000)
        );
        assert_eq!(
            (hourly.rows[1].bucket_start_ms, hourly.rows[1].bucket_end_ms),
            (3_600_000, 7_200_000)
        );
        assert!(hourly.rows[0].groups.is_empty());
        assert_eq!(hourly.rows[0].amounts.tokens.output, Some(42));
        assert_eq!(hourly.totals[0].tokens.output, Some(84));
        let ranged = report(sample!("range")).unwrap();
        assert_eq!(ranged.rows.len(), 1);
        assert_eq!(
            (ranged.rows[0].bucket_start_ms, ranged.rows[0].bucket_end_ms),
            (0, 86_400_000)
        );
        assert_eq!(ranged.rows[0].measurements_total, 13);
        assert_eq!(ranged.totals[0].tokens.input, Some(200));
        assert_eq!(ranged.totals[0].tokens.output, Some(84));
    }

    #[test]
    fn where_null_keeps_filtered_population_and_global_source_freshness() {
        let reply = report(sample!("where-null")).unwrap();
        assert_eq!(reply.rows.len(), 3);
        assert_eq!(
            reply.rows[0].groups[&Grouping::Producer].as_deref(),
            Some("broca")
        );
        assert_eq!(
            reply.rows[1].groups[&Grouping::Producer].as_deref(),
            Some("pi")
        );
        assert_eq!(reply.rows[2].bucket_start_ms, 86_400_000);
        assert_eq!(reply.totals[0].events_total, 3);
        assert_eq!(reply.totals[0].tokens.input, Some(200));
        assert_eq!(
            reply.totals[0].unknown_quantities.as_ref().unwrap()["input"],
            1
        );
        assert_eq!(reply.undated.events_report_total, 3);
        assert_eq!(
            reply.rate_staleness,
            RateStaleness {
                as_of_ms: 0,
                measurements_total: 13,
                priced_measurements: 0,
                oldest_resolved_at_ms: None,
                age_ms: None,
            }
        );
        assert_eq!(reply.ingest_freshness.status, "unavailable");
        assert_eq!(
            reply.ingest_freshness.reason.as_deref(),
            Some("producer_relationship_state_unavailable")
        );
        assert_eq!(
            reply.ingest_freshness.producers,
            vec![ProducerFreshness {
                source_key: "broca".into(),
                source_module: "broca".into(),
                lineage: None,
                consumed_ordinal: None,
                high_water_ordinal: None,
                lag: None,
                last_success_ms: None,
                pending_known: 0,
                pending_unknown: true,
            }]
        );
        let unfiltered = report(sample!("one-grouping")).unwrap();
        assert_eq!(unfiltered.rate_staleness.measurements_total, 19);
        assert_eq!(unfiltered.ingest_freshness, reply.ingest_freshness);
    }

    #[test]
    fn every_refusal_preserves_its_code_and_message() {
        let refusals: &[(&[u8], &str, &str)] = &[
            (
                sample!("invalid-grouping-where"),
                "invalid_grouping",
                "unknown grouping dimension 'not_a_dimension'",
            ),
            (
                sample!("invalid-filter"),
                "invalid_filter",
                "filter 'producer' must contain at least one value",
            ),
            (
                sample!("invalid-range"),
                "invalid_range",
                "from_ms and to_ms must be supplied together, with from_ms < to_ms",
            ),
            (
                sample!("invalid-range-missing-end"),
                "invalid_range",
                "from_ms and to_ms must be supplied together, with from_ms < to_ms",
            ),
            (
                sample!("range-too-large"),
                "range_too_large",
                "reports are limited to 400 days (week/month may widen by one bucket on each side); hour reports require at most 744 UTC hours after widening: align the range or shorten it",
            ),
            (
                sample!("hour-no-range"),
                "range_too_large",
                "reports are limited to 400 days (week/month may widen by one bucket on each side); hour reports require at most 744 UTC hours after widening: align the range or shorten it",
            ),
            (
                sample!("hour-range-too-large"),
                "range_too_large",
                "reports are limited to 400 days (week/month may widen by one bucket on each side); hour reports require at most 744 UTC hours after widening: align the range or shorten it",
            ),
            (
                sample!("hour-timezone-unsupported"),
                "hour_timezone_unsupported",
                "hour grain requires whole-hour UTC offsets throughout the range",
            ),
            (
                sample!("malformed"),
                "malformed",
                "report params: unknown field `unexpected`, expected one of `grouping`, `grain`, `timezone`, `from_ms`, `to_ms`, `where`",
            ),
            (
                sample!("unavailable-grouping-task"),
                "dimension_unavailable",
                "dimension 'task' is not available",
            ),
            (
                sample!("unavailable-where-task"),
                "dimension_unavailable",
                "dimension 'task' is not available",
            ),
            (
                sample!("attribution-combination-legacy-project"),
                "combination_unavailable",
                "dimension combination is not available: alfonso, project",
            ),
            (
                sample!("attribution-combination-provider-model"),
                "combination_unavailable",
                "dimension combination is not available: model, provider",
            ),
        ];
        for (body, code, message) in refusals {
            assert_eq!(
                report(body),
                Err(Failure::Refused {
                    code: (*code).into(),
                    message: (*message).into(),
                    detail: None,
                })
            );
        }
    }

    #[test]
    fn combination_refusals_name_the_pair_in_plain_words() {
        for (bytes, expected) in [
            (
                sample!("attribution-combination-legacy-project").as_slice(),
                "Spending Tracker can’t split by Fonso and project folder together.",
            ),
            (
                sample!("attribution-combination-provider-model").as_slice(),
                "Spending Tracker can’t split by model and provider together.",
            ),
        ] {
            let failure = report(bytes).unwrap_err();
            assert_eq!(combination_reason(&failure).as_deref(), Some(expected));
        }
        for (pair, expected) in [
            (
                "parent_alfonso, project_id",
                "Spending Tracker can’t split by delegating Fonso and project together.",
            ),
            (
                "workload, workspace",
                "Spending Tracker can’t split by workload and workspace together.",
            ),
            (
                "future_dimension, account",
                "Spending Tracker can’t split by future dimension and account together.",
            ),
        ] {
            let failure = Failure::Refused {
                code: "combination_unavailable".into(),
                message: format!("dimension combination is not available: {pair}"),
                detail: None,
            };
            assert_eq!(combination_reason(&failure).as_deref(), Some(expected));
        }
        for failure in [
            report(sample!("unavailable-grouping-task")).unwrap_err(),
            Failure::Unreadable("not JSON".into()),
            Failure::Transport("connection lost".into()),
            Failure::Refused {
                code: "combination_unavailable".into(),
                message: "a future refusal format".into(),
                detail: None,
            },
            Failure::Refused {
                code: "combination_unavailable".into(),
                message: "dimension combination is not available: alfonso".into(),
                detail: None,
            },
            Failure::Refused {
                code: "combination_unavailable".into(),
                message: "dimension combination is not available: alfonso, ".into(),
                detail: None,
            },
            Failure::Refused {
                code: "combination_unavailable".into(),
                message: "dimension combination is not available: alfonso, model, project".into(),
                detail: None,
            },
        ] {
            assert_eq!(combination_reason(&failure), None);
        }
    }

    #[test]
    fn bare_and_double_wrapped_reports_are_unreadable() {
        let frame: Value = serde_json::from_slice(sample!("one-grouping")).unwrap();
        for wrong in [&frame["result"], &json!({"result": frame})] {
            assert!(matches!(
                report(&serde_json::to_vec(wrong).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
    }

    #[test]
    fn an_unreadable_group_row_keeps_its_neighbours_and_the_served_total() {
        let mut frame: Value = serde_json::from_slice(sample!("two-groupings")).unwrap();
        frame["result"]["rows"][1]["tokens"]["input"] = json!("unknown");
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.rows.len(), 3);
        assert_eq!(
            reply.rows[0].groups[&Grouping::Model].as_deref(),
            Some("alpha")
        );
        assert_eq!(reply.rows[1].groups[&Grouping::Model], None);
        assert_eq!(reply.rows[2].bucket_start_ms, 86_400_000);
        assert_eq!(reply.totals[0].tokens.input, Some(300));
        assert_eq!(reply.totals[0].events_total, 4);
    }

    #[test]
    fn a_row_member_this_app_does_not_know_leaves_the_row_readable() {
        let mut frame: Value = serde_json::from_slice(sample!("two-groupings")).unwrap();
        for row in frame["result"]["rows"].as_array_mut().unwrap() {
            row["list_value_nanos"] = json!(1_000);
        }
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.rows.len(), 4);
        assert_eq!(
            reply.rows[0].groups[&Grouping::Model].as_deref(),
            Some("alpha")
        );
        assert_eq!(reply.rows[0].groups.len(), 2, "model and producer only");
    }

    #[test]
    fn a_report_by_runner_and_program_keeps_a_call_no_runner_ran() {
        let reply = report(sample!("runner-harness")).unwrap();
        let groups = |harness: &str| {
            let row = reply
                .rows
                .iter()
                .find(|row| row.groups[&Grouping::Harness].as_deref() == Some(harness))
                .unwrap();
            row.groups[&Grouping::Runner].clone()
        };
        assert_eq!(groups("broca").as_deref(), Some("broca"));
        assert_eq!(groups("opencode").as_deref(), Some("thalamus"));
        // A person's own Pi session: no runner ran it, so its runner is null,
        // kept as no name rather than dropped.
        assert_eq!(groups("pi"), None);
    }

    #[test]
    fn required_arrays_do_not_silently_become_empty_reports_or_units() {
        let frame: Value = serde_json::from_slice(sample!("one-grouping")).unwrap();
        for key in ["rows", "totals"] {
            for missing in [true, false] {
                let mut changed = frame.clone();
                if missing {
                    changed["result"].as_object_mut().unwrap().remove(key);
                } else {
                    changed["result"][key] = Value::Null;
                }
                assert!(matches!(
                    report(&serde_json::to_vec(&changed).unwrap()),
                    Err(Failure::Unreadable(_))
                ));
            }
        }
        let mut changed = frame.clone();
        changed["result"]["rows"][0]
            .as_object_mut()
            .unwrap()
            .remove("units");
        assert_eq!(
            report(&serde_json::to_vec(&changed).unwrap())
                .unwrap()
                .rows
                .len(),
            3
        );
        changed["result"]["totals"][0]
            .as_object_mut()
            .unwrap()
            .remove("units");
        assert!(matches!(
            report(&serde_json::to_vec(&changed).unwrap()),
            Err(Failure::Unreadable(_))
        ));
        let mut empty = frame;
        empty["result"]["rows"] = json!([]);
        empty["result"]["totals"] = json!([]);
        let reply = report(&serde_json::to_vec(&empty).unwrap()).unwrap();
        assert!(reply.rows.is_empty() && reply.totals.is_empty());
    }

    #[test]
    fn exact_units_keep_decimal_exponents_and_unknown_measurements() {
        let mut frame: Value = serde_json::from_slice(sample!("one-grouping")).unwrap();
        frame["result"]["rows"][0]["units"] = json!([
            {"role": "duration", "unit": "second", "quantity": {"units": 125, "exponent": -2}, "unknown_quantities": 1},
            {"role": "image", "unit": "image", "unknown_quantities": 2}
        ]);
        frame["result"]["rows"][0]["tokens"]["input"] = json!(0);
        frame["result"]["rows"][0]["tokens"]
            .as_object_mut()
            .unwrap()
            .remove("output");
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        let row = &reply.rows[0];
        let duration = &row.amounts.units[0];
        assert_eq!(
            duration.quantity,
            Some(Quantity {
                units: 125,
                exponent: -2
            })
        );
        assert_eq!(duration.quantity.unwrap().for_drawing(), 1.25);
        assert_eq!(duration.unknown_quantities, Some(1));
        assert_eq!(row.amounts.units[1].quantity, None);
        assert_eq!(row.amounts.units[1].unknown_quantities, Some(2));
        assert_eq!(row.amounts.tokens.input, Some(0));
        assert_eq!(row.amounts.tokens.output, None);
        assert_eq!(row.amounts.tokens.reasoning, Some(12));
        assert_eq!(reply.totals[0].tokens.output, Some(126));
    }

    #[test]
    fn request_builder_names_contract_members_and_preserves_null_filters() {
        let params = Request::new(Grain::Day, "Europe/Istanbul")
            .group_by(Grouping::Producer, Some(Grouping::Model))
            .range(Range {
                from_ms: 1,
                to_ms: 86_400_001,
            })
            .filter(
                Grouping::Producer,
                vec![Some("broca".into()), Some("pi".into())],
            )
            .filter(Grouping::WorkClass, vec![None])
            .params();
        assert_eq!(
            params,
            json!({
                "grouping": ["producer", "model"], "grain": "day", "timezone": "Europe/Istanbul",
                "from_ms": 1, "to_ms": 86_400_001,
                "where": {"producer": ["broca", "pi"], "work_class": [null]}
            })
        );
        assert_eq!(
            Request::new(Grain::Hour, "UTC")
                .range(Range {
                    from_ms: 0,
                    to_ms: 7_200_000
                })
                .params(),
            json!({
                "grouping": [], "grain": "hour", "timezone": "UTC", "from_ms": 0, "to_ms": 7_200_000
            })
        );
        assert_eq!(
            Request::new(Grain::Week, "UTC")
                .group_by(Grouping::Provider, None)
                .params(),
            json!({
                "grouping": ["provider"], "grain": "week", "timezone": "UTC"
            })
        );
        assert_eq!(
            Request::new(Grain::Month, "UTC")
                .filter(Grouping::Producer, vec![])
                .params(),
            json!({
                "grouping": [], "grain": "month", "timezone": "UTC", "where": {"producer": []}
            })
        );
        let (_, _, body) = request(Op::SpendReport, &params);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"method": "spend.report", "params": params})
        );
        assert_eq!(Op::SpendReport.module(), "astrocyte");
        assert_eq!(Op::SpendReport.target(), Op::SpendQuotaHistory.target());
    }

    #[test]
    fn attribution_dimensions_serialize_as_groupings_and_nullable_filters() {
        for (dimension, name, key) in [
            (Grouping::Alfonso, "alfonso", "agent_fixture"),
            (Grouping::ParentAlfonso, "parent_alfonso", "agent_fixture"),
            (Grouping::Workload, "workload", "mason"),
            (Grouping::ProjectId, "project_id", "project_fixture"),
            (Grouping::Workspace, "workspace", "workspace_fixture"),
        ] {
            let params = Request::new(Grain::Day, "UTC")
                .range(Range {
                    from_ms: 0,
                    to_ms: 86_400_000,
                })
                .group_by(dimension, Some(Grouping::Model))
                .filter(dimension, vec![Some(key.into()), None])
                .filter(Grouping::Model, vec![Some("alpha".into())])
                .params();
            let expected = json!({
                "grouping": [name, "model"], "grain": "day", "timezone": "UTC",
                "from_ms": 0, "to_ms": 86_400_000,
                "where": {name: [key, null], "model": ["alpha"]}
            });
            assert_eq!(params, expected);
            let (_, _, body) = request(Op::SpendReport, &params);
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"method": "spend.report", "params": expected})
            );
        }
        assert_eq!(
            Request::new(Grain::Day, "UTC")
                .group_by(Grouping::Workload, Some(Grouping::ParentAlfonso))
                .filter(Grouping::Provider, vec![Some("openai".into())])
                .params(),
            json!({
                "grouping": ["workload", "parent_alfonso"], "grain": "day", "timezone": "UTC",
                "where": {"provider": ["openai"]}
            })
        );
    }

    #[test]
    fn every_supported_or_recognized_dimension_keeps_its_wire_name() {
        for (grouping, name) in [
            (Grouping::Provider, "provider"),
            (Grouping::Model, "model"),
            (Grouping::Account, "account"),
            (Grouping::AuthSelection, "auth_selection"),
            (Grouping::ChargeBasis, "charge_basis"),
            (Grouping::WorkClass, "work_class"),
            (Grouping::Project, "project"),
            (Grouping::Producer, "producer"),
            (Grouping::Runner, "runner"),
            (Grouping::Harness, "harness"),
            (Grouping::Plan, "plan"),
            (Grouping::PlanAccount, "plan_account"),
            (Grouping::Alfonso, "alfonso"),
            (Grouping::ParentAlfonso, "parent_alfonso"),
            (Grouping::Workload, "workload"),
            (Grouping::ProjectId, "project_id"),
            (Grouping::Workspace, "workspace"),
        ] {
            assert_eq!(serde_json::to_value(grouping).unwrap(), json!(name));
            assert_eq!(
                serde_json::from_value::<Grouping>(json!(name)).unwrap(),
                grouping
            );
        }
        assert!(serde_json::from_value::<Grouping>(json!("future_dimension")).is_err());
    }
}
