//! A chat reply's display tags as the blocks a reader draws. Copy and Quote
//! read the same language by the rules `alfonso-chat` keeps, passed on here.

mod display;
pub use display::{
    Block, Decoration, Markdown, Media, Stream, Tone, display, unstamped, without_tags,
};

use crate::wire::transcript::RichUi;

pub use alfonso_chat::reply_text::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_media_reserves_the_readers_provisional_sizes() {
        assert_eq!(Media::Gallery.placeholder_height(320., 2., ""), 119.25);
        assert_eq!(Media::Image.placeholder_height(320., 2., ""), 240.);
        assert_eq!(Media::Map.placeholder_height(320., 2., ""), 180.);
        assert_eq!(Media::Chart.placeholder_height(160., 2., ""), 120.);
        assert_eq!(Media::Chart.placeholder_height(320., 2., "1:1"), 320.);
        assert_eq!(Media::Gallery.placeholder_height(1., 2., "16:9"), 0.);
    }

    #[test]
    fn a_badge_colours_only_its_own_occurrence_in_a_list_and_in_a_table() {
        let source = "- Ready <Badge tone=\"success\">Ready</Badge> Ready\n- <Styled>Résumé</Styled>\n\n| Result |\n|---|\n| <Badge text=\"OK\" /> |";
        let displayed = display(source, &current_stamp()).unwrap();
        let [Block::Prose(part)] = displayed.as_slice() else {
            panic!("{displayed:?}")
        };
        let regions: Vec<_> = part
            .decorations
            .iter()
            .map(|d| (&part.source[d.bytes.clone()], d.tone, d.badge))
            .collect();
        assert_eq!(
            regions,
            [
                ("Ready", Tone::Success, true),
                ("Résumé", Tone::Muted, false),
                ("OK", Tone::Neutral, true)
            ]
        );
        assert_eq!(&part.source[..part.decorations[0].bytes.start], "- Ready ");
    }

    /// The words of a list's point end without a line break when a block of its
    /// own follows them at once, and the block still starts on its own line.
    #[test]
    fn a_block_right_under_a_points_words_keeps_its_own_line() {
        let source = "Ready <Badge text=\"OK\" />\n\n- Before\n  - Close the valve\n  - Empty the barrel\n1. Check\n   > Never when hot\n2. Run\n   ```sh\n   pump\n   ```\n3. Rest\n   ***";
        let displayed = display(source, &current_stamp()).unwrap();
        let [Block::Prose(part)] = displayed.as_slice() else {
            panic!("{displayed:?}")
        };
        let lines: Vec<&str> = part.source.lines().map(str::trim_end).collect();
        for pair in [
            ["- Before", "  - Close the valve"],
            ["1. Check", "   > Never when hot"],
            ["2. Run", "   ```sh"],
            ["3. Rest", "   ***"],
        ] {
            assert!(
                lines.windows(2).any(|two| two == pair),
                "{pair:?}: {lines:#?}"
            );
        }
    }

    #[test]
    fn a_validated_warning_preserves_title_body_links_and_inline_styles() {
        let source = "<Callout tone=\"warning\" title=\"One blocker\">\nSee [history](https://example.com) <Badge text=\"Ready\" />.\n</Callout>";
        for source in [
            source.to_string(),
            format!("{source}\n\nAnother paragraph."),
        ] {
            let display = display(&source, &current_stamp()).unwrap();
            let [
                Block::Callout {
                    title, tone, body, ..
                },
                ..,
            ] = display.as_slice()
            else {
                panic!("{display:?}")
            };
            assert_eq!(title, "One blocker");
            assert_eq!(*tone, Tone::Warning);
            assert!(body.source.contains("https://example.com"));
            assert_eq!(body.decorations.len(), 1);
            assert_eq!(&body.source[body.decorations[0].bytes.clone()], "Ready");
        }
    }

    #[test]
    fn an_open_second_callout_shows_beside_the_first_and_never_as_markup() {
        let stream = Stream::default();
        let stamp = current_stamp();
        let first = "<Callout title=\"First\" tone=\"warning\">\nRead this.\n</Callout>\n\n";
        let both = format!("{first}<Callout title=\"Next\">\nWriting");
        let callouts = |view: &[Block]| -> Vec<(String, Tone, String)> {
            view.iter()
                .map(|block| match block {
                    Block::Callout {
                        title, tone, body, ..
                    } => (title.clone(), *tone, body.source.trim().to_owned()),
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        let first_card = ("First".to_owned(), Tone::Warning, r"Read this\.".to_owned());
        let view = stream.show("message", first, &stamp).unwrap();
        assert_eq!(callouts(&view), std::slice::from_ref(&first_card));
        // Once its opening tag's line ends, the second card shows with its
        // words so far. The first card keeps its title and colour.
        for source in [&both, &both] {
            let view = stream.show("message", source, &stamp).unwrap();
            assert_eq!(
                callouts(&view),
                [
                    first_card.clone(),
                    ("Next".to_owned(), Tone::Info, "Writing".to_owned())
                ]
            );
        }
        let replaced = stream
            .show("message", "<Callout>\nRewritten\n</Callout>\n\n", &stamp)
            .unwrap();
        assert!(
            matches!(replaced.as_slice(), [Block::Callout{body,..}] if body.source.trim()=="Rewritten")
        );
        let fresh = stream
            .show("another", "<Callout>\nUnfinished", &stamp)
            .unwrap();
        assert!(
            matches!(fresh.as_slice(), [Block::Callout{body,..}] if body.source.trim()=="Unfinished"),
            "{fresh:?}"
        );
        // An opening tag whose line hasn't ended yet shows nothing of itself.
        let typing = stream
            .show("typing", "<Callout title=\"Half", &stamp)
            .unwrap();
        assert!(typing.is_empty(), "{typing:?}");
        let complete = display(&format!("{both}\n</Callout>"), &stamp).unwrap();
        assert_eq!(
            callouts(&complete),
            [
                first_card,
                ("Next".to_owned(), Tone::Info, "Writing".to_owned())
            ]
        );
    }

    #[test]
    fn a_callout_without_a_tone_keeps_its_colour_from_open_to_saved() {
        let stream = Stream::default();
        let stamp = current_stamp();
        let tone = |view: &[Block]| match view {
            [Block::Callout { tone, .. }] => *tone,
            other => panic!("{other:?}"),
        };
        let open = "<Callout title=\"Note\">\nStill writing";
        let closed = format!("{open}\n</Callout>\n");
        assert_eq!(tone(&stream.show("m", open, &stamp).unwrap()), Tone::Info);
        assert_eq!(
            tone(&stream.show("m", &closed, &stamp).unwrap()),
            Tone::Info
        );
        assert_eq!(tone(&display(&closed, &stamp).unwrap()), Tone::Info);
    }

    /// A `<` in a sentence or in the code itself makes the app read a growing
    /// reply for display tags. The code stays readable while it does.
    #[test]
    fn a_code_block_keeps_its_words_while_the_reply_is_written() {
        let stamp = current_stamp();
        let code = "fn first(x: Option<u32>) -> bool {\n    x < Some(3)\n}";
        let source = format!("Look:\n\n```rust\n{code}\n```\n\nIt holds while x < 3, too.\n");
        let stream = Stream::default();
        let mut views = 0;
        for end in (0..=source.len()).filter(|end| source.is_char_boundary(*end)) {
            let written = &source[..end];
            let Some(view) = stream.show("message", written, &stamp) else {
                continue;
            };
            let [Block::Prose(part)] = view.as_slice() else {
                panic!("after {written:?}: {view:?}");
            };
            // Whole lines of code that were written, as a person reads them.
            let lines = written
                .lines()
                .filter(|line| code.lines().any(|of| of == *line));
            for line in lines {
                assert!(part.source.contains(line), "after {written:?}: {view:?}");
            }
            views += 1;
        }
        assert!(views > 60, "{views} views");
        assert!(
            display(&source, &stamp).is_none(),
            "the finished one has no tag"
        );
    }

    #[test]
    fn unstamped_examples_and_plain_markdown_never_need_an_adapted_view() {
        let mut stamp = current_stamp();
        for source in [
            "regular **Markdown**",
            "`<Badge>code</Badge>`",
            "<name>",
            "```xml\n<Callout>test</Callout>\n```",
        ] {
            assert!(display(source, &stamp).is_none(), "{source}");
        }
        stamp.dialect = "not-supported".into();
        assert!(display("<Badge>unknown</Badge>", &stamp).is_none());
    }

    /// What a block shows, in words, so the app's blocks compare with the
    /// pictures the language library published for the same reply.
    #[derive(Debug, PartialEq)]
    enum Shape {
        Prose(String),
        Callout {
            title: String,
            tone: String,
            words: String,
        },
    }

    fn squeeze(words: &str) -> String {
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn words_of(node: &serde_json::Value, out: &mut String) {
        if let Some(text) = node["t"].as_str() {
            out.push_str(text);
        }
        for child in node["k"].as_array().into_iter().flatten() {
            words_of(child, out);
        }
        if matches!(node["m"].as_str(), Some("p" | "softbreak")) {
            out.push(' ');
        }
    }

    /// The blocks a published picture's tree holds: each callout, and the
    /// Markdown between callouts as one run of prose.
    fn expected(tree: &serde_json::Value) -> Vec<Shape> {
        let (mut shapes, mut prose) = (Vec::new(), String::new());
        for node in tree["k"].as_array().unwrap() {
            if node["c"] != "Callout" {
                words_of(node, &mut prose);
                continue;
            }
            if !squeeze(&prose).is_empty() {
                shapes.push(Shape::Prose(squeeze(&std::mem::take(&mut prose))));
            }
            let mut words = String::new();
            for child in node["k"].as_array().unwrap() {
                words_of(child, &mut words);
            }
            let prop = |name: &str| node["p"][name].as_str().map(str::to_owned);
            shapes.push(Shape::Callout {
                title: prop("title").unwrap_or_default(),
                // The catalog's default tone for a callout.
                tone: prop("tone").unwrap_or_else(|| "info".into()),
                words: squeeze(&words),
            });
        }
        if !squeeze(&prose).is_empty() {
            shapes.push(Shape::Prose(squeeze(&prose)));
        }
        shapes
    }

    fn shown(view: &[Block]) -> Vec<Shape> {
        // The app's Markdown escapes punctuation the reply wrote as text.
        let plain = |source: &str| squeeze(&source.replace('\\', ""));
        view.iter()
            .map(|block| match block {
                Block::Prose(part) => Shape::Prose(plain(&part.source)),
                Block::Callout {
                    title, tone, body, ..
                } => Shape::Callout {
                    title: title.clone(),
                    tone: format!("{tone:?}").to_lowercase(),
                    words: plain(&body.source),
                },
                Block::Link { .. } => panic!("no link card in this reply: {view:?}"),
                Block::Media { .. } => panic!("no media in this reply: {view:?}"),
            })
            .collect()
    }

    /// The language library's published case streams a reply holding a
    /// callout one byte at a time. From the picture after its opening tag's
    /// line ends, the app shows the callout with its words so far, never its
    /// markup, in the same place while it grows, closes and is saved.
    #[test]
    fn a_streamed_callout_shows_while_open_as_the_published_pictures_do() {
        use base64::Engine as _;
        let vector: serde_json::Value = serde_json::from_slice(fixture_bytes!(
            "occipital-open-callout-v34/reply-open-callout-streamed.json"
        ))
        .unwrap();
        let (stream, stamp) = (Stream::default(), current_stamp());
        let (mut source, mut last, mut open_pictures) = (Vec::new(), Vec::new(), 0);
        let mut places = std::collections::BTreeSet::new();
        let mut saved = false;
        for step in vector["response"].as_array().unwrap() {
            let picture = step["response"].as_str().unwrap();
            if step["entry"] == "occ_reply_finish" {
                let tree = &serde_json::from_str::<serde_json::Value>(picture).unwrap()["tree"];
                let text = std::str::from_utf8(&source).unwrap();
                let finished = shown(&display(text, &stamp).unwrap());
                assert_eq!(finished, expected(tree));
                assert_eq!(finished, last, "the saved reply draws as it last streamed");
                saved = true;
                continue;
            }
            let chunk = step["request"]["bytes"].as_str().unwrap();
            source.extend(
                base64::engine::general_purpose::STANDARD
                    .decode(chunk)
                    .unwrap(),
            );
            let text = std::str::from_utf8(&source).unwrap();
            // Until a tag starts, the chat draws the reply as plain Markdown.
            let view = stream
                .show("reply", text, &stamp)
                .map_or_else(|| vec![Shape::Prose(squeeze(text))], |view| shown(&view));
            if picture == "null" {
                assert_eq!(view, last, "no new picture keeps the last one: {text:?}");
            } else {
                let revision: serde_json::Value = serde_json::from_str(picture).unwrap();
                let blocks = revision["tree"]["k"].as_array().unwrap();
                open_pictures += blocks.iter().filter(|b| b["open"] == true).count();
                assert_eq!(view, expected(&revision["tree"]), "after {text:?}");
            }
            places.extend(
                view.iter()
                    .position(|shape| matches!(shape, Shape::Callout { .. })),
            );
            last = view;
        }
        assert!(saved && open_pictures > 20, "{open_pictures} open pictures");
        assert_eq!(places.len(), 1, "the callout moved: {places:?}");
    }
}
