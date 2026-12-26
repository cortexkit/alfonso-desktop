use std::collections::{HashMap, VecDeque};

use super::{Found, Outcome};

#[derive(Debug, PartialEq)]
pub enum Lookup {
    Asking,
    Answer(Outcome),
}

/// Remembers on-demand reads by the id the person pressed, not by the row id
/// the server returned. An execution id can resolve to a different row id.
#[derive(Default)]
pub struct WorkLookups {
    by_id: HashMap<String, Lookup>,
    /// The ids with an answer, oldest first, so the oldest can be dropped.
    answered: VecDeque<String>,
}

impl WorkLookups {
    /// How many answers are kept. A found row makes a second press open at
    /// once; a refusal or a failure is kept only so its line can be shown.
    /// Both count, or pressing many ids that match nothing would grow the
    /// store without end.
    const KEEP: usize = 32;

    pub fn get(&self, id: &str) -> Option<&Lookup> {
        self.by_id.get(id)
    }

    /// Whether a press should send a read. Looking at the stored result or
    /// accepting a reply never initiates a read.
    pub fn ask(&mut self, id: &str) -> bool {
        if matches!(
            self.get(id),
            Some(Lookup::Asking | Lookup::Answer(Outcome::Found(_)))
        ) {
            return false;
        }
        self.by_id.insert(id.to_owned(), Lookup::Asking);
        true
    }

    /// Forgets the answer to `id`, so that a press asks again: work that
    /// couldn't be opened may have started since.
    pub fn forget(&mut self, id: &str) {
        if let Some(Lookup::Answer(_)) = self.get(id) {
            self.by_id.remove(id);
            self.answered.retain(|held| held != id);
        }
    }

    /// Replaces each kept answer for the same work with `found`, its row as it
    /// is now.
    pub fn refresh(&mut self, found: &Found) {
        for lookup in self.by_id.values_mut() {
            if let Lookup::Answer(Outcome::Found(held)) = lookup
                && held.work.id == found.work.id
            {
                held.as_mut().clone_from(found);
            }
        }
    }

    pub fn answer(&mut self, id: &str, answer: Outcome) {
        let Some(lookup @ Lookup::Asking) = self.by_id.get_mut(id) else {
            return;
        };
        *lookup = Lookup::Answer(answer);
        // An id asked again after "not found" or a failure is answered
        // twice: it keeps one place, at the newest end.
        self.answered.retain(|held| held != id);
        self.answered.push_back(id.to_owned());
        if self.answered.len() > Self::KEEP
            && let Some(oldest) = self.answered.pop_front()
        {
            self.by_id.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Outcome {
        Outcome::Found(Box::new(Found {
            work: serde_json::from_value(serde_json::json!({
                "id": "wi_item", "type": "Mason", "title": "Review", "state": "done"
            }))
            .unwrap(),
            owner: None,
        }))
    }

    #[test]
    fn one_read_per_id_and_only_a_later_press_retries_a_failure() {
        let mut lookups = WorkLookups::default();
        assert_eq!(lookups.get("bg_failed"), None);
        assert!(lookups.ask("bg_failed"));
        assert_eq!(lookups.get("bg_failed"), Some(&Lookup::Asking));
        assert!(!lookups.ask("bg_failed"));
        assert!(lookups.ask("bg_missing"));

        let failure = Outcome::Failed("Could not read".into());
        lookups.answer("bg_failed", failure.clone());
        assert_eq!(lookups.get("bg_failed"), Some(&Lookup::Answer(failure)));
        assert!(lookups.ask("bg_failed"));
        assert!(!lookups.ask("bg_failed"));

        lookups.answer("bg_missing", Outcome::NotFound);
        assert_eq!(
            lookups.get("bg_missing"),
            Some(&Lookup::Answer(Outcome::NotFound))
        );
        assert!(lookups.ask("bg_missing"));
    }

    #[test]
    fn the_thirty_third_found_row_evicts_only_the_oldest() {
        let mut lookups = WorkLookups::default();
        for index in 0..32 {
            let id = format!("bg_{index}");
            assert!(lookups.ask(&id));
            lookups.answer(&id, row());
            assert!(!lookups.ask(&id));
        }
        assert_eq!(lookups.get("bg_0"), Some(&Lookup::Answer(row())));
        assert!(lookups.ask("bg_32"));
        lookups.answer("bg_32", row());
        assert!(lookups.ask("bg_0"));
        for index in 1..=32 {
            assert_eq!(
                lookups.get(&format!("bg_{index}")),
                Some(&Lookup::Answer(row()))
            );
        }
    }

    #[test]
    fn a_kept_row_is_replaced_by_a_newer_one_and_forgotten_for_the_next_press() {
        let mut lookups = WorkLookups::default();
        // An execution's id and its item's own id find the same row.
        for id in ["bg_run", "wi_item"] {
            assert!(lookups.ask(id));
            lookups.answer(id, row());
        }
        let Outcome::Found(mut newer) = row() else {
            unreachable!()
        };
        newer.work.title = "Review, again".into();
        lookups.refresh(&newer);
        let newer = Lookup::Answer(Outcome::Found(newer));
        assert_eq!(lookups.get("bg_run"), Some(&newer));
        assert_eq!(lookups.get("wi_item"), Some(&newer));
        lookups.forget("bg_run");
        assert_eq!(lookups.answered, ["wi_item"]);
        assert!(lookups.ask("bg_run"));
        lookups.forget("bg_run");
        assert_eq!(lookups.get("bg_run"), Some(&Lookup::Asking), "on its way");
    }

    #[test]
    fn ids_that_match_nothing_cannot_grow_the_store_without_end() {
        let mut lookups = WorkLookups::default();
        for index in 0..100 {
            let id = format!("wi_missing_{index}");
            assert!(lookups.ask(&id));
            lookups.answer(&id, Outcome::NotFound);
        }
        assert_eq!(lookups.by_id.len(), WorkLookups::KEEP);
        assert_eq!(lookups.get("wi_missing_0"), None);
        assert_eq!(
            lookups.get("wi_missing_99"),
            Some(&Lookup::Answer(Outcome::NotFound))
        );

        // A retried id holds one place, not two.
        assert!(lookups.ask("wi_missing_99"));
        lookups.answer("wi_missing_99", Outcome::NotFound);
        assert_eq!(lookups.by_id.len(), WorkLookups::KEEP);
        assert_eq!(lookups.answered.len(), WorkLookups::KEEP);
    }
}
