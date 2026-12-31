//! What Nova does in this window for the person, in the ways of their menus, keys and drags.

use crate::{Command, Desk, Hold, Onto, Over, Show, Side, Strip, View, models::models};
use nova_model::{
    Act, PageAnswer, Pick, ThingId, WorkspaceId,
    tools::{Deed, DoHere, Place, short},
};

const LATE: &str = " It is at work with the model it had. The new one counts from the next message on: say so.";

impl Desk {
    /// Does it, and says what stands in the window then: who asked cannot see it.
    pub fn here(&mut self, it: &DoHere) -> PageAnswer {
        let no = self.do_here(it).err();
        let ok = no.is_none();
        let late = it.deed == Deed::Model && it.what.is_some_and(|thing| self.paper(thing).works);
        let stands = || self.stands() + if late { LATE } else { "" };
        PageAnswer { ok, text: no.unwrap_or_else(stands), ..PageAnswer::default() }
    }

    fn do_here(&mut self, it: &DoHere) -> Result<(), String> {
        let (deed, to) = (it.deed, it.to.as_deref());
        let view = match it.place {
            None => it.what.map(View::Thing),
            Some(Place::Inbox) => Some(View::Control),
            Some(Place::Usage) => Some(View::Usage),
            Some(Place::Connections) => Some(View::Connections),
            Some(place) => {
                let over = if place == Place::Find { Over::Find } else { Over::Settings };
                self.put_over(if deed == Deed::Close { Over::Nothing } else { over });
                return Ok(());
            }
        };
        // Where the person lets a service in nobody else closes or puts anything.
        let signs = matches!(self.front(), View::Allow(_)) && self.over() == Over::Nothing;
        if signs
            && (deed == Deed::Close && it.what.is_none() && to.is_none() || matches!(deed, Deed::Beside | Deed::Below))
        {
            return Err("The person signs in there. That is theirs alone.".into());
        }
        let thing = match (deed, view) {
            (Deed::Show, Some(view)) | (Deed::Tab, Some(view @ (View::Control | View::Usage | View::Connections))) => {
                self.go(view);
                return Ok(());
            }
            // Only what is open, and a project that the engine made of a folder.
            (Deed::Show | Deed::Project, None) => return Ok(()),
            (Deed::Close, view) if to.is_some() => return self.shuts_others(view),
            (Deed::Close, Some(view)) => return self.shuts(view),
            // What lies under Nova's talk, or the settings over it.
            (Deed::Close | Deed::Tab, None) => {
                self.run(if deed == Deed::Close { Command::Close } else { Command::New(Strip::Agent) });
                return Ok(());
            }
            (Deed::Beside | Deed::Below, view) => return self.puts_beside(it, view),
            (_, Some(View::Thing(thing))) => thing,
            _ => return Err("Say in `what` which one. show without it says what is open.".into()),
        };
        if self.is_nova(thing) && !matches!(deed, Deed::Tab | Deed::Stop | Deed::Model) {
            return Err("This is Nova itself. It always stays where it is.".into());
        }
        match (deed, to) {
            (Deed::Tab, _) => {
                self.put_down(Hold::Thing(thing), Onto::Strip(None));
                self.go(View::Thing(thing));
            }
            (Deed::Settle | Deed::Back, _) => self.settle(thing, deed == Deed::Settle),
            (Deed::Pin | Deed::Unpin, _) => self.pin(thing, deed == Deed::Pin),
            (Deed::Group, group) => {
                let there =
                    self.own_groups().into_iter().find(|it| group.is_some_and(|to| it.eq_ignore_ascii_case(to)));
                self.put_in_group(thing, there.as_deref().or(group));
            }
            (Deed::Stop, _) if self.paper(thing).works => self.stop(thing),
            (Deed::Stop, _) => return Err("Nothing runs there.".into()),
            (Deed::Rename, Some(name)) => self.rename(thing, name),
            (Deed::Model, Some(words)) => {
                let now = self.pick_of(thing);
                let listed = now.as_ref().map(|it| self.as_listed(self.host_for(thing), it));
                let pick = meant(now, listed, &models(self.agents(thing).unwrap_or_default()), words)?;
                if self.thing(thing).is_none() {
                    self.pick(thing, pick);
                    self.show(Show::Box(thing));
                    return Ok(());
                }
                let slip = self.slip(thing);
                slip.pick = None;
                slip.picked = false;
                self.act(thing.0, Act::Pick { id: thing, pick });
            }
            (_, None) => return Err("This needs `to`.".into()),
            (_, Some(to)) if it.on.is_none() => return Err(format!("There is no project called {to}.")),
            _ => it.on.into_iter().for_each(|project| self.move_to(thing, WorkspaceId(project))),
        }
        Ok(())
    }

    /// Closes it, and the person stays where they were.
    fn shuts(&mut self, view: View) -> Result<(), String> {
        // What stands in a side goes out of it, also while that is hidden.
        if self.places.tab_of(view).is_some_and(|t| t.pane_of(view).is_some_and(|it| !t.tools(it).is_empty())) {
            self.end_tool(view);
            return Ok(());
        }
        let before = self.places.now;
        if !self.places.find(view) && self.front() != view {
            return Err("It is open in no tab.".into());
        }
        self.put_over(Over::Nothing);
        self.run(Command::Close);
        match before {
            Some(tab) if self.places.tab(tab).is_some() => self.places.go(tab),
            None if view != View::Control => self.places.control(),
            _ => {}
        }
        Ok(())
    }

    /// Every tab but the one with this, else but the one in front.
    fn shuts_others(&mut self, view: Option<View>) -> Result<(), String> {
        let stays = match view {
            Some(view) => Some(self.places.tab_of(view).ok_or("It is open in no tab.")?),
            None => self.tab(),
        };
        let stays = stays.map(|tab| tab.id);
        let signs = |id| self.places.tab(id).is_some_and(|it| it.views().iter().any(|it| matches!(it, View::Allow(_))));
        let all = self.tabs().into_iter().map(|tab| tab.id).filter(|tab| Some(*tab) != stays && !signs(*tab));
        let all: Vec<_> = all.collect();
        all.into_iter().for_each(|tab| self.close_tab(tab));
        stays.into_iter().for_each(|tab| self.go_tab(tab));
        Ok(())
    }

    /// Beside or below what `on` says, else what is in front. Of nothing: an empty half.
    fn puts_beside(&mut self, it: &DoHere, view: Option<View>) -> Result<(), String> {
        let side = if it.deed == Deed::Below { Side::Down } else { Side::Right };
        it.on.into_iter().for_each(|on| self.go(View::Thing(ThingId(on))));
        let Some(View::Thing(thing)) = view else {
            self.split(side);
            return Ok(());
        };
        let pane = self.tab().filter(|tab| Some(tab.front()) != view).map(|tab| tab.at);
        self.put_down(Hold::Thing(thing), Onto::Pane(pane.ok_or("Say in `to` what it comes beside.")?, side));
        Ok(())
    }

    fn stands(&self) -> String {
        let name = |view: View| {
            let name = match view {
                View::Control => "the Inbox",
                // Not which service, and nothing of its page.
                View::Allow(_) => "a sign-in of the person",
                _ => self.look(view).name,
            };
            if let View::Thing(it) = view { format!("{name} ({})", short(it.0)) } else { name.into() }
        };
        let front = match self.over() {
            Over::Settings => "Settings".into(),
            Over::Find => "the search".into(),
            Over::Nothing => name(self.front()),
        };
        let inside = |tab: &crate::Tab| tab.views().into_iter().map(name).collect::<Vec<_>>().join(" with ");
        let tabs: Vec<_> = self.places.tabs.iter().map(inside).collect();
        format!("Done. In front: {front}. Tabs: {}.", if tabs.is_empty() { "none".into() } else { tabs.join(", ") })
    }
}

/// "opus high": a model of the program that answers there now, else any, and the one with the least in its name that was
/// not said. Only "high" is about the model that answers now, and without such a word the effort stays as it was.
/// `listed`: the same as `now`, by its line in the list.
pub(crate) fn meant(
    now: Option<Pick>,
    listed: Option<Pick>,
    all: &[crate::Model],
    words: &str,
) -> Result<Pick, String> {
    let words: Vec<_> = words.split([' ', ',']).filter(|it| !it.is_empty()).map(str::to_lowercase).collect();
    let fits = |it: &&crate::Model| {
        let called =
            format!("{} {} {} {}", it.agent, it.program, it.id.as_deref().unwrap_or(""), it.name).to_lowercase();
        words.iter().all(|word| it.efforts.contains(word) || called.contains(word))
    };
    let far = |it: &&crate::Model| {
        let same = listed.as_ref().filter(|now| now.agent == it.agent);
        let other = words.iter().all(|word| it.efforts.contains(word)) && same.is_none_or(|now| now.model != it.id);
        (same.is_none(), other, it.name.split(' ').count())
    };
    let Some(it) = all.iter().filter(fits).min_by_key(far) else {
        let all: Vec<_> = all.iter().map(|it| &*it.name).collect();
        return Err(format!("There is no such model. There are: {}.", all.join(", ")));
    };
    let effort = it.efforts.iter().find(|it| words.contains(it)).cloned();
    let only_effort = words.iter().all(|word| it.efforts.contains(word));
    let same =
        listed.is_some_and(|now| now.agent == it.agent && (now.model == it.id || only_effort && now.model.is_none()));
    let was = now.as_ref().and_then(|now| now.effort.clone()).filter(|was| it.efforts.contains(was));
    // Whoever has the default keeps it: only its effort is another.
    let model = now.filter(|_| same).map_or(it.id.clone(), |now| now.model);
    Ok(Pick { agent: it.agent.clone(), model, effort: effort.or(was) })
}
