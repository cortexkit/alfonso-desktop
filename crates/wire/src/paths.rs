//! Paths as any computer writes them.
//!
//! A path on a card or in a tool's call can come from a Windows computer while
//! this one runs macOS. `std::path` knows only the rules of the system the app
//! runs on, so it can't take such a path apart. Nothing here looks at a disk.

/// What an absolute path starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// `/`
    Unix,
    /// `C:\` or `C:/`
    Drive,
    /// `\\server\share`
    Share,
}

/// Where `path` starts from; none for one that isn't absolute.
pub fn root(path: &str) -> Option<Root> {
    match path.as_bytes() {
        [b'/', ..] => Some(Root::Unix),
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => Some(Root::Drive),
        [b'\\', b'\\', ..] => {
            let mut parts = path[2..].split(['/', '\\']);
            let both = [parts.next(), parts.next()]
                .iter()
                .all(|part| part.is_some_and(|part| !part.is_empty()));
            both.then_some(Root::Share)
        }
        _ => None,
    }
}

/// The folder `path` is in and its last part. The folder is none for a bare
/// name, and for a path that ends in a separator or is a root itself, which
/// is given back whole.
///
/// A backslash is part of a name in a path that starts with `/`, and a
/// separator in any other: a relative path doesn't say which system it is
/// from, and names with a backslash are rare.
pub fn split(path: &str) -> (Option<&str>, &str) {
    let separators: &[char] = match root(path) {
        Some(Root::Unix) => &['/'],
        _ => &['/', '\\'],
    };
    let Some(at) = path.rfind(separators) else {
        return (None, path);
    };
    let name = &path[at + 1..];
    // The separator of a root belongs to the folder: "/", "C:\".
    let folder = match &path[..at] {
        "" => &path[..=at],
        drive if drive.len() == 2 && root(path) == Some(Root::Drive) => &path[..=at],
        folder => folder,
    };
    // `\\server\share` is a root as `C:\` is, and has no folder above it.
    let share = path.starts_with("\\\\") && root(folder) != Some(Root::Share);
    if name.is_empty() || share {
        return (None, path);
    }
    (Some(folder), name)
}

/// The last part of `path`, as [`split`] gives it.
pub fn name(path: &str) -> &str {
    split(path).1
}

/// The parts of an absolute path after its root's own separators.
fn parts(path: &str, root: Root) -> impl Iterator<Item = &str> {
    let separators: &[char] = match root {
        Root::Unix => &['/'],
        Root::Drive | Root::Share => &['/', '\\'],
    };
    path.split(separators)
        .filter(|part| !matches!(*part, "" | "."))
}

/// How many folders deep `folder` is when `path` is that folder or lies in it;
/// none when it doesn't, or when one of the two isn't absolute. Windows
/// doesn't tell capital letters from small ones.
pub fn depth_of(folder: &str, path: &str) -> Option<usize> {
    let from = root(folder).filter(|from| root(path) == Some(*from))?;
    let mut inside = parts(path, from);
    let mut depth = 0;
    for part in parts(folder, from) {
        let same = inside.next().is_some_and(|other| match from {
            Root::Unix => part == other,
            Root::Drive | Root::Share => part.eq_ignore_ascii_case(other),
        });
        if !same {
            return None;
        }
        depth += 1;
    }
    Some(depth)
}

/// Whether two paths name the same place by the rules of the system they are
/// from: `C:\Work` and `c:/work/` do, `/Work` and `/work` don't. Two that
/// aren't absolute do only when they are written alike.
pub fn same(a: &str, b: &str) -> bool {
    a == b || depth_of(a, b).is_some_and(|depth| depth_of(b, a) == Some(depth))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_paths_are_the_same_by_the_rules_of_their_own_system() {
        for (a, b, is) in [
            ("/Work", "/Work/", true),
            ("/Work", "/work", false),
            ("/Work", "/Work/garden", false),
            ("C:\\Work\\garden", "c:/work/garden/", true),
            ("C:\\Work", "D:\\Work", false),
            ("\\\\server\\share", "\\\\SERVER\\share", true),
            ("/Work", "C:\\Work", false),
            ("garden", "garden", true),
            ("garden", "Garden", false),
        ] {
            assert_eq!(same(a, b), is, "{a} and {b}");
            assert_eq!(same(b, a), is, "{b} and {a}");
        }
    }

    #[test]
    fn a_path_is_absolute_by_the_rules_of_the_system_it_is_from() {
        for (path, is) in [
            ("/home/ada", Some(Root::Unix)),
            ("C:\\Users\\ada", Some(Root::Drive)),
            ("c:/home/ada", Some(Root::Drive)),
            ("\\\\server\\share", Some(Root::Share)),
            ("\\\\server\\share\\a.txt", Some(Root::Share)),
            ("C:", None),
            ("C:report.txt", None),
            ("\\\\server", None),
            ("\\\\\\share", None),
            ("\\Users\\ada", None),
            ("src/main.rs", None),
            ("~/notes", None),
            ("", None),
        ] {
            assert_eq!(root(path), is, "{path}");
        }
    }

    #[test]
    fn a_folder_holds_what_lies_in_it_on_its_own_system() {
        for (folder, path, depth) in [
            ("/Work", "/Work/garden", Some(1)),
            ("/Work/", "/Work", Some(1)),
            ("/", "/Work", Some(0)),
            ("/Work", "/Workshop", None),
            ("/Work", "/work", None),
            ("/Work/garden", "/Work", None),
            ("C:\\Work", "c:\\work\\garden", Some(2)),
            ("C:\\Work", "C:/Work/garden", Some(2)),
            ("C:\\Work", "D:\\Work", None),
            ("\\\\server\\share", "\\\\server\\share\\garden", Some(2)),
            ("\\\\server\\share", "/server/share/garden", None),
            ("Work", "Work/garden", None),
        ] {
            assert_eq!(depth_of(folder, path), depth, "{path} in {folder}");
        }
    }

    #[test]
    fn a_path_from_any_system_is_split_before_its_last_part() {
        for (path, folder, name) in [
            ("/home/ada/a.txt", Some("/home/ada"), "a.txt"),
            ("/a.txt", Some("/"), "a.txt"),
            ("/odd/na\\me", Some("/odd"), "na\\me"),
            ("C:\\Users\\ada\\a.txt", Some("C:\\Users\\ada"), "a.txt"),
            ("C:\\a.txt", Some("C:\\"), "a.txt"),
            ("C:/Work/a.txt", Some("C:/Work"), "a.txt"),
            (
                "\\\\server\\share\\a.txt",
                Some("\\\\server\\share"),
                "a.txt",
            ),
            ("src\\main.rs", Some("src"), "main.rs"),
            ("src/main.rs", Some("src"), "main.rs"),
            ("main.rs", None, "main.rs"),
            ("src/", None, "src/"),
            ("C:\\", None, "C:\\"),
            ("/", None, "/"),
            ("\\\\server", None, "\\\\server"),
            ("\\\\server\\share", None, "\\\\server\\share"),
            ("", None, ""),
        ] {
            assert_eq!(split(path), (folder, name), "{path}");
        }
    }
}
