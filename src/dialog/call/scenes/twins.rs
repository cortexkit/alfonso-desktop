//! Reference call scenes drawn a second time from a provider page. Each
//! part of the original scene that one of the catalog's newer components
//! can express becomes that component, in the same order, on an evaluated
//! page under the same dialog head. A part the catalog has no form for (a
//! section caption, a line of icon facts, an information or dashed hint, a
//! state with words beside it, a table with a refusal, a button) is left
//! out rather than imitated. Pictures of these pages are compared with the
//! pictures of the original scenes; the pages draw only made-up samples.

use alfonso_core::panes::call_view::{
    Body, Change, CompletionMark, FileMatches, Format, HintStyle, Part, StateKind, StoredFile, Tone,
};
use alfonso_core::unified_diff::DiffLine;
use alfonso_core::wire::media;
use serde_json::{Map, Value, json};

use super::{Dialog, evaluate};
use crate::chat::items::{Note, Tone as RowTone, Trailing};
use crate::state::App;

/// Each reference scene's page twin, named after it with `-page`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("call-aft-glob-page", |s| show(s, "aft-glob")),
    ("call-aft-grep-page", |s| show(s, "aft-grep")),
    ("call-aft-numbered-sparse-page", |s| {
        show(s, "aft-numbered-sparse")
    }),
    ("call-aft-read-refused-page", |s| {
        show(s, "aft-read-refused")
    }),
    ("call-all-parts-long-page", |s| show(s, "all-parts-long")),
    ("call-archive-memory-page", |s| show(s, "archive-memory")),
    ("call-board-page", |s| show(s, "board")),
    ("call-changes-several-page", |s| show(s, "changes-several")),
    ("call-changes-wide-page", |s| show(s, "changes-wide")),
    ("call-command-page", |s| show(s, "command")),
    ("call-control-page", |s| show(s, "control")),
    ("call-inspect-page", |s| show(s, "inspect")),
    ("call-message-page", |s| show(s, "message")),
    ("call-post-page", |s| show(s, "post")),
    ("call-read-page", |s| show(s, "read")),
    ("call-read-picture-wide-page", |s| {
        show(s, "read-picture-wide")
    }),
    ("call-search-page", |s| show(s, "search")),
    ("call-worker-page", |s| show(s, "worker")),
    ("call-page-new-only", new_only),
    ("call-page-agents", agents),
];

/// A made-up digest for a picture the original scene holds as bytes: the
/// page names a picture only by the digest of one the call returned.
const HELD_PICTURE: &str = "0d2c6a1b9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b";

/// Opens the scene `name`, then draws its parts again from a page.
pub(crate) fn show(s: &mut App, name: &str) {
    super::show(s, name);
    let Some(Dialog::Call(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let view = match &opened.scene_view {
        Some(view) => view.clone(),
        None => match opened.view(s) {
            Body::Built(view) => view,
            _ => return,
        },
    };
    let mut twin = Twin::default();
    for (at, part) in view.parts.iter().enumerate() {
        let caption = at.checked_sub(1).map(|before| &view.parts[before]);
        twin.part(s, part, caption);
    }
    for (digest, file) in &twin.held {
        let bytes = file.bytes.as_deref().unwrap_or_default().to_vec();
        super::picture_reply(
            s,
            digest,
            Ok(media::Thumb {
                mime: mime(file),
                width: file.width.unwrap_or_default(),
                height: file.height.unwrap_or_default(),
                bytes,
            }),
        );
    }
    let tree = evaluate(
        &twin.source.join("\n"),
        json!({}),
        json!({"detail": Value::Object(twin.detail), "record": null}),
    );
    let Some(Dialog::Call(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    if let Some(head) = &view.head {
        opened.heading.title.clone_from(&head.title);
        opened.heading.subtitle = head.beside.clone().unwrap_or_default();
        opened.heading.icon = super::super::view::glyph(head.icon);
        opened.heading.trailing = head.outcome.as_ref().map(|outcome| {
            Trailing::Text(Note::new(
                outcome.label.clone(),
                match outcome.tone {
                    Tone::Muted => RowTone::Muted,
                    Tone::Warning => RowTone::Warning,
                    Tone::Danger => RowTone::Danger,
                    Tone::Success => RowTone::Success,
                },
            ))
        });
    }
    if !twin.media.is_empty() {
        if let alfonso_core::wire::transcript::Part::Tool { media, .. } = &mut opened.part {
            media.extend(twin.media);
        }
        // A picture's thumbnail is found through the call's chat, as for
        // the original scene's referenced picture; nothing is read.
        opened
            .chat
            .get_or_insert_with(|| ("opencode2".into(), "sample-pictures".into()));
    }
    opened.scene_view = None;
    opened.scene_page = Some(tree);
}

/// The page being written: its template, one line per block, the detail
/// each block reads, and the pictures the call returns.
#[derive(Default)]
struct Twin {
    source: Vec<String>,
    detail: Map<String, Value>,
    media: Vec<alfonso_core::wire::transcript::ToolFile>,
    /// Pictures the original scene holds as bytes, by their made-up digest.
    held: Vec<(String, StoredFile)>,
}

impl Twin {
    /// Adds the block for `value`, which `line` reads as `{at}`.
    fn block(&mut self, value: Value, line: impl FnOnce(&str) -> String) {
        let name = format!("b{}", self.source.len());
        let at = format!("view.detail.{name}");
        self.source.push(line(&at));
        self.detail.insert(name, value);
    }

    /// The block for `part`, if the catalog has one. `before` is the part
    /// drawn just above it, whose caption an output's own caption replaces.
    fn part(&mut self, s: &App, part: &Part, before: Option<&Part>) {
        match part {
            Part::Table {
                rows,
                refusal: None,
            } => {
                // A fact's label and value are written into the template
                // itself: the catalog takes neither from the record.
                let facts: String = rows
                    .iter()
                    .map(|row| {
                        let detail = row
                            .code
                            .as_deref()
                            .map(|code| format!(" detail=\"{}\"", literal(code)))
                            .unwrap_or_default();
                        format!(
                            "<Fact label=\"{}\" value=\"{}\"{detail} />\n",
                            literal(&row.name),
                            literal(&row.text)
                        )
                    })
                    .collect();
                self.block(Value::Null, |_| format!("<Facts>\n{facts}</Facts>"));
            }
            Part::State {
                kind,
                words,
                beside: None,
            } => {
                let (kind, delivery) = match kind {
                    StateKind::Running => ("running", false),
                    StateKind::Ended(mark) => ("ended", *mark == CompletionMark::Package),
                    StateKind::Accepted(mark) => ("accepted", *mark == CompletionMark::Package),
                    StateKind::Failed => ("failed", false),
                    StateKind::Info => ("info", false),
                };
                let delivery = if delivery { " delivery={true}" } else { "" };
                self.block(json!(words), |at| {
                    format!("<State kind=\"{kind}\" text={{{at}}}{delivery} />")
                });
            }
            Part::Hint {
                text,
                style: HintStyle::Quiet,
            } => self.block(json!(text), |at| format!("<Hint text={{{at}}} />")),
            Part::Words { text, .. } => self.block(json!(text), |at| {
                format!("<Fold text={{{at}}} markdown={{true}} />")
            }),
            Part::Rows(rows) => {
                let rows: Option<Vec<Value>> = rows
                    .iter()
                    .map(|row| {
                        let mut value = json!({"label": row.label});
                        if let Some(detail) = &row.detail {
                            value["detail"] = json!(detail);
                        }
                        if let Some((tone, text)) = &row.state {
                            // A row's state words take the tone of a state of
                            // this kind; a warning has no such kind.
                            let kind = match tone {
                                Tone::Success => "accepted",
                                Tone::Danger => "failed",
                                Tone::Muted => "info",
                                Tone::Warning => return None,
                            };
                            value["state"] = json!({"kind": kind, "text": text});
                        }
                        Some(value)
                    })
                    .collect();
                if let Some(rows) = rows {
                    self.block(json!(rows), |at| format!("<Rows rows={{{at}}} />"));
                }
            }
            Part::Parties { from, to, note } => {
                // A page names agents by id, so each name the sample knows
                // is given as its agent's id and shows as that name again.
                let id = |name: &str| {
                    s.model
                        .agents
                        .iter()
                        .find(|agent| agent.name == name)
                        .map_or_else(|| name.to_owned(), |agent| agent.id.clone())
                };
                let to: Vec<String> = to.iter().map(|name| id(name)).collect();
                let has_note = note.is_some();
                self.block(json!({"from": id(from), "to": to, "note": note}), |at| {
                    let note = if has_note {
                        format!(" note={{{at}.note}}")
                    } else {
                        String::new()
                    };
                    format!("<Parties from={{{at}.from}} to={{{at}.to}}{note} />")
                });
            }
            Part::Lines {
                path, first, lines, ..
            } => self.block(
                json!({"path": path, "start": first, "text": lines.join("\n")}),
                |at| {
                    format!(
                        "<FileLines path={{{at}.path}} start={{{at}.start}} text={{{at}.text}} />"
                    )
                },
            ),
            Part::LinesAt { path, rows, .. } => {
                let lines: Vec<Value> = rows
                    .iter()
                    .map(|(n, text)| json!({"n": n, "text": text}))
                    .collect();
                self.block(json!({"path": path, "lines": lines}), |at| {
                    format!("<SparseLines path={{{at}.path}} lines={{{at}.lines}} />")
                });
            }
            Part::Matches(files) => {
                let groups: Vec<Value> = files.iter().map(group).collect();
                self.block(json!(groups), |at| format!("<Matches groups={{{at}}} />"));
            }
            Part::Changes(changes) => {
                let files: Vec<Value> = changes.iter().map(changed_file).collect();
                self.block(json!(files), |at| format!("<FileChanges files={{{at}}} />"));
            }
            Part::Output {
                text,
                format: Format::Literal,
                ..
            } => {
                // Only an output captioned as one: a command's own text
                // under its caption has no form among the newer parts.
                let Some(Part::Caption { label, facts, .. }) = before else {
                    return;
                };
                if label != "OUTPUT" && facts.is_empty() {
                    return;
                }
                let mut value = json!({"streams": [{"name": "out", "start": text}]});
                let mut props = String::from("streams={AT.streams}");
                for fact in facts {
                    if let Some(lines) = fact
                        .strip_suffix(" lines")
                        .or_else(|| fact.strip_suffix(" line"))
                        .and_then(|n| n.replace(',', "").parse::<u64>().ok())
                    {
                        value["lines"] = json!(lines);
                        props.push_str(" lines={AT.lines}");
                    } else if let Some(exit) = fact
                        .strip_prefix("Exit ")
                        .and_then(|n| n.parse::<i64>().ok())
                    {
                        value["exit"] = json!(exit);
                        props.push_str(" exitCode={AT.exit}");
                    }
                }
                self.block(value, |at| {
                    format!("<Output {} />", props.replace("AT", at))
                });
            }
            Part::Picture(file) => {
                let digest = match &file.sha256 {
                    Some(digest) => digest.clone(),
                    None if file.bytes.is_some() => {
                        self.held.push((HELD_PICTURE.into(), file.clone()));
                        HELD_PICTURE.into()
                    }
                    None => return,
                };
                let (station, size) = super::built::STATION_PNG;
                self.media.push(alfonso_core::wire::transcript::ToolFile {
                    name: None,
                    mime: Some(mime(file)),
                    bytes: (digest == station).then_some(size),
                    sha256: Some(digest.clone()),
                    width: file.width,
                    height: file.height,
                });
                self.block(json!(digest), |at| format!("<Picture media={{{at}}} />"));
            }
            _ => {}
        }
    }
}

/// Known and retired Fonso ids as standalone provider-page values.
pub(crate) fn agents(s: &mut App) {
    let agent = s.model.agents.first().cloned().expect("a sample Fonso");
    let source = "<Agent id={view.detail.agent} />\n<Agent id=\"retired-fonso\" />";
    let mut opened =
        super::built::make("example", "Fonso page values", json!({}), None, "completed");
    opened.agent = Some(agent.id.clone());
    opened.scene_page = Some(evaluate(
        source,
        json!({}),
        json!({"detail": {"agent": agent.id}, "record": null}),
    ));
    super::present(s, opened);
}

/// A page of the newer parts' shapes that no built view has: a file moved
/// with no changed lines, a group of matches mixing numbered, unnumbered
/// and meaning-only lines, an output whose service left a gap between its
/// start and end, a post's room and delivery, a delivered state, and Fonso
/// values the fleet does and doesn't know.
pub(crate) fn new_only(s: &mut App) {
    let agents: Vec<String> = s.model.agents.iter().map(|a| a.id.clone()).collect();
    let agent = |at: usize| agents.get(at).cloned().unwrap_or_default();
    let pattern = "last_good";
    let line = "        self.last_good = Some(next.clone());";
    let note = "    // Keep the last_good reading until a fresh one arrives.";
    let span = |text: &str| {
        let at = text.find(pattern).unwrap_or_default();
        json!([{"start": at, "end": at + pattern.len()}])
    };
    let detail = json!({
        "files": [
            {"path": "src/stations/reader.rs", "change": "move", "from": "src/reader.rs", "hunks": []},
            {"path": "src/stations/clock.rs", "change": "edit", "hunks": [{"newStart": 40, "lines": [
                {"kind": "context", "text": "fn tick(&mut self) {"},
                {"kind": "add", "text": "    self.observed = station_time();", "marks": [{"start": 4, "end": 17}]},
            ]}]},
        ],
        "groups": [{"title": "station.rs", "subtitle": "src/stations", "lines": [
            {"n": 14, "text": line, "spans": span(line)},
            {"text": note, "spans": span(note)},
            {"text": "A reading stays on the chart while the station is quiet.", "how": "meaning"},
        ]}],
        "streams": [
            {"name": "out", "start": "reading station north\nreading station south\n",
             "end": "52 observations checked\n", "omittedLines": 48, "omittedBytes": 2210},
            {"name": "err", "start": "warning: one late observation\n"},
        ],
        "from": agent(0),
        "to": [agent(1)],
    });
    let source = "<FileChanges files={view.detail.files} />\n\
        <Matches groups={view.detail.groups} shown={3} total={5} />\n\
        <Output streams={view.detail.streams} lines={60} bytes={2600} exitCode={0} />\n\
        <Parties from={view.detail.from} to={view.detail.to} room=\"weather-notes\" note=\"Delivered\" />\n\
        <State kind=\"ended\" text=\"Delivered to the room.\" delivery={true} />\n\
        <Agent id={view.detail.from} />\n\
        <Agent id=\"retired-fonso\" />";
    let mut opened = super::built::make(
        "example",
        "Station page parts",
        json!({}),
        None,
        "completed",
    );
    opened.agent = agents.first().cloned();
    opened.scene_page = Some(evaluate(
        source,
        json!({}),
        json!({"detail": detail, "record": null}),
    ));
    super::present(s, opened);
}

/// `text` as a template's quoted attribute holds it. The sample's words
/// hold no quote or brace, which such an attribute can't.
fn literal(text: &str) -> &str {
    assert!(
        !text.contains(['"', '{', '}']),
        "a fact a template can't quote: {text:?}"
    );
    text
}

/// A picture's type, from the first word of its details ("PNG · …").
fn mime(file: &StoredFile) -> String {
    let kind = file
        .detail
        .as_deref()
        .and_then(|detail| detail.split_whitespace().next())
        .unwrap_or("png");
    format!("image/{}", kind.to_ascii_lowercase())
}

/// A file's matches as a page's group: its name, its folder beneath, and
/// each line with its number and the byte ranges that matched.
fn group(file: &FileMatches) -> Value {
    let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
    let lines: Vec<Value> = file
        .lines
        .iter()
        .map(|line| {
            let spans: Vec<Value> = line
                .spans
                .iter()
                .map(|span| json!({"start": span.start, "end": span.end}))
                .collect();
            json!({"n": line.number, "text": line.text, "spans": spans})
        })
        .collect();
    let mut group = json!({"title": name, "lines": lines});
    if !folder.is_empty() {
        group["subtitle"] = json!(folder);
    }
    group
}

/// A changed file as a page gives it: a file whose every line was added
/// from nothing is new; numbered hunks give both starts. A hunk's marks
/// count characters, as a page's do.
fn changed_file(change: &Change) -> Value {
    let new_file = !change.hunks.is_empty()
        && change.hunks.iter().all(|h| {
            h.numbered
                && h.hunk.old_start == 0
                && h.hunk
                    .lines
                    .iter()
                    .all(|line| matches!(line, DiffLine::Added { .. }))
        });
    let hunks: Vec<Value> = change
        .hunks
        .iter()
        .map(|entry| {
            let mut lines = Vec::new();
            let mut plain = entry.plain.iter().peekable();
            for (index, line) in entry.hunk.lines.iter().enumerate() {
                while let Some(extra) = plain.next_if(|extra| extra.before <= index) {
                    lines.push(json!({"kind": "plain", "text": extra.text}));
                }
                let (kind, text) = match line {
                    DiffLine::Same { text, .. } => ("context", text),
                    DiffLine::Added { text, .. } => ("add", text),
                    DiffLine::Removed { text, .. } => ("delete", text),
                };
                let mut value = json!({"kind": kind, "text": text});
                if let Some(marks) = entry.marks.get(&index) {
                    let at = |byte: usize| text[..byte].chars().count();
                    value["marks"] = json!(
                        marks
                            .iter()
                            .map(|mark| json!({"start": at(mark.start), "end": at(mark.end)}))
                            .collect::<Vec<_>>()
                    );
                }
                lines.push(value);
            }
            lines.extend(plain.map(|extra| json!({"kind": "plain", "text": extra.text})));
            let mut hunk = json!({"lines": lines});
            if !entry.title.is_empty() {
                hunk["title"] = json!(entry.title);
            }
            if entry.numbered {
                hunk["oldStart"] = json!(entry.hunk.old_start);
                hunk["newStart"] = json!(entry.hunk.new_start);
            }
            hunk
        })
        .collect();
    json!({
        "path": change.path,
        "change": if new_file { "new" } else { "edit" },
        "hunks": hunks,
    })
}
