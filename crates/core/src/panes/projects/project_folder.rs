//! A project is the folder containing Git’s data, not Git’s data itself.

pub const GIT_FOLDER: &str = "This is Git’s own folder. Choose the folder that it is in.";

pub fn check_here(path: &str) -> Result<(), &'static str> {
    check(path, cfg!(windows))
}

/// A paired computer lists absolute paths. A drive letter or two leading backslashes tell us
/// to use Windows separators and case, not the rules of the computer drawing it.
pub fn check_listed(path: &str) -> Result<(), &'static str> {
    let windows = path.starts_with("\\\\")
        || matches!(path.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    check(path, windows)
}

fn check(path: &str, windows: bool) -> Result<(), &'static str> {
    let separators = |c| c == '/' || (windows && c == '\\');
    let path = if windows && path.as_bytes().get(1) == Some(&b':') {
        &path[2..]
    } else {
        path
    };
    let verbatim = path.starts_with("\\\\?\\");
    let git = path.split(separators).any(|part| {
        if windows {
            let part = if verbatim {
                part
            } else {
                part.trim_end_matches(['.', ' '])
            };
            part.eq_ignore_ascii_case(".git")
        } else {
            part == ".git"
        }
    });
    if git { Err(GIT_FOLDER) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_picker_rejects_git_path_components_using_the_folders_own_path_rules() {
        for bad in [
            "/work/.git",
            "/work/.git/objects",
            r"C:\work\.GIT",
            "C:/work/.Git/refs",
            r"\\host\share\.git\objects",
            r"C:\work\.git. ",
        ] {
            assert_eq!(check_listed(bad), Err(GIT_FOLDER), "{bad}");
        }
        for allowed in [
            "/work/.GIT",
            r"/work/a\.git",
            "/work/.github",
            "/work/project.git",
            r"C:\work\.GitHub",
            r"C:\work\project.git",
        ] {
            assert_eq!(check_listed(allowed), Ok(()), "{allowed}");
        }
    }
}
