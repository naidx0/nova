//! One's own mailbox with a password that Google makes for Nova. The person signs in and makes it on Google's own page; here
//! stand the three steps, and one press takes it from the page into the key store. It is never drawn, kept or written down
//! on its way, and no agent has any part in it.

use nova_desk::View;
use nova_desk::adds::GOOGLE;
use nova_model::servers::{Works, is_address};
use nova_model::{Server, ThingId};
use nova_pages::{Holder, Making, Secret};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{page, seen, signed, web};
use crate::control::connected;
use crate::nova::Nova;
use crate::press::{hand, press, taken};

const TWO_STEPS: &str = "https://myaccount.google.com/signinoptions/two-step-verification";
const STEPS: [&str; 3] =
    ["1. Sign in at Google", "2. Write Nova as the name and press Create", "3. Use the password here"];
const NONE: &str = "Google makes such a password only when you sign in there in two steps. Switch that on, then come back. An \
                    account from work or school may not have them at all.";
const ADDRESS: &str = "makes-address";
const WHOSE: &str = "Write your whole address, with the @.";
const GONE: &str = "The password is not on the page any more. Make a new one.";

pub struct Makes {
    pub(super) thing: ThingId,
    /// Nothing until the person said it.
    address: Option<String>,
    /// It is asked for here.
    asks: bool,
    pub(super) far: Option<Making>,
    /// The person was sent to switch the second step on.
    steps: bool,
    sent: bool,
    /// What went wrong with the last one.
    wrong: Option<String>,
    /// What the page gives in a test, which has no engine.
    #[cfg(test)]
    pub(super) gives: Option<Secret>,
}

impl Makes {
    /// Another one stands there than the one that was refused.
    pub(super) fn is_at(&mut self, far: Option<Making>) {
        self.far = far;
        if far == Some(Making::Made) && self.wrong.is_some() {
            (self.sent, self.wrong) = (false, None);
        }
    }

    /// What stands there can be used. One that was refused is not taken the next time either, but with another address it is.
    fn usable(&self) -> bool {
        let again = self.wrong.as_ref().is_some_and(|why| self.asks || !why.contains("password"));
        self.far == Some(Making::Made) && (!self.sent || again)
    }
}

/// Google's page in Nova's own browser, with what to do there. Without an address it is asked for when it is needed.
pub fn begin(nova: &mut Nova, address: Option<&str>) {
    let (thing, address) = (signed::goes(nova, GOOGLE), address.map(Into::into));
    web(nova).makes = Some(Makes {
        thing,
        asks: address.is_none(),
        address,
        far: None,
        steps: false,
        sent: false,
        wrong: None,
        #[cfg(test)]
        gives: None,
    });
}

fn server<'a>(nova: &'a Nova, it: &Makes) -> Option<&'a Server> {
    nova.desk
        .servers()
        .into_iter()
        .find(|server| it.address.is_some() && server.reach.mailbox() == it.address.as_deref())
}

/// What went wrong, once it was sent off.
fn wrong(nova: &Nova, it: &Makes) -> Option<String> {
    let of = |server: &Server| if let Works::No(why) = &server.works { Some(why.clone()) } else { None };
    if it.sent && !connected::asks_now(nova) {
        connected::refused(nova).or_else(|| server(nova, it).and_then(of))
    } else {
        None
    }
}

/// The page closed, or the mailbox works: then the person is where their mail comes in, and the page with the password goes.
pub fn turn(nova: &mut Nova) {
    let Some(it) = &seen(nova).makes else { return };
    let thing = it.thing;
    if nova.desk.thing(thing).is_some_and(|it| it.settled) {
        web(nova).makes = None;
    } else if it.sent
        && !connected::asks_now(nova)
        && connected::refused(nova).is_none()
        && server(nova, it).is_some_and(|it| it.works == Works::Yes)
    {
        let says =
            format!("{} is connected. New mail comes to the Inbox.", it.address.as_deref().unwrap_or("Your inbox"));
        web(nova).makes = None;
        nova.act(|d| d.settle(thing, true));
        nova.act(|d| d.go(View::Control));
        nova.tell(says);
    } else {
        // The page is drawn anew only when something here changed.
        let wrong = wrong(nova, it);
        if it.wrong != wrong {
            web(nova).makes.iter_mut().for_each(|it| it.wrong.clone_from(&wrong));
        }
    }
}

/// The address stands in the field, or was said before.
fn uses(doc: &mut Document, thing: ThingId) {
    let said = doc.get_element_by_id(ADDRESS).map(|it| doc.input_value(it).trim().to_owned());
    hand(doc, move |n| {
        if let Some(said) = said {
            if !is_address(&said) {
                n.tell(WHOSE);
                return n.focus_on(ADDRESS, None);
            }
            web(n).makes.iter_mut().for_each(|it| it.address = Some(said.clone()));
        }
        takes(n, thing);
    });
}

/// The person's press, and the only way.
fn takes(nova: &mut Nova, thing: ThingId) {
    #[cfg(test)]
    if let Some(it) = web(nova).makes.as_mut().and_then(|it| it.gives.take()) {
        return took(nova, thing, Some(it));
    }
    let post = nova.post();
    seen(nova).with(thing, |pages, id| {
        pages.takes_made(id, move |it| post.send(move |n: &mut Nova| took(n, thing, it)));
    });
}

fn took(nova: &mut Nova, thing: ThingId, made: Option<Secret>) {
    let Some(made) = made else { return nova.tell(GONE) };
    let Some(it) = web(nova).makes.as_mut().filter(|it| it.thing == thing) else { return };
    let Some(address) = it.address.clone() else { return };
    (it.sent, it.wrong) = (true, None);
    connected::brings(nova, &address, &made.into_words());
}

fn goes(nova: &mut Nova, thing: ThingId, address: &str, steps: bool) {
    web(nova).makes.iter_mut().for_each(|it| (it.steps, it.far) = (steps, None));
    seen(nova).with(thing, |pages, id| pages.go(id, address));
}

pub fn foot(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    // One question at a time, and none where an agent has the page.
    let free =
        page(nova, thing).is_some_and(|it| !matches!(it.held, Holder::Agent(_))) && !super::wishes::stands(nova, thing);
    let it = seen(nova).makes.as_ref().filter(|it| it.thing == thing && free && !signed::asks_now(nova, thing));
    let wrong = it.and_then(|it| it.wrong.as_ref());
    ui!(retain doc, at =>
        <div class="page-signs">
            if let Some(it) = it {
                <div class="page-sign">
                    <div class="glass floats page-yours page-makes" role="group" aria-label="Connect your inbox">
                        <b class="fades">{it.address.as_deref().unwrap_or("Gmail")}</b>
                        if let Some(why) = wrong {
                            <p role="status">{why}</p>
                        } else if it.sent {
                            <p role="status">"Trying it"</p>
                        } else if it.far == Some(Making::Nothing) {
                            <p role="status">{NONE}</p>
                        } else {
                            <div class="page-makes-steps">
                                for (n, step) in STEPS.iter().enumerate(), key = n {
                                    <p class:now={n == match it.far { Some(Making::Made) => 2, Some(_) => 1, None => 0 }}>{*step}</p>
                                }
                            </div>
                        }
                        if it.asks && it.far == Some(Making::Made) {
                            <input id={ADDRESS} class="types" type="text" autocomplete="off" placeholder="Your Gmail address" aria-label="Your Gmail address"
                                on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Enter) { taken(ev); uses(doc, thing) }}/>
                        }
                        <span class="page-sign-acts">
                            <button id="makes-no" class="act page-way" on:click={press(move |n| web(n).makes = None)}>"Not now"</button>
                            if it.far == Some(Making::Nothing) {
                                <button id="makes-steps" class="act page-way main" on:click={press(move |n| goes(n, thing, TWO_STEPS, true))}>"Switch it on"</button>
                            } else if it.far.is_none() && it.steps {
                                <button id="makes-back" class="act page-way main" on:click={press(move |n| goes(n, thing, GOOGLE, false))}>"It is on"</button>
                            }
                            if it.usable() {
                                <button id="makes-use" class="act page-way main" title="Into the key store of this computer" on:click={move |doc: &mut Document, _: &mut Event| uses(doc, thing)}>"Use this for my inbox"</button>
                            }
                        </span>
                    </div>
                </div>
            }
        </div>
    )
}
