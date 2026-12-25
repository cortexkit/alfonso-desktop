//! What the answers to a save's calls mean for it. The log gets their codes
//! and never their words, which can name a setting's value.

use subc_client_rs::{CallError, ConfigShowResponse};
use subc_control::config::ConfigPlanView;

use super::CHANGED;
use crate::panes::spending;
use crate::wire::settings::{PlanView, Show, plan_of, said, show_of};

/// How Subconscious answered `config.plan`.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanAnswer {
    Plan(Box<PlanView>),
    /// A plan this app can't read, by its digest.
    Unreadable(String),
    /// Other settings are saved now than the draft starts from.
    Changed,
    /// Refused without a plan, in Settings' words.
    Refused(String),
    /// No answer came.
    Lost,
}

impl PlanAnswer {
    pub fn of(reply: Result<ConfigPlanView, CallError>) -> Self {
        match reply {
            Ok(view) => {
                let digest = String::from(view.digest.clone());
                match plan_of(view) {
                    Ok(plan) => Self::Plan(Box::new(plan)),
                    Err(error) => {
                        crate::log_line!(
                            "routing settings: an unreadable plan ({:?})",
                            error.classify()
                        );
                        Self::Unreadable(digest)
                    }
                }
            }
            Err(error) => {
                log("planning a save", &error);
                match &error {
                    CallError::Module(refusal) if refusal.code == CHANGED => Self::Changed,
                    CallError::Module(_) => Self::Refused(said(&error)),
                    _ => Self::Lost,
                }
            }
        }
    }
}

/// How Subconscious answered `config.apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyAnswer {
    Applied,
    /// The settings, or a record for all computers that the plan rests on,
    /// changed after the plan was made.
    Changed,
    /// The person declined this computer's check.
    Declined,
    /// Refused, in Settings' words.
    Refused(String),
    /// No answer came, so whether it applied is unknown.
    Lost,
}

impl ApplyAnswer {
    /// Only Subconscious's own refusal says that nothing was applied. After
    /// any other error the call may have arrived all the same.
    pub fn of<T>(reply: Result<T, CallError>) -> Self {
        let Err(error) = reply else {
            return Self::Applied;
        };
        log("saving", &error);
        match &error {
            CallError::Module(refusal)
                if refusal.code == CHANGED || refusal.code == "plan_stale" =>
            {
                Self::Changed
            }
            CallError::Module(_) if spending::declined(&error) => Self::Declined,
            CallError::Module(_) => Self::Refused(said(&error)),
            _ => Self::Lost,
        }
    }
}

/// The module's settings from a `config.show` reply, if it can be read.
pub fn show_answer(reply: Result<ConfigShowResponse, CallError>) -> Option<Show> {
    let reply = reply
        .inspect_err(|error| log("reading the settings after a save", error))
        .ok()?;
    show_of(reply)
        .inspect_err(|error| {
            crate::log_line!(
                "routing settings: unreadable settings after a save ({:?})",
                error.classify()
            );
        })
        .ok()
}

fn log(what: &str, error: &CallError) {
    match error {
        CallError::Module(refusal) => {
            crate::log_line!("routing settings: {what} was refused ({})", refusal.code);
        }
        _ => crate::log_line!("routing settings: {what} got no answer"),
    }
}
