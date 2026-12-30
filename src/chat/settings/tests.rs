use super::*;
use crate::chat::levels::{Kind, Level};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!(
            "alfonso-chat-levels-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// Starts as the app does, and waits until its files are written.
    fn start(&self, looks_only: bool) -> (File, Levels) {
        let (mut file, levels) = File::open(Some(&self.0));
        file.keep_taken_over(&levels, looks_only);
        file.saves.wait(std::time::Duration::from_secs(5));
        (file, levels)
    }

    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn grouped(level: Level) -> Levels {
    let mut view = level.view();
    view.kind_mut(Kind::Commentary).group = true;
    let mut levels = Levels::default();
    levels.set(level, view);
    levels
}

fn groups(levels: &Levels, level: Level) -> bool {
    levels.view(level).kind(Kind::Commentary).group
}

/// A level saved before gets the new default once. Grouping work notes again
/// afterwards stays.
#[test]
fn saved_levels_take_the_new_place_of_work_notes_over_once() {
    let folder = Folder::new();
    let levels = folder.0.join("chat-levels.json");
    std::fs::write(&levels, grouped(Level::Work).to_text().unwrap()).unwrap();

    let (file, held) = folder.start(false);
    assert!(!groups(&held, Level::Work));
    let written = Levels::from_text(&std::fs::read_to_string(&levels).unwrap());
    assert!(!groups(&written, Level::Work));

    file.save(&grouped(Level::Work), false);
    file.saves.wait(std::time::Duration::from_secs(5));
    let (_, held) = folder.start(false);
    assert!(groups(&held, Level::Work), "the person's later choice");
}

/// The first start with no saved level counts as taken over, too.
#[test]
fn a_choice_made_after_a_first_start_stays() {
    let folder = Folder::new();
    let (file, _) = folder.start(false);
    assert!(folder.has(TAKEN_OVER_FILE) && !folder.has("chat-levels.json"));
    file.save(&grouped(Level::Everything), false);
    file.saves.wait(std::time::Duration::from_secs(5));
    let (_, held) = folder.start(false);
    assert!(groups(&held, Level::Everything));
}

#[test]
fn a_window_that_only_looks_writes_neither_file() {
    let folder = Folder::new();
    folder.start(true);
    assert!(!folder.has(TAKEN_OVER_FILE) && !folder.has("chat-levels.json"));
}
