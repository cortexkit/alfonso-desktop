//! Display components in the words of a reply. Ordinary Markdown, including
//! links and selection, still belongs to the same view as before.

use alfonso_core::panes::reply_text::{self, Block, Markdown, Media, Tone};
use rune::{Color, Cursor, El, TextStyle, Tx, col, el, text};
use rune_kit::markdown::Highlight;

use super::{Around, Said};
use crate::icons;
use crate::palette::Palette;
use crate::panes::document;
use crate::state::App;
use crate::ui::{
    self,
    scale::{RADIUS_CARD, RADIUS_CHIP, S2, S4, S6, S10, S12, S16, TEXT, TITLE},
};

pub(super) fn draw(said: &Said, a: &Around, body: TextStyle, width: f32) -> El {
    let s = a.s;
    let chat = a.key.to_owned();
    let link = move |s: &mut App, href: &str, tx: &mut Tx| {
        let origin = crate::chat::origin::of_chat(s, &chat, tx);
        document::open_link(s, href, origin, None, tx)
    };
    let live = said.rich.as_ref().is_some_and(|(_, live)| *live);
    let markdown = |source: String, block: usize, room: f32, more: More<'_>| {
        let style = ui::markdown_fonts(ui::markdown_style(s), body);
        let passage = format!("{}-{}-{block}", a.pane, said.id);
        let tables = || format!("reply-{passage}");
        let words = source.clone();
        ui::tables::with_tables(s, &words, tables, style, |style| {
            let id = format!("chat-diagram-{passage}");
            let prose = ui::reply_prose(s, source, link.clone());
            more(ui::with_diagrams(prose, style, room, id))
        })
    };
    let Some(blocks) = said.rich.as_ref().and_then(|(stamp, _)| {
        if live {
            a.stream.show(&said.id, &said.markdown, stamp)
        } else {
            reply_text::display(&said.markdown, stamp)
        }
    }) else {
        return markdown(said.markdown.clone(), 0, width, Box::new(|words| words));
    };
    let of = Shown {
        s,
        id: &said.id,
        body,
        width,
        live,
        selectable: true,
    };
    draw_blocks(&of, blocks, link.clone(), markdown)
}

/// What each part's Markdown takes on beside its own style.
pub(crate) type More<'a> = Box<dyn FnOnce(rune_kit::Markdown) -> rune_kit::Markdown + 'a>;

/// The text whose blocks are drawn.
pub(crate) struct Shown<'a> {
    pub(crate) s: &'a App,
    /// Names the text, so that each of its blocks keeps its place.
    pub(crate) id: &'a str,
    pub(crate) body: TextStyle,
    pub(crate) width: f32,
    /// More of it is still arriving.
    pub(crate) live: bool,
    pub(crate) selectable: bool,
}

/// `blocks` of one text below each other: its cards and callouts, and
/// `markdown` for the prose between them, which gets the source, the block's
/// place, the room it has and its highlights. `link` follows a web address.
pub(crate) fn draw_blocks(
    of: &Shown<'_>,
    blocks: Vec<Block>,
    link: impl Fn(&mut App, &str, &mut Tx) + Clone + 'static,
    markdown: impl Fn(String, usize, f32, More<'_>) -> El,
) -> El {
    let &Shown {
        s,
        id,
        body,
        width,
        live,
        selectable,
    } = of;
    let line = |words: String, font, ink| line(words, font, ink, selectable);
    let p = &s.palette;
    let prose = |part: Markdown, index, room| {
        let marks = part.decorations.into_iter().map(|style| {
            let ink = colour(p, style.tone);
            let highlight = Highlight::new().fg(p.in_words(ink));
            let highlight = if style.badge {
                highlight
                    .bg(ink.alpha(0.12))
                    .pad(S2)
                    .vpad(1.)
                    .radius(RADIUS_CHIP)
            } else {
                highlight.bg(ink.alpha(0.))
            };
            (style.bytes, highlight)
        });
        let more = Box::new(|words: rune_kit::Markdown| {
            words.link_targets(move |_| !live).highlights(marks)
        });
        markdown(part.source, index, room, more).selection_group(false)
    };
    let mut column = col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .selection_group(selectable);
    for (index, block) in blocks.into_iter().enumerate() {
        let child = match block {
            Block::Prose(part) => prose(part, index, width),
            Block::Media {
                kind,
                aspect,
                caption,
            } => {
                use crate::ui::icon;
                use crate::ui::scale::S24;
                let name = kind.name();
                let (glyph, waiting) = match kind {
                    Media::Map => (&icons::GLOBE, "Waiting for map details"),
                    Media::Chart => (&icons::CHART_LINE, "Waiting for chart details"),
                    Media::Image | Media::Gallery => (&icons::IMAGE, "Waiting for image details"),
                };
                let mut area = col().min_w(0.).w_full().gap(S4);
                // Only the stream is waiting for the completed component.
                // A stored reply has no pending fetch, even on first open.
                if live {
                    let h = kind.placeholder_height(width, S2, &aspect);
                    let skeleton = || {
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .h(h)
                            .radius(RADIUS_CARD)
                            .fill(p.ink.alpha(0.055))
                            .center()
                            .child(icon(glyph, S24, p.ink.alpha(0.23)))
                    };
                    area = area.child(
                        rune::row()
                            .gap(S2)
                            .w_full()
                            .label(waiting)
                            .child(skeleton())
                            .children((kind == Media::Gallery).then(skeleton)),
                    );
                } else {
                    area = area.child(
                        rune::row()
                            .gap(S6)
                            .items_center()
                            .child(icon(glyph, S16, p.ink_3))
                            .child(
                                text(format!("{name} unavailable"))
                                    .font(TEXT)
                                    .color(p.ink_2),
                            ),
                    );
                }
                area.children(line(caption, TEXT, p.ink_2))
            }
            Block::Callout {
                tone,
                title,
                description,
                body: content,
            } => {
                let ink = colour(p, tone);
                let inset = S12;
                col()
                    .w_full()
                    .min_w(0.)
                    .px(inset)
                    .py(S10)
                    .gap(S6)
                    .role("note")
                    .radius(RADIUS_CARD)
                    .fill(ink.alpha(0.08))
                    .child(el().pin(Some(0.), Some(0.), None, Some(0.)).w(S2).fill(ink))
                    .children(line(title, TITLE, p.in_words(ink)))
                    .children(line(description, body, p.ink))
                    .children(
                        (!content.source.is_empty())
                            .then(|| prose(content, index, width - 2. * inset)),
                    )
            }
            Block::Link {
                title,
                description,
                href,
            } => {
                // Never promote a card URL to a local document or app action.
                let web = matches!(
                    alfonso_core::links::target(&href),
                    alfonso_core::links::Target::Web(_)
                );
                let active = web && !live;
                let address = alfonso_core::visible_text::confirmation(&href);
                let sign = |glyph, size| web.then(|| ui::icon(glyph, size, p.ink_3));
                let mut card = rune::row()
                    .w_full()
                    .min_w(0.)
                    .px(S12)
                    .py(S10)
                    .gap(S12)
                    .items_center()
                    .radius(RADIUS_CARD)
                    .fill(p.sheet)
                    .border(1., p.rule)
                    .label(format!("{title}, {address}"))
                    .children(sign(&icons::LINK, S16))
                    .child(
                        col()
                            .grow(1.)
                            .shrink()
                            .min_w(0.)
                            .gap(S4)
                            .children(line(title.clone(), TITLE, p.link_ink))
                            .children(line(description, body, p.ink_2))
                            .children(line(address, TEXT, p.ink_3)),
                    )
                    .children(sign(&icons::EXTERNAL_LINK, S12));
                if active {
                    let link = link.clone();
                    card = card
                        .role("link")
                        .focusable(true)
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .hover(p.sheet_2)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            let (link, to) = (link.clone(), href.clone());
                            let open = move |s: &mut App, tx: &mut Tx| link(s, &to, tx);
                            ui::links::follow(s, &title, &href, open, tx);
                        });
                }
                card
            }
        };
        // A block is named by its place in the reply, not by the streaming
        // key the language library gives a component: a saved reply carries
        // no such key. A callout keeps its place from the moment its opening
        // tag's line ends until the saved message takes over, so its card is
        // kept while its words grow, when it closes and once it is saved.
        column = column.child(child.key(format!("reply-{id}-{index}")));
    }
    column
}

fn line(words: String, font: TextStyle, ink: Color, selectable: bool) -> Option<El> {
    (!words.is_empty()).then(|| {
        text(words)
            .font(font)
            .color(ink)
            .min_w(0.)
            .w_full()
            .wrap_anywhere()
            .selectable(selectable)
    })
}

fn colour(p: &Palette, tone: Tone) -> Color {
    match tone {
        Tone::Muted => p.ink_3,
        Tone::Neutral => p.ink_2,
        Tone::Info => p.info,
        Tone::Success => p.ok,
        Tone::Warning => p.warn,
        Tone::Danger => p.danger,
    }
}
