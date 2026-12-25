//! One answer to draw again when the person returns to the same selection.

use std::borrow::Borrow;

pub struct Revisit<K, V>(Option<(K, V)>);

impl<K, V> Default for Revisit<K, V> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K, V> Revisit<K, V> {
    pub fn save(&mut self, key: K, value: V) {
        self.0 = Some((key, value));
    }

    pub fn get<Q: Eq + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.0
            .as_ref()
            .filter(|(saved, _)| saved.borrow() == key)
            .map(|(_, value)| value)
    }

    pub fn take<Q: Eq + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        self.0
            .take_if(|(saved, _)| (*saved).borrow() == key)
            .map(|(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_hidden_identity_can_reclaim_its_answer() {
        let mut last = Revisit::default();
        last.save(String::from("a"), 42);
        assert_eq!(last.take("b"), None);
        assert_eq!(last.get("a"), Some(&42));
        last.save(String::from("b"), 17);
        assert_eq!(last.get("a"), None);
        assert_eq!(last.take("b"), Some(17));
        assert_eq!(last.get("b"), None);
    }
}
