//! Compact history uses the same cursor as full history, not the live feed's order.

use cortexkit_usage_steps::{StepSource, Verdict};
use serde::{Deserialize, Serialize};

use super::{Bar, CallError, Conn, Op, Refusal, Session, Shared, call_options, out_of_reach};
use crate::wire::steps::{current, refusal};

#[derive(Debug, Serialize)]
pub struct BarsRequest<'a> {
    #[serde(flatten)]
    params: super::Params<'a>,
    view: &'static str,
}

impl<'a> BarsRequest<'a> {
    pub fn new(session: &'a Session, limit: u16, before: Option<i64>) -> Self {
        let mut params = session.params(before);
        params.limit = limit;
        Self {
            params,
            view: "bars",
        }
    }

    pub async fn fetch(&self, conn: &Conn) -> Result<BarPage, Refusal> {
        let bytes = conn
            .call(Op::UsageCacheSteps, self, call_options())
            .await
            .map_err(|error| match error {
                CallError::Module(refusal) => Refusal::of(&refusal.code, &refusal.message),
                other => Refusal::Failed(out_of_reach("astrocyte", &other)),
            })?;
        self.read(&bytes)
    }

    pub fn read(&self, body: &[u8]) -> Result<BarPage, Refusal> {
        let page = BarPage::read(body)?;
        if page.session.harness != self.params.harness
            || page.session.session != self.params.session
        {
            return Err(Refusal::Failed(
                concat!(
                    crate::module_name!(ASTROCYTE),
                    " answered with a different session’s steps."
                )
                .into(),
            ));
        }
        Ok(page)
    }
}

#[derive(Debug)]
pub struct BarPage {
    pub session: Session,
    pub earlier_steps: bool,
    pub undated_steps: u64,
    pub steps: Vec<(i64, Bar)>,
}

impl BarPage {
    pub fn read(body: &[u8]) -> Result<Self, Refusal> {
        let value = super::result_or_bare(body).map_err(super::unreadable)?;
        if let Some((code, message)) = refusal(&value) {
            return Err(Refusal::of(code, message));
        }
        let envelope: Envelope = serde_json::from_value(value).map_err(super::unreadable)?;
        let mut shared = Shared::default();
        let steps = envelope
            .steps
            .into_iter()
            .map(|row| {
                let step = shared.current_step(
                    &envelope.session,
                    current::Mini {
                        harness: row.harness,
                        step_ref: row.step_ref,
                        // History serves stored steps without naming their origin.
                        source: StepSource::File,
                        occurred_at_ms: row.occurred_at_ms,
                        order: u64::try_from(row.cursor).unwrap_or(0),
                        prompt: row.prompt,
                        cache_read: row.cache_read,
                        estimated: row.estimated,
                        verdict: row.verdict,
                        detail: row.detail,
                    },
                );
                (row.cursor, Bar { step })
            })
            .collect();
        Ok(Self {
            session: Session {
                harness: envelope.harness,
                session: envelope.session,
            },
            earlier_steps: envelope.earlier_steps,
            undated_steps: envelope.undated_steps,
            steps,
        })
    }
}

#[derive(Deserialize)]
struct Envelope {
    harness: String,
    session: String,
    earlier_steps: bool,
    undated_steps: u64,
    steps: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    cursor: i64,
    harness: String,
    step_ref: String,
    occurred_at_ms: u64,
    prompt: u64,
    cache_read: Option<u64>,
    #[serde(default)]
    estimated: Vec<String>,
    verdict: Verdict,
    #[serde(flatten)]
    detail: current::Detail,
}
