use std::sync::{Arc, Weak};

use crate::wire::conn::{Conn, PairedLink};
use subc_client_rs::SubcConsumer;

/// The currently selected connections, as seen by their owner.
pub trait LiveRoutes {
    fn here(&self) -> Option<LiveRoute>;
    fn paired(&self, fingerprint: &str) -> Option<LiveRoute>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RouteGeneration {
    Here(u64),
    Paired(u64),
}

/// A short-lived snapshot of a connection. Consult [`LiveRoutes`] again
/// before relying on an earlier observation.
pub struct LiveRoute {
    identity: ConnectionIdentity,
    conn: Option<Conn>,
}

impl LiveRoute {
    pub fn here(computer: impl Into<String>, conn: Conn) -> Option<Self> {
        let Conn::Here(consumer) = &conn else {
            return None;
        };
        let computer = computer.into();
        if computer.is_empty() {
            return None;
        }
        Some(Self {
            identity: ConnectionIdentity {
                computer,
                generation: RouteGeneration::Here(consumer.current_epoch()),
                allocation: Allocation::Here(Arc::downgrade(consumer)),
            },
            conn: Some(conn),
        })
    }

    pub fn paired(link_number: u64, conn: Conn) -> Option<Self> {
        let Conn::Paired {
            fingerprint, link, ..
        } = &conn
        else {
            return None;
        };
        if fingerprint.is_empty() {
            return None;
        }
        Some(Self {
            identity: ConnectionIdentity {
                computer: fingerprint.clone(),
                generation: RouteGeneration::Paired(link_number),
                allocation: Allocation::Paired(Arc::downgrade(link)),
            },
            conn: Some(conn),
        })
    }

    pub fn computer(&self) -> &str {
        self.identity.computer()
    }

    pub fn generation(&self) -> RouteGeneration {
        self.identity.generation()
    }

    /// Only synthetic local routes in unit tests lack a transport.
    pub fn conn(&self) -> Option<&Conn> {
        self.conn.as_ref()
    }

    pub fn matches_conn(&self, conn: &Conn) -> bool {
        self.identity.matches_conn(conn)
    }

    pub(crate) fn identity(&self) -> ConnectionIdentity {
        self.identity.clone()
    }

    pub(super) fn is_current(&self) -> bool {
        self.identity.is_current()
    }

    #[cfg(test)]
    pub(crate) fn test_here(computer: &str, consumer: &Arc<std::sync::atomic::AtomicU64>) -> Self {
        Self {
            identity: ConnectionIdentity {
                computer: computer.into(),
                generation: RouteGeneration::Here(
                    consumer.load(std::sync::atomic::Ordering::Relaxed),
                ),
                allocation: Allocation::TestHere(Arc::downgrade(consumer)),
            },
            conn: None,
        }
    }
}

/// A weak reference prevents a freed connection's address from being reused
/// as evidence, without keeping the transport alive after a route changes.
#[derive(Clone)]
pub(crate) struct ConnectionIdentity {
    computer: String,
    generation: RouteGeneration,
    allocation: Allocation,
}

#[derive(Clone)]
enum Allocation {
    Here(Weak<SubcConsumer>),
    Paired(Weak<dyn PairedLink>),
    #[cfg(test)]
    TestHere(Weak<std::sync::atomic::AtomicU64>),
}

impl PartialEq for ConnectionIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.computer == other.computer
            && self.generation == other.generation
            && match (&self.allocation, &other.allocation) {
                (Allocation::Here(a), Allocation::Here(b)) => Weak::ptr_eq(a, b),
                (Allocation::Paired(a), Allocation::Paired(b)) => Weak::ptr_eq(a, b),
                #[cfg(test)]
                (Allocation::TestHere(a), Allocation::TestHere(b)) => Weak::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl Eq for ConnectionIdentity {}

impl ConnectionIdentity {
    pub(crate) fn computer(&self) -> &str {
        &self.computer
    }

    pub(crate) fn generation(&self) -> RouteGeneration {
        self.generation
    }

    pub(crate) fn matches_live(&self, routes: &dyn LiveRoutes) -> bool {
        let live = match self.generation {
            RouteGeneration::Here(_) => routes.here(),
            RouteGeneration::Paired(_) => routes.paired(self.computer()),
        };
        live.is_some_and(|live| live.identity == *self && live.is_current())
    }

    pub(crate) fn matches_conn(&self, conn: &Conn) -> bool {
        match (&self.allocation, conn) {
            (Allocation::Here(expected), Conn::Here(consumer)) => {
                expected.ptr_eq(&Arc::downgrade(consumer))
                    && self.generation == RouteGeneration::Here(consumer.current_epoch())
            }
            (
                Allocation::Paired(expected),
                Conn::Paired {
                    fingerprint, link, ..
                },
            ) => self.computer == *fingerprint && expected.ptr_eq(&Arc::downgrade(link)),
            _ => false,
        }
    }

    fn is_current(&self) -> bool {
        match &self.allocation {
            Allocation::Here(weak) => weak.upgrade().is_some_and(|consumer| {
                self.generation == RouteGeneration::Here(consumer.current_epoch())
            }),
            Allocation::Paired(weak) => weak.strong_count() > 0,
            #[cfg(test)]
            Allocation::TestHere(weak) => weak.upgrade().is_some_and(|consumer| {
                self.generation
                    == RouteGeneration::Here(consumer.load(std::sync::atomic::Ordering::Relaxed))
            }),
        }
    }
}
