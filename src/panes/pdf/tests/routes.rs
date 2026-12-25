//! Which files open in the preview, and what stays as it was around it:
//! file chips, earlier versions and Open in….

use std::sync::Arc;
use std::time::Instant;

use alfonso_core::history::Document;
use alfonso_core::model::{Attached, FileVersion};
use alfonso_core::panes::document::FileCommand;
use alfonso_core::panes::pdf::preview as words;
use alfonso_core::wire::artifacts::{Content, Described};
use rune::Runtime;

use super::{key_of, page_rect, preview, shows, until};
use crate::panes::document::outside::Action;
use crate::panes::document::pdf_scenes::{self, State, TITLE};
use crate::panes::pdf::transport::{Script, Scripted};
use crate::screen_tests::{click, labelled, rect_of, settle, window_of};
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

fn described(title: &str, mime: &str, bytes: usize) -> Described {
    Described {
        made_by: None,
        kind: "file".into(),
        title: title.into(),
        mime: mime.into(),
        url: None,
        byte_count: Some(bytes as u64),
        source_path: None,
    }
}

fn stored(mime: &str, bytes: &Arc<Vec<u8>>) -> Content {
    Content::Bytes {
        mime: mime.into(),
        bytes: bytes.clone(),
        sealed: true,
        at: Instant::now(),
    }
}

/// The sample ask, its first file renamed `title` and typed `mime`, with
/// `older` as an earlier version of it. Returns the ask's id and the bytes
/// the reader holds for the current version.
fn ask_with(s: &mut App, title: &str, mime: &str, older: Option<&str>) -> (String, Arc<Vec<u8>>) {
    let id = pdf_scenes::ask(s);
    let bytes = Arc::new(b"%PDF-1.7 the current version".to_vec());
    let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
    let file = &mut ask.attachments[0];
    file.title = title.into();
    let Attached::File {
        artifact,
        mime: declared,
        earlier,
        ..
    } = &mut file.what
    else {
        panic!("the sample's first attachment is a file")
    };
    *declared = Some(mime.into());
    let current = artifact.clone();
    if let Some(older) = older {
        earlier.push(FileVersion {
            artifact: older.into(),
            byte_count: 9,
            sha256: None,
            attached_at_ms: None,
        });
    }
    crate::panes::document::sample_artifact(
        s,
        &current,
        described(title, mime, bytes.len()),
        stored(mime, &bytes),
    );
    if let Some(older) = older {
        let old = Arc::new(b"%PDF-1.4 the first version".to_vec());
        crate::panes::document::sample_artifact(
            s,
            older,
            described(title, mime, old.len()),
            stored(mime, &old),
        );
    }
    (id, bytes)
}

fn open_reading(s: &mut App, id: &str) {
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        id,
    );
    crate::panes::ask_dialog::set_reading(s, Some(0), None);
}

#[test]
fn a_declared_pdf_type_with_parameters_opens_the_preview_on_the_readers_own_bytes() {
    let renderer = pdf_scenes::renderer(State::Page);
    let mut rt = window_of(SIZE);
    let mut held = None;
    rt.update({
        let renderer = renderer.clone();
        |s, _| {
            s.pdf.install(renderer);
            let (id, bytes) = ask_with(s, "Walkthrough", "application/pdf; charset=binary", None);
            held = Some(bytes);
            open_reading(s, &id);
        }
    });
    until(&mut rt, "the preview's first page", |rt| {
        page_rect(rt, 0).is_some()
    });
    let held = held.unwrap();
    assert!(
        Arc::ptr_eq(&preview(&rt).unwrap().bytes, &held),
        "the preview shares the bytes the reader read, uncopied"
    );
}

#[test]
fn a_stored_pdf_keeps_the_declared_type_when_the_byte_read_is_generic() {
    let mut rt = window_of(SIZE);
    rt.update(|s, tx| {
        s.pdf.install(pdf_scenes::renderer(State::Page));
        let bytes = Arc::new(b"%PDF-1.7\0 document".to_vec());
        let id = "art_pdf_without_suffix";
        crate::panes::document::sample_artifact(
            s,
            id,
            described("Notes", "application/pdf; name=notes", bytes.len()),
            stored("application/octet-stream", &bytes),
        );
        crate::panes::document::open(s, Document::Artifact { id: id.into() }, Some(tx));
    });
    until(&mut rt, "the PDF from the artifact's description", |rt| {
        page_rect(rt, 0).is_some()
    });
}

#[test]
fn a_file_named_pdf_opens_the_preview_whatever_its_declared_type_and_other_files_dont() {
    for (name, mime, pdf) in [
        ("walkthrough.PDF", "application/octet-stream", true),
        ("walkthrough", "application/pdf", true),
        ("walkthrough.bin", "application/octet-stream", false),
    ] {
        let renderer = pdf_scenes::renderer(State::Page);
        let mut rt = window_of(SIZE);
        rt.update({
            let renderer = renderer.clone();
            move |s, _| {
                s.pdf.install(renderer);
                crate::panes::document::open(
                    s,
                    Document::Held {
                        known: None,
                        name: name.into(),
                        mime: mime.into(),
                        bytes: Arc::from(&b"%PDF-1.7\0 held"[..]),
                    },
                    None,
                );
            }
        });
        settle(&mut rt, 4);
        if pdf {
            until(&mut rt, name, |rt| page_rect(rt, 0).is_some());
        } else {
            assert!(preview(&rt).is_none(), "{name}");
            assert!(shows(
                &rt,
                "This file, 14 B, isn\u{2019}t text this app can show."
            ));
            assert_eq!(renderer.viewers(), 0);
        }
    }
}

#[test]
fn an_attached_pdf_stays_a_chip_and_asks_the_renderer_nothing_until_it_is_opened() {
    let renderer = pdf_scenes::renderer(State::Page);
    let mut rt = window_of(SIZE);
    rt.update({
        let renderer = renderer.clone();
        move |s, _| {
            s.pdf.install(renderer);
            let id = pdf_scenes::ask(s);
            crate::panes::ask_dialog::open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &id,
            );
        }
    });
    settle(&mut rt, 6);
    let chip = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(TITLE) && !e.exiting)
        .map(|e| e.rect)
        .expect("the attached PDF is a chip in the ask");
    assert!(chip[3] < 60., "a chip, not a preview: {chip:?}");
    assert_eq!(renderer.viewers(), 0, "nothing asked of the renderer");
    assert!(preview(&rt).is_none());
    click(&mut rt, chip);
    until(&mut rt, "the chip opens the preview", |rt| {
        page_rect(rt, 0).is_some()
    });
    assert_eq!(renderer.viewers(), 1);
}

/// Opens the attached PDF, with an earlier version, read by `renderer`, and
/// waits until it shows `ready`.
fn versions_window(renderer: &Scripted, ready: &str) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update({
        let renderer = renderer.clone();
        move |s, _| {
            s.pdf.install(renderer);
            s.documents.outside = Some(Vec::new());
            let (id, _) = ask_with(s, TITLE, "application/pdf", Some("art_pdf_first"));
            open_reading(s, &id);
        }
    });
    let ready = ready.to_owned();
    until(&mut rt, &ready, |rt| {
        if ready.is_empty() {
            page_rect(rt, 0).is_some()
        } else {
            shows(rt, &ready)
        }
    });
    rt
}

#[test]
fn earlier_versions_and_open_in_work_whether_the_preview_shows_pages_or_fails() {
    for (script, ready) in [
        (
            Script::Pages {
                sizes: vec![(612., 792.); 3],
                broken: Default::default(),
            },
            "",
        ),
        (Script::Damaged, words::file_failed(true)),
        (Script::Missing, words::UNAVAILABLE),
    ] {
        let renderer = Scripted::new(script, true);
        let mut rt = versions_window(&renderer, ready);
        let case = format!("{ready:?}");
        let first = key_of(&rt);
        // The earlier version opens in its own, new preview.
        let older = rect_of(&rt, "reader-version-0").expect("the earlier version's chip");
        click(&mut rt, older);
        until(&mut rt, &case, |rt| {
            preview(rt).is_some_and(|p| p.key != first)
        });
        if ready.is_empty() {
            until(&mut rt, &case, |rt| page_rect(rt, 0).is_some());
        } else {
            until(&mut rt, &case, |rt| shows(rt, ready));
        }
        // Open in… still offers the apps that open the file.
        let open_in = labelled(&rt, FileCommand::OpenIn.label()).expect("Open in…");
        click(&mut rt, open_in);
        assert_eq!(
            rt.state.documents.outside.as_deref(),
            Some(&[Action::File(FileCommand::OpenIn, None)][..]),
            "{case}"
        );
        assert!(
            rect_of(&rt, "reader-version-1").is_some(),
            "{case}: back is offered"
        );
    }
}
