//! Compiles the sample fleet's creatures and the sign-in marks into the app.
//!
//! They are SVG files in the repository's `fixtures/avatars`, one for each
//! Fonso and mood. This writes a table of them for `include!`, so adding
//! or removing a file needs no code change.

use std::{env, fs, path::Path};

/// The areas of the window's tests that a run can leave out. A test file
/// belongs to the area its `#[cfg(tests_in = "…")]` names; the tests of small
/// areas name none and are always compiled.
const TEST_AREAS: [&str; 21] = [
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
];

/// Switches the window tests on by area. `ALFONSO_TESTS` names the areas to
/// compile, separated by spaces or commas; without it all of them are. The
/// tests are larger than the window itself, so a run that needs one area
/// builds in a fraction of the time and the memory.
fn test_areas() {
    println!("cargo:rerun-if-env-changed=ALFONSO_TESTS");
    let known = TEST_AREAS.map(|area| format!("{area:?}")).join(", ");
    println!("cargo:rustc-check-cfg=cfg(tests_in, values({known}))");
    println!("cargo:rustc-check-cfg=cfg(some_tests)");
    let named = env::var("ALFONSO_TESTS").unwrap_or_default();
    let named: Vec<&str> = named
        .split([' ', ','])
        .filter(|area| !area.is_empty())
        .collect();
    for area in &named {
        assert!(
            *area == "none" || TEST_AREAS.contains(area),
            "ALFONSO_TESTS names {area:?}. It takes `none` or: {known}"
        );
    }
    if !named.is_empty() {
        println!("cargo:rustc-cfg=some_tests");
    }
    for area in TEST_AREAS {
        if named.is_empty() || named.contains(&area) {
            println!("cargo:rustc-cfg=tests_in={area:?}");
        }
    }
}

fn main() {
    test_areas();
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

    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    fs::write(Path::new(&out).join("sample_avatars.rs"), table).expect("OUT_DIR is writable");
    sign_in_marks(Path::new(&manifest), Path::new(&out));
    #[cfg(windows)]
    windows_resources(Path::new(&manifest));
}

/// Embeds the finished icon unchanged and the package version in Windows
/// programs. The build script itself is compiled for the host, so the target
/// check must read Cargo's target environment rather than use `cfg!`.
#[cfg(windows)]
fn windows_resources(manifest: &Path) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = manifest.join("assets/icon/Alfonso.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    // The same executable ships as Alfonso Setup.exe. Without an explicit
    // level Windows can treat that name as a request to install as an admin,
    // which would put CortexKit in the wrong user's account.
    let level = manifest.join("assets/windows/Alfonso.manifest");
    println!("cargo:rerun-if-changed={}", level.display());
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon.to_str().expect("the repository path is UTF-8"))
        .set_manifest_file(level.to_str().expect("the repository path is UTF-8"))
        .set("ProductName", "Alfonso")
        .set("FileDescription", "Alfonso")
        .set("CompanyName", "CortexKit");
    resource
        .compile()
        .expect("Windows icon, manifest and version resource");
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
