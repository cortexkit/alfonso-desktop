use super::*;
use std::fs;

/// A scratch folder, by its real path, so results compare as written.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let real = fs::canonicalize(dir.path()).expect("the scratch folder's real path");
    (dir, real)
}

/// Makes an empty file at `path`, with its folders.
fn file(path: &Path) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("make the folders");
    fs::write(path, b"").expect("make the file");
}

/// The renderer for the app program `exe`.
fn helper_beside_real(exe: &Path) -> Option<PathBuf> {
    installed_with(exe, "Helpers", HELPER)
}

const HELPER: &str = "alfonso-desktop-pdf";

const APP: &str = if cfg!(windows) {
    "alfonso-desktop.exe"
} else {
    "alfonso-desktop"
};

#[test]
fn release_paths_follow_the_programs_system_not_the_checkers_system() {
    let exe = Path::new("Alfonso Setup.app/Contents/MacOS/alfonso-desktop");
    assert_eq!(
        beside_program(exe, true, "Resources", "NOTICES.md"),
        Some(PathBuf::from(
            "Alfonso Setup.app/Contents/Resources/NOTICES.md"
        ))
    );
    assert_eq!(
        beside_program(exe, false, "Resources", "NOTICES.md"),
        Some(PathBuf::from("Alfonso Setup.app/Contents/MacOS/NOTICES.md"))
    );
    assert_eq!(
        beside_program(
            Path::new("Alfonso Setup.exe"),
            false,
            "Resources",
            "NOTICES.md"
        ),
        Some(PathBuf::from("NOTICES.md"))
    );
}

#[test]
fn the_renderer_is_beside_a_program_outside_a_bundle() {
    let (_dir, root) = scratch();
    let exe = root.join("app").join(APP);
    file(&exe);
    assert_eq!(
        helper_beside_real(&exe),
        Some(root.join("app").join(HELPER))
    );
}

#[test]
fn another_file_of_the_app_is_beside_the_program_outside_a_bundle() {
    let (_dir, root) = scratch();
    let exe = root.join("app").join(APP);
    file(&exe);
    assert_eq!(
        installed_with(&exe, "Resources", "NOTICES.md"),
        Some(root.join("app").join("NOTICES.md"))
    );
}

#[test]
fn a_program_that_is_not_a_real_file_has_no_renderer() {
    let (_dir, root) = scratch();
    assert_eq!(helper_beside_real(&root.join("gone").join(APP)), None);
}

#[test]
fn the_running_program_looks_beside_its_real_self() {
    let exe = std::env::current_exe().expect("this test's program");
    let real = fs::canonicalize(exe).expect("its real path");
    let found = installed("Helpers", HELPER).expect("a renderer path");
    assert!(found.is_absolute(), "{}", found.display());
    // Test programs never run from an app bundle.
    assert_eq!(found, real.with_file_name(HELPER));
}

#[cfg(unix)]
#[test]
fn a_link_to_the_program_finds_the_renderer_beside_the_real_program() {
    let (_dir, root) = scratch();
    let exe = root.join("install").join(APP);
    file(&exe);
    let link = root.join("bin").join("alfonso");
    fs::create_dir_all(root.join("bin")).expect("make the link's folder");
    std::os::unix::fs::symlink(&exe, &link).expect("link the program");
    // A renderer beside the link is not the installed one.
    file(&root.join("bin").join(HELPER));
    assert_eq!(
        helper_beside_real(&link),
        Some(root.join("install").join(HELPER))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_bundled_program_uses_the_bundles_helpers_folder_and_nothing_else() {
    let (_dir, root) = scratch();
    let contents = root.join("Alfonso.app").join("Contents");
    let exe = contents.join("MacOS").join(APP);
    file(&exe);
    // A copy beside the program is never used, even with none in Helpers.
    file(&contents.join("MacOS").join(HELPER));
    assert_eq!(
        helper_beside_real(&exe),
        Some(contents.join("Helpers").join(HELPER))
    );
    // Another file that comes with the app is looked for in its own folder.
    assert_eq!(
        installed_with(&exe, "Resources", "NOTICES.md"),
        Some(contents.join("Resources").join("NOTICES.md"))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn only_a_whole_bundle_layout_counts_as_a_bundle() {
    let (_dir, root) = scratch();
    for folder in [
        root.join("Alfonso").join("Contents").join("MacOS"),
        root.join("Alfonso.app").join("Other").join("MacOS"),
        root.join("Alfonso.app").join("Contents").join("Bin"),
    ] {
        let exe = folder.join(APP);
        file(&exe);
        assert_eq!(helper_beside_real(&exe), Some(folder.join(HELPER)));
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_bundle_layout_means_nothing_off_macos() {
    let (_dir, root) = scratch();
    let folder = root.join("Alfonso.app").join("Contents").join("MacOS");
    let exe = folder.join(APP);
    file(&exe);
    assert_eq!(helper_beside_real(&exe), Some(folder.join(HELPER)));
}

/// As Linux names the program of a process started from a copy in memory.
#[test]
fn a_program_in_memory_has_no_folder_of_its_own() {
    for exe in [
        "/memfd:alfonso-desktop (deleted)",
        "/home/sam/apps/alfonso-desktop (deleted)",
    ] {
        assert_eq!(helper_beside_real(Path::new(exe)), None, "{exe}");
    }
}

#[cfg(unix)]
#[test]
fn setup_puts_the_app_in_the_persons_data_folder() {
    let home = || Some(PathBuf::from("/home/sam"));
    let folder = |data: Option<&str>| setup_folder_in(data.map(PathBuf::from), home());
    let usual = PathBuf::from("/home/sam/.local/share/cortexkit/apps/alfonso-desktop");
    assert_eq!(folder(None), Some(usual.clone()));
    assert_eq!(
        folder(Some("/data")),
        Some(PathBuf::from("/data/cortexkit/apps/alfonso-desktop"))
    );
    for unusable in ["", "data", "./data"] {
        assert_eq!(folder(Some(unusable)), Some(usual.clone()), "{unusable}");
    }
    assert_eq!(setup_folder_in(None, None), None);
}
