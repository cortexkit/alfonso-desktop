//! Presentation of the checks a person starts while a Details answer is visible.

use rune::{Tx, WakeKey};

use super::{Tab, ability_place, checking_read, grant_batch, opened, opened_mut, source};
use crate::state::{App, WindowId};
use crate::ui::action::Waiting;

#[derive(Clone, Copy)]
pub(super) enum For {
    Configuration,
    Withdrawal,
    Grant,
}

impl For {
    fn key(self) -> WakeKey {
        WakeKey::new(0x5045_5253_4f4e_4140 + self as u64)
    }
}

#[derive(Default)]
pub(super) struct Faces([Waiting; 3]);

impl Faces {
    pub(super) fn get(&self, which: For) -> Waiting {
        self.0[which as usize]
    }
}

pub(super) fn begin(s: &mut App, which: For, tx: &mut Tx) {
    let now = crate::gate::now(s);
    if let Some(page) = opened_mut(s, tx.window_key()) {
        let next = Waiting::start(now);
        page.check_wait.0[which as usize] = next;
        next.wake(now, which.key(), tx);
    }
}

pub(super) fn poll(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let mut changed = false;
    for which in [For::Configuration, For::Withdrawal, For::Grant] {
        let Some(page) = opened(s, here) else {
            tx.cancel_wake(which.key());
            continue;
        };
        let previous = page.check_wait.get(which);
        if !previous.busy() {
            continue;
        }
        let pending = page.shows(page.tab)
            && match which {
                For::Configuration => checking_read(s, page),
                For::Withdrawal => {
                    page.shows(Tab::Abilities)
                        && page.agent.as_ref().is_some_and(|agent| {
                            ability_place(s, page).is_some_and(|place| {
                                source::checking_withdrawal(&s.data, agent, &place.at)
                            })
                        })
                }
                For::Grant => matches!(page.grant, Some(grant_batch::Progress::Checking(_))),
            };
        let next = if pending {
            previous.advance(now)
        } else {
            Waiting::Ready
        };
        next.wake(now, which.key(), tx);
        if next != previous {
            opened_mut(s, here).unwrap().check_wait.0[which as usize] = next;
            changed = true;
        }
    }
    changed
}
