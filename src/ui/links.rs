//! The links in the app's Markdown texts, the same in each: resting the
//! pointer on one shows where it leads, a right click offers to open it or to
//! copy its address, and one whose words name another place than its own asks
//! before it opens. Core tells what a link's words say
//! (`alfonso_core::link_text`).
//!
//! Rune has a menu for links of its own, which stays off: it opens the browser
//! and writes the clipboard by itself, also in a window that a script drives.
//! The commands here go through the app's own functions, which do neither
//! there.

use std::collections::HashMap;
use std::rc::Rc;

use alfonso_core::link_text::{self, COPY_LINK, Misled, OPEN_LINK};
use alfonso_core::links::{self, Target};
use alfonso_core::menus::{COPY, Row};
use rune::Tx;
use rune_kit::markdown::{Block, Dialect, Inline, Markdown, parse_cached_with};
use rune_kit::{InputEdit, InputTransform};

use crate::menu::{Item, Opened, selection};
use crate::state::{App, Which};

type Open = Rc<dyn Fn(&mut App, &str, &mut Tx)>;

/// The link the pointer rests on, for a menu that opens there.
#[derive(Clone)]
pub(crate) struct Hovered {
    href: String,
    /// The part of it under the pointer: x, y, width and height.
    rect: [f32; 4],
    press: Press,
}

/// What a press on a link of one text does.
#[derive(Clone)]
struct Press {
    /// The words of the text's links, by where they lead.
    said: Rc<HashMap<String, Vec<String>>>,
    open: Open,
}

impl Press {
    /// Opens the link to `href`, or asks first.
    fn go(&self, s: &mut App, href: &str, tx: &mut Tx) {
        match self.misled(href) {
            Some(misled) => {
                let (open, href) = (self.open.clone(), href.to_owned());
                crate::dialog::link_question::ask(s, misled, move |s, tx| open(s, &href, tx), tx);
            }
            None => (self.open)(s, href, tx),
        }
    }

    fn misled(&self, href: &str) -> Option<Misled> {
        let texts = self.said.get(href)?;
        texts.iter().find_map(|text| link_text::misled(text, href))
    }
}

/// `markdown`, made from `source`, with its links opened by `open`. `folder`
/// is the one that a relative link starts from. For a text inside something
/// with a menu of its own, which then has the commands of the link it was
/// opened on.
pub(crate) fn linked(
    s: &App,
    markdown: Markdown,
    source: &str,
    folder: Option<&str>,
    open: impl Fn(&mut App, &str, &mut Tx) + 'static,
) -> Markdown {
    let press = Press {
        said: Rc::new(said(source)),
        open: Rc::new(open),
    };
    let tips = tips(s, &press.said, folder);
    let mut key: Vec<_> = tips
        .iter()
        .map(|(href, tip)| (href.clone(), tip.clone()))
        .collect();
    key.sort_unstable();
    let hovered = press.clone();
    markdown
        .link_menu(false)
        .link_help(move |href| tips.get(href).cloned())
        .link_help_key(key)
        .on_link_hover(move |s: &mut App, href: Option<&str>, rect, tx| {
            let at = href.zip(rect).map(|(href, rect)| Hovered {
                href: href.to_owned(),
                rect,
                press: hovered.clone(),
            });
            s.windows.get_mut(tx.window_key()).hovered_link = at;
            // Nothing drawn reads it.
            tx.live_only();
        })
        .on_link_tx(move |s: &mut App, href, tx| press.go(s, href, tx))
}

/// [`linked`] for a text with no menu around it: a right click on a link opens
/// one with the link's commands, and Copy while words are selected.
pub(crate) fn linked_alone(
    s: &App,
    markdown: Markdown,
    source: &str,
    folder: Option<&str>,
    open: impl Fn(&mut App, &str, &mut Tx) + 'static,
) -> Markdown {
    linked(s, markdown, source, folder, open).on_link_secondary(
        |s: &mut App, _: &str, point, tx| {
            let copy = selection(tx).map(|words| Row::Command(Item::copy(COPY, words)));
            Opened::show_at(s, tx, point, "Link commands", copy, |item| item);
        },
    )
}

/// Follows a link that says `text` and leads to `href`, as a press on it does:
/// for a key that reached it without a pointer.
pub(crate) fn follow(
    s: &mut App,
    text: &str,
    href: &str,
    open: impl FnOnce(&mut App, &mut Tx) + 'static,
    tx: &mut Tx,
) {
    match link_text::misled(text, href) {
        Some(misled) => crate::dialog::link_question::ask(s, misled, open, tx),
        None => open(s, tx),
    }
}

/// Has the code in a text show the characters that turn the direction of the
/// words round, which would otherwise show code in another order than it runs.
pub(crate) fn shown_code() -> InputTransform {
    InputTransform::new(|source| {
        let marks = link_text::turned_in_code(source);
        let edits = marks.into_iter();
        edits
            .map(|(range, shown)| InputEdit::new(range, shown))
            .collect()
    })
}

/// The commands of the link under `point`, for a menu that opens there.
pub(crate) fn commands_at(s: &App, which: impl Which, [x, y]: [f32; 2]) -> Vec<Item> {
    let Some(at) = &s.windows.get(which).hovered_link else {
        return Vec::new();
    };
    let [left, top, width, height] = at.rect;
    if !(left..=left + width).contains(&x) || !(top..=top + height).contains(&y) {
        return Vec::new();
    }
    let (press, href) = (at.press.clone(), at.href.clone());
    let mut items = vec![Item::action(OPEN_LINK, move |s, tx| {
        press.go(s, &href, tx);
    })];
    // The address of a place in the app means nothing outside it.
    if link_text::goes_out(&at.href) {
        items.push(Item::copy(COPY_LINK, at.href.clone()));
    }
    items
}

/// The words of the links in `source`, by where they lead. Without a bracket
/// every link is an address by itself, whose words are where it leads.
fn said(source: &str) -> HashMap<String, Vec<String>> {
    let mut said = HashMap::new();
    if source.contains('[') && source.contains(']') {
        let dialect = Dialect::new().html_as_text(true);
        walk(&parse_cached_with(source, dialect), &mut said);
    }
    said
}

fn walk(blocks: &[Block], said: &mut HashMap<String, Vec<String>>) {
    for block in blocks {
        match block {
            Block::Para(line) | Block::Heading(_, line) => note(line, said),
            Block::List { items, .. } => items.iter().for_each(|item| walk(item, said)),
            Block::Quote(blocks) => walk(blocks, said),
            Block::Table(table) => {
                let cells = table.head.iter().chain(table.rows.iter().flatten());
                cells.for_each(|cell| note(cell, said));
            }
            Block::Code(_)
            | Block::Rule
            | Block::Diff(_)
            | Block::Mermaid(_)
            | Block::Image { .. } => {}
        }
    }
}

fn note(line: &Inline, said: &mut HashMap<String, Vec<String>>) {
    for (start, end, href) in &line.links {
        if let Some(words) = line.text.get(*start..*end) {
            let texts = said.entry(href.clone()).or_default();
            texts.push(words.to_owned());
        }
    }
}

/// The tip of each link whose words aren't all of where it leads.
fn tips(
    s: &App,
    said: &HashMap<String, Vec<String>>,
    folder: Option<&str>,
) -> HashMap<String, String> {
    said.iter()
        .filter(|(href, texts)| !texts.iter().all(|text| link_text::says_all(text, href)))
        .filter_map(|(href, _)| {
            let target = folder
                .and_then(|folder| links::beside(href, folder))
                .unwrap_or_else(|| links::target(href));
            let tip = link_text::tip(href, &target, |_| name(s, &target))?;
            Some((href.clone(), tip))
        })
        .collect()
}

/// What the app calls the question, the artifact or the work `target` is,
/// where it holds it.
fn name(s: &App, target: &Target) -> Option<String> {
    match target {
        Target::Ask(id) => {
            let ask = s.model.asks.iter().find(|ask| ask.id == *id)?;
            Some(ask.q.clone())
        }
        Target::Artifact(id) => {
            let mut rows = s.data.artifacts.by_agent.values().flat_map(|one| &one.rows);
            rows.find(|row| row.id == *id).map(|row| row.title.clone())
        }
        Target::Work(id) => {
            let mut work = s.model.work.values().flatten();
            work.find(|work| work.id == *id)
                .map(|work| work.title.clone())
        }
        _ => None,
    }
}
