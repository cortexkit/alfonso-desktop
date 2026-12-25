//! Keyboard stops for links in the room's visible posts.

use std::{collections::HashMap, ops::Range};

use markdown::{ParseOptions, mdast::Node, to_mdast};

/// One destination in one post. The first occurrence supplies the spoken
/// text; every occurrence in the post takes the same wash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub post: String,
    pub destination: String,
    pub text: String,
    /// Byte ranges of the links in the Markdown drawn for this post.
    pub ranges: Vec<Range<usize>>,
}

/// Collect the links of the given posts, already in reading order and with
/// the Markdown as drawn (including links added to post numbers).
pub fn stops<T: AsRef<str>>(posts: impl IntoIterator<Item = (String, T)>) -> Vec<Stop> {
    let mut stops = Vec::new();
    for (post, markdown) in posts {
        if let Ok(root) = to_mdast(markdown.as_ref(), &ParseOptions::gfm()) {
            let mut definitions = HashMap::new();
            define(&root, &mut definitions);
            let mut destinations = HashMap::new();
            collect(&root, &post, &definitions, &mut destinations, &mut stops);
        }
    }
    stops
}

fn define<'a>(node: &'a Node, definitions: &mut HashMap<&'a str, &'a str>) {
    if let Node::Definition(definition) = node {
        definitions
            .entry(&definition.identifier)
            .or_insert(&definition.url);
    }
    for child in node.children().into_iter().flatten() {
        define(child, definitions);
    }
}

fn collect(
    node: &Node,
    post: &str,
    definitions: &HashMap<&str, &str>,
    destinations: &mut HashMap<String, usize>,
    stops: &mut Vec<Stop>,
) {
    let destination = match node {
        Node::Link(link) => Some(link.url.as_str()),
        Node::LinkReference(link) => definitions.get(link.identifier.as_str()).copied(),
        _ => None,
    };
    if let Some(destination) = destination {
        // A mention chip names someone; its internal address has nowhere to open.
        if destination.is_empty() || destination.starts_with(crate::references::MENTION_PREFIX) {
            return;
        }
        let range = node.position().map(|at| at.start.offset..at.end.offset);
        if let Some(&at) = destinations.get(destination) {
            stops[at].ranges.extend(range);
        } else {
            destinations.insert(destination.to_string(), stops.len());
            stops.push(Stop {
                post: post.to_string(),
                destination: destination.to_string(),
                text: node.to_string(),
                ranges: range.into_iter().collect(),
            });
        }
        return;
    }
    for child in node.children().into_iter().flatten() {
        collect(child, post, definitions, destinations, stops);
    }
}

/// Move one stop in either direction, wrapping at the ends. A stop no longer
/// in the list is treated like no reach at all.
pub fn step(stops: Vec<Stop>, reached: Option<&Stop>, backwards: bool) -> Option<Stop> {
    let last = stops.len().checked_sub(1)?;
    let at = reached.and_then(|reached| {
        stops
            .iter()
            .position(|stop| stop.post == reached.post && stop.destination == reached.destination)
    });
    let next = match (at, backwards) {
        (Some(at), true) if at > 0 => at - 1,
        (Some(at), false) if at < last => at + 1,
        (_, true) => last,
        (_, false) => 0,
    };
    stops.into_iter().nth(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_destination_has_one_stop_per_post_in_reading_order() {
        let first =
            "[**Release** notes](#1) [same again](#1) `[#9](#9)` [a file][a]\n\n[a]: /tmp/guide.md";
        let second = "[first post](#1) <https://example.com>";
        let stops = stops([("a".into(), first), ("b".into(), second)]);
        let reached: Vec<_> = stops
            .iter()
            .map(|s| (s.post.as_str(), s.destination.as_str(), s.text.as_str()))
            .collect();
        assert_eq!(
            reached,
            [
                ("a", "#1", "Release notes"),
                ("a", "/tmp/guide.md", "a file"),
                ("b", "#1", "first post"),
                ("b", "https://example.com", "https://example.com"),
            ]
        );
        assert_eq!(
            stops[0]
                .ranges
                .iter()
                .map(|range| &first[range.clone()])
                .collect::<Vec<_>>(),
            ["[**Release** notes](#1)", "[same again](#1)"]
        );
        assert_eq!(step(stops.clone(), None, true), Some(stops[3].clone()));
        assert_eq!(
            step(stops.clone(), Some(&stops[0]), true),
            Some(stops[3].clone())
        );
        assert_eq!(
            step(stops.clone(), Some(&stops[3]), false),
            Some(stops[0].clone())
        );
        assert!(step(Vec::new(), None, false).is_none());
    }
}
