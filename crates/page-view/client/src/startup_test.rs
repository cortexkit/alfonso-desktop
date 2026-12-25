use super::*;

fn checked_output(command: &mut Command) -> String {
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
#[ignore = "needs Xvfb, GTK development headers and the system GStreamer plugins"]
fn page_view_helper_isolates_gtk_and_gstreamer() {
    let config = private_config().unwrap();
    assert_eq!(
        config.path().metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(config.path().read_dir().unwrap().count(), 0);

    let home = tempfile::tempdir().unwrap();
    let settings = home.path().join(".config/gtk-3.0");
    let data = home.path().join(".local/share");
    let cache = home.path().join(".cache");
    let user_plugins = data.join("gstreamer-1.0/plugins");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("settings.ini"),
        "[Settings]\ngtk-modules=alfonso-probe-sentinel\n",
    )
    .unwrap();
    std::fs::create_dir_all(&user_plugins).unwrap();
    let plugin_name = "libgstcoreelements.so";
    let system_plugin = std::env::split_paths(system_plugins())
        .map(|dir| dir.join(plugin_name))
        .find(|path| path.is_file())
        .expect("the system plugin directory must contain GStreamer's core elements");
    let user_plugin = user_plugins.join(plugin_name);
    std::fs::copy(system_plugin, &user_plugin).unwrap();

    let probe = home.path().join("probe");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/startup_probe.c");
    let gtk = checked_output(
        Command::new("/usr/bin/pkg-config").args(["--cflags", "--libs", "gtk+-3.0"]),
    );
    checked_output(
        Command::new("cc")
            .arg(source)
            .arg("-o")
            .arg(&probe)
            .args(gtk.split_whitespace())
            .arg("-ldl"),
    );

    let env = [
        ("HOME".into(), home.path().as_os_str().to_owned()),
        ("XDG_DATA_HOME".into(), data.into_os_string()),
        ("XDG_CACHE_HOME".into(), cache.into_os_string()),
        (
            "DISPLAY".into(),
            std::env::var_os("DISPLAY").expect("run under Xvfb"),
        ),
    ]
    .into_iter()
    .chain(std::env::var_os("XAUTHORITY").map(|value| ("XAUTHORITY".into(), value)))
    .collect::<Vec<_>>();
    let command = || helper_command(&probe, env.clone(), config.path(), system_plugins());

    // The control must see both fixtures, or a passing isolated run would
    // say nothing about whether GTK and GStreamer can see this test home.
    let control = checked_output(
        command()
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("GST_PLUGIN_SYSTEM_PATH")
            .env_remove("GST_REGISTRY")
            .arg(&user_plugin),
    );
    assert_eq!(
        control,
        "gtk-user-setting=1\ngst-user-plugin=1\ngst-coreelements=1\n"
    );
    let isolated = checked_output(command().arg(user_plugin));
    assert_eq!(
        isolated,
        "gtk-user-setting=0\ngst-user-plugin=0\ngst-coreelements=1\n"
    );
    assert!(config.path().join("gst-registry.bin").is_file());
}
