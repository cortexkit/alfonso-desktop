use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, value::RawValue};

use super::super::{
    Card, DecodedRecord, GrantIdentity, RawFields, UniqueJson, card_record,
    grant_frame::fingerprint,
    list_continuation, read_record_with_fields,
    served_time::{Reading, served_at},
};
use super::{IssueTime, ObservedRead, ReadEvidence, ReadKind, ReadStart, Tick};

impl ReadStart {
    /// Checks the original list bodies in page order, up to and including the
    /// final page. Parsed display pages no longer contain the skipped rows or
    /// the exact bytes needed to detect conflicting filings.
    pub fn parse_list(&self, pages: &[&[u8]]) -> Result<ObservedRead, String> {
        if !matches!(self.kind, ReadKind::List) || pages.is_empty() {
            return Err("not a complete list of cards".into());
        }
        let mut list = ListEvidence::default();
        for (index, body) in pages.iter().enumerate() {
            let more = index + 1 < pages.len();
            list.fold_page(body, ListPageMode::Supplied { more }, |_| {})?;
        }
        Ok(self.observed(ReadEvidence::List(list)))
    }

    /// Binds a transport or page failure to a list. A failed get instead
    /// goes through `parse_get` with no body and invalidates only its id.
    pub fn list_failed(&self, reason: String) -> Option<ObservedRead> {
        matches!(self.kind, ReadKind::List).then(|| self.observed(ReadEvidence::ListFailed(reason)))
    }

    /// Checks a get against its requested id. Unusable replies are carried to
    /// application as an invalidation, not as evidence of another filing.
    pub fn parse_get(&self, body: Option<&[u8]>) -> Option<ObservedRead> {
        self.parse_get_at(body, None)
    }

    pub(crate) fn parse_get_at(
        &self,
        body: Option<&[u8]>,
        sent: Option<Tick>,
    ) -> Option<ObservedRead> {
        let ReadKind::Get(id) = &self.kind else {
            return None;
        };
        let (card, time) = body
            .and_then(|body| get_card(body, id))
            .map(|(card, served)| (Some(Box::new(card)), IssueTime::new(served, sent)))
            .unwrap_or_default();
        let mut read = self.observed(ReadEvidence::Get(card));
        read.get_time = time;
        Some(read)
    }
}

fn list_page_fields(body: &[u8], checked: bool) -> Result<RawFields<'_>, String> {
    let unreadable = |_| "an unreadable list of cards";
    let outer: RawFields<'_> = serde_json::from_slice(body).map_err(unreadable)?;
    let page: RawFields<'_> = if let Some(result) = outer.get("result")? {
        if checked {
            check_page_members(&outer, "result", |key| {
                matches!(key, "records" | "revision" | "unchanged" | "continuation")
            })?;
        } else {
            outer.check_unique_except("result")?;
        }
        serde_json::from_str(result.get()).map_err(unreadable)?
    } else {
        outer
    };
    if checked {
        check_page_members(&page, "records", |key| key == "result")?;
        let _ = page.read::<String>("revision")?;
        if page.read::<bool>("unchanged")? == Some(true) {
            return Err("a conditional reply is not a full list of cards".into());
        }
    } else {
        page.check_unique_except("records")?;
    }
    Ok(page)
}

fn check_page_members(
    fields: &RawFields<'_>,
    separately_checked: &str,
    misplaced: impl Fn(&str) -> bool,
) -> Result<(), &'static str> {
    let mut keys = BTreeSet::new();
    for (key, raw) in &fields.0 {
        if !keys.insert(key) {
            return Err("a duplicate list field");
        }
        if key == separately_checked {
            // Check records one by one so an unreadable id need not hide its siblings.
            continue;
        }
        if misplaced(key)
            || record_or_answer_field(key)
            || serde_json::from_str::<UniqueJson>(raw.get()).is_err()
        {
            return Err("a contradictory or unreadable list field");
        }
    }
    Ok(())
}

const ANSWER_FIELDS: [&str; 4] = [
    "answeredChoiceId",
    "answeredAtMs",
    "answeredDevice",
    "answeredSurface",
];

// In a list or get reply these belong to individual records or to a
// different reply type. A pending record cannot overrule them at the top.
fn record_or_answer_field(key: &str) -> bool {
    matches!(key, "elicitationId" | "kind" | "state" | "round" | "grant")
        || ANSWER_FIELDS.contains(&key)
        || reply_field(key)
}

fn reply_field(key: &str) -> bool {
    matches!(
        key,
        "error" | "ok" | "code" | "alreadyAnswered" | "elicitation"
    )
}

fn consistent_record(fields: &RawFields<'_>, identity: &GrantIdentity) -> bool {
    !fields
        .0
        .iter()
        .any(|(key, _)| key == "result" || reply_field(key))
        && (identity.state != "pending"
            || ANSWER_FIELDS
                .iter()
                .all(|field| matches!(fields.get(field), Ok(None))))
}

fn get_card(body: &[u8], id: &str) -> Option<(Card, Option<i64>)> {
    let (card, record) = get_record(body, id)?;
    card.has_positive_grant_identity()
        .then(|| (card, served_at(&record)))
}

/// Reads the operator's get reply before checking any card-type-specific proof.
pub(in crate::wire::consent) fn get_record<'a>(
    body: &'a [u8],
    id: &str,
) -> Option<(Card, RawFields<'a>)> {
    let fields = serde_json::from_slice::<RawFields<'_>>(body).ok()?;
    let result = fields.get("result").ok()??;
    // Check the whole envelope, not just the record that survives rendering.
    let UniqueJson(outer) = serde_json::from_slice(body).ok()?;
    if outer
        .as_object()?
        .keys()
        .any(|key| record_or_answer_field(key))
    {
        return None;
    }
    let record = serde_json::from_str::<RawFields<'_>>(result.get()).ok()?;
    let identity = GrantIdentity::read(&record).ok()?;
    if identity.id != id || !consistent_record(&record, &identity) {
        return None;
    }
    Some((card_record(result, &record, true).ok()?, record))
}

pub(in crate::wire::consent) enum ListPageMode {
    // The ordinary approval list displays the cards it could decode even
    // when the reply does not establish that the list is complete.
    Display,
    // The caller already has all the bodies and knows whether another follows.
    Supplied { more: bool },
    Auxiliary(Option<Tick>),
}

#[derive(Default)]
pub(in crate::wire::consent) struct ListEvidence {
    pub(in crate::wire::consent) cards: Vec<Card>,
    pub(super) invalidated: bool,
    rows: BTreeMap<String, Row>,
    /// The latest time a card of the page read last told of the computer's
    /// clock, until [`Self::page_asked_at`] says when that page was asked for.
    page_served_at: Option<i64>,
    /// What the list's pages told of the computer's clock.
    pub(in crate::wire::consent) clock: Option<Reading>,
}

struct Row {
    frame: [u8; 32],
    time: Option<IssueTime>,
    conflict: bool,
    grant: bool,
    // Positions of the checked displays already read for this ID. A later
    // conflict clears just these positions, not the other pages' reviews.
    flow_review_slots: Vec<usize>,
    /// How many records in the list carry this id.
    records: usize,
}

pub(in crate::wire::consent) struct RowFact {
    pub(in crate::wire::consent) id: String,
    pub(in crate::wire::consent) served_at: Option<i64>,
    row: Row,
}

impl RowFact {
    pub(in crate::wire::consent) fn authoritative(&self) -> bool {
        self.row.grant && !self.row.conflict
    }
}

pub(in crate::wire::consent) fn read_row(
    raw: &RawValue,
    report_warnings: bool,
) -> (Result<Card, String>, Option<RowFact>) {
    let DecodedRecord { fields, card } = match read_record_with_fields(raw, report_warnings) {
        Ok(decoded) => decoded,
        Err(line) => return (Err(line), None),
    };
    let fact = GrantIdentity::read(&fields)
        .ok()
        .filter(|_| matches!(fields.get("result"), Ok(None)))
        .map(|identity| {
            let decoded = card.as_ref().ok();
            let grant = decoded.is_some_and(Card::is_framed);
            let frame = decoded
                .and_then(Card::grant_frame_fingerprint)
                .unwrap_or_else(|| fingerprint(raw, &fields));
            let conflict = identity.state != "pending"
                || !consistent_record(&fields, &identity)
                || decoded.is_none_or(|card| grant && !card.has_positive_grant_identity());
            RowFact {
                id: identity.id,
                served_at: served_at(&fields),
                row: Row {
                    frame,
                    time: None,
                    conflict,
                    grant,
                    flow_review_slots: Vec::new(),
                    records: 1,
                },
            }
        });
    (card, fact)
}

impl ListEvidence {
    pub(in crate::wire::consent) fn fold_page(
        &mut self,
        body: &[u8],
        mode: ListPageMode,
        mut skipped: impl FnMut(String),
    ) -> Result<Option<Value>, String> {
        let checked = !matches!(mode, ListPageMode::Display);
        let fields = list_page_fields(body, checked)?;
        let records = match fields.read::<Vec<&RawValue>>("records")? {
            Some(records) => records,
            None if checked => return Err("a list page without records".into()),
            None => Vec::new(),
        };
        let next = list_continuation(&fields);
        if checked && next.is_err() {
            return next;
        }
        if let ListPageMode::Supplied { more } = mode
            && next.as_ref().is_ok_and(Option::is_some) != more
        {
            return Err("not a complete list of cards".into());
        }
        let report_warnings = !matches!(mode, ListPageMode::Auxiliary(_));
        let sent = match mode {
            ListPageMode::Auxiliary(sent) => sent,
            _ => None,
        };
        // The ordinary decoder reports skipped rows only for a readable page.
        for raw in records {
            if let Err(line) = self.read_row(raw, report_warnings, sent)
                && next.is_ok()
            {
                skipped(line);
            }
        }
        next
    }

    fn read_row(
        &mut self,
        raw: &RawValue,
        report_warnings: bool,
        sent: Option<Tick>,
    ) -> Result<(), String> {
        let (mut card, fact) = read_row(raw, report_warnings);
        if let Some(RowFact {
            id,
            served_at,
            row: incoming,
        }) = fact
        {
            self.page_served_at = self.page_served_at.max(served_at);
            let row = self
                .rows
                .entry(id)
                .and_modify(|row| {
                    row.conflict |= incoming.conflict || row.frame != incoming.frame;
                    row.grant |= incoming.grant;
                    row.records += 1;
                })
                .or_insert(incoming);
            row.time = IssueTime::new(served_at, sent);
            if row.conflict {
                for slot in row.flow_review_slots.drain(..) {
                    self.cards[slot].drop_flow_review();
                }
                if let Ok(card) = &mut card {
                    card.drop_flow_review();
                }
            } else if card
                .as_ref()
                .is_ok_and(|card| card.flow_key_review.is_some())
            {
                row.flow_review_slots.push(self.cards.len());
            }
        } else {
            self.invalidated = true;
        }
        // The display keeps its old precedence and can still show a pending
        // row that is not authoritative enough to allow an answer.
        self.cards.push(card?);
        Ok(())
    }

    /// The page read last was asked for at `sent`: what it told of the
    /// computer's clock is counted from then.
    pub(in crate::wire::consent) fn page_asked_at(&mut self, sent: std::time::Instant) {
        let told = Reading::new(self.page_served_at.take(), sent);
        self.clock = Reading::nearer(self.clock, told);
    }

    pub(super) fn issue_time(&self, id: &str) -> Option<IssueTime> {
        let row = self.rows.get(id)?;
        (row.records == 1 && self.authoritative(id)).then_some(row.time)?
    }

    pub(super) fn grant_ids(&self) -> impl Iterator<Item = &String> {
        self.rows
            .iter()
            .filter_map(|(id, row)| row.grant.then_some(id))
    }

    pub(super) fn conflicts(&self) -> impl Iterator<Item = &String> {
        self.rows
            .iter()
            .filter_map(|(id, row)| row.conflict.then_some(id))
    }

    pub(super) fn authoritative(&self, id: &str) -> bool {
        !self.invalidated
            && self
                .rows
                .get(id)
                .is_some_and(|row| row.grant && !row.conflict)
    }

    /// Whether exactly one record of the list carries `id`, in a list whose
    /// every record named its card: a list holding a card twice, even as
    /// the same bytes, is no observation of either.
    pub(super) fn once(&self, id: &str) -> bool {
        !self.invalidated && self.rows.get(id).is_some_and(|row| row.records == 1)
    }

    /// The cards of one page, each counted as a record, with no grant
    /// evidence: for pictures and tests that list cards with no watch.
    pub(super) fn listing(cards: Vec<Card>) -> Self {
        let mut rows = BTreeMap::new();
        for card in &cards {
            rows.entry(card.id.clone())
                .and_modify(|row: &mut Row| {
                    row.records += 1;
                    row.conflict = true;
                })
                .or_insert(Row {
                    frame: [0; 32],
                    time: None,
                    conflict: false,
                    grant: false,
                    records: 1,
                    flow_review_slots: Vec::new(),
                });
        }
        Self {
            cards,
            rows,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(super) fn from_cards(cards: Vec<Card>) -> Self {
        let rows = cards
            .iter()
            .filter_map(|card| {
                let frame = card.grant_frame_fingerprint()?;
                Some((
                    card.id.clone(),
                    Row {
                        frame,
                        time: None,
                        conflict: false,
                        grant: true,
                        flow_review_slots: Vec::new(),
                        records: 1,
                    },
                ))
            })
            .collect();
        Self {
            cards,
            rows,
            ..Self::default()
        }
    }
}
