use alfonso_core::panes::call_dialog::page::{self, Tree, TreeNode};
use rune::Runtime;

use crate::state::App;

// The provider's title, subtitle and outcome for each stored call. Empty
// text stands for a part that doesn't have words, not for a zero count.
fn expected(key: &str) -> [&'static str; 3] {
    match key {
        "bash-kill-already-finished" => {
            ["Finish a short synthetic command", "", "Already finished"]
        }
        "bash-kill-not-stopped" => [
            "Wait for a task whose outcome is unknown",
            "",
            "Not stopped",
        ],
        "bash-kill-stopped" => ["Wait in the background for the samples", "", "Stopped"],
        "bash-status-exit-0" => ["Finish a short synthetic command", "", "Exit 0"],
        "bash-status-exit-101" => ["Finish a short synthetic command", "", "Exit 101"],
        "bash-status-not-found" => ["bash-0000000000000000", "", "Not found"],
        "bash-status-running" => ["Wait in the background for the samples", "", "Running"],
        "bash-status-stopped" => ["Wait in the background for the samples", "", "Stopped"],
        "bash-watch-exit-0" => ["Finish after a short wait", "", "Exit 0"],
        "bash-watch-still-running" => ["Print a line, then keep running", "", "Still running"],
        "bash-watch-timed-out" => ["Wait in the background for the samples", "", "Timed out"],
        "glob-files" => ["**/*.rs", "", "1 file"],
        "glob-no-files" => ["**/*.zig", "", "0+ files"],
        "grep-matches" => ["fn", "src", "3 matches in 1 file"],
        "grep-no-matches" => ["never_present_needle", "", "No matches"],
        "outline-file" => ["display.rs", "src", "3 symbols"],
        "outline-files" => ["src", "", "2 files"],
        "outline-folder" => ["src", "", "1+ files"],
        "outline-not-found" => ["missing.rs", "src", "Not found"],
        "read-failed" => ["display.rs", "src", "Failed"],
        "read-file" => ["display.rs", "src", "40 lines"],
        "read-folder" => ["src", "", "2 entries"],
        "read-issue" => ["Issue #1919", "cortexkit/aft", "12 comments"],
        "read-lines" => ["display.rs", "src", "lines 10–20"],
        "read-not-allowed" => ["notes.txt", "srv/shared", "Not allowed"],
        "read-not-found" => ["missing.rs", "src", "Not found"],
        "read-one-line" => ["display.rs", "src", "line 5"],
        "read-picture" => ["shot.png", "docs", "4×3"],
        "read-pull-request" => ["Pull request #1966", "cortexkit/aft", "1 comment"],
        "search-no-results" => ["never_present_needle", "src", "0+ results"],
        "search-results" => ["retire", "src", "1+ results"],
        "zoom-symbols" => ["publish and 2 more", "display.rs", "3 symbols"],
        _ => panic!("no expected provider words for {key}"),
    }
}

pub(super) fn node<'a>(nodes: &'a [TreeNode], wanted: &str) -> Option<&'a TreeNode> {
    nodes.iter().find_map(|node| match node {
        TreeNode::Component { name, .. } if name.as_str() == wanted => Some(node),
        TreeNode::Component { children, .. } | TreeNode::Markdown { children, .. } => {
            self::node(children, wanted)
        }
        _ => None,
    })
}

pub(super) fn check_tree(tree: &Tree, header: &str, key: &str, mismatches: &mut Vec<String>) {
    let Some(TreeNode::Component { props, .. }) = node(&tree.blocks, header) else {
        panic!("missing {header} for {key}");
    };
    let end = match node(&tree.blocks, "ToolText") {
        Some(TreeNode::Component { props, .. }) => page::string(props, "text"),
        _ => String::new(),
    };
    let title = page::string(props, "title");
    let subtitle = page::string(props, "subtitle");
    let actual = [title.trim_end(), subtitle.as_str(), end.as_str()];
    let expected = expected(key);
    if actual != expected {
        mismatches.push(format!("{key} {header}: {actual:?}, expected {expected:?}"));
    }
}

pub(super) fn check_painted_page(rt: &Runtime<App>, key: &str) {
    let elements = rt.elements();
    let body = elements
        .iter()
        .position(|node| !node.exiting && node.key.as_deref() == Some("call-dialog-body"))
        .expect("the dialog's body");
    let in_body = |mut parent: Option<usize>| {
        while let Some(at) = parent {
            if at == body {
                return true;
            }
            parent = elements[at].parent;
        }
        false
    };
    let labels: Vec<_> = elements
        .iter()
        .filter(|node| !node.exiting && in_body(node.parent))
        .filter_map(|node| node.text.as_deref().map(str::trim_end))
        .collect();
    let expected: Vec<_> = expected(key)
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect();
    assert_eq!(labels, expected, "painted provider page: {key}");
}
