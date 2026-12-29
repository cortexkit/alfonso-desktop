//! Shared settings as CortexKit prepares them to be signed once more, made up
//! for pictures and for tests. A picture's can't be signed.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cortexkit_fleet_records::{Record, Setting as Held, SettingSubject, setting_subject_key};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use subc_control::config::{ConfigFleetPlan, ConfigFleetRenewal};

use super::{Note, Round, Step};
use crate::wire::setting_status::expected_payload;
use crate::wire::settings::EditAction;

/// The record of the setting at `pointer` of `module` with `value`, whose id
/// is made from `number`; none for a value a record can't hold.
pub fn renewal(
    module: &str,
    pointer: &str,
    value: Value,
    number: u32,
    issued_at_ms: u64,
) -> Option<ConfigFleetRenewal> {
    let payload = expected_payload(&EditAction::Set(value)).ok()?;
    let subject = SettingSubject {
        guard: module.into(),
        key: pointer.into(),
    };
    let subject_key = setting_subject_key(&subject);
    let record = Record::Setting(Held {
        id: format!("00000000{number:024x}"),
        fleet_id: "sample-fleet".into(),
        issuer: "subc".into(),
        subject,
        value_digest: hex::encode(Sha256::digest(&payload)),
        supersedes: Some(format!("{:032x}", u128::from(number) + (1 << 100))),
        generation: 2,
        issued_at_ms,
    });
    let bytes = record.canonical_bytes().ok()?;
    Some(ConfigFleetRenewal::new(
        module.into(),
        pointer.into(),
        ConfigFleetPlan::new(
            serde_json::to_value(&record).ok()?,
            URL_SAFE_NO_PAD.encode(bytes),
            URL_SAFE_NO_PAD.encode(payload),
            subject_key,
        ),
    ))
}

/// A picture's step with the settings `values`, by module and place, those at
/// `unticked` taken out. Those that `says` refuses stand only as a number, as
/// for [`Round::new`].
pub fn step(
    values: impl IntoIterator<Item = (&'static str, String, Value)>,
    unticked: &[usize],
    note: Option<Note>,
    says: &dyn Fn(&str, &str, &Value) -> bool,
) -> Step {
    let rows = values
        .into_iter()
        .zip(1..)
        .filter_map(|((module, pointer, value), number)| {
            renewal(module, &pointer, value, number, 2)
        });
    let mut round = Round {
        settings: Vec::new(),
        later: 0,
        unshown: 0,
        key: None,
    };
    round.take(rows, 1, &"0".repeat(64), says);
    Step {
        unticked: unticked.iter().copied().collect(),
        note,
        ..Step::of(round)
    }
}
