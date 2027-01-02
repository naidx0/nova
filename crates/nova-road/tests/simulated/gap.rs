//! The direct address keeps answering small packets for ten minutes. Only the relay can carry a reply.
use super::*;
use crate::net::{Day, Router, SLOTS};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use std::net::Ipv4Addr;
use tokio::time::{Instant, advance, pause, resume};

async fn at(net: &Net, port: u8, relays: RelayMode) -> Device {
    let who = Identity::open(Memory::new()).expect("temporary device");
    let builder = net.builder(port, who.id());
    let device = who.bind(builder, relays).await.expect("two routes");
    timeout(Duration::from_secs(8), device.wait_online()).await.expect("private relay");
    device
}

// The test relay runs on this machine. Give it a longer trip than the direct route,
// otherwise the loopback handshake can finish before the first simulated packet arrives.
// What is under way together arrives together.
async fn slower(address: std::net::SocketAddr, trip: u64) -> (std::net::SocketAddr, Leg) {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };
    let listen = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("relay leg");
    let edge = listen.local_addr().expect("port");
    let (mut job, without_first) = (tokio::task::JoinSet::new(), tokio::sync::watch::Sender::new(false));
    let mut cut = without_first.subscribe();
    job.spawn(async move {
        let (mut pipes, mut all) = (tokio::task::JoinSet::new(), Vec::<tokio::task::AbortHandle>::new());
        loop {
            tokio::select! {
                Some(_)=pipes.join_next(), if !pipes.is_empty()=>{},
                Ok(())=cut.changed()=>if *cut.borrow_and_update(){
                    // Before its line the kit asks how far the relay is. That one is over at once.
                    all.iter().find(|it|!it.is_finished()).expect("a line to the relay").abort();
                },
                Ok((mut from,_))=listen.accept(), if pipes.len()<8=>if !*cut.borrow(){
                    let pipe=pipes.spawn(async move{
                        let Ok(mut to)=TcpStream::connect(address).await else{return};
                        let (mut a,mut b)=from.split();
                        let (mut c,mut d)=to.split();
                        let (leaves,mut arrives)=tokio::sync::mpsc::unbounded_channel();
                        let starts=async move {
                            let mut bytes=[0;8192];
                            while let Ok(n @ 1..)=a.read(&mut bytes).await{
                                let due=Instant::now()+Duration::from_millis(trip);
                                if leaves.send((due,bytes[..n].to_vec())).is_err(){break;}
                            }
                        };
                        let ends=async {
                            while let Some((due,bytes))=arrives.recv().await{
                                tokio::time::sleep_until(due).await;
                                if d.write_all(&bytes).await.is_err(){break;}
                            }
                        };
                        tokio::select! {
                            _=async {tokio::join!(starts,ends)}=>{},
                            _=tokio::io::copy(&mut c,&mut b)=>{}
                        }
                    });
                    all.push(pipe);
                }
            }
        }
    });
    (edge, Leg { without_first, _job: job })
}

/// What lies between both computers and the relay.
struct Leg {
    /// Who came first cannot reach it, and nobody new.
    without_first: tokio::sync::watch::Sender<bool>,
    _job: tokio::task::JoinSet<()>,
}

/// Two computers on the direct way, and a relay that reaches both.
struct Two {
    net: Net,
    relay: Server,
    host: Host,
    client: Device,
    _leg: Leg,
}

/// A packet needs so many milliseconds from one to the other.
async fn two(apart: u64) -> Two {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.expect("private relay");
    let address = relay.http_addr().expect("listener");
    let (address, leg) = slower(address, apart + 9).await;
    let url: iroh::RelayUrl = format!("http://{address}").parse().expect("local URL");
    let mode = RelayMode::Custom(url.into());
    let net = Net::new(55, Day { router: [Router::Open; 2], delay: apart, ..clear() });
    let server = at(&net, 0, mode.clone()).await;
    let client = at(&net, 1, mode).await;
    Two { net, relay, host: Host::serve(server, "shared"), client, _leg: leg }
}

async fn bridge(blocked: &[u8]) {
    let Two { net, relay, host, client, _leg } = two(1).await;
    let mut reader = Window::new(host.pair(&client).await, Saved::new(), 73);
    reader.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let thread = reader.desk.new_tab(Strip::Agent);
    reader.say(thread, "say ready").expect("ask");
    reader.until(|w| w.has(thread, "ready")).await.expect("first reply");
    let route = || client.path(host.device.id()).expect("path").map(|p| p.relay);
    eprintln!("before blocking, {} simulated bytes, selected relay {:?}", net.count().bytes, route());
    timeout(Duration::from_secs(5), async {
        while route() != Some(false) {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("must start on the direct path");
    let before = net.count();
    net.stop_large(blocked);
    // Drive QUIC timers while the relay uses actual sockets. Let the OS finish each read before moving again.
    pause();
    let start = Instant::now();
    let real = std::time::Instant::now();
    let mut moved = None;
    let mut first = None;
    let mut away = None;
    let mut back = None;
    let mut absent = Duration::ZERO;
    let mut seen = 0;
    let script = "say this turn must arrive over the other route exactly once";
    reader.say(thread, script).expect("act while blocked");
    for _ in 0..6000 {
        advance(Duration::from_millis(100)).await;
        // The relay is reached by real sockets, and they need real time. Without it a quick computer is through with the ten
        // minutes in two seconds, before the relay has said a word.
        std::thread::sleep(Duration::from_millis(1));
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        loop {
            tokio::select! {
                biased;
                result=reader.step()=>{result.expect("ordered updates");seen+=1;}
                ()=std::future::ready(())=>break,
            }
        }
        if !reader.here() {
            away.get_or_insert_with(Instant::now);
        } else if let Some(at) = away.take() {
            absent += at.elapsed();
        }
        if route() == Some(true) {
            moved.get_or_insert_with(|| start.elapsed());
        } else if moved.is_some() && route() == Some(false) {
            back.get_or_insert_with(|| start.elapsed());
        }
        if reader.has(thread, &script[4..]) {
            first.get_or_insert_with(|| start.elapsed());
        }
    }
    resume();
    let count = net.count();
    eprintln!(
        "from {blocked:?}, direct large lost {}, small passed {}, relay {moved:?}, first reply {first:?}, away {absent:?}, disconnects {}, updates {seen}, really {:?}",
        count.large,
        count.small,
        reader.byes,
        real.elapsed()
    );
    assert!(count.bytes > before.bytes && count.small > 0 && count.large > 0);
    assert!(count.peak <= SLOTS && !count.readable);
    assert!(moved.is_some() && first.is_some() && away.is_none() && reader.here());
    assert_eq!(back, None, "it went the direct way again while nothing large gets through there");
    assert_eq!(
        reader.view(thread),
        [(true, "say ready".into()), (false, "ready".into()), (true, script.into()), (false, script[4..].into())]
    );
    assert_eq!(host.log().lines().filter(|line| *line == format!("say {script}")).count(), 1);
    net.resume_large();
    reader.say(thread, "say home").expect("after");
    reader.until(|w| w.has(thread, "home")).await.expect("last reply");
    drop(reader);
    client.close().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

#[tokio::test]
async fn a_ten_minute_gap_only_toward_the_host() {
    bridge(&[1]).await;
}

#[tokio::test]
async fn a_ten_minute_gap_only_toward_the_window() {
    bridge(&[0]).await;
}

#[tokio::test]
async fn a_ten_minute_gap_toward_both() {
    bridge(&[0, 1]).await;
}

/// The other computer slept, and when it wakes the direct way lets only small packets through: it is in another network, or a
/// VPN came up. Nobody noticed that before. The relay is there, so it is found over that.
async fn wakes(blocked: &[u8], ways: u8) -> Duration {
    let Two { net, relay, host, client, _leg } = two(1).await;
    if ways == 2 {
        net.two_ways(0);
        net.two_ways(1);
    }
    let mut reader = Window::new(host.pair(&client).await, Saved::new(), 74);
    reader.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let thread = reader.desk.new_tab(Strip::Agent);
    reader.say(thread, "say ready").expect("ask");
    reader.until(|w| w.has(thread, "ready")).await.expect("first reply");
    host.device.leaves();
    reader.until(|w| !w.here()).await.expect("it says goodbye");
    net.stop_large(blocked);
    let at = Instant::now();
    let awake = host.device.clone();
    let _tells = tokio::spawn(async move { awake.back().await });
    let back = timeout(Duration::from_secs(40), reader.until(|w| w.here())).await;
    let took = at.elapsed();
    eprintln!("from {blocked:?}, {ways} ways, there again after {took:?}: {back:?}");
    back.expect("it is awake, and the relay reaches it").expect("updates");
    assert_eq!(client.path(host.device.id()).expect("path").map(|p| p.relay), Some(true));
    reader.say(thread, "say still here").expect("ask");
    reader.until(|w| w.has(thread, "still here")).await.expect("reply");
    drop(reader);
    client.close().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
    took
}

#[tokio::test]
async fn a_computer_that_wakes_is_found_when_nothing_large_gets_from_it_to_the_window() {
    wakes(&[0], 1).await;
}

#[tokio::test]
async fn a_computer_that_wakes_is_found_when_nothing_large_gets_to_it() {
    wakes(&[1], 1).await;
}

#[tokio::test]
async fn a_computer_that_wakes_is_found_when_nothing_large_gets_through_at_all() {
    wakes(&[0, 1], 1).await;
}

/// Most computers have two kinds of addresses. A call must not find out about one after the other.
#[tokio::test]
async fn a_computer_with_two_addresses_is_found_as_soon_as_one_with_a_single_one() {
    let one = wakes(&[0], 1).await;
    let two = wakes(&[0], 2).await;
    assert!(two < 2 * one, "one address {one:?}, two addresses {two:?}");
}

/// Each of two computers that use each other has a line to the other, and the kit goes the same way with both. Nothing large is
/// said on the second one, so nobody misses anything there, and it must not keep the first one from the relay.
async fn use_each_other(blocked: &[u8], opens_later: bool, had_lost_the_relay: bool) {
    let Two { net, relay, host, client, _leg: leg } = two(1).await;
    let other = Host::serve(client.clone(), "other");
    let mut far = Window::new(other.pair(&host.device).await, Saved::new(), 75);
    far.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    drop(host.pair(&client).await);
    let opens = || Window::new(client.road(host.device.id()).expect("paired"), Saved::new(), 76);
    let mut near = None;
    if !opens_later {
        near.insert(opens()).until(|w| w.agents && w.listed && w.here()).await.expect("list");
    }
    let direct = async {
        while host.device.path(client.id()).expect("path").map(|p| p.relay) != Some(false) {
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(5), direct).await.expect("must start on the direct path");
    if had_lost_the_relay {
        leg.without_first.send_replace(true);
        sleep(Duration::from_secs(40)).await;
        leg.without_first.send_replace(false);
        timeout(Duration::from_secs(40), host.device.wait_online()).await.expect("the relay is there again");
    }
    net.stop_large(blocked);
    let at = Instant::now();
    let mut near = near.unwrap_or_else(opens);
    let answers = async {
        near.until(|w| w.agents && w.listed && w.here()).await.expect("list");
        for (w, words) in [(&mut near, "over the relay"), (&mut far, "here as well")] {
            let thread = w.desk.new_tab(Strip::Agent);
            w.say(thread, &format!("say {words}")).expect("ask");
            w.until(|w| w.has(thread, words)).await.expect("reply");
            eprintln!("from {blocked:?}, opens later {opens_later}: {words} after {:?}", at.elapsed());
        }
    };
    timeout(Duration::from_secs(40), answers).await.expect("the relay reaches both");
    drop((near, far));
    other.end().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

#[tokio::test]
async fn two_that_use_each_other_are_found_when_nothing_large_gets_from_one_to_the_other() {
    use_each_other(&[0], false, false).await;
}

#[tokio::test]
async fn a_window_that_opens_finds_who_uses_this_computer_when_nothing_large_gets_to_the_window() {
    use_each_other(&[0], true, false).await;
}

#[tokio::test]
async fn a_window_that_opens_finds_who_uses_this_computer_when_nothing_large_gets_through_at_all() {
    use_each_other(&[0, 1], true, false).await;
}

/// The line of who uses this computer loses its way over the relay then, and keeps the direct one.
#[tokio::test]
async fn a_window_that_opens_finds_who_uses_this_computer_also_when_that_one_had_lost_the_relay_for_a_while() {
    use_each_other(&[0], true, true).await;
}

/// What the first of both has of its usual line to the relay.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Usual {
    There,
    Gone,
    /// It was gone for a while. Who asks reaches the relay again, and the kit looks for its usual line only later.
    Later,
}

/// A window opens on one of both, and its call is heard first on a way where the answers get lost. Of two ways the other one is
/// good. A second call begins after three seconds, and comes again after one more. What is known by then also holds for the
/// next window, a few seconds later.
async fn opens(from: u8, ways: u8, usual: Usual) {
    let Two { net, relay, host, client, _leg: leg } = two(1).await;
    let other = Host::serve(client.clone(), "other");
    if ways == 2 {
        net.two_ways(0);
        net.two_ways(1);
    }
    let (here, there) = if from == 0 { (&host.device, &other) } else { (&client, &host) };
    let gone = async || {
        while here.path(there.device.id()).expect("path").is_some() {
            sleep(Duration::from_millis(20)).await;
        }
    };
    drop(there.pair(here).await);
    gone().await;
    if usual != Usual::There {
        leg.without_first.send_replace(true);
        offline(&host.device).await;
    }
    if usual == Usual::Later {
        sleep(Duration::from_secs(40)).await;
        leg.without_first.send_replace(false);
    }
    if ways == 2 {
        net.stop_large_on_the_first(&[1 - from]);
    } else {
        net.stop_large(&[1 - from]);
    }
    for (client, most) in [(80, 4800), (81, 2000)] {
        // Nova asks once a second whether the relay is there again.
        sleep(Duration::from_millis(3500)).await;
        let at = Instant::now();
        let mut window = Window::new(here.road(there.device.id()).expect("paired"), Saved::new(), client);
        let found = timeout(Duration::from_secs(25), window.until(|w| w.agents && w.listed && w.here())).await;
        let took = at.elapsed();
        eprintln!("from {from}, {ways} ways, the usual line {usual:?}: {took:?}, {}", found.is_ok());
        found.expect("there is a way that works").expect("list");
        assert!(took < Duration::from_millis(most), "{took:?}");
        drop(window);
        gone().await;
    }
    other.end().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

async fn offline(device: &Device) {
    while timeout(Duration::from_millis(20), device.wait_online()).await.is_ok() {
        sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn where_a_bad_way_is_heard_first_the_good_one_or_the_relay_is_taken() {
    opens(1, 2, Usual::There).await;
}

/// Then nobody else can bring the call than the other way.
#[tokio::test]
async fn where_a_bad_way_is_heard_first_the_good_one_is_taken_also_without_the_relay() {
    opens(1, 2, Usual::Gone).await;
}

#[tokio::test]
async fn where_a_bad_way_is_heard_first_the_good_one_is_taken_also_when_who_calls_has_no_relay() {
    opens(0, 2, Usual::Gone).await;
}

/// Nova reaches the relay on a line of its own by then.
#[tokio::test]
async fn a_computer_that_had_lost_the_relay_is_found_over_it_before_its_usual_line_is_back() {
    opens(1, 1, Usual::Later).await;
}

#[tokio::test]
async fn where_a_bad_way_is_heard_first_the_good_one_is_taken_also_before_the_usual_line_is_back() {
    opens(1, 2, Usual::Later).await;
}

/// The relay is gone for a moment when a window opens. Nothing is closed for its call then, because the direct way would be all
/// there is. But the other computer has a line here, and as long as that stands the kit sends the call only where it goes.
#[tokio::test]
async fn a_window_that_waits_gets_through_as_soon_as_the_relay_is_back() {
    let Two { net, relay, host, client, _leg: leg } = two(1).await;
    let other = Host::serve(client.clone(), "other");
    drop(other.pair(&host.device).await);
    let mut near = Window::new(host.pair(&client).await, Saved::new(), 83);
    near.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let direct = async {
        while host.device.path(client.id()).expect("path").map(|p| p.relay) != Some(false) {
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(5), direct).await.expect("must start on the direct path");
    leg.without_first.send_replace(true);
    offline(&host.device).await;
    net.stop_large(&[1]);
    let mut far = Window::new(host.device.road(client.id()).expect("paired"), Saved::new(), 84);
    let back = async {
        sleep(Duration::from_secs(4)).await;
        leg.without_first.send_replace(false);
        host.device.wait_online().await;
        Instant::now()
    };
    let listed = async {
        far.until(|w| w.agents && w.listed && w.here()).await.expect("list");
        Instant::now()
    };
    let both = timeout(Duration::from_secs(40), async { tokio::join!(back, listed) }).await;
    let (back, listed) = both.expect("the relay reaches it");
    let took = listed.saturating_duration_since(back);
    eprintln!("here {took:?} after the relay");
    assert!(took < Duration::from_secs(3), "{took:?}");
    drop((near, far));
    other.end().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

/// Each way takes 300 ms, so no greeting is done half a second after the answer. That is no loss: nobody waits for it and no line
/// is closed. The relay helps with none of these calls: who calls has lost it, or has a line on the direct way. How long a window
/// takes right after a greeting, and when there was none for a while.
async fn far_apart(uses_each_other: bool) -> [Duration; 2] {
    let Two { net, relay, host, client, _leg: leg } = two(300).await;
    // Parts of an answer that overtake each other are a loss of their own.
    net.fixed(300);
    let other = Host::serve(client.clone(), "other");
    let mut near = None;
    if uses_each_other {
        let near = near.insert(Window::new(host.pair(&client).await, Saved::new(), 85));
        near.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    } else {
        leg.without_first.send_replace(true);
        offline(&host.device).await;
    }
    drop(other.pair(&host.device).await);
    let mut took = [Duration::ZERO; 2];
    for (n, quiet) in [0, 6].into_iter().enumerate() {
        sleep(Duration::from_secs(quiet)).await;
        let at = Instant::now();
        let mut far = Window::new(host.device.road(other.device.id()).expect("paired"), Saved::new(), 86);
        let listed = timeout(Duration::from_secs(20), far.until(|w| w.agents && w.listed && w.here())).await;
        listed.expect("here").expect("list");
        took[n] = at.elapsed();
        drop(far);
        while !uses_each_other && host.device.path(other.device.id()).expect("path").is_some() {
            sleep(Duration::from_millis(20)).await;
        }
    }
    eprintln!("far apart, use each other {uses_each_other}: {took:?}");
    if let Some(mut near) = near {
        let thread = near.desk.new_tab(Strip::Agent);
        near.say(thread, "say still here").expect("ask");
        near.until(|w| w.has(thread, "still here")).await.expect("reply");
        assert_eq!(near.byes, 0, "a good line was closed");
    }
    other.end().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
    took
}

#[tokio::test]
async fn two_that_are_far_apart_and_use_each_other_do_not_wait_for_a_line() {
    let [soon, _] = far_apart(true).await;
    assert!(soon < Duration::from_secs(3), "{soon:?}");
}

#[tokio::test]
async fn who_is_far_away_and_has_no_relay_does_not_wait_for_the_next_line() {
    let [soon, later] = far_apart(false).await;
    assert!(soon < later + Duration::from_millis(600), "{soon:?}, and when it was quiet {later:?}");
}

/// What is said here does not arrive on the direct way. So far away it is sent again only about once a second, and the loss has to
/// be noticed all the same.
#[tokio::test]
async fn a_computer_on_the_other_side_of_the_world_hears_over_the_relay_what_is_said() {
    let Two { net, relay, host, client, _leg } = two(250).await;
    let logs = [&client, &host.device].map(|device| {
        let all = Arc::<std::sync::Mutex<String>>::default();
        let to = all.clone();
        device.logs_to(Arc::new(move |words| *to.lock().unwrap() += &format!("{words}\n")));
        all
    });
    let mut reader = Window::new(host.pair(&client).await, Saved::new(), 77);
    reader.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let thread = reader.desk.new_tab(Strip::Agent);
    reader.say(thread, "say ready").expect("ask");
    reader.until(|w| w.has(thread, "ready")).await.expect("first reply");
    let relayed = || client.path(host.device.id()).expect("path").map(|p| p.relay);
    assert_eq!(relayed(), Some(false), "must start on the direct path");
    net.stop_large(&[1]);
    let at = Instant::now();
    reader.say(thread, "say this has to arrive over the other route").expect("ask");
    let heard = reader.until(|w| w.has(thread, "this has to arrive over the other route"));
    timeout(Duration::from_secs(20), heard).await.expect("nobody noticed that it was lost").expect("reply");
    eprintln!("far away, reply after {:?}, over the relay {:?}", at.elapsed(), relayed());
    let [here, there] = logs.map(|log| log.lock().unwrap().clone());
    eprintln!("here:\n{here}there:\n{there}");
    assert!(here.contains("Connection to computer 1 ended: large packets got lost on the direct way.\n"), "{here}");
    assert!(there.contains("Connection from computer 1 ended: it was closed there.\n"), "{there}");
    for (log, name) in [(here, "Connection to computer 1"), (there, "Connection from computer 1")] {
        assert!(log.ends_with(&format!("{name} is up, over the relay.\n")), "{log}");
    }
    drop(reader);
    client.close().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

/// A VPN takes packets of 1,280 bytes and no larger ones. The kit finds that out by trying larger ones, and what it loses so are no
/// words. Here somebody only listens while the other side says a short word each second, and that line is good.
#[tokio::test]
async fn a_direct_way_that_takes_only_smaller_packets_is_kept() {
    let Two { net, relay, host, client, _leg } = two(250).await;
    net.stop_over(&[0, 1], 1252);
    let mut reader = Window::new(host.pair(&client).await, Saved::new(), 79);
    reader.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let thread = reader.desk.new_tab(Strip::Agent);
    let words: String = (0..40).map(|n| format!("say {n}\nsleep 1000\n")).collect();
    reader.say(thread, &(words + "say over")).expect("ask");
    let (mut went, mut by) = (vec![], None);
    let talks = async {
        while !reader.has(thread, "over") {
            let _ = timeout(Duration::from_millis(50), reader.step()).await;
            let now = client.path(host.device.id()).expect("path").map(|it| it.relay);
            if now != by {
                went.push(now);
                by = now;
            }
        }
    };
    timeout(Duration::from_secs(90), talks).await.expect("it says all of it");
    eprintln!("over the relay: {went:?}, {} packets were too large", net.count().large);
    assert!(net.count().large >= 3, "the kit tried none");
    let direct = went.iter().skip_while(|it| **it != Some(false)).count();
    assert_eq!(direct, 1, "it left the direct way, which was good: {went:?}");
    drop(reader);
    client.close().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

/// A VPN often takes only 1,280 bytes, less than the line learned before. Its packets get smaller then, and it stays where it is.
#[tokio::test]
async fn a_line_that_learned_large_packets_goes_on_where_only_1280_bytes_pass() {
    let Two { net, relay, host, client, _leg } = two(1).await;
    let mut reader = Window::new(host.pair(&client).await, Saved::new(), 78);
    reader.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let thread = reader.desk.new_tab(Strip::Agent);
    let long = |word: &str| format!("{word} ").repeat(1500).trim_end().to_owned();
    for (word, narrow) in [("wide", false), ("narrow", true), ("still", true)] {
        if narrow {
            net.stop_over(&[0, 1], 1280 - 28);
        }
        reader.say(thread, &format!("say {}", long(word))).expect("ask");
        let heard = timeout(Duration::from_secs(20), reader.until(|w| w.has(thread, &long(word)))).await;
        heard.expect("the packets did not get smaller").expect("reply");
        eprintln!("{word}: {} packets were too large", net.count().large);
        assert_eq!(net.count().large > 0, narrow, "{word}");
    }
    assert_eq!(reader.byes, 0, "it was closed for that");
    assert_eq!(client.path(host.device.id()).expect("path").map(|p| p.relay), Some(false));
    drop(reader);
    client.close().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}
