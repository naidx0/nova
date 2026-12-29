//! The line to a site is opened while one still types its name or rests on it, so that Enter need not wait for that. Only
//! to where the person was before, and to what finds words for them: no other site hears that somebody thought of it.
//! It is the line and nothing else: no page is asked for.

use nova_desk::words;

use super::known::site;
use super::{seen, web};
use crate::nova::Nova;

/// Seconds until a site gets another one: the engine lets go of a line that nobody used, somewhere after twenty.
const STAYS: f64 = 20.0;

/// `https://example.com`: no more of an address is given on.
pub(super) fn origin(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once("://").filter(|(scheme, _)| matches!(*scheme, "http" | "https"))?;
    let host = rest.split(['/', '?', '#']).next().filter(|it| !it.is_empty() && !it.contains('@'))?;
    Some(&address[..scheme.len() + 3 + host.len()])
}

/// One is likely to go there next.
pub fn near(nova: &mut Nova, address: &str) {
    let Some(to) = origin(address) else { return };
    super::expects(nova);
    let finds = nova.desk.searches().1.split("%s").next().and_then(origin) == Some(to);
    let (clock, was) = (nova.clock, seen(nova));
    if !finds && !was.known.was_at(site(address)) || was.lines.get(to).is_some_and(|at| clock - at < STAYS) {
        return;
    }
    web(nova).lines.insert(to.into(), clock);
    seen(nova).pages.iter().for_each(|pages| pages.near(to));
}

/// Words may be typed next, or are: what finds them.
pub fn finds(nova: &mut Nova) {
    let to = nova.desk.searches().1.to_owned();
    near(nova, &to);
}

/// This stands where the address goes.
pub fn typed(nova: &mut Nova, text: &str) {
    // A file goes nowhere, and one of another computer is not asked for while one types.
    if nova.desk.search(text).is_none() {
        return;
    }
    match words::address(text) {
        Some((address, _)) => near(nova, &address),
        None => finds(nova),
    }
}
