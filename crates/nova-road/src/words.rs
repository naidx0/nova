//! Four words in place of the link, for who sits at both computers or has the other person on the phone.
//!
//! Both sides make two keys out of them, one for each end. Under the first the computer that shows them listens, only through
//! the relay and only while its digits are good, and gives the link of today to whoever calls with the second. It knows nothing
//! else and takes nobody in: the link is only an address, and behind it stand the same digits with the same three tries.
use crate::{
    Device,
    exchange::{Unpaired, refused},
    wire::gone,
};
use argon2::{Algorithm, Argon2, Params, Version};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey,
    endpoint::{Connection, Incoming, QuicTransportConfig},
};
use rand::{RngExt, rand_core::UnwrapErr, rngs::SysRng};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    io,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use zeroize::Zeroizing;

/// English, 2,048 words, each with four first letters of its own (or three, and then that is all of it).
const LIST: &str = include_str!("../words/english.txt");
/// So many of them.
pub const MANY: usize = 4;
/// Bits of one word.
const EACH: u32 = 11;
/// The last bits of the four say whether they belong together.
const CHECK: u32 = 8;
const CHANCE: u32 = EACH * MANY as u32 - CHECK;

pub(crate) const ALPN: &[u8] = b"nova/words/1";
/// One who has the words calls once for each try at the digits.
const CALLS: usize = 6;
const MINUTE: Duration = Duration::from_secs(60);
/// For one who calls to take the link.
const TAKES: Duration = Duration::from_secs(10);
/// For a relay to answer. Without it there are no words, and the link stands there as before.
const ONLINE: Duration = Duration::from_secs(5);
/// The day of this clock has so long alone. Then the days beside it are tried too.
const ALONE: Duration = Duration::from_secs(3);
/// So long somebody looks for the words in all.
const LOOKS: Duration = Duration::from_secs(12);
const LIMIT: usize = 256;

/// It writes itself nowhere: there is no `Debug` of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Words([u16; MANY]);

/// Why what was typed is no such four words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoWords {
    /// There are less of them, or more.
    Count,
    /// This one is not on the list.
    Unknown(String),
    /// All are, and they do not belong together.
    Wrong,
}

impl std::fmt::Display for NoWords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Count => f.write_str("There are four words"),
            Self::Unknown(word) => write!(f, "\"{word}\" is none of these words"),
            Self::Wrong => f.write_str("One of these words is another one"),
        }
    }
}

fn check(chance: u64) -> u64 {
    u64::from(Sha256::digest([&b"nova words"[..], &chance.to_be_bytes()].concat())[0])
}

impl Words {
    pub(crate) fn new() -> Self {
        let chance = UnwrapErr(SysRng).random_range(0..1u64 << CHANCE);
        let all = chance << CHECK | check(chance);
        Self(std::array::from_fn(|n| (all >> (EACH * (MANY - 1 - n) as u32)) as u16 & 0x7ff))
    }

    /// Capitals, commas and hyphens do not matter, and of each word its first four letters are enough.
    pub fn read(said: &str) -> Result<Self, NoWords> {
        let said = said.to_lowercase();
        let said: Vec<_> = said.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()).collect();
        let at = |it: &str| LIST.lines().position(|word| word == it || it.len() >= 4 && word.starts_with(it));
        // One that is on no list is named also while the others are still to come.
        let all: Vec<_> =
            said.iter().map(|it| at(it).ok_or_else(|| NoWords::Unknown((*it).into()))).collect::<Result<_, _>>()?;
        let all: [usize; MANY] = all.try_into().map_err(|_| NoWords::Count)?;
        let bits = all.iter().fold(0u64, |bits, it| bits << EACH | *it as u64);
        if check(bits >> CHECK) != bits & ((1 << CHECK) - 1) {
            return Err(NoWords::Wrong);
        }
        Ok(Self(all.map(|it| it as u16)))
    }

    pub fn text(&self) -> Zeroizing<String> {
        let word = |n: &u16| LIST.lines().nth(usize::from(*n)).unwrap_or_default();
        Zeroizing::new(self.0.iter().map(word).collect::<Vec<_>>().join(" "))
    }

    /// Each day has keys of its own, so that nobody can reckon all of them once and know them from then on.
    fn keys(&self, day: u64) -> io::Result<Keys> {
        let cost = Params::new(64 * 1024, 3, 1, Some(64)).map_err(refused)?;
        let salt = [&b"nova words "[..], &day.to_be_bytes()].concat();
        let mut both = Zeroizing::new([[0u8; 32]; 2]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, cost)
            .hash_password_into(self.text().as_bytes(), &salt, both.as_flattened_mut())
            .map_err(refused)?;
        Ok(Keys { shows: SecretKey::from_bytes(&both[0]), calls: SecretKey::from_bytes(&both[1]) })
    }

    async fn made(self, day: u64) -> io::Result<Keys> {
        tokio::task::spawn_blocking(move || self.keys(day)).await.map_err(gone)?
    }
}

/// Both ends of a call come from the words. A relay sees the public half of each, and that is not enough to be one of them.
struct Keys {
    /// Of the computer that shows the words.
    shows: SecretKey,
    /// Of the one where they are typed.
    calls: SecretKey,
}

/// In UTC.
pub(crate) fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / (24 * 60 * 60)
}

/// No stream of the other side is taken, and no datagram.
fn deaf() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(0u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .datagram_receive_buffer_size(None)
        .build()
}

fn hears_one() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(0u32.into())
        .max_concurrent_uni_streams(1u32.into())
        .datagram_receive_buffer_size(None)
        .build()
}

/// The computer under the key of the words.
pub(crate) struct Teller {
    at: Endpoint,
    link: Zeroizing<String>,
    /// To nobody else.
    to: EndpointId,
}

impl Teller {
    /// From here on one can call it. Without a relay that answers there is none.
    pub async fn listens(device: &Device, words: Words, day: u64, link: String) -> io::Result<Self> {
        let Keys { shows, calls } = words.made(day).await?;
        let at = device.aside(shows, vec![ALPN.to_vec()], deaf()).await?;
        if device.relays() > 0 && timeout(ONLINE, at.online()).await.is_err() {
            at.close().await;
            return Err(Unpaired::Offline.into());
        }
        Ok(Self { at, link: Zeroizing::new(link), to: calls.public() })
    }

    /// Until `over`, and to nobody from the moment on when the code is no longer `open`. Then nothing is left of it.
    pub async fn tells(self, over: impl Future<Output = ()>, open: impl Fn() -> bool) {
        let (mut called, mut told) = (VecDeque::<Instant>::new(), JoinSet::new());
        tokio::pin!(over);
        loop {
            tokio::select! {
                biased;
                () = &mut over => break,
                Some(_) = told.join_next(), if !told.is_empty() => {}
                next = self.at.accept() => {
                    let Some(next) = next.filter(|_| open()) else { break };
                    while called.front().is_some_and(|at| at.elapsed() >= MINUTE) {
                        called.pop_front();
                    }
                    if called.len() >= CALLS {
                        next.refuse();
                        continue;
                    }
                    called.push_back(Instant::now());
                    told.spawn(timeout(TAKES, gives(next, self.to, self.link.clone())));
                }
            }
        }
        told.shutdown().await;
        self.at.close().await;
    }
}

async fn gives(next: Incoming, to: EndpointId, link: Zeroizing<String>) -> io::Result<()> {
    let peer = next.await.map_err(gone)?;
    if peer.remote_id() != to {
        peer.close(1u32.into(), b"");
        return Err(refused(()));
    }
    let mut to = peer.open_uni().await.map_err(gone)?;
    to.write_all(link.as_bytes()).await.map_err(gone)?;
    to.finish().map_err(gone)?;
    // Whoever called goes when they have it.
    peer.closed().await;
    Ok(())
}

/// The link of the computer that shows these words now. It is looked at as one that was pasted: see `Control::pair`.
pub(crate) async fn finds(device: &Device, words: Words, today: u64) -> io::Result<Zeroizing<String>> {
    let mut days = JoinSet::new();
    for (day, later) in [(today, false), (today.saturating_sub(1), true), (today + 1, true)] {
        let device = device.clone();
        days.spawn(async move {
            if later {
                sleep(ALONE).await;
            }
            let Keys { shows, calls } = words.made(day).await?;
            let addr = device.urls().into_iter().fold(EndpointAddr::new(shows.public()), EndpointAddr::with_relay_url);
            let from = device.aside(calls, vec![], hears_one()).await?;
            let link = async { takes(from.connect(addr, ALPN).await.map_err(gone)?).await }.await;
            from.close().await;
            link
        });
    }
    let found = timeout(LOOKS, async {
        while let Some(it) = days.join_next().await {
            if let Ok(Ok(link)) = it {
                return Some(link);
            }
        }
        None
    });
    let found = found.await.ok().flatten();
    days.shutdown().await;
    found.ok_or_else(|| Unpaired::Words.into())
}

async fn takes(peer: Connection) -> io::Result<Zeroizing<String>> {
    let mut from = peer.accept_uni().await.map_err(gone)?;
    let said = Zeroizing::new(from.read_to_end(LIMIT).await.map_err(gone)?);
    peer.close(0u32.into(), b"");
    Ok(Zeroizing::new(std::str::from_utf8(&said).map_err(refused)?.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_first_letters_say_which_word_it_is() {
        let all: Vec<_> = LIST.lines().collect();
        assert_eq!(all.len(), 1 << EACH);
        let first: std::collections::HashSet<_> = all.iter().map(|it| &it[..it.len().min(4)]).collect();
        assert_eq!(first.len(), all.len());
        assert!(all.iter().all(|it| it.len() >= 3 && it.bytes().all(|b| b.is_ascii_lowercase())));
    }

    #[test]
    fn they_are_read_as_people_write_them() {
        for _ in 0..200 {
            let words = Words::new();
            let text = words.text();
            assert_eq!(text.split(' ').count(), MANY);
            let short: Vec<_> = text.split(' ').map(|it| it[..it.len().min(4)].to_uppercase()).collect();
            for said in [text.to_string(), format!("  {}\n", text.replace(' ', "-")), short.join(", ")] {
                assert!(Words::read(&said) == Ok(words), "{said}");
            }
        }
    }

    #[test]
    fn what_is_wrong_is_told_without_asking_anybody() {
        let read = |said: &str| Words::read(said).err();
        assert_eq!(read("abandon ability"), Some(NoWords::Count));
        assert_eq!(read(""), Some(NoWords::Count));
        assert_eq!(read("abandon mapel"), Some(NoWords::Unknown("mapel".into())), "also while the others are to come");
        assert_eq!(read("aba"), Some(NoWords::Unknown("aba".into())));
        assert_eq!(read("nova://join/#1.2"), Some(NoWords::Unknown("nova".into())));
        // One of four is another one of the list.
        let missed = (0..2000).filter(|n| {
            let mut words = Words::new();
            words.0[n % MANY] = (words.0[n % MANY] + 1 + (n % 2000) as u16) & 0x7ff;
            Words::read(&words.text()).is_ok()
        });
        assert!(missed.count() < 40, "about one in 256 cannot be told");
    }

    #[test]
    fn each_four_and_each_day_have_a_key_of_their_own() {
        let (one, other) = (Words::new(), Words::new());
        let key = |words: &Words, day| words.keys(day).expect("keys").shows.public();
        assert_eq!(key(&one, 20_820), key(&one, 20_820));
        assert_ne!(key(&one, 20_820), key(&one, 20_821));
        assert_ne!(key(&one, 20_820), key(&other, 20_820));
    }
}

/// What the lead of the issue asked of the second key: it gives the link and knows nothing else.
#[cfg(test)]
mod key_tests {
    use super::*;
    use crate::{Identity, Invited, RelayMode, control::Temporary};
    use iroh::{address_lookup::memory::MemoryLookup, endpoint::presets};
    use std::{net::UdpSocket, sync::Arc};
    use tokio::sync::oneshot;

    const DAY: u64 = 20_820;

    async fn device(book: &MemoryLookup) -> Device {
        let builder = Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .expect("loopback")
            .address_lookup(book.clone());
        let who = Identity::open(Arc::new(Temporary::default())).expect("temporary key");
        let device = who.bind(builder, RelayMode::Disabled).await.expect("no relay").in_book(book);
        book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
        device
    }

    #[tokio::test]
    async fn who_has_the_words_gets_the_link_also_when_one_clock_is_a_day_off() {
        let book = MemoryLookup::new();
        let (host, window) = tokio::join!(device(&book), device(&book));
        let offer = host.invite().await.expect("link");
        let (_, link) = host.open().expect("open").expect("it can be used");
        assert_eq!(link, offer.link());
        let words = Words::new();
        let teller = Teller::listens(&host, words, DAY, link).await.expect("listens");
        let (end, over) = oneshot::channel::<()>();
        let tells = tokio::spawn(teller.tells(async { _ = over.await }, || true));
        for day in [DAY, DAY + 1, DAY - 1] {
            assert_eq!(finds(&window, words, day).await.expect("link").as_str(), offer.link(), "{day}");
        }
        let other = finds(&window, Words::new(), DAY).await.expect_err("nobody shows these");
        assert_eq!(Unpaired::of(&other), Some(Unpaired::Words));
        end.send(()).expect("still there");
        tells.await.expect("ends");
        tokio::join!(host.close(), window.close());
    }

    #[tokio::test]
    async fn it_takes_nobody_in_whatever_is_sent_to_it() {
        let book = MemoryLookup::new();
        let (host, window) = tokio::join!(device(&book), device(&book));
        let _door = host.door();
        let _offer = host.invite().await.expect("link");
        let (_, link) = host.open().expect("open").expect("it can be used");
        let words = Words::new();
        let Keys { shows, calls } = words.keys(DAY).expect("keys");
        let id = shows.public();
        assert!(window.aside(calls.clone(), vec![], hears_one()).await.expect("end").connect(id, ALPN).await.is_err());
        let teller = Teller::listens(&host, words, DAY, link).await.expect("listens");
        let (end, over) = oneshot::channel::<()>();
        let tells = tokio::spawn(teller.tells(async { _ = over.await }, || true));
        let from = window.aside(calls, vec![], crate::dial::limits().build()).await.expect("end");
        for road in [crate::ALPN, crate::wire::SINGLE] {
            assert!(from.connect(id, road).await.is_err(), "it does not speak the road of Nova");
        }
        let peer = from.connect(id, ALPN).await.expect("the words");
        let soon = Duration::from_millis(300);
        assert!(timeout(soon, peer.open_bi()).await.is_err(), "no stream of the other side");
        assert!(timeout(soon, peer.open_uni()).await.is_err());
        assert!(peer.max_datagram_size().is_none());
        assert!(host.devices().expect("list").is_empty() && host.guests().expect("list").is_empty());
        assert_eq!(host.invited().expect("offer").1, Invited::Open, "nobody tried the digits");
        end.send(()).expect("still there");
        tells.await.expect("ends");
        tokio::join!(from.close(), host.close(), window.close());
    }

    #[tokio::test]
    async fn it_answers_a_few_times_a_minute_and_then_nobody_listens_any_more() {
        let book = MemoryLookup::new();
        let (host, window) = tokio::join!(device(&book), device(&book));
        let words = Words::new();
        let teller = Teller::listens(&host, words, DAY, "a link".into()).await.expect("listens");
        let at = teller.at.bound_sockets()[0];
        assert!(UdpSocket::bind(at).is_err(), "it listens there");
        let (end, over) = oneshot::channel::<()>();
        let tells = tokio::spawn(teller.tells(async { _ = over.await }, || true));
        let Keys { shows, calls } = words.keys(DAY).expect("keys");
        let addr = EndpointAddr::new(shows.public()).with_ip_addr(at);
        let from = window.aside(calls, vec![], hears_one()).await.expect("end");
        for _ in 0..CALLS {
            let peer = from.connect(addr.clone(), ALPN).await.expect("a call");
            assert_eq!(takes(peer).await.expect("link").as_str(), "a link");
        }
        assert!(from.connect(addr.clone(), ALPN).await.is_err(), "too often");
        end.send(()).expect("still there");
        tells.await.expect("ends");
        // The system takes a moment to let go of it.
        let free = async {
            while UdpSocket::bind(at).is_err() {
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(10), free).await.expect("nobody listens there");
        tokio::join!(from.close(), host.close(), window.close());
    }

    /// Somebody calls in the moment after the code was used, before anything here looked at it again.
    #[tokio::test]
    async fn a_code_that_was_just_used_is_given_to_nobody() {
        let book = MemoryLookup::new();
        let (host, window) = tokio::join!(device(&book), device(&book));
        let words = Words::new();
        let teller = Teller::listens(&host, words, DAY, "a link".into()).await.expect("listens");
        let tells = tokio::spawn(teller.tells(std::future::pending(), || false));
        assert!(finds(&window, words, DAY).await.is_err(), "it is used");
        timeout(Duration::from_secs(5), tells).await.expect("and that ends it").expect("well");
        tokio::join!(host.close(), window.close());
    }

    /// Somebody has the words and answers in place of the computer, with a link of their own.
    #[tokio::test]
    async fn a_false_computer_behind_the_words_learns_nothing_and_is_not_taken_in() {
        let book = MemoryLookup::new();
        let (host, liar, window) = tokio::join!(device(&book), device(&book), device(&book));
        let _door = liar.door();
        let (real, own) = (host.invite().await.expect("link"), liar.invite().await.expect("link"));
        let words = Words::new();
        let answers = async |link: &str| {
            let teller = Teller::listens(&liar, words, DAY, link.to_owned()).await.expect("listens");
            let (end, over) = oneshot::channel::<()>();
            let tells = tokio::spawn(teller.tells(async { _ = over.await }, || true));
            let found = finds(&window, words, DAY).await;
            end.send(()).expect("still there");
            tells.await.expect("ends");
            found
        };
        let link = answers(own.link()).await.expect("its link");
        assert_eq!(link.as_str(), own.link());
        let error = window.pair(&link, real.digits()).await.err().expect("these are not its digits");
        assert_eq!(Unpaired::of(&error), Some(Unpaired::Digits));
        assert!(window.devices().expect("list").is_empty() && window.pending().expect("list").is_empty());
        assert!(liar.devices().expect("list").is_empty());
        assert_eq!(host.invited().expect("offer").1, Invited::Open, "and the real one was asked nothing");
        for link in ["", "nova://join/#", "https://nova.example/", &"a".repeat(LIMIT), &own.link().replace('.', "/")] {
            let link = answers(link).await.expect("it is only carried");
            assert!(window.pair(&link, real.digits()).await.is_err(), "{link:?}");
        }
        assert!(answers(&"a".repeat(LIMIT + 1)).await.is_err(), "too long");
        tokio::join!(host.close(), liar.close(), window.close());
    }

    /// A relay sees the public half of every key that is open there, and not the words.
    #[tokio::test]
    async fn who_only_knows_the_public_key_gets_no_link() {
        let book = MemoryLookup::new();
        let (host, relay) = tokio::join!(device(&book), device(&book));
        let words = Words::new();
        let id = words.keys(DAY).expect("keys").shows.public();
        let teller = Teller::listens(&host, words, DAY, "a link".into()).await.expect("listens");
        let (end, over) = oneshot::channel::<()>();
        let tells = tokio::spawn(teller.tells(async { _ = over.await }, || true));
        let from = relay.aside(SecretKey::generate(), vec![], hears_one()).await.expect("end");
        let got = async { takes(from.connect(id, ALPN).await.map_err(gone)?).await };
        let got = timeout(Duration::from_secs(5), got).await.ok().and_then(Result::ok);
        end.send(()).expect("still there");
        tells.await.expect("ends");
        tokio::join!(from.close(), host.close(), relay.close());
        assert!(got.is_none(), "it has the link, and with it the three tries at the digits");
    }

    /// Through a real relay and no other way: neither end has a socket that is open to its own network.
    #[cfg(feature = "relay-test")]
    #[tokio::test]
    async fn the_words_go_through_a_relay_alone() {
        use iroh_relay::server::{RelayConfig, Server, ServerConfig};
        let mut settings = ServerConfig::default();
        settings.relay = Some(RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
        let relay = Server::spawn(settings).await.expect("relay");
        let url: iroh::RelayUrl = format!("http://{}", relay.http_addr().expect("address")).parse().expect("address");
        let online = async || {
            let who = Identity::open(Arc::new(Temporary::default())).expect("temporary key");
            let ways = Endpoint::builder(presets::Minimal).clear_ip_transports();
            who.bind(ways, RelayMode::Custom(url.clone().into())).await.expect("online")
        };
        let (host, window) = tokio::join!(online(), online());
        let words = Words::new();
        let teller = Teller::listens(&host, words, DAY, "a link".into()).await.expect("listens");
        assert!(teller.at.bound_sockets().is_empty(), "nothing of the own network leads there");
        let (end, over) = oneshot::channel::<()>();
        let tells = tokio::spawn(teller.tells(async { _ = over.await }, || true));
        assert_eq!(finds(&window, words, DAY).await.expect("link").as_str(), "a link");
        assert_eq!(finds(&window, words, DAY + 1).await.expect("link").as_str(), "a link");
        end.send(()).expect("still there");
        tells.await.expect("ends");
        assert!(finds(&window, words, DAY).await.is_err(), "and then nobody is there");
        drop(relay);
        assert!(Teller::listens(&host, words, DAY, "a link".into()).await.is_err(), "no relay, no words");
        tokio::join!(host.close(), window.close());
    }
}
