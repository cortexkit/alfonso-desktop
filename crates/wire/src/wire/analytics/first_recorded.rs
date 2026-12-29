//! The calendar needs a bound, not an all-time report. Even when the
//! selected range fits, the whole ledger can be too large for one reply.

use super::{Computers, Coverage, Failure, Value, json, scoped_result};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    CortexKit,
    Unmanaged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    pub computers: Computers,
    pub origin: Origin,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Date {
    pub request: Request,
    pub at_ms: Option<i64>,
    pub coverage: Option<Coverage<()>>,
}

impl Request {
    pub fn params(self) -> Value {
        let mut params = json!({});
        if self.computers == Computers::All {
            params["computers"] = json!("fleet");
        }
        if self.origin == Origin::Unmanaged {
            params["origin"] = json!("unmanaged");
        }
        params
    }

    pub fn decode(self, bytes: &[u8]) -> Result<Date, Failure> {
        let mut result = scoped_result(bytes)?;
        let object = result
            .as_object_mut()
            .ok_or_else(|| Failure::Unreadable("invalid date reply".into()))?;
        let coverage = Coverage::decode_first_recorded(self.computers, object.remove("computers"))
            .map_err(|_| Failure::Unreadable("invalid date coverage".into()))?;
        // Only omission means no dated calls. A zero or negative time is a date.
        let at_ms = object
            .get("first_recorded_ms")
            .map(|v| {
                v.as_i64()
                    .filter(|&ms| chrono::DateTime::from_timestamp_millis(ms).is_some())
                    .ok_or_else(|| Failure::Unreadable("invalid first recorded date".into()))
            })
            .transpose()?;
        Ok(Date {
            request: self,
            at_ms,
            coverage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Op;

    #[test]
    fn public_reads_preserve_signed_dates_and_excluded_computers() {
        let cases: Value =
            serde_json::from_str(fixture!("first-recorded-v1-pretag/cases.json")).unwrap();
        for (case, computers, origin, at_ms) in [
            (
                "public_undated_only",
                Computers::This,
                Origin::CortexKit,
                None,
            ),
            (
                "public_negative",
                Computers::This,
                Origin::CortexKit,
                Some(-3),
            ),
            ("public_zero", Computers::This, Origin::Unmanaged, Some(0)),
            (
                "fleet_negative",
                Computers::All,
                Origin::CortexKit,
                Some(-7),
            ),
            ("fleet_zero", Computers::All, Origin::Unmanaged, Some(0)),
        ] {
            let request = Request { computers, origin };
            let exchange = &cases[case];
            assert_eq!(exchange["request"]["method"], Op::SpendFirstRecorded.name());
            let mut params = exchange["request"]["params"].clone();
            if params["computers"] == "this" {
                params.as_object_mut().unwrap().remove("computers");
            }
            assert_eq!(request.params(), params);
            let bytes = serde_json::to_vec(&exchange["reply"]).unwrap();
            let date = request.decode(&bytes).unwrap();
            assert_eq!(date.at_ms, at_ms);
            assert_eq!(date.request, request);
            assert_eq!(
                date.coverage.as_ref().map(Coverage::partial),
                (computers == Computers::All).then_some(true)
            );
            if let Some(coverage) = date.coverage {
                assert_eq!(coverage.entries().len(), 8);
                assert_eq!(
                    coverage.entries().iter().filter(|e| e.included()).count(),
                    2
                );
            }
        }
    }

    #[test]
    fn malformed_or_wrong_scope_is_not_an_empty_ledger() {
        let request = Request {
            computers: Computers::This,
            origin: Origin::CortexKit,
        };
        for bytes in [
            r#"{}"#,
            r#"{"result":[]}"#,
            r#"{"result":{"first_recorded_ms":null}}"#,
            r#"{"result":{"first_recorded_ms":"0"}}"#,
            r#"{"result":{"first_recorded_ms":9223372036854775807}}"#,
            r#"{"result":{"computers":[]}}"#,
            r#"{"result":{"first_recorded_ms":0,"first_recorded_ms":1}}"#,
        ] {
            assert!(request.decode(bytes.as_bytes()).is_err(), "{bytes}");
        }
        let all = Request {
            computers: Computers::All,
            ..request
        };
        assert!(
            all.decode(br#"{"result":{"first_recorded_ms":-1}}"#)
                .is_err()
        );
    }
}
