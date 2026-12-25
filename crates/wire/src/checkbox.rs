//! How a box to tick is marked.

/// How a box over a group is marked for what is chosen in the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Off,
    /// Some of the group is chosen, not all of it.
    Part,
    On,
}
