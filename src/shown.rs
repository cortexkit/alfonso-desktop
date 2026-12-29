use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::ops::{Deref, DerefMut};

use rune::Tracked;

thread_local! {
    static WRITES: Cell<u64> = const { Cell::new(0) };
}

/// A window poll compares this before and after applying arrivals on its thread.
pub(crate) fn write_stamp() -> u64 {
    WRITES.get()
}

fn note_write() {
    WRITES.set(WRITES.get().wrapping_add(1));
}

#[cfg(any(feature = "tooling", test))]
#[track_caller]
fn wrote(count: u64) {
    crate::poll_log::wrote(std::panic::Location::caller(), count);
}

/// A value whose reads and mutable borrows tell Rune which panes to rebuild.
/// The tracking token is separate so bookkeeping can borrow the value without
/// invalidating panes that don't draw any of that bookkeeping.
pub struct Shown<T> {
    tracked: Tracked<()>,
    value: T,
}

impl<T> Shown<T> {
    pub fn new(value: T) -> Self {
        Self {
            tracked: Tracked::new(()),
            value,
        }
    }

    /// Borrows without invalidating any pane. Only for bookkeeping no pane draws.
    pub(crate) fn quiet(this: &mut Self) -> &mut T {
        &mut this.value
    }

    /// Applies a reply whose state can tell whether any reader could see a
    /// change. The quiet borrow lets it also update private bookkeeping;
    /// every change visible to a reader still writes the cell.
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    pub fn apply(this: &mut Self, apply: impl FnOnce(&mut T) -> bool) {
        if apply(Self::quiet(this)) {
            this.deref_mut();
        }
    }

    /// Reads without registering a dependency, for use outside the view.
    #[allow(dead_code)]
    pub(crate) fn peek(this: &Self) -> &T {
        &this.value
    }

    #[allow(dead_code)]
    pub fn version(this: &Self) -> u64 {
        Tracked::version(&this.tracked)
    }

    #[allow(dead_code)]
    pub(crate) fn id(this: &Self) -> u64 {
        Tracked::id(&this.tracked)
    }

    /// Which state of which cell this is, without registering a dependency:
    /// equal only while nothing visible was written.
    pub(crate) fn stamp(this: &Self) -> (u64, u64) {
        (Self::id(this), Self::version(this))
    }

    #[cfg(any(test, feature = "test-support"))]
    #[track_caller]
    pub(crate) fn touch(this: &Self) {
        Tracked::touch(&this.tracked);
        note_write();
        wrote(1);
    }
}

impl<T> Deref for Shown<T> {
    type Target = T;

    fn deref(&self) -> &T {
        let _: &() = &self.tracked;
        #[cfg(test)]
        crate::screen_tests::arrivals::read(Self::id(self));
        &self.value
    }
}

impl<T> DerefMut for Shown<T> {
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn deref_mut(&mut self) -> &mut T {
        Tracked::touch(&self.tracked);
        note_write();
        #[cfg(any(feature = "tooling", test))]
        wrote(1);
        #[cfg(test)]
        crate::screen_tests::pane_cells::wrote(Self::id(self), std::panic::Location::caller());
        &mut self.value
    }
}

impl<T: Default> Default for Shown<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for Shown<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: fmt::Debug> fmt::Debug for Shown<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(f)
    }
}

/// Which readers can see a change made to a keyed store.
pub(crate) enum Change<K> {
    None,
    Keys(Vec<K>),
    All,
}

/// Like `Shown`, but a store can let each pane track just the entry it draws.
/// The all-entries token serves readers that look across the whole store.
/// Every visible write also touches that token, so a window poll can detect
/// the change even when no pane has read the affected key yet.
pub struct ShownBy<K, T> {
    all: Shown<T>,
    keys: RefCell<HashMap<K, Tracked<()>>>,
}

impl<K: Eq + Hash, T> ShownBy<K, T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            all: Shown::new(value),
            keys: RefCell::new(HashMap::new()),
        }
    }

    /// A named store accessor should return only the entry for `key`.
    /// A read of a missing entry also needs a token, so its first value shows.
    pub(crate) fn of<'a, Q: Eq + Hash + ToOwned<Owned = K> + ?Sized>(
        this: &'a Self,
        key: &Q,
    ) -> &'a T
    where
        K: Borrow<Q>,
    {
        let mut keys = this.keys.borrow_mut();
        if !keys.contains_key(key) {
            keys.insert(key.to_owned(), Tracked::new(()));
        }
        let token = &keys[key];
        let _: &() = token;
        #[cfg(test)]
        crate::screen_tests::arrivals::read(Tracked::id(token));
        Shown::peek(&this.all)
    }

    pub(crate) fn quiet(this: &mut Self) -> &mut T {
        Shown::quiet(&mut this.all)
    }

    pub(crate) fn peek(this: &Self) -> &T {
        Shown::peek(&this.all)
    }

    /// Raised by every write to any entry that a reader could see.
    pub(crate) fn version(this: &Self) -> u64 {
        Shown::version(&this.all)
    }

    /// [`Shown::stamp`] of the whole store.
    pub(crate) fn stamp(this: &Self) -> (u64, u64) {
        Shown::stamp(&this.all)
    }

    #[cfg(any(test, feature = "test-support"))]
    #[track_caller]
    pub(crate) fn snapshot(this: &Self, touch: bool) -> &Shown<T> {
        if touch {
            for token in this.keys.borrow().values() {
                Tracked::touch(token);
                note_write();
                wrote(1);
            }
        }
        &this.all
    }

    #[cfg(test)]
    pub(crate) fn key_ids(this: &Self) -> Vec<u64> {
        this.keys.borrow().values().map(Tracked::id).collect()
    }

    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    pub(crate) fn apply_key<Q: Eq + Hash + ?Sized>(
        this: &mut Self,
        key: &Q,
        apply: impl FnOnce(&mut T) -> bool,
    ) where
        K: Borrow<Q>,
    {
        if apply(Self::quiet(this)) {
            this.touch_key(key);
            this.all.deref_mut();
        }
    }

    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    pub(crate) fn apply(this: &mut Self, apply: impl FnOnce(&mut T) -> Change<K>) {
        let change = apply(Self::quiet(this));
        this.invalidate(change);
    }

    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn invalidate(&mut self, change: Change<K>) {
        match change {
            Change::None => {}
            Change::Keys(keys) if keys.is_empty() => {}
            Change::Keys(keys) => {
                for key in &keys {
                    self.touch_key(key);
                }
                self.all.deref_mut();
            }
            Change::All => {
                for token in self.keys.get_mut().values() {
                    Tracked::touch(token);
                    #[cfg(any(feature = "tooling", test))]
                    wrote(1);
                    #[cfg(test)]
                    crate::screen_tests::pane_cells::wrote(
                        Tracked::id(token),
                        std::panic::Location::caller(),
                    );
                }
                self.all.deref_mut();
            }
        }
    }

    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    pub(crate) fn forget<Q: Eq + Hash + ?Sized>(this: &mut Self, key: &Q)
    where
        K: Borrow<Q>,
    {
        // Dropping the token marks every pane that read this key as changed,
        // so a pane drawn from the removed entry is built again.
        let _dropped = this.keys.get_mut().remove(key).is_some();
        #[cfg(any(feature = "tooling", test))]
        if _dropped {
            wrote(1);
        }
        this.all.deref_mut();
    }

    /// Drops tokens for entries the store has removed in bulk.
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    pub(crate) fn forget_removed(this: &mut Self, removed: impl Fn(&K, &T) -> bool) {
        let held = Shown::peek(&this.all);
        let keys = this.keys.get_mut();
        let before = keys.len();
        keys.retain(|key, _| !removed(key, held));
        if keys.len() != before {
            #[cfg(any(feature = "tooling", test))]
            wrote((before - keys.len()) as u64);
            this.all.deref_mut();
        }
    }

    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn touch_key<Q: Eq + Hash + ?Sized>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
    {
        if let Some(token) = self.keys.get_mut().get(key) {
            Tracked::touch(token);
            #[cfg(any(feature = "tooling", test))]
            wrote(1);
            #[cfg(test)]
            crate::screen_tests::pane_cells::wrote(
                Tracked::id(token),
                std::panic::Location::caller(),
            );
        }
    }
}

impl<K, T> Deref for ShownBy<K, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.all
    }
}

impl<K: Eq + Hash, T> DerefMut for ShownBy<K, T> {
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn deref_mut(&mut self) -> &mut T {
        self.invalidate(Change::All);
        Self::quiet(self)
    }
}

impl<K: Eq + Hash, T: Default> Default for ShownBy<K, T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<K: Eq + Hash, T> From<T> for ShownBy<K, T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
