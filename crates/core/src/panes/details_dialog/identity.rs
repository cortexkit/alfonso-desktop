use super::{AvatarPicker, Operation, Rename, wire};
use wire::{Avatar, AvatarChanged, Failure, Renamed, Request};

pub const RENAME_AND_SET_AVATAR: &str = "agent.rename_and_set_avatar";
pub const NAME_SAVED: &str = "The name was saved.";

#[derive(Default)]
pub struct IdentityEdit {
    pub name: Option<Rename>,
    pub avatar: Option<AvatarPicker>,
    saved_name: Option<(String, String)>,
    pub name_saved: bool,
}

impl IdentityEdit {
    pub fn new(name: bool, avatar: Option<AvatarPicker>) -> Self {
        Self {
            name: name.then(Rename::default),
            avatar,
            ..Self::default()
        }
    }

    pub fn sending(&self) -> bool {
        self.name.as_ref().is_some_and(Rename::sending)
            || self.avatar.as_ref().is_some_and(AvatarPicker::sending)
    }

    pub fn current_name<'a>(&'a self, observed: &'a str) -> &'a str {
        // The write's reply can confirm the name before the fleet list reports it.
        self.saved_name
            .as_ref()
            .filter(|(before, _)| before == observed)
            .map_or(observed, |(_, saved)| saved)
    }

    pub fn name_differs(&self, draft: &str, observed: &str) -> bool {
        self.name.is_some() && draft.trim() != self.current_name(observed)
    }

    pub fn changed(&self, draft: &str, observed: &str) -> bool {
        !self.sending()
            && (self.name_differs(draft, observed)
                || self.avatar.as_ref().is_some_and(AvatarPicker::changed))
    }

    pub fn ready(&self, draft: &str, observed: &str, avatar_known: bool) -> bool {
        if self.sending() {
            return false;
        }
        let rename = self.name_differs(draft, observed);
        if rename && !self.name.as_ref().is_some_and(|name| name.enabled(draft)) {
            return false;
        }
        let avatar = self.avatar.as_ref().is_some_and(AvatarPicker::changed);
        if avatar && (!avatar_known || !self.avatar.as_ref().is_some_and(AvatarPicker::enabled)) {
            return false;
        }
        rename || avatar
    }

    pub fn write(
        &self,
        agent: &str,
        draft: &str,
        observed: &str,
        avatar_known: bool,
        key: impl Fn() -> String,
    ) -> Option<IdentityWrite> {
        if !self.ready(draft, observed, avatar_known) {
            return None;
        }
        let name = self
            .name
            .as_ref()
            .filter(|_| self.name_differs(draft, observed))
            .and_then(|rename| rename.request(agent, draft, &key))
            .map(|(_, request)| request);
        let avatar = self
            .avatar
            .as_ref()
            .and_then(|picker| picker.request(agent, key))
            .map(|(_, request)| request);
        Some(IdentityWrite { name, avatar })
    }

    pub fn start(&mut self, draft: &str, write: &IdentityWrite) {
        if let Some((name, request)) = self.name.as_mut().zip(write.name.as_ref()) {
            name.start(draft, request.clone());
            self.name_saved = false;
        }
        if write.name.is_none()
            && let Some((avatar, request)) = self.avatar.as_mut().zip(write.avatar.as_ref())
        {
            avatar.start(request.clone());
        }
    }

    pub fn name_needs_observation(&self, name: &str) -> bool {
        self.saved_name
            .as_ref()
            .is_some_and(|(before, _)| before != name)
            || self
                .name
                .as_ref()
                .is_some_and(|rename| rename.can_reconcile(name))
    }

    pub fn observed_name(&mut self, name: &str) {
        if self
            .saved_name
            .as_ref()
            .is_some_and(|(before, _)| before != name)
        {
            self.saved_name = None;
        }
        if let Some(rename) = &mut self.name {
            rename.reconcile(name);
        }
    }

    pub fn finish_name(&mut self, req: &Request, result: Result<Renamed, Failure>, observed: &str) {
        let Some(rename) = &mut self.name else { return };
        let saved = result
            .as_ref()
            .ok()
            .filter(|reply| renamed_as(req, reply))
            .map(|reply| reply.agent.name.clone());
        if rename.finish(req, result) == Some(true)
            && let Some(saved) = saved
        {
            self.name_saved = true;
            if saved != observed {
                self.saved_name = Some((observed.to_owned(), saved));
            }
        }
    }

    pub fn finish_avatar(
        &mut self,
        req: &Request,
        result: Option<Result<AvatarChanged, Failure>>,
    ) -> Option<Avatar> {
        let avatar = self.avatar.as_mut()?;
        let result = result?;
        if !avatar.sending() {
            avatar.start(req.clone());
        }
        avatar.finish(req, result)
    }

    pub fn clear_cannot_ask(&mut self) -> bool {
        let name = self.name.as_mut().is_some_and(Rename::clear_cannot_ask);
        self.avatar
            .as_mut()
            .is_some_and(AvatarPicker::clear_cannot_ask)
            || name
    }
}

/// Both bodies are fixed by the same press; neither is built from later edits.
pub struct IdentityWrite {
    pub name: Option<Request>,
    pub avatar: Option<Request>,
}

impl IdentityWrite {
    pub fn operation(&self) -> Operation {
        match (&self.name, &self.avatar) {
            (Some(name), Some(avatar)) => {
                let mut operation = name.operation();
                operation.kind = RENAME_AND_SET_AVATAR;
                operation.choice.push('\n');
                operation.choice.push_str(&avatar.operation().choice);
                operation
            }
            (Some(only), None) | (None, Some(only)) => only.operation(),
            (None, None) => unreachable!("an identity write must change something"),
        }
    }
}

pub fn renamed_as(request: &Request, reply: &Renamed) -> bool {
    reply.agent.agent_id == request.agent()
        && request.params()["name"].as_str() == Some(&reply.agent.name)
}

#[cfg(test)]
mod tests;
