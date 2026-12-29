use super::{Answer, Installed, Kind, Local, Package, Readiness, used, version_fact};

/// What the list establishes for one package name. A removal still in
/// progress offers neither a second removal nor a new install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection<'a> {
    Unread,
    Absent,
    Selected(&'a Installed),
    Removing(&'a Installed),
    Unclear,
}

impl<'a> Selection<'a> {
    pub fn selected(self) -> Option<&'a Installed> {
        match self {
            Self::Selected(row) => Some(row),
            _ => None,
        }
    }
}

/// Rows are sorted by name and version, not by which version was chosen.
/// An older active row may arrive before or after its replacement.
pub fn selection<'a>(name: &str, answer: Option<&'a Answer<Vec<Installed>>>) -> Selection<'a> {
    let Some(rows) = answer.and_then(Answer::read) else {
        return Selection::Unread;
    };
    versions(rows.iter().filter(|row| row.name == name))
}

/// A batch check groups the rows once, but must resolve each group the
/// same way as the side panel does for one package.
pub(super) fn versions<'a>(mut matched: impl Iterator<Item = &'a Installed>) -> Selection<'a> {
    let Some(first) = matched.next() else {
        return Selection::Absent;
    };
    let Some(second) = matched.next() else {
        return match first.local {
            Local::Selected(_) | Local::Recorded => Selection::Selected(first),
            Local::Previous => Selection::Removing(first),
            Local::Unclear => Selection::Unclear,
        };
    };
    if matched.next().is_some() || first.kind != second.kind || first.version == second.version {
        return Selection::Unclear;
    }
    match (first.local, second.local) {
        (Local::Selected(_), Local::Previous) => Selection::Selected(first),
        (Local::Previous, Local::Selected(_)) => Selection::Selected(second),
        _ => Selection::Unclear,
    }
}

/// Direct use by a Fonso and installation for another package are separate
/// facts. Neither an old version nor an empty use list tells us the parents.
pub fn parents(row: &Installed) -> &[String] {
    row.selection.required_by.as_deref().unwrap_or_default()
}

pub fn removable(row: &Installed) -> bool {
    parents(row).is_empty() && row.selection.selected != Some(false)
}

pub(super) fn status(row: &Installed) -> String {
    if matches!(row.local, Local::Selected(_)) && row.selection.approval_here.is_some() {
        return super::review::computers::NEEDS_APPROVAL.into();
    }
    match row.local {
        Local::Recorded => return used(row),
        Local::Selected(Readiness::Active)
            if row.selection.selected != Some(true) && !parents(row).is_empty() =>
        {
            "Installed for other packages"
        }
        Local::Selected(Readiness::Active) => "Ready to use",
        Local::Selected(Readiness::Waiting) => "Not ready yet",
        Local::Selected(Readiness::Skipped) => "Not available on this computer",
        Local::Selected(Readiness::Unknown) | Local::Unclear => "Status unknown",
        Local::Previous => "Removal pending",
    }
    .into()
}

/// A pending change has two different answers to “which version?” The
/// latest public version alone is not evidence that either is active.
pub fn version_line(
    package: &Package,
    answer: Option<&Answer<Vec<Installed>>>,
    year: i32,
) -> String {
    let selected = selection(&package.name, answer);
    match selected {
        Selection::Removing(row) => return row.version.clone(),
        Selection::Unclear => return "Status unknown".into(),
        Selection::Selected(row) => {
            if let Some(previous) = answer.and_then(Answer::read).and_then(|rows| {
                rows.iter()
                    .find(|r| r.name == row.name && r.local == Local::Previous)
            }) {
                return format!(
                    "{} selected · {} still active",
                    row.version, previous.version
                );
            }
        }
        _ => {}
    }
    version_fact(package, selected.selected(), year)
}

/// Usage is reported for the package, not the version being set up. A
/// person can still see existing uses even when this version isn't ready.
pub fn flow_hint(kind: Kind, row: &Installed) -> Option<&'static str> {
    if kind != Kind::Flow {
        return None;
    }
    match row.local {
        Local::Selected(Readiness::Waiting) => Some(
            "This computer is still setting up the automation. It will appear in Made of → Automations when it’s ready. No need to install it again.",
        ),
        Local::Selected(Readiness::Active) if row.used_by.agents.is_empty() => Some(
            "To turn it on, select the automation in a Fonso’s Made of → Automations tab, save the change and approve the automation.",
        ),
        Local::Selected(Readiness::Unknown) => {
            Some("This computer hasn’t reported whether the automation is ready yet.")
        }
        Local::Selected(Readiness::Skipped) => Some(
            "This computer can’t run the automation. The installation still applies to your other computers that support it.",
        ),
        _ => None,
    }
}
