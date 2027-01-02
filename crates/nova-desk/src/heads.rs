//! In which order the heads of the list of sessions stand once the person put one of them somewhere. Default is the empty
//! name. What nobody moved stands as it comes (`groups`), behind what somebody did.

use nova_model::{Act, Sorted, SortedBy, Thing, WorkspaceId};

use crate::{Desk, groups::Left};

/// An engine takes no more names.
const MOST: usize = 2_000;

impl Desk {
    /// The last word of the person about it, on whichever computer they said it. This one knows it also while none answers.
    pub(crate) fn heads_order(&self) -> Option<&Sorted> {
        let told = self.own_novas().filter_map(|(_, it)| it.heads.as_ref());
        told.chain(&self.taste.heads).filter(|it| it.rank().is_some()).max_by_key(|it| it.rank())
    }

    /// The names of those that show, from top to bottom. The line for helpers of sessions that cannot be seen is always the last
    /// one and none of them.
    pub fn heads(&self) -> Vec<&str> {
        let name = |line: &Left| match *line {
            Left::Default { .. } => Some(""),
            Left::Group(at) => self.group(at).filter(|it| !it.helpers).map(|it| &*it.name),
            _ => None,
        };
        self.left().iter().filter_map(name).collect()
    }

    /// Before which one it stands when it goes one further up or down, or behind all. Nothing: it cannot.
    pub fn head_beside(&self, name: &str, up: bool) -> Option<Option<String>> {
        let all = self.heads();
        let at = all.iter().position(|it| *it == name)?;
        let to = if up { at.checked_sub(1)? } else { at + 2 };
        (to <= all.len()).then(|| all.get(to).map(|it| (*it).to_owned()))
    }

    /// The person puts this head before that one, or behind all that show.
    pub fn put_head(&mut self, name: &str, before: Option<&str>) {
        let was: Vec<_> = self.heads().into_iter().map(str::to_owned).collect();
        let mut hand: Vec<_> = was.iter().filter(|it| *it != name).cloned().collect();
        let at = before.map_or(Some(hand.len()), |to| hand.iter().position(|it| it == to));
        let Some(at) = at.filter(|_| hand.len() < was.len()) else { return };
        hand.insert(at, name.into());
        if hand == was {
            return;
        }
        let old = self.heads_order().map_or(vec![], |it| it.hand.clone());
        let moved = hand.iter().rposition(|it| it == name || old.contains(it));
        hand.truncate(moved.map_or(0, |at| at + 1));
        // One that does not show now keeps its place behind the one it stood behind.
        for (n, gone) in old.iter().enumerate().filter(|(_, it)| !was.contains(it)) {
            let at = old[..n].iter().rev().find_map(|it| hand.iter().position(|one| one == it)).map_or(0, |at| at + 1);
            hand.insert(at, gone.clone());
        }
        // Too many: from the end those go first that do not show, and Default never.
        let mut more = hand.len().saturating_sub(MOST);
        for shows in [false, true] {
            for at in (0..hand.len()).rev() {
                if more > 0 && !hand[at].is_empty() && was.contains(&hand[at]) == shows {
                    hand.remove(at);
                    more -= 1;
                }
            }
        }
        self.heads_are(hand);
    }

    fn heads_are(&mut self, hand: Vec<String>) {
        let (at, rev) = match self.heads_order() {
            Some(it) if it.at >= Sorted::LAST => (Sorted::LAST, it.rev.saturating_add(1)),
            Some(it) if it.at >= self.now => (it.at + 1, 0),
            _ => (self.now.min(Sorted::LAST), 0),
        };
        let heads = Sorted { by: SortedBy::Hand, hand, at, rev };
        self.taste.heads = Some(heads.clone());
        (self.groups.moved, self.stale) = (true, true);
        for id in self.own_novas().map(|(_, it)| it.id).collect::<Vec<_>>() {
            self.act(id.0, Act::Heads { id, heads: heads.clone() });
        }
    }

    /// It has another name from now on and keeps its place, or nothing and has none any more. One that is there already with
    /// that name has its own.
    pub(crate) fn head_called(&mut self, name: &str, to: Option<&str>) {
        let Some(mut hand) = self.heads_order().map(|it| it.hand.clone()) else { return };
        let Some(at) = hand.iter().position(|it| it == name) else { return };
        match to.filter(|to| !hand.iter().any(|it| it == to)) {
            Some(to) => hand[at] = to.into(),
            None => _ = hand.remove(at),
        }
        self.heads_are(hand);
    }

    /// The same for a folder, unless something else still has the name that it had.
    pub(crate) fn folder_called(&mut self, id: WorkspaceId, to: &str) {
        let all = self.projects();
        let Some(was) = all.iter().find(|it| it.id == id).map(|it| it.name.to_owned()) else { return };
        let stays = all.iter().any(|it| it.id != id && it.name == was) || self.own_groups().contains(&was);
        if !stays && was != to {
            self.head_called(&was, Some(to));
        }
    }

    /// A computer that was away while the person put one somewhere hears of it once it is back.
    pub(crate) fn carry_heads(&mut self) {
        let Some(heads) = self.heads_order().cloned() else { return };
        let old = |it: &Thing| it.heads.as_ref().and_then(Sorted::rank) < heads.rank();
        let lacks: Vec<_> =
            self.own_novas().filter(|(h, it)| self.hosts[*h].listed() && old(it)).map(|(_, it)| it.id).collect();
        lacks.into_iter().for_each(|id| self.act(id.0, Act::Heads { id, heads: heads.clone() }));
    }
}
