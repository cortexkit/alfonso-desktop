//! The parser against a small file the release action's own code wrote
//! (`fixtures/third-party-notices/README.md`), and against that file broken
//! in one place at a time.

use super::*;

const SAMPLE: &str = include_str!("../../../../../../fixtures/third-party-notices/sample.md");

fn sample() -> Licenses {
    Licenses::parse(SAMPLE).expect("the action's own file is readable")
}

fn project(name: &str, version: &str) -> Project {
    let licenses = sample();
    let at = licenses.position(name, version).expect("a listed project");
    licenses.projects()[at].clone()
}

fn notes(project: &Project) -> Vec<Vec<&str>> {
    project
        .parts
        .iter()
        .map(|part| part.notes.iter().map(String::as_str).collect())
        .collect()
}

/// Why the sample with `old` changed to `new` can't be read. `old` must
/// stand in it once, so each case breaks the one place it means to.
fn broken(old: &str, new: &str) -> String {
    assert_eq!(SAMPLE.matches(old).count(), 1, "{old:?}");
    match Licenses::parse(&SAMPLE.replace(old, new)) {
        Err(why) => why.to_string(),
        Ok(_) => panic!("readable with {old:?} as {new:?}"),
    }
}

#[test]
fn every_project_is_one_row_by_name_then_version() {
    let licenses = sample();
    let rows: Vec<_> = licenses
        .projects()
        .iter()
        .map(|project| format!("{} | {}", project.name, project.detail()))
        .collect();
    assert_eq!(
        rows,
        [
            "alpha | 1.0.0 · MIT",
            "alpha | 2.0.0 · MIT",
            "AppKit_like | 0.1.0 · MIT",
            "borrowed | 0.3.0 · MIT",
            "both | 1.2.3 · MIT AND Unicode-3.0",
            "fallback | 0.1.0 · 0BSD",
            "fallback-nameless | 0.2.0 · 0BSD",
            "firefoxish | 0.5.0 · MPL-2.0",
            "Font of the page | as packed in fonts 1.2 · OFL-1.1",
            "further | 3.0.0 · Apache-2.0",
            "Music notes | 2.0 · CC-BY-4.0",
            "Rust standard library | 1.99.0 · MIT AND BSD-2-Clause",
            "sgxish | 0.6.1 · MPL-2.0",
            "std-declared | 0.23.0 · MIT/Apache-2.0",
            "std-standard | 0.1.0 · MIT",
            "Suffix List | 0a1b · MPL-2.0",
            "tricky | 1.0.0-rc.1+build.5 · MIT",
            "unmatched | 0.9.0 · MIT OR Apache-2.0",
            "Unnumbered [C] code | BSD-3-Clause",
        ]
    );
}

#[test]
fn a_text_that_looks_like_the_file_itself_stays_one_text() {
    let tricky = project("tricky", "1.0.0-rc.1+build.5");
    let [part] = tricky.parts.as_slice() else {
        panic!("one text");
    };
    assert!(
        part.text
            .starts_with("# Licence of tricky\n\n## Rust standard library")
    );
    assert!(part.text.contains("\n```\na block in the text\n```\n"));
    assert!(
        part.text
            .ends_with("\n````\n\n## Other components\n\nNone.")
    );
}

#[test]
fn a_page_shows_every_text_with_what_the_file_says_beside_it() {
    let both = project("both", "1.2.3");
    assert_eq!(both.parts.len(), 2);
    assert_eq!(both.heading_detail(), "Version 1.2.3 · MIT AND Unicode-3.0");
    // One text that two libraries share, and a third gets from elsewhere.
    let shared = both.parts[0].text.clone();
    assert_eq!(project("AppKit_like", "0.1.0").parts[0].text, shared);
    assert_eq!(
        notes(&project("borrowed", "0.3.0")),
        [[
            "This package has no such license file. The text comes from the repository (https://github.com/example/borrowed), commit 0123456789abcdef0123456789abcdef01234567, crates/borrowed_core/LICENSE."
        ]]
    );
    assert_eq!(
        notes(&project("fallback", "0.1.0")),
        [[
            "This package has no license file. The standard text is shown.",
            "Copyright holders: Ann Example <ann@example.org>, Bo [Builder]."
        ]]
    );
    assert_eq!(
        notes(&project("fallback-nameless", "0.2.0"))[0][1],
        "Copyright holders: the authors of fallback-nameless, repository (https://github.com/example/fallback-nameless)."
    );
    // Its own license, the files of code inside it, and its notice.
    let further = project("further", "3.0.0");
    assert_eq!(
        notes(&further),
        [
            vec![],
            vec!["vendor/shared/LICENSE"],
            vec!["vendor/zlib/LICENSE"],
            vec!["NOTICE"]
        ]
    );
    assert_eq!(
        &*further.parts[3].text,
        "further\nCopyright 2024 Further Authors"
    );
    // An empty license file is no text.
    let unmatched = project("unmatched", "0.9.0");
    assert_eq!(notes(&unmatched), [["../LICENSE-APACHE"], ["LICENSE_MIT"]]);
    assert_eq!(
        &*unmatched.parts[1].text,
        "Written on Windows.\r\n\r\nWith a second line.\r"
    );
}

#[test]
fn the_country_names_data_license_can_be_read_on_the_licenses_page() {
    let components: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../../licenses/components.json")).unwrap();
    let cldr = components
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Unicode CLDR country names")
        .unwrap();
    assert_eq!(cldr["license"], "Unicode-3.0");
    assert_eq!(cldr["text_file"], "cldr-country-names.txt");
    let text = include_str!("../../../../../../licenses/cldr-country-names.txt").trim();
    let release_shape = SAMPLE.replace("Unicode terms.", text);
    let licenses =
        Licenses::parse(&release_shape).expect("the bundled Unicode license can be displayed");
    let page = &licenses.projects()[licenses.position("both", "1.2.3").unwrap()];
    assert_eq!(page.parts[1].text.as_ref(), text);
}

#[test]
fn the_standard_librarys_own_files_are_one_project_and_its_crates_join_the_rest() {
    let library = project("Rust standard library", "1.99.0");
    assert!(library.addresses.is_empty());
    assert_eq!(
        notes(&library),
        [
            vec![
                "Copyright: The Rust Project Developers (see https://thanks.rust-lang.org)",
                "library/backtrace",
                "Copyright: 2014 Alex Example",
                "library/std/a.rs, library/std/b_c.rs",
                "Copyright: 2016 The Example Authors",
            ],
            vec![
                "library/std/a.rs, library/std/b_c.rs",
                "Copyright: 2016 The Example Authors",
            ],
        ]
    );
    // The app and the standard library both hold this version of alpha.
    let alpha = project("alpha", "2.0.0");
    assert_eq!(alpha.addresses, ["https://github.com/example/alpha"]);
    assert_eq!(
        notes(&alpha),
        [
            vec!["Authors: Alpha <alpha@example.org>"],
            vec!["Authors: Alpha <alpha@example.org>"]
        ]
    );
    assert_eq!(
        notes(&project("sgxish", "0.6.1")),
        [[
            "The toolchain did not supply a package license file. The standard text is shown.",
            "Copyright holders: the authors of sgxish, project (https://crates.io/crates/sgxish/0.6.1)."
        ]]
    );
}

#[test]
fn a_part_under_the_mozilla_license_also_has_the_address_of_its_source() {
    assert_eq!(
        project("firefoxish", "0.5.0").addresses,
        [
            "https://github.com/example/firefoxish",
            "https://docs.rs/crate/firefoxish/0.5.0/source/"
        ]
    );
    assert_eq!(
        project("sgxish", "0.6.1").addresses,
        [
            "https://crates.io/crates/sgxish/0.6.1",
            "https://docs.rs/crate/sgxish/0.6.1/source/"
        ]
    );
    // Its only address is already that of its source.
    assert_eq!(
        project("Suffix List", "0a1b").addresses,
        ["https://example.org/list/tree/0a1b"]
    );
    assert_eq!(
        address_words("https://docs.rs/crate/sgxish/0.6.1/source/"),
        "docs.rs/crate/sgxish/0.6.1/source"
    );
}

#[test]
fn parts_that_are_no_rust_library_keep_their_own_words() {
    let font = project("Font of the page", "as packed in fonts 1.2");
    assert_eq!(font.heading_detail(), "as packed in fonts 1.2 · OFL-1.1");
    assert_eq!(font.addresses, ["https://example.org/font%28s%29"]);
    assert_eq!(
        notes(&font),
        [["Changed: only the Latin letters are kept."]]
    );
    let code = project("Unnumbered [C] code", "");
    assert_eq!(code.heading_detail(), "BSD-3-Clause");
    assert_eq!(notes(&code), [["Part of alpha 1.0.0, both 1.2.3."]]);
    assert_eq!(
        notes(&project("Music notes", "2.0")),
        [[
            "The source has no license file. It declares its license here (https://example.org/notes/about). The standard text is shown.",
            "Copyright holders: the authors of Music notes, project (https://example.org/notes)."
        ]]
    );
}

#[test]
fn a_row_names_two_licenses_and_the_page_names_all() {
    let mut project = project("both", "1.2.3");
    project.licenses = vec!["MIT OR Apache-2.0".into(), "Zlib".into()];
    assert_eq!(project.detail(), "1.2.3 · (MIT OR Apache-2.0) AND Zlib");
    project.licenses.push("ISC".into());
    assert_eq!(project.detail(), "1.2.3 · Several licenses");
    assert_eq!(
        project.heading_detail(),
        "Version 1.2.3 · (MIT OR Apache-2.0) AND Zlib AND ISC"
    );
}

#[test]
fn a_name_made_up_for_the_file_shows_as_words() {
    let read = |license: &str| {
        let file = SAMPLE.replace("\u{2014} OFL-1.1\n", &format!("\u{2014} {license}\n"));
        let licenses = Licenses::parse(&file).unwrap();
        let at = licenses.position("Font of the page", "as packed in fonts 1.2");
        let font = licenses.projects()[at.unwrap()].clone();
        assert_eq!(&*font.parts[0].text, "Font terms.");
        (font.detail(), font.heading_detail())
    };
    let both = |line: &str| {
        let line = format!("as packed in fonts 1.2 · {line}");
        (line.clone(), line)
    };
    assert_eq!(
        read("LicenseRef-XZ-Utils-Public-Domain"),
        both("Public domain")
    );
    assert_eq!(
        read("LicenseRef-Kimi-K2-Modified-MIT"),
        both("Its own license")
    );
    assert_eq!(
        read("MIT AND LicenseRef-Kimi-K2-Modified-MIT"),
        both("MIT AND Its own license")
    );
    assert_eq!(
        read("(LicenseRef-A-Public-Domain OR MIT) AND LicenseRef-B"),
        both("(Public domain OR MIT) AND Its own license")
    );
    // The row says how many there are, and the page each one's words.
    let (row, page) = read("MIT AND LicenseRef-A-Public-Domain AND LicenseRef-B");
    assert_eq!(row, "as packed in fonts 1.2 · Several licenses");
    assert_eq!(
        page,
        "as packed in fonts 1.2 · MIT AND Public domain AND Its own license"
    );
}

#[test]
fn a_license_said_twice_is_named_once() {
    let line = |given: &[&str]| {
        let mut held = Vec::new();
        for license in given {
            parse::add_license(&mut held, license);
        }
        held
    };
    assert_eq!(line(&["MIT", "MIT"]), ["MIT"]);
    assert_eq!(line(&["MIT", "MIT OR Apache-2.0"]), ["MIT OR Apache-2.0"]);
    assert_eq!(line(&["MIT/Apache-2.0", "MIT"]), ["MIT/Apache-2.0"]);
    assert_eq!(
        line(&["MIT", "Unicode-3.0", "MIT AND BSD-2-Clause"]),
        ["MIT", "Unicode-3.0", "BSD-2-Clause"]
    );
    // Every part of one expression counts, also one that names a license
    // another part does.
    assert_eq!(
        line(&["ISC", "ISC AND (Apache-2.0 OR ISC) AND MIT"]),
        ["ISC", "Apache-2.0 OR ISC", "MIT"]
    );
    assert_eq!(line(&["(MIT OR ISC)"]), ["MIT OR ISC"]);
    assert_eq!(line(&["(A) OR (B AND C)"]), ["(A) OR (B AND C)"]);
    assert_eq!(
        line(&["Apache-2.0", "Apache-2.0 WITH LLVM-exception"]),
        ["Apache-2.0", "Apache-2.0 WITH LLVM-exception"]
    );
}

#[test]
fn the_words_before_the_first_section_may_change() {
    let opening = "Alfonso contains software from the projects below. \
        The license of each is named or printed with it.";
    assert!(SAMPLE.contains(opening));
    let other = SAMPLE.replace(opening, "Other words.\n\nAnd more.");
    assert_eq!(Licenses::parse(&other).unwrap(), sample());
}

/// The page lists the work of others, so the program's own license is read
/// past, whatever it holds. A program can have several, or none.
#[test]
fn the_programs_own_license_is_no_project() {
    let (before, rest) = SAMPLE.split_once("## Alfonso itself\n").unwrap();
    let (own, after) = rest.split_once("```\n\n## Rust libraries\n").unwrap();
    let without = format!("{before}## Rust libraries\n{after}");
    assert_eq!(Licenses::parse(&without).unwrap(), sample());
    let two = format!(
        "{before}## Alfonso itself\n{own}```\n\n````\nAnother ``` license.\n````\n\n## Rust libraries\n{after}"
    );
    assert_eq!(Licenses::parse(&two).unwrap(), sample());
    let twice = SAMPLE.replacen(
        "## Alfonso itself\n",
        &format!("## Alfonso itself\n{own}```\n\n## Alfonso itself\n"),
        1,
    );
    assert!(Licenses::parse(&twice).is_err());
}

#[test]
fn a_file_with_nothing_in_a_section_says_so() {
    let file = "# Title\n\n## Rust libraries\n\nNone.\n\n\
        ## Rust standard library (Rust 1.2.3)\n\n\
        ### In-tree files and directories\n\n\
        - . \u{2014} MIT\n\n<a id=\"license-text-1\"></a>\n\n```\nA\n```\n\n\
        ### Out-of-tree crates\n\n\
        - [a](https://example.org) 1 \u{2014} MIT\n\n[License text](#license-text-1)\n\n\n\
        ## Source code of parts under the Mozilla Public License\n\nNone.\n\n\
        ## Other components\n\nNone.\n\n";
    assert_eq!(Licenses::parse(file).unwrap().projects().len(), 2);
}

#[test]
fn anything_the_action_does_not_write_makes_the_whole_file_unreadable() {
    let cases = [
        // Sections and headings.
        ("```\n\n## Rust libraries\n", "```\n\n## Libraries\n"),
        ("## Alfonso itself\n", "## Alfonso\n"),
        ("is available under this license:\n", "\n"),
        (
            "```\nMIT License\n\nCopyright (c) 2026",
            "MIT License\n\nCopyright (c) 2026",
        ),
        ("(Rust 1.99.0)\n", "(1.99.0)\n"),
        ("### In-tree files and directories", "### Files"),
        ("### Out-of-tree crates", "### Crates"),
        (
            "## Source code of parts under the Mozilla Public License",
            "## Mozilla",
        ),
        ("### Apache notices\n", "### Apache notice\n"),
        // A project's line.
        ("- [tricky](", "* [tricky]("),
        ("/tricky) 1.0.0-rc.1+build.5", "/tricky)"),
        ("(https://github.com/example/tricky)", "(javascript:alert)"),
        (
            "(https://github.com/example/tricky)",
            "(https://a@github.com/example/tricky)",
        ),
        ("AppKit\\_like", "AppKit_like"),
        ("AppKit\\_like", "AppKit\\-like"),
        ("0.6.1 \u{2014} MPL-2.0", "0.6.1 - MPL-2.0"),
        // Lines beside a project.
        ("  Copyright holders: Ann", "  Holders: Ann"),
        (
            "  Copyright holders: the authors of sgxish",
            "  By the authors of sgxish",
        ),
        ("  Authors: Dee\n", "  Writers: Dee\n"),
        ("  Part of alpha", "Part of alpha"),
        ("license [here](https", "license [there](https"),
        ("NOTICE\n", "NOTES\n"),
        // Texts, their numbers and the links to them.
        ("a id=\"license-text-9\"", "a id=\"license-text-99\""),
        ("a id=\"license-text-9\"", "a id=\"license-text-09\""),
        ("a id=\"license-text-9\"", "a id=\"license-text-8\""),
        ("(#license-text-2)", "(#license-text-20)"),
        ("```\nUnicode terms.\n```", "````\nUnicode terms.\n````"),
        ("```\nUnicode terms.\n```", "Unicode terms."),
        ("Unicode terms.\n```\n\n", "Unicode terms.\n```\n"),
        ("Unicode terms.\n", "Unicode ``` terms.\n"),
        // The addresses of Mozilla parts.
        ("- [firefoxish 0.5.0]", "- [firefoxish 0.6.0]"),
        ("/firefoxish/0.5.0/source/)", "/firefoxish/0.5.0/source/) x"),
    ];
    for (old, new) in cases {
        let why = broken(old, new);
        assert!(why.starts_with("line "), "{old:?}: {why}");
    }
}

#[test]
fn a_file_cut_short_or_with_more_at_its_end_is_unreadable() {
    for (end, _) in SAMPLE.char_indices() {
        assert!(Licenses::parse(&SAMPLE[..end]).is_err(), "cut at {end}");
    }
    assert!(Licenses::parse(&format!("{SAMPLE}\n")).is_err());
    assert!(Licenses::parse(&format!("{SAMPLE}More.\n")).is_err());
}

#[test]
fn the_reason_names_the_line() {
    let line = 1 + SAMPLE[..SAMPLE.find("- [tricky](").unwrap()]
        .matches('\n')
        .count();
    assert_eq!(
        broken("- [tricky](", "* [tricky]("),
        format!("line {line}: expected a library with its address and version")
    );
    // The lines inside a text count too.
    let after = 1 + SAMPLE[..SAMPLE.find("### Out-of-tree crates").unwrap()]
        .matches('\n')
        .count();
    assert_eq!(
        broken("### Out-of-tree crates", "### Crates"),
        format!("line {after}: expected the crates of the standard library")
    );
}

#[test]
fn a_file_over_the_limit_is_not_read() {
    assert!(matches!(
        Licenses::read_from(io::repeat(b'a')),
        Err(Unreadable::TooLarge)
    ));
    // The limit itself is still read, and then isn't the file.
    assert!(matches!(
        Licenses::read_from(io::repeat(b'a').take(MAX_BYTES)),
        Err(Unreadable::Unexpected { .. })
    ));
    assert!(matches!(
        Licenses::read_from(&b"\xff"[..]),
        Err(Unreadable::NotText)
    ));
}

#[test]
fn a_missing_file_says_so() {
    assert!(matches!(
        Licenses::read(Path::new("no-such-folder/THIRD-PARTY-NOTICES.md")),
        Err(Unreadable::File(_))
    ));
}

#[test]
fn versions_compare_by_their_numbers() {
    let mut versions = ["0.10.1", "1.0", "0.9.5", "1.0.0", "2", "0.9.40", "0.09.5"];
    versions.sort_by(|a, b| by_version(a, b));
    assert_eq!(
        versions,
        ["0.9.5", "0.09.5", "0.9.40", "0.10.1", "1.0", "1.0.0", "2"]
    );
}
