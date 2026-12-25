//! Full installer exchanges. Desktop and the phone use the same request
//! bodies. Building one here checks the wire format, not whether the review
//! on screen offers Install or Update.

use super::plugin_fixture_reads::example;
use super::*;

macro_rules! plugin {
    ($name:literal) => {
        (
            concat!("plugin-", $name),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/catalog-review-v2/plugin-",
                $name,
                ".json"
            )),
        )
    };
}

fn replay((name, text): (&'static str, &str)) -> Review {
    let key = format!("phone-{name}");
    let prepare_case = format!("{key}-prepare");
    let apply_case = format!("{key}-apply");
    let status_case = format!("{key}-status");
    let card_case = format!("{key}-plexus-card-status");
    let install = name.starts_with("plugin-install-");
    let mut cases = vec![
        (prepare_case.as_str(), Use::Built),
        (apply_case.as_str(), Use::Built),
    ];
    if install {
        cases.push((&status_case, Use::Built));
    }
    cases.push((
        &card_case,
        Use::Excluded("Only Service Connections reads the approved card."),
    ));
    let recording = recording(name, text, &cases);
    let review = prepared_as_recorded(&recording, &prepare_case);
    assert!(review.complete && review.picks.is_none());
    assert_eq!(review.sections.len(), 1);
    assert_eq!(review.sections[0].module_id, "plexus");
    let fact = only_fact(&review);
    assert_eq!(fact.package, review.subject.name);
    assert_eq!(fact.version, review.subject.version);
    let plugin = connector(fact);
    assert_eq!(plugin.update.is_none(), install, "{name}");
    assert_eq!(review.needs.len(), plugin.needs.len());
    for (listed, need) in review.needs.iter().zip(&plugin.needs) {
        assert_eq!(listed.package, fact.package);
        assert_eq!(listed.version, fact.version);
        assert_eq!(listed.consumer, "plexus");
        assert_eq!(listed.provider, need.provider);
        assert_eq!(listed.resource, need.resource);
    }
    let request_key = match name {
        "plugin-update-connector-dropped" => "google-mail-drop-connector",
        _ => key.as_str(),
    };
    let request = apply(&review.review_id, &review.review_digest, request_key, None);
    let applied = read(name, apply_reply(recording.sent(&apply_case, &request)));
    assert_eq!(applied.generation, if install { 7 } else { 8 });
    if install {
        assert_eq!(
            read(
                name,
                status_reply(recording.sent(&status_case, &status(request_key)))
            ),
            Status::Applied {
                generation: applied.generation
            }
        );
    }
    recording.done();
    review
}

#[test]
fn the_full_installation_review_keeps_the_service_fact_and_every_permission() {
    for (installer, sample, count) in [
        (
            plugin!("install-scopes-google"),
            example!("scopes-first-install"),
            2,
        ),
        (
            plugin!("install-slack"),
            example!("slack-first-install"),
            34,
        ),
        (plugin!("update-url"), example!("update-url"), 0),
        (
            plugin!("update-keeps-access"),
            example!("update-keeps-access"),
            0,
        ),
        (
            plugin!("update-action-rows"),
            example!("update-action-rows"),
            0,
        ),
        (
            plugin!("update-action-rows-keeps-access"),
            example!("update-action-rows-keeps-access"),
            0,
        ),
        (
            plugin!("update-connector-dropped"),
            example!("scopes-connector-dropped"),
            0,
        ),
        (
            plugin!("update-sign-in-added"),
            example!("update-sign-in-added"),
            0,
        ),
        (
            plugin!("update-sign-in-changed"),
            example!("update-sign-in-changed"),
            0,
        ),
        (
            plugin!("update-tools-changed"),
            example!("update-tools-changed"),
            0,
        ),
    ] {
        let review = replay(installer);
        let fact = only_fact(&review);
        let service: Value = serde_json::from_str(sample).unwrap();
        let expected: Fact = serde_json::from_value(service["result"]["facts"][0].clone()).unwrap();
        assert_eq!(fact, &expected, "{}", installer.0);
        let current = connector(fact)
            .connector
            .as_ref()
            .and_then(|server| server.scopes.as_ref());
        assert_eq!(current.map_or(0, Vec::len), count, "{}", installer.0);
    }
}

/// The sign-in and tools changes the installer passes on read as their own
/// rows, the same as Service Connections' own published examples of them.
#[test]
fn a_sign_in_or_tool_change_reads_typed_in_the_installer_reply() {
    for (installer, rows) in [
        (plugin!("update-sign-in-added"), 1),
        (plugin!("update-sign-in-changed"), 1),
        (plugin!("update-tools-changed"), 6),
    ] {
        let review = replay(installer);
        let plugin = connector(only_fact(&review));
        let update = plugin.update.as_ref().unwrap();
        assert!(!update.keeps_access);
        assert_eq!(update.rows.len(), rows);
        assert!(
            matches!(
                update.rows[0],
                AccessRow::AddedSignIn { .. }
                    | AccessRow::ChangedSignIn { .. }
                    | AccessRow::ChangedTools { .. }
            ),
            "{}: {:?}",
            installer.0,
            update.rows[0]
        );
    }
}
