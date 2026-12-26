//! Unpairing a computer that added phones and apps here for the person. Those
//! stay paired when it goes, and can go on confirming things, so Unpair first
//! asks which of them go with it. A computer that added nothing is unpaired
//! by the two presses of [`super::actions::unpair_press`].

use crate::gate::Operation;
use crate::wire::computers::Computers;

use super::{details, device_kind, device_name, introductions, listed_devices};

pub const CANCEL: &str = "Cancel";
/// The words on Unpair at rest, and on the button that tries a phone's or an
/// app's unpairing again.
pub const UNPAIR: &str = "Unpair";
/// The key that unpairs what the cursor is on.
pub const KEY: &str = "u";
/// The words while an unpair is on its way.
pub const UNPAIRING: &str = "Unpairing…";

/// A device the computer added here, named as it is in its own row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub fingerprint: String,
    pub name: String,
    /// The kind of device it is, and its system where that is known.
    pub kind: String,
}

/// What `computer` added here that is still paired. `own` is this app's own
/// fingerprint: it never offers to unpair itself.
pub fn added(held: &Computers, computer: &str, own: Option<&str>) -> Vec<Added> {
    let Some(inventory) = held.inventory.as_ref() else {
        return Vec::new();
    };
    let confirmed = details(Some(inventory), computer)
        .and_then(|device| device.remote_pairing.as_ref())
        .map(|remote| remote.confirmed_devices.as_slice())
        .unwrap_or_default();
    let mut rows: Vec<_> = listed_devices(&inventory.devices)
        .filter(|device| {
            confirmed.contains(&device.fingerprint)
                && device.trust.as_deref() == Some("verified")
                && own != Some(device.fingerprint.as_str())
        })
        .map(|device| Added {
            fingerprint: device.fingerprint.clone(),
            name: device_name(device),
            kind: device_kind(device),
        })
        .collect();
    if introductions::enabled(held) {
        // Only direct introductions count. Two rows can name each other after
        // an old pairing was removed and made again.
        let computers: Vec<_> = inventory
            .devices
            .iter()
            .filter(|device| {
                device.class == "computer"
                    && device.trust.as_deref() == Some("verified")
                    && device.fingerprint != computer
                    && own != Some(device.fingerprint.as_str())
                    && device
                        .introduced_by
                        .as_ref()
                        .is_some_and(|by| by.fingerprint == computer)
            })
            .map(|device| Added {
                fingerprint: device.fingerprint.clone(),
                name: super::called(held, &device.fingerprint).to_owned(),
                kind: "a computer".into(),
            })
            .collect();
        if !computers.is_empty() {
            let (mut phones, apps): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| {
                inventory
                    .devices
                    .iter()
                    .any(|device| device.fingerprint == row.fingerprint && device.class == "phone")
            });
            phones.extend(computers);
            phones.extend(apps);
            rows = phones;
        }
    }
    rows
}

/// The question as it is drawn: the computer, what it added here, and what
/// is ticked. A press on its Unpair sends exactly what this names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The computer's fingerprint.
    pub computer: String,
    name: String,
    /// What the computer added here, each with whether it is ticked.
    pub rows: Vec<(Added, bool)>,
}

/// The question about `computer`, while it is paired and something it added
/// here still is. `ticked` names the ticked devices by fingerprint; one that
/// isn't listed now counts for nothing.
pub fn question(
    held: &Computers,
    computer: &str,
    own: Option<&str>,
    ticked: &[String],
) -> Option<Question> {
    let list = held.read.as_ref()?.as_ref().ok()?;
    list.devices
        .iter()
        .find(|row| row.fingerprint == computer && row.state == "paired")?;
    let rows: Vec<_> = added(held, computer, own)
        .into_iter()
        .map(|device| {
            let ticked = ticked.contains(&device.fingerprint);
            (device, ticked)
        })
        .collect();
    (!rows.is_empty()).then(|| Question {
        computer: computer.to_owned(),
        name: super::called(held, computer).to_owned(),
        rows,
    })
}

impl Question {
    pub fn title(&self) -> String {
        format!("Unpair {}?", self.name)
    }

    /// What the question says under its heading.
    pub fn words(&self) -> String {
        let (added, stays) = match self.rows.len() {
            1 => ("It added this here.", "It stays paired unless you tick it."),
            _ => (
                "It added these here.",
                "They stay paired unless you tick them.",
            ),
        };
        match self.added_through() {
            Some(through) => format!("{through}. {stays}"),
            None => format!("{added} {stays}"),
        }
    }

    /// Once the question lists computers, the same origin note applies to all
    /// the devices it lists, not just the computers.
    fn added_through(&self) -> Option<String> {
        self.rows
            .iter()
            .any(|(row, _)| row.kind == "a computer")
            .then(|| format!("Added through {}", self.name))
    }

    /// The ticked devices' fingerprints, in the order they go.
    pub fn ticked(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|(_, ticked)| *ticked)
            .map(|(device, _)| device.fingerprint.clone())
            .collect()
    }

    /// The words on Unpair, which count everything that goes once something
    /// is ticked.
    pub fn button(&self) -> String {
        let ticked = self.ticked().len();
        match ticked {
            0 => UNPAIR.into(),
            1 if self.rows.len() == 1 => "Unpair both".into(),
            _ if ticked == self.rows.len() => format!("Unpair all {}", ticked + 1),
            _ => format!("Unpair {}", ticked + 1),
        }
    }

    /// The change a press on Unpair asks the input gate for: the computer and
    /// each ticked device, in the order they go.
    pub fn operation(&self) -> Operation {
        let mut going = vec![self.computer.clone()];
        going.extend(self.ticked());
        operation(&going)
    }
}

/// The change that unpairs a phone or an app alone, whose unpairing with its
/// computer didn't finish.
pub fn device_operation(fingerprint: &str) -> Operation {
    operation(&[fingerprint.to_owned()])
}

fn operation(going: &[String]) -> Operation {
    Operation {
        kind: "callosum.unpair",
        target: going.join("/"),
        choice: "unpair".into(),
    }
}

/// Whether `fingerprint` is being unpaired: a phone or app not answered yet,
/// or a computer, until the last of the devices that go with it was answered.
pub fn under_way(state: &Computers, fingerprint: &str) -> bool {
    state.unpairing.as_deref() == Some(fingerprint)
        || state.unpairing_added.as_ref().is_some_and(|run| {
            run.computer.as_deref() == Some(fingerprint)
                || run.left.iter().any(|left| left == fingerprint)
        })
}

/// Why the unpairing of a device that went with its computer didn't finish, if
/// it didn't.
pub fn device_failure<'a>(state: &'a Computers, fingerprint: &str) -> Option<&'a str> {
    state
        .added_failed
        .iter()
        .find(|(device, _)| device == fingerprint)
        .map(|(_, reason)| reason.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::computers::{DeviceEvent, inventory, list_reply};
    use serde_json::json;

    const OWN: &str = "own-app";

    /// Laptop, which added two phones, two apps, one device that isn't
    /// paired any more and one that is this app, beside a phone it didn't
    /// add and an Office that added nothing.
    fn held() -> Computers {
        let device = |id: &str, class: &str, name: Option<&str>, trust: &str| {
            json!({
                "fingerprint": id, "device_class": class, "name": name,
                "platform": "ios", "trust": trust, "tunnel": "dormant",
            })
        };
        let mut laptop = device("laptop", "computer", Some("Laptop"), "verified");
        laptop["remote_pairing"] = json!({
            "confirm_classes": ["phone", "app"],
            // In another order than the rows, with one that is gone.
            "confirmed_devices": ["app", "phone", "gone", "unnamed", "unpaired", OWN],
        });
        let reply = json!({ "devices": [
            laptop,
            device("phone", "phone", Some("Casey's phone"), "verified"),
            device("other", "phone", Some("Ada's phone"), "verified"),
            device("unnamed", "phone", None, "verified"),
            device("unpaired", "phone", Some("Old phone"), "tombstoned"),
            device("app", "app", Some("Alfonso on Laptop"), "verified"),
            device(OWN, "app", Some("This app"), "verified"),
        ]});
        let mut held = Computers::default();
        held.apply_devices(DeviceEvent::Snapshot(
            inventory(&serde_json::to_vec(&reply).unwrap()).unwrap().0,
        ));
        let row = |id: &str, state: &str| json!({ "fingerprint": id, "name": id, "platform": "macos", "state": state });
        let list = json!({ "registry": "synced", "devices": [
            row("laptop", "paired"), row("office", "paired"), row("studio", "available"),
        ]});
        held.apply_read(list_reply(&serde_json::to_vec(&list).unwrap()));
        held
    }

    fn ids(rows: &[Added]) -> Vec<&str> {
        rows.iter().map(|row| row.fingerprint.as_str()).collect()
    }

    #[test]
    fn a_computer_names_what_it_added_that_is_still_paired_and_not_this_app() {
        let held = held();
        let rows = added(&held, "laptop", Some(OWN));
        assert_eq!(ids(&rows), ["phone", "unnamed", "app"]);
        let shown: Vec<_> = rows
            .iter()
            .map(|row| (row.name.as_str(), row.kind.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Casey's phone", "Phone · iOS"),
                ("Unnamed phone", "Phone · iOS"),
                ("Alfonso on Laptop", "Desktop app · iOS"),
            ]
        );
        assert!(added(&held, "office", Some(OWN)).is_empty());
        assert!(added(&Computers::default(), "laptop", None).is_empty());
    }

    #[test]
    fn the_question_counts_and_authorizes_exactly_what_is_ticked() {
        let held = held();
        let ask = |ticked: &[&str]| {
            let ticked: Vec<_> = ticked.iter().map(|id| id.to_string()).collect();
            question(&held, "laptop", Some(OWN), &ticked).unwrap()
        };
        for (ticked, words, target) in [
            (&[][..], "Unpair", "laptop"),
            (&["app"], "Unpair 2", "laptop/app"),
            // They go in the order of the rows, not of the ticks, and a tick
            // of something that isn't listed counts for nothing.
            (&["app", "phone", "gone"], "Unpair 3", "laptop/phone/app"),
            (
                &["app", "unnamed", "phone"],
                "Unpair all 4",
                "laptop/phone/unnamed/app",
            ),
        ] {
            let asked = ask(ticked);
            assert_eq!(asked.title(), "Unpair Laptop?");
            assert_eq!(asked.button(), words);
            let operation = asked.operation();
            assert_eq!(operation.kind, "callosum.unpair");
            assert_eq!(operation.target, target);
        }
        assert!(ask(&[]).words().contains("They stay paired"));
        assert!(question(&held, "office", Some(OWN), &[]).is_none());
        assert!(question(&held, "studio", Some(OWN), &[]).is_none());
        assert_eq!(device_operation("phone").target, "phone");
    }

    #[test]
    fn a_computer_that_added_one_device_speaks_of_that_one() {
        let mut held = held();
        let inventory = held.inventory.as_mut().unwrap();
        let laptop = inventory
            .devices
            .iter_mut()
            .find(|device| device.fingerprint == "laptop")
            .unwrap();
        let added = &mut laptop.remote_pairing.as_mut().unwrap().confirmed_devices;
        added.retain(|id| id == "phone");
        let ask = |ticked: &[String]| question(&held, "laptop", Some(OWN), ticked).unwrap();
        let resting = ask(&[]);
        assert_eq!(
            resting.words(),
            "It added this here. It stays paired unless you tick it."
        );
        assert_eq!(resting.button(), "Unpair");
        assert_eq!(ask(&["phone".into()]).button(), "Unpair both");
    }
}
