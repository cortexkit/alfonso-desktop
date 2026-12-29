use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[test]
fn version_answers_without_starting_or_creating_app_state() {
    let home = std::env::temp_dir().join(format!("alfonso-version-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_alfonso-desktop"))
        .arg("--version")
        .current_dir(&home)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("LOCALAPPDATA", &home)
        .env("XDG_CONFIG_HOME", &home)
        .env("XDG_STATE_HOME", &home)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() >= limit {
            let _ = child.kill();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let output = child.wait_with_output().unwrap();
    let untouched = fs::read_dir(&home).unwrap().next().is_none();
    fs::remove_dir_all(&home).unwrap();
    assert!(status.is_some(), "--version did not exit: {output:?}");
    assert!(untouched, "--version created state in the empty home");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let manifest = fs::read_to_string(manifest).unwrap();
    let version = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .unwrap();
    let version = version.strip_suffix('"').unwrap();
    let label = option_env!("ALFONSO_BUILD_LABEL").unwrap_or(version);
    assert_eq!(
        output.stdout,
        format!("Alfonso {version} ({label})\n").as_bytes()
    );
}
