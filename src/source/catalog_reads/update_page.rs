//! Publish one update list for the title bar and every Settings window.
//! Only the local service can establish that an installation is current.

use alfonso_core::app_update;
use alfonso_core::panes::catalog::package_label;
use alfonso_core::panes::catalog::update::service::{Coverage, Projection as Offers};
use alfonso_core::panes::catalog::update_schedule::Section as Service;
use alfonso_core::panes::settings::software;
use alfonso_core::panes::settings::updates::{PackageUpdate, Section};
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::updates::{AfterUpdate, Reading, Report};

use super::{App, Shown, discovered_updates, local, updates_allowed};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Input {
    section: Service,
    read: Option<(u64, u64)>,
    /// Which answer of the public listing gave the titles of packages the
    /// installed list has none for.
    listing: u64,
}

#[derive(Default)]
pub(super) struct Projection {
    catalog: Option<Input>,
    software: Option<u64>,
    after_update: AfterUpdate,
    pub(super) check_waiting: bool,
}

/// The Catalog section from the service's verdict and its typed offers.
/// A check counts only when the offers were projected from the read that
/// verified it (the same checked time). Each listed update is a row the
/// projection itself made a choice of; an incomplete check lists those
/// alone, and never proves the installation current. A package the
/// installed list has no title for is named by the title the public listing
/// gives it (`listed`), and by its exact name without either.
fn service_packages(
    section: Service,
    offers: Option<&Offers>,
    listed: &[Package],
) -> Section<Vec<PackageUpdate>> {
    let (checked, reported_complete) = match section {
        Service::Checking => return Section::Checking,
        Service::Unavailable => return Section::Unavailable,
        Service::Current { checked_at_ms } => (checked_at_ms, true),
        Service::Incomplete { checked_at_ms } => (checked_at_ms, false),
    };
    let Some(offers) = offers else {
        return Section::Unavailable;
    };
    // Projecting the rows can only lower the service's coverage, when it
    // finds failures or rows it can't vouch for.
    let complete = match offers.coverage() {
        Coverage::Complete { checked_at_ms } if checked_at_ms == checked && reported_complete => {
            true
        }
        Coverage::Incomplete { checked_at_ms } if checked_at_ms == checked => false,
        _ => return Section::Unavailable,
    };
    let list: Vec<_> = offers
        .rows()
        .iter()
        .filter_map(|row| {
            let choice = row.choice()?;
            let title = row.inventory.title.as_deref().or_else(|| {
                let same = |one: &&Package| one.name == choice.package;
                listed.iter().find(same)?.title.as_deref()
            });
            Some(PackageUpdate {
                name: package_label(&choice.package, title),
                package: choice.package.clone(),
                from: choice.from.clone(),
                to: choice.to.clone(),
            })
        })
        .collect();
    if !complete {
        return Section::Incomplete(list);
    }
    // The existing Section makes every row a review action. Until it
    // can show display-only offers, don't present them as either
    // review targets or proof of an up-to-date installation.
    if list.is_empty()
        && offers
            .rows()
            .iter()
            .any(|row| row.inventory.offer.is_some())
    {
        Section::Unavailable
    } else {
        Section::Known(list)
    }
}

/// When both sections' checks were last good together. The combined report
/// is no fresher than its older successful check. A check receipt is not
/// itself a new report, and a Catalog check that couldn't reach every
/// package is not a successful one.
fn checked_together(software: &Report, section: Service) -> Option<i64> {
    if let (Report::Snapshot(status), Service::Current { checked_at_ms }) = (software, section)
        && let Reading::Checked(report) = Reading::from(status.as_ref())
        && app_update::waiting(status).is_some()
    {
        return i64::try_from(report.checked_at_ms.min(checked_at_ms))
            .ok()
            .filter(|ms| *ms > 0);
    }
    None
}

/// What the service's check says of the Catalog at this moment, with the time
/// of the last good check. What the page shows can be older: it keeps the last
/// good answer while this says that a check runs or couldn't be read.
#[cfg(test)]
pub(super) fn verdict(s: &App) -> (Section<Vec<PackageUpdate>>, Option<i64>) {
    let held = Shown::peek(&s.data.cloud_catalog);
    let section = if local::discovery_current(s) {
        held.discovery.section()
    } else {
        Service::Unavailable
    };
    let catalog = service_packages(
        section,
        discovered_updates(s),
        held.packages.as_deref().unwrap_or_default(),
    );
    let at = checked_together(&Shown::peek(&s.data.software).0, section)
        .filter(|_| matches!(catalog, Section::Known(_)));
    (catalog, at)
}

/// Publish Catalog and software update facts without starting a read or moving a deadline.
pub(crate) fn refresh_updates(s: &mut App) -> bool {
    if Shown::peek(&s.data.updates).is_none() {
        if Shown::peek(&s.data.cloud_catalog)
            .update_page
            .catalog
            .is_some()
        {
            Shown::quiet(&mut s.data.cloud_catalog).update_page = Projection::default();
        }
        return false;
    }
    let held = Shown::peek(&s.data.cloud_catalog);
    // Sample and picture sources supply their own facts. Only withdraw facts
    // that the live driver previously took responsibility for publishing.
    if held.update_page.catalog.is_none()
        && (s.sample() || s.run().draws_pictures() || s.run().desktop(|| ()).is_none())
    {
        return false;
    }
    let active = local::discovery_current(s);
    let waiting = active && held.discovery.schedule.manual_check_pending();
    let wait_changed = held.update_page.check_waiting != waiting;
    if wait_changed {
        s.data.cloud_catalog.update_page.check_waiting = waiting;
    }
    if active {
        // The watch can report a resync after the Catalog poll drained its
        // inbox. Withdraw the old result without waiting for the next poll.
        local::observe_pending_resync(s);
    }
    let held = Shown::peek(&s.data.cloud_catalog);
    let section = if active {
        held.discovery.section()
    } else {
        Service::Unavailable
    };
    let offers = discovered_updates(s);
    let input = Input {
        section,
        read: offers.map(|offers| (offers.stamp().generation, offers.stamp().accepted_read)),
        listing: held.public_check.completed,
    };
    let version = Shown::version(&s.data.software);
    let old = &held.update_page;
    let catalog_changed = old.catalog != Some(input);
    let software_changed = old.software != Some(version) && updates_allowed(s);
    if !catalog_changed && !software_changed {
        return wait_changed;
    }
    let catalog = catalog_changed.then(|| {
        service_packages(
            section,
            offers,
            held.packages.as_deref().unwrap_or_default(),
        )
    });
    let page = &mut Shown::quiet(&mut s.data.cloud_catalog).update_page;
    page.catalog = Some(input);
    if software_changed {
        page.software = Some(version);
    }
    let report = &Shown::peek(&s.data.software).0;
    let obsolete = software_changed
        && matches!(report, Report::Snapshot(status) if page.after_update.waiting(status));
    let at = checked_together(report, section);
    let mut changed = false;
    Shown::apply(&mut s.data.updates, |source| {
        let facts = &mut source.as_mut().expect("an Updates source").facts;
        changed |= catalog.is_some_and(|next| facts.catalog.take(next));
        if software_changed {
            changed |= match report {
                // A successful install invalidates the last list without
                // proving that this computer is up to date.
                Report::Snapshot(status) if obsolete => {
                    let invalidated = facts.computer != Section::Checking;
                    if invalidated {
                        facts.computer = Section::Checking;
                    }
                    software::take_own(facts, status) || invalidated
                }
                Report::Snapshot(status) => software::take_status(facts, status),
                Report::Opening => facts.computer.take(Section::Checking),
                Report::Unavailable => facts.computer.take(Section::Unavailable),
            };
        }
        // What stands from before a check that still runs, or that couldn't
        // be read, keeps the time it was found.
        let at = at.or(facts.checked_at).filter(|_| {
            matches!(facts.computer, Section::Known(_))
                && matches!(facts.catalog, Section::Known(_))
        });
        changed |= std::mem::replace(&mut facts.checked_at, at) != at;
        changed
    });
    if changed && software_changed {
        crate::panes::settings::updates_page::retain_changes(s);
    }
    changed || wait_changed
}

#[cfg(test)]
mod tests {
    use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness};
    use alfonso_core::wire::projects::update_check;
    use serde_json::json;

    use super::*;

    /// The installed list has no title for a package from before titles were
    /// kept: the public listing's title for it counts, whatever version it
    /// lists, and without either the exact name.
    #[test]
    fn a_package_without_a_title_takes_the_public_listings() {
        let row = |name: &str, title: Option<&str>| {
            let mut row = json!({"kind": "flow", "name": name, "version": "1.0.0",
                "pinned": true, "selected": true, "here": "active",
                "publisher": {"scope": "@cortexkit"},
                "used_by": {"agents": [], "projects": []},
                "update": {"version": "1.0.1"}});
            if let Some(title) = title {
                row["title"] = json!(title);
            }
            row
        };
        let reply = json!({"result": {
            "packages": [
                row("@cortexkit/flow-own", Some("Own title")),
                row("@cortexkit/flow-listed", None),
                row("@cortexkit/flow-neither", None),
            ],
            "updates": {"checked_at_ms": 700, "complete": true},
        }});
        let offers = Offers::from_read(
            update_check::installed_reply(&serde_json::to_vec(&reply).unwrap()).unwrap(),
            DiscoveryStamp {
                generation: 1,
                target: "local:1".into(),
                accepted_read: 1,
            },
            Freshness::Current,
        );
        let listed = |name: &str, title: &str| -> Package {
            serde_json::from_value(json!({"name": name, "kind": "flow", "title": title,
                "latest_version": "1.0.2", "summary": "An automation",
                "published_at": "2026-12-01T10:00:00Z", "first_party": true}))
            .unwrap()
        };
        let public = [
            listed("@cortexkit/flow-own", "Another title"),
            listed("@cortexkit/flow-listed", "Listed title"),
        ];
        let section = Service::Current { checked_at_ms: 700 };
        let names = |public: &[Package]| match service_packages(section, Some(&offers), public) {
            Section::Known(list) => list.into_iter().map(|one| one.name).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            names(&public),
            ["Own title", "Listed title", "@cortexkit/flow-neither"]
        );
        assert_eq!(
            names(&[]),
            [
                "Own title",
                "@cortexkit/flow-listed",
                "@cortexkit/flow-neither"
            ]
        );
    }
}
