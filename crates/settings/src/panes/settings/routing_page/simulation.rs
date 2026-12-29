//! What the Simulation tab shows: who gets one job of a chosen difficulty,
//! why, who is next, and the map of every difficulty. The box that tries a
//! job on a task's own page asks and answers the same way.

use std::ops::RangeInclusive;

use super::tasks::{HEAD, Seats, follows_order, places, seats};
use super::words::{self, Named, Names, every_task};
use crate::clock::Zone;
use crate::wire::routing_page as wire;
use crate::wire::routing_page::{
    AccountState, Added, Applies, Billing, ChoiceKind, Number, Page, Simulation, SimulationQuery,
};

/// The difficulties a job can be tried at, on either scale.
pub const DIFFICULTY: RangeInclusive<u32> = 0..=100;

/// A kind of job to try, by its difficulty on the two scales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Example {
    pub name: &'static str,
    pub iq: u32,
    pub eq: u32,
}

pub const EXAMPLES: [Example; 5] = [
    Example {
        name: "Small edit",
        iq: 30,
        eq: 0,
    },
    Example {
        name: "Normal coding",
        iq: 70,
        eq: 0,
    },
    Example {
        name: "Hard bug",
        iq: 90,
        eq: 10,
    },
    Example {
        name: "Customer email",
        iq: 45,
        eq: 80,
    },
    Example {
        name: "Design review",
        iq: 80,
        eq: 60,
    },
];

/* ---------------------------------------------------------------- the asking */

/// A task in the tab's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub task: String,
    pub name: String,
}

/// Every task and every part of one, except the chats, whose models the
/// person picks.
pub fn listed(page: &Page, names: &Names) -> Vec<Listed> {
    every_task(page)
        .into_iter()
        .filter(|task| task.id != HEAD)
        .map(|task| Listed {
            task: task.id.clone(),
            name: names.task(&task.id),
        })
        .collect()
}

/// What the tab is about for the task picked.
#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    /// Routing is asked who gets the job.
    Job {
        /// Whether the task follows the person's order.
        ordered: bool,
    },
    /// Several reviewers do the job whatever its difficulty. The page
    /// already says who they are, so nothing is asked, and the sliders, the
    /// map and the pretending are off.
    Reviewers(Vec<Seats>),
}

/// None for a task the page doesn't have any more, and for the chats.
pub fn subject(names: &Names, task: &str) -> Option<Subject> {
    let task = names.task_row(task).filter(|task| task.id != HEAD)?;
    Some(if task.choice.value == ChoiceKind::Panel {
        Subject::Reviewers(seats(names, task))
    } else {
        Subject::Job {
            ordered: follows_order(task),
        }
    })
}

/// The question for one job under the settings the page shows, saved or not.
/// `out` are the plans to pretend are out of quota. None where nothing is
/// asked.
pub fn asked(
    page: &Page,
    names: &Names,
    task: &str,
    (iq, eq): (Number, Number),
    out: &[String],
) -> Option<SimulationQuery> {
    match subject(names, task)? {
        Subject::Reviewers(_) => None,
        Subject::Job { .. } => Some(SimulationQuery {
            draft: page.draft(),
            task: task.to_owned(),
            iq,
            eq,
            out_of_quota: out
                .iter()
                .filter(|plan| names.plan_row(plan).is_some())
                .cloned()
                .collect(),
        }),
    }
}

/// The question of the box on an automatic task's own page. It asks at the
/// judgment the task's jobs normally need, and there is no box where routing
/// doesn't say how much that is.
pub fn tried(page: &Page, names: &Names, task: &str, iq: Number) -> Option<SimulationQuery> {
    let row = names
        .task_row(task)
        .filter(|row| row.choice.value == ChoiceKind::Automatic)?;
    asked(page, names, task, (iq, row.typical_eq?), &[])
}

/// A plan that the person can pretend is out of quota.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pretend {
    pub plan: String,
    pub words: String,
    /// Whether it really is, so pretending changes nothing.
    pub really: bool,
}

/// Every plan that has a quota. A key that is paid for by use has none.
pub fn pretends(page: &Page, names: &Names) -> Vec<Pretend> {
    page.plans
        .iter()
        .filter(|plan| plan.billing != Billing::PayPerToken)
        .map(|plan| {
            let really = !plan.accounts.is_empty()
                && plan
                    .accounts
                    .iter()
                    .all(|account| account.state == AccountState::OutOfQuota);
            let name = names.plan(&plan.id);
            Pretend {
                plan: plan.id.clone(),
                words: if really {
                    words::really_out(&name)
                } else {
                    name
                },
                really,
            }
        })
        .collect()
}

/* ---------------------------------------------------------------- the answer */

/// Who gets the job, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// None when nobody does.
    pub model: Option<String>,
    pub name: String,
    /// The plan and the sign-in it runs on.
    pub runs_on: Option<String>,
    pub why: String,
    /// Who would be asked after it. None when nobody gets the job.
    pub next: Option<String>,
    /// Who gets it once the picked plan is out of quota. None where routing
    /// doesn't say, and when nobody gets the job as it is.
    pub runs_out: Option<String>,
}

impl Answer {
    pub fn of(names: &Names, reply: &Simulation, now: i64, zone: Zone) -> Self {
        let Some(pick) = &reply.pick else {
            return Self {
                model: None,
                name: words::NO_MODEL.to_owned(),
                runs_on: None,
                why: words::no_pick(reply.refused.as_ref(), now, zone),
                next: None,
                runs_out: None,
            };
        };
        let plan = names.plan(&pick.plan);
        Self {
            model: Some(pick.model.clone()),
            name: names.model(&pick.model),
            runs_on: Some(words::runs_on(names, pick)),
            why: words::why(&pick.why).to_owned(),
            next: Some(words::next_in_line(names, &reply.next)),
            runs_out: match &reply.if_plan_runs_out {
                Added::Absent => None,
                Added::Null => Some(words::runs_out(&plan, None)),
                Added::Given(then) => Some(words::runs_out(&plan, Some(&names.model(&then.model)))),
            },
        }
    }

    /// The heading of the box on a task's own page.
    pub fn heading(&self, iq: Number) -> String {
        words::goes_to(iq, self.model.as_ref().map(|_| self.name.as_str()))
    }
}

/// Why each of the other models that were weighed doesn't get the job, for
/// the box on a task's own page.
pub fn passed_over(names: &Names, reply: &Simulation) -> Vec<Named> {
    let picked = reply.pick.as_ref().map(|pick| pick.model.as_str());
    let cost = picked.and_then(|picked| {
        let candidates = &mut reply.candidates.iter();
        candidates
            .find(|candidate| candidate.model == picked)?
            .cost_share
    });
    reply
        .candidates
        .iter()
        .filter(|candidate| Some(candidate.model.as_str()) != picked)
        .map(|candidate| {
            let dearer = cost
                .zip(candidate.cost_share)
                .is_some_and(|(picked, other)| other > picked);
            Named {
                model: candidate.model.clone(),
                name: words::passed_over(&names.model(&candidate.model), candidate, dearer),
            }
        })
        .collect()
}

/// Why the sliders are gone, for a task whose order alone decides.
pub fn order_decides(ordered: bool, applies: Applies) -> Option<&'static str> {
    (ordered && !applies.iq && !applies.eq).then_some(words::ORDER_DECIDES)
}

/* ----------------------------------------------------------------- the map */

/// The map of who gets the job at every point, as the reply draws it. No
/// cell is worked out here.
#[derive(Clone, Copy, Debug)]
pub struct MapView<'a>(&'a wire::Map);

/// One entry of the map's key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// None for the hatching, where no model gets the job.
    pub model: Option<String>,
    pub name: String,
}

impl<'a> MapView<'a> {
    /// None where the difficulty doesn't matter for the task.
    pub fn of(reply: &'a Simulation) -> Option<Self> {
        let map = reply.map.as_ref()?;
        (!map.iq().is_empty() && !map.eq().is_empty()).then_some(Self(map))
    }

    /// How many cells it has across, by `iq`, and up, by `eq`.
    pub fn size(self) -> (usize, usize) {
        (self.0.iq().len(), self.0.eq().len())
    }

    /// The model of one cell, counted from the easiest corner. None where
    /// nobody gets the job, which is hatched.
    pub fn at(self, across: usize, up: usize) -> Option<&'a str> {
        let model = self.0.at(up, across)?;
        Some(self.0.models()[model].as_str())
    }

    /// Every model in the map, and the hatching where the map has any.
    pub fn key(self, names: &Names) -> Vec<Key> {
        let (across, up) = self.size();
        let hatched = (0..up).any(|row| (0..across).any(|column| self.at(column, row).is_none()));
        let models = self.0.models().iter().map(|model| Key {
            model: Some(model.clone()),
            name: names.model(model),
        });
        let hatching = hatched.then(|| Key {
            model: None,
            name: words::NO_MODEL.to_owned(),
        });
        models.chain(hatching).collect()
    }

    /// The difficulty of the cell under the pointer, which stands `across`
    /// and `up` the map, each from 0 to 1.
    pub fn point(self, across: f32, up: f32) -> (Number, Number) {
        let under = |values: &[Number], along: f32| {
            let cell = (along.clamp(0., 1.) * values.len() as f32) as usize;
            values[cell.min(values.len() - 1)]
        };
        (under(self.0.iq(), across), under(self.0.eq(), up))
    }

    /// The next difficulty of the map on either side of `iq`. The last one
    /// stays where it is.
    pub fn step_iq(self, iq: Number, more: bool) -> Number {
        beside(self.0.iq(), iq, more)
    }

    /// The same for `eq`.
    pub fn step_eq(self, eq: Number, more: bool) -> Number {
        beside(self.0.eq(), eq, more)
    }
}

fn beside(values: &[Number], from: Number, more: bool) -> Number {
    let next = if more {
        values.iter().find(|value| **value > from)
    } else {
        values.iter().rev().find(|value| **value < from)
    };
    next.copied().unwrap_or(from)
}

/* --------------------------------------------------------------- the table */

/// The table that shows how every candidate was weighed.
#[derive(Clone, Debug, PartialEq)]
pub struct Reasons {
    pub rows: Vec<Reason>,
    pub about: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    pub model: String,
    pub name: String,
    /// Its place in the task's order, counted from 1.
    pub place: Option<usize>,
    pub picked: bool,
    pub iq: Verdict,
    pub eq: Verdict,
    pub quota: Verdict,
    /// Its cost against the dearest candidate's, from 0 to 1. None where a
    /// price isn't known.
    pub cost_share: Option<f64>,
    /// That a weaker model would do.
    pub note: Option<&'static str>,
}

/// One check of a candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// None for a check that isn't made.
    pub passes: Option<bool>,
    pub words: String,
}

impl Reasons {
    pub fn of(names: &Names, task: &str, reply: &Simulation) -> Self {
        let task = names.task_row(task);
        let ordered = task.is_some_and(follows_order);
        let places = task.map(places).unwrap_or_default();
        let picked = reply.pick.as_ref().map(|pick| pick.model.as_str());
        let score = |check: &wire::Check, applies: bool| {
            // An order that no difficulty can change never makes the check.
            if ordered && !applies {
                return Verdict {
                    passes: None,
                    words: words::NOT_USED.to_owned(),
                };
            }
            let yes_or_no = if check.ok { words::YES } else { words::NO };
            Verdict {
                passes: Some(check.ok),
                words: check.reach.map_or(yes_or_no.to_owned(), words::up_to),
            }
        };
        let row = |candidate: &wire::Candidate| Reason {
            model: candidate.model.clone(),
            name: names.model(&candidate.model),
            place: places.get(candidate.model.as_str()).copied(),
            picked: Some(candidate.model.as_str()) == picked,
            iq: score(&candidate.iq, reply.applies.iq),
            eq: score(&candidate.eq, reply.applies.eq),
            quota: Verdict {
                passes: Some(candidate.quota.ok),
                words: if candidate.quota.ok {
                    words::YES
                } else {
                    words::no_quota(candidate.quota.reason.as_ref())
                }
                .to_owned(),
            },
            cost_share: candidate.cost_share,
            note: candidate.stronger_than_needed.then_some(words::STRONGER),
        };
        Self {
            rows: reply.candidates.iter().map(row).collect(),
            about: if ordered {
                words::WHY_ORDER_ABOUT
            } else {
                words::WHY_ABOUT
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::words::samples::{
        CHANGED, CHILD, MASON, SAVED, built, page, row, sample, with_child,
    };
    use super::*;
    use crate::wire::routing_page::simulation_reply;

    const SIMULATE: &str = fixture!("route-settings-draft-3/simulate.reply.json");
    const OUT: &str = fixture!("route-settings-draft-3/simulate-out-of-quota.reply.json");

    const DELEGATED: &str = "prefrontal.mason";
    const ATHENA: &str = "prefrontal.athena";
    const SUMMARY: &str = "magic-context.summary";
    const SOL: &str = "openai/gpt-6.2-sol";
    const OPUS: &str = "anthropic/claude-opus-5-6";

    fn reply(text: &str, change: impl FnOnce(&mut Value)) -> Simulation {
        let mut reply = sample(text);
        change(&mut reply);
        simulation_reply(reply.to_string().as_bytes()).unwrap()
    }

    /// After 12:00 UTC on 15 Jan 2027, before any reset the tests give.
    const NOW: i64 = 1_800_014_400_000;

    fn answer(reply: &Simulation) -> Answer {
        answer_at(reply, NOW, Zone::Utc)
    }

    fn answer_at(reply: &Simulation, now: i64, zone: Zone) -> Answer {
        let page = page(SAVED);
        Answer::of(&Names::of(&page), reply, now, zone)
    }

    fn at(iq: u32, eq: u32) -> (Number, Number) {
        (iq.into(), eq.into())
    }

    /* The asking. */

    #[test]
    fn the_list_holds_every_task_and_part_but_the_chats() {
        let page = built(SAVED, with_child);
        let listed: Vec<_> = listed(&page, &Names::of(&page))
            .into_iter()
            .map(|task| task.name)
            .collect();
        assert_eq!(
            listed,
            [
                "example.untitled",
                "Delegated work",
                "Quick lookups",
                "Research",
                "Summary writer",
                "Chat summaries"
            ]
        );
    }

    #[test]
    fn a_job_is_asked_about_with_the_pages_draft() {
        let page = page(CHANGED);
        let names = Names::of(&page);
        let out = ["anthropic".to_owned(), "gone".to_owned()];
        let query = asked(&page, &names, DELEGATED, at(90, 20), &out).unwrap();
        let mut request = sample(fixture!(
            "route-settings-draft-3/simulate-out-of-quota.request.json"
        ))["params"]
            .clone();
        request["edits"] = sample(CHANGED)["edits"].clone();
        assert_eq!(serde_json::to_value(&query).unwrap(), request);
        // A part of a task is asked about by its own id.
        let page = built(SAVED, with_child);
        let query = asked(&page, &Names::of(&page), CHILD, at(1, 0), &[]).unwrap();
        assert_eq!(query.task, CHILD);
    }

    #[test]
    fn reviewers_are_shown_and_nothing_is_asked() {
        let page = page(SAVED);
        let names = Names::of(&page);
        let Some(Subject::Reviewers(groups)) = subject(&names, ATHENA) else {
            panic!()
        };
        let taken: Vec<_> = groups[0].taken.iter().map(|seat| &seat.name).collect();
        assert_eq!(taken, ["Claude Opus 5.6", "GPT-6.3 Astra"]);
        assert_eq!(groups[0].empty, 1);
        for task in [ATHENA, HEAD, "gone"] {
            assert_eq!(asked(&page, &names, task, at(70, 20), &[]), None, "{task}");
        }
        assert_eq!(
            [subject(&names, HEAD), subject(&names, "gone")],
            [None, None]
        );
        assert_eq!(
            subject(&names, SUMMARY),
            Some(Subject::Job { ordered: true })
        );
    }

    #[test]
    fn a_job_is_tried_on_its_page_only_with_the_served_judgment() {
        let with_eq = built(SAVED, |reply| {
            for task in reply["tasks"].as_array_mut().unwrap() {
                task["typical_eq"] = json!(35);
            }
        });
        let names = Names::of(&with_eq);
        let query = tried(&with_eq, &names, DELEGATED, 80.into()).unwrap();
        assert_eq!((query.iq, query.eq), at(80, 35));
        assert!(query.out_of_quota.is_empty());
        assert_eq!(query.draft, with_eq.draft());
        for task in [SUMMARY, ATHENA, HEAD] {
            assert_eq!(tried(&with_eq, &names, task, 80.into()), None, "{task}");
        }
        let without = page(SAVED);
        assert_eq!(
            tried(&without, &Names::of(&without), DELEGATED, 80.into()),
            None
        );
    }

    #[test]
    fn a_plan_that_really_is_out_says_so() {
        let page = page(SAVED);
        let plans: Vec<_> = pretends(&page, &Names::of(&page))
            .into_iter()
            .map(|plan| (plan.words, plan.really))
            .collect();
        // One of Anthropic's two sign-ins has quota left.
        assert_eq!(
            plans,
            [
                ("Anthropic".into(), false),
                ("OpenAI".into(), false),
                ("xAI · really is".into(), true)
            ]
        );
    }

    /* The answer. */

    #[test]
    fn the_answer_names_the_pick_its_reason_and_who_is_next() {
        let reply = reply(SIMULATE, |_| {});
        let answer = answer(&reply);
        assert_eq!(answer.model.as_deref(), Some(SOL));
        assert_eq!(answer.name, "GPT-6.2 Sol (OpenAI)");
        assert_eq!(answer.runs_on.as_deref(), Some("OpenAI, Personal sign-in."));
        assert_eq!(
            answer.why,
            "It is the cheapest model that is good enough and has quota."
        );
        assert_eq!(answer.next.as_deref(), Some("Claude Opus 5.6"));
        assert_eq!(
            answer.heading(70.into()),
            "A job of difficulty 70 goes to GPT-6.2 Sol (OpenAI)"
        );
        let page = page(SAVED);
        let passed: Vec<_> = passed_over(&Names::of(&page), &reply)
            .into_iter()
            .map(|model| model.name)
            .collect();
        assert_eq!(
            passed,
            [
                "Grok 4.7: out of quota",
                "GPT-6.1 Terra: covers jobs up to 47",
                "Claude Opus 5.6: stronger than this job needs"
            ]
        );
    }

    #[test]
    fn why_another_model_is_passed_over_never_guesses_a_cost() {
        let why = |change: &dyn Fn(&mut Value)| {
            let reply = reply(SIMULATE, |reply| {
                reply["candidates"][3]["stronger_than_needed"] = json!(false);
                change(reply);
            });
            let page = page(SAVED);
            passed_over(&Names::of(&page), &reply).remove(2).name
        };
        assert_eq!(
            why(&|_| {}),
            "Claude Opus 5.6: good enough, but uses more quota"
        );
        for unknown in [2, 3] {
            assert_eq!(
                why(&|reply| reply["candidates"][unknown]["cost_share"] = Value::Null),
                "Claude Opus 5.6: good enough"
            );
        }
        assert_eq!(
            why(&|reply| {
                reply["candidates"][3]["eq"] = json!({"ok": false, "reach": 15});
            }),
            "Claude Opus 5.6: covers tone and judgment up to 15"
        );
        assert_eq!(
            why(&|reply| {
                reply["candidates"][3]["iq"] = json!({"ok": false, "reach": null});
            }),
            "Claude Opus 5.6: not good enough"
        );
    }

    #[test]
    fn without_a_pick_the_job_waits_for_quota_and_nobody_is_next() {
        let answer = answer(&reply(OUT, |_| {}));
        assert_eq!((&answer.model, answer.name.as_str()), (&None, "No model"));
        assert_eq!(
            answer.why,
            "Every model that is good enough is out of quota. The job waits until one has quota \
             again. If nobody can say when, it stops and says why."
        );
        assert_eq!(
            (answer.runs_on.as_ref(), answer.next.as_ref()),
            (None, None)
        );
        assert_eq!(
            answer.heading(90.into()),
            "A job of difficulty 90 goes to no model"
        );
    }

    #[test]
    fn a_refusal_that_gives_a_reset_names_when_quota_is_back() {
        let recorded: Value =
            serde_json::from_str(fixture!("route-settings-page-v1.2/simulate.json")).unwrap();
        let served = recorded["out-of-quota-until-reset"]["reply"].clone();
        let read = simulation_reply(served.to_string().as_bytes()).unwrap();
        let said = answer(&read);
        assert_eq!(said.model, None);
        assert_eq!(said.name, "No model");
        assert_eq!(
            said.why,
            "Every model that is good enough is out of quota. The first one is back on 18 Jan at \
             08:00. The job waits until then."
        );
        assert_eq!((&said.runs_on, &said.next), (&None, &None));

        // Without a reset time, the sentence is unchanged.
        let without = answer(&reply(OUT, |_| {}));
        assert_eq!(
            without.why,
            "Every model that is good enough is out of quota. The job waits until one has quota \
             again. If nobody can say when, it stops and says why."
        );
        let no_member = simulation_reply(
            {
                let mut bare = served["result"].clone();
                bare["refused"]
                    .as_object_mut()
                    .unwrap()
                    .remove("resets_at_ms");
                bare.to_string()
            }
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(answer(&no_member).why, without.why);
    }

    #[test]
    fn who_gets_the_job_when_the_plan_runs_out_is_said_only_where_it_is_served() {
        let then = |text: &str, value: Option<Value>| {
            answer(&reply(text, |reply| {
                if let Some(value) = value {
                    reply["if_plan_runs_out"] = value;
                }
            }))
            .runs_out
        };
        let opus = json!({"model": OPUS, "variant": "high", "plan": "anthropic"});
        assert_eq!(then(SIMULATE, None), None);
        assert_eq!(
            then(SIMULATE, Some(opus.clone())).as_deref(),
            Some("If OpenAI runs out: Claude Opus 5.6.")
        );
        assert_eq!(
            then(SIMULATE, Some(Value::Null)).as_deref(),
            Some(
                "If OpenAI runs out: the job waits until there is quota again. If nobody can say \
                 when, it stops and says why."
            )
        );
        for beside_no_pick in [None, Some(Value::Null), Some(opus)] {
            assert_eq!(then(OUT, beside_no_pick), None);
        }
    }

    #[test]
    fn a_picks_sign_in_is_named_where_there_is_one() {
        let runs_on = |change: &dyn Fn(&mut Value)| {
            answer(&reply(SIMULATE, |reply| change(&mut reply["pick"])))
                .runs_on
                .unwrap()
        };
        assert_eq!(runs_on(&|pick| pick["account"] = Value::Null), "OpenAI.");
        assert_eq!(
            runs_on(&|pick| pick["account"]["label"] = Value::Null),
            "OpenAI.",
            "the vault's list, which may name the sign-in, hasn't come"
        );
        assert_eq!(
            runs_on(&|pick| {
                pick["plan"] = json!("openai-platform");
                pick["billing"] = json!("pay_per_token");
            }),
            "OpenAI Platform."
        );
        let nobody = answer(&reply(SIMULATE, |reply| reply["next"] = json!([])));
        assert_eq!(nobody.next.as_deref(), Some("nobody"));
        let two = json!([{"model": OPUS}, {"model": SOL}]);
        let two = answer(&reply(SIMULATE, |reply| reply["next"] = two));
        assert_eq!(
            two.next.as_deref(),
            Some("Claude Opus 5.6, then GPT-6.2 Sol (OpenAI)")
        );
    }

    /* The map. */

    #[test]
    fn the_map_shows_the_served_cells_and_its_key_names_them() {
        let saved = page(SAVED);
        let names = Names::of(&saved);
        let full = reply(SIMULATE, |_| {});
        let map = MapView::of(&full).unwrap();
        assert_eq!(map.size(), (21, 21));
        assert_eq!(map.at(0, 0), Some("openai/gpt-6.1-terra"));
        assert_eq!(map.at(14, 0), Some(SOL));
        assert_eq!(map.at(15, 0), Some(OPUS));
        assert_eq!(map.at(0, 20), Some(OPUS));
        let key = |map: MapView| -> Vec<String> {
            map.key(&names).into_iter().map(|key| key.name).collect()
        };
        let models = ["GPT-6.1 Terra", "GPT-6.2 Sol (OpenAI)", "Claude Opus 5.6"];
        assert_eq!(key(map), models);
        // Where nobody gets the job, the hatching is in the key too.
        let hatched = reply(OUT, |_| {});
        let map = MapView::of(&hatched).unwrap();
        assert_eq!((map.at(14, 0), map.at(15, 0)), (Some(SOL), None));
        assert_eq!(key(map), [models[0], models[1], "No model"]);
        assert_eq!(map.key(&names).pop().unwrap().model, None);
        // The map is drawn as served, also against the pick beside it.
        let odd = reply(SIMULATE, |reply| reply["map"]["cells"][4][14] = json!(0));
        assert_eq!(
            MapView::of(&odd).unwrap().at(14, 4),
            Some("openai/gpt-6.1-terra")
        );
        let none = reply(SIMULATE, |reply| reply["map"] = Value::Null);
        assert!(MapView::of(&none).is_none());
    }

    #[test]
    fn a_point_of_the_map_is_the_cell_under_the_pointer() {
        let reply = reply(SIMULATE, |_| {});
        let map = MapView::of(&reply).unwrap();
        assert_eq!(map.point(0., 0.), at(0, 0));
        assert_eq!(map.point(1., 1.), at(100, 100));
        assert_eq!(map.point(-1., 2.), at(0, 100));
        assert_eq!(map.point(14.5 / 21., 4.5 / 21.), at(70, 20));
        // Arrow keys go from cell to cell, also from between two.
        for (from, more, to) in [
            (70, true, 75),
            (72, true, 75),
            (72, false, 70),
            (100, true, 100),
        ] {
            assert_eq!(map.step_iq(from.into(), more), Number::from(to));
            assert_eq!(map.step_eq(from.into(), more), Number::from(to));
        }
        assert_eq!(map.step_eq(0.into(), false), Number::from(0));
        assert_eq!(
            words::map_point(70.into(), 20.into(), &answer(&reply).name),
            "IQ 70, EQ 20: GPT-6.2 Sol (OpenAI)"
        );
    }

    /* The table. */

    fn reasons(page: &Page, task: &str, reply: &Simulation) -> Reasons {
        Reasons::of(&Names::of(page), task, reply)
    }

    #[test]
    fn the_table_shows_how_each_candidate_was_weighed() {
        let page = page(SAVED);
        let table = reasons(&page, DELEGATED, &reply(SIMULATE, |_| {}));
        let rows: Vec<_> = table
            .rows
            .iter()
            .map(|row| {
                (
                    row.name.as_str(),
                    row.picked,
                    [&row.iq, &row.eq, &row.quota].map(|check| (check.passes, &*check.words)),
                    row.note,
                )
            })
            .collect();
        let yes = Some(true);
        let no = Some(false);
        assert_eq!(
            rows,
            [
                (
                    "Grok 4.7",
                    false,
                    [(no, "up to 42"), (yes, "up to 43"), (no, "Out of quota")],
                    None
                ),
                (
                    "GPT-6.1 Terra",
                    false,
                    [(no, "up to 47"), (yes, "up to 44"), (yes, "yes")],
                    None
                ),
                (
                    "GPT-6.2 Sol (OpenAI)",
                    true,
                    [(yes, "up to 74"), (yes, "up to 47"), (yes, "yes")],
                    None
                ),
                (
                    "Claude Opus 5.6",
                    false,
                    [(yes, "up to 100"), (yes, "up to 100"), (yes, "yes")],
                    Some("stronger than needed")
                )
            ]
        );
        assert_eq!(table.about, words::WHY_ABOUT);
        assert!(table.rows.iter().all(|row| row.place.is_none()));
        let out = reasons(&page, DELEGATED, &reply(OUT, |_| {}));
        assert_eq!(out.rows[3].quota.words, "Out of quota in this test");
        assert!(out.rows.iter().all(|row| !row.picked));
        // What isn't served isn't shown as a number.
        let bare = reply(SIMULATE, |reply| {
            reply["candidates"][0]["iq"]["reach"] = Value::Null;
            reply["candidates"][0]["cost_share"] = Value::Null;
        });
        let bare = &reasons(&page, DELEGATED, &bare).rows[0];
        assert_eq!((bare.iq.words.as_str(), bare.cost_share), ("no", None));
    }

    #[test]
    fn an_order_doesnt_use_the_scales_that_dont_apply() {
        let page = page(SAVED);
        let applies = |iq: bool, eq: bool| {
            reply(SIMULATE, |reply| {
                reply["applies"] = json!({"iq": iq, "eq": eq})
            })
        };
        let words = |task: &str, reply: &Simulation| {
            let row = reasons(&page, task, reply).rows.remove(2);
            assert_eq!(row.model, SOL);
            (row.iq.words, row.eq.words)
        };
        let said = |iq: &str, eq: &str| (iq.to_owned(), eq.to_owned());
        assert_eq!(
            words(SUMMARY, &applies(false, false)),
            said("Not used", "Not used")
        );
        assert_eq!(
            words(SUMMARY, &applies(true, false)),
            said("up to 74", "Not used")
        );
        // A task without an order made both checks, whatever they changed.
        assert_eq!(
            words(DELEGATED, &applies(false, false)),
            said("up to 74", "up to 47")
        );
        let table = reasons(&page, SUMMARY, &applies(false, false));
        assert_eq!(table.rows[2].place, Some(2));
        assert_eq!(table.rows[2].iq.passes, None);
        assert_eq!(table.about, words::WHY_ORDER_ABOUT);
    }

    #[test]
    fn the_sliders_leave_only_an_order_that_neither_changes() {
        let applies = |iq, eq| Applies { iq, eq };
        assert_eq!(
            order_decides(true, applies(false, false)),
            Some("This task follows your order, so IQ and EQ don’t change the pick.")
        );
        assert_eq!(order_decides(true, applies(true, false)), None);
        assert_eq!(order_decides(false, applies(false, false)), None);
    }

    #[test]
    fn the_samples_tasks_are_the_ones_the_tests_name() {
        let mut saved = sample(SAVED);
        assert_eq!(saved["tasks"][MASON]["id"], DELEGATED);
        assert_eq!(
            row(&mut saved, "tasks", SUMMARY)["choice"]["value"],
            "order"
        );
    }
}
