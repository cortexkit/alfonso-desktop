use super::*;

const SIZE: (f32, f32) = (1280., 860.);
const TITLE: &str = "Cedar wants to run restic with “restic-repo”";
const WARNING: &str =
    "restic gets “restic-repo” itself. CortexKit can’t check what it does with it.";
const PATH: &str = "/opt/homebrew/bin/restic";
const FILE: &str = "/opt/homebrew/Cellar/restic/0.20.0/bin/restic";

#[test]
fn program_input_draws_each_statement_and_the_paired_card() {
    for (scene, title, path, args) in [
        ("program-input-resolved", TITLE, PATH, "backup"),
        ("program-input-no-arguments", TITLE, PATH, "none"),
        (
            "program-input-windows",
            "Cedar wants to run restic.exe with “restic-repo”",
            r"C:\Tools/restic.exe",
            r"C:\Users\Alice",
        ),
        ("program-input-paired", TITLE, PATH, "backup"),
    ] {
        let rt = crate::screen_tests::buttons::scene(scene, SIZE);
        let y = |words| top_of(&rt, words).unwrap_or_else(|| panic!("{scene} has no {words:?}"));
        assert!(y(title) < y(path), "{scene}: program before title");
        assert!(y(path) < y(args), "{scene}: arguments before the program");
        assert!(
            y(args) < y("Computer"),
            "{scene}: computer before the arguments"
        );
        assert!(top_of(&rt, "Studio").is_some(), "{scene}: missing computer");
        assert!(
            top_of(
                &rt,
                "abababababababababababababababababababababababababababababababab"
            )
            .is_none()
        );
        if matches!(scene, "program-input-resolved" | "program-input-paired") {
            assert!(y(path) < y(FILE));
            assert!(y(FILE) < y(args));
            assert!(y(title) < y(WARNING) && y(WARNING) < y(path));
        }
    }
}

#[test]
fn program_input_announces_words_and_each_argument_separately() {
    let rt = crate::screen_tests::buttons::scene("program-input-resolved", SIZE);
    let tree = rt.accessibility_tree();
    let words: Vec<_> = tree
        .nodes
        .iter()
        .flat_map(|(_, node)| [node.label(), node.value()])
        .flatten()
        .collect();
    for text in [TITLE, WARNING, PATH, FILE, "Arguments", "backup", "שלום"] {
        assert!(words.contains(&text), "missing {text:?} in {words:?}");
    }
    assert!(
        words.iter().any(|label| label.starts_with("Don’t allow")),
        "{words:?}"
    );
}
