//! The PDF library stays out of the app's own build: the app talks to this
//! renderer over a pipe and never links the parser.

use std::path::Path;
use std::process::{Command, Output};

/// `cargo tree`'s answer to which of `package`'s dependencies, of every
/// kind, lead to Hayro.
fn paths_to_hayro(package: &str) -> Output {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Command::new(env!("CARGO"))
        .current_dir(workspace)
        .args(["tree", "--locked", "-p", package, "-e", "normal,build,dev"])
        .args(["-i", "hayro"])
        .output()
        .expect("cargo runs")
}

#[test]
fn the_app_has_no_path_to_hayro() {
    let app = paths_to_hayro("alfonso-desktop");
    let (stdout, stderr) = (
        String::from_utf8_lossy(&app.stdout),
        String::from_utf8_lossy(&app.stderr),
    );
    // With no path, Cargo either prints no tree or, as it does now, refuses
    // the name: `hayro` matches no package among the app's dependencies.
    let no_path = if app.status.success() {
        !stdout.contains("hayro")
    } else {
        stderr.contains("`hayro` did not match any packages")
    };
    assert!(no_path, "the app reaches Hayro:\n{stdout}{stderr}");
    // The same question about the renderer finds Hayro, so the answer above
    // means there is no path, not that the question named nothing in the
    // workspace.
    let renderer = paths_to_hayro("alfonso-pdf-renderer");
    let tree = String::from_utf8_lossy(&renderer.stdout);
    assert!(
        renderer.status.success() && tree.starts_with("hayro v0.10.0"),
        "the renderer's answer:\n{tree}{}",
        String::from_utf8_lossy(&renderer.stderr)
    );
}
