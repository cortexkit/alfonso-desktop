use super::*;

fn first_panel(page: &Page) -> &Panel {
    &page.tasks[4].panels.as_ref().unwrap()[0]
}

fn first_entry(page: &Page) -> &Entry {
    &page.tasks[5].order.as_ref().unwrap().entries[0]
}

fn cell(page: &Page) -> &Cell {
    &page.models[0].tasks["prefrontal.mason"]
}

/// Where a page reply holds a code, what the log calls that kind, and how
/// the decoded page gives the code back.
type CodeAt = (&'static str, &'static str, fn(&Page) -> &str);

/// A code routing starts to use later is no reason to refuse the page. Each
/// one is kept, so the page can say something general about it, and named in
/// the log.
#[test]
fn an_unknown_code_is_kept_and_logged_by_its_name() {
    let codes: [CodeAt; 18] = [
        ("/catalog/state", "catalog state", |p| {
            p.catalog.state.code()
        }),
        ("/tasks/2/choice/value", "task choice", |p| {
            p.tasks[2].choice.value.code()
        }),
        ("/tasks/2/choice/options/1", "task choice", |p| {
            p.tasks[2].choice.options[1].code()
        }),
        ("/tasks/2/choice/source/from", "source", |p| {
            p.tasks[2].choice.source.from.code()
        }),
        ("/tasks/0/choice/locked", "locked reason", |p| {
            p.tasks[0].choice.locked.as_ref().unwrap().code()
        }),
        ("/tasks/2/below_bar/value", "action below the bar", |p| {
            p.tasks[2].below_bar.as_ref().unwrap().value.code()
        }),
        ("/tasks/2/speed/value", "speed", |p| {
            p.tasks[2].speed.as_ref().unwrap().value.code()
        }),
        ("/tasks/4/panels/0/missing", "empty seat reason", |p| {
            first_panel(p).missing.as_ref().unwrap().code()
        }),
        ("/tasks/5/order/entries/0/state", "order entry state", |p| {
            first_entry(p).state.code()
        }),
        (
            "/tasks/5/order/entries/0/reason",
            "unavailable reason",
            |p| first_entry(p).reason.as_ref().unwrap().code(),
        ),
        ("/plans/0/billing", "billing", |p| p.plans[0].billing.code()),
        ("/plans/0/strategy/value", "sign-in strategy", |p| {
            p.plans[0].strategy.value.code()
        }),
        ("/plans/0/accounts/0/state", "sign-in state", |p| {
            p.plans[0].accounts[0].state.code()
        }),
        (
            "/models/0/tasks/prefrontal.mason/state",
            "model rule",
            |p| cell(p).state.code(),
        ),
        (
            "/models/0/tasks/prefrontal.mason/fixed",
            "unavailable reason",
            |p| cell(p).fixed.as_ref().unwrap().code(),
        ),
        ("/notices/0/code", "notice", |p| p.notices[0].code.code()),
        ("/changes/warnings/0/code", "notice", |p| {
            p.changes.as_ref().unwrap().warnings[0].code.code()
        }),
        ("/changes/unknown/0", "reason for an unknown effect", |p| {
            p.changes.as_ref().unwrap().unknown[0].code()
        }),
    ];
    let mut reply = with(
        &sample(PAGE_CHANGE),
        "/changes/unknown",
        json!(["price_unknown"]),
    );
    reply["notices"] = sample(PAGE)["notices"].clone();
    for (at, (pointer, kind, read)) in codes.into_iter().enumerate() {
        // A name of its own for each place, since each is logged once.
        let code = format!("later_page_{at}");
        let reply = with(&reply, pointer, json!(code));
        let mut decoded = None;
        let lines = crate::log::capture(|| decoded = Some(page(&reply).unwrap()));
        assert_eq!(read(&decoded.unwrap()), code, "{pointer}");
        let [line] = lines.as_slice() else {
            panic!("{pointer}: expected one line for both decodes, got {lines:?}");
        };
        assert!(
            line.ends_with(&format!("routing page: unrecognized {kind}: {code}\n")),
            "{line}"
        );
    }
}

#[test]
fn a_simulations_unknown_codes_are_kept_and_logged() {
    let normal = with(
        &sample(SIMULATE),
        "/candidates/0/quota/reason",
        json!("later_quota"),
    );
    let normal = with(&normal, "/pick/why", json!("later_why"));
    let out = with(
        &sample(SIMULATE_OUT),
        "/refused/code",
        json!("later_no_pick"),
    );
    let lines = crate::log::capture(|| {
        let normal = simulation(&normal).unwrap();
        assert_eq!(
            normal.candidates[0].quota.reason,
            Some(QuotaReason::Unknown("later_quota".into()))
        );
        assert_eq!(normal.pick.unwrap().why, Why::Unknown("later_why".into()));
        assert_eq!(
            simulation(&out).unwrap().refused.unwrap().code,
            NoPick::Unknown("later_no_pick".into())
        );
    });
    assert_eq!(lines.len(), 3, "{lines:?}");
    for code in ["later_quota", "later_why", "later_no_pick"] {
        assert!(lines.iter().any(|line| line.contains(code)), "{code}");
    }
}

/// A value of `paid_keys` this app doesn't know is kept and sent back by
/// name, also among `options`.
#[test]
fn an_unknown_paid_keys_value_is_kept_and_logged() {
    let pages: Value =
        serde_json::from_str(fixture!("route-settings-page-v1.2/page.json")).unwrap();
    let mut reply = pages["built-in"]["reply"]["result"].clone();
    reply["paid_keys"]["value"] = json!("later_paid_keys");
    reply["paid_keys"]["options"][1] = json!("later_paid_keys");
    let mut decoded = None;
    let lines = crate::log::capture(|| decoded = Some(page(&reply).unwrap()));
    let setting = decoded.unwrap().paid_keys.unwrap();
    assert_eq!(setting.value, PaidKey::Unknown("later_paid_keys".into()));
    assert_eq!(setting.value.code(), "later_paid_keys");
    assert_eq!(
        setting.options[1],
        PaidKey::Unknown("later_paid_keys".into())
    );
    assert_eq!(
        serde_json::to_value(&setting.value).unwrap(),
        json!("later_paid_keys")
    );
    let [line] = lines.as_slice() else {
        panic!("expected one line for both decodes, got {lines:?}");
    };
    assert!(
        line.ends_with("routing page: unrecognized paid keys: later_paid_keys\n"),
        "{line}"
    );
}

/// The log never holds a sign-in's label. Words where a code belongs could
/// be one.
#[test]
fn words_in_the_place_of_a_code_are_not_logged() {
    let reply = with(
        &sample(PAGE),
        "/plans/0/accounts/0/state",
        json!("Ana’s work account"),
    );
    let lines = crate::log::capture(|| {
        assert_eq!(
            page(&reply).unwrap().plans[0].accounts[0].state,
            AccountState::Unknown("Ana’s work account".into())
        );
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with("routing page: unrecognized sign-in state, not a code\n"),
        "{lines:?}"
    );
}
