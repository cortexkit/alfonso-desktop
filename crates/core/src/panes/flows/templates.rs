use crate::wire::flows::Template;

use super::*;

pub fn template<'a>(held: &'a Flows, id: &str) -> Option<&'a Template> {
    held.templates
        .as_ref()?
        .as_ref()
        .ok()?
        .iter()
        .find(|row| row.name == id)
}

pub fn template_title<'a>(held: &'a Flows, id: &'a str) -> (&'a str, bool) {
    match template(held, id)
        .and_then(|row| row.title.as_deref())
        .filter(|title| !title.is_empty())
    {
        Some(title) => (title, false),
        None => (id, true),
    }
}

/// Who may make a flow from `template`, under the label that asks it.
pub fn template_access(template: &Template) -> Option<String> {
    let makers = template.made_by.as_ref()?;
    if makers.agents == Some(true) {
        return Some("Every Fonso".into());
    }
    let personas = makers.personas.as_deref().unwrap_or_default();
    if personas.is_empty() {
        return Some("No Fonso".into());
    }
    // Each listed persona shows the title Basal sent for it, or its id when
    // Basal sent none or a blank one. Two personas may share a title
    // (`alfonso` and `alfonso-say` are both "Alfonso"); the sentence names
    // that title once.
    let titles = makers.persona_titles.as_ref();
    let mut names = Vec::new();
    for id in personas {
        let name = titles
            .and_then(|titles| titles.get(id.as_str()))
            .map(|title| title.trim())
            .filter(|title| !title.is_empty())
            .unwrap_or(id.as_str());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Some(format!(
        "Every Fonso with the {} persona",
        names.join(" or ")
    ))
}

pub fn templates_unavailable(computer: Option<&str>) -> String {
    format!(
        "Templates aren’t available on {}.",
        computer.unwrap_or("this computer")
    )
}

pub fn template_count(template: &Template) -> String {
    match template.copies {
        Some(0) => "None made".into(),
        Some(n) => format!("{n} made"),
        None => "—".into(),
    }
}

pub fn templates<'a>(held: &'a Flows, query: &str) -> Result<Vec<&'a Template>, Notice<'a>> {
    let rows = match &held.templates {
        Some(Ok(rows)) => rows,
        Some(Err(error)) => return Err(Notice::Failed(error)),
        None => return Err(Notice::Reading),
    };
    let query = query.trim().to_lowercase();
    Ok(rows
        .iter()
        .filter(|template| {
            template
                .title
                .as_deref()
                .unwrap_or(&template.name)
                .to_lowercase()
                .contains(&query)
                || template
                    .purpose
                    .as_ref()
                    .is_some_and(|purpose| purpose.to_lowercase().contains(&query))
        })
        .collect())
}

pub struct TemplateCopy {
    pub id: String,
    pub title: String,
    pub small_title: bool,
    pub avatar: Option<String>,
    pub state: String,
}

pub fn template_copies(
    held: &Flows,
    template: &Template,
    model: &Model,
    at: NameClock,
) -> Result<Vec<TemplateCopy>, Notice<'static>> {
    let rows = overview(held, &None).map_err(|notice| match notice {
        Notice::Failed(_) => Notice::Empty("Couldn’t read this template’s automations."),
        _ => Notice::Reading,
    })?;
    Ok(rows
        .flows
        .iter()
        .filter(|flow| {
            flow.state != "removed" && flow.display.template.as_ref() == Some(&template.name)
        })
        .map(|flow| {
            let (title, small_title) = flow_title(held, flow, at);
            TemplateCopy {
                id: flow.id.clone(),
                title: title.into_owned(),
                small_title,
                avatar: reaches_agent(flow).map(str::to_owned),
                state: display_state(flow, model),
            }
        })
        .collect())
}
