//! The models and thinking levels that a task's order can hold
//! (`route.ladder_choices`), for each order some window shows. They are
//! read when an order comes into sight, and again when the settings, the
//! list of models or the connection they were read with is another one.

use alfonso_core::panes::settings::routing_page::draft::LinkId;
use alfonso_core::wire::ladder_choices::{self, Failure, Query};
use alfonso_core::wire::routing_page::{Base, Catalog, Page};

/// What is known of the models one order can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choices {
    /// No answer yet.
    Reading,
    /// The only answer so far was a failure.
    Failed,
    /// The last answer, which can name no model at all. It stands while they
    /// are read again and when that fails.
    Read(ladder_choices::Choices),
}

struct Order {
    task: String,
    choices: Choices,
    /// Whether they have to be read, as soon as something can be asked.
    due: bool,
    /// What they were last asked for with.
    asked_with: Option<(LinkId, Base, Catalog)>,
    /// The number of the request out.
    out: Option<u64>,
}

/// The orders in sight.
#[derive(Default)]
pub(super) struct Orders(Vec<Order>);

impl Orders {
    pub(super) fn choices(&self, task: &str) -> &Choices {
        self.0
            .iter()
            .find(|order| order.task == task)
            .map_or(&Choices::Reading, |order| &order.choices)
    }

    /// A window opened the page of `task`, perhaps beside another one that
    /// shows it already.
    pub(super) fn came_into_sight(&mut self, task: &str) {
        self.read_again(task);
    }

    /// For a scene: `choices` as the answer for the order of `task`.
    pub(super) fn sample(&mut self, task: &str, choices: ladder_choices::Choices) {
        self.0.push(Order {
            task: task.to_owned(),
            choices: Choices::Read(choices),
            due: false,
            asked_with: None,
            out: None,
        });
    }

    /// Reads the choices of `task` once more. Returns whether its order is
    /// in sight.
    pub(super) fn read_again(&mut self, task: &str) -> bool {
        let order = self.0.iter_mut().find(|order| order.task == task);
        order.map(|order| order.due = true).is_some()
    }

    /// The requests to send now for the orders of `shown`, each with its
    /// number, counted on from `serial`, and whether anything shown changed.
    /// While `asks` is false they wait.
    pub(super) fn turn(
        &mut self,
        shown: Vec<&str>,
        page: Option<&Page>,
        link: LinkId,
        asks: bool,
        serial: &mut u64,
    ) -> (Vec<(u64, Query)>, bool) {
        let before = self.0.len();
        self.0
            .retain(|order| page.is_some() && shown.contains(&order.task.as_str()));
        let mut changed = self.0.len() != before;
        let mut requests = Vec::new();
        let Some(page) = page else {
            return (requests, changed);
        };
        for task in shown {
            if !self.0.iter().any(|order| order.task == task) {
                self.0.push(Order {
                    task: task.to_owned(),
                    choices: Choices::Reading,
                    due: true,
                    asked_with: None,
                    out: None,
                });
            }
        }
        for order in &mut self.0 {
            order.due |= !order
                .asked_with
                .as_ref()
                .is_some_and(|(on, base, catalog)| {
                    *on == link && *base == page.base && *catalog == page.catalog
                });
            if !order.due {
                continue;
            }
            if order.choices == Choices::Failed {
                order.choices = Choices::Reading;
                changed = true;
            }
            // An answer still on its way is to an older question.
            order.out = None;
            if asks {
                *serial += 1;
                order.due = false;
                order.asked_with = Some((link, page.base.clone(), page.catalog.clone()));
                order.out = Some(*serial);
                let consumer = order.task.clone();
                requests.push((*serial, Query { consumer }));
            }
        }
        (requests, changed)
    }

    /// Takes the answer to request `number`. Returns whether it was still
    /// waited for.
    pub(super) fn answered(
        &mut self,
        number: u64,
        reply: Result<ladder_choices::Choices, Failure>,
    ) -> bool {
        let Some(order) = self.0.iter_mut().find(|order| order.out == Some(number)) else {
            return false;
        };
        order.out = None;
        match (reply, &order.choices) {
            (Err(_), Choices::Read(_)) => return true,
            (reply, _) => order.choices = reply.map_or(Choices::Failed, Choices::Read),
        }
        true
    }
}
