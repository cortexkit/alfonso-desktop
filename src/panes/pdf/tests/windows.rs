//! Two windows on one PDF, and the ask around a preview.

use std::sync::Arc;
use std::time::Instant;

use alfonso_core::history::Document;
use alfonso_core::panes::pdf::preview as words;
use alfonso_core::wire::artifacts::{Content, Described};
use rune::{Key, Runtime};

use super::{PLAIN, ask_window, press, shows, until};
use crate::panes::document::pdf_scenes::{self, State};
use crate::panes::pdf::draw::paper_key;
use crate::panes::pdf::transport::{Script, Scripted};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle};
use crate::state::App;

const ARTIFACT: &str = "art_pdf_shared";

/// The page the preview in window `which` names, once it has its pages.
fn page_in(rt: &Runtime<App>, which: Option<&str>) -> Option<usize> {
    let preview = crate::panes::document::pdf_in(&rt.state, which)?;
    Some(preview.rules.view()?.page())
}

fn page_down_in(rt: &mut Runtime<App>, which: Option<&str>) {
    let key = crate::panes::document::pdf_in(&rt.state, which)
        .expect("a preview")
        .key;
    let step = |rt: &mut Runtime<App>| {
        rt.update(move |_, tx| crate::ui::focus(tx, paper_key(key)));
        rt.frame(0.);
        press(rt, Key::PageDown, PLAIN);
    };
    match which {
        None => step(rt),
        Some(window) => {
            rt.with_window(window, step).expect("the window is open");
        }
    }
}

#[test]
fn two_windows_on_the_same_pdf_keep_their_own_places() {
    let (mut rt, b) = two_windows();
    let renderer = pdf_scenes::renderer(State::Page);
    let bytes = Arc::new(b"%PDF-1.7 one file, two windows".to_vec());
    rt.update({
        let renderer = renderer.clone();
        let bytes = bytes.clone();
        move |s, tx| {
            s.pdf.install(renderer);
            crate::panes::document::sample_artifact(
                s,
                ARTIFACT,
                Described {
                    made_by: None,
                    kind: "file".into(),
                    title: "walkthrough.pdf".into(),
                    mime: "application/pdf".into(),
                    url: None,
                    byte_count: Some(bytes.len() as u64),
                    source_path: None,
                },
                Content::Bytes {
                    mime: "application/pdf".into(),
                    bytes,
                    sealed: true,
                    at: Instant::now(),
                },
            );
            crate::panes::document::open(
                s,
                Document::Artifact {
                    id: ARTIFACT.into(),
                },
                Some(tx),
            );
        }
    });
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::document::open(
            s,
            Document::Artifact {
                id: ARTIFACT.into(),
            },
            Some(tx),
        );
    });
    let b_key = Some(b.as_str());
    for _ in 0..40 {
        settle(&mut rt, 1);
        rt.with_window(&b, |rt| settle(rt, 1));
        if page_in(&rt, None).is_some() && page_in(&rt, b_key).is_some() {
            break;
        }
    }
    assert_eq!(
        (page_in(&rt, None), page_in(&rt, b_key)),
        (Some(0), Some(0))
    );
    assert_eq!(renderer.viewers(), 2, "each window has its own viewer");
    for _ in 0..3 {
        page_down_in(&mut rt, None);
    }
    rt.with_window(&b, |rt| settle(rt, 2));
    assert_eq!(
        (page_in(&rt, None), page_in(&rt, b_key)),
        (Some(3), Some(0))
    );
    page_down_in(&mut rt, b_key);
    settle(&mut rt, 2);
    assert_eq!(
        (page_in(&rt, None), page_in(&rt, b_key)),
        (Some(3), Some(1))
    );
}

#[test]
fn an_answer_being_written_survives_a_file_that_cant_be_shown_and_switching_files() {
    let renderer = Scripted::new(Script::Damaged, true);
    let mut rt = ask_window((1280., 800.), &renderer);
    until(&mut rt, "the file failure", |rt| {
        shows(rt, words::file_failed(true))
    });
    let field = rect_of(&rt, "ask-own-words").expect("the answer stays beside the file");
    click(&mut rt, field);
    press(&mut rt, Key::Text("Plant the peas first".into()), PLAIN);
    settle(&mut rt, 2);
    assert!(
        shows(&rt, "Plant the peas first"),
        "the words are in the field"
    );
    let next = rect_of(&rt, "next-file").expect("the next file");
    click(&mut rt, next);
    settle(&mut rt, 2);
    assert!(shows(&rt, "2 of 3"));
    let previous = rect_of(&rt, "previous-file").expect("the previous file");
    click(&mut rt, previous);
    until(&mut rt, "the PDF again", |rt| {
        shows(rt, words::file_failed(true))
    });
    assert!(shows(&rt, "Plant the peas first"), "the answer survived");
}

/// Where every element of the window outside the preview stands, by key.
fn around_the_preview(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let mut rects: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let key = e.key?;
            (!key.starts_with("pdf-")).then_some((key, e.rect))
        })
        .collect();
    rects.sort_by(|a, b| a.0.cmp(&b.0));
    rects
}

/// A turn of the wheel, `dx` and `dy` points, over the middle of the paper.
fn turn(rt: &mut Runtime<App>, dx: f32, dy: f32) {
    let [x, y, w, h] = super::paper_rect(rt).expect("the paper is drawn");
    rt.wheel_event(rune::WheelEvent::new(dx, dy).at(x + w / 2., y + h / 2.));
    rt.frame(0.);
    rt.frame(1. / 60.);
}

#[test]
fn a_wheel_the_pages_cannot_take_never_scrolls_the_ask_around_them() {
    let renderer = pdf_scenes::renderer(State::Page);
    let mut rt = ask_window((1280., 800.), &renderer);
    until(&mut rt, "the first page's picture", |rt| {
        super::preview(rt).is_some_and(|p| p.pictures.contains_key(&0))
            && super::page_rect(rt, 0).is_some()
    });
    settle(&mut rt, 2);
    let ask = around_the_preview(&rt);
    assert!(ask.len() > 10, "the ask is drawn around the preview");
    turn(&mut rt, 0., 60.);
    assert_eq!(around_the_preview(&rt), ask, "upward at the top");
    turn(&mut rt, 60., 0.);
    assert_eq!(around_the_preview(&rt), ask, "sideways at fit width");

    super::focus_paper(&mut rt);
    press(&mut rt, Key::End, PLAIN);
    let ask = around_the_preview(&rt);
    turn(&mut rt, 0., -60.);
    assert_eq!(around_the_preview(&rt), ask, "downward at the end");

    // Zoomed so the pages can pan: a mostly upright turn at the end, whose
    // slight sideways part could pan them, still moves nothing.
    press(&mut rt, Key::Text("+".into()), super::SHIFT);
    press(&mut rt, Key::Text("+".into()), super::SHIFT);
    press(&mut rt, Key::End, PLAIN);
    let ask = around_the_preview(&rt);
    let left = super::page_rect(&rt, 11).unwrap()[0];
    turn(&mut rt, -4., -60.);
    assert_eq!(
        around_the_preview(&rt),
        ask,
        "a mostly upright turn at the end"
    );
    assert_eq!(super::page_rect(&rt, 11).unwrap()[0], left, "no pan");
    // And a sideways turn past the pages' right edge.
    for _ in 0..40 {
        press(&mut rt, Key::Right, super::SHIFT);
    }
    let ask = around_the_preview(&rt);
    let left = super::page_rect(&rt, 11).unwrap()[0];
    turn(&mut rt, -60., 4.);
    assert_eq!(around_the_preview(&rt), ask, "sideways past the right edge");
    assert_eq!(super::page_rect(&rt, 11).unwrap()[0], left);
}
