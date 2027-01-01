use super::*;

#[derive(Clone, Copy, Debug)]
enum Choice {
    Search,
    Status,
}

impl Choice {
    fn reads(self, op: Op, params: &Value) -> bool {
        op == Op::McMemoriesPage
            && match self {
                Self::Search => params["text"] == "no match",
                Self::Status => params["status"] == "all",
            }
    }

    fn pick(self, rt: &mut Runtime<App>) {
        match self {
            Self::Search => {
                tab_to(rt, "mc-search");
                key(rt, Key::Text("no match".into()));
            }
            Self::Status => {
                tab_to(rt, "mc-memory-status");
                key(rt, Key::Enter);
                until(rt, |rt| menu_row(rt).as_deref() == Some("Live"));
                key(rt, Key::Down);
                key(rt, Key::Down);
                key(rt, Key::Enter);
            }
        }
    }
}

type Geometry = Vec<(String, [f32; 4], Option<String>)>;

fn cards(rt: &Runtime<App>) -> Geometry {
    let elements = rt.elements();
    let path = &elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("mc-memories"))
        .unwrap()
        .path;
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(path) && e.path.contains("slot-mc-memory-"))
        .filter(|e| e.key.is_some() || e.text.is_some())
        .map(|e| (e.path.clone(), e.rect, e.text.clone()))
        .collect()
}

#[test]
fn memory_search_and_status_keep_the_cards_until_their_answers() {
    for choice in [Choice::Search, Choice::Status] {
        let asked = Rc::new(std::cell::Cell::new(false));
        let log = asked.clone();
        let (mut rt, _) = window_replies(move |op, params| {
            let body = source::recorded_call(op, params)?;
            if !choice.reads(op, params) {
                return Some(body);
            }
            log.set(true);
            let mut body: Value = serde_json::from_slice(&body).unwrap();
            body["result"]["memories"] = serde_json::json!([]);
            Some(serde_json::to_vec(&body).unwrap())
        });
        project(&mut rt);
        let before = cards(&rt);
        assert!(before.len() > 2, "{choice:?} must start with real cards");
        rt.update(move |s, _| source::hold_answers(s, move |op, params| choice.reads(op, params)));
        choice.pick(&mut rt);
        until(&mut rt, |_| asked.get());
        until(&mut rt, |rt| drawn(rt, "mc-memories").opacity == 0.55);
        assert_eq!(
            cards(&rt),
            before,
            "{choice:?}: only opacity changes while the answer is held"
        );
        rt.update(|s, _| source::release_held(s));
        until(&mut rt, |rt| {
            cards(rt).is_empty() && drawn(rt, "mc-memories").opacity == 1.
        });
        crate::screen_tests::settle(&mut rt, 3);
        assert!(cards(&rt).is_empty());
    }
}
