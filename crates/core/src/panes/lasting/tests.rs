use super::*;

fn computers(unknown: usize) -> Computers {
    Computers {
        names: vec!["studio".into(), "laptop".into()],
        unknown,
        asked: "studio".into(),
    }
}

fn sentence(words: String) -> Sentence {
    Sentence {
        words,
        who: Some(Who::Fonsos(vec!["cedar".into()])),
        service: None,
    }
}

fn words(said: &Said) -> Vec<String> {
    let lines = said.lines();
    lines.iter().map(|line| line.words().to_owned()).collect()
}

fn gmail(who: &str) -> Said {
    Said {
        sentences: vec![sentence(format!("{who} may use Gmail"))],
        computers: computers(0),
        ..Said::default()
    }
}

fn picked(ids: &[&str]) -> Selections {
    [
        (
            "gmail".to_owned(),
            ids.iter().map(|id| (*id).into()).collect(),
        ),
        ("folders".to_owned(), vec!["notes".to_owned()]),
    ]
    .into()
}

#[test]
fn computers_are_named_or_counted_and_never_called_all() {
    assert_eq!(computers(0).words(), "studio and laptop");
    assert_eq!(
        computers(1).words(),
        "studio, laptop and 1 computer that studio doesn\u{2019}t know"
    );
    assert_eq!(
        computers(2).words(),
        "studio, laptop and 2 computers that studio doesn\u{2019}t know"
    );
    let alone = Computers {
        names: vec!["studio".into()],
        ..computers(0)
    };
    assert_eq!(alone.words(), "studio");
}

#[test]
fn one_sentence_shares_its_line_with_the_computers_and_several_dont() {
    assert_eq!(
        words(&gmail("Cedar")),
        ["Cedar may use Gmail \u{b7} on studio and laptop"]
    );
    let mut two = gmail("Cedar");
    two.sentences.push(sentence("Cedar may use Notion".into()));
    assert_eq!(
        words(&two),
        [
            "Cedar may use Gmail",
            "Cedar may use Notion",
            "On studio and laptop"
        ]
    );
}

#[test]
fn an_answer_says_its_reason_in_place_of_its_sentence_and_shows_no_check_then() {
    let mut answer = Answer {
        said: gmail("Cedar"),
        checks: true,
        press_enough_after: true,
        blocked: None,
    };
    assert!(answer.shows_check());
    assert_eq!(
        answer.under().lines,
        [
            "Cedar may use Gmail \u{b7} on studio and laptop. From then on, a press is enough for \
          everyday permissions."
        ]
    );
    // An answer without a sentence of its own, whose card says under its lists
    // what is given.
    let ticks = Answer {
        said: Said::default(),
        ..answer.clone()
    };
    assert_eq!(ticks.under().lines, [PRESS_ENOUGH]);
    answer.blocked = Some(Blocked::NotSetUp {
        once_sets_up: false,
    });
    assert!(!answer.shows_check());
    assert_eq!(
        answer.under(),
        Under {
            lines: vec!["Approvals aren\u{2019}t set up on this computer yet.".into()],
            reason: true,
        }
    );
}

#[test]
fn the_ticks_keep_their_last_words_dimmed_until_those_for_the_new_ticks_are_there() {
    let mut signs = Signs::new(["gmail".to_owned()]);
    assert_eq!(signs.choose("one", &picked(&[])), None);
    assert!(signs.block().is_none() && !signs.waits() && !signs.signs());

    let first = signs.choose("one", &picked(&["cedar"])).unwrap();
    assert_eq!(signs.block(), Some(Block::Preparing));
    assert!(signs.waits());
    assert!(signs.answered(first, Some(vec![gmail("Cedar")])));
    assert!(!signs.waits() && signs.signs());
    // The same ticks call for nothing new.
    assert_eq!(signs.choose("one", &picked(&["cedar"])), None);

    let second = signs.choose("one", &picked(&["marble", "cedar"])).unwrap();
    let Some(Block::Said { lines, dimmed }) = signs.block() else {
        panic!("the last words stay");
    };
    assert!(dimmed && signs.waits());
    assert_eq!(lines, gmail("Cedar").lines());
    // The late answer for the earlier ticks can't stand for these.
    assert!(!signs.answered(first, Some(vec![gmail("Cedar")])));
    assert!(signs.waits());
    assert!(signs.answered(second, Some(vec![gmail("Cedar and Marble")])));
    assert_eq!(
        signs.block(),
        Some(Block::Said {
            lines: gmail("Cedar and Marble").lines(),
            dimmed: false
        })
    );
    // Lists with another digest are another choice, whatever is ticked.
    assert!(signs.choose("two", &picked(&["marble", "cedar"])).is_some());
}

#[test]
fn a_failure_holds_the_button_until_it_is_tried_again_or_nothing_is_ticked() {
    let mut signs = Signs::new(["gmail".to_owned()]);
    assert_eq!(signs.again(), None);
    let asked = signs.choose("one", &picked(&["cedar"])).unwrap();
    assert!(signs.answered(asked, None));
    assert_eq!(signs.block(), Some(Block::Failed));
    assert!(signs.waits());
    let again = signs.again().unwrap();
    assert_eq!(signs.block(), Some(Block::Preparing));
    assert_eq!(signs.choose("one", &picked(&[])), None);
    assert!(signs.block().is_none() && !signs.waits());
    assert!(!signs.answered(again, Some(vec![gmail("Cedar")])));
    assert!(signs.block().is_none());
}

#[test]
fn no_more_is_ticked_than_one_press_can_sign_and_the_block_says_so() {
    let ids: Vec<String> = (0..=TICKED_AT_ONCE).map(|n| format!("fonso {n}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (most, over) = (picked(&ids[..TICKED_AT_ONCE]), picked(&ids));
    let mut signs = Signs::new(["gmail".to_owned()]);
    let note = Line::Note(full());
    let says = |signs: &Signs| match signs.block() {
        Some(Block::Said { lines, .. }) => lines.contains(&note),
        _ => false,
    };
    // The list that signs nothing doesn't count.
    assert_eq!(signs.count(&most), TICKED_AT_ONCE);
    let asked = signs
        .choose("one", &picked(&ids[1..TICKED_AT_ONCE]))
        .unwrap();
    signs.answered(asked, Some(vec![gmail("Cedar")]));
    assert!(!says(&signs));
    let asked = signs.choose("one", &most).unwrap();
    signs.answered(asked, Some(vec![gmail("Cedar")]));
    assert!(says(&signs) && !signs.waits());

    assert!(signs.one_too_many(TICKED_AT_ONCE, &over));
    assert!(!signs.one_too_many(TICKED_AT_ONCE - 1, &most));
    // Taking one of too many away is always possible.
    assert!(!signs.one_too_many(TICKED_AT_ONCE + 2, &over));

    // Lists that start with more ask for nothing and hold the button.
    assert_eq!(signs.choose("one", &over), None);
    assert_eq!(signs.block(), Some(Block::Refused(TOO_MANY)));
    assert!(signs.waits() && signs.again().is_none());
    assert!(!signs.answered(asked + 1, Some(vec![gmail("Cedar")])));
}

#[test]
fn only_a_sample_is_shown_while_the_app_offers_none() {
    let mut held = Switched::<OnCard>::default();
    assert!(held.get().is_none() && held.get_mut().is_none());
    held.held = Some(OnCard::default());
    assert_eq!(held.get().is_some(), OFFERED);
    assert!(Switched::sample(OnCard::default()).get().is_some());
}

#[test]
fn at_most_three_fonsos_are_pictured_and_the_rest_counted() {
    let ids: Vec<String> = (0..7).map(|n| format!("fonso {n}")).collect();
    let pictured = |count: usize| {
        let who = Who::Fonsos(ids[..count].to_vec());
        let (shown, more) = who.pictured();
        (shown.len(), more)
    };
    assert_eq!(pictured(1), (1, 0));
    assert_eq!(pictured(3), (3, 0));
    assert_eq!(pictured(4), (3, 1));
    assert_eq!(pictured(7), (3, 4));
    assert_eq!(Who::Everyone.pictured(), (&[][..], 0));
}
