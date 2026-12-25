//! The command-line reader: how each system splits a line, the variables
//! before the program, the server's name, and the texts it turns away.

use super::super::{OPEN_QUOTE, UNREADABLE};
use super::*;

/// What `text` fills in: the name, the program, its arguments, and its
/// variables with their values.
type Filled = (String, String, Vec<String>, Vec<(String, String)>);

fn filled(text: &str, shell: Shell) -> Filled {
    let Read::Rows(mut rows) = read(text, shell) else {
        panic!("{text:?} isn't read");
    };
    assert_eq!(rows.len(), 1);
    let row = rows.remove(0);
    assert!(!format!("{row:?}").contains("sentinel"), "{row:?}");
    let program = row.program.expect("a program");
    assert_eq!(program.cwd, None);
    let env = program
        .env
        .iter()
        .map(|one| (one.name.clone(), one.value.reveal().to_owned()))
        .collect();
    (row.name, program.command, program.args.to_vec(), env)
}

fn words(text: &str, shell: Shell) -> Vec<String> {
    let (_, program, mut args, _) = filled(text, shell);
    args.insert(0, program);
    args
}

#[test]
fn quotes_and_backslashes_split_as_a_shell_does() {
    for (text, expected) in [
        ("notes", &["notes"][..]),
        ("npx  -y\tnotes ", &["npx", "-y", "notes"]),
        (
            r#"notes "two words" 'three  more words'"#,
            &["notes", "two words", "three  more words"],
        ),
        (r#"notes "" ''"#, &["notes", "", ""]),
        (r#"notes a"b c"d"#, &["notes", "ab cd"]),
        (r"notes two\ words", &["notes", "two words"]),
        (
            r#"notes "say \"hi\"" "a\\b" "c\d" "\$HOME""#,
            &["notes", r#"say "hi""#, r"a\b", r"c\d", "$HOME"],
        ),
        (r#"notes 'it is \ "so"'"#, &["notes", r#"it is \ "so""#]),
        (r"notes \", &["notes", r"\"]),
        // Nothing is filled in and nothing joined to another command.
        ("notes $HOME ~ a&b", &["notes", "$HOME", "~", "a&b"]),
        ("npx \\\n  -y \\\r\n  notes", &["npx", "-y", "notes"]),
        ("notes \"a\nb\"", &["notes", "a\nb"]),
    ] {
        assert_eq!(words(text, Shell::Unix), expected, "{text:?}");
    }
}

#[test]
fn a_windows_path_keeps_its_backslashes_on_windows() {
    let text = r#"C:\Tools\notes.exe --root "C:\My Notes\" 'D:\x y' \\studio\notes"#;
    assert_eq!(
        words(text, Shell::Windows),
        [
            r"C:\Tools\notes.exe",
            "--root",
            r"C:\My Notes\",
            r"D:\x y",
            r"\\studio\notes"
        ]
    );
    assert_eq!(filled(text, Shell::Windows).0, "notes");
    let quoted = r#""C:\Program Files\notes\notes.EXE" --local"#;
    assert_eq!(
        words(quoted, Shell::Windows),
        [r"C:\Program Files\notes\notes.EXE", "--local"]
    );
}

#[test]
fn leading_assignments_become_variables() {
    let (name, program, args, env) = filled(
        r#"NOTES_TOKEN=sentinel-1 REGION="eu north" EMPTY= npx -y notes MODE=dev"#,
        Shell::Unix,
    );
    assert_eq!((name.as_str(), program.as_str()), ("notes", "npx"));
    assert_eq!(
        args,
        ["-y", "notes", "MODE=dev"],
        "after the program it is an argument"
    );
    let env: Vec<_> = env
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        env,
        [
            ("NOTES_TOKEN", "sentinel-1"),
            ("REGION", "eu north"),
            ("EMPTY", "")
        ]
    );
    // `env` before them says the same.
    let (_, program, _, env) = filled("env TOKEN=sentinel-1 TOKEN=sentinel-2 notes", Shell::Unix);
    assert_eq!(program, "notes");
    assert_eq!(
        env,
        [("TOKEN".to_owned(), "sentinel-2".to_owned())],
        "the last one counts"
    );
    // A word that couldn't name a variable is the program.
    assert_eq!(words("9A=1 notes", Shell::Unix), ["9A=1", "notes"]);
}

#[test]
fn what_is_no_command_says_so() {
    for shell in [Shell::Unix, Shell::Windows] {
        for (text, said) in [
            (r#"notes "a b"#, OPEN_QUOTE),
            ("notes 'a b", OPEN_QUOTE),
            ("notes\nnpx other", UNREADABLE),
            ("TOKEN=sentinel-1", UNREADABLE),
            ("''", UNREADABLE),
            ("notes \0", UNREADABLE),
            // Keys and headers, which would show as a program's name.
            ("key-0123456789abcdefghij", UNREADABLE),
            ("Bearer abc", UNREADABLE),
            ("X-API-Key: abc", UNREADABLE),
        ] {
            assert_eq!(read(text, shell).said(), Some(said), "{text:?}");
        }
        assert_eq!(
            read(&"a".repeat(MAX_BYTES + 1), shell).said(),
            Some(UNREADABLE)
        );
        // Long names of programs are none.
        assert_eq!(
            words("mcp-server-filesystem", shell),
            ["mcp-server-filesystem"]
        );
        assert_eq!(
            words("/opt/notes-0.1.2/bin/notes", shell),
            ["/opt/notes-0.1.2/bin/notes"]
        );
    }
    assert_eq!(read(r"notes 'a\'", Shell::Unix).said(), None);
}

#[test]
fn the_name_comes_from_the_package_or_the_program() {
    for (text, name) in [
        (
            "npx -y @modelcontextprotocol/server-filesystem /home/ada",
            "server-filesystem",
        ),
        ("npx @acme/notes@1.2.0 --local", "notes"),
        ("npx --yes --package=@acme/notes notes-mcp", "notes"),
        ("npx -p @acme/notes@latest notes-mcp", "notes"),
        ("/usr/local/bin/npx -y notes@latest", "notes"),
        ("uvx mcp-server-git", "mcp-server-git"),
        ("uvx --python 3.12 'notes[all]==1.2'", "notes"),
        (
            "uvx --from git+https://github.com/acme/notes.git notes-mcp",
            "notes",
        ),
        ("pipx run notes", "notes"),
        ("pnpm dlx notes", "notes"),
        ("npm exec notes", "notes"),
        ("npm install notes", "npm"),
        ("npx", "npx"),
        ("npx -y", "npx"),
        ("node /srv/notes/index.js", "node"),
        ("/opt/notes/bin/notes-index --local", "notes-index"),
    ] {
        assert_eq!(filled(text, Shell::Unix).0, name, "{text}");
    }
}
