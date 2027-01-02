//! Compiles the sample fleet's creatures and the sign-in marks into the app.
//!
//! They are SVG files in the repository's `fixtures/avatars`, one for each
//! Fonso and mood. This writes a table of them for `include!`, so adding
//! or removing a file needs no code change.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// The areas of the window's tests that a run can leave out. A test file
/// belongs to the area named where it is declared, `tests_in! { area: mod
/// tests; }`; the tests of small areas name none and are always compiled.
const TEST_AREAS: [&str; 22] = [
    "add_server",
    "analytics",
    "ask_dialog",
    "call",
    "catalog",
    "computers",
    "details",
    "dialogs",
    "document",
    "paired_reads",
    "panes",
    "persona",
    "projects",
    "room_posts",
    "screens",
    "screens_chat",
    "screens_windows",
    "settings",
    "settings_reads",
    "sign_ins",
    "source",
    "spacing",
];

/// Switches the window tests on by area. `ALFONSO_TESTS` names the areas to
/// compile, separated by spaces or commas; without it all of them are. The
/// tests are larger than the window itself, so a run that needs one area
/// builds in a fraction of the time and the memory.
///
/// The choice is a macro in a generated file and not a `cfg` for each area:
/// the compiler throws away everything it kept of the last build when its
/// `cfg`s change, and would compile the whole window again each time a run
/// names another area. Each of the macro's lines stands at the same place
/// whatever was chosen, so that nothing else looks changed.
fn test_areas(out: &Path) {
    println!("cargo:rerun-if-env-changed=ALFONSO_TESTS");
    println!("cargo:rustc-check-cfg=cfg(some_tests)");
    let named = env::var("ALFONSO_TESTS").unwrap_or_default();
    let named: Vec<&str> = named
        .split([' ', ','])
        .filter(|area| !area.is_empty())
        .collect();
    for area in &named {
        assert!(
            *area == "none" || TEST_AREAS.contains(area),
            "ALFONSO_TESTS names {area:?}. It takes `none` or: {}",
            TEST_AREAS.join(", ")
        );
    }
    if !named.is_empty() {
        println!("cargo:rustc-cfg=some_tests");
    }
    let mut choice = String::from("macro_rules! tests_in {\n");
    for area in TEST_AREAS {
        let items = if named.is_empty() || named.contains(&area) {
            "$($items)*"
        } else {
            "          "
        };
        choice += &format!("    ({area}: $($items:tt)*) => {{ {items} }};\n");
    }
    choice += "}\n";
    fs::write(out.join("test_areas.rs"), choice).expect("OUT_DIR is writable");
}

fn main() {
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let out = Path::new(&out);
    test_areas(out);
    windows_notices(out);
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let dir = Path::new(&manifest).join("fixtures/avatars");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut names: Vec<String> = fs::read_dir(&dir)
        .expect("fixtures/avatars exists")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".svg"))
        .collect();
    names.sort();

    let mut table = String::from("&[\n");
    for name in names {
        let stem = name.trim_end_matches(".svg");
        table += &format!(
            "    ({stem:?}, include_bytes!({:?}) as &[u8]),\n",
            dir.join(&name)
        );
    }
    table += "]\n";

    fs::write(out.join("sample_avatars.rs"), table).expect("OUT_DIR is writable");
    sign_in_marks(Path::new(&manifest), out);
    // For the program's build script, which writes it into the Windows program.
    let version = env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    println!("cargo:version={version}");
}

fn windows_notices(out: &Path) {
    println!("cargo:rerun-if-env-changed=ALFONSO_NOTICES");
    println!("cargo:rustc-check-cfg=cfg(alfonso_notices)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let path = env::var_os("ALFONSO_NOTICES").filter(|path| !path.is_empty());
    let Some(path) = path.map(PathBuf::from) else {
        assert!(
            env::var("PROFILE").as_deref() != Ok("release"),
            "a Windows release build requires ALFONSO_NOTICES"
        );
        return;
    };
    println!("cargo:rerun-if-changed={}", path.display());
    // Keep the exact bytes that the release check looks for in the executable.
    let text = fs::read_to_string(&path).expect("ALFONSO_NOTICES must point to a UTF-8 file");
    assert!(!text.trim().is_empty(), "ALFONSO_NOTICES is empty");
    fs::write(out.join("THIRD-PARTY-NOTICES.md"), text).expect("OUT_DIR is writable");
    println!("cargo:rustc-cfg=alfonso_notices");
}

fn sign_in_marks(manifest: &Path, out: &Path) {
    let mut icons = String::new();
    for name in ["github", "apple"] {
        let path = manifest.join("assets/signin").join(format!("{name}.svg"));
        println!("cargo:rerun-if-changed={}", path.display());
        let svg = fs::read_to_string(path).expect("bundled sign-in mark");
        // Simple Icons puts the original colour on the root. Give Rune just the
        // silhouette so it can draw the mark in the button’s text colour.
        let (_, shape) = svg.split_once("</title>").expect("Simple Icons title");
        let shape = shape
            .trim()
            .strip_suffix("</svg>")
            .expect("Simple Icons shape");
        icons += &format!(
            "static {}: rune::Icon = rune::Icon {{ name: \"signin-{name}\", view: 24.0, body: {shape:?} }};\n",
            name.to_ascii_uppercase(),
        );
    }
    fs::write(out.join("sign_in_marks.rs"), icons).expect("OUT_DIR is writable");
}
