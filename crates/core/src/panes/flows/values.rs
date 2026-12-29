//! What a copy was set up with. Two copies of one template differ in nothing
//! else, so without these values two reminders look the same.

use serde_json::Value;

use super::{Fact, NameClock, agent_name, instant, only_time, template};
use crate::model::Model;
use crate::phrases::capitalized;
use crate::wire::flows::{Flow, Flows, Parameter};

/// The longest value that stands on a line beside its name. A longer one, such
/// as what a reminder says, gets a section with room for it.
const ON_A_LINE: usize = 60;

/// The values of a copy, in the order its template asks for them.
#[derive(Default)]
pub(super) struct Values {
    /// The short ones, a line each.
    pub lines: Vec<Fact>,
    /// The long ones: what each is called, and its words.
    pub long: Vec<(String, String)>,
}

pub(super) fn values(held: &Flows, flow: &Flow, model: &Model, at: NameClock) -> Values {
    let mut found = Values::default();
    let Some(params) = &flow.display.params else {
        return found;
    };
    let asked = flow
        .display
        .template
        .as_deref()
        .and_then(|id| template(held, id))
        .map_or(&[][..], |entry| &entry.params);
    // What the template no longer asks for was set all the same.
    let known = asked
        .iter()
        .filter_map(|one| Some((&one.name, params.get(&one.name)?, Some(one))));
    let others = params
        .iter()
        .filter(|(name, _)| !asked.iter().any(|one| one.name == **name))
        .map(|(name, value)| (name, value, None));
    for (name, value, one) in known.chain(others) {
        // When the flow runs has a line of its own.
        if moment(value).is_some_and(|ms| only_time(flow) == Some(ms)) {
            continue;
        }
        let Some(words) = words(value, one, model, at) else {
            continue;
        };
        let name = one
            .and_then(|one| one.title.as_deref())
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map_or_else(
                || capitalized(&name.replace(['_', '-'], " ")),
                str::to_owned,
            );
        if words.contains('\n') || words.chars().count() > ON_A_LINE {
            found.long.push((name, words));
        } else {
            found.lines.push(Fact::new(name, words));
        }
    }
    found
}

/// The instant that `value` writes out, date and time.
fn moment(value: &Value) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
    Some(at.timestamp_millis())
}

fn words(value: &Value, asked: Option<&Parameter>, model: &Model, at: NameClock) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Bool(on) => Some(if *on { "Yes" } else { "No" }.into()),
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => {
            let text = text.trim();
            if let Some(label) = asked.and_then(|one| one.labels.as_ref()?.get(text)) {
                return Some(label.clone());
            }
            if model.agent(text).is_some() {
                return Some(agent_name(model, text));
            }
            moment(value)
                .and_then(|ms| instant(ms, at))
                .or_else(|| (!text.is_empty()).then(|| text.to_owned()))
        }
        Value::Array(several) => {
            let several: Vec<_> = several
                .iter()
                .filter_map(|one| words(one, asked, model, at))
                .collect();
            (!several.is_empty()).then(|| several.join(", "))
        }
        Value::Object(parts) => (!parts.is_empty()).then(|| value.to_string()),
    }
}
