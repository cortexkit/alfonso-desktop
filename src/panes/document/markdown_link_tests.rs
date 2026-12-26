use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{Body, Reply, active, find, open_link};
use crate::{
    screen_tests::{click, rect_of, window_of},
    state::App,
};

const PATH: &str = "/Work/transcript.md";
const FORMATTED_TAB: &str = "document-face-Formatted";
const SOURCE_TAB: &str = "document-face-Source";
const LINK_MARK: &str = "document-linked-lines";

fn reader(text: String) -> Runtime<App> {
    let mut rt = window_of((1250., 850.));
    rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        s.documents
            .samples
            .insert(PATH.into(), Reply::File(text.into_bytes().into()));
    });
    rt
}

fn open(rt: &mut Runtime<App>, location: &str) {
    open_href(rt, format!("{PATH}:{location}"));
}

fn open_href(rt: &mut Runtime<App>, href: String) {
    rt.update(move |s, tx| open_link(s, &href, Default::default(), None, tx));
    let until = Instant::now() + Duration::from_secs(5);
    while active(&rt.state, crate::state::FIRST)
        .is_some_and(|view| matches!(view.body, Body::Reading))
    {
        assert!(
            Instant::now() < until,
            "the transcript did not finish opening"
        );
        rt.frame(0.);
    }
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn linked_block_at_top(rt: &Runtime<App>, expected: &str) {
    let scroll = rect_of(rt, find::MARKDOWN_SCROLL).unwrap_or_else(|| panic!("{expected}"));
    let block = rect_of(rt, find::LINK_BLOCK).expect("the block holding the named line is drawn");
    assert!(
        (block[1] - scroll[1]).abs() <= 1.,
        "linked block y={} should be at the reader's top y={}",
        block[1],
        scroll[1]
    );
}

fn visible_link_marks(rt: &Runtime<App>) -> usize {
    rt.elements()
        .iter()
        .filter(|el| {
            el.key.as_deref() == Some(LINK_MARK) && el.role == "mark" && el.visible[3] > 0.
        })
        .count()
}

#[test]
fn markdown_link_opens_formatted_at_the_mark_and_switches_at_the_same_line() {
    let mut rt = reader(format!(
        "{}- Start of the list\n- Linked first word\n- Linked second word\n",
        "Earlier message.\n\n".repeat(200)
    ));
    open(&mut rt, "402-403");
    linked_block_at_top(&rt, "the link must open formatted Markdown");
    assert_eq!(
        visible_link_marks(&rt),
        2,
        "both linked list items are marked"
    );

    let source = rect_of(&rt, SOURCE_TAB).expect("Source tab");
    click(&mut rt, source);
    rt.frame(0.);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some("source-line-402") && el.visible[3] > 0.),
        "the same linked line is visible in Source"
    );
    assert_eq!(visible_link_marks(&rt), 0);

    rt.update(|_, tx| tx.focus(crate::dialog::SURFACE, false));
    for _ in 0..12 {
        key(&mut rt, Key::Tab, Mods::default());
        if rt
            .elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(FORMATTED_TAB) && el.focused)
        {
            break;
        }
    }
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(FORMATTED_TAB) && el.focused),
        "Formatted is reachable by Tab"
    );
    key(&mut rt, Key::Text(" ".into()), Mods::default());
    linked_block_at_top(&rt, "Space on the Formatted tab must return to Markdown");
    assert_eq!(
        visible_link_marks(&rt),
        0,
        "switching views clears the link mark"
    );

    open(&mut rt, "402");
    assert_eq!(visible_link_marks(&rt), 1);
    key(
        &mut rt,
        Key::Command('f'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert!(rect_of(&rt, "document-find-field").is_some());
    assert_eq!(
        visible_link_marks(&rt),
        0,
        "opening find clears the link mark"
    );
}

#[test]
fn markdown_link_after_front_matter_lands_on_the_named_block() {
    let mut rt = reader(format!(
        "---\r\ntitle: Élan\r\nexample: |\r\n  ```\r\n---\r\n{}# The linked heading\n",
        "Earlier message.\n\n".repeat(60)
    ));
    open(&mut rt, "126");
    linked_block_at_top(&rt, "a line below front matter must open in Formatted");
    assert_eq!(visible_link_marks(&rt), 1);
    assert!(
        rt.elements().iter().any(|el| {
            el.text.as_deref() == Some("The linked heading")
                && el.path.split('/').any(|key| key == find::LINK_BLOCK)
                && el.visible[3] > 0.
        }),
        "the visible mark belongs to the linked heading"
    );

    // The second link opens the same file again over the first reader,
    // which stays drawn underneath, dimmed: only the open one is checked.
    open(&mut rt, "2");
    assert!(!in_open_dialog(&rt, find::MARKDOWN_SCROLL));
    assert!(in_open_dialog(&rt, "source-line-2"));
}

/// Whether an element keyed `key` is drawn in the open dialog, the highest
/// of the window's dialog levels, and not in one it covers.
fn in_open_dialog(rt: &Runtime<App>, key: &str) -> bool {
    let level = |path: &str| {
        path.split('/')
            .filter_map(|part| part.strip_prefix("dialog-level-"))
            .find_map(|n| n.parse::<usize>().ok())
    };
    let top = rt.elements().iter().filter_map(|el| level(&el.path)).max();
    rt.elements()
        .iter()
        .any(|el| !el.exiting && el.key.as_deref() == Some(key) && level(&el.path) == top)
}

#[test]
fn markdown_link_to_a_comment_opens_source_at_the_named_line() {
    let mut rt = reader(format!(
        "{}<!-- not part of the reading -->\n\nLast message.\n",
        "Earlier message.\n\n".repeat(40)
    ));
    open(&mut rt, "81");
    assert!(rect_of(&rt, find::MARKDOWN_SCROLL).is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some("source-line-81") && el.visible[3] > 0.)
    );
    assert!(rect_of(&rt, FORMATTED_TAB).is_some());
}

#[test]
fn markdown_link_to_a_list_split_by_rune_keeps_its_paragraph_anchor() {
    let mut rt = reader(format!(
        "{}More detail\n4. Linked item.\n5. Another item.\n",
        "Earlier message.\n\n".repeat(80)
    ));
    open(&mut rt, "162");
    linked_block_at_top(&rt, "the numbered continuation must open formatted");
    let block = rect_of(&rt, find::LINK_BLOCK).unwrap();
    let mark = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(LINK_MARK) && el.role == "mark" && el.visible[3] > 0.)
        .expect("the linked number's text remains marked");
    assert!(
        mark.rect[1] > block[1] + 1.,
        "the mark is below the paragraph anchor"
    );
    assert!(
        !mark.path.split('/').any(|key| key == find::LINK_BLOCK),
        "Rune renders the numbered continuation in a separate block"
    );
}

#[cfg(not(debug_assertions))]
pub(super) mod timing {
    use std::{cell::Cell, time::Instant};

    pub(crate) enum Stage {
        Parsing,
        Parsed,
        Building,
        Built,
    }

    thread_local! {
        pub(super) static PROFILE: Cell<Option<[Option<Instant>; 4]>> = const { Cell::new(None) };
    }

    // Measure only the first draw of the linked trial, not ordinary release tests.
    pub(crate) fn checkpoint(stage: Stage) {
        let Some(mut times) = PROFILE.get() else {
            return;
        };
        times[stage as usize].get_or_insert_with(Instant::now);
        PROFILE.set(Some(times));
    }
}

#[test]
#[cfg(not(debug_assertions))]
fn markdown_link_times_opening_a_transcript_near_the_end() {
    let step = "## Agent update\n\nThe reader checks the saved transcript and compares the results with the earlier run before reporting which steps are complete.\n\n| Stage | Result |\n| --- | --- |\n| Review | Finished |\n| Comparison | Waiting |\n\n```text\nPreparing the next update.\nThe transcript is ready to read.\n```\n\n";
    let mut text = step.repeat(600_000 / step.len());
    let line = text.lines().count() + 1;
    let blocks = 4 * (text.len() / step.len()) + 1;
    text.push_str("The last checked line.\n");
    let bytes = text.len();
    for (name, href) in [
        // A range ending past the 50,000-line limit opens the numbered view
        // at its first line, without running the Markdown parser.
        ("Source at linked line", format!("{PATH}:{line}-50001")),
        ("Formatted without a line", PATH.into()),
        ("Formatted at linked line", format!("{PATH}:{line}")),
    ] {
        let text = text.clone();
        // Rune caches Markdown per thread. Start each trial with a cold document cache.
        std::thread::spawn(move || {
            let mut rt = reader(text);
            let linked = name == "Formatted at linked line";
            if linked {
                timing::PROFILE.set(Some([None; 4]));
            }
            let start = Instant::now();
            open_href(&mut rt, href);
            let drawn = Instant::now();
            let time = drawn.duration_since(start).as_secs_f64() * 1_000.;
            if linked {
                linked_block_at_top(&rt, "the transcript must open formatted");
                assert_eq!(visible_link_marks(&rt), 1);
                let [parsing, parsed, building, built] = timing::PROFILE.take().unwrap();
                let ms = |start: Option<Instant>, end: Option<Instant>| {
                    end.unwrap().duration_since(start.unwrap()).as_secs_f64() * 1_000.
                };
                eprintln!("Markdown link profile: parse and map {:.1} ms, build elements {:.1} ms, commit and layout through first frame {:.1} ms", ms(parsing, parsed), ms(building, built), ms(built, Some(drawn)));
            } else if name == "Source at linked line" {
                let named = format!("source-line-{line}");
                assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(&named) && e.visible[3] > 0.));
            } else {
                assert!(rect_of(&rt, find::MARKDOWN_SCROLL).is_some());
                assert!(rect_of(&rt, find::LINK_BLOCK).is_none());
            }
            eprintln!("Markdown link first draw ({name}): {time:.1} ms, {bytes} bytes, {blocks} blocks, target line {line}");
        }).join().expect("transcript timing trial");
    }
}
