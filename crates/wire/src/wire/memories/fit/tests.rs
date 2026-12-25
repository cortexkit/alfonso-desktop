use std::{fs, path::PathBuf};

use serde_json::Value;
use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, RouteTarget};

use super::*;
use crate::wire::request;

fn sample(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(SAMPLES)
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// The read the sample's request describes, built the way the app builds it.
fn read_for(fixture: &Value) -> Read<Fit> {
    let params = &fixture["request"]["params"];
    let session: Option<SessionRef> = params
        .get("session")
        .map(|session| serde_json::from_value(session.clone()).unwrap());
    fit(
        params["project"].as_str().unwrap(),
        params["budget_tokens"].as_u64().map(|n| n as u32),
        session.as_ref(),
        Paging {
            limit: params["limit"].as_u64().map(|n| n as u32),
            cursor: params["cursor"].as_str().map(str::to_owned),
        },
    )
}

/// Checks the request bytes against the sample and reads its answer.
fn answered(name: &str) -> Result<Reply<Fit>, FitFailure> {
    let fixture = sample(name);
    let read = read_for(&fixture);
    let (target, _, body) = request(read.op(), read.params());
    assert_eq!(read.op().name(), "memories.fit");
    assert!(
        matches!(target, RouteTarget::InternalService { module_id, service_id }
            if module_id == "magic-context" && service_id == "mc-app-read")
    );
    assert_eq!(
        body,
        serde_json::to_vec(&fixture["request"]).unwrap(),
        "{name} request bytes"
    );
    answer(&read, Ok(serde_json::to_vec(&fixture["response"]).unwrap()))
}

fn page(name: &str) -> Fit {
    let reply = answered(name).unwrap();
    assert_eq!(reply.as_of_ms, 1_700_000_000_000);
    reply.data
}

fn states(fit: &Fit) -> Vec<(u64, State)> {
    fit.candidates
        .iter()
        .map(|row| (row.id, row.state.clone()))
        .collect()
}

#[test]
fn the_project_limit_skips_a_large_row_and_lets_a_smaller_one_in() {
    let fit = page("memories-fit-project-limit");
    assert_eq!(
        fit.limit,
        Limit {
            tokens: 500,
            source: LimitSource::Setting
        }
    );
    assert_eq!(fit.tokenizer.kind, TokenizerKind::Exact);
    assert_eq!(fit.mural, Mural::Drawn);
    assert_eq!(fit.memory, Switch::On);
    assert_eq!(
        fit.current
            .clone()
            .flatten()
            .and_then(|now| now.chosen_at()),
        Some(1_699_999_999_999)
    );
    assert_eq!(
        states(&fit),
        [
            (4, State::Shown),
            (1, State::LeftOut),
            (2, State::OnMural),
            (3, State::Shown),
            (7, State::Shown),
            (8, State::Shown),
        ]
    );
    assert_eq!(fit.candidates[1].importance, Some(Some(100)));
    assert_eq!(fit.candidates[4].level, Level::Workspace);
    assert_eq!(fit.candidates[5].level, Level::Global);
    assert_eq!(
        fit.counts,
        Counts {
            shown: Some(4),
            left_out: Some(1),
            on_mural: Some(1),
            hidden: Some(2),
        }
    );
    assert_eq!(fit.pool.total_tokens, 4_500);
    assert_eq!(fit.pool.profile_fixed_tokens, 4_000);
    assert_eq!(fit.pool.updates_allowance_tokens, 1_125);
    assert_eq!(fit.used_tokens.total, 122);
    assert_eq!(fit.next, None);
}

#[test]
fn an_override_lets_the_left_out_row_in_as_words() {
    let fit = page("memories-fit-override");
    assert_eq!(fit.limit.source, LimitSource::Override);
    assert_eq!(fit.limit.tokens, 20_000);
    assert_eq!(fit.candidates[1].state, State::Shown);
    assert_eq!(fit.candidates[2].state, State::OnMural);
    assert_eq!(fit.counts.shown, Some(5));
    assert_eq!(fit.counts.left_out, Some(0));
}

#[test]
fn without_a_session_sizes_are_estimates_and_the_picture_has_no_model() {
    let fit = page("memories-fit-estimate");
    assert_eq!(fit.session, None);
    assert_eq!(fit.tokenizer.kind, TokenizerKind::Estimate);
    assert_eq!(fit.tokenizer.model, None);
    assert_eq!(fit.mural, Mural::ModelUnknown);
    // No session: Magic Context sends `current` as null, a present member.
    assert_eq!(fit.current, Some(None));
}

#[test]
fn a_model_without_images_puts_nothing_on_the_picture() {
    let fit = page("memories-fit-model-without-images");
    assert_eq!(fit.mural, Mural::ModelWithoutImages);
    assert!(fit.candidates.iter().all(|row| row.state != State::OnMural));
    assert_eq!(fit.counts.on_mural, Some(0));
}

#[test]
fn an_empty_project_and_memory_off_have_no_candidates() {
    let empty = page("memories-fit-empty");
    assert!(empty.candidates.is_empty());
    assert_eq!(empty.limit.source, LimitSource::SettingWithoutProjectFolder);
    assert_eq!(empty.memory, Switch::On);
    let off = page("memories-fit-memory-off");
    assert!(off.candidates.is_empty());
    assert_eq!(off.memory, Switch::Off);
    assert_eq!(off.mural, Mural::Off);
}

#[test]
fn the_second_page_repeats_the_header_and_ends_the_list() {
    let first = page("memories-fit-page-1");
    let second = page("memories-fit-page-2");
    assert_eq!(first.candidates.len(), 3);
    assert!(first.next.is_some());
    assert_eq!(second.next, None);
    assert_eq!(first.counts, second.counts);
    assert_eq!(first.limit, second.limit);
    let ids: Vec<_> = first
        .candidates
        .iter()
        .chain(&second.candidates)
        .map(|row| row.id)
        .collect();
    assert_eq!(ids, [4, 1, 2, 3, 7, 8]);
}

#[test]
fn refusals_read_as_what_the_screen_does_about_them() {
    assert_eq!(
        answered("memories-fit-not-ready").unwrap_err(),
        FitFailure::NotReady {
            retry_after_ms: 2_000
        }
    );
    assert_eq!(
        answered("memories-fit-stale-cursor").unwrap_err(),
        FitFailure::StaleCursor
    );
    assert!(matches!(
        answered("memories-fit-unknown-project").unwrap_err(),
        FitFailure::UnknownProject { message } if message.starts_with("No session of this project")
    ));
    assert!(matches!(
        answered("memories-fit-invalid-budget").unwrap_err(),
        FitFailure::InvalidBudget { .. }
    ));
    for name in [
        "memories-fit-foreign-session",
        "memories-fit-worker-session",
    ] {
        assert!(
            matches!(
                answered(name).unwrap_err(),
                FitFailure::InvalidSession { .. }
            ),
            "{name}"
        );
    }
}

/// A live refusal can come as the module's error frame rather than a body;
/// its detail still carries the wait.
#[test]
fn a_not_ready_error_frame_keeps_its_wait() {
    let read = fit("pj-sample", None, None, Paging::default());
    let mut body = ErrorBody::new("transient", "The memory selection is not ready yet.");
    body.detail = Some(serde_json::json!({"class": "transient", "retry_after_ms": 750}));
    assert_eq!(
        answer(&read, Err(CallError::Module(body))).unwrap_err(),
        FitFailure::NotReady {
            retry_after_ms: 750
        }
    );
}

/// Live pages come wrapped in `result`, as every `mc-app-read` reply does;
/// the samples record that shape, and a bare body is not read.
#[test]
fn a_bare_page_is_not_read() {
    let fixture = sample("memories-fit-project-limit");
    let read = read_for(&fixture);
    let bare = serde_json::to_vec(&fixture["response"]["result"]).unwrap();
    assert!(matches!(
        answer(&read, Ok(bare)).unwrap_err(),
        FitFailure::Other(Failure::Unreadable(_))
    ));
}

/// An unreadable row is left out and its neighbours stay; a missing
/// importance is unknown, apart from a null (unscored) one; and a state this
/// app doesn't know is kept as it came.
#[test]
fn rows_are_read_one_by_one_and_absent_is_not_null() {
    let mut fixture = sample("memories-fit-project-limit");
    let rows = fixture["response"]["result"]["candidates"]
        .as_array_mut()
        .unwrap();
    rows[0]["tokens"] = "many".into();
    rows[1].as_object_mut().unwrap().remove("importance");
    rows[2]["importance"] = Value::Null;
    rows[3]["state"] = "pinned_elsewhere".into();
    let read = read_for(&fixture);
    let fit = answer(&read, Ok(serde_json::to_vec(&fixture["response"]).unwrap()))
        .unwrap()
        .data;
    let ids: Vec<_> = fit.candidates.iter().map(|row| row.id).collect();
    assert_eq!(ids, [1, 2, 3, 7, 8]);
    assert_eq!(fit.candidates[0].importance, None);
    assert_eq!(fit.candidates[1].importance, Some(None));
    assert_eq!(
        fit.candidates[2].state,
        State::Other("pinned_elsewhere".into())
    );
}

/// Every candidate carries its words as `text`, so a row needs no
/// `memories.get`; a row without them reads as unknown, and the screen falls
/// back to reading it.
#[test]
fn a_candidate_carries_its_words() {
    let mut fixture = sample("memories-fit-project-limit");
    let rows = fixture["response"]["result"]["candidates"]
        .as_array_mut()
        .unwrap();
    let first = rows[0]["text"].as_str().unwrap().to_owned();
    rows[1].as_object_mut().unwrap().remove("text");
    let read = read_for(&fixture);
    let fit = answer(&read, Ok(serde_json::to_vec(&fixture["response"]).unwrap()))
        .unwrap()
        .data;
    assert_eq!(fit.candidates[0].text.as_deref(), Some(first.as_str()));
    assert_eq!(fit.candidates[1].text, None);
    assert!(fit.candidates[2..].iter().all(|row| row.text.is_some()));
}
