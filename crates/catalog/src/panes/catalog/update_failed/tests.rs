//! The words for each failure code Entorhinal publishes, with and without
//! the module that caused it, and for a code it doesn't publish; and how a
//! failure changes what a computer's row and the Catalog list say.

use serde_json::{Value, json};

use super::*;
use crate::panes::catalog::review::computers::{self, Reading, Ready};
use crate::panes::catalog::{Here, here_fact, row_line};
use crate::wire::cloud_catalog::browse;
use crate::wire::projects::kinds::Installed;
use crate::wire::projects::review::{InstalledList, PackageRef, readiness};

fn error(code: &str, module: Option<&str>) -> PendingError {
    PendingError {
        code: code.into(),
        module_id: module.map(str::to_owned),
    }
}

#[test]
fn each_published_code_reads_as_its_plain_sentence_and_that_it_retries() {
    for (code, words) in [
        (
            "consumer_unavailable",
            "A module that uses these packages didn\u{2019}t answer its check.",
        ),
        ("consumer_refused", "A module refused the new package set."),
        (
            "registry_timeout",
            "The package server didn\u{2019}t answer in time.",
        ),
        (
            "consumer_contract_violation",
            "A module answered its check with a reply this computer couldn\u{2019}t use.",
        ),
        (
            "publisher_trust_required",
            "This computer hasn\u{2019}t approved the publisher of a third-party package yet.",
        ),
        (
            "plan_stale",
            "The package set changed while this computer was preparing it; the next attempt uses the new set.",
        ),
    ] {
        assert_eq!(
            line(&error(code, None)),
            format!("{words} It tries again by itself."),
            "{code}"
        );
    }
}

#[test]
fn a_code_that_names_a_module_says_which_when_the_computer_reports_it() {
    for (code, words) in [
        (
            "consumer_unavailable",
            "Automations, which uses these packages, didn\u{2019}t answer its check. It tries again by itself.",
        ),
        (
            "consumer_refused",
            "Automations refused the new package set. It tries again by itself.",
        ),
        (
            "consumer_contract_violation",
            "Automations answered its check with a reply this computer couldn\u{2019}t use. It tries again by itself.",
        ),
    ] {
        assert_eq!(line(&error(code, Some("basal"))), words, "{code}");
    }
    // A sentence that names no module stays as it is, whatever the
    // computer reports.
    assert_eq!(
        line(&error("registry_timeout", Some("basal"))),
        "The package server didn\u{2019}t answer in time. It tries again by itself."
    );
}

#[test]
fn a_code_with_no_published_meaning_is_never_shown() {
    assert_eq!(
        line(&error("disk_full", None)),
        "The update stopped for a reason this app doesn’t know yet. It tries again by itself."
    );
    assert_eq!(
        line(&error("disk_full", Some("basal"))),
        "The update stopped for a reason this app doesn’t know yet. It tries again by itself."
    );
}

/// The `catalog.installed` answers in the recorded `pending-error.json`, in
/// order: the first while the build fails, the next after a good build.
fn recorded() -> Vec<InstalledList> {
    let records: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1.11/pending-error.json")).unwrap();
    records
        .iter()
        .filter(|record| record["op"] == "catalog.installed")
        .map(|record| readiness(&serde_json::to_vec(&record["reply"]).unwrap()).unwrap())
        .collect()
}

fn flow(version: &str) -> PackageRef {
    PackageRef {
        package: "@cortexkit/flow".into(),
        version: version.into(),
    }
}

#[test]
fn a_version_waiting_on_a_failed_build_couldnt_update_and_one_ready_stays_ready() {
    let lists = recorded();
    let failing = computers::computer(Reading::Rows(&lists[0]), &flow("2.0.0"), &[]).unwrap();
    let why = "Automations, which uses these packages, didn\u{2019}t answer its check. It tries again by itself.";
    assert_eq!(
        (failing.root.words(), failing.root.reason().as_deref()),
        ("Couldn\u{2019}t update", Some(why))
    );
    assert_eq!(
        failing.fleet_reasons(Reading::Rows(&lists[0]), &flow("2.0.0")),
        [why]
    );
    // The failure is about the newer set: the version already active still
    // reads as ready on the same computer.
    let active = computers::computer(Reading::Rows(&lists[0]), &flow("1.0.0"), &[]).unwrap();
    assert_eq!(active.root, Ready::Ready);
    // After a good build `pending_error` is gone: the version waits again, now
    // for the module the computer names.
    let after = computers::computer(Reading::Rows(&lists[1]), &flow("2.0.0"), &[]).unwrap();
    assert_eq!(after.root, Ready::Waiting(vec!["basal".into()]));
    assert_eq!(
        (after.root.words(), after.root.reason().as_deref()),
        ("Not ready yet", Some("Waiting for Automations."))
    );
}

#[test]
fn a_failure_with_no_module_named_still_couldnt_update() {
    let mut list = recorded().remove(0);
    list.pending_error = Some(error("consumer_unavailable", None));
    let root = computers::computer(Reading::Rows(&list), &flow("2.0.0"), &[])
        .unwrap()
        .root;
    assert_eq!(root, Ready::Failed(error("consumer_unavailable", None)));
    assert_eq!(
        root.reason().as_deref(),
        Some(
            "A module that uses these packages didn\u{2019}t answer its check. It tries again by itself."
        )
    );
}

#[test]
fn a_failure_is_said_once_for_a_computer_however_many_versions_wait_on_it() {
    let mut list = recorded().remove(0);
    let mut part = list.rows[1].clone();
    part.name = "@cortexkit/persona".into();
    part.kind = "persona".into();
    list.rows.push(part);
    let persona = PackageRef {
        package: "@cortexkit/persona".into(),
        version: "2.0.0".into(),
    };
    let report = computers::computer(
        Reading::Rows(&list),
        &flow("2.0.0"),
        std::slice::from_ref(&persona),
    )
    .unwrap();
    let why = report.root.reason().unwrap();
    assert_eq!(report.fleet_status().words(), "Couldn\u{2019}t update");
    assert_eq!(
        report.fleet_reasons(Reading::Rows(&list), &flow("2.0.0")),
        [why]
    );
    // With the root ready, a part waiting on the failed build says why.
    let ready = computers::computer(
        Reading::Rows(&list),
        &flow("1.0.0"),
        std::slice::from_ref(&persona),
    )
    .unwrap();
    assert_eq!(ready.fleet_status(), &Ready::Ready);
    assert_eq!(
        ready.fleet_reasons(Reading::Rows(&list), &flow("1.0.0")),
        [report.root.reason().unwrap()]
    );
}

#[test]
fn the_catalog_list_says_couldnt_update_only_for_a_version_still_waiting() {
    let all: Value = serde_json::from_str(fixture!("catalog-browse-v1/browse.json")).unwrap();
    let package = browse::decode(all["complete"]["body"].as_str().unwrap().as_bytes())
        .unwrap()
        .packages
        .into_iter()
        .find(|package| package.name == "@cortexkit/skill-sample")
        .unwrap();
    let row = |here: &str, marked: bool| -> Installed {
        let mut row = json!({
            "kind": "skill", "name": package.name, "version": "2.0.0",
            "pinned": true, "selected": true, "here": here,
            "publisher": {"scope": "@cortexkit"},
            "used_by": {"agents": [], "computer": [], "projects": []},
        });
        if marked {
            row["approval_here"] = json!("needed");
        }
        serde_json::from_value(row).unwrap()
    };
    let failure = error("registry_timeout", None);
    let waiting = row("waiting", false);
    let failing = Here::Installed(&waiting).failing(Some(&failure));
    assert_eq!(failing, Here::Failing(&waiting, &failure));
    assert_eq!(
        row_line(&package, failing),
        "Skill \u{b7} Couldn\u{2019}t update"
    );
    assert_eq!(
        here_fact(failing).as_deref(),
        Some(
            "Couldn\u{2019}t update. The package server didn\u{2019}t answer in time. It tries again by itself."
        )
    );
    // Without a failure, ready, or still to approve here: as before.
    assert_eq!(
        Here::Installed(&waiting).failing(None),
        Here::Installed(&waiting)
    );
    let active = row("active", false);
    assert_eq!(
        Here::Installed(&active).failing(Some(&failure)),
        Here::Installed(&active)
    );
    let marked = row("waiting", true);
    assert_eq!(
        Here::Installed(&marked).failing(Some(&failure)),
        Here::Installed(&marked)
    );
}
