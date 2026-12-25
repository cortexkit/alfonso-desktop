use serde_json::Value;

pub(crate) const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonCanonicalNumber;

/// The integer-only subset of RFC 8785 that the approval wire accepts.
pub fn encode(value: &Value) -> Result<String, NonCanonicalNumber> {
    let mut out = String::new();
    append(value, &mut out)?;
    Ok(out)
}

fn append(value: &Value, out: &mut String) -> Result<(), NonCanonicalNumber> {
    match value {
        Value::Object(object) => {
            let mut fields: Vec<_> = object.iter().collect();
            fields.sort_unstable_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, (key, value)) in fields.into_iter().enumerate() {
                if i != 0 {
                    out.push(',');
                }
                append_string(key, out);
                out.push(':');
                append(value, out)?;
            }
            out.push('}');
        }
        Value::Array(values) => {
            out.push('[');
            for (i, value) in values.iter().enumerate() {
                if i != 0 {
                    out.push(',');
                }
                append(value, out)?;
            }
            out.push(']');
        }
        Value::Number(number) => {
            let integer = number
                .as_i64()
                .filter(|n| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(n))
                .ok_or(NonCanonicalNumber)?;
            out.push_str(&integer.to_string());
        }
        Value::String(text) => append_string(text, out),
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
    }
    Ok(())
}

fn append_string(text: &str, out: &mut String) {
    out.push_str(&serde_json::to_string(text).expect("a Rust string encodes as JSON"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn synthetic_canonical_json_sorts_utf16_at_every_depth() {
        let value = json!({"\u{e000}": 2, "\u{10000}": [{"\u{e000}": 4, "\u{10000}": 3}]});
        let expected = "{\"\u{10000}\":[{\"\u{10000}\":3,\"\u{e000}\":4}],\"\u{e000}\":2}";
        assert!(
            encode(&value).as_deref() == Ok(expected),
            "U+10000 must precede U+E000 in every object"
        );
    }

    #[test]
    fn synthetic_canonical_json_rejects_floats_and_unsafe_integers() {
        for number in [json!(0.0), json!(1.25), json!(1_i64 << 53), json!(u64::MAX)] {
            assert_eq!(encode(&json!({"array": [number]})), Err(NonCanonicalNumber));
        }
        assert_eq!(
            encode(&json!([-1, 0, MAX_SAFE_INTEGER])).unwrap(),
            "[-1,0,9007199254740991]"
        );
    }

    #[test]
    fn synthetic_canonical_json_writes_rfc8785_string_escapes() {
        let value = json!({"text": "/\"\\\u{1}\u{8}\t\n\u{c}\r\u{1f}é𐀀"});
        let expected = r#"{"text":"/\"\\\u0001\b\t\n\f\r\u001fé𐀀"}"#;
        assert!(
            encode(&value).as_deref() == Ok(expected),
            "RFC 8785 string escaping"
        );
    }
}
