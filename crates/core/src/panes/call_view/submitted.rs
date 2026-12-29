use super::{
    Call, Fact, Fold, Format, Head, Icon, Outcome, Part, Row, Tone, View, field, output,
    plain_fields, table_value, table_with_labels,
};
use serde_json::{Map, Value};

pub(super) fn view(call: &Call<'_>) -> Option<View> {
    if call.raw.input.shortened {
        return None;
    }
    let mut input: Map<String, Value> =
        serde_json::from_str(call.raw.input.value.as_deref()?).ok()?;
    let outcome = input.shift_remove("status").as_ref().and_then(status);
    let mut facts = Vec::new();
    if let Some(confidence) = input.shift_remove("confidence").filter(Value::is_number) {
        facts.push(Fact {
            icon: None,
            label: None,
            text: format!("Confidence {confidence}"),
            copies: None,
        });
    }
    facts.push(commit(input.shift_remove("commit_sha").as_ref()));
    let mut parts = vec![Part::Facts(facts)];

    let notes = section(&mut input, "notes", |item| Some(Part::words(words(item)?)));
    if !notes.is_empty() {
        let unit = if notes.len() == 1 { "note" } else { "notes" };
        parts.push(Part::Caption {
            label: "Notes".into(),
            facts: vec![format!("{} {unit}", notes.len())],
            copies: None,
        });
        parts.extend(notes);
    }
    let paths = section(&mut input, "changed_files", |item| Some(file(words(item)?)));
    if !paths.is_empty() {
        append(&mut parts, "Changed files", vec![Part::Rows(paths)]);
    }
    let least = section(&mut input, "least_confident", least_confident);
    append(&mut parts, "Least confident", least);
    let mutations = section(&mut input, "mutation_evidence", mutation);
    append(&mut parts, "Mutation evidence", mutations);
    let verified = section(&mut input, "verified", |item| {
        Some(Part::words(words(item)?))
    });
    append(&mut parts, "Verified", verified);

    plain_fields(
        &mut parts,
        input.into_iter().filter(|(_, value)| present(value)),
    );
    if let Some(text) = call
        .raw
        .output
        .value
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        output(
            &mut parts,
            "Output".into(),
            text.into(),
            Format::Literal,
            Fold::OUTPUT,
            Vec::new(),
        );
    }
    Some(View {
        head: Some(Head {
            icon: Icon::Work,
            title: "Submitted the result".into(),
            beside: None,
            outcome,
        }),
        action: None,
        parts,
    })
}

fn status(value: &Value) -> Option<Outcome> {
    use crate::panes::work::{Phase, state_words};
    let word = words(value)?;
    let (label, tone) = match Phase::of(word) {
        Phase::Done | Phase::Stopped => (state_words(word), Tone::Muted),
        Phase::Failed => (state_words(word), Tone::Danger),
        _ if word == "blocked" => ("Blocked".into(), Tone::Warning),
        _ => (word.into(), Tone::Muted),
    };
    Some(Outcome {
        label: label.into(),
        tone,
        running: false,
    })
}

fn commit(value: Option<&Value>) -> Fact {
    let commit = value.and_then(words);
    Fact {
        icon: None,
        label: commit.map(|_| "Commit".into()),
        text: commit.map_or_else(|| "No commit".into(), |sha| sha.chars().take(8).collect()),
        copies: commit.map(str::to_owned),
    }
}

fn words(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}

fn present(value: &Value) -> bool {
    match value {
        Value::Array(values) => !values.is_empty(),
        Value::String(_) => words(value).is_some(),
        _ => true,
    }
}

fn section<T>(
    input: &mut Map<String, Value>,
    key: &str,
    item: impl FnMut(&Value) -> Option<T>,
) -> Vec<T> {
    match input.shift_remove(key) {
        Some(Value::Array(items)) => items.iter().filter_map(item).collect(),
        _ => Vec::new(),
    }
}

fn append(parts: &mut Vec<Part>, label: &str, body: Vec<Part>) {
    if !body.is_empty() {
        parts.push(Part::Caption {
            label: label.into(),
            facts: Vec::new(),
            copies: None,
        });
        parts.extend(body);
    }
}

fn file(path: &str) -> Row {
    let (folder, name) = crate::paths::split(path);
    Row {
        label: name.into(),
        detail: folder.map(Into::into),
        state: None,
    }
}

fn least_confident(item: &Value) -> Option<Part> {
    if let Some(text) = words(item) {
        return Some(Part::words(text));
    }
    let fields = item.as_object()?;
    let place = ["path", "hunk_or_symbol"]
        .into_iter()
        .filter_map(|key| words(fields.get(key)?))
        .collect::<Vec<_>>()
        .join(" · ");
    let text = [
        (!place.is_empty()).then_some(place.as_str()),
        fields.get("why").and_then(words),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n\n");
    (!text.is_empty()).then(|| Part::words(text))
}

fn mutation(item: &Value) -> Option<Part> {
    if let Some(text) = words(item) {
        return Some(Part::words(text));
    }
    let rows = item
        .as_object()?
        .iter()
        .filter(|(_, value)| present(value))
        .map(|(key, value)| field(key, table_value(value).unwrap_or_else(|| value.to_string())))
        .collect();
    table_with_labels(rows, None, |_| true)
}

#[cfg(test)]
mod tests;
