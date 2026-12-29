//! Only the shared reader can decide whether a tag is a component, an
//! example in code or just text. Turn its checked blocks into cards and
//! runs of Markdown. Inline colours are ranges, never clickable links.

use std::{cell::RefCell, ops::Range};

use occipital_lang::{
    MarkdownKind as M, ReplyRevision, ReplySession, SharedAccount, TreeNode as Node,
};

use super::{RichUi, accepts, finish, retired, session};
use crate::panes::call_dialog::page::string;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Muted,
    Info,
    Success,
    Warning,
    Danger,
}

impl Tone {
    fn of(tone: &str, fallback: Self) -> Self {
        match tone {
            "neutral" => Self::Neutral,
            "info" => Self::Info,
            "success" => Self::Success,
            "warning" => Self::Warning,
            "danger" => Self::Danger,
            "muted" => Self::Muted,
            _ => fallback,
        }
    }
}

#[derive(Debug)]
pub struct Decoration {
    pub bytes: Range<usize>,
    pub tone: Tone,
    pub badge: bool,
}

#[derive(Debug, Default)]
pub struct Markdown {
    pub source: String,
    pub decorations: Vec<Decoration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Image,
    Gallery,
    Map,
    Chart,
}

impl Media {
    fn kind(name: &str) -> Option<Self> {
        Some(match name {
            "Image" => Self::Image,
            "ImageGroup" => Self::Gallery,
            "Map" => Self::Map,
            "Chart" => Self::Chart,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Gallery => "Images",
            Self::Map => "Map",
            Self::Chart => "Chart",
        }
    }

    /// While a reply streams, the number of images is unknown. Reserve
    /// space for one row of two until the gallery arrives.
    pub fn placeholder_height(self, width: f32, gap: f32, aspect: &str) -> f32 {
        let cell = if self == Self::Gallery {
            (width - gap).max(0.) / 2.
        } else {
            width.max(0.)
        };
        let ratio = match aspect {
            "1:1" => 1.,
            "4:3" => 0.75,
            "" if matches!(self, Self::Image | Self::Gallery) => 0.75,
            _ => 9. / 16.,
        };
        let height = cell * ratio;
        if self == Self::Chart {
            height.max(120.)
        } else {
            height
        }
    }
}

#[derive(Debug)]
pub enum Block {
    Prose(Markdown),
    Media {
        kind: Media,
        aspect: String,
        caption: String,
    },
    Callout {
        tone: Tone,
        title: String,
        description: String,
        body: Markdown,
    },
    Link {
        title: String,
        description: String,
        href: String,
    },
}

/// Only the growing reply needs an incremental reader. Keep one per pane,
/// not one for every message a long chat has ever held.
#[derive(Default)]
pub struct Stream(RefCell<Option<Growing>>);

struct Growing {
    row: String,
    stamp: RichUi,
    source: String,
    reader: ReplySession,
    visible: Option<ReplyRevision>,
}

impl Stream {
    pub fn clear(&mut self) {
        *self.0.get_mut() = None;
    }

    /// Feed only the new suffix. A correction, new message or changed
    /// `RichUi` stamp starts a new reader. Without a new revision, keep
    /// showing the last one.
    pub fn show(&self, row: &str, source: &str, stamp: &RichUi) -> Option<Vec<Block>> {
        if !source.contains('<') || !(accepts(Some(stamp)) || retired(Some(stamp))) {
            return None;
        }
        let mut slot = self.0.borrow_mut();
        if slot.as_ref().is_none_or(|old| {
            old.row != row || old.stamp != *stamp || !source.starts_with(&old.source)
        }) {
            *slot = Some(Growing {
                row: row.into(),
                stamp: stamp.clone(),
                source: String::new(),
                reader: session(&SharedAccount::chat(), &SharedAccount::app())?,
                visible: None,
            });
        }
        let held = slot.as_mut()?;
        let suffix = &source[held.source.len()..];
        if !suffix.is_empty() {
            match held.reader.chunk(suffix.as_bytes()) {
                Ok(Some(revision)) => held.visible = Some(revision),
                Ok(None) => {}
                Err(_) => {
                    *slot = None;
                    return None;
                }
            }
            held.source.push_str(suffix);
        }
        match held.visible.as_ref() {
            None => Some(Vec::new()),
            Some(r) if retired(Some(stamp)) => Some(readable(r)),
            Some(r) => blocks(&r.tree.blocks),
        }
    }
}

fn readable(revision: &ReplyRevision) -> Vec<Block> {
    vec![Block::Prose(Markdown {
        source: revision.readable_text.as_str().into(),
        ..Markdown::default()
    })]
}

/// None keeps the existing Markdown view, including literal HTML and the
/// exact source of replies without display components. For another version
/// of the display tags in the same dialect, show the reader's Markdown
/// export without native controls.
pub fn display(source: &str, stamp: &RichUi) -> Option<Vec<Block>> {
    if !source.contains('<') {
        return None;
    }
    let old = retired(Some(stamp));
    if !old && !accepts(Some(stamp)) {
        return None;
    }
    let revision = finish(
        session(&SharedAccount::chat(), &SharedAccount::app())?,
        source,
    )?;
    if old {
        return Some(readable(&revision));
    }
    has_component(&revision.tree.blocks).then(|| blocks(&revision.tree.blocks))?
}

/// [`display`] for words that come without the version of the display tags they
/// were written for, as a notice's do: they are read as this app's own.
pub fn unstamped(source: &str) -> Option<Vec<Block>> {
    blocks(&with_tags(source)?.tree.blocks)
}

/// `source` as Markdown with the words of each display tag in the tag's place,
/// for where nothing but text can stand. None when it has no display tag.
pub fn without_tags(source: &str) -> Option<String> {
    Some(with_tags(source)?.readable_text.as_str().to_owned())
}

fn with_tags(source: &str) -> Option<ReplyRevision> {
    if !source.contains('<') {
        return None;
    }
    let revision = finish(
        session(&SharedAccount::chat(), &SharedAccount::app())?,
        source,
    )?;
    has_component(&revision.tree.blocks).then_some(revision)
}

/// The words of `nodes` as they stand, without any mark.
fn plain(nodes: &[Node]) -> String {
    let words = nodes.iter().filter_map(|node| match node {
        Node::Text(words) => Some(words.as_str()),
        _ => None,
    });
    words.collect()
}

fn has_component(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Component { .. } => true,
        Node::Markdown { children, .. } => has_component(children),
        _ => false,
    })
}

fn blocks(nodes: &[Node]) -> Option<Vec<Block>> {
    let mut result = Vec::new();
    let mut prose = Markdown::default();
    for node in nodes {
        match node {
            Node::Component { name, props, .. } if let Some(kind) = Media::kind(name.as_str()) => {
                prose.flush(&mut result);
                result.push(Block::Media {
                    kind,
                    aspect: string(props, "aspect"),
                    caption: string(props, "caption"),
                });
            }
            Node::Component {
                name,
                props,
                children,
                ..
            } if name.as_str() == "Callout" => {
                prose.flush(&mut result);
                let mut body = Markdown::default();
                body.children(children)?;
                result.push(Block::Callout {
                    title: string(props, "title"),
                    description: string(props, "description"),
                    // A streaming reply shows a callout as soon as its opening
                    // tag's line ends. Without a tone it takes the catalog's
                    // default, info, both then and once finished, so it keeps
                    // its colour when its closing tag arrives.
                    tone: Tone::of(&string(props, "tone"), Tone::Info),
                    body,
                });
            }
            Node::Component { name, props, .. } if name.as_str() == "LinkCard" => {
                prose.flush(&mut result);
                result.push(Block::Link {
                    title: string(props, "title"),
                    description: string(props, "description"),
                    href: string(props, "href"),
                });
            }
            _ => prose.node(node)?,
        }
    }
    prose.flush(&mut result);
    Some(result)
}

impl Markdown {
    fn flush(&mut self, blocks: &mut Vec<Block>) {
        if !self.source.is_empty() {
            blocks.push(Block::Prose(std::mem::take(self)));
        }
    }

    fn children(&mut self, nodes: &[Node]) -> Option<()> {
        for node in nodes {
            self.node(node)?;
        }
        Some(())
    }

    // Literal nodes, including rejected tags and badge labels, aren't a
    // second chance to introduce a link or other Markdown formatting.
    fn literal(&mut self, text: &str) {
        for c in text.chars() {
            if "\\`*_{}[]()<>#+-.!|~&".contains(c) {
                self.source.push('\\');
            }
            self.source.push(c);
        }
    }

    fn node(&mut self, node: &Node) -> Option<()> {
        match node {
            Node::Text(text) | Node::Reference(text) => self.literal(text.as_str()),
            Node::Component { name, .. } if name.as_str() == "Citation" => {
                self.source.push(' ');
                let start = self.source.len();
                self.literal("Source unavailable");
                self.decorations.push(Decoration {
                    bytes: start..self.source.len(),
                    tone: Tone::Muted,
                    badge: true,
                });
            }
            Node::Component { name, props, .. } if let Some(kind) = Media::kind(name.as_str()) => {
                // Nested media has no separate block in the enclosing prose.
                self.literal(&format!("[{} unavailable]", kind.name()));
                let caption = string(props, "caption");
                if !caption.is_empty() {
                    self.source.push(' ');
                    self.literal(&caption);
                }
                self.source.push_str("\n\n");
            }
            Node::Component {
                name,
                props,
                children,
                ..
            } if matches!(name.as_str(), "Badge" | "Styled") => {
                let badge = name.as_str() == "Badge";
                let default = if badge { Tone::Neutral } else { Tone::Muted };
                let start = self.source.len();
                if children.is_empty() {
                    self.literal(&string(props, "text"));
                } else {
                    self.children(children)?;
                }
                if self.source.len() > start {
                    self.decorations.push(Decoration {
                        bytes: start..self.source.len(),
                        tone: Tone::of(&string(props, "tone"), default),
                        badge,
                    });
                }
            }
            Node::Markdown { kind, children } => self.markdown(kind, children)?,
            _ => return None,
        }
        Some(())
    }

    fn markdown(&mut self, kind: &M, children: &[Node]) -> Option<()> {
        // The words of a list's item end without a line break when a block
        // follows them at once.
        if matches!(
            kind,
            M::Heading(_)
                | M::Paragraph
                | M::ThematicBreak
                | M::CodeBlock { .. }
                | M::List { .. }
                | M::Quote
                | M::Table
        ) && !self.source.is_empty()
            && !self.source.ends_with('\n')
        {
            self.source.push('\n');
        }
        match kind {
            M::Heading(_) | M::Paragraph => {
                if let M::Heading(n) = kind {
                    self.source.push_str(&"#".repeat(*n as usize));
                    self.source.push(' ');
                }
                self.children(children)?;
                self.source.push_str("\n\n");
            }
            M::Strong | M::Emphasis | M::Strikethrough => {
                let mark = match kind {
                    M::Strong => "**",
                    M::Emphasis => "*",
                    _ => "~~",
                };
                self.source.push_str(mark);
                self.children(children)?;
                self.source.push_str(mark);
            }
            M::SoftBreak => self.source.push('\n'),
            M::HardBreak => self.source.push_str("  \n"),
            // Under a line of words, dashes would make a heading of it.
            M::ThematicBreak => self.source.push_str("***\n\n"),
            M::Code(code) => {
                let code = code.as_str();
                let fence = fence(code, 1);
                let pad = if code.trim_matches(' ').is_empty() {
                    ""
                } else {
                    " "
                };
                self.source
                    .push_str(&format!("{fence}{pad}{code}{pad}{fence}"));
            }
            M::CodeBlock { language, text } => {
                // While a reply is being written, the reader puts the block's
                // words into its children and leaves its text empty.
                let live: String;
                let code = match text.as_str() {
                    "" => {
                        live = plain(children);
                        &live
                    }
                    text => text,
                };
                let fence = fence(code, 3);
                self.source.push_str(&format!(
                    "{fence}{}\n{}\n{fence}\n\n",
                    language.as_str(),
                    code.strip_suffix('\n').unwrap_or(code)
                ));
            }
            M::Link {
                destination, image, ..
            } => {
                if *image {
                    self.source.push('!');
                }
                self.source.push('[');
                self.children(children)?;
                self.source.push_str("](<");
                for c in destination.as_str().chars() {
                    if matches!(c, '<' | '>' | '\\' | '&') {
                        self.source.push('\\');
                    }
                    self.source.push(c);
                }
                self.source.push_str(">)");
            }
            M::List { start } => {
                for (i, item) in children.iter().enumerate() {
                    let marker = start.map_or_else(
                        || "- ".into(),
                        |n| format!("{}. ", n.saturating_add(i as u64)),
                    );
                    self.indented(
                        std::slice::from_ref(item),
                        &marker,
                        &" ".repeat(marker.len()),
                    )?;
                }
                self.source.push('\n');
            }
            M::Item | M::Table => {
                self.children(children)?;
                self.source.push('\n');
            }
            M::Task(checked) => {
                self.source.push_str(if *checked { "[x] " } else { "[ ] " });
                self.children(children)?;
            }
            M::Quote => {
                self.indented(children, "> ", "> ")?;
                self.source.push('\n');
            }
            M::TableHead | M::TableRow => {
                self.source.push('|');
                self.children(children)?;
                self.source.push('\n');
                if matches!(kind, M::TableHead) {
                    self.source.push('|');
                    self.source.push_str(&"---|".repeat(children.len()));
                    self.source.push('\n');
                }
            }
            M::TableCell => {
                self.children(children)?;
                self.source.push('|');
            }
        }
        Some(())
    }

    /// Adding a prefix shifts each line by a different number of bytes.
    /// Move the colour ranges with the words, including in nested lists.
    fn indented(&mut self, children: &[Node], first: &str, rest: &str) -> Option<()> {
        let mut inner = Self::default();
        inner.children(children)?;
        let mut offsets = Vec::new();
        let mut at = 0;
        for line in inner.source.trim_end_matches('\n').split('\n') {
            self.source.push_str(if at == 0 { first } else { rest });
            offsets.push((at, self.source.len() - at));
            self.source.push_str(line);
            self.source.push('\n');
            at += line.len() + 1;
        }
        let shift = |pos| pos + offsets[offsets.partition_point(|(start, _)| *start <= pos) - 1].1;
        for mut style in inner.decorations {
            style.bytes = shift(style.bytes.start)..shift(style.bytes.end);
            self.decorations.push(style);
        }
        Some(())
    }
}

fn fence(code: &str, min: usize) -> String {
    let longest = code
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    "`".repeat(min.max(longest + 1))
}
