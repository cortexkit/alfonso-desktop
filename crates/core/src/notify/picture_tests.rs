use super::*;

#[test]
fn an_ask_and_its_updates_picture_the_filer_still_in_the_fleet() {
    let mut model = Model::sample(0);
    let mut ask = model.asks[0].clone();
    ask.kind = AskKind::Ask;
    ask.agent = model.agents[0].id.clone();
    let picture =
        |model: &Model| pictured_alfonso(model, PictureFor::Ask(&ask)).map(|a| a.id.clone());
    assert_eq!(picture(&model).as_deref(), Some(ask.agent.as_str()));
    model.agents.remove(0);
    assert_eq!(picture(&model), None);
}

#[test]
fn an_approval_pictures_the_named_alfonso_not_a_card_that_names_nobody() {
    let model = Model::sample(0);
    let mut card = model.asks[0].clone();
    card.kind = AskKind::Approval;
    card.agent = model.agents[1].id.clone();
    assert_eq!(
        pictured_alfonso(&model, PictureFor::Ask(&card)).map(|a| a.id.as_str()),
        Some(card.agent.as_str())
    );
    for id in ["", "not-in-the-fleet"] {
        card.agent = id.into();
        assert!(pictured_alfonso(&model, PictureFor::Ask(&card)).is_none());
    }
}

#[test]
fn a_notice_pictures_its_agent_or_flow_author_but_not_the_system() {
    let model = Model::sample(0);
    let id = &model.agents[0].id;
    let mut sender = Sender {
        kind: "agent".into(),
        id: id.clone(),
        name: "A display name need not be unique".into(),
        subject: None,
    };
    let picture =
        |sender: &Sender| pictured_alfonso(&model, PictureFor::Notice(sender)).map(|a| &a.id);
    assert_eq!(picture(&sender), Some(id));
    sender.kind = "flow".into();
    assert_eq!(picture(&sender), None, "the flow id is not a Fonso id");
    sender.subject = Some(id.clone());
    assert_eq!(picture(&sender), Some(id));
    sender.kind = "system".into();
    sender.subject = None;
    assert_eq!(picture(&sender), None, "a system id is not a Fonso id");
}
