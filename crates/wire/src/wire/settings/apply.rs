//! What `config.apply` did. A program that runs for a module gets the answer
//! that its change waits for the person instead of being applied: the change
//! then stands in the settings files, and one card asks for all that waits
//! there. Alfonso and the `ck` it starts never get that answer.
//!
//! The published client library reads only [`Applied::Done`] and reports the
//! other answer as one that couldn't be read, so no live call comes through
//! here yet.

use serde_json::Value;

use super::{invalid, member};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The plan is in force, as this generation of the settings.
    Done { generation: u64 },
    /// Nothing is applied yet, and nothing failed. The service's sentence.
    Waits { message: String },
}

/// A `config.apply` reply body. Only a reply that names its generation counts
/// as applied.
pub fn decode_apply(body: &[u8]) -> Result<Applied, serde_json::Error> {
    let reply: Value = serde_json::from_slice(body)?;
    if reply["applied"] == false {
        if reply["waiting"] != true {
            return Err(invalid("a change that is neither applied nor waiting"));
        }
        return Ok(Applied::Waits {
            message: member(&reply, "message")?,
        });
    }
    Ok(Applied::Done {
        generation: member(&reply, "generation")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_that_waits_is_no_error_and_never_reads_as_applied() {
        let sample: Value = serde_json::from_str(fixture!(
            "config-settings-v1-0.25.37-pretag/apply-waiting.json"
        ))
        .unwrap();
        let reply = &sample["reply"];
        let read = decode_apply(reply.to_string().as_bytes()).unwrap();
        assert_eq!(
            read,
            Applied::Waits {
                message: reply["message"].as_str().unwrap().into()
            }
        );
        let applied: Value = serde_json::from_str(fixture!(
            "config-settings-v1-0.25.37-pretag/apply-unstamped.json"
        ))
        .unwrap();
        assert_eq!(
            decode_apply(applied["reply"].to_string().as_bytes()).unwrap(),
            Applied::Done { generation: 0 }
        );
        assert!(decode_apply(br#"{"op":"config.apply"}"#).is_err());
        assert!(decode_apply(br#"{"op":"config.apply","applied":false}"#).is_err());
    }
}
