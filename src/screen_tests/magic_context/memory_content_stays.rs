use super::*;

#[derive(Clone, Copy, Debug)]
enum Choice {
    Search,
    Status,
    Category,
}

impl Choice {
    fn reads(self, op: Op, params: &Value) -> bool {
        op == Op::McMemoriesPage
            && match self {
                Self::Search => params["text"] == "no match",
                Self::Status => params["status"] == "all",
                Self::Category => params["category"] == "swe:naming",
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
            Self::Category => {
                pick_category(rt, "swe:naming");
            }
        }
    }
}

fn pick_category(rt: &mut Runtime<App>, category: &str) {
    use alfonso_core::magic_context::category_words;

    tab_to(rt, "mc-category");
    key(rt, Key::Enter);
    until(rt, |rt| menu_row(rt).is_some());
    let expected = category_words(category);
    for _ in 0..15 {
        if menu_row(rt).as_deref() == Some(expected.as_str()) {
            break;
        }
        key(rt, Key::Down);
    }
    assert_eq!(menu_row(rt).as_deref(), Some(expected.as_str()));
    key(rt, Key::Enter);
}

#[test]
fn memory_category_geometry_with_its_answer_held() {
    use super::edits::{KIND, long_list};

    let active = Rc::new(std::cell::Cell::new(false));
    let seen = Rc::new(std::cell::Cell::new(false));
    let (pick, reading) = (active.clone(), seen.clone());
    let (mut rt, _) = window_replies(move |op, params| {
        let body = long_list(op, params, 100)?;
        if !pick.get() || !Choice::Category.reads(op, params) {
            return Some(body);
        }
        reading.set(true);
        let mut reply: Value = serde_json::from_slice(&body).unwrap();
        reply["result"]["memories"] = serde_json::json!([]);
        Some(serde_json::to_vec(&reply).unwrap())
    });
    project(&mut rt);
    pick_category(&mut rt, KIND);
    until(&mut rt, |rt| {
        rt.state
            .windows
            .first()
            .magic
            .memories
            .key()
            .category
            .as_deref()
            == Some(KIND)
    });
    let before = cards(&rt);
    assert!(before.len() > 2);
    active.set(true);
    rt.update(|s, _| {
        // The probe needs a category that doesn't have an answer already.
        let mut old = s.windows.first().magic.memories.key().clone();
        old.category = Some("swe:naming".into());
        s.data.magic_context.pages.unmount(&old);
        source::hold_answers(s, |op, params| Choice::Category.reads(op, params));
    });
    Choice::Category.pick(&mut rt);
    until(&mut rt, |_| seen.get());
    for _ in 0..66 {
        rt.frame(1. / 60.);
    }
    assert_eq!(cards(&rt), before);
    assert_eq!(drawn(&rt, "mc-memories").opacity, 0.55);
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| {
        rt.state.windows.first().magic.memory_filter.is_none()
    });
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
fn scrolled_memory_geometry_with_its_refresh_held() {
    use super::edits::{KIND, long_list};

    let active = Rc::new(std::cell::Cell::new(false));
    let seen = Rc::new(std::cell::Cell::new(false));
    let (refresh, reading) = (active.clone(), seen.clone());
    let page = |op, params: &Value| op == Op::McMemoriesPage && params["category"] == KIND;
    let (mut rt, _) = window_replies(move |op, params| {
        let body = long_list(op, params, 100)?;
        if !refresh.get() || !page(op, params) {
            return Some(body);
        }
        reading.set(true);
        let mut reply: Value = serde_json::from_slice(&body).unwrap();
        for memory in reply["result"]["memories"].as_array_mut().unwrap() {
            memory["content"] = "The refresh answered with changed words".into();
        }
        Some(serde_json::to_vec(&reply).unwrap())
    });
    project(&mut rt);
    rt.update(|_, tx| tx.scroll_to_y("mc-memories", 600.));
    until(&mut rt, |rt| {
        rect_of(rt, "mc-memory-2").is_none() && !cards(rt).is_empty()
    });
    let before = cards(&rt);
    active.set(true);
    rt.update(|s, _| {
        source::hold_answers(s, page);
        source::memories_changed(s, "pj-atlas");
    });
    until(&mut rt, |_| seen.get());
    for _ in 0..66 {
        rt.frame(1. / 60.);
    }
    assert_eq!(cards(&rt), before);
    assert_eq!(drawn(&rt, "mc-memories").opacity, 1.);
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| {
        cards(rt)
            .iter()
            .any(|(_, _, text)| text.as_deref() == Some("The refresh answered with changed words"))
    });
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
