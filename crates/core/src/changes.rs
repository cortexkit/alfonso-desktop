//! How a change set an agent sends with `say` is named and linked: the
//! repository and the change (a pull request, a commit or a range of
//! commits), each linked to its web page when the repository is on GitHub,
//! and the files a card lists before it says how many more there are.

use crate::wire::transcript::{DiffFile, SayMedia};

/// How many files a change set's card lists before "and N more files".
pub const CARD_FILES: usize = 4;

/// The repository a change set is in: "owner/name", or a checkout's name
/// alone when it names no owner. None when it names no repository.
pub fn repo_label(media: &SayMedia) -> Option<String> {
    let repo = media.repo.as_ref()?;
    Some(match &repo.owner {
        Some(owner) => format!("{owner}/{}", repo.name),
        None => repo.name.clone(),
    })
}

/// The change, in words: "Pull request #214", "Commit bbbbbbb" or
/// "Changes ccccccc…ddddddd", with commits shortened as git shortens them.
/// None when the change set names none of the three.
pub fn change_label(media: &SayMedia) -> Option<String> {
    if let Some(pr) = &media.pr {
        return Some(format!("Pull request #{}", pr.number));
    }
    if let Some(commit) = &media.commit {
        return Some(format!("Commit {}", short(commit)));
    }
    let range = media.range.as_ref()?;
    Some(format!(
        "Changes {}\u{2026}{}",
        short(&range.base),
        short(&range.head)
    ))
}

/// A change set's name for the reader's title and a screen reader: the
/// change, then its repository, "Pull request #214 · ada-example/order-emails".
pub fn title(media: &SayMedia) -> String {
    let named = [change_label(media), repo_label(media)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    if named.is_empty() {
        "Changes".into()
    } else {
        named.join(" \u{b7} ")
    }
}

/// The line under the reader's title: how many files, the totals, and the
/// commit a pull request was at, "3 files · +45 −8 · head aaaaaaa". A total
/// the record doesn't give is left out.
pub fn detail(media: &SayMedia) -> String {
    let files = match media.files.len() {
        1 => "1 file".to_string(),
        n => format!("{n} files"),
    };
    let totals = match (media.added, media.removed) {
        (Some(added), Some(removed)) => Some(format!("+{added} \u{2212}{removed}")),
        (Some(added), None) => Some(format!("+{added}")),
        (None, Some(removed)) => Some(format!("\u{2212}{removed}")),
        (None, None) => None,
    };
    let head = media
        .pr
        .as_ref()
        .and_then(|pr| pr.head.as_deref())
        .map(|head| format!("head {}", short(head)));
    [Some(files), totals, head]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The change, its files and totals, and what pressing the card does.
pub fn card_words(media: &SayMedia) -> String {
    format!(
        "Changes: {}, {}{}. Open them.",
        title(media),
        match media.files.len() {
            1 => "1 file".to_string(),
            n => format!("{n} files"),
        },
        crate::panes::changes_view::totals_words(media.added, media.removed)
    )
}

/// A commit as git shows it in short.
pub fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// The repository's page, only for a repository on GitHub, the one host whose
/// addresses this app knows. The parts come from the agent's record, so each
/// must be a plain name, or no address is made: a name holding a slash could
/// point the address anywhere on the host.
pub fn repo_url(media: &SayMedia) -> Option<String> {
    let repo = media.repo.as_ref()?;
    if repo.host.as_deref() != Some("github.com") {
        return None;
    }
    let owner = repo.owner.as_deref().filter(|owner| plain_name(owner))?;
    plain_name(&repo.name).then(|| format!("https://github.com/{owner}/{}", repo.name))
}

/// The change's page on GitHub: the pull request, the commit, or the
/// comparison of the range's two commits. None off GitHub, or when a commit
/// isn't a commit id.
pub fn change_url(media: &SayMedia) -> Option<String> {
    let repo = repo_url(media)?;
    if let Some(pr) = &media.pr {
        return Some(format!("{repo}/pull/{}", pr.number));
    }
    if let Some(commit) = media.commit.as_deref().filter(|sha| commit_id(sha)) {
        return Some(format!("{repo}/commit/{commit}"));
    }
    let range = media.range.as_ref()?;
    (commit_id(&range.base) && commit_id(&range.head))
        .then(|| format!("{repo}/compare/{}...{}", range.base, range.head))
}

/// What a card says after the files it lists: "and 1 more file", "and 6 more
/// files". None when it lists them all.
pub fn more_files(media: &SayMedia) -> Option<String> {
    match media.files.len().saturating_sub(CARD_FILES) {
        0 => None,
        1 => Some("and 1 more file".into()),
        more => Some(format!("and {more} more files")),
    }
}

/// The letter a file shows by: R for a renamed file, B for a binary one, M
/// for any other change. A change set's record doesn't say whether a file
/// was added or deleted, so those show as M too.
pub fn letter(file: &DiffFile) -> char {
    if file.from.is_some() {
        'R'
    } else if file.binary {
        'B'
    } else {
        'M'
    }
}

/// A name GitHub allows for an owner or a repository.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A full or shortened commit id: hex digits only.
fn commit_id(sha: &str) -> bool {
    (7..=64).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::transcript::{CommitRange, DiffRepo, PullRequest};

    fn on_github(owner: &str, name: &str) -> SayMedia {
        SayMedia {
            kind: "diff".into(),
            repo: Some(DiffRepo {
                host: Some("github.com".into()),
                owner: Some(owner.into()),
                name: name.into(),
            }),
            ..Default::default()
        }
    }

    /// A pull request, a commit and a range each read and link as GitHub
    /// shows them; a checkout with no owner shows its name and links
    /// nowhere.
    #[test]
    fn each_kind_of_change_is_named_and_linked() {
        let mut pr = on_github("ada-example", "order-emails");
        pr.pr = Some(PullRequest {
            number: 214,
            head: None,
        });
        assert_eq!(repo_label(&pr).as_deref(), Some("ada-example/order-emails"));
        assert_eq!(change_label(&pr).as_deref(), Some("Pull request #214"));
        assert_eq!(
            title(&pr),
            "Pull request #214 \u{b7} ada-example/order-emails"
        );
        assert_eq!(
            change_url(&pr).as_deref(),
            Some("https://github.com/ada-example/order-emails/pull/214")
        );
        let mut commit = on_github("ada-example", "order-emails");
        commit.commit = Some("b".repeat(40));
        assert_eq!(change_label(&commit).as_deref(), Some("Commit bbbbbbb"));
        assert_eq!(
            change_url(&commit),
            Some(format!(
                "https://github.com/ada-example/order-emails/commit/{}",
                "b".repeat(40)
            ))
        );
        let mut range = SayMedia {
            kind: "diff".into(),
            repo: Some(DiffRepo {
                host: None,
                owner: None,
                name: "notes".into(),
            }),
            range: Some(CommitRange {
                base: "c".repeat(40),
                head: "d".repeat(40),
            }),
            ..Default::default()
        };
        assert_eq!(repo_label(&range).as_deref(), Some("notes"));
        assert_eq!(
            change_label(&range).as_deref(),
            Some("Changes ccccccc\u{2026}ddddddd")
        );
        assert_eq!((repo_url(&range), change_url(&range)), (None, None));
        range.repo = on_github("ada-example", "notes").repo;
        assert_eq!(
            change_url(&range),
            Some(format!(
                "https://github.com/ada-example/notes/compare/{}...{}",
                "c".repeat(40),
                "d".repeat(40)
            ))
        );
    }

    /// The parts of an address come from the agent's record, so a name that
    /// isn't plain, another host, or a commit that isn't hex makes none.
    #[test]
    fn an_address_is_made_only_from_plain_names() {
        assert_eq!(
            repo_url(&on_github("ada-example", "order-emails")).as_deref(),
            Some("https://github.com/ada-example/order-emails")
        );
        assert_eq!(repo_url(&on_github("..", "x")), None);
        assert_eq!(repo_url(&on_github("a/b", "x")), None);
        assert_eq!(repo_url(&on_github("a", "x?y")), None);
        let mut elsewhere = on_github("ada-example", "order-emails");
        elsewhere.repo.as_mut().unwrap().host = Some("gitlab.com".into());
        assert_eq!(repo_url(&elsewhere), None);
        let mut commit = on_github("ada-example", "order-emails");
        commit.commit = Some("../../evil".into());
        assert_eq!(change_url(&commit), None);
    }

    /// A card lists four files and counts the rest.
    #[test]
    fn a_card_counts_the_files_past_the_fourth() {
        let file = |path: &str| DiffFile {
            path: path.into(),
            from: None,
            added: Some(1),
            removed: Some(0),
            binary: false,
        };
        let mut media = on_github("ada-example", "order-emails");
        media.files = (0..4).map(|i| file(&format!("f{i}"))).collect();
        assert_eq!(more_files(&media), None);
        media.files.push(file("f4"));
        assert_eq!(more_files(&media).as_deref(), Some("and 1 more file"));
        media.files.extend((5..10).map(|i| file(&format!("f{i}"))));
        assert_eq!(more_files(&media).as_deref(), Some("and 6 more files"));
        media.added = Some(45);
        media.removed = Some(8);
        media.pr = Some(PullRequest {
            number: 214,
            head: Some("a".repeat(40)),
        });
        assert_eq!(
            detail(&media),
            "10 files \u{b7} +45 \u{2212}8 \u{b7} head aaaaaaa"
        );
    }
}
