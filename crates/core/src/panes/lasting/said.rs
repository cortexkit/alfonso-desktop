//! What stands on a card or in a review for the permissions that one press
//! signs: the sentences the library makes from the signed bytes, those of
//! Fonsos that may do the same in one sentence, and beside them the computers
//! and how long it lasts.

use std::collections::BTreeSet;

use chrono::TimeZone;

use super::{Computers, Said, Sentence, Who};
use crate::permission_sign::permission::{Known, Permission};
use crate::permission_sign::prepare::Computer;
use crate::phrases::and_list;

/// One sentence, while others may still join it.
struct Joint {
    /// The Fonsos it is about, by id and name, and what follows the names.
    fonsos: Option<(Vec<(String, String)>, String)>,
    words: String,
    package: Option<String>,
}

struct Group {
    computers: Vec<Computer>,
    lasts: String,
    joints: Vec<Joint>,
    replaces: BTreeSet<String>,
    also: Vec<String>,
}

/// `permissions` in words, a group for each set of computers and each length.
/// `asked` is the computer whose card or review it is, for the computers it
/// has no name for. None when one of them can't be said.
pub fn said<'a>(
    permissions: impl IntoIterator<Item = &'a Permission>,
    known: &Known<'_>,
    zone: &impl TimeZone,
    asked: &str,
) -> Option<Vec<Said>> {
    let mut groups: Vec<Group> = Vec::new();
    for permission in permissions {
        let words = permission.words(known, zone)?;
        let same = |group: &Group| group.computers == words.computers && group.lasts == words.lasts;
        let at = groups.iter().position(same).unwrap_or_else(|| {
            groups.push(Group {
                computers: words.computers.clone(),
                lasts: words.lasts.clone(),
                joints: Vec::new(),
                replaces: BTreeSet::new(),
                also: Vec::new(),
            });
            groups.len() - 1
        });
        let group = &mut groups[at];
        group.replaces.extend(words.replaces);
        for line in words.also {
            if !group.also.contains(&line) {
                group.also.push(line);
            }
        }
        for sentence in words.sentences {
            let Some((id, name, rest)) = sentence.fonso else {
                group.joints.push(Joint {
                    fonsos: None,
                    words: sentence.words,
                    package: sentence.package,
                });
                continue;
            };
            let joins = group.joints.iter_mut().find_map(|joint| {
                let (fonsos, own) = joint.fonsos.as_mut()?;
                (*own == rest && joint.package == sentence.package).then_some(fonsos)
            });
            match joins {
                Some(fonsos) if fonsos.iter().any(|(held, _)| *held == id) => {}
                Some(fonsos) => fonsos.push((id, name)),
                None => group.joints.push(Joint {
                    fonsos: Some((vec![(id, name)], rest)),
                    words: sentence.words,
                    package: sentence.package,
                }),
            }
        }
    }
    Some(groups.into_iter().map(|group| group.said(asked)).collect())
}

impl Group {
    fn said(self, asked: &str) -> Said {
        let sentences = self
            .joints
            .into_iter()
            .map(|joint| match joint.fonsos {
                Some((fonsos, rest)) => {
                    let (ids, names): (Vec<_>, Vec<_>) = fonsos.into_iter().unzip();
                    Sentence {
                        words: format!("{}{rest}", and_list(&names)),
                        who: Some(Who::Fonsos(ids)),
                        service: joint.package,
                    }
                }
                None => Sentence {
                    words: joint.words,
                    who: None,
                    service: joint.package,
                },
            })
            .collect();
        let count = self.computers.len();
        let named = self.computers.into_iter().filter(|one| one.named);
        let names: Vec<String> = named.map(|one| one.label).collect();
        Said {
            sentences,
            computers: Computers {
                unknown: count - names.len(),
                names,
                asked: asked.to_owned(),
            },
            lasts: self.lasts,
            replaces: self.replaces.len(),
            also: self.also,
        }
    }
}
