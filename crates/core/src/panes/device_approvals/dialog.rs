//! The question and answer rules shared by the device approval dialogs.

use super::{OwnRequest, approve_here, name_hidden, quoted, quoted_within};
use crate::gate::Operation;
use crate::wire::device_approvals::{Answer, Card, Decision, Kind, needs_code, typed_code};

/// What the answer button says while the request is on its way.
pub const SENDING: &str = "Sending\u{2026}";

/// How the person sends the answer or closes the dialog by key.
pub const SEND_HINT: &str = "Send";

/// What the dialog says if there is nowhere to send the answer.
pub const NO_LINK: &str = concat!(crate::no_link!(), " Nothing was sent.");

/// The exact question and control the person sees before sending an answer.
pub struct Prompt {
    /// The question in the dialog's heading.
    pub title: String,
    /// Explains where to get the code, if needed, and what happens next.
    pub instructions: String,
    /// The label of the button that sends the answer, not the close button.
    pub button: &'static str,
    /// Whether the dialog asks the person to type the code.
    pub needs_code: bool,
}

/// What the dialog asks, and its button.
fn words(card: &Card, decision: Decision) -> (String, &'static str) {
    let name = quoted_within(card);
    match (card.kind, decision) {
        (Kind::Join, Decision::Approve) => (format!("Let {name} join your account?"), "Approve"),
        (Kind::Join, Decision::Cancel) => (
            format!("Cancel {name}\u{2019}s request to join?"),
            "Cancel request",
        ),
        (Kind::Removal, Decision::Approve) => (
            format!("Remove {name} from your account now?"),
            "Remove now",
        ),
        (Kind::Removal, Decision::Cancel) => {
            (format!("Cancel the removal of {name}?"), "Cancel removal")
        }
    }
}

/// Builds the question for the picked request without copying a device code
/// or fingerprint into the dialog. The person reads a removal code from its
/// card and a join code from the device itself, except for this app's own
/// request (`own`), whose code the app holds and sends itself. While the
/// device a removal is for waits to join as well (`again`), its card shows
/// no code, and cancelling the removal asks for none.
pub fn prompt(card: &Card, decision: Decision, own: Option<&OwnRequest>, again: bool) -> Prompt {
    let (title, button) = words(card, decision);
    let name = quoted(card);
    let here = super::own(card, own);
    let instructions = match (card.kind, decision) {
        (Kind::Join, Decision::Approve) if here => {
            "This is this app\u{2019}s own request, so it needs no code. Then you verify it\u{2019}s you.".into()
        }
        (Kind::Join, Decision::Approve) if name_hidden(card) => {
            "Type the code shown on the new device. Then you verify it\u{2019}s you.".into()
        }
        (Kind::Join, Decision::Approve) => {
            format!(
                "Type the 12-digit code {name} shows on its own screen. Then you verify it\u{2019}s you."
            )
        }
        (Kind::Join, Decision::Cancel) => {
            format!("{name} won’t join your account. If you cancel, this device can ask again only after 24 hours.")
        }
        (Kind::Removal, Decision::Approve) => {
            "Type the code from the card. Then you verify it\u{2019}s you.".into()
        }
        // Whether this asks "Verify it's you" depends on the service's version.
        (Kind::Removal, Decision::Cancel) if again => {
            format!("{name} stays in your account.")
        }
        (Kind::Removal, Decision::Cancel) => {
            format!("Type the code from the card. {name} stays in your account.")
        }
    };
    Prompt {
        title,
        instructions,
        button: if here && decision == Decision::Approve {
            approve_here()
        } else {
            button
        },
        needs_code: needs_code(card, decision) && !here && !cancels_unread(decision, again),
    }
}

/// Whether this cancels a removal whose code the card keeps to itself.
fn cancels_unread(decision: Decision, again: bool) -> bool {
    again && decision == Decision::Cancel
}

/// The operation a press on this answer names to the input gate.
pub fn operation(card: &Card, decision: Decision) -> Operation {
    Operation {
        kind: "callosum.device_approval_answer",
        target: card.id.clone(),
        choice: format!("{decision:?}"),
    }
}

/// The code to send, or none for cancelling a join. Approving this app's own
/// request (`own`) sends the app's own code, whatever was typed, and
/// cancelling a removal whose device waits to join as well (`again`) sends
/// the removal's own code, which the card doesn't show. Returns the dialog's
/// explanation when the person has not typed a complete code.
pub fn code(
    card: &Card,
    decision: Decision,
    typed: &str,
    own: Option<&OwnRequest>,
    again: bool,
) -> Result<Option<String>, &'static str> {
    if cancels_unread(decision, again) {
        return Ok(card.code.as_deref().and_then(typed_code));
    }
    match own.filter(|own| own.is(card)) {
        Some(own) if decision == Decision::Approve => Ok(Some(own.code.clone())),
        _ if needs_code(card, decision) => typed_code(typed)
            .map(Some)
            .ok_or("Type all 12 digits of the code."),
        _ => Ok(None),
    }
}

/// What to do with the dialog once an answer attempt ends.
pub enum Disposition {
    /// The pane says how it went, or that it may have landed.
    Close,
    /// Keep the dialog and what was typed, with the reason it didn't go through.
    Stay(String),
}

/// Leaves a refusal in the dialog; closes it if the account has or may have
/// the answer.
pub fn disposition(answer: Answer) -> Disposition {
    match answer {
        Answer::Refused(reason) | Answer::RefusedSetup(reason) => Disposition::Stay(reason),
        _ => Disposition::Close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::device_approvals::tests::sample_cards;

    #[test]
    fn each_kind_and_decision_asks_in_its_own_words() {
        let cards = sample_cards();
        assert_eq!(
            words(&cards[0], Decision::Approve).0,
            "Let \u{201c}Office computer\u{201d} join your account?"
        );
        assert_eq!(words(&cards[1], Decision::Cancel).1, "Cancel removal");
    }

    #[test]
    fn cancelling_joins_warns_about_the_wait_but_cancelling_removals_does_not() {
        let cards = sample_cards();
        let own = OwnRequest::new(
            &cards[0].id,
            crate::wire::device_approvals::tests::OWN_FINGERPRINT,
            Some("4182-0796-3551"),
        )
        .unwrap();
        let warning = "this device can ask again only after 24 hours.";
        for request in [None, Some(&own)] {
            assert!(
                prompt(&cards[0], Decision::Cancel, request, false)
                    .instructions
                    .contains(warning)
            );
            assert!(
                !prompt(&cards[0], Decision::Approve, request, false)
                    .instructions
                    .contains(warning)
            );
            for decision in [Decision::Approve, Decision::Cancel] {
                assert!(
                    !prompt(&cards[1], decision, request, false)
                        .instructions
                        .contains(warning)
                );
            }
        }
    }

    #[test]
    fn the_dialog_refuses_eleven_digits_without_a_sendable_code() {
        let cards = sample_cards();
        assert_eq!(
            code(&cards[0], Decision::Approve, "1234-5678 901", None, false),
            Err("Type all 12 digits of the code.")
        );
    }

    #[test]
    fn cancelling_a_removal_whose_device_joins_again_sends_its_code_unshown() {
        let cards = sample_cards();
        let asked = prompt(&cards[1], Decision::Cancel, None, true);
        assert!(!asked.needs_code);
        let stays = format!("{} stays in your account.", quoted(&cards[1]));
        assert_eq!(asked.instructions, stays);
        let sent = code(&cards[1], Decision::Cancel, "", None, true).unwrap();
        assert_eq!(sent, cards[1].code.as_deref().and_then(typed_code));
        assert!(sent.is_some());
    }

    #[test]
    fn approving_the_apps_own_request_asks_for_no_code_and_sends_its_own() {
        let cards = sample_cards();
        let own = OwnRequest::new(
            &cards[0].id,
            crate::wire::device_approvals::tests::OWN_FINGERPRINT,
            Some("4182-0796-3551"),
        )
        .unwrap();
        let asked = prompt(&cards[0], Decision::Approve, Some(&own), false);
        assert!(!asked.needs_code);
        assert_eq!(asked.button, approve_here());
        assert!(!asked.instructions.contains("Type"));
        assert_eq!(
            code(&cards[0], Decision::Approve, "", Some(&own), false),
            Ok(Some("418207963551".into()))
        );
        assert_eq!(
            code(&cards[0], Decision::Cancel, "", Some(&own), false),
            Ok(None)
        );

        let mut other = cards[0].clone();
        other.id = "01ARZ3NDEKTSV4RRFFQ69G5FAZ".into();
        let asked = prompt(&other, Decision::Approve, Some(&own), false);
        assert!(
            asked.needs_code,
            "another device's join still asks for its code"
        );
        assert_eq!(asked.button, "Approve");
        assert_eq!(
            code(&other, Decision::Approve, "", Some(&own), false),
            Err("Type all 12 digits of the code.")
        );
    }
}
