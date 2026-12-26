//! Which files a double click would run rather than show, by their names and
//! by the command the computer opens them with. Pure rules over names and
//! commands, so that every system's are tested on each.

use std::path::Path;

/// The systems the app runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Windows,
    MacOs,
    Linux,
}

impl System {
    pub(crate) const HERE: Self = if cfg!(target_os = "windows") {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Linux
    };

    /// The endings of files this system, or a runtime on it such as Java,
    /// runs, installs or follows somewhere else when they are opened. The
    /// system's own checks miss most of them: a `.jar` is an archive to it.
    fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Windows => &[
                "appinstaller",
                "application",
                "appref-ms",
                "appx",
                "appxbundle",
                "bat",
                "chm",
                "cmd",
                "com",
                "cpl",
                "diagcab",
                "exe",
                "hta",
                "jar",
                "jnlp",
                "js",
                "jse",
                "lnk",
                "msc",
                "msi",
                "msix",
                "msixbundle",
                "msp",
                "pif",
                "ps1",
                "reg",
                "scf",
                "scr",
                "settingcontent-ms",
                "url",
                "vbe",
                "vbs",
                "wsf",
                "wsh",
            ],
            Self::MacOs => &[
                "action",
                "app",
                "applescript",
                "command",
                "fileloc",
                "inetloc",
                "jar",
                "jnlp",
                "mobileconfig",
                "mpkg",
                "pkg",
                "prefpane",
                "scpt",
                "scptd",
                "terminal",
                "tool",
                "webloc",
                "workflow",
            ],
            // Wine runs or installs Windows' programs.
            Self::Linux => &[
                "appimage",
                "deb",
                "desktop",
                "exe",
                "flatpak",
                "flatpakref",
                "jar",
                "jnlp",
                "lnk",
                "msi",
                "rpm",
                "run",
                "snap",
            ],
        }
    }
}

/// Whether opening the file at `path` on `system` runs it, going by its name
/// alone, in whichever case it is written.
pub(crate) fn runs_by_ending(system: System, path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy();
    let mut name = name.as_ref();
    if system == System::Windows {
        // Windows drops the dots and spaces a name ends with, and reads what
        // follows a colon as another part of the same file.
        name = name.split(':').next().unwrap_or(name);
        name = name.trim_end_matches(['.', ' ']);
    }
    name.rsplit_once('.').is_some_and(|(_, ending)| {
        let ending = ending.to_lowercase();
        system.endings().contains(&ending.as_str())
    })
}

/// Programs that run the file they are given.
const RUNTIMES: &[&str] = &[
    "bash",
    "bun",
    "cmd",
    "cscript",
    "deno",
    "git-bash",
    "java",
    "javaw",
    "javaws",
    "lua",
    "mono",
    "mshta",
    "node",
    "perl",
    "php",
    "powershell",
    "pwsh",
    "py",
    "python",
    "pythonw",
    "pyw",
    "ruby",
    "rubyw",
    "sh",
    "tclsh",
    "wine",
    "wish",
    "wperl",
    "wscript",
    "wsl",
    "zsh",
];

/// Whether `command`, which the computer opens a file with, hands that file
/// to a runtime to be run, as `java -jar %f` does. An app written for a
/// runtime (`python3 /usr/share/editor/main.py %F`) only opens it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn runs_its_file(command: &str) -> bool {
    let words = words(command);
    // `env NAME=value program …` starts the program after it.
    let mut words = words
        .iter()
        .map(String::as_str)
        .skip_while(|word| program(word) == "env" || (word.contains('=') && !word.contains('%')));
    let Some(program) = words.next().map(program) else {
        return false;
    };
    if !RUNTIMES.contains(&program.as_str()) {
        return false;
    }
    let is_file = |word: &str| {
        let word = word.to_lowercase();
        ["%f", "%u", "%1", "%l", "%v"]
            .iter()
            .any(|own| word.contains(own))
    };
    words
        .find(|word| is_file(word) || !(is_option(word) || *word == "start"))
        .is_some_and(is_file)
}

/// Whether `word` is an option of a command: `-jar`, or as Windows writes
/// them, `/c` and `//nologo`. A path such as `/usr/share/editor/main.py`
/// starts with a slash too, but names what the runtime runs.
fn is_option(word: &str) -> bool {
    word.starts_with('-')
        || word.starts_with('/') && !word.trim_start_matches('/').contains(['/', '\\', '.'])
}

/// Apps of macOS that run the file they are given: terminals, and what starts
/// Python, Java or Windows programs. macOS gives an app and no command.
const RUNNING_APPS: &[&str] = &[
    "alacritty",
    "automator application stub",
    "crossover",
    "ghostty",
    "hyper",
    "iterm",
    "jar launcher",
    "java web start",
    "javalauncher",
    "kitty",
    "python launcher",
    "terminal",
    "warp",
    "wezterm",
    "wine",
    "wine devel",
    "wine stable",
    "wine staging",
];

/// Whether the macOS app at `bundle` runs the file it is given, by its name
/// without a version.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn runs_as_app(bundle: &Path) -> bool {
    let Some(name) = bundle.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".app").unwrap_or(&name);
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | ' '));
    RUNNING_APPS.contains(&name)
}

/// The name of the program `word` starts, without its folder, its version and
/// Windows' ending.
fn program(word: &str) -> String {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-'))
        .to_owned()
}

/// `command` in words, with its quotes taken off.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut begun = false;
    for c in command.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => word.push(c),
            None if matches!(c, '"' | '\'') => {
                quote = Some(c);
                begun = true;
            }
            None if c.is_whitespace() => {
                if begun || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                begun = false;
            }
            None => word.push(c),
        }
    }
    if begun || !word.is_empty() {
        words.push(word);
    }
    words
}

/// Whether a file that starts with `sample` is text, which an editor can show
/// without running it.
pub(crate) fn reads_as_text(sample: &[u8]) -> bool {
    // Windows' own scripts can be UTF-16, whose letters have zero bytes.
    let wide = sample.starts_with(&[0xff, 0xfe]) || sample.starts_with(&[0xfe, 0xff]);
    wide || !sample.contains(&0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(system: System, name: &str) -> bool {
        runs_by_ending(system, Path::new(name))
    }

    /// Each ending counts in whichever case it is written, and only at the
    /// end of the name.
    fn assert_programs(system: System, endings: &[&str]) {
        for ending in endings {
            for ending in [
                (*ending).to_owned(),
                ending.to_uppercase(),
                ending[..1].to_uppercase() + &ending[1..],
            ] {
                assert!(
                    runs(system, &format!("a.{ending}")),
                    "{system:?}: .{ending}"
                );
                assert!(
                    !runs(system, &format!("a.{ending}.pdf")),
                    "{system:?}: .{ending}.pdf"
                );
            }
        }
    }

    fn assert_documents(system: System, names: &[&str]) {
        for name in names {
            assert!(!runs(system, name), "{system:?}: {name}");
        }
    }

    const EVERYWHERE: &[&str] = &[
        "report.pdf",
        "notes.md",
        "photo.JPG",
        "data.json",
        "main.rs",
        "Makefile",
        "jar",
        "archive.zip",
    ];

    #[test]
    fn windows_installers_scripts_and_shortcuts_are_programs() {
        assert_programs(
            System::Windows,
            &[
                "jar",
                "jnlp",
                "msi",
                "msp",
                "bat",
                "cmd",
                "ps1",
                "vbs",
                "vbe",
                "js",
                "jse",
                "wsf",
                "wsh",
                "hta",
                "scr",
                "com",
                "pif",
                "cpl",
                "reg",
                "lnk",
                "url",
                "scf",
                "chm",
                "appref-ms",
                "msix",
                "appx",
                "exe",
            ],
        );
        // Windows itself opens these as `a.bat`.
        for name in ["a.bat.", "a.bat ", "a.bat. .", "a.bat::$DATA"] {
            assert!(runs(System::Windows, name), "{name:?}");
        }
        assert_documents(System::Windows, EVERYWHERE);
    }

    #[test]
    fn macos_scripts_packages_and_locations_are_programs() {
        assert_programs(
            System::MacOs,
            &[
                "jar",
                "jnlp",
                "command",
                "tool",
                "terminal",
                "workflow",
                "action",
                "scpt",
                "applescript",
                "app",
                "pkg",
                "mpkg",
                "prefPane",
                "fileloc",
                "inetloc",
                "webloc",
                "mobileconfig",
            ],
        );
        assert_documents(System::MacOs, EVERYWHERE);
        // An editor opens these; the execute bit is looked at apart.
        assert_documents(System::MacOs, &["app.js", "build.sh", "main.py", "a.bat"]);
    }

    #[test]
    fn linux_launchers_and_packages_are_programs() {
        assert_programs(
            System::Linux,
            &[
                "jar",
                "jnlp",
                "desktop",
                "AppImage",
                "run",
                "flatpakref",
                "snap",
                "deb",
                "rpm",
            ],
        );
        assert_documents(System::Linux, EVERYWHERE);
        assert_documents(System::Linux, &["app.js", "build.sh", "main.py", "a.bat"]);
    }

    #[test]
    fn a_command_that_hands_the_file_to_a_runtime_runs_it() {
        for command in [
            "java -jar %f",
            "/usr/lib/jvm/java-21/bin/java -jar %F",
            "env _JAVA_OPTIONS=-Xmx1g java -Dsun.java2d=true -jar %u",
            "python3.12 %f",
            "wine start /unix %f",
            r#""C:\Program Files\Java\bin\javaw.exe" -jar "%1" %*"#,
            r#"C:\Windows\py.exe "%L" %*"#,
            r#""C:\Program Files\Git\git-bash.exe" --no-cd "%L" %*"#,
            r#"C:\Windows\System32\WScript.exe "%1" %*"#,
        ] {
            assert!(runs_its_file(command), "{command}");
        }
        for command in [
            "gedit %U",
            "/usr/bin/flatpak run org.gimp.GIMP @@u %U @@",
            "python3 /usr/share/editor/main.py %F",
            "java -jar /opt/reader/reader.jar %f",
            r#""C:\Program Files\Editor\Code.exe" "%1""#,
            r"C:\Windows\system32\NOTEPAD.EXE %1",
            "",
        ] {
            assert!(!runs_its_file(command), "{command}");
        }
    }

    #[test]
    fn a_mac_app_that_runs_its_file_is_told_from_an_editor() {
        for bundle in [
            "/System/Applications/Utilities/Terminal.app",
            "/Applications/iTerm.app",
            "/Applications/iTerm2.app",
            "/Applications/Python 3.12/Python Launcher.app",
            "/Applications/Python Launcher 3.12.app",
            "/System/Library/CoreServices/JavaLauncher.app",
            "/Applications/Wine Stable.app",
        ] {
            assert!(runs_as_app(Path::new(bundle)), "{bundle}");
        }
        for bundle in [
            "/System/Applications/TextEdit.app",
            "/Applications/Xcode.app",
            "/Applications/Visual Studio Code.app",
            "/Applications/Terminal Notes.app",
            "/Applications/Terminal.app/Reader.app",
            "",
        ] {
            assert!(!runs_as_app(Path::new(bundle)), "{bundle}");
        }
    }

    #[test]
    fn a_script_is_a_program_that_is_text() {
        assert!(reads_as_text(b"#!/bin/sh\necho sample\n"));
        assert!(reads_as_text(b""));
        assert!(reads_as_text(b"\xff\xfeW\0i\0n\0"));
        assert!(!reads_as_text(b"PK\x03\x04\x14\0\x08\0"));
        assert!(!reads_as_text(b"\x7fELF\x02\x01\x01\0"));
    }
}
