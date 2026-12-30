//! Slack through an app of the person's own. They sign in there and press Create, in Nova's own browser and with everything
//! filled in; Nova takes the number of that app from its page and goes on with the usual sign-in. The number is no secret,
//! and nothing else is read there.

use nova_desk::{Over, View};
use nova_model::servers::{Login, Reach, Works, is_slack_app, slack_form};
use nova_model::{Server, ThingId};
use nova_pages::Holder;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{page, seen, signed, web};
use crate::control::{self, connect, connected};
use crate::nova::Nova;
use crate::press::{hand, press, taken};

const STEPS: [&str; 3] = ["1. Sign in at Slack", "2. Choose your workspace, press Next, then Create", "3. Press Allow"];
const NUMBER: &str = "slack-number";
const NONE: &str = "A Client ID is two numbers with a dot";

pub struct Own {
    thing: ThingId,
    /// Where Slack takes calls.
    url: &'static str,
    /// Where the person pressed.
    from: (View, Over),
    /// It stays though no talk waits for it.
    kept: bool,
    /// What was filled in got lost on the way through their sign-in, and was brought back once.
    again: bool,
    app: Option<String>,
    /// The person writes it themselves.
    writes: bool,
    /// It was sent off with that number.
    sent: bool,
    /// Slack was asked to let them in.
    waited: bool,
    /// The person is at this now, and nowhere else.
    here: bool,
}

#[cfg(test)]
impl Own {
    pub(super) fn went_again(&self) -> bool {
        self.again
    }

    /// Its number is known, and it is on its way.
    pub(super) fn knows(&mut self, app: &str) {
        (self.app, self.sent) = (Some(app.into()), true);
    }
}

pub fn begin(nova: &mut Nova, url: &'static str) {
    let from = (nova.desk.front(), nova.desk.over());
    // One app is enough for all who wait for it, so its page is there once.
    let open = seen(nova).slack.as_ref().map(|it| it.thing);
    if let Some(thing) = open.filter(|it| nova.desk.thing(*it).is_some_and(|it| !it.settled)) {
        // A number that was not taken is sent off once more.
        let sent = connected::asks_now(nova);
        web(nova).slack.iter_mut().for_each(|it| (it.from, it.sent) = (from, it.sent && sent));
        return nova.act(|d| d.go(View::Thing(thing)));
    }
    let thing = signed::goes(nova, &slack_form(url));
    web(nova).slack = Some(Own {
        thing,
        url,
        from,
        kept: false,
        again: false,
        app: None,
        writes: false,
        sent: false,
        waited: false,
        here: true,
    });
}

/// The yes was said outside of a talk, so no talk ends it.
pub fn keeps(nova: &mut Nova) {
    web(nova).slack.iter_mut().for_each(|it| it.kept = true);
}

/// Its number stands on the page.
pub(super) fn came(nova: &mut Nova, thing: ThingId, app: String) {
    if let Some(it) = web(nova).slack.as_mut().filter(|it| it.thing == thing && !it.sent) {
        it.app = Some(app);
    }
}

fn server<'a>(nova: &'a Nova, it: &Own) -> Option<&'a Server> {
    let (d, reach) = (&nova.desk, Reach::Address(it.url.into()));
    d.servers().into_iter().find(|one| one.reach == reach && d.host_of(one.id.0) == nova_desk::connected::here(d))
}

/// The list of their apps, without the form.
fn lost(nova: &Nova, it: &Own) -> bool {
    let list = slack_form(it.url);
    let list = list.split('?').next().unwrap_or_default();
    page(nova, it.thing).is_some_and(|at| {
        let rest = at
            .address
            .strip_prefix(list)
            .filter(|rest| rest.trim_start_matches('/').is_empty() || rest.starts_with('?'));
        rest.is_some_and(|rest| !rest.contains("manifest_json"))
    })
}

fn fills_in(nova: &mut Nova) {
    let Some(it) = &mut web(nova).slack else { return };
    it.again = true;
    let (thing, form) = (it.thing, slack_form(it.url));
    seen(nova).with(thing, |pages, id| pages.go(id, &form));
}

pub fn turn(nova: &mut Nova) {
    let Some(it) = &seen(nova).slack else { return };
    let (thing, there) = (it.thing, server(nova, it).map(|one| (one.id, one.login, one.works.clone())));
    let shut = nova.desk.thing(thing).is_some_and(|it| it.settled);
    if !it.sent {
        if shut {
            web(nova).slack = None;
            connect::without_app(nova);
        } else if !it.kept && !connect::waits_for_app(nova) {
            web(nova).slack = None;
            nova.act(|d| d.settle(thing, true));
        } else if let Some(app) = it.app.clone().filter(|_| !connected::asks_now(nova)) {
            let url = it.url;
            web(nova).slack.iter_mut().for_each(|it| it.sent = true);
            connect::through_app(nova, url, &app);
        } else if !it.again && lost(nova, it) {
            fills_in(nova);
        }
        return;
    }
    // One from before is there while the new one is on its way.
    let Some((id, login, works)) = there.filter(|_| !connected::asks_now(nova)) else {
        // It was not even written down, and the card says why.
        if shut {
            web(nova).slack = None;
        }
        return;
    };
    let (waited, here, from) = (it.waited, it.here, it.from);
    if !shut {
        nova.act(|d| d.settle(thing, true));
    }
    let waits = login == Some(Login::Waiting);
    let done = login == Some(Login::Saved) && works == Works::Yes;
    // Not let in: its row says why.
    let over = waited && !waits && (login != Some(Login::Saved) || matches!(works, Works::No(_)));
    if done || over {
        web(nova).slack = None;
        if here {
            goes_back(nova, from);
        }
        if done {
            nova.tell("Slack is connected");
        }
    } else if waits {
        let here = nova.desk.front() == View::Allow(id);
        // Between the two pages stands whatever was behind them, so only from here on it is asked where one is.
        if (waited, was_here(nova)) != (true, here) {
            web(nova).slack.iter_mut().for_each(|it| (it.waited, it.here) = (true, here));
        }
    }
}

fn was_here(nova: &Nova) -> bool {
    seen(nova).slack.as_ref().is_some_and(|it| it.here)
}

fn goes_back(nova: &mut Nova, (view, over): (View, Over)) {
    if over == Over::Settings {
        control::open(nova, control::List::Connected);
    } else if view == View::Control || nova.desk.has_tab(view) {
        nova.act_then_type(|d| d.go(view));
    }
}

fn writes(nova: &mut Nova) {
    web(nova).slack.iter_mut().for_each(|it| it.writes = true);
    nova.focus_on(NUMBER, None);
}

/// The person wrote the number themselves.
fn uses(doc: &mut Document) {
    let said = doc.get_element_by_id(NUMBER).map(|it| doc.input_value(it).trim().to_owned()).unwrap_or_default();
    hand(doc, move |n| {
        if is_slack_app(&said) {
            web(n).slack.iter_mut().for_each(|it| (it.app, it.sent) = (Some(said.clone()), false));
        } else {
            n.tell(NONE);
            n.focus_on(NUMBER, None);
        }
    });
}

pub(super) fn is_at(nova: &Nova, thing: ThingId) -> bool {
    seen(nova).slack.as_ref().is_some_and(|it| it.thing == thing)
}

pub(super) fn foot(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    // One question at a time, and none where an agent has the page.
    let free =
        page(nova, thing).is_some_and(|it| !matches!(it.held, Holder::Agent(_))) && !super::wishes::stands(nova, thing);
    let it = seen(nova).slack.as_ref().filter(|_| is_at(nova, thing) && free && !signed::asks_now(nova, thing));
    let wrong = it.filter(|it| it.sent).and_then(|_| connected::refused(nova));
    ui!(retain doc, at =>
        <div class="page-signs">
            if let Some(it) = it {
                <div class="page-sign">
                    <div class="glass floats page-yours page-makes" role="group" aria-label="Connect Slack">
                        <b class="fades">"Connect Slack"</b>
                        <div class="page-makes-steps">
                            if let Some(why) = &wrong {
                                <p class="now" role="status">{why}</p>
                            } else if it.app.is_some() {
                                <p class="now" role="status">"Slack asks for your Allow next"</p>
                            } else if it.writes {
                                <p class="now">"Copy it from Basic Information"</p>
                            } else {
                                for (n, step) in STEPS.iter().enumerate(), key = n { <p class="now">{*step}</p> }
                            }
                            if it.writes && (it.app.is_none() || wrong.is_some()) {
                                <input id={NUMBER} class="types" type="text" autocomplete="off" placeholder="Client ID" aria-label="Client ID"
                                    on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Enter) { taken(ev); uses(doc) }}/>
                            }
                        </div>
                        if it.app.is_none() || wrong.is_some() {
                            <span class="page-sign-acts">
                                <button id="slack-no" class="act page-way" on:click={press(move |n| n.act(|d| d.settle(thing, true)))}>"Not now"</button>
                                if it.again && lost(nova, it) { <button id="slack-again" class="act page-way" on:click={press(fills_in)}>"Fill it in again"</button> }
                                if it.writes {
                                    <button id="slack-use" class="act page-way main" on:click={move |doc: &mut Document, _: &mut Event| uses(doc)}>"Use it"</button>
                                } else {
                                    <button id="slack-writes" class="act page-way" on:click={press(writes)}>"Paste the Client ID"</button>
                                }
                            </span>
                        }
                    </div>
                </div>
            }
        </div>
    )
}
