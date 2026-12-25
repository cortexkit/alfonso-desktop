use std::collections::HashMap;
use std::rc::Rc;

use crate::model::ViewRef;
use crate::wire::cache_why::Batch;

#[derive(PartialEq, Eq)]
pub struct ReadDemand {
    pub views: Vec<ViewRef>,
}

#[derive(Default)]
pub struct ReadPlan {
    active: Vec<Rc<ReadDemand>>,
    pub batches: HashMap<(String, String), Batch>,
    #[cfg(test)]
    grouped_views: usize,
}

impl ReadPlan {
    /// The caller includes only measurements still shown on their measured
    /// subject, in the same order while those panes remain shown.
    pub fn follow(&mut self, active: Vec<Rc<ReadDemand>>) {
        // Drawing replaces a measurement only when its contents change. Poll
        // can then compare identities without comparing every measured view.
        if self.active.len() == active.len()
            && self
                .active
                .iter()
                .zip(&active)
                .all(|(a, b)| Rc::ptr_eq(a, b))
        {
            return;
        }
        let views = active.iter().flat_map(|demand| &demand.views);
        #[cfg(test)]
        let views = views.inspect(|_| self.grouped_views += 1);
        self.batches = super::view_batches(views)
            .into_iter()
            .map(|((harness, session), versions)| {
                ((harness.into(), session.into()), Batch::new(versions))
            })
            .collect();
        self.active = active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{cache_why::CacheWhy, context::SessionRef};

    #[test]
    fn unchanged_cache_read_plan_touches_no_views() {
        let subject = SessionRef {
            harness: "h".into(),
            runner: "runner".into(),
            session: "s".into(),
        };
        let demand = Rc::new(ReadDemand {
            views: (1..=5_000)
                .map(|version| ViewRef {
                    harness: subject.harness.clone(),
                    session: subject.session.clone(),
                    version,
                })
                .collect(),
        });
        let key = (subject.harness.clone(), subject.session.clone());
        let mut plan = ReadPlan::default();
        let cache = CacheWhy::default();
        plan.follow(vec![demand.clone()]);
        let batch = plan.batches.get_mut(&key).unwrap();
        assert_eq!(batch.due(&cache, &subject).len(), 100);
        let (grouped, checked) = (plan.grouped_views, batch.visits());
        assert_eq!((grouped, checked), (5_000, 100));

        // The connection did not take the batch; the next poll still tries it.
        plan.follow(vec![demand]);
        let batch = plan.batches.get_mut(&key).unwrap();
        assert_eq!(batch.due(&cache, &subject).len(), 100);
        assert_eq!(plan.grouped_views - grouped, 0, "regrouped unchanged views");
        assert_eq!(batch.visits() - checked, 0, "rechecked unchanged versions");
    }
}
