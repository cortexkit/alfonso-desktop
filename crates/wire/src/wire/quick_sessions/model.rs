//! Changing the model of a session that runs: `session.set_model`, what its
//! answers mean and what the person reads of one that changed nothing.
//!
//! The change counts from the next message on. A turn that is running ends
//! with the model it began with. The request has no key that tells a repeat
//! from a new one, because giving a session the same model twice does no more
//! than giving it once.

use subc_client_rs::CallError;

use super::replies::{Row, decode_set_model};
use super::{RefusalCode, Request};
use crate::wire::model_change::{Moment, Target};
use crate::wire::{Op, head_model::Selection, log_write_refusal, maybe_sent};

/// Build `session.set_model` for the row `id`, naming the model with its
/// effort and service tier where one was chosen.
pub fn set_model(id: &str, model: &Selection) -> Request {
    set_model_at(id, model, &Moment::Unspecified)
}

pub fn set_model_at(id: &str, model: &Selection, moment: &Moment) -> Request {
    let (op, params) = Target::QuickSession(id).write(model, moment);
    Request::new(op, params)
}

/// A change that gave no new row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelFailure {
    /// The computer refused, and the session keeps its model. `said` is the
    /// sentence it gave for the person, if it gave one.
    Refused {
        code: RefusalCode,
        said: Option<String>,
    },
    /// The request never left this computer.
    NotSent,
    /// Nobody can tell from this whether the model changed.
    Unclear,
}

/// Read a change's outcome for the row `id` of the computer `owner`: the row
/// as it stands after it, which is the same whether the model was already
/// the one asked for. A row of another session is no answer to this request.
pub fn set_model_outcome(
    call: Result<&[u8], &CallError>,
    owner: &str,
    id: &str,
) -> Result<Row, ModelFailure> {
    let body = call.map_err(failure)?;
    match decode_set_model(body) {
        Ok((row, _)) if row.computer.id == owner && row.id == id => Ok(row),
        _ => Err(ModelFailure::Unclear),
    }
}

fn failure(error: &CallError) -> ModelFailure {
    let refusal = match error {
        CallError::Module(refusal) => refusal,
        error if maybe_sent(error) => return ModelFailure::Unclear,
        _ => return ModelFailure::NotSent,
    };
    log_write_refusal("prefrontal", Op::CoreSessionSetModel.name(), refusal);
    let code = RefusalCode::from(refusal.code.as_str());
    let said = match code {
        // It couldn't tell itself whether the change was written.
        RefusalCode::SessionStoreUnavailable => return ModelFailure::Unclear,
        // Written for whoever builds the request, not for the person.
        RefusalCode::InvalidParams | RefusalCode::OperatorCarrierRequired => None,
        _ => Some(refusal.message.trim())
            .filter(|said| !said.is_empty())
            .map(str::to_owned),
    };
    ModelFailure::Refused { code, said }
}

/// The computer a sentence about a change is about.
pub struct ModelWords<'a> {
    /// Its name as a sentence begins with it: "This computer" or "Studio".
    pub first: &'a str,
    /// Its name inside a sentence: "this computer" or "Studio".
    pub inside: &'a str,
}

impl ModelWords<'_> {
    /// After a refusal: the computer's own sentence where it gave one.
    pub fn refused(&self, said: Option<&str>) -> String {
        said.map_or_else(
            || {
                format!(
                    "{} didn\u{2019}t change the model. The session keeps the one it has.",
                    self.first
                )
            },
            str::to_owned,
        )
    }

    /// The computer doesn't know yet whether the change arrived: its own
    /// sentence, or ours where it gave none.
    pub fn unconfirmed(&self, said: Option<&str>) -> String {
        said.map_or_else(
            || {
                format!(
                    "{} doesn\u{2019}t know yet whether the change arrived. The next answer may already come from the new model. Look again in a minute.",
                    self.first
                )
            },
            str::to_owned,
        )
    }

    /// The request never left.
    pub fn not_sent(&self) -> String {
        format!(
            "The request didn\u{2019}t reach {}. The model wasn\u{2019}t changed.",
            self.inside
        )
    }

    /// No clear answer came, and the row, read again, has another model than
    /// the one asked for.
    pub fn still_old(&self) -> String {
        format!(
            "{} didn\u{2019}t answer clearly, and the session still has its old model. Press Use this model to try again.",
            self.first
        )
    }

    /// No clear answer came, and the row couldn't be read again either.
    pub fn unread(&self) -> String {
        format!(
            "{} didn\u{2019}t answer, so the model may have changed. The line under the message box shows it once {} answers again.",
            self.first, self.inside
        )
    }
}
