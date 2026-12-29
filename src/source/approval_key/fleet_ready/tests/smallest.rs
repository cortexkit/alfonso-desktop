//! A fleet card in the smallest window the app opens, 980 by 640, with what
//! it says of this desktop's readiness on a paired computer: Allow, the
//! Set up approvals step, the line for a card filed before the key counted
//! there, and Connected Devices' words for a key that was lost. Each is
//! reached through Test VM's own answer to a status read, on a computer
//! named as the card's own computer is, and with long names for the
//! computers, the Fonso and its worker's task. The card this computer's own list holds stands beside
//! them with the same name. Every word can be read whole, none is drawn over
//! another, and the keyboard reaches each answer.
//!
//! Run with `ALFONSO_FLEET_READY_PICTURES` naming a folder: each window is
//! written there as `<name>.png`, for looking at, never as a baseline.

use rune::ElementInfo;
use rune::render::write_png;

use super::*;
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::settle;

const SMALLEST: (f32, f32) = (980., 640.);
/// The name the served cards give their computer.
const STUDY: &str = "Study computer";
const LONG_THERE: &str = "The long-named paired workstation in the east wing of the orchard house";
const LONG_HERE: &str = "The long-named laptop on the bench in the west wing of the orchard house";
const LONG_SERVED: &str = "The long-named studio computer in the north wing of the orchard house";
const LONG_FONSO: &str = "Cedarwood-and-Juniper-Archive-Assistant";
/// The card's scrolled body, its pinned foot and its head.
const BODY: &str = "approval-card-scroll";
const FOOT: &str = "approval-foot";
const HEAD: &str = "approval-head";

/// What Test VM answers about this desktop's key.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ready {
    Allow,
    SetUp,
    Early,
    Lost,
}

const EVERY: [Ready; 4] = [Ready::Allow, Ready::SetUp, Ready::Early, Ready::Lost];

impl Ready {
    fn reply(self, key: &str) -> Vec<u8> {
        match self {
            Self::Allow => registered(key, |_| {}),
            Self::SetUp => none_for(TEST_DEVICE_FINGERPRINT),
            Self::Early => registered(key, |reply| reply["fleet_since_ms"] = json!(FILED + 1)),
            Self::Lost => lost(key),
        }
    }

    /// The line the card's foot says for it, where one stands.
    fn line(self, there: &str, here: &str) -> Option<String> {
        match self {
            Self::Allow => None,
            Self::SetUp => Some(format!(
                "This computer isn\u{2019}t set up to approve on {there}."
            )),
            Self::Early => Some(words::filed_before_ready(there)),
            // Its command is drawn as code, without the marks around it.
            Self::Lost => Some(words::not_allowed(there, here).replace('`', "")),
        }
    }

    /// The answers the card offers, each by its option's key with the words
    /// its spoken label starts with.
    fn answers(self) -> Vec<(&'static str, &'static str)> {
        let decline = ("option-2", "Decline, 2");
        match self {
            Self::Allow => vec![("option-1", "Allow, 1"), decline],
            Self::SetUp => vec![("option-1", "Set up approvals, 1"), decline],
            Self::Early | Self::Lost => vec![decline],
        }
    }
}

/// The recorded card a worker's request made, with long names for its
/// computer and its Fonso and a long title for the worker.
fn long_card() -> Value {
    served(
        include_str!(
            "../../../../../fixtures/secret-use-fleet-statements-v1.9/vault-worker-get.json"
        ),
        CARD,
        |record| {
            record["secretUse"]["computer"]["name"] = json!(LONG_SERVED);
            record["subject"]["label"] = json!(LONG_FONSO);
            record["subject"]["workerTitle"] = json!(
                "Review the release notes for every package in the orchard and garden directories"
            );
        },
    )
}

/// Test VM, called `there`, serving `card`, made for the Fonso called
/// `fonso`, to this computer, called `here`, with the card open in the
/// smallest window once `ready` is answered.
fn shown(
    ready: Ready,
    card: Value,
    (there, here, fonso): (&'static str, &'static str, &'static str),
) -> Filed {
    let named = Named {
        size: SMALLEST,
        there,
        here,
        fonso: Some(fonso),
    };
    let (mut f, ()) = Filed::start_as(named, vec![card], |key, vm| {
        vm.reply(STATUS, ready.reply(key));
    });
    shown_and_answered(&mut f);
    settle(&mut f.rt, 3);
    f
}

fn live(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .collect()
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    live(rt)
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not drawn"))
}

/// The dialog's texts, body, foot and head: what the person reads.
fn texts(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let within: Vec<String> = [BODY, FOOT, HEAD]
        .into_iter()
        .map(|key| format!("{}/", keyed(rt, key).path))
        .collect();
    live(rt)
        .into_iter()
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
                && within.iter().any(|path| element.path.starts_with(path))
        })
        .collect()
}

/// Whether the whole of `element` is in sight.
fn whole(element: &ElementInfo) -> bool {
    element.visible[2] >= element.rect[2] - 0.5 && element.visible[3] >= element.rect[3] - 0.5
}

/// Whether the parts of `one` and `other` in sight cover each other.
fn covers(one: &ElementInfo, other: &ElementInfo) -> bool {
    let [ax, ay, aw, ah] = one.visible;
    let [bx, by, bw, bh] = other.visible;
    let wide = (ax + aw).min(bx + bw) - ax.max(bx);
    let high = (ay + ah).min(by + bh) - ay.max(by);
    wide > 0.5 && high > 0.5
}

/// What is wrong with the open card's words: any cut or drawn over
/// another, and any never whole in sight wherever the body is scrolled.
fn faults(rt: &mut Runtime<App>) -> Vec<String> {
    let mut faults = Vec::new();
    let mut unseen: Vec<(String, String)> = texts(rt)
        .into_iter()
        .map(|text| (text.path.clone(), text.text.unwrap_or_default()))
        .collect();
    assert!(!unseen.is_empty(), "the card has no words");
    let head = format!("{}/", keyed(rt, HEAD).path);
    for step in 0..40 {
        let to = step as f32 * 40.;
        rt.update(move |_, tx| tx.scroll_to_y(BODY, to));
        settle(rt, 3);
        let now = texts(rt);
        for (at, one) in now.iter().enumerate() {
            let words = one.text.as_deref().unwrap_or_default();
            // The head's one line may shorten a long computer name: the
            // Computer row below gives it whole.
            let shortened = one.role == "heading" && one.path.starts_with(&head);
            if (one.text_cut && !shortened)
                || one.visible[0] < 0.
                || one.visible[0] + one.visible[2] > SMALLEST.0
            {
                faults.push(format!("{words:?} is cut"));
            }
            for other in &now[at + 1..] {
                if covers(one, other) {
                    faults.push(format!("{words:?} is drawn over {:?}", other.text));
                }
            }
        }
        unseen.retain(|(path, _)| !now.iter().any(|text| text.path == *path && whole(text)));
    }
    faults.extend(
        unseen
            .into_iter()
            .map(|(_, words)| format!("{words:?} is never whole in sight")),
    );
    faults.sort();
    faults.dedup();
    faults
}

/// What is wrong with the card's answers: a wrong spoken label, one more or
/// fewer than `offered`, or one Tab never reaches whole and in sight.
fn answer_faults(rt: &mut Runtime<App>, offered: &[(&str, &str)]) -> Vec<String> {
    let mut faults = Vec::new();
    for key in ["option-1", "option-2"] {
        let drawn = live(rt)
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key));
        let wanted = offered.iter().find(|(offered, _)| *offered == key);
        match (drawn, wanted) {
            (None, None) => {}
            (Some(row), Some((_, spoken))) => {
                let label = row.label.clone().unwrap_or_default();
                if row.role != "button" || !row.focusable || !label.starts_with(spoken) {
                    faults.push(format!("{key} is a {} saying {label:?}", row.role));
                }
            }
            (drawn, wanted) => faults.push(format!(
                "{key} drawn: {}, offered: {}",
                drawn.is_some(),
                wanted.is_some()
            )),
        }
    }
    let mut waiting: Vec<&str> = offered.iter().map(|(key, _)| *key).collect();
    for _ in 0..24 {
        if waiting.is_empty() {
            break;
        }
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        settle(rt, 3);
        waiting.retain(|key| {
            !live(rt).iter().any(|element| {
                element.focused && element.key.as_deref() == Some(key) && whole(element)
            })
        });
    }
    if !waiting.is_empty() {
        faults.push(format!("Tab never reaches {waiting:?}"));
    }
    faults
}

/// Whether the fact row `name` reads `value`, in that order on one row.
fn fact(rt: &Runtime<App>, name: &str, value: &str) -> bool {
    let all = texts(rt);
    all.iter()
        .filter(|text| text.text.as_deref() == Some(name))
        .any(|title| {
            all.iter().any(|text| {
                text.text.as_deref() == Some(value)
                    && text.rect[0] > title.rect[0]
                    && text.rect[1] < title.rect[1] + title.rect[3]
                    && title.rect[1] < text.rect[1] + text.rect[3]
            })
        })
}

/// Writes the window to `<name>.png` in the pictures folder, if this run
/// draws pictures. The first capture takes what the window's text needs;
/// the second, after a frame with nothing new, is the one kept.
fn shoot(rt: &mut Runtime<App>, name: &str) {
    let Some(folder) = std::env::var_os("ALFONSO_FLEET_READY_PICTURES") else {
        return;
    };
    let (width, height) = (SMALLEST.0 as u32, SMALLEST.1 as u32);
    let mut pictures = Pictures::sized(width, height);
    pictures.capture(rt);
    rt.frame(0.);
    let pixels = pictures.capture(rt);
    std::fs::create_dir_all(&folder).unwrap();
    let path = std::path::Path::new(&folder).join(format!("{name}.png"));
    write_png(&path, width, height, &pixels).expect("the picture");
}

/// On a paired computer, in every state of this desktop's readiness there:
/// the facts name the paired computer, as this one knows it, and then the
/// computer the card names, though both are called Study computer, which the
/// start of its id tells from this one; the line
/// for the state is said whole, and each answer is offered, spoken and
/// reached. The same with long names.
#[test]
fn every_readiness_is_whole_and_in_reach_with_identical_and_long_names() {
    let _on = allow_for_tests();
    let mut wrong = Vec::new();
    for ready in EVERY {
        for (names, there, here, served, fonso) in [
            ("identical", STUDY, STUDY, STUDY, "Cedar"),
            ("long", LONG_THERE, LONG_HERE, LONG_SERVED, LONG_FONSO),
        ] {
            let card = if names == "long" {
                long_card()
            } else {
                v4(CARD)
            };
            let mut f = shown(ready, card, (there, here, fonso));
            shoot(
                &mut f.rt,
                &format!("paired-{names}-{ready:?}").to_lowercase(),
            );
            // Two computers with one name are told apart by the start of the
            // paired one's id.
            let there = if names == "identical" {
                format!("{there} · {}", &F[..8])
            } else {
                there.to_owned()
            };
            let there = there.as_str();
            let mut found = Vec::new();
            for (name, value) in [("Computer", there), ("Issued by", served)] {
                if !fact(&f.rt, name, value) {
                    found.push(format!("{name} isn't {value:?}"));
                }
            }
            if !texts(&f.rt).iter().any(|text| {
                text.text
                    .as_deref()
                    .is_some_and(|text| text.contains(fonso))
            }) {
                found.push(format!("{fonso} isn't named"));
            }
            let status = live(&f.rt)
                .into_iter()
                .find(|element| element.key.as_deref() == Some("approval-status"));
            let said = status.as_ref().and_then(|status| status.text.clone());
            // A card that can never be allowed here says so in its box.
            if ready == Ready::Early {
                let line = words::filed_before_ready(there);
                if said.is_some()
                    || !texts(&f.rt).iter().any(|text| {
                        text.text
                            .as_deref()
                            .is_some_and(|text| text.contains(&line))
                    })
                {
                    found.push(format!("its box doesn't say why; the foot says {said:?}"));
                }
            } else if said != ready.line(there, here) {
                found.push(format!("the foot says {said:?}"));
            }
            if status.is_some_and(|status| status.role != "status") {
                found.push("the foot's line isn't a status".into());
            }
            found.extend(faults(&mut f.rt));
            found.extend(answer_faults(&mut f.rt, &ready.answers()));
            wrong.extend(
                found
                    .into_iter()
                    .map(|fault| format!("{ready:?}, {names} names: {fault}")),
            );
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same card on this computer's own list, beside the paired one: its
/// Computer row says This computer where the paired card names the paired
/// one, and nothing is said of readiness.
#[test]
fn this_computers_own_card_says_this_computer_beside_the_same_name() {
    let mut rt = crate::screen_tests::buttons::scene("fleet-local-study", SMALLEST);
    shoot(&mut rt, "local-identical");
    assert!(fact(&rt, "Computer", "This computer"));
    assert!(fact(&rt, "Issued by", STUDY));
    assert!(!drawn(&rt, "set up to approve on"));
    let mut found = faults(&mut rt);
    found.extend(answer_faults(&mut rt, &[("option-2", "Decline, 2")]));
    assert!(found.is_empty(), "{}", found.join("\n"));
}
