use super::*;

/// Names one thing by one id.
struct One(Thing, &'static str, &'static str);

impl Names for One {
    fn name(&self, thing: Thing, target: &str) -> Option<String> {
        (thing == self.0 && names(target, self.1)).then(|| self.2.to_owned())
    }
}

struct Nobody;

impl Names for Nobody {
    fn name(&self, _: Thing, _: &str) -> Option<String> {
        None
    }
}

fn operation(kind: &'static str, target: &str, choice: &str) -> Operation {
    Operation {
        kind,
        target: target.into(),
        choice: choice.into(),
    }
}

fn says(operation: Operation, names: &dyn Names) -> String {
    sentence(&[operation], names).expect("the kind has words")
}

#[test]
fn automation_controls_keep_the_service_operation_names() {
    for (kind, words) in [
        ("flow.uninstall", "Uninstall an automation"),
        ("flow.disable", "Pause an automation"),
        ("flow.enable", "Resume an automation"),
    ] {
        assert_eq!(says(operation(kind, "sample", ""), &Nobody), words);
    }
}

#[test]
fn flows_restore_screen_reader_check_names_the_choice() {
    for (choice, sentence) in [
        ("switch_back_on", "Switch the reviewed automations back on"),
        ("keep_all_off", "Keep the reviewed automations off"),
    ] {
        assert_eq!(
            says(operation("flow.restore_resume", "sample", choice), &Nobody),
            sentence
        );
    }
}

#[test]
fn a_line_says_what_was_pressed_with_the_name_the_app_shows() {
    let box_ = One(Thing::Computer, "ab12", "Build box");
    assert_eq!(
        says(operation("callosum.unpair", "ab12", "unpair"), &box_),
        "Unpair Build box"
    );
    // Unpaired with the phones it added: the computer is the first named.
    assert_eq!(
        says(operation("callosum.unpair", "ab12/cd34", "unpair"), &box_),
        "Unpair Build box"
    );
    assert_eq!(
        says(operation("callosum.unpair", "ab129", "unpair"), &box_),
        "Unpair a computer",
        "a longer id is another computer"
    );
    let air = One(Thing::Request, "request-1", "MacBook Air");
    let answer = |choice| operation("callosum.device_approval_answer", "request-1", choice);
    assert_eq!(says(answer("Approve"), &air), "Approve MacBook Air");
    assert_eq!(says(answer("Cancel"), &air), "Cancel MacBook Air");
    assert_eq!(
        says(answer("Cancel"), &Nobody),
        "Cancel a device\u{2019}s request"
    );
    let edits = r#"{"module":"m","base":1,"edits":[{"a":1},{"b":2},{"c":3}]}"#;
    assert_eq!(
        says(operation("config.plan", edits, ""), &Nobody),
        "Save 3 settings"
    );
    assert_eq!(
        says(operation("config.plan", "", r#"{"edits":[{}]}"#), &Nobody),
        "Save 1 setting"
    );
    assert_eq!(
        says(operation("config.plan", "server", "x"), &Nobody),
        "Save the settings"
    );
}

/// An answer says which way it goes, and never repeats words that may be
/// somebody's own.
#[test]
fn an_answer_says_its_way_and_repeats_no_text() {
    let ask = |choice| says(operation("ask.answer", "ask_1", choice), &Nobody);
    assert_eq!(ask("Allow once"), "Allow a request");
    assert_eq!(ask("Don\u{2019}t allow"), "Decline a request");
    assert_eq!(ask("Decline"), "Decline a request");
    let approve = r#"{"method":"ask.persist_answer","params":{"answer":"Approve"}}"#;
    assert_eq!(
        says(operation("ask.persist_answer", "ask_1", approve), &Nobody),
        "Approve the proposal shown"
    );
    assert_eq!(ask("Ship it, my password is x"), "Send the selected answer");
}

#[test]
fn one_press_with_several_operations_names_their_number() {
    let read = |id| operation("notice.read", id, "");
    let ids: Vec<String> = (0..12).map(|id| id.to_string()).collect();
    let twelve: Vec<_> = ids.iter().map(|id| read(id)).collect();
    assert_eq!(
        sentence(&twelve, &Nobody).unwrap(),
        "Mark 12 notices as read"
    );
    let mixed = [read("1"), operation("notice.dismiss", "2", "")];
    assert_eq!(
        sentence(&mixed, &Nobody).unwrap(),
        "Mark a notice as read, and 1 more change"
    );
    assert_eq!(sentence(&[], &Nobody), None);
    let unknown = [read("1"), operation("no.such_kind", "2", "")];
    assert_eq!(sentence(&unknown, &Nobody), None);
}

/// A name is another person's or computer's to choose. It can't make the
/// line longer than the service takes, break it or turn its direction.
#[test]
fn a_name_cannot_take_the_line_over() {
    struct Long;
    impl Names for Long {
        fn name(&self, _: Thing, _: &str) -> Option<String> {
            Some(format!("A\n\u{202e}B\u{0007}  {}", "n".repeat(500)))
        }
    }
    let line = says(operation("callosum.unpair", "ab12", ""), &Long);
    assert!(line.starts_with("Unpair A B nnn"), "{line}");
    assert!(line.chars().count() <= "Unpair ".len() + 60, "{line}");
    struct Blank;
    impl Names for Blank {
        fn name(&self, _: Thing, _: &str) -> Option<String> {
            Some(" \u{200b} ".into())
        }
    }
    assert_eq!(
        says(operation("callosum.unpair", "ab12", ""), &Blank),
        "Unpair a computer"
    );
}

/// What is asked about only with a connection needs its words too.
#[test]
fn every_exception_that_can_be_asked_about_has_its_line() {
    for row in unasked::WITHOUT_CONNECTION {
        assert!(covers(row.kind), "{}", row.kind);
        assert!(sentence(&[operation(row.kind, "", "")], &Nobody).is_some());
    }
    for row in unasked::VERIFIES.iter().chain(unasked::THIS_APP) {
        assert!(covers(row.kind), "{}", row.kind);
    }
    assert!(!covers("no.such_kind"));
    assert!(covers("account.sign_in_second"));
    assert_eq!(
        says(operation("account.sign_in_second", "GitHub", ""), &Nobody),
        "Open a second account"
    );
}

/// Every kind written out in the sources of the app and its rules has its
/// line or its exception. Kinds that come from a request's own name aren't
/// written out, so the app's development build checks each at its press as
/// well (`source::screen_reader`).
#[test]
fn every_kind_written_out_in_the_sources_has_its_line() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut folders = vec![root.join("src"), root.join("crates")];
    let mut found = 0;
    let mut without = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let test = name.contains("test") || name.contains("scenes") || name == "below";
            if test || name == "gate" || name == "target" {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if !name.ends_with(".rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            // Tests written into the same file come last in it.
            let source = source.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
            for operation in source.split("Operation {").skip(1) {
                let fields = operation.split('}').next().unwrap();
                let Some((_, kind)) = fields.split_once("kind: \"") else {
                    continue;
                };
                let kind = kind.split('"').next().unwrap();
                if kind.is_empty() {
                    continue;
                }
                found += 1;
                if !covers(kind.to_owned().leak()) {
                    without.push(format!("{kind} in {}", path.display()));
                }
            }
        }
    }
    assert!(found > 40, "found only {found}: the scan is broken");
    assert!(without.is_empty(), "no words for: {without:#?}");
}
