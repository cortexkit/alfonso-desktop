//! What the Sign-ins and quota tab shows: each plan's sign-ins and how much
//! automatic work may use of them, and how a plan with several sign-ins
//! uses them.

use super::tasks::{Step, whole};
use super::words::{self, Names};
use crate::clock::Zone;
use crate::wire::routing_page::{
    Account, AccountState, Change, Number, Page, PaidKey, Plan, Setting, SourceKind, Strategy,
};

/// One plan's card.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanCard {
    pub plan: String,
    pub name: String,
    pub sign_ins: Vec<SignIn>,
    /// None for a plan that has no such setting, such as a key.
    pub automatic_work: Option<AutomaticWork>,
    /// None for a plan that doesn't charge for every call.
    pub paid: Option<Paid>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignIn {
    pub name: String,
    /// Whether `name` is its own. Until the vault's list has come, an account
    /// routing gave no label says only what kind it is.
    pub named: bool,
    /// The part of it that is used, for its bar. None where that isn't
    /// known, which is not the same as unused.
    pub used: Option<f64>,
    pub full: bool,
    /// It can't take work until somebody does something about it, or routing
    /// tries it again.
    pub trouble: bool,
    pub words: String,
}

/// The cards of every plan. `now` and `zone` say when a full sign-in is
/// back.
pub fn cards(page: &Page, names: &Names, now: i64, zone: Zone) -> Vec<PlanCard> {
    let card = |plan: &Plan| PlanCard {
        plan: plan.id.clone(),
        name: names.plan(&plan.id),
        sign_ins: plan
            .accounts
            .iter()
            .map(|account| SignIn::of(names, account, now, zone))
            .collect(),
        automatic_work: plan
            .keep_free_percent
            .as_ref()
            .map(|setting| AutomaticWork::of(names, plan, setting)),
        paid: plan
            .paid_automatic
            .as_ref()
            .map(|setting| Paid::of(plan, setting)),
    };
    page.plans.iter().map(card).collect()
}

impl SignIn {
    fn of(names: &Names, account: &Account, now: i64, zone: Zone) -> Self {
        let full = account.state == AccountState::OutOfQuota;
        let trouble = words::sign_in_trouble(&account.state, account.reason.as_ref());
        let name = names.account(&account.account_id, &account.label);
        Self {
            named: name.is_some(),
            name: name.unwrap_or_else(|| words::unnamed(&account.account_id).to_owned()),
            used: account.used_percent,
            full,
            trouble: trouble.is_some(),
            words: match (trouble, account.used_percent) {
                (Some(trouble), _) => trouble.to_owned(),
                _ if full => words::full(account.resets_at_ms, now, zone),
                (None, Some(used)) => words::used(used),
                (None, None) => words::USAGE_NOT_KNOWN.to_owned(),
            },
        }
    }
}

/* ------------------------------------------------------------ automatic work */

/// The slider that says up to how much of each sign-in automatic work may
/// use. Routing keeps the other side of it: the part that stays free.
#[derive(Clone, Debug, PartialEq)]
pub struct AutomaticWork {
    plan: String,
    /// The percentage used at which automatic work stops.
    pub stops_at: f64,
    /// The lowest and highest point the slider reaches. None where routing
    /// serves no limits, and the slider then doesn't move.
    pub limits: Option<(Number, Number)>,
    pub locked: Option<&'static str>,
    pub spoken: String,
}

/// How far apart the slider's points are.
const STEP: f64 = 5.;

impl AutomaticWork {
    fn of(names: &Names, plan: &Plan, kept: &Setting<Number>) -> Self {
        let point = |points: f64| Number::from((points * STEP).clamp(0., 100.) as u32);
        let limits = kept.min.zip(kept.max).map(|(min, max)| {
            // The points inside the limits, which needn't be points
            // themselves.
            let lowest = ((100. - max.get()) / STEP).ceil();
            let highest = ((100. - min.get()) / STEP).floor();
            (point(lowest), point(highest))
        });
        Self {
            plan: plan.id.clone(),
            stops_at: 100. - kept.value.get(),
            limits: limits.filter(|(lowest, highest)| lowest <= highest),
            locked: kept.locked.as_ref().map(words::locked),
            spoken: words::automatic_work_spoken(&names.plan(&plan.id)),
        }
    }

    /// The point nearest to where the pointer or a screen reader puts the
    /// handle.
    pub fn exact(&self, stops_at: f64) -> Option<Number> {
        let (lowest, highest) = self.limits?;
        Some(whole((stops_at / STEP).round() * STEP, lowest, highest))
    }

    /// The point a key leads to from `from`, the last one asked for: always
    /// the next one on that side, also from between two points.
    pub fn stepped(&self, from: f64, step: Step) -> Option<Number> {
        let (lowest, highest) = self.limits?;
        let below = |points: f64| ((from / STEP).ceil() - points) * STEP;
        let above = |points: f64| ((from / STEP).floor() + points) * STEP;
        self.exact(match step {
            Step::Less => below(1.),
            Step::FarLess => below(2.),
            Step::More => above(1.),
            Step::FarMore => above(2.),
            Step::Least => lowest.get(),
            Step::Most => highest.get(),
        })
    }

    /// What a point sends: the part it leaves free.
    pub fn set(&self, stops_at: Number) -> Change {
        Change::KeepFree {
            plan: self.plan.clone(),
            percent: Number::from((100. - stops_at.get()).clamp(0., 100.) as u32),
        }
    }
}

/* -------------------------------------------------------------- pay per use */

/// The switch that lets automatic work use a plan that charges for every
/// call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paid {
    plan: String,
    pub on: bool,
    pub locked: Option<&'static str>,
}

impl Paid {
    fn of(plan: &Plan, setting: &Setting<bool>) -> Self {
        let other = !setting.value;
        Self {
            plan: plan.id.clone(),
            on: setting.value,
            // A switch that can't go to its other side is locked, also
            // where routing gives no reason.
            locked: match &setting.locked {
                Some(why) => Some(words::locked(why)),
                None => (!setting.options.contains(&other)).then_some(words::CANT_CHANGE),
            },
        }
    }

    pub fn turn(&self, on: bool) -> Change {
        Change::PaidAutomatic {
            plan: self.plan.clone(),
            on,
        }
    }
}

/* ------------------------------------------------------- several sign-ins */

/// The one card that sets how every plan uses several sign-ins, except the
/// plans that have a way of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct StrategyCard {
    pub locked: Option<&'static str>,
    pub ways: Vec<Way>,
    /// A line for each plan with several sign-ins and its own way.
    pub own: Vec<String>,
}

/// One way to use several sign-ins, as a picture with words.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// Which picture stands for it.
    pub strategy: Strategy,
    pub title: &'static str,
    pub about: &'static str,
    pub chosen: bool,
    /// What a press sends: the general setting, for no plan in particular.
    pub change: Change,
}

/// The ways in the order the page shows them.
const WAYS: [Strategy; 4] = [
    Strategy::Sticky,
    Strategy::Hybrid,
    Strategy::RoundRobin,
    Strategy::Ordered,
];

impl StrategyCard {
    /// None while no plan has several sign-ins.
    pub fn of(page: &Page, names: &Names) -> Option<Self> {
        let several = |plan: &&Plan| plan.accounts.len() > 1;
        if !page.plans.iter().any(|plan| several(&plan)) {
            return None;
        }
        let own = |plan: &&Plan| plan.strategy.source.from == SourceKind::Own;
        let covered: Vec<&Plan> = page.plans.iter().filter(|plan| !own(plan)).collect();
        // The general setting shows in the plans that follow it. Where none
        // does, no reply says what it is.
        let chosen = covered
            .first()
            .map(|plan| &plan.strategy.value)
            .filter(|way| covered.iter().all(|plan| plan.strategy.value == **way));
        // It can still be set then, to what works for every plan.
        let asked: Vec<&Plan> = if covered.is_empty() {
            page.plans.iter().collect()
        } else {
            covered.clone()
        };
        Some(Self {
            locked: locked(&asked),
            ways: WAYS
                .into_iter()
                .filter(|way| asked.iter().all(|plan| plan.strategy.options.contains(way)))
                .filter_map(|way| {
                    let (title, about) = words::strategy(&way)?;
                    Some(Way {
                        title,
                        about,
                        chosen: chosen == Some(&way),
                        change: Change::Strategy {
                            plan: None,
                            strategy: way.clone(),
                        },
                        strategy: way,
                    })
                })
                .collect(),
            own: page
                .plans
                .iter()
                .filter(several)
                .filter(own)
                .map(|plan| words::own_strategy(&names.plan(&plan.id), &plan.strategy.value))
                .collect(),
        })
    }
}

/// Why the card is locked: every plan it asks about is. Their reason stands
/// where they share one.
fn locked(plans: &[&Plan]) -> Option<&'static str> {
    let mut reasons = plans
        .iter()
        .map(|plan| plan.strategy.locked.as_ref().map(words::locked));
    let first = reasons.next()??;
    let mut same = true;
    for reason in reasons {
        same &= reason? == first;
    }
    Some(if same { first } else { words::CANT_CHANGE })
}

/* ----------------------------------------------------------- paid keys */

/// The card that sets when a key with a price per use takes a job by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct PaidKeysCard {
    pub locked: Option<&'static str>,
    pub tiles: Vec<PaidKeyTile>,
}

/// One time a key with a price per use can take a job, as a tile's words.
#[derive(Clone, Debug, PartialEq)]
pub struct PaidKeyTile {
    pub value: PaidKey,
    pub title: &'static str,
    pub about: &'static str,
    pub chosen: bool,
    pub change: Change,
}

/// The values in the order the card shows them.
const PAID_KEY_VALUES: [PaidKey; 2] = [PaidKey::AfterPlans, PaidKey::ByPrice];

impl PaidKeysCard {
    /// None unless routing serves the setting, some plan has the switch
    /// for automatic work on a key that charges per call, and at least one
    /// offered value is one this app has words for.
    pub fn of(page: &Page) -> Option<Self> {
        let setting = page.paid_keys.as_ref()?;
        if !page.plans.iter().any(|plan| plan.paid_automatic.is_some()) {
            return None;
        }
        let tiles: Vec<PaidKeyTile> = PAID_KEY_VALUES
            .into_iter()
            .filter(|value| setting.options.contains(value))
            .filter_map(|value| {
                let (title, about) = words::paid_key(&value)?;
                Some(PaidKeyTile {
                    chosen: setting.value == value,
                    change: Change::PaidKeys {
                        value: value.clone(),
                    },
                    value,
                    title,
                    about,
                })
            })
            .collect();
        if tiles.is_empty() {
            return None;
        }
        Some(Self {
            locked: setting.locked.as_ref().map(words::locked),
            tiles,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::words::samples::{SAVED, built, page, row};
    use super::*;

    /// Two days before the time the samples' sign-ins are back.
    const NOW: i64 = 1_798_200_000_000 - 2 * 86_400_000;

    fn cards_of(page: &Page) -> Vec<PlanCard> {
        cards(page, &Names::of(page), NOW, Zone::Local)
    }

    fn body(change: &Change) -> Value {
        serde_json::to_value(change).unwrap()
    }

    /// "Usage isn't known" would hide that a sign-in does no work at all.
    #[test]
    fn a_sign_in_that_cant_take_work_says_why() {
        let shown = |change: &dyn Fn(&mut Value)| {
            let recorded = fixture!("route-settings-page-v1.3/page.json");
            let recorded: Value = serde_json::from_str(recorded).unwrap();
            let mut reply = recorded["account-in-each-state"]["reply"]["result"].clone();
            change(&mut reply["plans"][0]["accounts"][0]);
            let page = crate::wire::routing_page::page_reply(reply.to_string().as_bytes()).unwrap();
            cards_of(&page).remove(0).sign_ins
        };
        let sign_ins = shown(&|_| {});
        let said: Vec<_> = sign_ins
            .iter()
            .map(|one| (one.words.as_str(), one.trouble))
            .collect();
        let expected = [
            ("No credit left", true),
            ("40% used", false),
            ("Paused after errors. Tried again soon.", true),
            ("The provider refuses this sign-in", true),
            ("Needs attention in Sign-ins & keys", true),
        ];
        assert_eq!(said[..5], expected);
        assert!(said[5].0.starts_with("Full") && !said[5].1);
        // Routing doesn't say why, or gives a reason this app doesn't know.
        for reason in [Value::Null, json!("a_reason_of_next_year")] {
            let sign_ins = shown(&|account| account["reason"] = reason.clone());
            assert_eq!(sign_ins[0].words, "Can’t be used right now");
            assert!(sign_ins[0].trouble);
        }
    }

    #[test]
    fn a_sign_in_says_what_is_used_and_when_a_full_one_is_back() {
        let cards = cards_of(&page(SAVED));
        let names: Vec<_> = cards.iter().map(|card| card.name.as_str()).collect();
        assert_eq!(names, ["Anthropic", "OpenAI", "xAI", "OpenAI Platform"]);
        let [personal, work] = &cards[0].sign_ins[..] else {
            panic!()
        };
        assert_eq!(
            (personal.name.as_str(), personal.words.as_str()),
            ("Personal", "22% used")
        );
        assert!(work.full && !personal.full);
        let back = crate::model::written_at(1_798_200_000_000, NOW, Zone::Local);
        assert_eq!(work.words, format!("Full. Back {back}."));
        // Usage that isn't known is not a usage of zero.
        let key = &cards[3].sign_ins[0];
        assert_eq!((key.used, key.words.as_str()), (None, "Usage isn’t known"));
        let page = built(SAVED, |reply| {
            let account = &mut row(reply, "plans", "xai")["accounts"][0];
            account["resets_at_ms"] = Value::Null;
            account["label"] = Value::Null;
        });
        let grok = &cards_of(&page)[2].sign_ins[0];
        assert_eq!(
            (grok.name.as_str(), grok.words.as_str()),
            ("Sign-in", "Full"),
            "the vault's list, which may name it, hasn't come"
        );
    }

    fn work(kept: Value) -> AutomaticWork {
        let page = built(SAVED, |reply| {
            let setting = &mut row(reply, "plans", "anthropic")["keep_free_percent"];
            for (name, value) in kept.as_object().unwrap() {
                setting[name] = value.clone();
            }
        });
        cards_of(&page).remove(0).automatic_work.unwrap()
    }

    #[test]
    fn automatic_work_is_what_isnt_kept_free() {
        let claude = work(json!({}));
        assert_eq!(claude.stops_at, 70.);
        assert_eq!(
            words::automatic_work(claude.stops_at),
            "Automatic work stops at 70% used"
        );
        assert_eq!(claude.limits, Some((0.into(), 100.into())));
        for (stops_at, kept) in [(70, 30), (0, 100), (100, 0), (45, 55)] {
            assert_eq!(
                body(&claude.set(stops_at.into())),
                json!({"kind": "keep_free", "plan": "anthropic", "percent": kept})
            );
        }
        let none = work(json!({"value": 100}));
        assert_eq!(words::automatic_work(none.stops_at), "No automatic work");
        // The API key keeps nothing free, because it has no such setting.
        assert_eq!(cards_of(&page(SAVED))[3].automatic_work, None);
    }

    #[test]
    fn the_handle_moves_in_steps_of_five_within_the_served_limits() {
        let work = work(json!({"value": 28, "min": 3, "max": 81}));
        // From 100 less 81 to 100 less 3, at the points between them.
        assert_eq!(work.limits, Some((20.into(), 95.into())));
        assert_eq!(work.stops_at, 72.);
        for (at, point) in [(0., 20), (61., 60), (63., 65), (100., 95)] {
            assert_eq!(work.exact(at), Some(point.into()), "{at}");
        }
        for (step, point) in [
            (Step::Less, 70),
            (Step::More, 75),
            (Step::FarLess, 65),
            (Step::FarMore, 80),
            (Step::Least, 20),
            (Step::Most, 95),
        ] {
            assert_eq!(work.stepped(72., step), Some(point.into()), "{step:?}");
        }
        assert_eq!(work.stepped(75., Step::More), Some(80.into()));
        assert_eq!(work.stepped(95., Step::More), Some(95.into()));
    }

    #[test]
    fn without_limits_the_handle_stays() {
        let still = work(json!({"min": null}));
        assert_eq!((still.limits, still.exact(50.)), (None, None));
        let locked = work(json!({"locked": "set_for_all_computers"}));
        assert_eq!(locked.locked, Some("Set for all your computers."));
    }

    #[test]
    fn a_key_has_a_switch_for_automatic_jobs() {
        let cards = cards_of(&page(SAVED));
        assert!(cards[..3].iter().all(|card| card.paid.is_none()));
        let paid = cards[3].paid.as_ref().unwrap();
        assert_eq!((paid.on, paid.locked), (false, None));
        assert_eq!(
            body(&paid.turn(true)),
            json!({"kind": "paid_automatic", "plan": "openai-platform", "on": true})
        );
        let page = built(SAVED, |reply| {
            row(reply, "plans", "openai-platform")["paid_automatic"]["options"] = json!([false]);
        });
        let paid = cards_of(&page)[3].paid.clone().unwrap();
        assert_eq!(paid.locked, Some("This can’t be changed here."));
    }

    /* Several sign-ins. */

    /// The card after `change` was made to each plan's way of using several
    /// sign-ins.
    fn card(change: impl Fn(&str, &mut Value)) -> Option<StrategyCard> {
        let page = built(SAVED, |reply| {
            for plan in reply["plans"].as_array_mut().unwrap() {
                let id = plan["id"].as_str().unwrap().to_owned();
                change(&id, plan);
            }
        });
        StrategyCard::of(&page, &Names::of(&page))
    }

    fn chosen(card: &StrategyCard) -> Vec<&str> {
        let chosen = card.ways.iter().filter(|way| way.chosen);
        chosen.map(|way| way.title).collect()
    }

    fn own(plan: &mut Value, way: &str) {
        plan["strategy"]["source"] = json!({"from": "own"});
        plan["strategy"]["value"] = json!(way);
    }

    #[test]
    fn one_card_sets_the_general_way() {
        let card = card(|_, _| {}).unwrap();
        let ways: Vec<_> = card.ways.iter().map(|way| (way.title, way.about)).collect();
        assert_eq!(
            ways,
            [
                (
                    "Keep conversations on their account",
                    "Best for long chats. New ones start where there is most quota."
                ),
                (
                    "Keep conversations, spread new ones",
                    "Running chats stay. New ones go to the least busy sign-in."
                ),
                (
                    "Spread every run",
                    "Every run goes to the least busy sign-in. Long chats cost more quota this way."
                ),
                (
                    "Fixed order",
                    "Uses the first sign-in until it is full, then the next."
                )
            ]
        );
        assert_eq!(chosen(&card), ["Keep conversations on their account"]);
        assert_eq!((card.locked, card.own.len()), (None, 0));
        assert_eq!(
            card.ways
                .iter()
                .map(|way| body(&way.change))
                .collect::<Vec<_>>(),
            ["sticky", "hybrid", "round_robin", "ordered"]
                .map(|way| json!({"kind": "strategy", "plan": null, "strategy": way}))
        );
    }

    #[test]
    fn none_is_chosen_where_the_plans_differ_or_all_have_their_own_way() {
        // Also a plan with one sign-in follows the general setting.
        let differ = card(|plan, row| {
            if plan == "xai" {
                row["strategy"]["value"] = json!("hybrid");
            }
        });
        assert!(chosen(&differ.unwrap()).is_empty());
        let all_own = card(|_, plan| own(plan, "sticky")).unwrap();
        assert!(chosen(&all_own).is_empty());
        assert_eq!(all_own.ways.len(), 4);
        assert_eq!(
            all_own.own,
            ["Anthropic", "OpenAI"].map(|plan| format!(
                "{plan} has its own way: Keep conversations on their account. Change it in \
                 Advanced."
            ))
        );
    }

    #[test]
    fn a_plan_with_its_own_way_is_named_and_doesnt_count() {
        let card = card(|plan, row| {
            if plan == "openai" || plan == "xai" {
                own(row, "ordered");
                row["strategy"]["options"] = json!(["ordered"]);
                row["strategy"]["locked"] = json!("set_for_all_computers");
            }
        })
        .unwrap();
        assert_eq!(chosen(&card), ["Keep conversations on their account"]);
        assert_eq!((card.ways.len(), card.locked), (4, None));
        // xAI has one sign-in, so its way does nothing.
        assert_eq!(
            card.own,
            ["OpenAI has its own way: Fixed order. Change it in Advanced."]
        );
    }

    #[test]
    fn the_ways_are_the_ones_every_plan_it_sets_can_use() {
        let options = |plan: &str| match plan {
            "anthropic" => json!(["sticky", "hybrid", "later"]),
            "openai" => json!(["later", "hybrid", "ordered", "sticky"]),
            _ => json!(["sticky", "round_robin", "hybrid", "ordered", "later"]),
        };
        let some = card(|plan, row| row["strategy"]["options"] = options(plan)).unwrap();
        let ways: Vec<_> = some.ways.iter().map(|way| way.strategy.clone()).collect();
        assert_eq!(ways, [Strategy::Sticky, Strategy::Hybrid]);
        // The same without any plan that follows the general setting.
        let all_own = card(|plan, row| {
            own(row, "ordered");
            row["strategy"]["options"] = options(plan);
        });
        assert_eq!(all_own.unwrap().ways.len(), 2);
    }

    #[test]
    fn the_card_is_locked_when_every_plan_it_sets_is() {
        let lock = |plan: &mut Value, why: &str| plan["strategy"]["locked"] = json!(why);
        let one_free = card(|plan, row| {
            if plan != "xai" {
                lock(row, "set_for_all_computers");
            }
        });
        assert_eq!(one_free.unwrap().locked, None);
        let all = card(|_, row| lock(row, "set_for_all_computers")).unwrap();
        assert_eq!(all.locked, Some("Set for all your computers."));
        let other_reasons = card(|plan, row| {
            lock(
                row,
                if plan == "xai" {
                    "no_choice"
                } else {
                    "set_for_all_computers"
                },
            );
        });
        assert_eq!(
            other_reasons.unwrap().locked,
            Some("This can’t be changed here.")
        );
        // A free plan with its own way isn't set by the card.
        let own_free = card(|plan, row| {
            if plan == "openai" {
                own(row, "ordered");
            } else {
                lock(row, "no_choice");
            }
        });
        assert_eq!(own_free.unwrap().locked, Some("Only one value works here."));
        // With no plan to set, all of them count.
        let all_own = |free: &str| {
            card(|plan, row| {
                own(row, "ordered");
                if plan != free {
                    lock(row, "no_choice");
                }
            })
            .unwrap()
            .locked
        };
        assert_eq!(all_own("anthropic"), None);
        assert_eq!(all_own(""), Some("Only one value works here."));
    }

    #[test]
    fn there_is_no_card_while_no_plan_has_two_sign_ins() {
        let one_each = card(|_, plan| {
            plan["accounts"].as_array_mut().unwrap().truncate(1);
        });
        assert_eq!(one_each, None);
    }

    /* When to use a paid key. */

    const RULES_PAGES: &str = fixture!("route-settings-page-v1.2/page.json");

    fn paid_case(name: &str, change: impl FnOnce(&mut Value)) -> Page {
        let recorded: Value = serde_json::from_str(RULES_PAGES).unwrap();
        let mut reply = recorded[name]["reply"]["result"].clone();
        change(&mut reply);
        crate::wire::routing_page::page_reply(reply.to_string().as_bytes()).unwrap()
    }

    fn paid_card(page: &Page) -> Option<PaidKeysCard> {
        PaidKeysCard::of(page)
    }

    #[test]
    fn paid_keys_card_has_the_two_tiles_and_their_changes() {
        // The key's switch stands in the recording and is off; having the
        // switch is what makes the card stand.
        let page = paid_case("built-in", |_| {});
        assert!(!page.plans[0].paid_automatic.as_ref().unwrap().value);
        let card = paid_card(&page).unwrap();
        assert_eq!(card.locked, None);
        assert_eq!(card.tiles.len(), 2);
        let first = &card.tiles[0];
        assert_eq!(first.value, PaidKey::AfterPlans);
        assert_eq!(first.title, "Only when no plan can");
        assert_eq!(
            first.about,
            "A key you pay by use takes a job only when none of your plans can do it."
        );
        assert!(first.chosen && !card.tiles[1].chosen);
        assert_eq!(
            body(&first.change),
            json!({"kind": "paid_keys", "value": "after_plans"})
        );
        let second = &card.tiles[1];
        assert_eq!(second.value, PaidKey::ByPrice);
        assert_eq!(second.title, "Whenever it’s cheaper");
        assert_eq!(
            second.about,
            "A key you pay by use takes a job when it costs less than your plans, even if a plan could do it."
        );
        assert_eq!(
            body(&second.change),
            json!({"kind": "paid_keys", "value": "by_price"})
        );

        let by_price = paid_case("paid-keys-by-price", |_| {});
        let card = paid_card(&by_price).unwrap();
        assert!(!card.tiles[0].chosen && card.tiles[1].chosen);
    }

    #[test]
    fn there_is_no_paid_keys_card_without_the_setting_or_a_plan_switch() {
        assert_eq!(paid_card(&page(SAVED)), None);
        let without = paid_case("built-in", |reply| {
            reply.as_object_mut().unwrap().remove("paid_keys");
        });
        assert_eq!(paid_card(&without), None);
        let null = paid_case("built-in", |reply| {
            reply["paid_keys"] = Value::Null;
        });
        assert_eq!(paid_card(&null), None);

        let no_switch = paid_case("built-in", |reply| {
            for plan in reply["plans"].as_array_mut().unwrap() {
                plan.as_object_mut().unwrap().remove("paid_automatic");
            }
        });
        assert_eq!(paid_card(&no_switch), None);

        // The switch on another plan than the first is enough.
        let second_only = paid_case("built-in", |reply| {
            let plans = reply["plans"].as_array_mut().unwrap();
            let switch = plans[0]["paid_automatic"].take();
            plans[0].as_object_mut().unwrap().remove("paid_automatic");
            plans[1]["paid_automatic"] = switch;
        });
        assert!(paid_card(&second_only).is_some());
    }

    #[test]
    fn paid_keys_card_offers_only_known_values_in_options() {
        let one = paid_case("built-in", |reply| {
            reply["paid_keys"]["options"] = json!(["by_price", "later_value"]);
        });
        let card = paid_card(&one).unwrap();
        assert_eq!(card.tiles.len(), 1);
        assert_eq!(card.tiles[0].value, PaidKey::ByPrice);
        assert!(!card.tiles[0].chosen);

        for options in [json!(["later_value"]), json!([]), Value::Null] {
            let none = paid_case("built-in", |reply| {
                reply["paid_keys"]["options"] = options;
            });
            assert_eq!(paid_card(&none), None, "{none:?}");
        }

        // A value this app doesn't know chooses neither tile.
        for options in [
            json!(["after_plans", "by_price"]),
            json!(["after_plans", "later_value"]),
        ] {
            let unknown = paid_case("built-in", |reply| {
                reply["paid_keys"]["value"] = json!("later_value");
                reply["paid_keys"]["options"] = options;
            });
            let card = paid_card(&unknown).unwrap();
            assert!(!card.tiles.is_empty());
            assert!(card.tiles.iter().all(|tile| !tile.chosen));
        }
    }

    #[test]
    fn a_locked_paid_keys_card_says_why() {
        for (why, said) in [
            ("set_for_all_computers", Some("Set for all your computers.")),
            ("no_choice", Some("Only one value works here.")),
            ("later_reason", Some(words::CANT_CHANGE)),
        ] {
            let page = paid_case("built-in", |reply| {
                reply["paid_keys"]["locked"] = json!(why);
            });
            assert_eq!(paid_card(&page).unwrap().locked, said, "{why}");
        }
    }
}
