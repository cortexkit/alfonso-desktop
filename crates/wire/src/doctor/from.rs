//! The small, untrusted context file passed to a check or talk.

use serde::Serialize;

use super::inputs::encoded_len;

const LIMIT: usize = 16 * 1024;
const OPTIONAL_NAMES: [&str; 4] = ["operation", "class", "message", "session"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FromContext<'a> {
    pub module: &'a str,
    pub code: &'a str,
    pub at_ms: u64,
    pub operation: Option<&'a str>,
    pub class: Option<&'a str>,
    pub message: Option<&'a str>,
    pub session: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FromFile {
    pub json: Vec<u8>,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromFileError {
    RequiredTooLong,
    Encode,
}

/// Required fields are never cut. Cut the largest optional values first,
/// preserving a UTF-8 prefix and counting the bytes after JSON escaping.
pub fn from_file(context: FromContext<'_>) -> Result<FromFile, FromFileError> {
    let mut optional = [
        context.operation,
        context.class,
        context.message,
        context.session,
    ];
    let mut size = size_of(&context, &optional)?;
    let truncated = size > LIMIT;
    if truncated && size_of(&context, &[None; 4])? > LIMIT {
        return Err(FromFileError::RequiredTooLong);
    }

    while size > LIMIT {
        let Some((index, full)) = optional
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, text)| text.map(|text| (i, text)))
            .max_by_key(|(_, text)| text.len())
        else {
            return Err(FromFileError::RequiredTooLong);
        };

        optional[index] = Some("");
        let empty = size_of(&context, &optional)?;
        if empty > LIMIT {
            optional[index] = None;
            size = size_of(&context, &optional)?;
            continue;
        }
        let mut lo = 0;
        let mut hi = full.len();
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            let end = full.floor_char_boundary(mid);
            // Quotes are already included in the size of the empty value.
            let text_bytes = encoded_len(&&full[..end]).map_err(|_| FromFileError::Encode)? - 2;
            if empty + text_bytes <= LIMIT {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        optional[index] = Some(&full[..full.floor_char_boundary(lo)]);
        size = size_of(&context, &optional)?;
    }

    let json = serde_json::to_vec(&FromObject {
        context: &context,
        optional,
    })
    .map_err(|_| FromFileError::Encode)?;
    Ok(FromFile { json, truncated })
}

fn size_of(
    context: &FromContext<'_>,
    optional: &[Option<&str>; 4],
) -> Result<usize, FromFileError> {
    encoded_len(&FromObject {
        context,
        optional: *optional,
    })
    .map_err(|_| FromFileError::Encode)
}

struct FromObject<'a> {
    context: &'a FromContext<'a>,
    optional: [Option<&'a str>; 4],
}

impl Serialize for FromObject<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;

        let mut object =
            serializer.serialize_map(Some(4 + self.optional.iter().flatten().count()))?;
        object.serialize_entry("schema", "ck.doctor.from/v1")?;
        object.serialize_entry("module", self.context.module)?;
        object.serialize_entry("code", self.context.code)?;
        object.serialize_entry("at_ms", &self.context.at_ms)?;
        for (name, value) in OPTIONAL_NAMES.into_iter().zip(self.optional) {
            if let Some(value) = value {
                object.serialize_entry(name, value)?;
            }
        }
        object.end()
    }
}
