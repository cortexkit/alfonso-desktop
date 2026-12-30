//! Only the operation's identity and recovery metadata go to disk. A
//! browser address, review or one-use permission never reaches this file.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use alfonso_core::panes::computers::removal::flow::Saved;
use alfonso_core::panes::computers::removal::flow::checklist::{self, Checklist};
use serde::Serialize;

use super::App;

pub(crate) const FILE: &str = "device-removals.json";

impl App {
    pub(crate) fn kept_removal_checklists(&self) -> Vec<Checklist> {
        self.removal_file(checklist::FILE)
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub(crate) fn kept_device_removals(&self) -> Vec<Saved> {
        self.removal_file(FILE)
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save_device_removals(&self, records: &[Saved]) -> bool {
        self.save_removal_file(FILE, records)
    }

    pub(super) fn removal_file(&self, name: &str) -> Option<PathBuf> {
        Some(self.appearance_path.as_ref()?.parent()?.join(name))
    }

    pub(crate) fn save_removal_file(&self, name: &str, value: &(impl Serialize + ?Sized)) -> bool {
        if self.run.looks_only() || self.windows.iter().any(|window| window.gate.looks_only()) {
            return false;
        }
        let Some(path) = self.removal_file(name) else {
            return false;
        };
        if replace(&path, value).is_err() {
            alfonso_core::log_line!("computers: couldn’t save the removal file");
            return false;
        }
        true
    }
}

fn replace(path: &Path, value: &(impl Serialize + ?Sized)) -> io::Result<()> {
    let Some(folder) = path.parent() else {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    };
    fs::create_dir_all(folder)?;
    let part = path.with_extension("part");
    let _ = fs::remove_file(&part);
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&part)?;
        serde_json::to_writer(&mut file, value)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::panes::computers::removal::flow::checklist::{Row, Where};
    use alfonso_core::wire::device_removal::Kind;

    #[test]
    fn removal_files_survive_application_restart_but_look_only_cannot_write() {
        let folder = std::env::temp_dir().join(format!("alfonso-removal-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let app = |look| App::with_config(super::super::Options::default(), Some(&folder), look);
        let operation = Saved {
            id: "00000000000000000000000000000001".into(),
            target_fingerprint: "80000000000000000000000000000001".into(),
            name: "Laptop".into(),
            kind: Kind::Computer,
            check_id: None,
            ended: true,
        };
        let checklist = Checklist {
            removal: operation.id.clone(),
            target: operation.target_fingerprint.clone(),
            device: operation.name.clone(),
            more: false,
            rows: vec![Row {
                domain: Where::Secret,
                name: "Build key".into(),
                kind: "agent_api_key".into(),
                id: None,
                provider: None,
                computer: None,
                done: true,
            }],
        };
        let operations = vec![operation];
        let lists = vec![checklist];
        let live = app(false);
        assert!(live.save_device_removals(&operations));
        assert!(live.save_removal_file(checklist::FILE, &lists));
        drop(live);
        let looks = app(true);
        assert!(!looks.save_device_removals(&[]));
        assert!(!looks.save_removal_file(checklist::FILE, &Vec::<Checklist>::new()));
        drop(looks);
        let next = app(false);
        assert_eq!(next.kept_device_removals(), operations);
        assert_eq!(next.kept_removal_checklists(), lists);
        fs::remove_dir_all(&folder).unwrap();
    }
}
