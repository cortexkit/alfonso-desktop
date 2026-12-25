use alfonso_core::{
    history::Document,
    links::folder_child,
    wire::folders::{Entry, Failure, Kind, Listing},
};

use super::super::{Reply, active_mut, open};
use crate::state::App;

#[derive(Clone, Copy)]
pub(crate) enum FolderScene {
    Rest,
    Inside,
    Narrow,
    Many,
    Refused,
    Long,
}

pub(crate) const FOLDER_SCENES: &[crate::Scene] = &[
    ("folder-rest", |s| folder_scene(s, FolderScene::Rest)),
    ("folder-inside", |s| folder_scene(s, FolderScene::Inside)),
    ("folder-narrow", |s| folder_scene(s, FolderScene::Narrow)),
    ("folder-many", |s| folder_scene(s, FolderScene::Many)),
    ("folder-refused", |s| folder_scene(s, FolderScene::Refused)),
    ("folder-long", |s| folder_scene(s, FolderScene::Long)),
];

pub(super) fn path(relative: &str) -> String {
    dirs::home_dir()
        .unwrap_or_else(|| "/home/ada".into())
        .join(relative)
        .to_string_lossy()
        .into_owned()
}

pub(super) const ROOT: &str =
    "Work/Projects/phrasebook/word-search/.cortexkit/internal-docs/research/sorting-test-runs";
pub(super) const INSIDE: &str = "list19-pass1";
pub(super) const SHOTS: &str = "Work/Projects/bakery-orders/out/screenshots";
pub(super) const REFUSED: &str = ".ssh";
#[cfg(test)]
pub(super) const READ_ME_TITLE: &str = "Sorting test: list 19, pass 1";

const README: &str = "# Sorting test: list 19, pass 1\n\n- **Settings:** list12 with one change: the paragraph about rare words is a table tied to what the reader opened (wording 4b)\n- **Search wording:** wording-4b. **Model:** `google/gemini-4-example:high`.\n- **Tokens:** new input 1,204,500; cache reads 42,310,800; output 126,400.\n- **Against the key:** agrees with the key: 118; not scored: 12; second copy kept: 5; wrong, kept: 3.\n\nRows where the search and the key disagree come first, then the rows that are not scored, then the rows that agree.\n\n| Disagrees | Entry | Text | Search |\n|-----------|--------|------|--------|\n| SECOND COPY KEPT | 1042 | Carrot cake and carrot bread share their first word in both… | keep |\n| WRONG, KEPT | 2210 | Words for the weather stand in three groups in the printed… | keep |\n| SECOND COPY KEPT | 2218 | The list of birds needs `latin` for names that… | keep |\n";

fn entry(name: impl Into<String>, size: Option<u64>) -> Entry {
    Entry {
        name: name.into(),
        size,
        kind: if size.is_some() {
            Kind::File
        } else {
            Kind::Folder
        },
        modified_ms: 0,
    }
}

fn store(s: &mut App, path: &str, entries: Vec<Entry>, total: usize) {
    s.documents.folder_samples.insert(
        path.into(),
        Ok(Listing {
            path: path.into(),
            total,
            truncated: entries.len() < total,
            entries,
        }),
    );
}

pub(super) fn samples(s: &mut App) {
    let root = path(ROOT);
    let inner = folder_child(&root, INSIDE).unwrap();
    let mut entries = vec![entry("list19-pass1", None), entry("list19-pass2", None)];
    for list in 20..24 {
        for pass in 1..4 {
            entries.push(entry(format!("list{list}-pass{pass}"), None));
        }
    }
    entries.extend([
        entry("list20-row-review-1201.md", Some(4800)),
        entry("list23-remaining-14-1202.md", Some(24000)),
    ]);
    store(s, &root, entries, 16);
    store(
        s,
        &inner,
        vec![
            entry("README.md", Some(149000)),
            entry("transcript-s1.md", Some(635000)),
            entry("transcript-s2.md", Some(621000)),
            entry("transcript-s3.md", Some(562000)),
            entry("transcript-s4.md", Some(739000)),
        ],
        5,
    );
    s.documents.samples.insert(root, Reply::Folder);
    s.documents.samples.insert(
        folder_child(&inner, "README.md").unwrap(),
        Reply::File(README.as_bytes().to_vec().into()),
    );
    s.documents.samples.insert(
        folder_child(&inner, "transcript-s1.md").unwrap(),
        Reply::File(b"# First transcript".to_vec().into()),
    );

    let shots = path(SHOTS);
    let names = [
        "order-closed.png",
        "order-files.png",
        "order-form-earlier.png",
        "order-form.png",
        "order-plain.png",
        "order-replied.png",
    ];
    let mut entries = names
        .into_iter()
        .map(|name| entry(name, Some(212000)))
        .collect::<Vec<_>>();
    entries.extend((0..494).map(|id| entry(format!("window-{id:03}.png"), Some(212000))));
    store(s, &shots, entries, 2341);
    s.documents
        .folder_samples
        .insert(path(REFUSED), Err(Failure::Denied));
}

pub(crate) fn folder_scene(s: &mut App, scene: FolderScene) {
    samples(s);
    let mut trail = None;
    let mut long = None;
    let path = match scene {
        FolderScene::Rest => format!("{}/", path(ROOT)),
        FolderScene::Inside | FolderScene::Narrow => {
            if matches!(scene, FolderScene::Narrow) {
                s.documents.layout.width = Some(560.);
            }
            let root = path(ROOT);
            trail = Some(root.clone());
            root
        }
        FolderScene::Many => format!("{}/", path(SHOTS)),
        FolderScene::Refused => {
            s.documents.layout.width = Some(760.);
            format!("{}/", path(REFUSED))
        }
        FolderScene::Long => {
            let root = path(&format!("Work/{}", "LongFolderName".repeat(16)));
            let file = format!("{}.md", "LongFileName".repeat(18));
            s.documents.samples.insert(
                folder_child(&root, &file).unwrap(),
                Reply::File(b"# File with a long name".to_vec().into()),
            );
            store(
                s,
                &root,
                vec![entry(file, Some(45_200)), entry("README.md", Some(149_000))],
                2,
            );
            long = Some(root.clone());
            format!("{root}/")
        }
    };
    open(
        s,
        Document::File {
            path,
            line: None,
            last_line: None,
            from: None,
        },
        None,
    );
    if let Some(root) = trail {
        let listing = s.documents.folder_samples[&root].clone();
        let view = active_mut(&mut s.windows.scene_mut().dialog).unwrap();
        view.open_folder(&root);
        let folder = view.folder.as_mut().unwrap();
        folder.model.land(listing);
        folder.model.open(0);
        view.reset_folder_file(&mut s.documents);
        if matches!(scene, FolderScene::Inside) {
            let folder = view.folder.as_mut().unwrap();
            folder
                .model
                .land(s.documents.folder_samples[folder.model.path()].clone());
            held_sample_file(s);
        }
    } else if let Some(long) = long {
        let folder = active_mut(&mut s.windows.scene_mut().dialog)
            .unwrap()
            .folder
            .as_mut()
            .unwrap();
        folder.model.land(s.documents.folder_samples[&long].clone());
        folder.model.open(0);
        held_sample_file(s);
    }
}

fn held_sample_file(s: &mut App) {
    // Start with a completed read so a still image shows the file, not its loading state.
    let view = active_mut(&mut s.windows.scene_mut().dialog).unwrap();
    let path = view
        .folder
        .as_ref()
        .unwrap()
        .model
        .picked()
        .unwrap()
        .to_owned();
    if let Some(reply) = s.documents.samples.get(&path).cloned() {
        view.folder_file(&mut s.documents, path, None);
        view.started = true;
        view.show(reply, (&s.data, &s.drafts), &s.model);
    }
}
