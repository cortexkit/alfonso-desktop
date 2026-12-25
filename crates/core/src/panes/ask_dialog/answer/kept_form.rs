//! What a form's fields hold besides their words, kept while the ask waits.
//!
//! The words a person writes in an ask are kept as drafts, field by field.
//! What they pick is not words: the option of a single choice, the options
//! of a multiple choice, and a suggested text they cleared. Without a record
//! of those, an ask closed by mistake opens again at the agent's
//! recommendations. This is that record: for each question the person moved
//! away from where it starts, what they left it at, and the question as it
//! was asked then.
//!
//! The record is text, kept under one draft key of the ask, so it is saved,
//! and forgotten with the ask, as every other draft is. An app that doesn't
//! know the key reads it as the words of a field it doesn't have.

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Entered, Pick, first_entered};
use crate::model::{Choice, Form, Question, QuestionKind};

/// The draft key, under an ask, of what its form's fields hold besides
/// their words.
pub const FIELD: &str = "picks";

/// What one question's field comes back to when its ask opens again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// A single choice's option, by id.
    Option(String),
    /// A single choice answered in the person's own words.
    Own,
    /// A multiple choice's options, by id, in the order picked.
    Options(Vec<String>),
    /// A text or number field the person emptied: it stays empty, and does
    /// not take the agent's suggestion again.
    Cleared,
}

/// A question as it was asked, in a few characters: its words, its kind,
/// its options and its recommendation. A record made for one wording is not
/// used for another, as a field open in the dialog starts afresh when the
/// agent changes its question.
fn asked_as(question: &Question) -> String {
    let options = |options: &[Choice]| -> Vec<Value> {
        options
            .iter()
            .map(|option| json!([option.id, option.label, option.detail]))
            .collect()
    };
    let kind = match &question.kind {
        QuestionKind::Single(choices) => json!(["single", options(choices)]),
        QuestionKind::Multi(choices) => json!(["multi", options(choices)]),
        QuestionKind::Text => json!(["text"]),
        QuestionKind::LongText => json!(["long_text"]),
        QuestionKind::Number {
            min,
            max,
            integer,
            step,
            unit,
        } => json!(["number", min, max, integer, step, unit]),
        QuestionKind::Unknown(name) => json!(["unknown", name]),
    };
    let whole = json!([
        question.id,
        question.title,
        question.subtitle,
        kind,
        question.recommended
    ]);
    hex::encode(&Sha256::digest(whole.to_string())[..8])
}

/// What `entered`, the field of `question` with `words` in it, is kept as;
/// none while it stands where the form starts it.
fn kept(question: &Question, entered: &Entered, words: &str) -> Option<Kept> {
    let start = first_entered(question);
    match (entered, &start) {
        (Entered::Choice(pick, _), Entered::Choice(first, _)) if pick != first => {
            match pick.as_ref()? {
                Pick::Option(id) => Some(Kept::Option(id.clone())),
                Pick::Own => Some(Kept::Own),
            }
        }
        (Entered::Choices(picks, _), Entered::Choices(first, _)) if picks != first => {
            Some(Kept::Options(picks.clone()))
        }
        (Entered::Text(_) | Entered::Number(_), _)
            if words.trim().is_empty() && start.typed().is_some_and(|text| !text.is_empty()) =>
        {
            Some(Kept::Cleared)
        }
        _ => None,
    }
}

/// The record of `form` as its fields stand: `entered` holds each
/// question's field, in the form's order, and `words` gives what is written
/// in a question's field. None when every field stands where it starts, so
/// that nothing is kept for a form the person only looked at.
pub fn record(
    form: &Form,
    entered: &[Entered],
    words: impl Fn(&Question) -> String,
) -> Option<String> {
    let mut all = Map::new();
    for (question, field) in form.questions.iter().zip(entered) {
        let Some(kept) = kept(question, field, &words(question)) else {
            continue;
        };
        let (name, value) = match kept {
            Kept::Option(id) => ("option", Value::String(id)),
            Kept::Own => ("own", Value::Bool(true)),
            Kept::Options(ids) => ("options", json!(ids)),
            Kept::Cleared => ("cleared", Value::Bool(true)),
        };
        all.insert(
            question.id.clone(),
            json!({"asked": asked_as(question), name: value}),
        );
    }
    (!all.is_empty()).then(|| Value::Object(all).to_string())
}

/// What `record` kept for `question`. None when it kept nothing for it,
/// when the question was asked differently then, or when the record cannot
/// be read: the field then starts where the form starts it. An option the
/// question no longer has is left out.
pub fn restored(record: &str, question: &Question) -> Option<Kept> {
    let all: Value = serde_json::from_str(record).ok()?;
    let one = all.get(&question.id)?;
    if one.get("asked")?.as_str()? != asked_as(question) {
        return None;
    }
    let has = |id: &str| match &question.kind {
        QuestionKind::Single(options) | QuestionKind::Multi(options) => {
            options.iter().any(|option| option.id == id)
        }
        _ => false,
    };
    match &question.kind {
        QuestionKind::Single(_) => {
            if one.get("own").and_then(Value::as_bool) == Some(true) {
                return Some(Kept::Own);
            }
            let id = one.get("option")?.as_str()?;
            has(id).then(|| Kept::Option(id.to_owned()))
        }
        QuestionKind::Multi(_) => {
            let ids = one.get("options")?.as_array()?;
            Some(Kept::Options(
                ids.iter()
                    .filter_map(Value::as_str)
                    .filter(|id| has(id))
                    .map(str::to_owned)
                    .collect(),
            ))
        }
        QuestionKind::Text | QuestionKind::LongText | QuestionKind::Number { .. } => {
            (one.get("cleared").and_then(Value::as_bool) == Some(true)).then_some(Kept::Cleared)
        }
        QuestionKind::Unknown(_) => None,
    }
}

impl Kept {
    /// Puts what was kept back into `field`, which the form has just
    /// started. The words of the field are kept elsewhere and are not
    /// touched.
    pub fn put_back(self, field: &mut Entered) {
        match (self, field) {
            (Kept::Option(id), Entered::Choice(pick, _)) => *pick = Some(Pick::Option(id)),
            (Kept::Own, Entered::Choice(pick, _)) => *pick = Some(Pick::Own),
            (Kept::Options(ids), Entered::Choices(picks, _)) => *picks = ids,
            (Kept::Cleared, Entered::Text(text) | Entered::Number(text)) => text.clear(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(id: &str) -> Choice {
        Choice {
            id: id.into(),
            label: format!("Option {id}"),
            detail: None,
        }
    }

    fn question(id: &str, kind: QuestionKind, recommended: Value) -> Question {
        Question {
            id: id.into(),
            title: format!("Question {id}"),
            subtitle: None,
            kind,
            recommended: Some(recommended),
        }
    }

    fn form() -> Form {
        Form {
            revision: 1,
            questions: vec![
                question(
                    "one",
                    QuestionKind::Single(vec![choice("a"), choice("b")]),
                    json!("a"),
                ),
                question(
                    "many",
                    QuestionKind::Multi(vec![choice("a"), choice("b"), choice("c")]),
                    json!(["a"]),
                ),
                question("words", QuestionKind::Text, json!("A suggested name")),
            ],
            earlier: Vec::new(),
        }
    }

    fn started(form: &Form) -> Vec<Entered> {
        form.questions.iter().map(first_entered).collect()
    }

    /// Opens the form again: every field starts, and takes back what the
    /// record kept for it.
    fn opened_again(form: &Form, record: &str) -> Vec<Entered> {
        let mut fields = started(form);
        for (question, field) in form.questions.iter().zip(&mut fields) {
            if let Some(kept) = restored(record, question) {
                kept.put_back(field);
            }
        }
        fields
    }

    #[test]
    fn a_form_only_looked_at_keeps_nothing() {
        let form = form();
        assert_eq!(
            record(&form, &started(&form), |_| "A suggested name".into()),
            None
        );
    }

    #[test]
    fn picks_and_a_cleared_suggestion_come_back_when_the_ask_opens_again() {
        let form = form();
        let mut fields = started(&form);
        assert!(fields[0].choose("b".into()));
        assert!(fields[1].choose("c".into()));
        assert!(fields[1].choose("a".into()));
        // The person also emptied the field that started with a suggestion.
        let kept = record(&form, &fields, |_| String::new()).expect("the form was changed");
        let again = opened_again(&form, &kept);
        assert_eq!(
            again[0],
            Entered::Choice(Some(Pick::Option("b".into())), String::new())
        );
        assert_eq!(
            again[1],
            Entered::Choices(vec!["c".into()], String::new()),
            "the recommended option was taken off, and stays off"
        );
        assert_eq!(
            again[2],
            Entered::Text(String::new()),
            "the suggestion the person cleared does not come back"
        );
    }

    #[test]
    fn own_words_picked_instead_of_an_option_stay_picked() {
        let form = form();
        let mut fields = started(&form);
        assert!(fields[0].choose_own());
        let kept = record(&form, &fields, |_| "A suggested name".into()).unwrap();
        assert_eq!(restored(&kept, &form.questions[0]), Some(Kept::Own));
    }

    #[test]
    fn a_question_the_agent_changed_starts_afresh() {
        let form = form();
        let mut fields = started(&form);
        fields[0].choose("b".into());
        fields[1].choose("b".into());
        let kept = record(&form, &fields, |_| "A suggested name".into()).unwrap();
        let mut changed = form.clone();
        changed.questions[0].title = "Another question".into();
        assert_eq!(restored(&kept, &changed.questions[0]), None);
        // An unchanged question beside it keeps its picks.
        assert_eq!(
            restored(&kept, &changed.questions[1]),
            Some(Kept::Options(vec!["a".into(), "b".into()]))
        );
    }

    #[test]
    fn a_record_that_cannot_be_read_restores_nothing() {
        let form = form();
        for record in ["", "not json", "[]", r#"{"one": {"option": "b"}}"#] {
            assert_eq!(restored(record, &form.questions[0]), None, "{record:?}");
        }
    }

    #[test]
    fn an_option_the_question_never_had_is_left_out() {
        let form = form();
        let asked = asked_as(&form.questions[1]);
        let record = json!({"many": {"asked": asked, "options": ["c", "gone"]}}).to_string();
        assert_eq!(
            restored(&record, &form.questions[1]),
            Some(Kept::Options(vec!["c".into()]))
        );
    }
}
