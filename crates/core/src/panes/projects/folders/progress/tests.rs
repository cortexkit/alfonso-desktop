use super::*;
use crate::panes::projects::folders::address;
use crate::wire::projects::folder_jobs::{Added, Counts, FailReason};

fn status(state: JobState, objects: Option<u64>, total: Option<u64>) -> JobStatus {
    JobStatus {
        job_id: "job-1".into(),
        state,
        counts: Counts {
            received_bytes: Some(4096),
            objects,
            total_objects: total,
        },
        contents: None,
    }
}

fn sources() -> [NewSource; 3] {
    [
        NewSource::Empty,
        NewSource::Github {
            installation_id: 1,
            repository: "studio-labs/garden".into(),
        },
        NewSource::Address(address::check("https://example.org/studio/garden.git").unwrap()),
    ]
}

#[test]
fn project_folders_titles_say_cloning_or_creating_and_name_the_source() {
    let [empty, github, url] = sources();
    assert_eq!(title(&github, "garden"), "Cloning garden");
    assert_eq!(title(&url, "garden"), "Cloning garden");
    assert_eq!(title(&empty, "notes"), "Creating notes");
    assert_eq!(source_label(&github), "Repository");
    assert_eq!(source_label(&url), "Repository");
    assert_eq!(source_label(&empty), "Name");
    assert_eq!(
        subtitle("Bakehouse", "Workshop"),
        "Bakehouse \u{b7} Workshop"
    );
}

#[test]
fn project_folders_each_state_names_its_phase() {
    assert_eq!(phase(&JobState::Preparing), Some("Preparing\u{2026}"));
    assert_eq!(phase(&JobState::Cloning), Some("Cloning\u{2026}"));
    assert_eq!(
        phase(&JobState::CheckingOut),
        Some("Checking out files\u{2026}")
    );
    for unsettled in [false, true] {
        assert_eq!(
            phase(&JobState::Registering { unsettled }),
            Some("Registering project\u{2026}")
        );
    }
    let added = Added {
        project_id: "pj-garden".into(),
        path: "/srv/work/garden".into(),
    };
    for ended in [
        JobState::Done(added),
        JobState::Failed(FailReason::CloneFailed),
        JobState::Cancelled,
    ] {
        assert_eq!(phase(&ended), None);
    }
    assert_eq!(
        UNSETTLED,
        "The folder was created. Waiting for registration."
    );
    assert_eq!(
        state_line(&JobState::Registering { unsettled: true }),
        Some(UNSETTLED)
    );
    assert_eq!(
        state_line(&JobState::Registering { unsettled: false }),
        None
    );
    assert_eq!(state_line(&JobState::Cloning), None);
}

#[test]
fn project_folders_objects_received_show_only_with_a_valid_pair_while_cloning() {
    let shown = Received::of(&status(JobState::Cloning, Some(600), Some(1_000))).unwrap();
    assert_eq!(shown.words(), "600 of 1,000");
    assert!((shown.ratio() - 0.6).abs() < 1e-6);
    assert_eq!(RECEIVING, "Receiving objects");
    let all = Received::of(&status(JobState::Cloning, Some(1_000), Some(1_000))).unwrap();
    assert!((all.ratio() - 1.0).abs() < f32::EPSILON);
    for (state, objects, total) in [
        (JobState::Cloning, None, None),
        (JobState::Cloning, Some(600), None),
        (JobState::Cloning, None, Some(1_000)),
        (JobState::Cloning, Some(0), Some(0)),
        (JobState::Cloning, Some(1_001), Some(1_000)),
        (JobState::Preparing, Some(600), Some(1_000)),
        (JobState::CheckingOut, Some(600), Some(1_000)),
    ] {
        assert_eq!(
            Received::of(&status(state.clone(), objects, total)),
            None,
            "{state:?} {objects:?} {total:?}"
        );
    }
}

#[test]
fn project_folders_done_shows_a_notice_only_for_true_content_flags() {
    let note = |has_submodules, has_lfs| {
        contents(Some(Contents {
            has_submodules,
            has_lfs,
        }))
    };
    assert_eq!(note(false, false), None);
    assert_eq!(contents(None), None);
    let both = note(true, true).unwrap();
    assert_eq!(both.title, "Some files weren\u{2019}t downloaded");
    assert_eq!(
        both.body.as_deref(),
        Some(
            "The folder contains links to submodules and pointers to large files. Use Git to download their contents."
        )
    );
    assert_eq!(
        note(true, false).unwrap().body.as_deref(),
        Some("The folder contains links to submodules. Use Git to download their contents.")
    );
    assert_eq!(
        note(false, true).unwrap().body.as_deref(),
        Some("The folder contains pointers to large files. Use Git to download their contents.")
    );
    assert_eq!(DONE, "Project added");
    assert_eq!(
        created_on("Workshop"),
        "The folder was created on Workshop."
    );
}

#[test]
fn project_folders_cancelled_says_which_source_stopped() {
    let [empty, github, url] = sources();
    for clone in [github, url] {
        assert_eq!(cancelled_title(&clone), "Clone cancelled");
        let note = cancelled(&clone, "Workshop");
        assert_eq!(note.title, "No project was added.");
        assert_eq!(note.body.as_deref(), Some("The clone stopped on Workshop."));
        assert!(!note.warning);
    }
    assert_eq!(cancelled_title(&empty), "Creation cancelled");
    let note = cancelled(&empty, "Workshop");
    assert_eq!(note.title, "No project was added.");
    assert_eq!(note.body, None);
}
