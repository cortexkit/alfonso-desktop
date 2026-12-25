//! That the person turned approvals off on this computer themselves. A
//! request then offers "Set up approvals" as a step of its own again: if its
//! Allow set them up, turning them off would mean nothing. It is saved,
//! because it holds until they set approvals up again.

use std::{io, path::Path};

pub const FILE: &str = "approvals-here.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    #[serde(default)]
    pub turned_off: bool,
}

impl Choice {
    /// The saved choice; none saved means that nothing was turned off.
    pub fn load(dir: &Path) -> io::Result<Self> {
        match std::fs::read(dir.join(FILE)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            result => Ok(serde_json::from_slice(&result?)?),
        }
    }

    pub fn write(self, dir: &Path) -> io::Result<()> {
        crate::snapshot::write(dir, FILE, |out| Ok(serde_json::to_writer(out, &self)?))
    }
}
