//! A helper on this computer that reads one kind of data for abilities and
//! is at another version than Browser and Computer Use, as a choices read
//! answers it. The answer is made up in the shape Browser and Computer Use
//! gives it, since its recorded samples in `fixtures/ability-access-v8`
//! have none.

use alfonso_core::panes::persona_config::Check;
use alfonso_core::wire::ability_access;

use super::unavailable::{reads_of, row};
use super::*;

fn disk_readers(reader: ability_access::Reader) -> (Runtime<App>, String, Calls, Listing, String) {
    let other = if reader == ability_access::Reader::Mail {
        ability_access::Reader::Messages
    } else {
        ability_access::Reader::Mail
    };
    let (rt, id, calls, listing, choosing) = stand_in("list.none", "choices.ungranted", "grant");
    unavailable::relist(&listing, &[CALENDAR], |row| {
        row["ability"] = json!(reader.ability());
        row["title"] = json!(reader.name());
    });
    unavailable::relist(&listing, &["@cortexkit/ability-contacts"], |row| {
        row["ability"] = json!(other.ability());
        row["title"] = json!(other.name());
    });
    let mut granted: Value = serde_json::from_str(&choosing.borrow()).unwrap();
    granted["result"]["ability"] = json!(reader.ability());
    granted["result"]["title"] = json!(reader.name());
    let mut setup: Value = serde_json::from_str(ability_scenes::reply("setup_needed")).unwrap();
    setup["detail"]["token"] = json!(if reader == ability_access::Reader::Mail {
        "cap/mail.read@1"
    } else {
        "cap/messages.read@1"
    });
    *choosing.borrow_mut() = setup.to_string();
    (rt, id, calls, choosing, granted.to_string())
}

fn return_from_settings(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        let window = s.windows.id_of(tx.window_key());
        mail_access::returned(s, window);
    });
}

fn wait_for_choices(
    rt: &mut Runtime<App>,
    id: &str,
    ability: &str,
    ready: impl Fn(&ChoicesRead) -> bool,
) {
    wait_for(rt, "the reader’s answer", |rt| {
        rt.state.data.configurations.of(id).is_some_and(|held| {
            !source::choices_checking(held, ability)
                && held.choices.get(ability).is_some_and(&ready)
        })
    });
}

#[test]
fn disk_permission_restores_only_the_pressed_reader_once_as_an_unsaved_change() {
    use ability_access::Reader::{Mail, Messages};
    for (reader, other) in [(Mail, Messages), (Messages, Mail)] {
        let (mut rt, id, calls, choosing, granted) = disk_readers(reader);
        let ability = reader.ability();
        open_page(&mut rt);
        space(&mut rt, ability_key(ability, "check"));
        wait_for_choices(&mut rt, &id, ability, |reply| {
            matches!(reply, ChoicesRead::Refused(_))
        });
        assert_eq!(
            (row(&rt, ability).check, row(&rt, ability).changed),
            (Check::Off, false)
        );

        return_from_settings(&mut rt);
        wait_for_choices(&mut rt, &id, ability, |reply| {
            matches!(reply, ChoicesRead::Refused(_))
        });
        assert_eq!(reads_of(&calls, [ability]), [2]);
        assert_eq!(
            row(&rt, ability).check,
            Check::Off,
            "returning without permission is not enough"
        );

        *choosing.borrow_mut() = granted;
        return_from_settings(&mut rt);
        wait_for_choices(&mut rt, &id, ability, |reply| {
            matches!(reply, ChoicesRead::Read(_))
        });
        wait_for(&mut rt, "the unsaved switch", |rt| row(rt, ability).changed);
        assert_eq!(row(&rt, ability).check, Check::On);
        assert_eq!(row(&rt, other.ability()).check, Check::Off);
        assert_eq!(reads_of(&calls, [ability, other.ability()]), [3, 0]);

        space(&mut rt, ability_key(ability, "check"));
        return_from_settings(&mut rt);
        wait_for(&mut rt, "the switch turned back off by the person", |rt| {
            row(rt, ability).check == Check::Off
        });
        assert_eq!(
            reads_of(&calls, [ability]),
            [3],
            "no further check or restoration"
        );
        assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
        assert!(sent(&calls, Op::AbilityAccessRevoke).is_empty());
    }
}

#[test]
fn disk_permission_does_not_restore_after_an_edit_discard_or_leaving_abilities() {
    use ability_access::Reader::{Mail, Messages};
    for changed in ["edited", "discarded", "left"] {
        let (mut rt, id, calls, choosing, granted) = disk_readers(Mail);
        let ability = Mail.ability();
        open_page(&mut rt);
        space(&mut rt, ability_key(ability, "check"));
        wait_for_choices(&mut rt, &id, ability, |reply| {
            matches!(reply, ChoicesRead::Refused(_))
        });
        assert_eq!(row(&rt, ability).check, Check::Off);

        match changed {
            "edited" => {
                // Even an edit later turned back by a refusal is another press.
                space(&mut rt, ability_key(Messages.ability(), "check"));
                wait_for_choices(&mut rt, &id, Messages.ability(), |reply| {
                    matches!(reply, ChoicesRead::Refused(_))
                });
            }
            "discarded" => rt.update(discard),
            _ => {
                rt.update(|s, tx| pick_tab(s, Tab::Tools, tx));
                settle(&mut rt, 2);
                rt.update(|s, tx| pick_tab(s, Tab::Abilities, tx));
            }
        }
        *choosing.borrow_mut() = granted;
        // A read already in flight can arrive after the draft or page changes.
        rt.update(|s, _| source::check_choices(&mut s.data, &id, ability));
        wait_for_choices(&mut rt, &id, ability, |reply| {
            matches!(reply, ChoicesRead::Read(_))
        });
        settle(&mut rt, 2);
        assert_eq!(
            (row(&rt, ability).check, row(&rt, ability).changed),
            (Check::Off, false),
            "{changed}"
        );
        assert_eq!(reads_of(&calls, [ability]), [2]);
        assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    }
}

#[test]
fn waiting_controls_ability_choices() {
    use crate::test_support::waiting::observe;

    const REFUSED: &str = "Calendar stays off: there’s no calendar on this computer yet. Install GNOME Calendar or Evolution, add your account there, then try again.";

    for retry in [false, true] {
        let (mut rt, _, calls, _, choosing) = stand_in("list.none", "choices.ungranted", "grant");
        let key = ability_key(CALENDAR, "check");
        let offered = choosing.borrow().clone();
        if retry {
            *choosing.borrow_mut() = json!({
                "outcome": "ability_store_unavailable",
                "detail": {
                    "reason": "source_missing",
                    "token": "cap/calendar.read@1",
                    "remedy": "Install GNOME Calendar or Evolution, add your account there, then try again.",
                },
            })
            .to_string();
        }
        open_page(&mut rt);
        if retry {
            space(&mut rt, key.clone());
            wait_for(&mut rt, "why the choice could not be read", |rt| {
                text(rt, REFUSED)
            });
            *choosing.borrow_mut() = offered;
        }
        let prior = reads_of(&calls, [CALENDAR])[0];
        super::super::reveal(&mut rt, &key);
        rt.update(|s, tx| {
            s.data.agent_dialogs.held_choices = Some(Vec::new());
            crate::ui::focus(tx, &key);
        });
        settle(&mut rt, 3);
        let seen = observe(
            &mut rt,
            &key,
            |_| reads_of(&calls, [CALENDAR]) == [prior + 1],
            |rt| {
                if retry {
                    space(rt, key.clone());
                    assert_eq!(row(rt, CALENDAR).check, Check::Off);
                }
                rt.update(|s, _| {
                    for reply in s.data.agent_dialogs.held_choices.take().unwrap() {
                        reply(&mut s.data);
                    }
                })
            },
            |rt| {
                if retry {
                    row(rt, CALENDAR).check == Check::Off
                } else {
                    row(rt, CALENDAR).asks.is_some()
                }
            },
        );
        assert!(seen.while_waiting_at(&[key.as_str()]).is_empty());
        assert!(
            seen.keeps_usable_focus(),
            "the draft switch stays available"
        );
        assert_eq!(reads_of(&calls, [CALENDAR]), [prior + 1]);
        assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    }
}

/// Calendar, on as saved, has its choices refused by its reader: the row
/// names the reader and this computer, says to update Browser and Computer
/// Use here and that Calendar stays on, and shows nothing it reads.
#[test]
fn a_saved_grants_reader_of_another_version_is_named_here() {
    let (mut rt, id, calls, _, choosing) = stand_in("list.granted", "choices.granted", "revoke");
    *choosing.borrow_mut() = json!({
        "outcome": "ability_store_unavailable",
        "detail": {"reason": "helper_revision_mismatch", "token": "cap/calendar.read@1"},
    })
    .to_string();
    open_page(&mut rt);
    let words = |rt: &Runtime<App>| {
        let at = rt
            .state
            .data
            .this_computer
            .as_deref()
            .unwrap_or("this computer");
        format!(
            "Calendar stays on. The Calendar reader and Browser and Computer Use are different \
             versions on {at}. Update Browser and Computer Use on this computer."
        )
    };
    wait_for(&mut rt, "why Calendar reads nothing", |rt| {
        text(rt, &words(rt))
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [json!({"ability": CALENDAR, "agent_id": id, "ask": false})]
    );
    assert!(!text(&rt, READS_WORK));
    assert!(note(&rt).is_none(), "nothing to save");
}

/// A switch turned on whose choices are refused goes back to off: nothing is
/// left to save, and its row says why until the switch is pressed again, which
/// has the choices read again.
#[test]
fn a_switch_whose_choices_are_refused_goes_back_to_off_and_asks_again_when_pressed() {
    const WHY: &str = "Calendar stays off: there\u{2019}s no calendar on this computer yet. \
         Install GNOME Calendar or Evolution, add your account there, then try again.";
    let (mut rt, _, calls, _, choosing) = stand_in("list.none", "choices.ungranted", "grant");
    let offered = choosing.borrow().clone();
    *choosing.borrow_mut() = json!({
        "outcome": "ability_store_unavailable",
        "detail": {
            "reason": "source_missing",
            "token": "cap/calendar.read@1",
            "remedy": "Install GNOME Calendar or Evolution, add your account there, then try again.",
        },
    })
    .to_string();
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "why Calendar stays off", |rt| text(rt, WHY));
    settle(&mut rt, 10);
    let calendar = row(&rt, CALENDAR);
    assert_eq!((calendar.check, calendar.changed), (Check::Off, false));
    assert!(text(&rt, "0 of 3 on"));
    assert!(note(&rt).is_none(), "nothing to save");
    assert!(text(&rt, WHY), "it stays");
    assert_eq!(reads_of(&calls, [CALENDAR]), [1]);

    *choosing.borrow_mut() = offered;
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "what is still to be chosen", |rt| {
        row(rt, CALENDAR).asks.is_some()
    });
    assert_eq!(row(&rt, CALENDAR).check, Check::On);
    assert!(!text(&rt, WHY));
    assert_eq!(reads_of(&calls, [CALENDAR]), [2], "asked again, once");
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
}
