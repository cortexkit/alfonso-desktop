//! A binding a test supplies in place of a page's own, for one pane of one
//! window, and what the Chat pane does with it.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::views::{Component, Extent, Node, row};
use rune::{El, Key, KeyEvent, Mods, Runtime};

use super::{ChatBinding, Owner};
use crate::chat::levels::{Detail, Level, ResolvedDetail, Width};
use crate::screen_tests::{click, rect_of, settle, window_starting};
use crate::shown::Shown;
use crate::state::{App, FIRST, InWindow, WindowId};
use crate::ui::{REGULAR, label};

thread_local! {
    /// The binding a test supplies, with the window and pane it is for.
    static SUPPLIED: RefCell<Option<(WindowId, u64, ChatBinding)>> = const { RefCell::new(None) };
}

/// The binding a test supplied for pane `pane` of the window `window`, if
/// it supplied one for exactly that pane.
pub(super) fn supplied(window: WindowId, pane: u64) -> Option<ChatBinding> {
    SUPPLIED.with_borrow(|held| {
        held.as_ref()
            .filter(|(at, id, _)| *at == window && *id == pane)
            .map(|(_, _, binding)| binding.clone())
    })
}

/// Supplies a binding for one pane of one window while it lives, and puts
/// back whatever was supplied before when it is dropped, also when the test
/// fails part way.
struct Supply {
    before: Option<(WindowId, u64, ChatBinding)>,
}

impl Supply {
    fn new(window: WindowId, pane: u64, binding: ChatBinding) -> Self {
        Self {
            before: SUPPLIED.replace(Some((window, pane, binding))),
        }
    }
}

impl Drop for Supply {
    fn drop(&mut self) {
        SUPPLIED.set(self.before.take());
    }
}

const NAME: &str = "Supplied session";
const LABEL: &str = "supplied-label";
const TRAILING: &str = "supplied-trailing";
/// The pane the test binds, and the ordinary one beside it reading the
/// same Alfonso.
const BOUND: u64 = 2;
const ORDINARY: u64 = 3;

/// An owner keeping the chat's level and width in a cell of its own, whose
/// reads and writes Rune follows as it does the app's own.
struct Own {
    pane: u64,
    detail: Rc<RefCell<Shown<Detail>>>,
}

impl Owner for Own {
    fn drawn(&self, _: &App, _: WindowId) -> ResolvedDetail {
        let chosen = **self.detail.borrow();
        ResolvedDetail {
            level: chosen.level.unwrap_or(Level::Work),
            width: chosen.width,
        }
    }

    fn chosen(&self, _: &App, _: WindowId) -> Detail {
        **self.detail.borrow()
    }

    fn choose(&self, _: &mut App, _: WindowId, detail: Detail) {
        **self.detail.borrow_mut() = detail;
    }

    fn described(&self, s: &App, window: WindowId) -> Option<(String, Level)> {
        Some((NAME.into(), self.drawn(s, window).level))
    }

    fn shown(&self, s: &App, window: WindowId) -> bool {
        s.shown_panes(window)
            .contains(&(self.pane, Component::Chat))
    }

    fn label(&self, s: &InWindow) -> Option<El> {
        Some(label(NAME, 11., REGULAR, s.palette.ink_3).key(LABEL))
    }

    fn trailing(&self, _: &InWindow) -> Option<El> {
        Some(
            rune::el()
                .key(TRAILING)
                .role("button")
                .label("Supplied action")
                .focusable(true)
                .size(24., 24.),
        )
    }
}

/// A Chat pane at the level Everything, with `tabs` if it has any. The
/// supplied binding starts elsewhere, so a choice that reached the page or
/// a control that read it would show.
fn chat(pane: u64, tabs: Vec<Component>) -> Node {
    Node::Pane {
        id: pane,
        component: Component::Chat,
        tabs,
        chat_detail: Some(Detail {
            level: Some(Level::Everything),
            width: Width::default(),
        }),
    }
}

/// Where the views and chat-level files are kept for one test, so that
/// what it saves can be read back. The folder goes when the test ends.
struct Files(std::path::PathBuf);

impl Files {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "alfonso-chat-binding-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn open(&self, s: &mut App) {
        let (file, _) = crate::views::ViewsFile::open(Some(&self.0), false);
        *s.views_file = file;
        let (file, saved) = crate::chat::settings::File::open(Some(&self.0));
        *s.chat_levels_file = file;
        *s.chat_levels = saved;
    }

    /// What each file holds now: none for a file not written.
    fn saved(&self) -> [Option<Vec<u8>>; 2] {
        ["views.json", "chat-levels.json"].map(|file| std::fs::read(self.0.join(file)).ok())
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A window showing one Alfonso in two Chat panes side by side, the left
/// one ([`BOUND`]) bound by the test from before the window's first frame,
/// optionally with a second tab, and the right one ([`ORDINARY`]) by the
/// page. Returns the window, the supply, which must live as long as the
/// window, and the cell the supplied binding keeps its choice in.
fn bound_window(
    files: &Files,
    tabs: Vec<Component>,
) -> (Runtime<App>, Supply, Rc<RefCell<Shown<Detail>>>) {
    let held = Rc::new(RefCell::new(Shown::new(Detail {
        level: Some(Level::Conversation),
        width: Width::default(),
    })));
    let mut supply = None;
    let mut rt = window_starting((1728., 1080.), |s| {
        files.open(s);
        let binding = ChatBinding::new(Own {
            pane: BOUND,
            detail: held.clone(),
        });
        supply = Some(Supply::new(s.windows.first_id(), BOUND, binding));
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        s.show_alone(agent);
        let chats = row(vec![
            (chat(BOUND, tabs), Extent::Fr(1.)),
            (chat(ORDINARY, Vec::new()), Extent::Fr(1.)),
        ]);
        s.edit_shown(|page| page.edit_root(|root| *root.group_mut(1).unwrap().1 = chats));
        // As a layout the person reshaped, which the views file keeps whole.
        s.edit_shown(|page| page.install_root(page.root.clone(), true));
    });
    settle(&mut rt, 8);
    (rt, supply.unwrap(), held)
}

/// The place of the element keyed `key` inside pane `pane`.
fn in_pane(rt: &Runtime<App>, pane: u64, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key.as_deref() == Some(key)
                && e.path.contains(&format!("/pane-{pane}/"))
        })
        .unwrap_or_else(|| panic!("pane {pane} draws no {key}"))
        .rect
}

/// The place of the pane's title words, `words`.
fn words_in_pane(rt: &Runtime<App>, pane: u64, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.text.as_deref() == Some(words)
                && e.path.contains(&format!("/pane-{pane}/"))
        })
        .unwrap_or_else(|| panic!("pane {pane} draws no {words:?}"))
        .rect
}

fn page_detail(rt: &Runtime<App>, pane: u64) -> Option<Detail> {
    rt.state.view_of(FIRST).root.chat_detail(pane)
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Checks that the owner's label stands in pane `BOUND`'s header after
/// `title` and before the detail control, and its control after the
/// detail control, all on the header's line.
fn assert_header_order(rt: &Runtime<App>, title: [f32; 4]) {
    let label = in_pane(rt, BOUND, LABEL);
    let detail = in_pane(rt, BOUND, &format!("chat-detail-anchor-{BOUND}"));
    let trailing = in_pane(rt, BOUND, TRAILING);
    let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.;
    assert!(
        label[0] >= title[0] + title[2],
        "the label {label:?} stands before the title {title:?}"
    );
    assert!(
        detail[0] >= label[0] + label[2],
        "the detail control {detail:?} stands before the label {label:?}"
    );
    assert!(
        trailing[0] >= detail[0] + detail[2],
        "the owner's control {trailing:?} stands before the detail control {detail:?}"
    );
    for part in [label, detail, trailing] {
        assert!(
            (middle(part) - middle(title)).abs() < 4.,
            "{part:?} is off the header's line through {title:?}"
        );
    }
}

#[test]
fn a_supplied_binding_puts_its_label_after_the_title_and_its_control_after_the_detail_control() {
    let files = Files::new();
    let (rt, _supply, _) = bound_window(&files, Vec::new());
    let title = words_in_pane(&rt, BOUND, &Component::Chat.title().to_uppercase());
    assert_header_order(&rt, title);
    // The page's own pane beside it adds nothing to its header.
    assert!(
        rt.elements().iter().all(|e| e.exiting
            || !e.path.contains(&format!("/pane-{ORDINARY}/"))
            || !matches!(e.key.as_deref(), Some(LABEL | TRAILING))),
        "the ordinary pane drew the supplied binding's header"
    );
    in_pane(&rt, ORDINARY, &format!("chat-detail-anchor-{ORDINARY}"));
}

#[test]
fn a_supplied_binding_puts_its_label_after_the_tabs() {
    let files = Files::new();
    let (rt, _supply, _) = bound_window(&files, vec![Component::Chat, Component::ContextMap]);
    let tabs = in_pane(&rt, BOUND, &format!("tabs-{BOUND}"));
    assert_header_order(&rt, tabs);
}

#[test]
fn level_and_width_changes_reach_only_the_supplied_binding() {
    let files = Files::new();
    let (mut rt, _supply, held) = bound_window(&files, Vec::new());
    let saved = files.saved();
    let page = |rt: &Runtime<App>| [page_detail(rt, BOUND), page_detail(rt, ORDINARY)];
    let before = page(&rt);
    let chosen = || **held.borrow();

    // A level dot in the header.
    let dot = in_pane(&rt, BOUND, "level-activity");
    click(&mut rt, dot);
    settle(&mut rt, 3);
    assert_eq!(chosen().level, Some(Level::Activity));
    // The pane's own level key.
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(BOUND), true));
    settle(&mut rt, 2);
    key(&mut rt, Key::Text("4".into()));
    assert_eq!(chosen().level, Some(Level::Everything));
    // The panel the pane's key opens names the supplied chat, and its
    // level arrows and width choice go to the binding too.
    key(&mut rt, Key::Text("d".into()));
    assert!(rect_of(&rt, "chat-detail-panel").is_some());
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.path.contains("/chat-detail-panel/")
            && e.text.as_deref().is_some_and(|text| text.contains(NAME))),
        "the panel does not describe the supplied chat"
    );
    key(&mut rt, Key::Left);
    assert_eq!(chosen().level, Some(Level::Work));
    let wide = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("/chat-detail-Width/") && e.label.as_deref() == Some("Wide"))
        .expect("the Wide segment is drawn");
    click(&mut rt, wide.rect);
    settle(&mut rt, 3);
    assert_eq!(chosen().width, Width::Wide);
    // The header's control follows the binding, not the page.
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, "chat-detail-panel").is_none());
    let picked = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key.as_deref() == Some("chat-detail-open")
                && e.path.contains(&format!("/pane-{BOUND}/"))
        })
        .is_some_and(|open| {
            rt.elements().iter().any(|e| {
                e.path.starts_with(&open.path)
                    && e.text.as_deref()
                        == Some(Level::Work.name(sentences::Language::English).as_str())
            })
        });
    assert!(
        picked,
        "the header's control does not name the binding's level"
    );

    assert_eq!(
        page(&rt),
        before,
        "a change through the binding edited the page"
    );
    assert_eq!(
        files.saved(),
        saved,
        "a change through the binding was saved"
    );

    // The page's own pane beside it still keeps its level on the page.
    let dot = in_pane(&rt, ORDINARY, "level-activity");
    click(&mut rt, dot);
    settle(&mut rt, 3);
    assert_eq!(
        page_detail(&rt, ORDINARY).and_then(|detail| detail.level),
        Some(Level::Activity)
    );
    assert_eq!(page_detail(&rt, BOUND), before[0]);
    assert_eq!(chosen().level, Some(Level::Work));
    assert_ne!(
        files.saved()[0],
        saved[0],
        "the page's own change was not saved"
    );
}
