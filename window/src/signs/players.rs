//! The players of the system, one for each sign that it has in this window. They follow what `lent` says.

use std::collections::HashMap;

use nova_windows::Plays as Player;
use stencil_ui::NodeId;

use super::lent::{Lends, Looks};

#[derive(Default)]
pub struct Players {
    all: HashMap<NodeId, (Looks, Player)>,
    #[cfg(windows)]
    over: windows::Over,
}

#[cfg(not(windows))]
impl Players {
    /// Whether the system plays any here. `anew`: those that it had are gone.
    pub fn ready(&mut self, _: Option<isize>, _: &mut bool) -> bool {
        cfg!(target_os = "macos")
    }

    /// Each that is `out` is played as it looks, and no other. `plays` says whether the system took one. No for any of them is
    /// no for all.
    pub fn follow(
        &mut self,
        window: isize,
        Lends { out, .. }: &Lends,
        mut plays: impl FnMut(&NodeId, &Player, &Looks) -> bool,
    ) -> bool {
        self.all.retain(|node, _| out.contains_key(node));
        let mut took = true;
        for (node, looks) in out {
            if self.all.get(node).is_some_and(|it| it.0 == *looks) {
                continue;
            }
            let player = self.all.remove(node).map(|it| it.1);
            let Some(player) = player.or_else(|| Player::new(window)) else {
                took = false;
                continue;
            };
            took &= plays(node, &player, looks);
            self.all.insert(*node, (*looks, player));
        }
        took
    }
}

#[cfg(windows)]
mod windows {
    use std::rc::Rc;

    use windows::core::Interface;

    /// What lies over the picture of this window, once a sign asked for it, and the graphics card that it is of.
    #[derive(Default)]
    pub struct Over(Option<(usize, Option<Rc<nova_windows::Over>>)>);

    impl Over {
        pub fn get(&self) -> Option<&Rc<nova_windows::Over>> {
            self.0.as_ref()?.1.as_ref()
        }

        /// Whether the window draws with another card than what is here, or with none.
        pub fn is_old(&self, window: isize) -> bool {
            self.0.as_ref().map(|it| it.0) != crate::pages::card(window).map(|it| it.as_raw() as usize)
        }

        /// The system has room for one of them over each window, so nothing may hold the one before any more.
        pub fn renew(&mut self, window: isize) {
            self.0 = None;
            self.0 =
                crate::pages::card(window).map(|card| (card.as_raw() as usize, nova_windows::Over::new(window, &card)));
        }
    }
}

#[cfg(windows)]
impl Players {
    pub fn ready(&mut self, window: Option<isize>, anew: &mut bool) -> bool {
        let Some(window) = window else { return false };
        if self.over.is_old(window) {
            // The kit draws with another card, and all that was made for the one before went with it.
            *anew |= !self.all.is_empty();
            self.all.clear();
            self.over.renew(window);
        }
        self.over.get().is_some()
    }

    /// Windows has no moment in which a picture and what lies over it change together: see `Over::changes`.
    pub fn follow(
        &mut self,
        window: isize,
        Lends { out, back, hand, .. }: &Lends,
        mut plays: impl FnMut(&NodeId, &Player, &Looks) -> bool,
    ) -> bool {
        let Some(over) = self.over.get().cloned() else { return out.is_empty() };
        // Where the picture has none of them any more its place is the one that it had.
        let far = |node: &NodeId| back.get(node).copied().unwrap_or_default();
        let (mut go, mut come): (Vec<_>, Vec<_>) = (
            self.all.extract_if(|node, _| !out.contains_key(node)).map(|(node, it)| (it.1, far(&node))).collect(),
            vec![],
        );
        let mut took = true;
        for (node, looks) in out {
            if self.all.get(node).is_some_and(|it| it.0 == *looks) {
                continue;
            }
            match Player::new(&over).filter(|player| plays(node, player, looks)) {
                Some(player) => {
                    go.extend(self.all.insert(*node, (*looks, player)).map(|it| (it.1, [0.0; 2])));
                    come.push(*node);
                }
                None => took = false,
            }
        }
        let come: Vec<_> = come.iter().filter_map(|node| self.all.get(node)).map(|it| &it.1).collect();
        let (before, after) = over.changes(&come, go, !hand);
        stencil_ui::gfx::with_next_picture(window, before, after);
        took
    }
}
