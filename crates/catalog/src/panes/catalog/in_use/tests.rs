use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::panes::catalog::{Here, here, here_fact, row_line};
use crate::wire::cloud_catalog::browse;
use crate::wire::projects::Pack;
use crate::wire::projects::kinds::Answer;

const SWE: &str = "@cortexkit/memory-swe";
const SOFTWARE: &str = "@cortexkit/domain-software";
const RESEARCH: &str = "@cortexkit/domain-research";

fn packages() -> Vec<Package> {
    let all: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/catalog-browse-v1/browse.json"
    ))
    .unwrap();
    browse::decode(all["complete"]["body"].as_str().unwrap().as_bytes())
        .unwrap()
        .packages
}

/// The kinds as Entorhinal gives them: software projects default to
/// memory-swe, research projects to memory-research.
fn kinds() -> Vec<Kind> {
    serde_json::from_value(json!([
        {"domain": RESEARCH, "default_pack": {"name": "@cortexkit/memory-research"}, "sources": ["defaults"]},
        {"domain": SOFTWARE, "default_pack": {"name": SWE}, "sources": ["defaults", "installed"]},
        {"domain": "@example/domain-design", "sources": ["installed"]},
    ]))
    .unwrap()
}

/// A project's context: of kind `domain`, with `pack` set, or none of its
/// own.
fn context(domain: Option<&str>, pack: Option<&str>) -> ProjectPack {
    ProjectPack {
        domain: domain.map(str::to_owned),
        pack: PackRead {
            project_id: "pj".into(),
            state: if pack.is_some() {
                PackState::Set
            } else {
                PackState::Unset
            },
            pack: pack.map(|name| Pack {
                name: name.into(),
                version: "1.0.0".into(),
            }),
            local: None,
            status: None,
        },
    }
}

#[test]
fn a_project_that_set_the_pack_is_marked_in_use() {
    let kinds = kinds();
    let using = project_use(SWE, &context(Some(RESEARCH), Some(SWE)), Some(&kinds));
    assert_eq!(using, Some(Use::Set));
    assert_eq!(using.unwrap().mark(), "In use");
    // Set needs no kinds: the project named the pack itself.
    assert_eq!(
        project_use(SWE, &context(None, Some(SWE)), None),
        Some(Use::Set)
    );
}

#[test]
fn a_project_on_its_kinds_default_is_marked_with_the_kind() {
    let kinds = kinds();
    let using = project_use(SWE, &context(Some(SOFTWARE), None), Some(&kinds));
    assert_eq!(using, Some(Use::Default("Software engineering".into())));
    assert_eq!(
        using.unwrap().mark(),
        "In use \u{00b7} default for Software engineering"
    );
    // A title Entorhinal gives the kind names it here too.
    let titled: Vec<Kind> = serde_json::from_value(json!([
        {"domain": SOFTWARE, "default_pack": {"name": SWE}, "sources": ["defaults"], "title": "Software"}
    ]))
    .unwrap();
    assert_eq!(
        project_use(SWE, &context(Some(SOFTWARE), None), Some(&titled)).map(|using| using.mark()),
        Some("In use \u{00b7} default for Software".into())
    );
}

#[test]
fn a_project_on_another_pack_or_none_is_not_marked() {
    let kinds = kinds();
    let kinds = Some(kinds.as_slice());
    // Another pack set, or another kind's default.
    assert_eq!(
        project_use(
            SWE,
            &context(Some(SOFTWARE), Some("@acme/memory-house")),
            kinds
        ),
        None
    );
    assert_eq!(
        project_use(SWE, &context(Some(RESEARCH), None), kinds),
        None
    );
    // A kind with no default pack, and a project with no kind: its fallback
    // is a pack the kinds don't name.
    assert_eq!(
        project_use(SWE, &context(Some("@example/domain-design"), None), kinds),
        None
    );
    assert_eq!(project_use(SWE, &context(None, None), kinds), None);
    // Without the kinds, a default can't be told.
    assert_eq!(project_use(SWE, &context(Some(SOFTWARE), None), None), None);
    // A state this app doesn't know, and a set pack the reply doesn't name.
    let mut unknown = context(Some(SOFTWARE), Some(SWE));
    unknown.pack.state = PackState::Unknown;
    assert_eq!(project_use(SWE, &unknown, kinds), None);
    let mut unnamed = context(Some(SOFTWARE), Some(SWE));
    unnamed.pack.pack = None;
    assert_eq!(project_use(SWE, &unnamed, kinds), None);
}

#[test]
fn the_count_says_one_project_or_many_and_whose_default_it_is() {
    let one = Uses {
        projects: 1,
        defaults: Vec::new(),
    };
    assert_eq!(one.count(), "In use by 1 project");
    assert_eq!(one.fact(), "In use by 1 project");
    let set = Uses {
        projects: 2,
        defaults: Vec::new(),
    };
    assert_eq!(set.fact(), "In use by 2 projects");
    let by_default = Uses {
        projects: 31,
        defaults: vec!["Software engineering".into()],
    };
    assert_eq!(by_default.count(), "In use by 31 projects");
    assert_eq!(
        by_default.fact(),
        "In use by 31 projects (default for Software engineering)"
    );
    let two_kinds = Uses {
        projects: 3,
        defaults: vec!["Research".into(), "Software engineering".into()],
    };
    assert_eq!(
        two_kinds.fact(),
        "In use by 3 projects (default for Research and Software engineering)"
    );
}

#[test]
fn the_projects_using_a_pack_are_counted_set_or_by_default() {
    let packages = packages();
    let swe = &packages[0];
    assert_eq!(swe.name, SWE);
    let kinds = kinds();
    let reads = [
        context(Some(SOFTWARE), None),
        context(Some(SOFTWARE), None),
        context(Some(RESEARCH), Some(SWE)),
        context(Some(SOFTWARE), Some("@acme/memory-house")),
        context(Some(RESEARCH), None),
        context(None, None),
    ];
    assert_eq!(
        uses(swe, &reads, Some(&kinds)),
        Some(Uses {
            projects: 3,
            defaults: vec!["Software engineering".into()],
        })
    );
    assert_eq!(
        uses(swe, &reads[2..], Some(&kinds)),
        Some(Uses {
            projects: 1,
            defaults: Vec::new(),
        })
    );
    assert_eq!(uses(swe, &reads[3..], Some(&kinds)), Some(Uses::default()));
    // A pack for Alfonsos rather than projects isn't counted at all.
    assert_eq!(uses(&packages[3], &reads, Some(&kinds)), None);
}

/// The row and the side's "Here" fact follow one rule: a pack the projects
/// use says so, and "Not installed" shows only when no project uses it.
#[test]
fn a_pack_in_use_never_reads_as_not_installed() {
    let swe = packages()[0].clone();
    let nothing = Answer::Read(Vec::new());
    let used = Uses {
        projects: 31,
        defaults: vec!["Software engineering".into()],
    };
    let in_use = here(&swe, Some(&nothing), Some(&used));
    assert_eq!(in_use, Here::InUse(&used));
    assert_eq!(
        row_line(&swe, in_use),
        "Memory pack \u{00b7} 1.0.0 \u{00b7} In use by 31 projects"
    );
    assert_eq!(
        here_fact(in_use).as_deref(),
        Some("In use by 31 projects (default for Software engineering)")
    );
    // No project uses it: as the record of what's installed says.
    let unused = Uses::default();
    let not_installed = here(&swe, Some(&nothing), Some(&unused));
    assert_eq!(not_installed, Here::NotInstalled);
    assert_eq!(here_fact(not_installed).as_deref(), Some("Not installed"));
    assert_eq!(
        row_line(&swe, not_installed),
        "Memory pack \u{00b7} 1.0.0 \u{00b7} Not installed"
    );
    // Before every project has answered, the same.
    assert_eq!(here(&swe, Some(&nothing), None), Here::NotInstalled);
}

fn projects(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|n| (format!("pj-{n}"), format!("/work/{n}")))
        .collect()
}

#[test]
fn a_round_keeps_no_more_than_four_reads_out() {
    let at = Instant::now();
    let mut round = Round::new(projects(10));
    assert!(!round.done());
    let mut out: Vec<String> = round.start(at).into_iter().map(|(id, _)| id).collect();
    assert_eq!(out, ["pj-0", "pj-1", "pj-2", "pj-3"]);
    assert_eq!(round.out(), IN_FLIGHT);
    assert!(
        round.start(at).is_empty(),
        "a full round sends nothing more"
    );
    let mut read = out.clone();
    while let Some(id) = out.first().cloned() {
        out.remove(0);
        round.answered(&id, at);
        let started: Vec<String> = round.start(at).into_iter().map(|(id, _)| id).collect();
        assert!(started.len() <= 1, "one answer frees one place");
        out.extend(started.iter().cloned());
        read.extend(started);
        assert!(round.out() <= IN_FLIGHT);
        assert_eq!(round.out(), out.len());
    }
    assert_eq!(
        read,
        projects(10)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    );
    assert!(round.done());
    // An answer for a read that isn't out frees nothing.
    let mut round = Round::new(projects(6));
    round.start(at);
    round.answered("pj-5", at);
    assert_eq!(round.out(), IN_FLIGHT);
    // A round with nothing to read is done at once.
    assert!(Round::new(Vec::new()).done());
}

#[test]
fn a_round_over_a_second_logs_one_line_with_its_slowest_project() {
    let at = Instant::now();
    let ms = |n: u64| at + Duration::from_millis(n);
    let quick = crate::log::capture(|| {
        let mut round = Round::new(projects(2));
        round.start(at);
        round.answered("pj-0", ms(300));
        round.answered("pj-1", ms(1000));
    });
    assert!(
        quick.is_empty(),
        "a round of a second logs nothing: {quick:?}"
    );
    let slow = crate::log::capture(|| {
        let mut round = Round::new(projects(5));
        round.start(at);
        round.answered("pj-0", ms(100));
        round.start(ms(100));
        for (id, after) in [("pj-1", 200), ("pj-2", 900), ("pj-3", 300), ("pj-4", 1300)] {
            round.answered(id, ms(after));
        }
    });
    assert_eq!(slow.len(), 1, "{slow:?}");
    assert!(
        slow[0].ends_with("catalog: 5 project contexts read in 1300 ms; slowest pj-4 in 1200 ms\n"),
        "{slow:?}"
    );
}
