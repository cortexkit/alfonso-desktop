//! Reads the installed `ck doctor` protocol. No process or daemon calls live here.

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

// Keep new words readable without ever treating one as a known outcome.
macro_rules! words {
    ($name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            Other(String),
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let word = String::deserialize(d)?;
                Ok(match word.as_str() {
                    $($word => Self::$variant,)+
                    _ => Self::Other(word),
                })
            }
        }
    };
}
pub(crate) use words;

/// What the command list, a chat and a page without a connection call the
/// button that opens the doctor.
pub const CALL_DOCTOR: &str = "Call the doctor";

// With `deserialize_with`, serde requires the field even though null is valid.
pub(crate) fn nullable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

// Serde also accepts positional arrays for structs; the doctor only sends
// JSON objects for records, including records inside arrays.
fn object<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    let fields = Map::deserialize(d)?;
    serde_json::from_value(Value::Object(fields)).map_err(D::Error::custom)
}

pub(crate) fn objects<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Vec::<Map<String, Value>>::deserialize(d)?
        .into_iter()
        .map(|fields| serde_json::from_value(Value::Object(fields)).map_err(D::Error::custom))
        .collect()
}

fn nullable_object<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<Map<String, Value>>::deserialize(d)?
        .map(|fields| serde_json::from_value(Value::Object(fields)).map_err(D::Error::custom))
        .transpose()
}

pub mod agent;
pub mod check;
pub mod fix;
mod from;
pub mod inputs;
pub mod issue;
mod stream;

pub use from::{FromContext, FromFile, FromFileError, from_file};
pub use stream::*;

#[cfg(test)]
mod tests;
