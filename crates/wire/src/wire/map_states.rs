//! Reading the states a context map or a chat on screen asks for. What is
//! asked for when, and what the answers add up to, is `alfonso-chat`'s,
//! passed on here under the same path.

use super::Op;
use super::conn::Conn;
use super::context::{States, result_of, states};

pub use alfonso_chat::map_states::*;

/// Reads what `request` asks for.
pub async fn fetch(
    conn: &Conn,
    moves: &super::context::SessionMoves,
    asked: &MapRequest,
) -> Result<States, String> {
    let params = asked.params();
    match moves.read(conn, Op::McContextStates, params).await {
        Ok((bytes, _)) => result_of(&bytes).and_then(|inner| states(&inner)),
        Err(error) => Err(super::context::describe(&error)),
    }
}

/// Reads what `asked` asks for of exactly the session it names. A refusal
/// saying the session has moved is the answer, as for
/// [`super::context::fetch_section_exact`].
pub async fn fetch_exact(conn: &Conn, asked: &MapRequest) -> Result<States, String> {
    let params = asked.params();
    let answer = conn
        .call(Op::McContextStates, &params, super::call_options())
        .await;
    match answer {
        Ok(bytes) => result_of(&bytes).and_then(|inner| states(&inner)),
        Err(error) => Err(super::context::describe(&error)),
    }
}
