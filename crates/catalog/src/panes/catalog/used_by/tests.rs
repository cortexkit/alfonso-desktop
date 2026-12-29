use super::*;
use crate::wire::projects::catalog_uses::Detach;

fn one(kind: UserKind, id: &str, owner: &str) -> Use {
    Use {
        user: User {
            kind,
            id: id.into(),
        },
        owner: owner.into(),
        detach: Detach::Auto,
        package: None,
    }
}

fn used(users: Vec<Use>) -> Answer<UsedBy> {
    Answer::Read(UsedBy {
        package: "@cortexkit/skill-flows".into(),
        users,
    })
}

/// Users group by what they are, each once however many modules reported
/// it, under the words for how the package's kind is used.
#[test]
fn users_group_by_what_they_are_each_once() {
    let uses = vec![
        one(UserKind::Agent, "a1", "basal"),
        one(UserKind::Agent, "a1", "plexus"),
        one(UserKind::Agent, "a2", "prefrontal"),
        one(UserKind::Computer, "box1", "plexus"),
        one(UserKind::Kind, "@cortexkit/domain-software", "entorhinal"),
        one(UserKind::Other, "phone", "callosum"),
        one(UserKind::Project, "p1", "entorhinal"),
    ];
    let grouped = groups(Kind::Skill, &uses);
    let labels: Vec<&str> = grouped.iter().map(|group| group.label).collect();
    assert_eq!(labels, ["Pinned for", "Used by", "Used on", "Default for"]);
    let ids: Vec<&str> = grouped[0]
        .users
        .iter()
        .map(|user| user.id.as_str())
        .collect();
    assert_eq!(ids, ["a1", "a2"]);
    assert_eq!(users(Kind::Skill, &uses).len(), 5);
    assert_eq!(groups(Kind::Flow, &uses)[0].label, "On for");
    assert_eq!(groups(Kind::Persona, &uses)[0].label, "Runs on it");
}

/// The section says it is reading before the read answers, and never
/// shows an empty list as "nothing uses it" until then.
#[test]
fn the_section_waits_for_its_read() {
    assert_eq!(status(Kind::Skill, None), Some(READING));
    assert_eq!(status(Kind::Skill, Some(&Answer::Failed)), Some(FAILED));
    assert_eq!(status(Kind::Skill, Some(&Answer::NotYet)), Some(NOT_YET));
    assert_eq!(status(Kind::Skill, Some(&used(Vec::new()))), Some(NOTHING));
    assert_eq!(
        status(
            Kind::Skill,
            Some(&used(vec![one(UserKind::Agent, "a1", "basal")]))
        ),
        None
    );
}

#[test]
fn a_local_count_is_not_covered_by_repeated_names_or_dependency_uses() {
    let plugin = "@example/plugin";
    let mut dependency = one(UserKind::Agent, "a2", "plexus");
    dependency.package = Some("@example/other".into());
    let uses = [
        one(UserKind::Agent, "a1", "plexus"),
        one(UserKind::Agent, "a1", "prefrontal"),
        one(UserKind::Computer, "a2", "other"),
        dependency,
    ];
    assert_eq!(unreported(plugin, &uses, Some(2)), Some(2));
    assert_eq!(unreported(plugin, &uses, Some(1)), None);
    assert_eq!(unreported(plugin, &[], Some(1)), Some(1));
    assert_eq!(unreported(plugin, &[], Some(0)), None);
    assert_eq!(unreported(plugin, &[], None), None);
}

/// A plugin's section uses the rows' words: its Fonsos are "Enabled for",
/// and none is "No Fonso enabled".
#[test]
fn a_plugins_section_speaks_as_its_row() {
    assert_eq!(
        status(Kind::Plugin, Some(&used(Vec::new()))),
        Some(NO_FONSO)
    );
    let groups = groups(Kind::Plugin, &[one(UserKind::Agent, "a1", "basal")]);
    assert_eq!(groups[0].label, "Enabled for");
}

/// A plugin that another computer enabled for a Fonso, and this one for
/// nobody, says so: its row says "No Fonso enabled" at the same time.
#[test]
fn a_plugin_enabled_only_elsewhere_says_that_nobody_can_use_it_here() {
    let fonso = [one(UserKind::Agent, "a1", "plexus")];
    let project = [one(UserKind::Project, "p1", "plexus")];
    assert_eq!(not_here(Kind::Plugin, &fonso, Some(0)), Some(NOT_HERE));
    assert_eq!(not_here(Kind::Plugin, &fonso, Some(1)), None);
    assert_eq!(
        not_here(Kind::Plugin, &fonso, None),
        None,
        "a count that isn't given claims nothing"
    );
    assert_eq!(not_here(Kind::Plugin, &project, Some(0)), None);
    assert_eq!(not_here(Kind::Plugin, &[], Some(0)), None);
    assert_eq!(not_here(Kind::Flow, &fonso, Some(0)), None);
}

/// A failed read keeps what an earlier one said, and a visit reads every
/// package again when it is next picked, keeping its answer drawn
/// meanwhile.
#[test]
fn a_failed_read_keeps_the_last_answer() {
    let mut reads = UsedByReads::default();
    let package = "@cortexkit/skill-flows";
    assert!(reads.wanted(package));
    reads.sending(package);
    assert!(!reads.wanted(package), "one read at a time");
    let answer = used(vec![one(UserKind::Agent, "a1", "basal")]);
    assert!(reads.answered(package, answer.clone()));
    assert!(!reads.wanted(package));
    reads.visit();
    assert!(reads.wanted(package));
    reads.sending(package);
    assert!(!reads.answered(package, Answer::Failed));
    assert_eq!(reads.of(package), Some(&answer));
    assert!(
        !reads.wanted(package),
        "a failed read waits for the next visit"
    );
    reads.changed(package);
    assert!(reads.wanted(package));
}

#[test]
fn a_change_during_the_first_read_needs_one_later_read() {
    let mut reads = UsedByReads::default();
    let package = "@cortexkit/skill-flows";
    reads.sending(package);
    reads.changed(package);
    reads.visit();
    assert!(!reads.wanted(package));
    assert!(reads.answered(package, used(Vec::new())));
    assert!(reads.wanted(package));
    reads.sending(package);
    assert!(!reads.wanted(package));
    reads.retire();
    assert!(reads.wanted(package));
    reads.sending(package);
    assert!(!reads.answered(package, used(Vec::new())));
    assert!(!reads.wanted(package));
}

#[test]
fn counts_read_as_words() {
    assert_eq!(all_of(2), "both");
    assert_eq!(all_of(3), "all three");
    assert_eq!(all_of(12), "all 12");
}
