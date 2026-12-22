//! The code a phone scans: which computer, where it is met, and the secret that pairs once. It travels in a link's
//! fragment, which a browser never sends to the server that hosts the page.
use iroh::{EndpointAddr, EndpointId, RelayUrl};
use std::fmt;
use std::str::FromStr;

pub const SECRET: usize = 16;

#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    pub host: EndpointId,
    /// The relay the host was on when it made the code. Address lookup covers a later move.
    pub relay: Option<RelayUrl>,
    pub secret: [u8; SECRET],
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Where to dial a host: its key, and the relay if one is known.
pub fn address(host: EndpointId, relay: Option<RelayUrl>) -> EndpointAddr {
    let a = EndpointAddr::new(host);
    match relay {
        Some(r) => a.with_relay_url(r),
        None => a,
    }
}

impl fmt::Display for Ticket {
    /// `<host key>.<secret>.<relay host>`: hex and a host name, so it needs no escaping in a fragment.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let relay = self.relay.as_ref().and_then(|r| r.host_str()).unwrap_or("");
        write!(
            f,
            "{}.{}.{}",
            hex(self.host.as_bytes()),
            hex(&self.secret),
            relay
        )
    }
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ticket")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl FromStr for Ticket {
    type Err = String;
    /// A bare code or any link that ends in `#<code>`.
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || "That code is not from Nova. Scan the one your computer shows.".to_owned();
        let code = s.trim().rsplit('#').next().unwrap_or_default();
        let mut parts = code.splitn(3, '.');
        let key = parts.next().and_then(unhex::<32>).ok_or_else(bad)?;
        let secret = parts.next().and_then(unhex::<SECRET>).ok_or_else(bad)?;
        let relay = match parts.next().unwrap_or_default() {
            "" => None,
            host if host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) =>
            {
                let relay = format!("https://{host}/").parse().map_err(|_| bad())?;
                // A fully qualified DNS name may end with a dot.
                let name = host.strip_suffix('.').unwrap_or(host);
                if !iroh::defaults::prod::default_relay_map()
                    .urls::<Vec<_>>()
                    .iter()
                    .any(|r| {
                        r.host_str()
                            .is_some_and(|h| h.trim_end_matches('.').eq_ignore_ascii_case(name))
                    })
                {
                    return Err(bad());
                }
                Some(relay)
            }
            _ => return Err(bad()),
        };
        Ok(Ticket {
            host: EndpointId::from_bytes(&key).map_err(|_| bad())?,
            relay,
            secret,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket() -> Ticket {
        Ticket {
            host: iroh::SecretKey::from_bytes(&[7; 32]).public(),
            relay: Some("https://use1-1.relay.n0.iroh.link/".parse().unwrap()),
            secret: [9; SECRET],
        }
    }

    #[test]
    fn a_code_reads_back_bare_and_from_a_link() {
        let t = ticket();
        assert_eq!(t.to_string().parse::<Ticket>().unwrap(), t);
        let link = format!("https://example.test/go/#{t}");
        assert_eq!(link.parse::<Ticket>().unwrap(), t);
        let none = Ticket { relay: None, ..t };
        assert_eq!(none.to_string().parse::<Ticket>().unwrap(), none);
    }

    #[test]
    fn a_damaged_code_is_refused() {
        let good = ticket().to_string();
        for bad in [
            "",
            "hello",
            &good[1..],
            &good.replace('.', ""),
            &format!("{good}/../x"),
            &good.replace("relay", "re@lay"),
        ] {
            assert!(bad.parse::<Ticket>().is_err(), "{bad}");
        }
    }

    // A pasted ticket must not direct the client to a relay chosen by its author.
    #[test]
    fn remote_policy_ticket_only_names_a_configured_relay() {
        let good = ticket().to_string();
        assert!(good.parse::<Ticket>().is_ok());
        for host in ["localhost", "127.0.0.1", "relay.invalid"] {
            let changed = good.replace("use1-1.relay.n0.iroh.link", host);
            assert!(changed.parse::<Ticket>().is_err());
        }
    }

    #[test]
    fn debug_output_never_shows_the_secret() {
        let t = ticket();
        assert!(!format!("{t:?}").contains(&hex(&t.secret)));
    }
}
