use super::*;
use crate::wire::analytics::computers::{Reason, Status};

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/astrocyte-report-worker-folders-v1-pretag/",
            $name,
            ".json"
        ))
    };
}

#[test]
fn worker_folders_replies_keep_the_served_bucket_counts_and_fleet_exclusion() {
    type Group = (Option<&'static str>, Option<u64>);
    let repo = Some("/example/project");
    let unknown = Some(UNKNOWN_WORKER_REPOSITORY);
    let vectors: [(&[u8], Computers, &[Group]); 6] = [
        (
            sample!("month-range"),
            Computers::This,
            &[(None, None), (repo, Some(2)), (unknown, Some(1))],
        ),
        (
            sample!("month-by-day"),
            Computers::This,
            &[
                (None, None),
                (repo, Some(1)),
                (unknown, Some(1)),
                (repo, Some(2)),
            ],
        ),
        (
            sample!("pressed-repository"),
            Computers::This,
            &[(repo, Some(2))],
        ),
        (
            sample!("unknown-repository"),
            Computers::This,
            &[(unknown, Some(1))],
        ),
        (
            sample!("fleet-older-peer"),
            Computers::All,
            &[(None, None), (repo, Some(3)), (unknown, Some(1))],
        ),
        (
            sample!("legacy-range"),
            Computers::This,
            &[
                (None, None),
                (repo, None),
                (Some("/example/worktrees/53c3dd65319e9709/bg_three"), None),
                (Some("/example/worktrees/b8c7d3b82ccbc8da/bg_one"), None),
                (Some("/example/worktrees/b8c7d3b82ccbc8da/bg_two"), None),
            ],
        ),
    ];
    for (sample, computers, expected) in vectors {
        let held = report_scoped(sample, computers).unwrap();
        let actual: Vec<_> = held
            .report()
            .rows
            .iter()
            .map(|row| {
                (
                    row.groups[&Grouping::Project].as_deref(),
                    row.worker_checkouts,
                )
            })
            .collect();
        assert_eq!(actual, expected);
        if computers == Computers::All {
            let coverage = held.coverage().unwrap();
            assert!(coverage.partial());
            assert!(coverage.entries().iter().any(|entry| matches!(
                entry.status,
                Status::Excluded {
                    reason: Reason::OlderBuild,
                    away_since_ms: None
                }
            )));
        } else {
            assert!(held.coverage().is_none());
        }
    }
}
