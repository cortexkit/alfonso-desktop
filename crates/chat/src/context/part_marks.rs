use super::{MessageState, PartRef, State};

/// What Magic Context did to a stored tool call's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallMark<'a> {
    pub dropped: bool,
    /// The stamp's stage, if the result is stamped to be dropped.
    pub stamp: Option<&'a str>,
    /// The current cost, including a placeholder if the result was dropped.
    pub tokens: Option<TokenCount>,
    /// The host stored the call but never sent it to the model, so the model
    /// never saw it or a result for it.
    pub not_sent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenCount {
    pub tokens: u64,
    pub estimated: bool,
}

/// What a reasoning passage took before it was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DroppedReasoning {
    Tokens(u64),
    Bytes(u64),
    Unknown,
}

fn names(part: &PartRef, key: Option<&str>) -> bool {
    matches!((part, key), (PartRef::PartKey(part), Some(key)) if part == key)
}

impl MessageState {
    /// An unnamed call has no mark unless the entire message was dropped.
    /// The item count, not the stamp or drop record's size, is the cost now.
    pub fn call_mark(&self, key: Option<&str>) -> Option<CallMark<'_>> {
        let item = self
            .items
            .iter()
            .flatten()
            .find(|i| names(&i.part_ref, key));
        let stamp = self
            .stamped_parts
            .iter()
            .find(|s| names(&s.part_ref, key))
            .map(|s| s.stage.as_str());
        let dropped = self.state == State::Dropped
            || self.dropped_parts.iter().any(|d| names(&d.part_ref, key));
        if item.is_none() && stamp.is_none() && !dropped {
            return None;
        }
        Some(CallMark {
            dropped,
            stamp,
            tokens: item.and_then(|item| {
                Some(TokenCount {
                    tokens: item.tokens?,
                    estimated: item.source == "estimate",
                })
            }),
            not_sent: item.is_some_and(|item| item.not_sent),
        })
    }

    /// Reasoning only gets a mark when the passage or its message was dropped.
    pub fn dropped_reasoning(&self, key: Option<&str>) -> Option<DroppedReasoning> {
        if let Some(part) = self.dropped_parts.iter().find(|d| names(&d.part_ref, key)) {
            Some(match (part.size.tokens, part.size.bytes) {
                (Some(tokens), _) => DroppedReasoning::Tokens(tokens),
                (None, Some(bytes)) => DroppedReasoning::Bytes(bytes),
                (None, None) => DroppedReasoning::Unknown,
            })
        } else {
            (self.state == State::Dropped).then_some(DroppedReasoning::Unknown)
        }
    }
}

#[cfg(test)]
mod tests;
