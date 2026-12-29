use std::time::{Duration, Instant};

use alfonso_wire::gate::{DWELL, EXPIRY, Gate, ModelPick, ModelPickAnswer, Press};
use alfonso_wire::wire::{
    head_model::Selection,
    model_change::{Moment, Target},
};

fn pick(
    scope: &str,
    target: Target<'_>,
    provider: &str,
    model: &str,
    effort: &str,
    speed: &str,
) -> ModelPick {
    ModelPick::new(
        scope.into(),
        target,
        Selection {
            provider: provider.into(),
            model: model.into(),
            variant: Some(effort.into()),
            service_tier: Some(speed.into()),
        },
    )
}

fn selected() -> ModelPick {
    pick(
        "studio-link",
        Target::Fonso("one"),
        "vendor",
        "model",
        "high",
        "fast",
    )
}

fn settled() -> (Gate, Instant) {
    let mut gate = Gate::default();
    let now = Instant::now();
    gate.set_active(1, true, now);
    (gate, now + DWELL)
}

#[test]
fn model_pick_gate_spends_only_the_four_no_decision_outcomes() {
    for (answer, moment) in [
        (ModelPickAnswer::AtRest, Moment::Unspecified),
        (ModelPickAnswer::CostsNotOffered, Moment::Unspecified),
        (ModelPickAnswer::TurnEnded, Moment::NextRun),
        (
            ModelPickAnswer::Costs(br#"{"result":{"agent_id":"one","ask":false}}"#),
            Moment::NextRun,
        ),
        (
            ModelPickAnswer::Costs(br#"{"result":{"agent_id":"one","ask":false,"basis":"exact"}}"#),
            Moment::NextStep("exact".into()),
        ),
    ] {
        let (mut gate, now) = settled();
        let pick = selected();
        let token = gate
            .authorize_model_pick(pick.clone(), Press::Direct, now)
            .unwrap();
        assert_eq!(
            gate.consume_model_pick(token, &pick, &moment, answer, now + EXPIRY),
            Ok(pick.operation(&moment))
        );
        assert!(gate.consume(&pick.operation(&moment), now).is_err());
    }
    for body in [
        br#"{"agent_id":"one","ask":true,"basis":"exact"}"#.as_slice(),
        br#"{"agent_id":"one","ask":false,"basis":"stale"}"#,
        br#"{"agent_id":"another","ask":false,"basis":"exact"}"#,
        br#"{"id":"one","ask":false,"basis":"exact"}"#,
        br#"{"agent_id":"one","ask":false,"basis":"exact","model":{"provider":"vendor","model":"different"}}"#,
    ] {
        let (mut gate, now) = settled();
        let pick = selected();
        let token = gate.authorize_model_pick(pick.clone(), Press::Direct, now).unwrap();
        assert!(gate.consume_model_pick(token, &pick, &Moment::NextStep("exact".into()), ModelPickAnswer::Costs(body), now).is_err());
    }
}

#[test]
fn model_pick_gate_keeps_the_computer_chat_namespace_and_each_selection_member() {
    for replacement in [
        pick(
            "other-link",
            Target::Fonso("one"),
            "vendor",
            "model",
            "high",
            "fast",
        ),
        pick(
            "studio-link",
            Target::Fonso("two"),
            "vendor",
            "model",
            "high",
            "fast",
        ),
        pick(
            "studio-link",
            Target::QuickSession("one"),
            "vendor",
            "model",
            "high",
            "fast",
        ),
        pick(
            "studio-link",
            Target::Fonso("one"),
            "other",
            "model",
            "high",
            "fast",
        ),
        pick(
            "studio-link",
            Target::Fonso("one"),
            "vendor",
            "other",
            "high",
            "fast",
        ),
        pick(
            "studio-link",
            Target::Fonso("one"),
            "vendor",
            "model",
            "low",
            "fast",
        ),
        pick(
            "studio-link",
            Target::Fonso("one"),
            "vendor",
            "model",
            "high",
            "standard",
        ),
    ] {
        let (mut gate, now) = settled();
        let token = gate
            .authorize_model_pick(selected(), Press::Direct, now)
            .unwrap();
        assert!(
            gate.consume_model_pick(
                token,
                &replacement,
                &Moment::Unspecified,
                ModelPickAnswer::AtRest,
                now
            )
            .is_err(),
            "{replacement:?}"
        );
    }
}

#[test]
fn model_pick_gate_expires_and_cannot_outlive_a_replaced_or_unsettled_picker() {
    let pick = selected();
    let use_press = |gate: &mut Gate, token, when| {
        gate.consume_model_pick(
            token,
            &pick,
            &Moment::Unspecified,
            ModelPickAnswer::AtRest,
            when,
        )
    };
    for (end, name) in [
        (
            Gate::drop_model_pick as fn(&mut Gate),
            "closed, or opened the decision",
        ),
        (Gate::drop_unused, "workspace hidden"),
        (Gate::unsettle, "window unsettled"),
        (Gate::look_only, "script took over"),
    ] {
        let (mut gate, now) = settled();
        let token = gate
            .authorize_model_pick(pick.clone(), Press::Direct, now)
            .unwrap();
        end(&mut gate);
        assert!(use_press(&mut gate, token, now).is_err(), "{name}");
    }
    let (mut gate, now) = settled();
    let token = gate
        .authorize_model_pick(pick.clone(), Press::Direct, now)
        .unwrap();
    assert!(use_press(&mut gate, token, now + EXPIRY + Duration::from_millis(1)).is_err());

    let wrong = gate
        .authorize_model_pick(pick.clone(), Press::Direct, now)
        .unwrap();
    let (mut another, _) = settled();
    assert!(use_press(&mut another, wrong, now).is_err());
    let replaced = gate
        .authorize_model_pick(pick.clone(), Press::Direct, now)
        .unwrap();
    let newest = gate
        .authorize_model_pick(pick.clone(), Press::Direct, now)
        .unwrap();
    assert!(use_press(&mut gate, replaced, now).is_err());
    assert!(use_press(&mut gate, newest, now).is_ok());

    assert!(
        gate.authorize_model_pick(pick.clone(), Press::Refused, now)
            .is_err()
    );
    assert!(
        gate.authorize_model_pick(pick.clone(), Press::Assistive, now)
            .is_err()
    );
    gate.confirm_assistive(vec![pick.operation(&Moment::Unspecified)], now);
    assert!(
        gate.authorize_model_pick(pick.clone(), Press::Assistive, now)
            .is_ok()
    );
    gate.look_only();
    assert!(gate.authorize_model_pick(pick, Press::Direct, now).is_err());
}
