use super::*;
use crate::attachments::bounds;

fn local(accepts: Option<&[String]>) -> Target<'_> {
    Target {
        writes_chat: true,
        accepts,
        elsewhere: None,
    }
}

fn file(name: &str) -> Added {
    (name.into(), b"content".to_vec(), None)
}

#[test]
fn sent_picture_fallback_uses_file_position_only_without_a_digest() {
    use crate::wire::transcript::Role;

    let mut sent = Sent::for_test("", SendState::Taken);
    sent.files = ["notes.txt", "first.png", "second.png"]
        .map(|name| attachments::stage(name, vec![1]).unwrap())
        .into();
    let image = |sha256| Part::File {
        name: Some("not the name from the tray.png".into()),
        mime: Some("image/png".into()),
        bytes: None,
        sha256,
        width: None,
        height: None,
        video: None,
    };
    let mut message = Message {
        message_id: "stored".into(),
        ordinal: Some(1),
        role: Role::User,
        reply_method: Default::default(),
        parts: vec![
            Part::File {
                name: None,
                mime: Some("text/plain".into()),
                bytes: None,
                sha256: None,
                width: None,
                height: None,
                video: None,
            },
            Part::Text("The note goes with these.".into()),
            image(None),
            image(Some("server-digest".into())),
        ],
        host_frames: Vec::new(),
        orders: Vec::new(),
        rich_ui: None,
        created_at_ms: None,
        client_message_id: Some(sent.id.clone()),
        marks: Default::default(),
        error: None,
        model_fallback: None,
        runner_entry: None,
    };
    assert_eq!(
        sent_picture_fallbacks(&sent, &message),
        [(1, &sent.files[1])]
    );
    message.parts.remove(0);
    assert!(sent_picture_fallbacks(&sent, &message).is_empty());
}

#[test]
fn clipboard_files_take_precedence_but_a_picture_with_text_is_text() {
    let no_files = local(Some(&[]));
    let picture = || Clipboard {
        picture: true,
        ..Clipboard::default()
    };
    let all = || Clipboard {
        picture: true,
        files: true,
        text: true,
    };
    assert_eq!(paste(local(None), all()), Paste::Files);
    assert_eq!(paste(no_files.clone(), all()), Paste::Paths);
    assert_eq!(paste(local(None), picture()), Paste::Picture);
    assert_eq!(paste(no_files, picture()), Paste::Field);
    assert_eq!(
        paste(
            local(None),
            Clipboard {
                text: true,
                ..picture()
            }
        ),
        Paste::Field
    );
}

#[test]
fn staged_and_preparing_files_count_separately_by_kind() {
    let mut draft = ChatFiles::default();
    let bounds = Bounds {
        images: 2,
        other_files: 1,
        ..bounds(None)
    };
    draft
        .staged
        .push(attachments::stage("existing.png", vec![1]).unwrap());
    let (first, reserved) = draft.reserve(vec![file("notes.txt"), file("image.png")], bounds);
    assert_eq!(draft.preparing(), 2);
    assert!(!draft.can_send(true));
    let (left, _) = draft.reserve(
        vec![file("one.png"), file("two.png"), file("plan.txt")],
        bounds,
    );
    assert!(left.is_empty());
    assert_eq!(
        draft.note.as_deref(),
        Some(
            "A message carries up to 2 images, so 2 were left out. A message carries up to 1 other files, so 1 was left out."
        )
    );
    let staged = draft.finish(
        reserved,
        first.into_iter().map(|file| prepare(file, bounds)),
        local(None),
        None,
    );
    draft.staged.extend(staged);
    assert!(draft.can_send(false));
    assert_eq!(
        draft
            .staged
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["existing.png", "notes.txt", "image.png"]
    );
    assert!(draft.remove(1));
    assert_eq!(draft.note, None);
}

/// Files that were added together are decided on together, so they wait for each
/// other. A folder among them, and a file that was taken out, hold up none.
#[test]
fn files_that_are_read_wait_for_those_added_with_them() {
    let mut draft = ChatFiles::default();
    let paths = ["dir/one.txt", "dir/folder", "dir/two.txt"].map(PathBuf::from);
    let places = draft.begin_reading(&paths);
    let later = draft.begin_reading(&[PathBuf::from("dir/later.txt")]);
    let names = |draft: &ChatFiles| -> Vec<String> {
        draft.waiting().map(|(_, name)| name.to_owned()).collect()
    };
    assert_eq!(names(&draft), ["one.txt", "folder", "two.txt", "later.txt"]);
    assert!(!draft.can_send(true));

    draft.file_read(places[1], None);
    draft.file_read(places[2], Some(Ok(file("two.txt"))));
    assert!(draft.take_read().is_none(), "one.txt is still read");
    draft.file_read(later[0], Some(Ok(file("later.txt"))));
    assert_eq!(draft.take_read(), Some(vec![Ok(file("later.txt"))]));

    assert!(draft.give_up(places[0]));
    assert_eq!(draft.take_read(), Some(vec![Ok(file("two.txt"))]));
    draft.file_read(places[0], Some(Ok(file("one.txt"))));
    assert!(draft.take_read().is_none(), "it was taken out");
    assert!(draft.can_send(true));
}

#[test]
fn a_file_taken_out_while_it_is_prepared_isnt_staged() {
    let bounds = bounds(None);
    let mut draft = ChatFiles::default();
    let (files, reserved) = draft.reserve(vec![file("one.txt"), file("two.txt")], bounds);
    let place = draft.waiting().next().unwrap().0;
    assert!(draft.give_up(place));
    let files = files.into_iter().map(|file| prepare(file, bounds));
    let staged = draft.finish(reserved, files, local(None), None);
    let names: Vec<&str> = staged.iter().map(|file| &*file.name).collect();
    assert_eq!(names, ["two.txt"]);
    assert_eq!(draft.preparing(), 0);
}

#[test]
fn document_budget_keeps_the_first_file_and_allows_exactly_the_limit() {
    let bounds = bounds(None);
    for (limit, expected_files, expected_note) in [
        (Some(15), 2, None),
        (Some(14), 2, None),
        (
            Some(13),
            1,
            Some(
                "These files are more than GPT-6.2 Sol can take in one message (13 B together). Send them in separate messages.",
            ),
        ),
        (None, 2, None),
    ] {
        let mut draft = ChatFiles::default();
        draft
            .staged
            .push(prepare(file("first.txt"), bounds).0.unwrap());
        let (batch, reserved) = draft.reserve(vec![file("second.txt")], bounds);
        let kept = draft.finish(
            reserved,
            batch.into_iter().map(|file| prepare(file, bounds)),
            local(None),
            limit.map(|limit| (limit, "GPT-6.2 Sol")),
        );
        draft.staged.extend(kept);
        assert_eq!(draft.staged.len(), expected_files, "budget {limit:?}");
        assert_eq!(draft.staged[0].name, "first.txt");
        assert_eq!(draft.note.as_deref(), expected_note);
        assert!(draft.can_send(false));
    }
}

#[test]
fn document_budget_ignores_staged_and_new_images() {
    let bounds = bounds(None);
    let mut draft = ChatFiles {
        staged: ["staged.png", "staged.txt"]
            .map(|name| attachments::stage(name, vec![1; 7]).unwrap())
            .into(),
        ..ChatFiles::default()
    };
    let (batch, reserved) = draft.reserve(
        vec![file("exact.txt"), file("new.jpg"), file("over.txt")],
        bounds,
    );
    let kept = draft.finish(
        reserved,
        batch.into_iter().map(|file| prepare(file, bounds)),
        local(None),
        Some((14, "GPT-6.2 Sol")),
    );
    assert_eq!(
        kept.iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["exact.txt", "new.jpg"],
        "images must not spend any of the combined file budget",
    );
    assert_eq!(
        draft.note.as_deref(),
        Some(
            "These files are more than GPT-6.2 Sol can take in one message (14 B together). Send them in separate messages."
        ),
    );
}

#[test]
fn document_budget_counts_the_batch_file_parts_but_not_paths() {
    let bounds = bounds(None);
    let mut draft = ChatFiles::default();
    let files = vec![
        file("first.txt"),
        (
            "fallback.png".into(),
            vec![0; 100],
            Some("project/fallback.png".into()),
        ),
        file("second.txt"),
        file("third.txt"),
    ];
    let (batch, reserved) = draft.reserve(files, bounds);
    let kept = draft.finish(
        reserved,
        batch.into_iter().map(|file| prepare(file, bounds)),
        local(Some(&["text/plain".into()])),
        Some((14, "GPT-6.2 Sol")),
    );
    assert_eq!(
        kept.iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["first.txt", "second.txt"],
    );
    assert!(draft.note.is_some());
    assert_eq!(draft.take_paths("Read", "next"), " project/fallback.png ");
}

#[test]
fn a_file_of_an_unaccepted_type_becomes_a_path_here_or_a_note_elsewhere() {
    let mut draft = ChatFiles::default();
    let types = [String::from("image/jpeg")];
    let target = local(Some(&types));
    let scores = || {
        (
            "model scores.csv".to_string(),
            vec![],
            Some(PathBuf::from("model scores.csv")),
        )
    };
    assert!(draft.by_type(vec![scores()], target.clone()).is_empty());
    assert_eq!(draft.take_paths("Read", "more"), " `model scores.csv` ");
    assert!(
        draft
            .by_type(
                vec![scores()],
                Target {
                    elsewhere: Some("Studio".into()),
                    ..target
                }
            )
            .is_empty()
    );
    assert_eq!(
        draft.note.as_deref(),
        Some("This Fonso takes only images and runs on Studio, so model scores.csv was left out.")
    );
}

#[test]
fn an_oversize_input_is_not_read_and_its_path_can_still_go_in_the_box() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let bound = Bounds {
        document_bytes: 1,
        ..bounds(None)
    };
    let read = || read_path(path.clone(), bound).unwrap();
    let mut draft = ChatFiles::default();
    let (files, note) = draft.read_files([read()], local(None));
    assert!(files.is_empty() && note.is_none());
    assert!(draft.take_paths("", "").contains("Cargo.toml"));
    let (_, note) = draft.read_files(
        [read()],
        Target {
            elsewhere: Some("Office".into()),
            ..local(None)
        },
    );
    assert!(note.unwrap().starts_with("Cargo.toml is "));
    assert!(!draft.has_paths());
}

#[test]
fn a_count_refusal_goes_in_front_of_the_words_and_files_added_since_sending() {
    let mut draft = ChatFiles::default();
    draft
        .staged
        .push(attachments::stage("later.txt", vec![2]).unwrap());
    let mut sent = Sent::for_test("Read", SendState::NotSent("could not upload".into()));
    sent.files
        .push(attachments::stage("first.txt", vec![1]).unwrap());
    assert_eq!(draft.restore_refused("Also read", &sent), None);
    sent.state = SendState::TooManyFiles("Remove some files".into());
    assert_eq!(
        draft.restore_refused("Also read", &sent).as_deref(),
        Some("Read\n\nAlso read")
    );
    assert_eq!(
        draft
            .staged
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["first.txt", "later.txt"]
    );
    assert_eq!(draft.note.as_deref(), Some("Remove some files"));
}

#[test]
fn video_tiles_keep_the_chip_until_facts_arrive_with_or_without_a_frame() {
    use crate::wire::media::{Held, Refused, Thumb, Thumbnail, VideoFacts};
    use std::sync::Arc;

    assert!(video_tile(None, None).is_none());
    assert!(video_tile(None, Some(&Held::Reading)).is_none());
    assert!(video_tile(None, Some(&Held::Refused(Refused::NotImage))).is_none());
    assert!(
        video_tile(
            None,
            Some(&Held::Failed(std::time::Instant::now(), "offline".into()))
        )
        .is_none()
    );

    let frame = Thumb {
        mime: "image/jpeg".into(),
        width: 16,
        height: 32,
        bytes: Vec::new(),
    };
    assert!(
        video_tile(
            None,
            Some(&Held::Ready(Arc::new(Thumbnail::Picture(frame.clone()))))
        )
        .is_none()
    );
    let facts = VideoFacts {
        width: 32,
        height: 64,
        codec: "h264".into(),
        duration_ms: None,
    };
    for frame in [Some(frame), None] {
        let held = Held::Ready(Arc::new(Thumbnail::Video {
            facts: facts.clone(),
            frame,
        }));
        let tile = video_tile(None, Some(&held)).expect("video facts replace the chip");
        assert_eq!(video_tile_size(tile, 300.), (60., 120.));
        assert_eq!(video_tile_size(tile, 30.), (30., 60.));
    }
}

// A page that gives a video's facts draws its tile before the thumbnail read
// answers, and the read's answer, whatever it is, doesn't change the size.
#[test]
fn video_tiles_take_the_pages_facts_before_and_after_the_thumbnail_read() {
    use crate::wire::media::{Held, Refused, Thumbnail, VideoFacts};
    use std::sync::Arc;

    let page = VideoFacts {
        width: 32,
        height: 64,
        codec: "hevc".into(),
        duration_ms: Some(1000),
    };
    let read = Held::Ready(Arc::new(Thumbnail::Video {
        facts: VideoFacts {
            width: 64,
            height: 64,
            ..page.clone()
        },
        frame: None,
    }));
    for thumb in [
        None,
        Some(&Held::Reading),
        Some(&Held::Refused(Refused::NotImage)),
        Some(&Held::Failed(std::time::Instant::now(), "offline".into())),
        Some(&read),
    ] {
        assert_eq!(video_tile(Some(&page), thumb), Some(&page), "{thumb:?}");
    }
    // Facts with no size can't shape a tile, so the read's are used.
    let no_size = VideoFacts {
        width: 0,
        ..page.clone()
    };
    assert_eq!(video_tile(Some(&no_size), None), None);
    assert_eq!(
        video_tile(Some(&no_size), Some(&read)).map(|facts| facts.width),
        Some(64)
    );
}

#[test]
fn video_tile_length_uses_whole_seconds_and_adds_hours_only_when_needed() {
    for (ms, length) in [
        (0, "0:00"),
        (42_999, "0:42"),
        (60_001, "1:00"),
        (3_599_999, "59:59"),
        (3_600_000, "1:00:00"),
        (3_790_000, "1:03:10"),
    ] {
        assert_eq!(video_length(ms), length, "length for {ms} ms");
    }
    assert_eq!(
        video_play_label("clip.mp4", Some("0:42")),
        "Video, 0:42, clip.mp4. Press to play."
    );
    assert_eq!(
        video_play_label("clip.mp4", None),
        "Video, clip.mp4. Press to play."
    );
}
