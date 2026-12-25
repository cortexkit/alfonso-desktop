//! A plugin brought in by a skill keeps its own publisher and included files,
//! even when it is already installed and the service has nothing to review.

use super::*;

#[test]
fn a_plugin_keeps_its_publisher_and_skills_on_prepare_and_get() {
    let linear = &["issue-triage", "linear-guide"][..];
    for (name, sample, scope, direct, skills) in [
        (
            "agent-plugin-server",
            fixture!("catalog-review-v2/agent-plugin-server.json"),
            "@cortexkit",
            true,
            linear,
        ),
        (
            "agent-plugin-skills-only",
            fixture!("catalog-review-v2/agent-plugin-skills-only.json"),
            "@cortexkit",
            true,
            &["meeting-notes"][..],
        ),
        (
            "agent-plugin-third-party",
            fixture!("catalog-review-v2/agent-plugin-third-party.json"),
            "@example",
            true,
            linear,
        ),
        (
            "agent-plugin-third-party-dependency",
            fixture!("catalog-review-v2/agent-plugin-third-party-dependency.json"),
            "@example",
            false,
            linear,
        ),
        (
            "agent-plugin-present-dependency",
            fixture!("catalog-review-v2/agent-plugin-present-dependency.json"),
            "@example",
            false,
            &["a-b", "a", "issue-triage", "linear-guide"][..],
        ),
    ] {
        let start = format!("{name}-prepare");
        let again = format!("{name}-get");
        let rows = recording(name, sample, &[(&start, Use::Built), (&again, Use::Built)]);
        let review = prepared_as_recorded(&rows, &start);
        let reread = review_reply(
            Op::CatalogReviewGet,
            rows.sent(&again, &get(&review.review_id)),
        );
        assert_eq!(read(&again, reread), review);
        let plugins: Vec<_> = review
            .packages
            .iter()
            .filter(|p| p.kind == "plugin")
            .collect();
        let [plugin] = plugins.as_slice() else {
            panic!("{name}: expected one plugin")
        };
        assert_eq!(plugin.parents.is_empty(), direct);
        let publisher = plugin.publisher.as_ref().unwrap();
        assert_eq!(publisher.scope, scope);
        assert_eq!(publisher.first_party(), scope == "@cortexkit");
        assert_eq!(
            plugin
                .bundled_skills
                .as_ref()
                .unwrap()
                .iter()
                .map(|one| one.name.as_str())
                .collect::<Vec<_>>(),
            skills
        );
        if !direct {
            assert!(
                review.packages.iter().any(|parent| parent
                    .publisher
                    .as_ref()
                    .unwrap()
                    .first_party()
                    && plugin.parents.contains(&parent.name))
            );
        }
        if name == "agent-plugin-present-dependency" {
            assert_eq!(plugin.name, "@example/plugin-linear");
            assert!(
                !review
                    .sections
                    .iter()
                    .any(|section| section.module_id == "plexus")
            );
        }
        rows.done();
    }
}

#[test]
fn a_patch_of_a_flow_dependency_applies_the_prepared_digest() {
    let rows = recording(
        "dependency-flow-update.json",
        fixture!("catalog-review-v2/dependency-flow-update.json"),
        &[
            ("prepare-flow-patch", Use::Built),
            ("apply-flow-patch", Use::Built),
        ],
    );
    let review = prepared_as_recorded(&rows, "prepare-flow-patch");
    assert_eq!(review.subject.name, "@example/flow-board-tidy");
    assert_eq!(review.subject.version, "1.0.1");
    let request = apply(
        &review.review_id,
        &review.review_digest,
        "update-flow-patch",
        None,
    );
    let reply = apply_reply(rows.sent("apply-flow-patch", &request));
    assert_eq!(read("apply-flow-patch", reply).generation, 8);
    rows.done();
}

#[test]
fn adding_a_connection_to_an_installed_plugin_takes_the_selected_fonso() {
    let key = "phone-plugin-update-connector-added";
    let start = format!("{key}-prepare");
    let submit = format!("{key}-apply");
    let rows = recording(
        "plugin-update-connector-added.json",
        fixture!("catalog-review-v2/plugin-update-connector-added.json"),
        &[
            (&start, Use::Built),
            (&submit, Use::Built),
            (
                &format!("{key}-plexus-card-status"),
                Use::Excluded("Only Service Connections reads the approved card."),
            ),
        ],
    );
    let review = prepared_as_recorded(&rows, &start);
    assert!(review.complete && review.picks.is_some());
    assert!(connector(only_fact(&review)).connector.is_some());
    let picks = BTreeMap::from([("alfonsos".into(), vec!["agent_0000000000000001".into()])]);
    let request = apply(&review.review_id, &review.review_digest, key, Some(&picks));
    assert_eq!(
        read(&submit, apply_reply(rows.sent(&submit, &request))).generation,
        8
    );
    rows.done();
}

#[test]
fn a_mismatched_or_unreadable_prior_release_refuses_the_review() {
    for (name, text, code) in [
        (
            "plugin-update-replaces-mismatch",
            fixture!("catalog-review-v2/plugin-update-replaces-mismatch.json"),
            Code::Unrecognized("consumer_refused".into()),
        ),
        (
            "plugin-update-replaced-unreadable",
            fixture!("catalog-review-v2/plugin-update-replaced-unreadable.json"),
            Code::ConsumerUnavailable,
        ),
    ] {
        let case = format!("phone-{name}-prepare");
        let rows = recording(name, text, &[(&case, Use::Built)]);
        let offer = Change::Update {
            name: "@cortexkit/plugin-linear",
            version: "2.0.0",
        };
        let reply = review_reply(
            Op::CatalogReviewPrepare,
            rows.sent(&case, &prepare(offer, None)),
        );
        assert_eq!(refused(&case, reply), Refusal::Code(code));
        rows.done();
    }
}
