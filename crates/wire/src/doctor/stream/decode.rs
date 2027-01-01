use serde::de::{DeserializeOwned, Error};

use super::*;
use crate::doctor::check::{Advice, Finding, FixOffer, GroupEvent, GroupOutcome, Phase};
use crate::doctor::fix::FixStep;
use crate::doctor::{nullable_object, objects};

const SCHEMA: &str = "ck.doctor.event/v1";

/// `mode` is the invocation the caller started. It disambiguates fields on
/// events that share a type, such as the two kinds of `end`.
pub fn decode_line(mode: Mode, bytes: &[u8]) -> Line {
    envelope(SCHEMA, bytes, |kind, fields, unreadable| {
        decode_event(mode, kind, fields, unreadable)
    })
}

/// Reads the envelope every `ck` JSON-lines stream shares: one object per
/// line with `schema`, `seq` and `type`. `body` decodes the rest of the
/// object by its type, and may name fields it could not read without
/// refusing the whole line.
pub(crate) fn envelope<E>(
    schema: &'static str,
    bytes: &[u8],
    body: impl FnOnce(String, Fields, &mut Vec<&'static str>) -> serde_json::Result<E>,
) -> Line<E> {
    let fields: Map<String, Value> =
        serde_json::from_slice(bytes).map_err(|error| UnreadableLine {
            seq: None,
            reason: error.to_string(),
        })?;
    let seq = fields.get("seq").and_then(Value::as_u64);
    let decoded = (|| {
        let mut fields = Fields(fields);
        if fields.take::<String>("schema")? != schema {
            return Err(invalid(format!("not {schema}")));
        }
        let seq = fields.take("seq")?;
        let kind: String = fields.take("type")?;
        let mut unreadable_fields = Vec::new();
        let event = body(kind, fields, &mut unreadable_fields)?;
        Ok(EventLine {
            seq,
            event,
            unreadable_fields,
            can_stop: None,
        })
    })();
    decoded.map_err(|error: serde_json::Error| UnreadableLine {
        seq,
        reason: error.to_string(),
    })
}

fn decode_event(
    mode: Mode,
    kind: String,
    mut fields: Fields,
    unreadable_fields: &mut Vec<&'static str>,
) -> serde_json::Result<Event> {
    let event = match kind.as_str() {
        "start" => Event::Start(start(fields)?),
        "end" => Event::End(end(mode, fields)?),
        "error" => Event::Error(fields.decode()?),
        "group_start" | "finding" | "summary" | "group_end" => {
            let command_id = if mode == Mode::Agent {
                fields.take("command_id")?
            } else {
                None
            };
            let line = Box::new(group(mode, &kind, fields, unreadable_fields)?);
            if mode == Mode::Agent {
                Event::Agent(AgentEvent::CheckAfter { command_id, line })
            } else {
                Event::Group(line)
            }
        }
        "plan" | "fix_skipped" | "fix_started" | "fix_progress" | "fix_result" => {
            fix(mode, &kind, fields, unreadable_fields)?
        }
        "confirm_wait" | "confirm_result" if mode == Mode::Issue => {
            Event::IssueConfirmation(confirm(&kind, &mut fields)?)
        }
        "confirm_wait" | "confirm_result" => fix(mode, &kind, fields, unreadable_fields)?,
        "issue_result" => Event::IssueResult(fields.decode()?),
        "setup_needed" => Event::Agent(AgentEvent::SetupNeeded {
            download_bytes: fields.take("download_bytes")?,
        }),
        "setup_progress" => Event::Agent(AgentEvent::SetupProgress {
            done_bytes: fields.take("done_bytes")?,
            total_bytes: fields.take("total_bytes")?,
        }),
        "setup_done" => Event::Agent(AgentEvent::SetupDone),
        "signin_needed" => Event::Agent(AgentEvent::SigninNeeded(fields.decode()?)),
        "signin_done" => Event::Agent(AgentEvent::SigninDone {
            provider: fields.take("provider")?,
        }),
        "signin_failed" => Event::Agent(AgentEvent::SigninFailed {
            sentence: fields.take("sentence")?,
        }),
        "consent_needed" => Event::Agent(AgentEvent::ConsentNeeded(fields.decode()?)),
        "ready" => Event::Agent(AgentEvent::Ready),
        "reply_delta" => Event::Agent(AgentEvent::ReplyDelta {
            answer_id: fields.take("answer_id")?,
            text: fields.take("text")?,
        }),
        "reply_end" => Event::Agent(AgentEvent::ReplyEnd {
            answer_id: fields.take("answer_id")?,
        }),
        "command_start" => Event::Agent(AgentEvent::CommandStart {
            answer_id: fields.take("answer_id")?,
            id: fields.take("id")?,
            command: fields.take("command")?,
            is_fix: fields.take("is_fix")?,
        }),
        "command_end" => Event::Agent(AgentEvent::CommandEnd {
            id: fields.take("id")?,
            exit_code: fields.take("exit_code")?,
        }),
        "idle" => Event::Agent(AgentEvent::Idle {
            answer_id: fields.take("answer_id")?,
        }),
        _ => Event::Unknown {
            kind,
            fields: fields.0,
        },
    };
    Ok(event)
}

fn start(mut fields: Fields) -> serde_json::Result<Start> {
    #[derive(Deserialize)]
    struct WithFrom {
        #[serde(deserialize_with = "nullable_object")]
        from: Option<FromModule>,
    }

    let mode: Option<String> = fields.take("mode")?;
    let result = match mode.as_deref() {
        Some("check") if fields.has_any(&["run_id", "started_ms", "computer", "groups"]) => {
            Start::Check(fields.decode()?)
        }
        // Before a run exists, a refusal has no metadata or group headings.
        Some("check") | None => Start::Refusal {
            mode: mode.as_ref().map(|_| Mode::Check),
            from: if fields.has_any(&["from"]) {
                fields.decode::<WithFrom>()?.from
            } else {
                None
            },
        },
        Some("agent") if fields.has_any(&["from"]) => Start::Agent {
            from: fields.decode::<WithFrom>()?.from,
        },
        Some("agent") => Start::Refusal {
            mode: Some(Mode::Agent),
            from: None,
        },
        Some("fix") => Start::Fix,
        Some("issue") => Start::Issue,
        Some(name) => Start::Other(name.to_owned()),
    };
    Ok(result)
}

fn end(mode: Mode, mut fields: Fields) -> serde_json::Result<EndEvent> {
    let exit_code = fields.take("exit_code")?;
    let check =
        if mode == Mode::Check && (exit_code != 2 || fields.has_any(&["counts", "ok", "from"])) {
            Some(fields.decode()?)
        } else {
            None
        };
    Ok(EndEvent { exit_code, check })
}

fn group(
    mode: Mode,
    kind: &str,
    mut fields: Fields,
    unreadable: &mut Vec<&'static str>,
) -> serde_json::Result<GroupLine> {
    let group = fields.take("group")?;
    let phase = match mode {
        Mode::Agent | Mode::Fix => match fields.take::<String>("phase")? {
            value if value == "after" => Phase::After,
            _ if mode == Mode::Agent => return Err(invalid("nested check needs phase: after")),
            value => Phase::Other(value),
        },
        _ => Phase::Check,
    };
    let event = match kind {
        "group_start" => GroupEvent::Start,
        "finding" => GroupEvent::Finding(Box::new(finding(
            Fields(fields.take("finding")?),
            unreadable,
        )?)),
        "summary" => GroupEvent::Summary {
            sentence: fields.take("sentence")?,
        },
        _ => {
            let outcome: GroupOutcome = fields.take("outcome")?;
            let sentence = match outcome {
                GroupOutcome::Checked | GroupOutcome::Other(_) => fields.optional("sentence")?,
                _ => Some(fields.take("sentence")?),
            };
            GroupEvent::End { outcome, sentence }
        }
    };
    Ok(GroupLine {
        group,
        phase,
        event,
    })
}

fn finding(mut fields: Fields, unreadable: &mut Vec<&'static str>) -> serde_json::Result<Finding> {
    #[derive(Deserialize)]
    struct WithNext {
        #[serde(deserialize_with = "objects")]
        next: Vec<Advice>,
    }
    #[derive(Deserialize)]
    struct WithFix {
        #[serde(deserialize_with = "nullable_object")]
        fix: Option<FixOffer>,
    }

    let key = fields.take("key")?;
    let sentence = fields.take("sentence")?;
    let severity = fields.take("severity")?;
    let section = fields.take("section")?;
    let id = degraded(fields.take("id"), "finding.id", unreadable);
    let owner = degraded(fields.take("owner"), "finding.owner", unreadable);
    let explains_from = degraded(
        fields.take("explains_from"),
        "finding.explains_from",
        unreadable,
    );
    let next = degraded(
        fields
            .decode_member::<WithNext>("next")
            .map(|value| value.next),
        "finding.next",
        unreadable,
    );
    let before_advice = unreadable.len();
    let detail = degraded(
        fields.optional::<String>("detail").and_then(|detail| {
            if detail
                .as_ref()
                .is_some_and(|text| text.chars().count() > 1_000)
            {
                return Err(invalid("detail has more than 1,000 characters"));
            }
            Ok(detail)
        }),
        "finding.detail",
        unreadable,
    )
    .flatten();
    let mut commands = degraded(
        fields
            .optional::<Vec<String>>("commands")
            .and_then(|commands| {
                if commands
                    .as_ref()
                    .is_some_and(|steps| !(1..=4).contains(&steps.len()))
                {
                    return Err(invalid("commands needs one to four strings"));
                }
                Ok(commands)
            }),
        "finding.commands",
        unreadable,
    )
    .flatten();
    if unreadable.len() != before_advice {
        crate::log_line!(
            "doctor: omitted unreadable finding members: {:?}",
            &unreadable[before_advice..]
        );
    }
    // Keep the labelled advice when a command was sent in both places.
    if let (Some(commands), Some(next)) = (&mut commands, &next) {
        commands.retain(|step| !next.iter().any(|advice| advice.command == *step));
    }
    let fix = fields.decode_member::<WithFix>("fix").and_then(|value| {
        if value.fix.as_ref().is_some_and(|fix| !fix.is_complete()) {
            Err(invalid("fix needs a SHA-256 digest and steps"))
        } else {
            Ok(value.fix)
        }
    });
    let unreadable_fix = fix.is_err();
    let fix = degraded(fix, "finding.fix", unreadable).flatten();
    // The contract does not specify evidence's nested schema. Preserve it as
    // JSON so module-specific details are not mistaken for required fields.
    let evidence = fields.0.shift_remove("evidence").filter(|value| {
        const MAX_EVIDENCE_BYTES: usize = 64 * 1024;
        let fits =
            crate::doctor::inputs::encoded_len(value).is_ok_and(|len| len <= MAX_EVIDENCE_BYTES);
        if !fits {
            unreadable.push("finding.evidence");
        }
        fits
    });
    Ok(Finding {
        key,
        id,
        owner,
        section,
        severity,
        sentence,
        detail,
        commands,
        next,
        fix,
        explains_from,
        evidence,
        unreadable_fix,
    })
}

fn degraded<T>(
    result: serde_json::Result<T>,
    name: &'static str,
    unreadable: &mut Vec<&'static str>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(_) => {
            unreadable.push(name);
            None
        }
    }
}

fn fix(
    mode: Mode,
    kind: &str,
    mut fields: Fields,
    unreadable: &mut Vec<&'static str>,
) -> serde_json::Result<Event> {
    #[derive(Deserialize)]
    struct WithPlan {
        #[serde(deserialize_with = "objects")]
        fixes: Vec<crate::doctor::fix::PlanEntry>,
    }

    let command_id = if mode == Mode::Agent {
        fields.take("command_id")?
    } else {
        None
    };
    let event = match kind {
        "plan" => FixEvent::Plan {
            fixes: fields.decode::<WithPlan>()?.fixes,
        },
        "fix_skipped" => FixEvent::Skipped {
            key: fields.take("key")?,
            reason: fields.take("reason")?,
            sentence: fields.take("sentence")?,
        },
        "fix_started" => FixEvent::Started {
            key: fields.take("key")?,
        },
        "fix_progress" => FixEvent::Progress {
            key: fields.take("key")?,
            step: FixStep {
                sentence: repair_sentence(fields.take("sentence")?, 200)?,
                count: if fields.has_any(&["done", "of"]) {
                    let done = fields.take::<u64>("done")?;
                    let of = fields.take::<u64>("of")?;
                    if done > of {
                        return Err(invalid("done exceeds of"));
                    }
                    Some((done, of))
                } else {
                    None
                },
            },
        },
        "fix_result" => FixEvent::Result {
            key: fields.take("key")?,
            outcome: fields.take("outcome")?,
            sentence: fields.take("sentence")?,
            part_sentence: degraded(
                fields
                    .optional("part_sentence")
                    .and_then(|text| text.map(|text| repair_sentence(text, 600)).transpose()),
                "part_sentence",
                unreadable,
            )
            .flatten(),
        },
        _ => FixEvent::Confirmation(confirm(kind, &mut fields)?),
    };
    Ok(Event::Fix { command_id, event })
}

fn repair_sentence(text: String, max: usize) -> serde_json::Result<String> {
    if text.chars().count() > max || text.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        return Err(invalid(format!(
            "expected one line of up to {max} characters"
        )));
    }
    Ok(text)
}

fn confirm(kind: &str, fields: &mut Fields) -> serde_json::Result<ConfirmationEvent> {
    Ok(if kind == "confirm_wait" {
        ConfirmationEvent::Wait {
            prompt: fields.take("prompt")?,
        }
    } else {
        ConfirmationEvent::Result {
            outcome: fields.take("outcome")?,
        }
    })
}

/// The fields of one line still to be read. Each field is taken once.
pub(crate) struct Fields(pub(crate) Map<String, Value>);

impl Fields {
    pub(crate) fn take<T: DeserializeOwned>(
        &mut self,
        field: &'static str,
    ) -> serde_json::Result<T> {
        let value = self
            .0
            .shift_remove(field)
            .ok_or_else(|| serde_json::Error::missing_field(field))?;
        serde_json::from_value(value).map_err(|error| invalid(format!("{field}: {error}")))
    }

    pub(crate) fn optional<T: DeserializeOwned>(
        &mut self,
        field: &'static str,
    ) -> serde_json::Result<Option<T>> {
        self.0
            .shift_remove(field)
            .map(serde_json::from_value)
            .transpose()
            .map(Option::flatten)
    }

    pub(crate) fn has_any(&self, fields: &[&str]) -> bool {
        fields.iter().any(|field| self.0.contains_key(*field))
    }

    pub(crate) fn decode<T: DeserializeOwned>(self) -> serde_json::Result<T> {
        serde_json::from_value(Value::Object(self.0))
    }

    fn decode_member<T: DeserializeOwned>(&mut self, field: &'static str) -> serde_json::Result<T> {
        let value = self
            .0
            .shift_remove(field)
            .ok_or_else(|| serde_json::Error::missing_field(field))?;
        Fields(Map::from_iter([(field.to_owned(), value)])).decode()
    }
}

fn invalid(message: impl std::fmt::Display) -> serde_json::Error {
    serde_json::Error::custom(message)
}
