//! The rules of the persona editor's instructions template that hold
//! without a window: the options an author defines for the template to
//! read ([`options`]), the instructions themselves and wrapping selected
//! text in a condition on one of those options ([`condition`]), and
//! inserting a value or a condition from what `persona.preview` serves
//! ([`vocabulary`]), and previewing the instructions, alone or as a pair
//! that differs in one thing ([`preview`]).

pub mod condition;
pub mod options;
pub mod preview;
pub mod vocabulary;

#[cfg(test)]
mod tests;
