//! Two devices of Nova on the simulated network, and one that nobody invited.
use super::{
    net::{ALPN, Net},
    window::{Gate, Result, Saved, Window},
};
use iroh::{Endpoint, EndpointId, RelayMode};
use nova_link::{Door as _, Later, Road, Stream};
use nova_road::{Device, Identity};
use std::{io, sync::Arc, time::Duration};
use tokio::{io::AsyncWriteExt, time::Instant};

#[path = "../support/mod.rs"]
pub(super) mod support;
use support::Memory;

pub struct Devices {
    pub host: Device,
    pub window: Device,
    store: Arc<Memory>,
}

async fn bind(net: &Net, at: u8, store: Arc<Memory>) -> Result<Device> {
    let identity = Identity::open(store).map_err(|_| Gate::Device)?;
    let builder = net.builder(at, identity.id());
    identity.bind(builder, RelayMode::Disabled).await.map_err(|_| Gate::Lost)
}

impl Devices {
    pub async fn new(net: &Net) -> Result<Self> {
        let store = Memory::new();
        let host = bind(net, 0, Memory::new()).await?;
        let window = bind(net, 1, store.clone()).await?;
        Ok(Self { host, window, store })
    }

    pub fn outsider(&self, visitor: Endpoint) -> Window {
        Window::new(Uninvited(visitor, self.host.id()), Saved::new(), 90)
    }

    pub async fn pair(&self) -> Result<Window> {
        let Self { host, window, .. } = self;
        let offer = host.invite().await.map_err(|_| Gate::Device)?;
        let now = Instant::now();
        let result = window.pair(offer.link(), offer.digits()).await;
        if let Err(error) = &result {
            use iroh::endpoint::{ConnectionError, ReadError};
            let close = match error.get_ref().and_then(|e| e.downcast_ref::<ReadError>()) {
                Some(ReadError::ConnectionLost(ConnectionError::ApplicationClosed(close))) => {
                    if close.error_code.into_inner() == 0 { "ended" } else { "refused" }
                }
                Some(ReadError::ConnectionLost(ConnectionError::TimedOut)) => "timed out",
                Some(ReadError::ConnectionLost(ConnectionError::Reset)) => "reset",
                _ => "other",
            };
            eprintln!(
                "pair failed at {:?}, {:?} ({close}), prepared {}, accepted {}",
                now.elapsed(),
                error.kind(),
                window.pending().is_ok_and(|waiting| waiting.contains(&host.id())),
                host.devices().is_ok_and(|peers| peers.iter().any(|p| p.id == window.id())),
            );
        }
        let road = result.map_err(|_| Gate::Lost)?;
        if !host.devices().is_ok_and(|ps| ps.len() == 1 && ps[0].id == window.id() && ps[0].incoming) {
            return Err(Gate::Device);
        }
        Ok(Window::new(road, Saved::new(), 2))
    }

    pub fn open(&self, saved: Saved, salt: u128) -> Result<Window> {
        Ok(Window::new(self.window.road(self.host.id()).map_err(|_| Gate::Device)?, saved, salt))
    }

    pub async fn reboot(&mut self, net: &Net) -> Result<()> {
        self.window.close().await;
        self.window = bind(net, 1, self.store.clone()).await?;
        Ok(())
    }
}

/// An actual application request without getting permission from the host first.
struct Uninvited(Endpoint, EndpointId);
impl Road for Uninvited {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let gone = |_| io::Error::from(io::ErrorKind::ConnectionAborted);
            let peer = self.0.connect(self.1, ALPN).await.map_err(|_| gone(()))?;
            let (send, recv) = peer.open_bi().await.map_err(|_| gone(()))?;
            let mut stream: Box<dyn Stream> = Box::new(tokio::io::join(recv, send));
            stream.write_u8(1).await?;
            Ok(stream)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::clear;

    #[tokio::test(start_paused = true)]
    async fn pair_inside_the_simulation_then_restart_the_window_device() {
        let net = Net::new(10, clear());
        let mut devices = Devices::new(&net).await.expect("devices");
        let _door = devices.host.door();
        assert!(devices.open(Saved::default(), 1).is_err());
        let first = devices.pair().await.expect("pair");
        drop(first);
        devices.reboot(&net).await.expect("kill and restart");
        assert!(devices.open(Saved::default(), 2).is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_digit_can_arrive_during_a_blackout() {
        let net = Net::new(12, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let _door = devices.host.door();
        net.cut();
        let start = Instant::now();
        let (result, ()) = tokio::join!(devices.pair(), async {
            tokio::time::sleep(Duration::from_secs(45)).await;
            net.restore();
        });
        let window = result.expect("recover the same offer");
        assert!(start.elapsed() >= Duration::from_secs(45));
        assert!(net.count().dropped > 0);
        drop(window);
        assert!(devices.open(Saved::default(), 2).is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_handshake_never_costs_a_second_code() {
        for seed in [219, 593] {
            crate::play::play(seed, crate::net::Day::new(seed), None)
                .await
                .unwrap_or_else(|why| panic!("open day {seed}, {} failed {why:?}", crate::play::step()));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_cut_on_the_last_reply_only_asks_the_host_to_confirm() {
        let net = Net::new(17, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let Devices { host, window, .. } = &devices;
        let _door = devices.host.door();
        let offer = host.invite().await.expect("offer");
        let (result, ()) = tokio::join!(window.pair(offer.link(), offer.digits()), async {
            tokio::time::timeout(Duration::from_secs(10), async {
                while host.devices().expect("peers").is_empty() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .expect("host committed before the break");
            net.cut();
            tokio::time::sleep(Duration::from_secs(45)).await;
            net.restore();
        });
        let road = result.expect("confirm an existing grant");
        assert!(road.dial().await.is_ok());
        assert!(window.pending().expect("list").is_empty());
        assert_eq!(host.devices().expect("peers").len(), 1);
        assert!(net.count().dropped > 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_final_proof_can_still_use_the_unspent_offer() {
        let net = Net::new(17, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let Devices { host, window, .. } = &devices;
        let _door = devices.host.door();
        let offer = host.invite().await.expect("offer");
        let (result, ()) = tokio::join!(window.pair(offer.link(), offer.digits()), async {
            tokio::time::timeout(Duration::from_secs(10), async {
                while window.pending().expect("pending").is_empty() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .expect("the host proved its side");
            assert!(host.devices().expect("grants").is_empty());
            net.cut();
            tokio::time::sleep(Duration::from_secs(45)).await;
            assert!(host.devices().expect("grants").is_empty());
            net.restore();
        });
        let road = result.expect("the same offer is still live");
        assert!(road.dial().await.is_ok());
        assert_eq!(host.devices().expect("grants").len(), 1);
        assert!(window.pending().expect("list").is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn both_devices_behind_udp_blocks_can_pair_on_a_slow_relay() {
        let seed = 5726;
        let day = crate::net::Day::new(seed);
        assert!(!day.direct() && day.loss == 30);
        crate::play::play(seed, day, None)
            .await
            .unwrap_or_else(|why| panic!("open day {seed}, {} failed {why:?}", crate::play::step()));
    }

    #[tokio::test(start_paused = true)]
    async fn long_relay_delays_do_not_consume_the_invitation() {
        let mut missed = Vec::new();
        for seed in [
            61700, 81126, 88448, 109302, 113600, 140868, 140995, 161483, 175233, 181003, 197580, 271735, 286783,
            292488, 295920,
        ] {
            let day = crate::net::Day::new(seed);
            assert!(!day.direct() && day.loss >= 29);
            if let Err(why) = crate::play::play(seed, day, None).await {
                missed.push((seed, crate::play::step(), why));
            }
        }
        assert!(missed.is_empty(), "open days that did not finish {missed:?}");
    }

    /// The host ended each try after a minute, close to its end, and all began again: 104 s here for 71, and past the limit on worse lines.
    #[tokio::test(start_paused = true)]
    async fn a_pairing_that_goes_on_is_not_cut_and_begun_again() {
        let net = Net::new(80532, crate::net::Day::new(80532));
        let devices = Devices::new(&net).await.expect("devices");
        let _door = devices.host.door();
        let start = Instant::now();
        devices.pair().await.expect("pair");
        assert!(start.elapsed() < Duration::from_secs(90), "{:?}", start.elapsed());
    }

    /// Only who names the open invitation gets that patience.
    #[tokio::test(start_paused = true)]
    async fn who_names_no_open_invitation_is_not_waited_for() {
        let net = Net::new(18, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let _door = devices.host.door();
        let _offer = devices.host.invite().await.expect("offer");
        let visitor = net.endpoint(2, iroh::SecretKey::generate()).await;
        let mut held = vec![];
        for (first, most) in [(&[2u8; 17][..], 5), (&[2u8; 9][..], 61)] {
            let peer = visitor.connect(devices.host.id(), ALPN).await.expect("connect");
            let (mut to, from) = peer.open_bi().await.expect("stream");
            to.write_all(first).await.expect("made up");
            let start = Instant::now();
            tokio::time::timeout(Duration::from_secs(170), peer.closed()).await.expect("sent away");
            assert!(start.elapsed() < Duration::from_secs(most), "{:?}", start.elapsed());
            held.push((peer, to, from));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn long_relay_delays_do_not_skip_a_growing_word() {
        let seed = 155701;
        let day = crate::net::Day::new(seed);
        assert!(!day.direct() && day.loss >= 29);
        crate::play::play(seed, day, None)
            .await
            .unwrap_or_else(|why| panic!("open day {seed}, {} failed {why:?}", crate::play::step()));
    }

    #[tokio::test(start_paused = true)]
    async fn long_relay_delays_still_bring_back_the_list() {
        for seed in [105512, 247957] {
            let day = crate::net::Day::new(seed);
            assert!(!day.direct() && day.loss >= 29);
            crate::play::play(seed, day, None)
                .await
                .unwrap_or_else(|why| panic!("open day {seed}, {} failed {why:?}", crate::play::step()));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_brief_cut_and_a_new_window_address_allow_a_fresh_list_over_a_slow_relay() {
        let mut missed = Vec::new();
        for seed in [182659, 238199] {
            let day = crate::net::Day::new(seed);
            assert!(!day.direct() && day.loss == 30 && day.break_for == Duration::from_secs(1));
            if let Err(why) = crate::play::play(seed, day, None).await {
                missed.push((seed, crate::play::step(), why));
            }
        }
        assert!(missed.is_empty(), "open days that did not finish {missed:?}");
    }
}

#[cfg(test)]
mod reopen {
    use super::*;
    use crate::play::clear;
    use nova_model::ThingId;
    use tokio::{
        io::AsyncReadExt,
        time::{sleep, timeout},
    };

    async fn extra(after_close: bool) {
        let net = Net::new(203, clear());
        let Devices { host, window, .. } = Devices::new(&net).await.expect("devices");
        let mut door = host.door();
        let thread = ThingId::new();
        let offer = host.invite_thread(thread).await.expect("one session");
        let paired = window.pair(offer.link(), offer.digits()).await.expect("pair");
        let mut first = paired.dial().await.expect("pair stream");
        let mut back = door.admit().await.expect("admit");
        assert_eq!(back.thread, Some(thread));
        back.stream.write_u8(17).await.expect("first window");
        assert_eq!(first.read_u8().await.expect("first answer"), 17);

        let mut original = Some((first, back));
        if after_close {
            drop(original.take());
            sleep(Duration::from_secs(3)).await;
        }
        let another = window.road(host.id()).expect("granted");
        // Even a single crossing needs at least 18 ms on this network.
        let mut second =
            timeout(Duration::from_millis(5), another.dial()).await.expect("no second handshake").expect("new stream");
        second.write_u8(29).await.expect("second window");
        let mut other = timeout(Duration::from_secs(2), door.admit()).await.expect("available").expect("admit");
        assert_eq!(other.thread, Some(thread));
        assert_eq!(other.stream.read_u8().await.expect("separate request"), 29);
        if let Some((line, inbound)) = original.as_mut() {
            line.write_u8(31).await.expect("first again");
            assert_eq!(inbound.stream.read_u8().await.expect("first request"), 31);
        }

        if after_close {
            other.stream.write_u8(33).await.expect("second again");
            assert_eq!(second.read_u8().await.expect("second reply"), 33);
            drop((second, other));
            sleep(Duration::from_secs(10)).await;
            assert!(window.path(host.id()).expect("path").is_none());
            let quiet = net.count().bytes;
            sleep(Duration::from_secs(20)).await;
            assert_eq!(net.count().bytes, quiet, "an empty device left a timer sending");
            assert!(
                timeout(Duration::from_millis(5), another.dial()).await.is_err(),
                "cold dial must cross the network"
            );
        } else {
            host.remove(window.id()).await.expect("remove");
            for mut checked in [original.expect("still open").1, other] {
                assert!(!(checked.active)());
                assert!(checked.stream.write_u8(37).await.is_err());
            }
            assert!(timeout(Duration::from_secs(1), door.admit()).await.is_err());
        }
        tokio::join!(window.close(), host.close());
    }

    #[tokio::test(start_paused = true)]
    async fn two_windows_share_the_path_and_lose_the_same_grant() {
        extra(false).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_recently_closed_path_is_ready_then_goes_quiet() {
        extra(true).await;
    }
}

#[tokio::test(start_paused = true)]
async fn quick_reopens_do_not_fill_the_places_for_live_windows() {
    use tokio::io::AsyncReadExt;
    use tokio::time::timeout;
    let day = super::net::Day { delay: 2, relay: Some(1), ..super::play::clear() };
    let net = Net::new(147, day);
    let Devices { host, window, .. } = Devices::new(&net).await.expect("devices");
    let mut door = host.door();
    let invite = host.invite().await.expect("offer");
    let road = window.pair(invite.link(), invite.digits()).await.expect("pair");
    let start = Instant::now();
    for n in 0..100u8 {
        let mut near = road.dial().await.unwrap_or_else(|e| panic!("opening {n} {e}"));
        let mut far = timeout(Duration::from_secs(1), door.next()).await.expect("in time").expect("granted");
        far.write_u8(n).await.expect("answer");
        assert_eq!(near.read_u8().await.expect("reply"), n);
    }
    assert!(start.elapsed() < Duration::from_secs(5));
    tokio::join!(window.close(), host.close());
}

/// Somebody was here a moment ago or has other windows open, is taken away, and opens one more.
mod taken_away {
    use super::*;
    use nova_model::ThingId;
    use tokio::{
        io::AsyncReadExt,
        time::{sleep, timeout},
    };

    fn says_why<T>(it: io::Result<T>) {
        let why = it.err().expect("not let in");
        assert!(nova_link::Refusal::notice(&why).is_some(), "without its reason: {why:?}");
    }

    async fn talks(road: &nova_road::Road, door: &mut nova_road::Door) -> (Box<dyn Stream>, nova_link::Accepted) {
        let mut near = road.dial().await.expect("dial");
        let mut far = timeout(Duration::from_secs(2), door.admit()).await.expect("in time").expect("let in");
        far.stream.write_u8(17).await.expect("answer");
        assert_eq!(near.read_u8().await.expect("heard"), 17);
        (near, far)
    }

    #[tokio::test(start_paused = true)]
    async fn on_a_line_that_is_kept_without_a_window() {
        let net = Net::new(211, super::super::play::clear());
        let Devices { host, window, .. } = Devices::new(&net).await.expect("devices");
        let mut door = host.door();
        // A guest hears of it in no other way.
        let offer = host.invite_thread(ThingId::new()).await.expect("offer");
        let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
        drop(talks(&road, &mut door).await);
        sleep(Duration::from_secs(1)).await;
        host.remove(window.id()).await.expect("remove");
        let mut near = timeout(Duration::from_millis(5), road.dial()).await.expect("the line is kept").expect("dial");
        says_why(timeout(Duration::from_secs(2), near.read_u8()).await.expect("in time"));
        tokio::join!(window.close(), host.close());
    }

    async fn waits(by_host: bool) {
        let net = Net::new(223, super::super::play::clear());
        let Devices { host, window, .. } = Devices::new(&net).await.expect("devices");
        let mut door = host.door();
        let offer = host.invite_thread(ThingId::new()).await.expect("offer");
        let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
        let mut open = vec![];
        // As many as one line takes.
        for _ in 0..8 {
            open.push(talks(&road, &mut door).await);
        }
        let mut dial = road.dial();
        assert!(timeout(Duration::from_secs(1), &mut dial).await.is_err(), "there was a place left");
        if by_host { host.remove(window.id()).await } else { window.remove(host.id()).await }.expect("remove");
        says_why(timeout(Duration::from_secs(2), dial).await.expect("in time"));
        drop(open);
        tokio::join!(window.close(), host.close());
    }

    #[tokio::test(start_paused = true)]
    async fn while_the_window_waits_for_a_place_on_the_line() {
        waits(true).await;
    }

    #[tokio::test(start_paused = true)]
    async fn by_its_own_engine_while_the_window_waits() {
        waits(false).await;
    }
}
