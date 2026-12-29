//! The Licenses page's scenes: the list, one project under the Mozilla
//! license with its two addresses, one with several texts, the line shown
//! when the file can't be read, and both pages with long words everywhere
//! the file can put them. The projects are made up, in a file the release
//! action wrote (`fixtures/third-party-notices`).

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::licenses::Licenses;

use super::super::licenses_page::Held;
use super::super::sample;
use crate::state::App;

pub(crate) const LICENSES_SCENES: &[crate::Scene] = &[
    ("settings-about", |s| {
        scene(s, Page::Licenses, Some(small()));
    }),
    ("settings-licenses", |s| {
        scene(s, Page::Licenses, Some(small()));
    }),
    ("settings-licenses-project", |s| {
        scene(s, project("firefoxish", "0.5.0"), Some(small()));
    }),
    ("settings-licenses-texts", |s| {
        scene(s, project("further", "3.0.0"), Some(small()));
    }),
    ("settings-licenses-failed", |s| {
        scene(s, Page::Licenses, None);
    }),
    ("settings-licenses-long", |s| {
        scene(s, Page::Licenses, Some(long()));
    }),
    ("settings-licenses-long-project", |s| {
        let long = long();
        let page = long.projects()[0].page();
        scene(s, page, Some(long));
    }),
];

fn scene(s: &mut App, page: Page, licenses: Option<Licenses>) {
    sample::setup(s, page);
    s.panes.settings.licenses = Held::sample(licenses);
}

pub(in crate::panes::settings) fn project(name: &str, version: &str) -> Page {
    Page::License {
        name: name.into(),
        version: version.into(),
    }
}

/// The small file, whole.
pub(in crate::panes::settings) const SMALL: &str =
    include_str!("../../../../fixtures/third-party-notices/sample.md");

fn small() -> Licenses {
    Licenses::parse(SMALL).expect("the sample file is readable")
}

/// The small file with one project's words grown past any window's width,
/// some with nowhere to break.
fn long() -> Licenses {
    let unbroken = "an-unbroken-name-".repeat(9);
    let sentence = "Copyright 2024 Everyone who ever sent a change to it, ".repeat(6);
    let file = SMALL
        .replace("[Font of the page]", &format!("[AAA {unbroken}]"))
        .replace(
            "as packed in fonts 1.2 \u{2014} OFL-1.1",
            &format!(
                "as packed in {unbroken} 1.2 \u{2014} {}",
                ["OFL-1.1", "Apache-2.0 WITH LLVM-exception"].join(" AND ")
            ),
        )
        .replace(
            "https://example.org/font%28s%29",
            &format!("https://example.org/{unbroken}{unbroken}"),
        )
        .replace(
            "  Changed: only the Latin letters are kept.",
            &format!("  {sentence}{unbroken}"),
        )
        .replace(
            "Font terms.",
            &format!("{sentence}\n\n{unbroken}{unbroken}"),
        );
    Licenses::parse(&file).expect("the longer file is readable")
}

/// A file as large as a real one: `count` projects in the list, and one
/// called "heavy" whose text has `lines` lines.
#[cfg(test)]
pub(crate) fn large(count: usize, lines: usize) -> String {
    use std::fmt::Write as _;
    let mut more = String::new();
    for i in 0..count {
        writeln!(
            more,
            "- [project-{i:04}](https://example.org/{i}) 1.{i}.0 \u{2014} MIT\n\n[License text](#license-text-11)\n"
        )
        .unwrap();
    }
    more.push_str("- [heavy](https://example.org/heavy) 1.0 \u{2014} MIT\n\n<a id=\"license-text-18\"></a>\n\n```\n");
    for i in 0..lines {
        writeln!(more, "Line {i} of a long license text.").unwrap();
    }
    more.push_str("```\n\n");
    let section = "## Other components\n\n- [Font";
    SMALL.replace(section, &format!("## Other components\n\n{more}- [Font"))
}

/// Settings open on the list of a [`large`] file, or on the page of its
/// project "heavy".
#[cfg(test)]
pub(crate) fn large_licenses(s: &mut App, count: usize, lines: usize, heavy: bool) {
    let page = if heavy {
        project("heavy", "1.0")
    } else {
        Page::Licenses
    };
    let licenses = Licenses::parse(&large(count, lines)).expect("the large file is readable");
    scene(s, page, Some(licenses));
}
