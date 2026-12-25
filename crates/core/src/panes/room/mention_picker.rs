//! The name list shared by room, chat and ask message boxes.

use std::ops::Range;

use crate::model::{Agent, Model};
use crate::panes::{alfonso, rail};

use super::mentions::{EVERYONE, Query, query_at};

/// What a screen reader calls the list of names.
pub const LABEL: &str = "Fonsos to mention";

/// The keys and their descriptions below the list.
pub const HINTS: [(&str, &str); 3] = [
    ("↑↓", "choose"),
    ("Enter", "mention"),
    ("Esc", "keep typing"),
];

/// The one key below a list that has no name to offer.
pub const NO_NAME_HINTS: [(&str, &str); 1] = [HINTS[2]];

/// One name the list offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The name after the `@`: an agent's name, or [`EVERYONE`].
    pub handle: String,
    /// The agent's id for its creature and state line, if the handle names an agent.
    pub agent: Option<String>,
    /// Not a member of the room the post goes to, so the post won't wake
    /// them. Offered all the same, as the words may be about them.
    pub outside: bool,
}

impl Offer {
    /// The text a mention of this name adds to a draft.
    pub fn text(&self) -> String {
        format!("@{}", self.handle)
    }

    /// What the list says below this name.
    pub fn detail(&self, model: &Model) -> String {
        if self.outside {
            "Not woken by this post".to_string()
        } else if self.handle == EVERYONE {
            "Everyone in this room".to_string()
        } else {
            self.agent
                .as_deref()
                .and_then(|id| model.agent(id))
                .and_then(|agent| alfonso::state_words(agent, model.now, false))
                .unwrap_or_default()
        }
    }

    /// What a screen reader calls the name and its detail.
    pub fn label(&self, detail: &str) -> String {
        if detail.is_empty() {
            self.handle.clone()
        } else {
            format!("{}, {detail}", self.handle)
        }
    }
}

/// Where the box writes to, which decides whom the list offers.
pub enum Place<'a> {
    /// A chat or an ask: every Alfonso.
    Fleet,
    /// A room, with its members' names and, when Prefrontal says, their agent
    /// ids: the members, then everyone, then every other Alfonso.
    Room(&'a [(String, Option<String>)]),
}

/// One line in the names list, in reading order.
pub enum Row<'a> {
    /// The words above a group of names.
    Caption(&'static str),
    /// A name and its position among the names (not counting captions).
    Name(usize, &'a Offer),
}

/// The mention being typed in one box and the names offered for it.
pub struct Mention {
    /// The part of the draft being completed.
    pub query: Query,
    /// The names in the order they appear.
    pub offered: Vec<Offer>,
    /// The name Enter picks.
    pub at: usize,
    room: bool,
}

impl Mention {
    /// The mention at the caret, keeping the name `before` had reached while
    /// it is still offered. A mention already picked is not one being typed.
    ///
    /// A mention no name matches is still a mention being typed, with nothing
    /// offered: the list stays open to say so ([`Self::no_name`]). If it
    /// closed, the Enter meant to pick a mistyped name would send the message.
    pub fn find(
        before: Option<&Self>,
        text: &str,
        caret: usize,
        picked: impl IntoIterator<Item = Range<usize>>,
        place: Place<'_>,
        model: &Model,
    ) -> Option<Self> {
        let query = query_at(caret, text)?;
        if picked.into_iter().any(|span| overlaps(&span, &query.range)) {
            return None;
        }
        let room = matches!(place, Place::Room(_));
        let offered = offers(&query.prefix, place, model);
        let kept = before
            .and_then(|m| m.offered.get(m.at))
            .and_then(|reached| offered.iter().position(|o| o.handle == reached.handle));
        Some(Self {
            query,
            offered,
            at: kept.unwrap_or(0),
            room,
        })
    }

    /// Moves the highlight by `by`, wrapping around the offered names.
    pub fn step(&mut self, by: isize) {
        if self.offered.is_empty() {
            return;
        }
        let count = self.offered.len() as isize;
        self.at = (self.at as isize + by).rem_euclid(count) as usize;
    }

    /// What the list says in place of names when none starts with what was
    /// typed after the `@`.
    pub fn no_name(&self) -> Option<String> {
        self.offered.is_empty().then(|| {
            if self.query.prefix.is_empty() {
                "No one to mention here.".to_owned()
            } else {
                format!("No name starts with \u{201c}{}\u{201d}.", self.query.prefix)
            }
        })
    }

    /// The keys shown below the list.
    pub fn hints(&self) -> &'static [(&'static str, &'static str)] {
        if self.offered.is_empty() {
            &NO_NAME_HINTS
        } else {
            &HINTS
        }
    }

    /// Each non-empty group starts with a caption. Name positions don't count captions.
    pub fn rows(&self) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        if self.offered.first().is_some_and(|offer| !offer.outside) {
            rows.push(Row::Caption(if self.room {
                "IN THIS ROOM"
            } else {
                "FONSOS"
            }));
        }
        let mut outside_shown = false;
        for (index, offer) in self.offered.iter().enumerate() {
            if offer.outside && !outside_shown {
                outside_shown = true;
                rows.push(Row::Caption("NOT IN THIS ROOM"));
            }
            rows.push(Row::Name(index, offer));
        }
        rows
    }

    /// The name to put where the query stood, using the highlighted name
    /// unless `index` names a row pressed directly.
    pub fn pick(&self, index: Option<usize>, text: &str) -> Option<Pick<'_>> {
        let offer = self.offered.get(index.unwrap_or(self.at))?;
        let range = self.query.range.clone();
        let space_follows = text.get(range.end..)?.starts_with(' ');
        Some(Pick {
            offer,
            range,
            space_follows,
        })
    }

    /// Splits a name where the typed part ends, counting letters, not bytes.
    pub fn highlight(&self, offer: &Offer) -> (String, String) {
        split_chars(&offer.handle, self.query.prefix.chars().count())
    }
}

/// The change to make when completing a mention.
pub struct Pick<'a> {
    /// The name to put into the message box.
    pub offer: &'a Offer,
    /// The query to replace, by bytes in the draft.
    pub range: Range<usize>,
    /// A space already follows the query, so the caret skips over it.
    pub space_follows: bool,
}

impl Pick<'_> {
    fn name_range(&self) -> Range<usize> {
        self.range.start..self.range.start + 1 + self.offer.handle.len()
    }

    /// Where the caret goes, after the name and its space.
    pub fn caret(&self) -> usize {
        self.name_range().end + 1
    }
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The names whose start matches `prefix`, ignoring case, in the order of
/// `place`. A chat offers everyone in the default rail order, regardless
/// of how the current window sorts or filters its own rail.
pub fn offers(prefix: &str, place: Place<'_>, model: &Model) -> Vec<Offer> {
    let wanted = prefix.to_lowercase();
    let starts = |name: &str| !name.is_empty() && name.to_lowercase().starts_with(&wanted);
    match place {
        Place::Fleet => rail::order(model, &rail::RailList::default())
            .iter()
            .filter(|agent| starts(&agent.name))
            .map(|agent| Offer {
                handle: agent.name.clone(),
                agent: Some(agent.id.clone()),
                outside: false,
            })
            .collect(),
        Place::Room(members) => {
            let fleet = rail::order(model, &rail::RailList::default());
            let mut sorted: Vec<&(String, Option<String>)> = members
                .iter()
                .filter(|(name, _)| starts(name) && !name.eq_ignore_ascii_case(EVERYONE))
                .collect();
            sorted.sort_by_key(|(name, _)| name.to_lowercase());
            sorted.dedup_by_key(|(name, _)| name.to_lowercase());
            let mut offered: Vec<Offer> = sorted
                .iter()
                .map(|(name, agent)| Offer {
                    handle: name.clone(),
                    // A member whose agent Prefrontal didn't name may still be
                    // one by name, which finds its creature.
                    agent: agent.clone().or_else(|| {
                        fleet
                            .iter()
                            .find(|a| a.name.eq_ignore_ascii_case(name))
                            .map(|a| a.id.clone())
                    }),
                    outside: false,
                })
                .collect();
            if EVERYONE.starts_with(&wanted) {
                offered.push(Offer {
                    handle: EVERYONE.into(),
                    agent: None,
                    outside: false,
                });
            }
            offered.extend(
                fleet
                    .iter()
                    .filter(|agent| {
                        starts(&agent.name)
                            && !members.iter().any(|(name, id)| {
                                id.as_deref() == Some(agent.id.as_str())
                                    || name.eq_ignore_ascii_case(&agent.name)
                            })
                    })
                    .map(|agent| Offer {
                        handle: agent.name.clone(),
                        agent: Some(agent.id.clone()),
                        outside: true,
                    }),
            );
            offered
        }
    }
}

/// The names in saved text that come back as picks in a draft, and where
/// they stand. Saved names match an Alfonso's registry name exactly.
pub fn saved_picks<'a>(
    text: &'a str,
    everyone: bool,
    agents: &'a [Agent],
) -> impl Iterator<Item = (Range<usize>, Offer)> + 'a {
    let mut at = 0;
    std::iter::from_fn(move || {
        while let Some(found) = text[at..].find('@') {
            let start = at + found;
            at = start + 1;
            let end = text[at..]
                .char_indices()
                .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '-'))
                .map_or(text.len(), |(i, _)| at + i);
            // Only a mention that starts a word, as when it was typed.
            if query_at(end, text).is_none_or(|q| q.range.start != start) {
                continue;
            }
            let name = &text[at..end];
            at = end;
            let offer = if everyone && name.eq_ignore_ascii_case(EVERYONE) {
                Some(Offer {
                    handle: name.to_string(),
                    agent: None,
                    outside: false,
                })
            } else {
                agents
                    .iter()
                    .find(|agent| agent.name == name)
                    .map(|agent| Offer {
                        handle: agent.name.clone(),
                        agent: Some(agent.id.clone()),
                        outside: false,
                    })
            };
            if let Some(offer) = offer {
                return Some((start..end, offer));
            }
        }
        None
    })
}

/// The first `count` characters of `text`, and the rest.
fn split_chars(text: &str, count: usize) -> (String, String) {
    let at = text
        .char_indices()
        .nth(count)
        .map_or(text.len(), |(i, _)| i);
    (text[..at].to_string(), text[at..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_only_mentions_have_no_empty_caption() {
        let model = Model::sample(0);
        let name = &model.agents[0].name;
        let text = format!("@{name}");
        let mut mention =
            Mention::find(None, &text, text.len(), [], Place::Room(&[]), &model).unwrap();

        assert!(matches!(
            mention.rows().first(),
            Some(Row::Caption("NOT IN THIS ROOM"))
        ));
        assert!(matches!(
            mention.rows().get(1),
            Some(Row::Name(0, offer)) if offer.outside && offer.handle == *name
        ));
        mention.step(1);
        assert!(mention.pick(None, &text).unwrap().offer.outside);
        mention.step(-1);
        assert_eq!(mention.pick(None, &text).unwrap().offer.handle, *name);

        let inside = Mention::find(
            None,
            "@Guest",
            6,
            [],
            Place::Room(&[("Guest".into(), None)]),
            &model,
        )
        .unwrap();
        assert!(matches!(
            inside.rows().as_slice(),
            [Row::Caption("IN THIS ROOM"), Row::Name(0, _)]
        ));
    }

    #[test]
    fn a_mention_no_name_matches_stays_open_and_offers_nothing() {
        let model = Model::sample(0);
        let text = "Ask @zzqx";
        let mut mention = Mention::find(None, text, text.len(), [], Place::Fleet, &model).unwrap();
        assert!(mention.offered.is_empty());
        assert!(mention.rows().is_empty());
        assert_eq!(
            mention.no_name().as_deref(),
            Some("No name starts with \u{201c}zzqx\u{201d}.")
        );
        assert_eq!(mention.hints(), [("Esc", "keep typing")]);
        // Nothing to step through or pick.
        mention.step(1);
        mention.step(-1);
        assert!(mention.pick(None, text).is_none());
        // Once the mention ends, so does the list.
        let text = "Ask @zzqx now";
        assert!(Mention::find(None, text, text.len(), [], Place::Fleet, &model).is_none());
        // A name that matches is offered as before.
        let name = &model.agents[0].name;
        let text = format!("@{name}");
        let found = Mention::find(None, &text, text.len(), [], Place::Fleet, &model).unwrap();
        assert!(found.no_name().is_none());
        assert_eq!(found.hints().len(), 3);
    }

    #[test]
    fn room_guests_follow_members_in_the_same_global_order_as_chat() {
        let model = Model::sample(0);
        let everyone = offers("", Place::Fleet, &model);
        let member = &everyone[1];
        let members = [(member.handle.clone(), member.agent.clone())];
        let room = offers("", Place::Room(&members), &model);
        assert_eq!(room[0].agent, member.agent);
        assert_eq!(room[1].handle, EVERYONE);
        let guests: Vec<_> = room
            .iter()
            .filter(|o| o.outside)
            .map(|o| &o.agent)
            .collect();
        let rest: Vec<_> = everyone
            .iter()
            .filter(|o| o.agent != member.agent)
            .map(|o| &o.agent)
            .collect();
        assert!(!rest.is_empty());
        assert_eq!(guests, rest);
    }

    #[test]
    fn only_everyone_has_the_everyone_detail_and_an_outside_member_has_none() {
        let model = Model::sample(0);
        let alfonso = model
            .agents
            .iter()
            .find_map(|agent| {
                alfonso::state_words(agent, model.now, false).map(|words| (agent, words))
            })
            .unwrap();
        let members = [
            ("Guest".into(), None),
            (alfonso.0.name.clone(), Some(alfonso.0.id.clone())),
        ];
        let offered = offers("", Place::Room(&members), &model);
        let get = |name| offered.iter().find(|offer| offer.handle == name).unwrap();
        assert_eq!(get(EVERYONE).detail(&model), "Everyone in this room");
        let guest = get("Guest");
        let detail = guest.detail(&model);
        assert!(
            detail.is_empty(),
            "an invited session has a second line: {detail}"
        );
        assert_eq!(guest.label(&detail), "Guest");
        assert_eq!(get(alfonso.0.name.as_str()).detail(&model), alfonso.1);
    }

    #[test]
    fn the_typed_part_of_a_name_splits_by_characters() {
        assert_eq!(split_chars("Theodore", 2), ("Th".into(), "eodore".into()));
        assert_eq!(split_chars("Alma", 0), ("".into(), "Alma".into()));
        assert_eq!(split_chars("Alma", 9), ("Alma".into(), "".into()));
    }
}
