//! The only clock that moves is the one in this play. The only packets cut are score's.
use crate::{
    Result,
    net::{Day, Router},
    play::clear,
    world::World,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weather {
    Clear,
    Direct,
    Loss,
    Cut,
    Slow,
    Sleep,
    Move,
    Skew,
    Window,
    Host,
}

impl Weather {
    pub const ALL: [(&'static str, Self); 10] = [
        ("clear", Self::Clear),
        ("direct", Self::Direct),
        ("loss", Self::Loss),
        ("cut", Self::Cut),
        ("slow", Self::Slow),
        ("sleep", Self::Sleep),
        ("move", Self::Move),
        ("skew", Self::Skew),
        ("window", Self::Window),
        ("host", Self::Host),
    ];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find_map(|(n, day)| (n == name).then_some(day))
    }

    pub fn line(self) -> Day {
        match self {
            Self::Slow => Day { delay: 60, rate: 1_000_000, relay: Some(75), ..clear() },
            Self::Direct => Day { router: [Router::Open, Router::Strict], relay: None, ..clear() },
            Self::Loss => Day { loss: 2, ..clear() },
            _ => clear(),
        }
    }

    pub fn start(self, world: &mut World) {
        if !matches!(self, Self::Clear | Self::Direct | Self::Loss | Self::Slow) {
            world.net.cut();
        }
        if self == Self::Skew {
            for (player, hours) in world.players.iter_mut().zip([0, 17, -9, -4, 2]) {
                player.desk.time(player.desk.now() + hours * 3_600_000);
            }
        }
    }

    pub async fn settle(self, world: &mut World) -> Result<()> {
        world.pass(80).await?;
        match self {
            Self::Sleep => {
                world.asleep = Some(2);
                world.pass(90_000).await?;
                world.asleep = None;
            }
            Self::Move => {
                world.net.move_node(1);
                world.net.move_node(3);
            }
            Self::Window => world.restart_window(1).await?,
            Self::Host => {
                use nova_model::Act;
                // Only presses already en route to the work that is about to be cut off, and then goes on.
                for player in &mut world.players {
                    for (id, (home, act)) in &player.sent {
                        if *home == 0
                            && player.who != 0
                            && !player.done.contains_key(id)
                            && matches!(
                                act,
                                Act::Answer { .. }
                                    | Act::Later { .. }
                                    | Act::Stop { .. }
                                    | Act::Halt { .. }
                                    | Act::StopCall { .. }
                                    | Act::TakeBack { .. }
                                    | Act::SendNow { .. }
                            )
                        {
                            player.cut_off.insert(*id);
                        }
                    }
                }
                world.hosts[0].restart(0).await?;
            }
            Self::Clear | Self::Cut | Self::Direct | Self::Loss | Self::Slow | Self::Skew => {}
        }
        world.restore();
        world.pass(5_000).await?;
        if matches!(self, Self::Direct | Self::Loss) {
            let stats = world.net.count();
            let route = if self == Self::Direct { "direct" } else { "loss" };
            println!("line {route} bytes={} relay={} dropped={}", stats.bytes, stats.relay, stats.dropped);
            if stats.bytes == 0
                || (self == Self::Direct && stats.relay != 0)
                || (self == Self::Loss && (stats.relay != stats.bytes || stats.dropped == 0))
            {
                return Err(crate::issue("setup", "the test road did not carry the intended traffic"));
            }
        }
        Ok(())
    }
}
