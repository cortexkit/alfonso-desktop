use super::*;
use crate::computer_labels;

/// The Fonsos' agent IDs, made up.
const ADA: &str = "7c41e2b90d354f68";
const MIKA: &str = "2f9d6b13c8e04a75";
/// The computers' machine IDs, made up.
const HERE: &str = "0123456789abcdef0123456789abcdef";
const STUDIO: &str = "f358a05c4d1e9b27a6c3e8f0b5d2a7c1";
const PORTABLE: &str = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";

fn fonso(agent_id: &str, name: &str) -> Fonso {
    Fonso {
        agent_id: agent_id.into(),
        name: name.into(),
    }
}

/// A Gmail address of the sign-in `account`, through `connection`, which
/// may have a name of its own.
fn gmail(address: &str, connection: &str, account: &str, name: Option<&str>) -> Sender {
    Sender {
        account: EmailAccount::Gmail {
            connection_id: connection.into(),
            address: address.into(),
            credential_id: format!("oauth:{account}"),
            account_id: account.into(),
        },
        name: name.map(Into::into),
    }
}

fn apple_mail(address: &str, account: &str) -> Sender {
    Sender {
        account: EmailAccount::AppleMail {
            address: address.into(),
            mail_account_id: account.into(),
        },
        name: None,
    }
}

/// A paired computer that can save, by `name`.
fn computer(machine_id: &str, name: Option<&str>, methods: Vec<Method>) -> Computer {
    Computer {
        machine_id: machine_id.into(),
        here: false,
        name: name.map(Into::into),
        can_save: true,
        methods,
    }
}

fn method(kind: MethodKind, senders: Vec<Sender>) -> Method {
    Method {
        kind,
        senders: Senders::read(senders),
    }
}

/// Studio with Apple Mail and Gmail (`gmail` its addresses), and Portable
/// with Gmail alone, for Ada and Mika. Both computers are paired ones, so
/// each goes by its own name, as the app's `email-rule-*` scenes draw them.
fn offer(gmail_senders: Vec<Sender>) -> Offer {
    Offer {
        fonsos: vec![fonso(ADA, "Ada"), fonso(MIKA, "Mika")],
        computers: vec![
            computer(
                STUDIO,
                Some("Studio"),
                vec![
                    method(
                        MethodKind::AppleMail,
                        vec![apple_mail("ana@work.example", "mail-account-3e7a")],
                    ),
                    method(MethodKind::Gmail, gmail_senders),
                ],
            ),
            computer(
                PORTABLE,
                Some("Portable"),
                vec![method(
                    MethodKind::Gmail,
                    vec![gmail(
                        "ana@portable.example",
                        "gmail-conn-9c1d",
                        "google-subject-c3a1",
                        Some("Travel"),
                    )],
                )],
            ),
        ],
    }
}

/// Two Gmail addresses, each its own sign-in through its own connection:
/// a sign-in sends only from its one verified address.
fn one_connection() -> Vec<Sender> {
    vec![
        gmail(
            "ana@work.example",
            "gmail-conn-2b8e",
            "google-subject-41d7",
            Some("Work Gmail"),
        ),
        gmail(
            "ana@studio.example",
            "gmail-conn-5c90",
            "google-subject-8e23",
            Some("Work Gmail"),
        ),
    ]
}

/// Two Gmail connections over one sign-in, so with the same address, one
/// of them unnamed.
fn two_connections() -> Vec<Sender> {
    vec![
        gmail(
            "ana@work.example",
            "gmail-conn-2b8e",
            "google-subject-41d7",
            Some("Work Gmail"),
        ),
        gmail(
            "ana@work.example",
            "gmail-conn-7f3a",
            "google-subject-41d7",
            None,
        ),
    ]
}

/// Chooses row `at` of `field`'s menu as it is drawn now, the way a press
/// on that row hands it back. False where there is no such row, or it
/// chose nothing.
fn pick_row(form: &mut Form, field: Field, at: usize) -> bool {
    match form.choices(field).get(at).cloned() {
        Some(choice) => form.pick(&choice),
        None => false,
    }
}

fn pick_to(form: &mut Form, to: ToPick) {
    let at = ToPick::ALL.iter().position(|each| *each == to).unwrap();
    assert!(pick_row(form, Field::To, at) || form.to() == Some(to));
}

/// Ada on Studio with the way of sending at `method`, from row `from` of
/// the From menu, to `to`.
fn filled(gmail_senders: Vec<Sender>, method: usize, from: usize, to: ToPick) -> Form {
    let mut form = Form::new(offer(gmail_senders));
    assert!(pick_row(&mut form, Field::Fonso, 0));
    assert!(pick_row(&mut form, Field::Computer, 0));
    assert!(pick_row(&mut form, Field::Method, method));
    assert!(pick_row(&mut form, Field::From, from));
    pick_to(&mut form, to);
    form
}

fn sentence(summary: &Summary) -> String {
    summary
        .runs
        .iter()
        .map(|(words, _)| words.as_str())
        .collect()
}

fn bold(summary: &Summary) -> Vec<&str> {
    summary
        .runs
        .iter()
        .filter(|(_, bold)| *bold)
        .map(|(words, _)| words.as_str())
        .collect()
}

fn rows(form: &Form, field: Field) -> Vec<Shown> {
    form.choices(field)
        .into_iter()
        .map(|choice| choice.shown)
        .collect()
}

fn enabled(form: &Form, field: Field) -> Vec<bool> {
    form.choices(field)
        .into_iter()
        .map(|choice| choice.enabled)
        .collect()
}

fn shown(words: &str, line: Option<&str>) -> Shown {
    Shown {
        words: words.into(),
        line: line.map(Into::into),
    }
}

#[test]
fn one_apple_mail_address_to_anyone_reads_as_drawn() {
    let form = filled(one_connection(), 0, 0, ToPick::Anyone);
    let summary = form.summary("").expect("every choice is made");
    assert_eq!(
        sentence(&summary),
        "Ada can send email through Apple Mail on Studio from ana@work.example to anyone \
         without asking."
    );
    assert_eq!(bold(&summary), ["ana@work.example", "anyone"]);
    assert_eq!(summary.note, "Other sender addresses are not included.");
    assert_eq!(form.included(), None);
}

#[test]
fn every_address_is_listed_and_the_sentence_points_to_them() {
    let form = filled(one_connection(), 1, 2, ToPick::Anyone);
    assert_eq!(
        form.shown(Field::From).unwrap().words,
        "All enabled addresses (2)"
    );
    assert_eq!(
        form.included(),
        Some(Included::Line(
            "ana@work.example, ana@studio.example".into()
        ))
    );
    let summary = form.summary("").unwrap();
    assert_eq!(
        sentence(&summary),
        "Ada can send email through Gmail on Studio from both addresses listed above to anyone \
         without asking."
    );
    assert_eq!(summary.note, "Only the addresses listed here are included.");
    let review = form.review("").unwrap();
    assert_eq!(review.summary, summary);
    assert_eq!(
        review.accounts,
        one_connection()
            .into_iter()
            .map(|sender| sender.account)
            .collect::<Vec<_>>()
    );
    assert_eq!(review.recipients, EmailRecipients::Anyone);
    assert_eq!(
        (review.agent_id.as_str(), review.computer.as_str()),
        (ADA, STUDIO)
    );
}

#[test]
fn a_domain_or_an_address_needs_its_words_typed() {
    let domain = filled(one_connection(), 1, 0, ToPick::Domain);
    assert_eq!(domain.summary("  "), None);
    assert_eq!(domain.summary(""), None);
    let summary = domain.summary("supplier.example").unwrap();
    assert_eq!(
        bold(&summary),
        ["ana@work.example", "anyone at supplier.example"]
    );
    assert_eq!(
        summary.note,
        "Every To, Cc and Bcc address must match. Other sender addresses are not included."
    );
    assert_eq!(ToPick::Domain.typed_label(), Some("Domain"));

    let exact = filled(one_connection(), 1, 0, ToPick::Exact);
    assert_eq!(exact.shown(Field::To).unwrap().words, "Only this address");
    let summary = exact.summary("zoe@example.com").unwrap();
    assert_eq!(
        sentence(&summary),
        "Ada can send email through Gmail on Studio from ana@work.example to zoe@example.com \
         without asking."
    );
    assert_eq!(ToPick::Exact.typed_label(), Some("Address"));
}

#[test]
fn a_blank_form_shows_no_choice_and_says_nothing() {
    let form = Form::new(offer(one_connection()));
    for field in Field::ALL {
        assert_eq!(form.shown(field), None, "{field:?}");
    }
    assert!(form.choices(Field::Method).is_empty());
    assert!(form.choices(Field::From).is_empty());
    assert_eq!(form.choices(Field::Fonso).len(), 2);
    assert_eq!(form.summary(""), None);
    assert_eq!(form.review(""), None);
}

#[test]
fn a_repeated_address_is_told_apart_by_its_connection() {
    let mut form = filled(two_connections(), 1, 0, ToPick::Anyone);
    let drawn = rows(&form, Field::From);
    assert_eq!(
        drawn,
        [
            shown("ana@work.example", Some("Work Gmail")),
            shown(
                "ana@work.example",
                Some("Unknown connection \u{b7} Connection ID: gmail-conn-7f3a")
            ),
            Shown::plain("All enabled addresses (2)"),
        ]
    );
    assert_eq!(enabled(&form, Field::From), [true, true, true]);
    assert_eq!(
        form.shown(Field::From).unwrap().line.as_deref(),
        Some("Work Gmail")
    );
    let summary = form.summary("").unwrap();
    assert_eq!(bold(&summary), ["ana@work.example (Work Gmail)", "anyone"]);
    assert_eq!(
        form.review("").unwrap().accounts,
        [two_connections()[0].account.clone()]
    );

    assert!(pick_row(&mut form, Field::From, 2));
    assert_eq!(form.included(), Some(Included::Pairs(drawn[..2].to_vec())));
    let summary = form.summary("").unwrap();
    assert_eq!(bold(&summary), ["both connections listed above", "anyone"]);
    assert_eq!(summary.note, "Only the addresses listed here are included.");
}

#[test]
fn a_name_two_connections_share_is_followed_by_each_id() {
    let senders = vec![
        gmail(
            "ana@work.example",
            "a1",
            "google-subject-41d7",
            Some("Gmail"),
        ),
        gmail(
            "ana@work.example",
            "b2",
            "google-subject-41d7",
            Some(" gmail "),
        ),
    ];
    assert_eq!(
        connection_line(&senders, 0).as_deref(),
        Some("Gmail \u{b7} Connection ID: a1")
    );
    assert_eq!(
        connection_line(&senders, 1).as_deref(),
        Some("gmail \u{b7} Connection ID: b2")
    );
    // An address no other row has needs no line, whatever its connection.
    assert_eq!(connection_line(&one_connection(), 0), None);
}

#[test]
fn a_new_computer_or_way_of_sending_clears_the_address() {
    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    assert!(form.summary("").is_some());
    // Picking what is already chosen keeps everything.
    assert!(!pick_row(&mut form, Field::Computer, 0));
    assert!(!pick_row(&mut form, Field::Method, 1));
    assert!(form.summary("").is_some());

    assert!(pick_row(&mut form, Field::Method, 0));
    assert_eq!(form.shown(Field::Method).unwrap().words, "Apple Mail");
    assert_eq!(form.shown(Field::From), None);
    assert_eq!(form.summary(""), None);

    assert!(pick_row(&mut form, Field::From, 0));
    assert!(pick_row(&mut form, Field::Computer, 1));
    assert_eq!(form.shown(Field::Method), None);
    assert_eq!(form.shown(Field::From), None);
    assert_eq!(form.summary(""), None);
    // Fonso and To don't depend on the account.
    assert_eq!(form.shown(Field::Fonso).unwrap().words, "Ada");
    assert_eq!(form.shown(Field::To).unwrap().words, "Anyone");
    // Portable offers only Gmail, one address, so no All row.
    assert!(pick_row(&mut form, Field::Method, 0));
    assert_eq!(form.choices(Field::From).len(), 1);
    assert!(!pick_row(&mut form, Field::From, 1));
    assert_eq!(form.shown(Field::From), None);
}

/// The trial's shape, two addresses on one connection, is not a read the
/// form can trust: a sign-in sends from its one verified address, so a
/// connection listed twice refuses the whole list. A read that found no
/// address, and one that hasn't answered, are each their own state, and
/// none of the three offers anything.
#[test]
fn two_addresses_on_one_connection_are_refused() {
    let old_shape = vec![
        gmail(
            "ana@work.example",
            "gmail-conn-2b8e",
            "google-subject-41d7",
            Some("Work Gmail"),
        ),
        gmail(
            "ana@studio.example",
            "gmail-conn-2b8e",
            "google-subject-8e23",
            Some("Work Gmail"),
        ),
    ];
    let refused = Senders::read(old_shape.clone());
    assert!(refused.is_invalid());
    assert_eq!(refused.list(), None);
    // Each half alone is a read the form trusts.
    assert!(Senders::read(old_shape[..1].to_vec()).list().is_some());

    let empty = Senders::read(Vec::new());
    assert!(!empty.is_invalid() && !empty.is_pending());
    assert_eq!(empty.list(), Some(&[][..]));
    assert!(Senders::pending().is_pending());
    assert_ne!(empty, Senders::pending());
    assert_ne!(empty, refused);

    for senders in [refused, empty, Senders::pending()] {
        let mut form = Form::new(offer(Vec::new()));
        form.offer.computers[0].methods[1].senders = senders.clone();
        pick_row(&mut form, Field::Fonso, 0);
        pick_row(&mut form, Field::Computer, 0);
        assert!(pick_row(&mut form, Field::Method, 1));
        pick_to(&mut form, ToPick::Anyone);
        assert!(form.choices(Field::From).is_empty(), "{senders:?}");
        assert_eq!(form.spoken(Field::From), "From: Choose\u{2026}");
        assert_eq!(form.summary(""), None);
    }
}

/// One sender a read can't vouch for refuses the whole list, wherever it
/// stands among good ones; nothing in it is trimmed or lowercased to pass.
/// The bounds are those of a saved rule's scope: identifiers of up to 256
/// bytes, addresses of up to 254 with a local part of up to 64.
#[test]
fn a_sender_read_refuses_the_whole_list_for_one_bad_account() {
    let good = || one_connection();
    let with = |sender: Sender| {
        let mut senders = good();
        senders.insert(1, sender);
        Senders::read(senders)
    };
    let id = |len: usize| "c".repeat(len);
    // 64 + 1 + 189 = 254 bytes, its labels 63, 63 and 61 long.
    let domain = format!("{}.{}.{}", "b".repeat(63), "c".repeat(63), "d".repeat(61));
    let longest = format!("{}@{domain}", "a".repeat(64));
    assert_eq!(longest.len(), 254);

    let fine = [
        gmail(&longest, "conn-longest", "acct-longest", None),
        gmail("Ana@Work.Example", "conn-case", "acct-case", None),
        // The credential is "oauth:" and the account's 250 bytes: 256.
        gmail("ana@work.example", &id(256), &id(250), None),
        gmail(
            "first.last+tag@bücher.example",
            "conn-idn",
            "acct-idn",
            None,
        ),
    ];
    for sender in fine {
        let address = sender.address().to_owned();
        assert!(with(sender).list().is_some(), "{address}");
    }

    let bad_ids = [
        String::new(),
        id(257),
        " conn".into(),
        "conn ".into(),
        "co nn".into(),
        "conn\u{7}".into(),
        "conn\n".into(),
    ];
    for bad in &bad_ids {
        // One identifier at a time is the bad one; the others are fine.
        for field in 0..3 {
            let mut sender = gmail("zz@x.example", "conn-ok", "acct-ok", None);
            assert!(with(sender.clone()).list().is_some());
            if let EmailAccount::Gmail {
                connection_id,
                credential_id,
                account_id,
                ..
            } = &mut sender.account
            {
                let slot = match field {
                    0 => connection_id,
                    1 => credential_id,
                    _ => account_id,
                };
                slot.clone_from(bad);
            }
            assert!(with(sender).is_invalid(), "{bad:?} in {field}");
        }
    }

    let bad_addresses = [
        format!("{}@{domain}e", "a".repeat(64)),
        format!("{}@x.example", "a".repeat(65)),
        "ana@work.example ".into(),
        " ana@work.example".into(),
        "Ana <ana@work.example>".into(),
        "\"ana\"@work.example".into(),
        "ana@[192.0.2.1]".into(),
        "ana@192.0.2.1".into(),
        "ana@work.example,bo@work.example".into(),
        "ana@@work.example".into(),
        ".ana@work.example".into(),
        "ana.@work.example".into(),
        "an..a@work.example".into(),
        "ana@work..example".into(),
        "ana@-work.example".into(),
        "ana\u{7}@work.example".into(),
        "ana".into(),
        "@work.example".into(),
        "ana@".into(),
    ];
    for bad in &bad_addresses {
        assert!(
            with(gmail(bad, "conn-ok", "acct-ok", None)).is_invalid(),
            "{bad:?}"
        );
    }
    // A connection the list already has, under another sign-in.
    assert!(with(gmail("bo@x.example", "gmail-conn-5c90", "acct-other", None)).is_invalid());
}

/// The address is offered, drawn, said and saved exactly as the read gave
/// it, capitals and all.
#[test]
fn a_sender_address_is_never_normalized() {
    let senders = vec![gmail(
        "Ana.Smith+Desk@Work.Example",
        "gmail-conn-2b8e",
        "google-subject-41d7",
        None,
    )];
    let form = filled(senders.clone(), 1, 0, ToPick::Anyone);
    assert_eq!(
        form.shown(Field::From).unwrap().words,
        "Ana.Smith+Desk@Work.Example"
    );
    assert_eq!(
        form.spoken(Field::From),
        "From: Ana.Smith+Desk@Work.Example"
    );
    let review = form.review("").unwrap();
    assert_eq!(bold(&review.summary)[0], "Ana.Smith+Desk@Work.Example");
    assert_eq!(review.accounts, [senders[0].account.clone()]);
}

/// The exact address typed under To is drawn in the sentence as the
/// service will keep it, and those are the bytes the rule carries: the
/// local part lowercased by Unicode's rules with its dots and plus tag
/// kept, the domain in lowercase ASCII.
#[test]
fn an_exact_address_is_shown_and_saved_as_the_service_keeps_it() {
    let form = filled(one_connection(), 1, 0, ToPick::Exact);
    let cases = [
        ("Ana@Work.Example", "ana@work.example"),
        ("First.Last+Tag@Gmail.com", "first.last+tag@gmail.com"),
        // Lowercasing ASCII alone would leave the É and the Ö.
        ("ÉLODIE.ÖZ@Example.com", "élodie.öz@example.com"),
        ("zoe@Bücher.Example", "zoe@xn--bcher-kva.example"),
        (
            "o'brien!#$%&*/=?^_`{|}~-@x.example",
            "o'brien!#$%&*/=?^_`{|}~-@x.example",
        ),
        ("a@b", "a@b"),
    ];
    for (typed, kept) in cases {
        let review = form.review(typed).unwrap_or_else(|| panic!("{typed:?}"));
        assert_eq!(
            bold(&review.summary),
            ["ana@work.example", kept],
            "{typed:?}"
        );
        assert_eq!(review.recipients, EmailRecipients::Exact(kept.into()));
        assert_eq!(form.summary(typed), Some(review.summary));
    }
}

/// A domain typed under To is drawn and kept in lowercase ASCII, an
/// international one in its ASCII form; only a bare domain is one.
#[test]
fn a_domain_is_shown_and_saved_in_lowercase_ascii() {
    let form = filled(two_connections(), 1, 1, ToPick::Domain);
    for (typed, kept) in [
        ("Supplier.Example", "supplier.example"),
        ("bücher.example", "xn--bcher-kva.example"),
        ("xn--bcher-kva.example", "xn--bcher-kva.example"),
        ("a-b.c-d.example", "a-b.c-d.example"),
        ("localhost", "localhost"),
    ] {
        let review = form.review(typed).unwrap_or_else(|| panic!("{typed:?}"));
        assert_eq!(
            bold(&review.summary)[1],
            format!("anyone at {kept}"),
            "{typed:?}"
        );
        assert_eq!(review.recipients, EmailRecipients::Domain(kept.into()));
    }
    // A public mail domain is the service's to refuse, not the form's.
    assert!(form.summary("gmail.com").is_some());
}

/// Words that aren't one plain address give no sentence: nothing is
/// trimmed, split, unquoted or read as a URL to make them one.
#[test]
fn an_address_that_isnt_one_plain_mailbox_gives_no_sentence() {
    let form = filled(one_connection(), 1, 0, ToPick::Exact);
    let refused = [
        "",
        " ",
        " zoe@example.com",
        "zoe@example.com ",
        "zoe @example.com",
        "zoe@ example.com",
        "zoe@exam ple.com",
        "zoe@example.com\n",
        "zoe\t@example.com",
        "zoe\u{7}@example.com",
        "zoe\u{a0}@example.com",
        "Zoe <zoe@example.com>",
        "<zoe@example.com>",
        "\"zoe\"@example.com",
        "\"zoe smith\"@example.com",
        "(comment)zoe@example.com",
        "friends: zoe@example.com;",
        "zoe@example.com, ana@example.com",
        "zoe@example.com,ana@example.com",
        "zoe@example.com;ana@example.com",
        "zoe@[192.0.2.1]",
        "zoe@[IPv6:2001:db8::1]",
        "zoe@192.0.2.1",
        "zoe@0x7f.1",
        "zoe",
        "@example.com",
        "zoe@",
        "zoe@@example.com",
        "zoe@ana@example.com",
        ".zoe@example.com",
        "zoe.@example.com",
        "zo..e@example.com",
        "zoe@.example.com",
        "zoe@example.com.",
        "zoe@example..com",
        "zoe@-example.com",
        "zoe@example-.com",
        "zoe@exa_mple.com",
        "zoe@example.com:25",
        "zoe@user.example:secret@example.com",
        "mailto:zoe@example.com",
        "zoe@%65xample.com",
        "zoe@example.com/inbox",
        "zoe@*.example.com",
    ];
    for typed in refused {
        assert_eq!(form.summary(typed), None, "{typed:?}");
        assert_eq!(recipients(ToPick::Exact, typed), None, "{typed:?}");
    }
}

/// Only a bare domain is a domain: an address, a wildcard, a URL, a host
/// with a port or user info, a number or an address literal is not, and
/// none is read as the domain inside it.
#[test]
fn a_domain_that_isnt_one_plain_domain_gives_no_sentence() {
    let form = filled(one_connection(), 1, 0, ToPick::Domain);
    let refused = [
        "",
        " ",
        " supplier.example",
        "supplier.example ",
        "supp lier.example",
        "supplier.example\n",
        "supplier\u{7}.example",
        "zoe@supplier.example",
        "@supplier.example",
        "user:secret@supplier.example",
        "*.supplier.example",
        "https://supplier.example",
        "supplier.example/",
        "supplier.example:443",
        "supplier.example,other.example",
        "supplier.example;other.example",
        "%73upplier.example",
        "192.0.2.1",
        "0x7f.1",
        "123",
        "supplier.123",
        "[2001:db8::1]",
        ".supplier.example",
        "supplier.example.",
        "supplier..example",
        "-supplier.example",
        "supplier-.example",
        "sup_plier.example",
        "xn--a.example",
    ];
    for typed in refused {
        assert_eq!(form.summary(typed), None, "{typed:?}");
        assert_eq!(recipients(ToPick::Domain, typed), None, "{typed:?}");
    }
}

/// The bounds a saved rule holds apply to what the service keeps, after
/// lowercasing and conversion, not to what was typed.
#[test]
fn recipients_past_the_bounds_after_conversion_give_no_sentence() {
    let exact = |typed: &str| recipients(ToPick::Exact, typed);
    let domain = |typed: &str| recipients(ToPick::Domain, typed);

    // A local part of 64 bytes is kept; one that reaches 65 only once
    // lowercased (İ is two bytes, its lowercase three) is not.
    assert!(exact(&format!("{}@x.example", "a".repeat(64))).is_some());
    let grows = format!("{}\u{130}", "a".repeat(62));
    assert_eq!(grows.len(), 64);
    assert_eq!(grows.to_lowercase().len(), 65);
    assert_eq!(exact(&format!("{grows}@x.example")), None);
    let fits = format!("{}\u{130}", "a".repeat(61));
    assert_eq!(fits.to_lowercase().len(), 64);
    assert!(exact(&format!("{fits}@x.example")).is_some());

    // A whole address of 254 bytes is kept, 255 is not.
    let labels = format!("{}.{}.", "b".repeat(63), "c".repeat(63));
    let at_most = format!("{}@{labels}{}", "a".repeat(64), "d".repeat(61));
    assert_eq!(at_most.len(), 254);
    assert!(exact(&at_most).is_some());
    assert_eq!(exact(&format!("{at_most}d")), None);
    // At most 254 bytes as typed, past it once the domain is converted,
    // with every converted label within 63 bytes.
    let international = (40..60)
        .map(|more| format!("{}@{labels}bücher{}", "a".repeat(64), "d".repeat(more)))
        .find(|address| {
            let converted = url::quirks::domain_to_ascii(address.split_once('@').unwrap().1);
            address.len() <= 254
                && 65 + converted.len() > 254
                && converted.split('.').all(|label| label.len() <= 63)
        })
        .expect("an address past 254 bytes only once converted");
    assert_eq!(exact(&international), None);

    // A domain of 253 bytes is kept, 254 is not.
    let longest = format!(
        "{}.{}.{}.{}",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(61)
    );
    assert_eq!(longest.len(), 253);
    assert!(domain(&longest).is_some());
    assert_eq!(domain(&format!("{longest}d")), None);
    let converted = (40..60)
        .map(|more| {
            let start = format!("{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(63));
            format!("{start}.bücher{}", "d".repeat(more))
        })
        .find(|typed| {
            let converted = url::quirks::domain_to_ascii(typed);
            typed.len() <= 253
                && converted.len() > 253
                && converted.split('.').all(|label| label.len() <= 63)
        })
        .expect("a domain past 253 bytes only once converted");
    assert_eq!(domain(&converted), None);

    // A label of 63 bytes is kept; one that passes 63 once converted is not.
    assert!(domain(&format!("{}.example", "a".repeat(63))).is_some());
    assert_eq!(domain(&format!("{}.example", "a".repeat(64))), None);
    let label = format!("{}ü", "a".repeat(58));
    assert!(label.len() <= 63);
    assert!(url::quirks::domain_to_ascii(&label).len() > 63);
    assert_eq!(domain(&format!("{label}.example")), None);
    assert_eq!(exact(&format!("zoe@{label}.example")), None);
}

/// Blank is never anyone: unrestricted sending takes the Anyone choice
/// itself, and without a To choice there is no sentence.
#[test]
fn blank_is_never_anyone() {
    let mut form = Form::new(offer(one_connection()));
    pick_row(&mut form, Field::Fonso, 0);
    pick_row(&mut form, Field::Computer, 0);
    pick_row(&mut form, Field::Method, 1);
    pick_row(&mut form, Field::From, 0);
    assert_eq!(form.to(), None);
    assert_eq!(form.summary(""), None);
    assert_eq!(form.spoken(Field::To), "To: Choose\u{2026}");
    for to in [ToPick::Domain, ToPick::Exact] {
        pick_to(&mut form, to);
        assert_eq!(form.summary(""), None);
        assert_eq!(recipients(to, ""), None);
    }
    pick_to(&mut form, ToPick::Anyone);
    let review = form.review("").unwrap();
    assert_eq!(bold(&review.summary)[1], "anyone");
    assert_eq!(review.recipients, EmailRecipients::Anyone);
}

/// Two From rows that would read alike, in the menu, aloud and in the
/// sentence, can't be chosen, and while any can't, neither can every
/// address at once: here one connection is named exactly the line the
/// other, unnamed, is drawn with.
#[test]
fn rows_drawn_alike_cannot_be_chosen() {
    let senders = vec![
        gmail("ana@work.example", "a1", "google-subject-41d7", None),
        gmail(
            "ana@work.example",
            "b2",
            "google-subject-41d7",
            Some("Unknown connection \u{b7} Connection ID: a1"),
        ),
    ];
    let mut form = Form::new(offer(senders));
    pick_row(&mut form, Field::Fonso, 0);
    pick_row(&mut form, Field::Computer, 0);
    pick_row(&mut form, Field::Method, 1);
    pick_to(&mut form, ToPick::Anyone);
    let line = Some("Unknown connection \u{b7} Connection ID: a1");
    assert_eq!(
        rows(&form, Field::From),
        [
            shown("ana@work.example", line),
            shown("ana@work.example", line),
            Shown::plain("All enabled addresses (2)"),
        ]
    );
    assert_eq!(enabled(&form, Field::From), [false, false, false]);
    for at in 0..3 {
        assert!(!pick_row(&mut form, Field::From, at));
    }
    assert_eq!(form.shown(Field::From), None);
    assert_eq!(form.summary(""), None);

    // Two addresses with no line under either read apart, and so can be
    // chosen, each and both.
    let form = filled(one_connection(), 1, 0, ToPick::Anyone);
    assert_eq!(
        rows(&form, Field::From),
        [
            shown("ana@work.example", None),
            shown("ana@studio.example", None),
            Shown::plain("All enabled addresses (2)"),
        ]
    );
    assert_eq!(enabled(&form, Field::From), [true, true, true]);
}

fn numbered(count: usize) -> Vec<Sender> {
    (0..count)
        .map(|at| {
            gmail(
                &format!("ana{at}@work.example"),
                &format!("gmail-conn-{at}"),
                &format!("google-subject-{at}"),
                None,
            )
        })
        .collect()
}

/// One address is offered as itself alone; two to sixteen also all at
/// once; more than sixteen keep the All row drawn but not choosable.
#[test]
fn every_address_at_once_is_for_two_to_sixteen() {
    let form = filled(numbered(1), 1, 0, ToPick::Anyone);
    assert_eq!(rows(&form, Field::From), [shown("ana0@work.example", None)]);
    assert_eq!(
        form.review("").unwrap().accounts,
        [numbered(1)[0].account.clone()]
    );

    let form = filled(numbered(16), 1, 16, ToPick::Anyone);
    assert_eq!(
        form.shown(Field::From).unwrap().words,
        "All enabled addresses (16)"
    );
    let review = form.review("").unwrap();
    let accounts: Vec<_> = numbered(16)
        .into_iter()
        .map(|sender| sender.account)
        .collect();
    assert_eq!(review.accounts, accounts);
    assert_eq!(bold(&review.summary)[0], "all 16 addresses listed above");
    let listed: Vec<String> = (0..16).map(|at| format!("ana{at}@work.example")).collect();
    assert_eq!(form.included(), Some(Included::Line(listed.join(", "))));

    let mut form = filled(numbered(17), 1, 3, ToPick::Anyone);
    let last = form.choices(Field::From).pop().unwrap();
    assert_eq!(last.shown, Shown::plain("All enabled addresses (17)"));
    assert!(!last.enabled);
    assert!(!form.pick(&last));
    assert_eq!(form.shown(Field::From).unwrap().words, "ana3@work.example");
    assert_eq!(
        form.review("").unwrap().accounts,
        [numbered(17)[3].account.clone()]
    );
}

/// A row is chosen only as it was drawn. One drawn before the list
/// changed, or the indexes moved, chooses nothing, so every address at
/// once never stretches over a sender added later, nor shrinks.
#[test]
fn a_row_drawn_before_a_change_chooses_nothing() {
    let mut form = filled(numbered(2), 1, 0, ToPick::Anyone);
    let all_of_two = form.choices(Field::From).pop().unwrap();
    assert!(form.pick(&all_of_two));

    let mut grown = offer(numbered(3));
    form.refresh(grown.clone());
    assert_eq!(form.shown(Field::From), None, "an added sender clears All");
    assert!(!form.pick(&all_of_two));
    assert_eq!(form.review(""), None);
    // Choosing again chooses the three now drawn.
    assert!(pick_row(&mut form, Field::From, 3));
    assert_eq!(form.review("").unwrap().accounts.len(), 3);

    // Back to two: the same count, but another second address.
    let first_and_third = vec![numbered(3)[0].clone(), numbered(3)[2].clone()];
    let stale = form.choices(Field::From);
    grown.computers[0].methods[1].senders = Senders::read(first_and_third.clone());
    form.refresh(grown);
    assert_eq!(form.shown(Field::From), None);
    for row in &stale {
        assert!(!form.pick(row));
    }
    assert!(!form.pick(&all_of_two), "All of an earlier two");
    assert!(pick_row(&mut form, Field::From, 2));
    let accounts: Vec<_> = first_and_third
        .into_iter()
        .map(|sender| sender.account)
        .collect();
    assert_eq!(form.review("").unwrap().accounts, accounts);
}

/// A read that gives the same senders in another order keeps the choice:
/// one address by its connection, every address as the same set, saved in
/// the order it was reviewed in. Rows drawn before the reorder still
/// choose nothing.
#[test]
fn a_pure_reorder_keeps_the_choice() {
    let mut reversed = numbered(3);
    reversed.reverse();

    let mut form = filled(numbered(3), 1, 1, ToPick::Anyone);
    let before = form.review("").unwrap();
    let stale = form.choices(Field::From);
    form.refresh(offer(reversed.clone()));
    assert_eq!(form.shown(Field::From).unwrap().words, "ana1@work.example");
    assert_eq!(form.review(""), Some(before));
    assert!(!form.pick(&stale[0]));

    let mut form = filled(numbered(3), 1, 3, ToPick::Anyone);
    let before = form.review("").unwrap();
    let included = form.included();
    form.refresh(offer(reversed));
    assert_eq!(form.review(""), Some(before.clone()));
    assert_eq!(form.included(), included);
    let accounts: Vec<_> = numbered(3)
        .into_iter()
        .map(|sender| sender.account)
        .collect();
    assert_eq!(before.accounts, accounts);
    // The menu itself follows the read's order.
    assert_eq!(rows(&form, Field::From)[0].words, "ana2@work.example");
    assert_eq!(
        form.choices(Field::From)
            .iter()
            .map(|row| row.picked)
            .collect::<Vec<_>>(),
        [false, false, false, true]
    );
}

/// Any other change to what From offers clears it: a sender added,
/// removed or replaced, a changed account behind one, or a changed line
/// under a repeated address. A name nothing draws may change.
#[test]
fn a_changed_sender_clears_the_address() {
    let changed = |change: &dyn Fn(&mut Vec<Sender>)| {
        let mut form = filled(two_connections(), 1, 0, ToPick::Anyone);
        assert!(form.summary("").is_some());
        let mut senders = two_connections();
        change(&mut senders);
        form.refresh(offer(senders));
        let kept = form.shown(Field::From).is_some();
        // To, the Fonso and the computer stay whatever happens to From.
        assert!(form.shown(Field::To).is_some() && form.shown(Field::Computer).is_some());
        kept
    };
    assert!(changed(&|_| {}));
    assert!(!changed(&|senders| senders.truncate(1)));
    assert!(!changed(&|senders| senders.push(numbered(1).remove(0))));
    assert!(!changed(&|senders| {
        if let EmailAccount::Gmail { credential_id, .. } = &mut senders[0].account {
            *credential_id = "oauth:renewed".into();
        }
    }));
    assert!(!changed(&|senders| {
        if let EmailAccount::Gmail { account_id, .. } = &mut senders[1].account {
            *account_id = "google-subject-other".into();
        }
    }));
    // The line under the chosen address, and under the other one.
    assert!(!changed(
        &|senders| senders[0].name = Some("Desk Gmail".into())
    ));
    assert!(!changed(
        &|senders| senders[1].name = Some("Home Gmail".into())
    ));
    // Blank names read as none, so nothing drawn changes.
    assert!(changed(&|senders| senders[1].name = Some("  ".into())));

    // Where no address repeats, no name is drawn, and a new one keeps the
    // choice.
    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    let mut renamed = one_connection();
    renamed[0].name = Some("Desk Gmail".into());
    renamed[1].name = None;
    form.refresh(offer(renamed));
    assert_eq!(form.shown(Field::From).unwrap().words, "ana@work.example");

    // A read that fails, or hasn't answered again, clears it too, and it
    // stays clear once the same senders are back.
    for senders in [Senders::invalid(), Senders::pending()] {
        let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
        let mut gone = offer(Vec::new());
        gone.computers[0].methods[1].senders = senders;
        form.refresh(gone);
        assert_eq!(form.shown(Field::From), None);
        assert!(form.choices(Field::From).is_empty());
        form.refresh(offer(one_connection()));
        assert_eq!(form.shown(Field::From), None);
        assert_eq!(form.choices(Field::From).len(), 3);
    }
}

/// Fonsos whose names read alike (trimmed, whatever the case) each show
/// the start of their agent ID, in the menu, the closed field, its spoken
/// label and the sentence. Choosing one holds its whole ID.
#[test]
fn like_named_fonsos_show_the_start_of_their_ids() {
    let mut like = offer(one_connection());
    like.fonsos = vec![
        fonso(ADA, "Ada"),
        fonso("9e1b55c0a7d24f3b", " ada "),
        fonso(MIKA, "Mika"),
    ];
    let mut form = Form::new(like);
    assert_eq!(
        rows(&form, Field::Fonso),
        [
            shown("Ada", Some("Fonso ID: 7c41e2b9")),
            shown("ada", Some("Fonso ID: 9e1b55c0")),
            shown("Mika", None),
        ]
    );
    assert_eq!(enabled(&form, Field::Fonso), [true, true, true]);
    assert!(pick_row(&mut form, Field::Fonso, 1));
    pick_row(&mut form, Field::Computer, 0);
    pick_row(&mut form, Field::Method, 1);
    pick_row(&mut form, Field::From, 0);
    pick_to(&mut form, ToPick::Anyone);
    assert_eq!(
        form.shown(Field::Fonso),
        Some(shown("ada", Some("Fonso ID: 9e1b55c0")))
    );
    assert_eq!(form.spoken(Field::Fonso), "Fonso: ada, Fonso ID: 9e1b55c0");
    let review = form.review("").unwrap();
    assert!(
        sentence(&review.summary)
            .starts_with("ada (Fonso ID: 9e1b55c0) can send email through Gmail on Studio from ")
    );
    assert_eq!(review.agent_id, "9e1b55c0a7d24f3b");

    assert!(pick_row(&mut form, Field::Fonso, 2));
    assert_eq!(form.spoken(Field::Fonso), "Fonso: Mika");
    assert_eq!(form.review("").unwrap().agent_id, MIKA);
}

/// This computer goes by the words the Projects place gives it, and a
/// paired computer by its own name. A name both share, whatever the case,
/// puts the start of each one's machine ID under it.
#[test]
fn this_computer_sharing_a_name_with_a_paired_one_shows_their_ids() {
    let mut like = offer(one_connection());
    like.computers[1].machine_id = HERE.into();
    like.computers[1].here = true;
    like.computers[1].name = Some("studio".into());
    let mut form = Form::new(like.clone());
    assert_eq!(
        rows(&form, Field::Computer),
        [
            shown("Studio", Some("Computer ID: f358a05c")),
            shown("studio \u{b7} This computer", Some("Computer ID: 01234567")),
        ]
    );
    pick_row(&mut form, Field::Fonso, 0);
    assert!(pick_row(&mut form, Field::Computer, 1));
    pick_row(&mut form, Field::Method, 0);
    pick_row(&mut form, Field::From, 0);
    pick_to(&mut form, ToPick::Anyone);
    assert_eq!(
        form.spoken(Field::Computer),
        "Computer: studio \u{b7} This computer, Computer ID: 01234567"
    );
    let review = form.review("").unwrap();
    assert_eq!(
        sentence(&review.summary),
        "Ada can send email through Gmail on studio \u{b7} This computer (Computer ID: 01234567) \
         from ana@portable.example to anyone without asking."
    );
    assert_eq!(review.computer, HERE);

    // Apart, neither shows an ID: this computer's own words say which.
    like.computers[1].name = Some("Portable".into());
    let form = Form::new(like.clone());
    assert_eq!(
        rows(&form, Field::Computer),
        [
            shown("Studio", None),
            shown("Portable \u{b7} This computer", None)
        ]
    );
    like.computers[1].name = None;
    let form = Form::new(like);
    assert_eq!(
        rows(&form, Field::Computer)[1],
        shown("This computer", None)
    );
}

/// A paired computer with no name goes by the words the Projects place
/// gives one, and always shows the start of its ID, alone or not.
#[test]
fn an_unnamed_paired_computer_shows_its_id() {
    let mut unnamed = offer(one_connection());
    unnamed.computers.remove(0);
    unnamed.computers[0].name = Some("  ".into());
    let mut form = Form::new(unnamed);
    let projects = computer_labels::peers(None, None, [(PORTABLE, None)].into_iter());
    assert!(projects[PORTABLE].starts_with(&format!("{ANOTHER_COMPUTER} \u{b7} ")));
    assert_eq!(
        rows(&form, Field::Computer),
        [shown("Another computer", Some("Computer ID: 75bc40e3"))]
    );
    assert!(pick_row(&mut form, Field::Computer, 0));
    assert_eq!(
        form.spoken(Field::Computer),
        "Computer: Another computer, Computer ID: 75bc40e3"
    );
}

/// Where like-named Fonsos or computers also share the start of their IDs,
/// nothing drawn tells them apart, so neither can be chosen. The Projects
/// place's labels for the same computers are its own, and unchanged.
#[test]
fn like_names_whose_ids_start_alike_cannot_be_chosen() {
    let twin = "f358a05c99999999aaaaaaaabbbbbbbb";
    let mut like = offer(one_connection());
    like.computers
        .push(computer(twin, Some("Studio"), Vec::new()));
    like.fonsos.push(fonso("7c41e2b9ffff0000", "Ada"));
    let mut form = Form::new(like);
    assert_eq!(
        rows(&form, Field::Computer),
        [
            shown("Studio", Some("Computer ID: f358a05c")),
            shown("Portable", None),
            shown("Studio", Some("Computer ID: f358a05c")),
        ]
    );
    assert_eq!(enabled(&form, Field::Computer), [false, true, false]);
    assert_eq!(enabled(&form, Field::Fonso), [false, true, false]);
    assert!(!pick_row(&mut form, Field::Computer, 0));
    assert!(!pick_row(&mut form, Field::Computer, 2));
    assert!(!pick_row(&mut form, Field::Fonso, 0));
    assert_eq!(form.shown(Field::Computer), None);
    assert_eq!(form.shown(Field::Fonso), None);

    let projects = computer_labels::peers(
        Some(HERE),
        Some("Desk"),
        [
            (STUDIO, Some("Studio")),
            (twin, Some("Studio")),
            (PORTABLE, Some("Portable")),
        ]
        .into_iter(),
    );
    assert_eq!(projects[STUDIO], "Studio \u{b7} f358a05c4");
    assert_eq!(projects[twin], "Studio \u{b7} f358a05c9");
    assert_eq!(projects[PORTABLE], "Portable");
}

/// A computer or Fonso whose ID isn't one, or is listed twice, can't be
/// chosen either.
#[test]
fn a_malformed_or_repeated_id_cannot_be_chosen() {
    let mut bad = offer(one_connection());
    bad.computers[0].machine_id = STUDIO.to_uppercase();
    bad.fonsos.push(fonso(MIKA, "Mika's twin"));
    bad.fonsos.push(fonso("agent 9", "Zed"));
    bad.fonsos.push(fonso("", "Yan"));
    let form = Form::new(bad.clone());
    assert_eq!(enabled(&form, Field::Computer), [false, true]);
    assert_eq!(
        enabled(&form, Field::Fonso),
        [true, false, false, false, false]
    );
    bad.computers[1].machine_id = STUDIO[..31].into();
    assert_eq!(enabled(&Form::new(bad), Field::Computer), [false, false]);
}

/// A computer that can't save is drawn but can't be chosen. One that stops
/// being able to while chosen stays chosen, with its way of sending, but
/// offers no address until it can again, and then From is chosen afresh.
#[test]
fn a_computer_that_cannot_save_offers_no_address() {
    let mut cannot = offer(one_connection());
    cannot.computers[1].can_save = false;
    let mut form = Form::new(cannot);
    assert_eq!(enabled(&form, Field::Computer), [true, false]);
    assert!(!pick_row(&mut form, Field::Computer, 1));

    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    let mut offline = offer(one_connection());
    offline.computers[0].can_save = false;
    form.refresh(offline.clone());
    assert_eq!(form.shown(Field::Computer), Some(shown("Studio", None)));
    assert_eq!(form.shown(Field::Method), Some(Shown::plain("Gmail")));
    assert_eq!(form.shown(Field::From), None);
    assert!(form.choices(Field::From).is_empty());
    assert_eq!(form.summary(""), None);
    // Its row is drawn off, but it stays the one chosen.
    let computers = form.choices(Field::Computer);
    assert!(computers[0].picked && !computers[0].enabled);

    form.refresh(offer(one_connection()));
    assert_eq!(form.shown(Field::From), None);
    assert_eq!(form.choices(Field::From).len(), 3);
    assert!(pick_row(&mut form, Field::From, 0));
    assert!(form.review("").is_some());
}

/// A Fonso or computer no longer offered, or no longer told apart, is
/// chosen no more; a computer takes its way of sending and address with
/// it. The rest stays.
#[test]
fn what_leaves_the_offer_leaves_the_form() {
    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    let mut gone = offer(one_connection());
    gone.computers.remove(0);
    form.refresh(gone);
    for field in [Field::Computer, Field::Method, Field::From] {
        assert_eq!(form.shown(field), None, "{field:?}");
    }
    assert_eq!(form.shown(Field::Fonso).unwrap().words, "Ada");
    assert_eq!(form.shown(Field::To).unwrap().words, "Anyone");

    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    let mut gone = offer(one_connection());
    gone.fonsos.remove(0);
    form.refresh(gone);
    assert_eq!(form.shown(Field::Fonso), None);
    assert!(form.shown(Field::From).is_some());
    assert_eq!(form.summary(""), None);

    // A Fonso joined by another of its name and ID start.
    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    let mut crowded = offer(one_connection());
    crowded.fonsos.push(fonso("7c41e2b9aaaa", "ADA"));
    form.refresh(crowded);
    assert_eq!(form.shown(Field::Fonso), None);

    // A way of sending the computer no longer offers.
    let mut form = filled(one_connection(), 1, 0, ToPick::Anyone);
    let mut fewer = offer(one_connection());
    fewer.computers[0].methods.remove(1);
    form.refresh(fewer);
    assert_eq!(form.shown(Field::Computer).unwrap().words, "Studio");
    assert_eq!(form.shown(Field::Method), None);
    assert_eq!(form.shown(Field::From), None);
}

/// Only Gmail has a rule a live form can save: Apple Mail is drawn, with
/// its sentence, but gives nothing to save.
#[test]
fn only_gmail_is_reviewed_for_saving() {
    let apple = filled(one_connection(), 0, 0, ToPick::Anyone);
    assert!(apple.summary("").is_some());
    assert_eq!(apple.review(""), None);

    let gmail_form = filled(one_connection(), 1, 0, ToPick::Exact);
    let review = gmail_form.review("Zoe@Example.com").unwrap();
    assert_eq!(review.agent_id, ADA);
    assert_eq!(review.computer, STUDIO);
    assert_eq!(review.accounts, [one_connection()[0].account.clone()]);
    assert_eq!(
        review.recipients,
        EmailRecipients::Exact("zoe@example.com".into())
    );
    assert_eq!(gmail_form.summary("Zoe@Example.com"), Some(review.summary));
}

/// Each field's row says its label and what is chosen in it: the words,
/// and the line under them after a comma, or Choose… while nothing is.
#[test]
fn each_field_says_its_label_and_choice() {
    let blank = Form::new(offer(two_connections()));
    let labels: Vec<_> = Field::ALL.iter().map(|field| field.label()).collect();
    assert_eq!(labels, ["Fonso", "Computer", "Send with", "From", "To"]);
    for field in Field::ALL {
        assert_eq!(
            blank.spoken(field),
            format!("{}: Choose\u{2026}", field.label())
        );
    }

    let mut form = filled(two_connections(), 1, 1, ToPick::Domain);
    assert_eq!(form.spoken(Field::Fonso), "Fonso: Ada");
    assert_eq!(form.spoken(Field::Computer), "Computer: Studio");
    assert_eq!(form.spoken(Field::Method), "Send with: Gmail");
    assert_eq!(
        form.spoken(Field::From),
        "From: ana@work.example, Unknown connection \u{b7} Connection ID: gmail-conn-7f3a"
    );
    assert_eq!(form.spoken(Field::To), "To: Anyone at this domain");
    assert!(pick_row(&mut form, Field::From, 2));
    assert_eq!(form.spoken(Field::From), "From: All enabled addresses (2)");
}

/// Printing the form, any menu row, what a field shows, Included, the
/// sentence or a review while debugging shows no address, account,
/// connection, connection name or recipient, though each is drawn whole.
#[test]
fn printed_state_keeps_accounts_and_recipients_out() {
    let private = [
        "zq-private-address@zq-private.example",
        "zq-private-connection",
        "zq-private-credential",
        "zq-private-account",
        "zq-private-name",
        "zq-private-recipient",
        "zq-private-domain",
        "zq-private-second@zq-private.example",
    ];
    let senders = vec![
        Sender {
            account: EmailAccount::Gmail {
                connection_id: private[1].into(),
                address: private[0].into(),
                credential_id: private[2].into(),
                account_id: private[3].into(),
            },
            name: Some(private[4].into()),
        },
        gmail(private[0], "zq-private-connection-2", private[3], None),
    ];
    let mut printed = Vec::new();
    fn print_menus(form: &Form, printed: &mut Vec<String>) {
        printed.push(format!("{form:?}"));
        for field in Field::ALL {
            printed.push(format!("{:?}", form.shown(field)));
            for row in form.choices(field) {
                printed.push(format!("{row:?}"));
                printed.push(format!("{:?}", row.shown));
            }
        }
        printed.push(format!("{:?}", form.included()));
    }

    let mut form = filled(senders.clone(), 1, 0, ToPick::Exact);
    let typed = format!("{}@x.example", private[5]);
    let review = form.review(&typed).unwrap();
    // The words are all there to draw; only printing leaves them out.
    assert_eq!(
        bold(&review.summary)[0],
        format!("{} ({})", private[0], private[4])
    );
    assert_eq!(
        form.spoken(Field::From),
        format!("From: {}, {}", private[0], private[4])
    );
    printed.push(format!("{review:?}"));
    printed.push(format!("{:?}", review.summary));
    printed.push(format!("{:?}", form.summary(&typed)));
    printed.push(format!("{:?}", Senders::read(senders)));
    print_menus(&form, &mut printed);
    // Every address at once, each over its connection's line.
    pick_row(&mut form, Field::From, 2);
    assert!(matches!(form.included(), Some(Included::Pairs(_))));
    print_menus(&form, &mut printed);
    // A domain, and two addresses on one line.
    let two = vec![
        gmail(private[0], private[1], private[3], Some(private[4])),
        gmail(private[7], "zq-private-connection-2", private[3], None),
    ];
    let form = filled(two, 1, 2, ToPick::Domain);
    assert!(matches!(form.included(), Some(Included::Line(_))));
    let domain = format!("{}.example", private[6]);
    let summary = form.summary(&domain).unwrap();
    assert_eq!(bold(&summary)[1], format!("anyone at {domain}"));
    printed.push(format!("{summary:?}"));
    printed.push(format!("{:?}", form.review(&domain)));
    print_menus(&form, &mut printed);

    assert!(printed.len() > 40);
    for text in printed {
        for secret in private {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}

/// A row of the From menu chooses only on the computer and way of sending
/// whose menu drew it: the same addresses offered on another computer are
/// chosen afresh there, and the rule then names that computer. A row of
/// the Send with menu likewise belongs to its computer.
#[test]
fn a_row_drawn_for_another_computer_chooses_nothing() {
    for at in [0, 2] {
        let mut both = offer(one_connection());
        both.computers[1].methods[0].senders = Senders::read(one_connection());
        let mut form = Form::new(both);
        pick_row(&mut form, Field::Fonso, 0);
        pick_row(&mut form, Field::Computer, 0);
        assert!(pick_row(&mut form, Field::Method, 1));
        pick_to(&mut form, ToPick::Anyone);
        let stale = form.choices(Field::From)[at].clone();
        let stale_method = form.choices(Field::Method)[1].clone();
        // Once with the row chosen on Studio, once only drawn there.
        for chosen_first in [true, false] {
            let mut form = form.clone();
            if chosen_first {
                assert!(form.pick(&stale));
                assert_eq!(form.review("").unwrap().computer, STUDIO);
            }
            assert!(pick_row(&mut form, Field::Computer, 1));
            assert!(!form.pick(&stale_method), "Send with drawn on Studio");
            assert_eq!(form.shown(Field::Method), None);
            assert!(pick_row(&mut form, Field::Method, 0));

            let fresh = form.choices(Field::From)[at].clone();
            assert_eq!(fresh.shown, stale.shown, "drawn alike on both computers");
            assert!(!form.pick(&stale), "row {at} drawn on Studio");
            assert_eq!(form.shown(Field::From), None);
            assert_eq!(form.review(""), None);

            assert!(form.pick(&fresh));
            let review = form.review("").unwrap();
            assert_eq!(review.computer, PORTABLE);
            let accounts: Vec<_> = one_connection()
                .into_iter()
                .map(|sender| sender.account)
                .collect();
            let expected = if at == 2 {
                &accounts[..]
            } else {
                &accounts[..1]
            };
            assert_eq!(review.accounts, expected);
            assert!(sentence(&review.summary).contains(" on Portable from "));
        }
    }
}

/// Every row of one From menu shares the one list of addresses its choice
/// holds, rather than a copy each; a menu drawn again holds an equal list,
/// so its rows are the same rows.
#[test]
fn a_menu_shares_one_list_of_addresses() {
    let form = filled(numbered(16), 1, 0, ToPick::Anyone);
    let lists = |rows: &[Choice]| -> Vec<Arc<[Offered]>> {
        rows.iter()
            .map(|row| match &row.key {
                Key::From(pick) => Arc::clone(&pick.offered),
                other => panic!("a From row holds {other:?}"),
            })
            .collect()
    };
    let first = form.choices(Field::From);
    assert_eq!(first.len(), 17);
    let shared = lists(&first);
    assert!(shared.iter().all(|list| Arc::ptr_eq(list, &shared[0])));
    let again = form.choices(Field::From);
    assert!(!Arc::ptr_eq(&lists(&again)[0], &shared[0]));
    assert_eq!(first, again);
}

/// A save refused because an account it was to send from changed reads the
/// accounts' own line, in the danger ink above the line about saving, and
/// names nothing the refusal said.
#[test]
fn a_changed_account_reads_its_own_line() {
    assert_eq!(
        refused_line(&EmailRefusal::ScopeChanged, "anyone@private.example"),
        Some(AddLine::Danger(
            "The accounts you can send from changed. Choose a From address again.".into()
        ))
    );
}

/// Any other refusal reads as a rule on a connection reads it: a public
/// mail domain names the domain sent under its field, and a declined check
/// keeps its own words, which Connection rules shows unchanged.
#[test]
fn other_refusals_keep_the_connection_rules_words() {
    use crate::wire::connection_rules::Refusal;
    assert_eq!(
        refused_line(&EmailRefusal::Rule(Refusal::PublicMailDomain), "gmail.com"),
        Some(AddLine::Field(
            "Many people share gmail.com, so only an exact address can be allowed.".into()
        ))
    );
    for refusal in [Refusal::Declined, Refusal::Other, Refusal::NotATarget] {
        assert_eq!(
            refused_line(&EmailRefusal::Rule(refusal.clone()), "a@b.example"),
            add_line(&Err(refusal), Some("email"), "a@b.example")
        );
    }
}

/// A save whose answer was lost says it couldn't be confirmed and where to
/// look, with a curly apostrophe, and its form's Cancel is named Close.
#[test]
fn an_unconfirmed_save_says_where_to_look_and_closes_with_close() {
    assert_eq!(
        NOT_CONFIRMED,
        "Alfonso couldn\u{2019}t confirm whether the rule was saved. Look for it in Permissions."
    );
    assert_eq!(CLOSE, "Close");
    assert_eq!(CANCEL, "Cancel");
}
