//! Which plans do exactly what a press asked for. What Settings' own check
//! makes of a plan is tested beside it, in `review/admission_tests.rs`.

use super::*;
use crate::panes::settings::review::test_plans::{Synthetic, row};

const DIGEST: &str = "sha256:planned";

fn plan(rows: &[Value]) -> PlanView {
    Synthetic::for_key(&key()).fields(json!(rows)).plan(DIGEST)
}

impl Settings {
    fn admits(&self, press: &Press, plan: &PlanView) -> bool {
        press.admits(plan, &LevelReview::default(), &self.state, &self.reads)
    }

    fn verdict(&self, press: &Press, plan: &PlanView) -> Verdict {
        press.verdict(plan, &LevelReview::default(), &self.state, &self.reads)
    }
}

/// The rows of a plan for the sample's draft, over the settings built here.
fn sample_rows() -> [Value; 2] {
    [scale_row(), terra_row(None)]
}

fn scale_row() -> Value {
    let new = (Some(json!(2189)), "user");
    row("striatum", None, SCALE, (None, "default"), new)
}

fn terra_row(project: Option<&str>) -> Value {
    let old = (Some(json!(["example.untitled"])), "user");
    let new = (Some(json!(["prefrontal.mason"])), "user");
    row("striatum", project, TERRA, old, new)
}

fn pressed() -> (Settings, Press) {
    let settings = Settings::read();
    let press = settings.press(&page(&sample(PAGE_CHANGE)));
    (settings, press)
}

#[test]
fn a_plan_with_exactly_the_rows_of_the_edits_passes() {
    let (settings, press) = pressed();
    let [scale, terra] = sample_rows();
    assert!(settings.admits(&press, &plan(&[scale.clone(), terra.clone()])));
    // A registered project that reads these settings may show the change too.
    let project = plan(&[scale, terra, terra_row(Some("A"))]);
    assert!(settings.admits(&press, &project));
}

#[test]
fn a_plan_with_an_extra_a_missing_a_doubled_or_a_changed_row_fails() {
    let (settings, press) = pressed();
    let [scale, terra] = sample_rows();
    let changed = |member: &str, value: Value| {
        let mut changed = scale.clone();
        *changed.pointer_mut(member).unwrap() = value;
        vec![changed, terra.clone()]
    };
    let extra = row(
        "striatum",
        None,
        STRATEGY,
        (Some(json!("hybrid")), "user"),
        (Some(json!("sticky")), "user"),
    );
    for (why, rows) in [
        ("an extra row", vec![scale.clone(), terra.clone(), extra]),
        (
            "a doubled row",
            vec![scale.clone(), terra.clone(), terra.clone()],
        ),
        ("no row for the scale", vec![terra.clone()]),
        ("no row for the model", vec![scale.clone()]),
        ("no row at all", vec![]),
        ("another new value", changed("/new/value", json!(2190))),
        ("another old value", changed("/old/value", json!(2000))),
        ("not from user", changed("/new_source", json!("default"))),
        ("another module", changed("/module_id", json!("daemon"))),
        (
            "a project nobody registered",
            vec![scale.clone(), terra.clone(), terra_row(Some("Z"))],
        ),
    ] {
        assert!(!settings.admits(&press, &plan(&rows)), "{why}");
    }
}

#[test]
fn a_plan_that_is_refused_or_writes_another_file_fails() {
    let (settings, press) = pressed();
    let rows = json!(sample_rows());
    let mut refused = plan(&sample_rows());
    refused.refusals.push(crate::wire::settings::Refusal {
        module_id: "striatum".into(),
        path: SCALE.into(),
        code: "value_invalid".into(),
        message: "too high".into(),
    });
    assert_eq!(settings.verdict(&press, &refused), Verdict::Refused);
    assert!(!settings.admits(&press, &refused));
    let elsewhere = Synthetic::everywhere().fields(rows).plan(DIGEST);
    assert!(!settings.admits(&press, &elsewhere));
}

#[test]
fn one_edit_may_give_several_rows_and_a_removal_may_reveal_a_default() {
    let settings = Settings::read();
    let model = "/models/openai~1gpt-6.1-terra";
    let press = settings.press(&drafted(json!([
        set(
            model,
            json!({"not_for": ["prefrontal.mason"], "pin_only": true})
        ),
        remove(STRATEGY),
    ])));
    let pin_only = row(
        "striatum",
        None,
        &format!("{model}/pin_only"),
        (None, "default"),
        (Some(json!(true)), "user"),
    );
    let strategy = row(
        "striatum",
        None,
        STRATEGY,
        (Some(json!("hybrid")), "user"),
        (Some(json!("sticky")), "default"),
    );
    let all = [terra_row(None), pin_only, strategy];
    assert!(settings.admits(&press, &plan(&all)));
    assert!(!settings.admits(&press, &plan(&all[1..])));
}

/// The scale stands at the value the draft sets, so the plan has nothing to
/// show for that edit. Settings' own check takes such a plan; this page
/// doesn't, since it told the person that the scale changes.
#[test]
fn a_plan_without_a_row_for_one_of_the_edits_fails() {
    let mut settings = Settings::unread();
    let mut same = own();
    same["quality_at_100"] = json!(2189);
    settings.read_again(GENERATION, same, |shown| {
        shown.sources.insert(SCALE.into(), "user".into());
    });
    let press = settings.press(&page(&sample(PAGE_CHANGE)));
    let plan = plan(&[terra_row(None)]);
    assert_eq!(settings.verdict(&press, &plan), Verdict::Admitted);
    assert!(!settings.admits(&press, &plan));
}

#[test]
fn a_plan_is_checked_against_the_settings_as_they_stood_at_the_press() {
    let (mut settings, press) = pressed();
    let plan = plan(&sample_rows());

    let again = |settings: &mut Settings| {
        settings
            .reads
            .begin(key(), None, &test_data::registry(), 1)
            .unwrap()
    };
    again(&mut settings);
    assert_eq!(settings.verdict(&press, &plan), Verdict::Pending);
    assert!(!settings.admits(&press, &plan), "waiting for a read");
    settings.read_again(GENERATION, own(), |_| {});
    assert!(settings.admits(&press, &plan), "the same settings again");

    // The same generation, but the model's list is another one now.
    let mut moved = own();
    moved["models"]["openai/gpt-6.1-terra"]["not_for"] = json!(["prefrontal.sidekick"]);
    settings.read_again(GENERATION, moved, |_| {});
    assert_eq!(settings.verdict(&press, &plan), Verdict::Changed);
    assert!(!settings.admits(&press, &plan));
}

/// Subconscious gives equal plans one digest, so a plan that Settings
/// already shows for approval must never be applied from here.
#[test]
fn a_plan_that_waits_for_its_own_review_fails() {
    let (mut settings, press) = pressed();
    let plan = plan(&sample_rows());
    settings.watch("served", Some(DIGEST));
    assert!(!settings.admits(&press, &plan));
    settings.watch("served", Some("sha256:another"));
    assert!(settings.admits(&press, &plan));
}
