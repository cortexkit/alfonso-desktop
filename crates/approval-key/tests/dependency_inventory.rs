use std::{path::Path, process::Command};

#[test]
fn test_rsa_is_not_in_the_app_normal_dependency_tree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "tree",
            "--locked",
            "--offline",
            "-p",
            "alfonso-desktop",
            "-e",
            "normal",
            "--no-default-features",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()
        .expect("cargo tree runs");
    assert!(
        output.status.success(),
        "cargo tree: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let packages = String::from_utf8(output.stdout).expect("Cargo package names are UTF-8");
    assert!(
        packages
            .lines()
            .any(|line| line.starts_with("alfonso-desktop v")),
        "cargo tree must contain the app"
    );
    assert!(
        !packages.lines().any(|line| line.starts_with("rsa v")),
        "the app's normal dependencies must not include the synthetic RSA library"
    );
}
