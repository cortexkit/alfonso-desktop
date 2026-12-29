//! What the tab shows of the page and of an answer.

use alfonso_core::panes::settings::routing_page::simulation::EXAMPLES;

use super::*;

fn runs_out(reply: &str, then: Option<Value>) -> Vec<String> {
    let mut answer = sample(reply);
    if let Some(then) = then {
        answer["if_plan_runs_out"] = then;
    }
    let mut rt = on_tab(read());
    answered(&mut rt, &answer);
    let said = rt.elements().into_iter().filter_map(|e| e.text);
    said.filter(|text| text.contains("runs out"))
        .map(|text| text.to_string())
        .collect()
}

#[test]
fn the_tab_shows_the_job_who_gets_it_and_why() {
    let mut rt = on_tab(read());
    // Until the first answer the job stands with a dash for who gets it.
    assert!(says(&rt, words::WHO_WOULD) && says(&rt, words::ROUTING_PICKS));
    assert!(!says(&rt, words::WHY));
    let asked = answered(&mut rt, &sample(SIMULATE));
    assert_eq!(asked, sample(REQUEST)["params"]);

    for said in [
        "OpenAI, Personal sign-in. It is the cheapest model that is good enough and has quota.",
        words::NEXT_IN_LINE,
        words::MAP_ABOUT,
        words::PRETEND,
        words::WHY_ABOUT,
    ] {
        assert!(says(&rt, said), "{said}");
    }
    hears(&rt, "Task: Delegated work");
    hears(&rt, "Routing picks: GPT-6.2 Sol (OpenAI)");
    for example in EXAMPLES {
        hears(&rt, example.name);
    }
    for plan in ["anthropic", "openai"] {
        assert!(works(&rt, &part(&rt, &plan_part(plan))), "{plan}");
    }
    // A plan that really is out can't be put back by pretending, and a key
    // that is paid for by use has no quota.
    hears(&rt, "xAI · really is");
    assert!(!works(&rt, &part(&rt, &plan_part("xai"))));
    assert!(!draws(&rt, &part(&rt, &plan_part("openai-platform"))));

    for title in words::WHY_COLUMNS {
        hears(&rt, title);
    }
    for cell in [
        "Grok 4.7",
        "IQ: no, up to 42",
        "EQ: yes, up to 43",
        "Has quota: no, Out of quota",
        "Routing picks: GPT-6.2 Sol (OpenAI)",
        "IQ: yes, up to 74",
        "Has quota: yes",
        "Quota it uses: 27%",
        "Quota it uses: 100%, stronger than needed",
    ] {
        hears(&rt, cell);
    }
}

#[test]
fn the_list_holds_every_task_and_part_but_the_chats() {
    let child = "prefrontal.athena.synthesizer";
    let mut page = sample(PAGE);
    let mut part_of = page["tasks"][2].clone();
    part_of["id"] = json!(child);
    part_of["title"] = json!("Summary writer");
    page["tasks"][4]["children"] = json!([part_of]);
    for list in ["plans", "models"] {
        for row in page[list].as_array_mut().unwrap() {
            row["tasks"][child] = row["tasks"][ATHENA].clone();
        }
    }
    let mut rt = unread();
    answer(&mut rt, &page);
    let mut rt = on_tab(rt);
    answered(&mut rt, &sample(SIMULATE));
    let picker = part(&rt, TASK);
    click_on(&mut rt, &picker);
    let listed: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitemradio")
        .filter_map(|e| Some(e.label?.to_string()))
        .collect();
    assert_eq!(
        listed,
        [
            "example.untitled",
            "Delegated work",
            "Quick lookups",
            "Research",
            "Summary writer",
            "Chat summaries"
        ]
    );
    push(&mut rt, Key::Escape);
    assert_eq!(focused(&rt), Some(picker));
    pick_task(&mut rt, "Summary writer");
    let (.., asked) = one_job(&mut rt);
    assert_eq!(asked["task"], child);
    hears(&rt, "Task: Summary writer");
    assert!(
        !says(&rt, words::WHY),
        "the last answer is about another task"
    );
}

/// A page that doesn't have the delegated work starts with the first task
/// it lists, and one that loses the picked task goes back there.
#[test]
fn the_tab_starts_with_a_task_the_page_has() {
    let decoded = |page: &Value| wire::decoded(page);
    let page = decoded(&sample(PAGE));
    let mut view = View::default();
    assert_eq!(view.task(&page), Some(MASON));
    view.task = Some(SUMMARY.into());
    assert_eq!(view.task(&page), Some(SUMMARY));
    for gone in ["gone", HEAD] {
        view.task = Some(gone.into());
        assert_eq!(view.task(&page), Some(MASON), "{gone}");
    }
    let mut without = sample(PAGE);
    let tasks = without["tasks"].as_array_mut().unwrap();
    tasks.retain(|task| task["id"] != MASON);
    assert_eq!(view.task(&decoded(&without)), Some("example.untitled"));
    let tasks = without["tasks"].as_array_mut().unwrap();
    tasks.retain(|task| task["id"] == HEAD);
    assert_eq!(view.task(&decoded(&without)), None);
    assert_eq!(view.job(Some(&decoded(&without))), None);
    assert_eq!(view.job(None), None);
}

#[test]
fn reviewers_stand_and_nothing_is_asked() {
    let mut rt = shown_tab();
    pick_task(&mut rt, "Research");
    assert_eq!(jobs(&mut rt), []);
    assert!(says(&rt, words::REVIEWERS_NOW) && says(&rt, words::REVIEWERS_FIXED));
    for seat in ["Claude Opus 5.6", "GPT-6.3 Astra", words::EMPTY_SEAT] {
        hears(&rt, seat);
    }
    assert!(says(
        &rt,
        "No other maker has an allowed model that is good enough and has quota."
    ));
    for control in [
        Scale::Iq.part(),
        Scale::Eq.part(),
        MAP,
        &example_part(0),
        &plan_part("anthropic"),
    ] {
        assert!(!draws(&rt, &part(&rt, control)), "{control}");
    }
    assert!(!says(&rt, words::PRETEND) && !says(&rt, words::WHY));
    // Another task can be picked again.
    pick_task(&mut rt, "Delegated work");
    assert_eq!(one_job(&mut rt).2["task"], MASON);
}

/// A slider stands only for a scale that counts, and a task with an order
/// says that a check of the other one isn't made.
#[test]
fn only_the_scales_that_count_have_a_slider() {
    let ordered = |applies: Value, map: bool| {
        let mut rt = shown_tab();
        pick_task(&mut rt, "Chat summaries");
        let mut reply = sample(SIMULATE);
        reply["applies"] = applies;
        reply["pick"]["why"] = json!("first_in_order");
        if !map {
            reply["map"] = Value::Null;
        }
        assert_eq!(answered(&mut rt, &reply)["task"], SUMMARY);
        rt
    };
    let sliders =
        |rt: &Runtime<App>| [Scale::Iq, Scale::Eq].map(|scale| draws(rt, &part(rt, scale.part())));

    let rt = ordered(json!({"iq": false, "eq": false}), false);
    assert_eq!(sliders(&rt), [false, false]);
    assert!(says(&rt, words::ORDER_DECIDES) && says(&rt, words::WHY_ORDER_ABOUT));
    assert!(!draws(&rt, &part(&rt, &example_part(0))) && !draws(&rt, &part(&rt, MAP)));
    for cell in ["IQ: Not used", "EQ: Not used"] {
        hears(&rt, cell);
    }
    hears(&rt, "Routing picks: 2. GPT-6.2 Sol (OpenAI)");

    let rt = ordered(json!({"iq": true, "eq": false}), true);
    assert_eq!(sliders(&rt), [true, false]);
    assert!(!says(&rt, words::ORDER_DECIDES));
    assert!(draws(&rt, &part(&rt, &example_part(0))) && draws(&rt, &part(&rt, MAP)));
    hears(&rt, "IQ: yes, up to 74");
    hears(&rt, "EQ: Not used");
}

/// Every cell is drawn once, by the pick routing served for it.
#[test]
fn the_map_is_drawn_from_the_served_cells() {
    for text in [SIMULATE, OUT] {
        let mut reply = sample(text);
        // One cell against all those round it.
        reply["map"]["cells"][3][2] = json!(1);
        let reply = simulation_reply(reply.to_string().as_bytes()).unwrap();
        let map = MapView::of(&reply).unwrap();
        let blocks = super::map::blocks(map);
        assert!(blocks.len() < 21, "{} blocks", blocks.len());
        for up in 0..21 {
            for across in 0..21 {
                let mut here = blocks
                    .iter()
                    .filter(|block| block.across.contains(&across) && block.up.contains(&up));
                assert_eq!(here.next().unwrap().model, map.at(across, up));
                assert_eq!(here.next(), None);
            }
        }
    }
}

#[test]
fn the_key_names_every_model_and_the_hatching() {
    let rt = shown_tab();
    let named = |rt: &Runtime<App>, name: &str| {
        let [x, y, w, h] = rect_of(rt, &part(rt, MAP)).unwrap();
        rt.elements().iter().any(|e| {
            // Under the map, not beside it or in the table below both.
            let [left, top, ..] = e.rect;
            e.text.as_deref() == Some(name)
                && (x..x + w).contains(&left)
                && (y + h..y + h + 120.).contains(&top)
        })
    };
    for model in ["GPT-6.1 Terra", SOL, "Claude Opus 5.6"] {
        assert!(named(&rt, model), "{model}");
    }
    assert!(!named(&rt, words::NO_MODEL));

    let mut rt = on_tab(read());
    answered(&mut rt, &sample(OUT));
    assert!(named(&rt, words::NO_MODEL) && !named(&rt, "Claude Opus 5.6"));
    hears(&rt, "Routing picks: No model");
    assert!(says(
        &rt,
        "Every model that is good enough is out of quota. The job waits until one has quota again. \
         If nobody can say when, it stops and says why."
    ));
    assert!(!says(&rt, words::NEXT_IN_LINE));
    hears(&rt, "Has quota: no, Out of quota in this test");
}

#[test]
fn who_gets_it_when_the_plan_runs_out_is_said_only_beside_a_pick() {
    let opus =
        json!({"model": "anthropic/claude-opus-5-6", "variant": "high", "plan": "anthropic"});
    assert_eq!(runs_out(SIMULATE, None), Vec::<String>::new());
    assert_eq!(
        runs_out(SIMULATE, Some(opus.clone())),
        ["If OpenAI runs out: Claude Opus 5.6."]
    );
    assert_eq!(
        runs_out(SIMULATE, Some(Value::Null)),
        [
            "If OpenAI runs out: the job waits until there is quota again. If nobody can say when, \
             it stops and says why."
        ]
    );
    for then in [None, Some(Value::Null), Some(opus)] {
        assert_eq!(runs_out(OUT, then), Vec::<String>::new());
    }
}

#[test]
fn the_tab_stands_with_the_withdrawn_catalog() {
    let page = sample(WITHDRAWN);
    let mut rt = unread();
    answer(&mut rt, &page);
    let mut rt = on_tab(rt);
    let mut reply = sample(OUT);
    reply["catalog"] = page["catalog"].clone();
    reply["refused"]["code"] = json!("catalog_withdrawn");
    reply["applies"] = json!({"iq": false, "eq": false});
    reply["candidates"] = json!([]);
    reply["map"] = Value::Null;
    let asked = answered(&mut rt, &reply);
    assert_eq!(asked["base"], page["base"]);
    hears(&rt, "Routing picks: No model");
    assert!(says(&rt, words::CATALOG_WITHDRAWN));
    assert!(!says(&rt, words::WHY) && !draws(&rt, &part(&rt, MAP)));
    pick_task(&mut rt, "Research");
    assert!(says(&rt, words::REVIEWERS_NOW) && says(&rt, words::CATALOG_WITHDRAWN));
}
