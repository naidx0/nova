//! Connections once the person has a second computer: one list under three heads, by where each thing works. Which head
//! that is, is `nova_desk::works`; here it is drawn with the rows that a single computer has, too.

use nova_desk::connected::{Row, Stands, here};
use nova_desk::works::{self, Place, Plugged, Where};
use nova_desk::{Absent, Desk};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, NodeId, ui};

use super::connected::{self, act, group, of_server, with_plugin};
use super::{At, Page, whole};
use crate::glide::{self, Lines};
use crate::nova::Nova;
use crate::press::press;

/// The rows under one head, and which of its kinds stand there.
struct Under<'a> {
    at: Where,
    rows: Vec<Row>,
    plugins: Vec<&'a Plugged>,
}

fn all<'a>(d: &Desk, page: &'a Page, plugins: &'a [Plugged]) -> Vec<Under<'a>> {
    let groups = page.connected.groups(d);
    let of = |at| {
        let rows = groups.iter().find(|it| it.0 == at).map(|it| &it.1[..]).unwrap_or_default();
        let own = |row: &&Row| !matches!(row, Row::Server(id) if works::plugin_of(d, *id).is_some());
        Under {
            at,
            rows: rows.iter().filter(own).copied().collect(),
            plugins: plugins.iter().filter(|it| it.place.at == at).collect(),
        }
    };
    let all = [Where::Here, Where::There, Where::SignIn].map(of);
    all.into_iter().filter(|it| !it.rows.is_empty() || !it.plugins.is_empty()).collect()
}

/// Everything the keys can go to there, from top to bottom, before the computers themselves.
pub fn places(d: &Desk, page: &Page) -> Vec<At> {
    let plugins = works::plugins(d);
    let skills = page.skills.shown().iter().filter(|_| page.skills.open());
    let mut places: Vec<_> = skills.map(|it| At::Skill(it.key)).collect();
    for it in all(d, page, &plugins) {
        places.extend(it.rows.iter().copied().map(At::Connected));
        places.extend(it.plugins.iter().map(|it| At::Plugin(it.id)));
    }
    places
}

fn head(d: &Desk, at: Where) -> &'static str {
    match at {
        Where::Here => "Works here",
        Where::There if works::others(d).count() > 1 => "Needs another computer",
        Where::There => "Needs the other computer",
        Where::SignIn => "Needs a sign-in here",
    }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let plugins = works::plugins(d);
    let all = all(d, page, &plugins);
    let first = all.first().map(|it| it.at);
    ui!(retain doc, at =>
        <div class="plug-places">
            <div>{|doc: &mut Document, at| whole::draw(doc, at, nova, page)}</div>
            for it in all.iter(), key = head(d, it.at) {
                <div id={id_of(it.at)}>
                    {|doc: &mut Document, at| group(doc, at, nova, page, (head(d, it.at), &it.rows), (first == Some(it.at), false, it.at == Where::Here), |doc, at| {
                        ui!(retain doc, at => <div>
                            for plugin in it.plugins.iter(), key = plugin.id.to_string() {
                                <div>{|doc: &mut Document, at| with_plugin(doc, at, nova, page, plugin)}</div>
                            }
                        </div>)
                    })}
                </div>
            }
        </div>
    )
}

/// So long the row that somebody just signed in to is on its way up.
const RISES: f64 = 250.0;

/// Where each row and each head stands on the screen, by its name. A row that goes into another group is a new node there.
pub fn stand(doc: &mut Document) -> Lines {
    let all = doc.query_all(".plug-places :is(.plug-row, .plug-head)").unwrap_or_default();
    let mut lines: Lines = vec![];
    for it in all {
        let name = doc.query_all_in(it, ".plug-what > b").ok().and_then(|it| it.first().copied()).unwrap_or(it);
        lines.push((doc.text_content(name), it, doc.rect(it).raw().y));
    }
    // Two of one name are not told apart here, so they go nowhere.
    let twice = |name: &String| lines.iter().filter(|it| it.0 == *name).count() > 1;
    let names: Vec<_> = lines.iter().map(|it| it.0.clone()).filter(|it| twice(it)).collect();
    lines.retain(|it| !names.contains(&it.0));
    lines
}

/// What somebody signed in to goes up from where it stood, and what is between makes room for it as fast.
pub fn rises(doc: &mut Document, was: &Lines) {
    if doc.reduced_motion || was.is_empty() {
        return;
    }
    let now = stand(doc);
    glide::passes(doc, was, &now);
    for (name, node, y) in &now {
        let stood = was.iter().find(|it| it.0 == *name).map(|it| it.2 - y).filter(|by| by.abs() > 1.0);
        if let Some(by) = stood {
            glide::goes(doc, *node, Vec2::new(0.0, by), RISES);
        }
    }
}

fn id_of(at: Where) -> &'static str {
    match at {
        Where::Here => "works-here",
        Where::There => "works-there",
        Where::SignIn => "wants-sign-in",
    }
}

/// The computer that this needs, while it is away.
pub fn away(d: &Desk, place: Place) -> Option<Absent> {
    d.absent(place.needs.filter(|_| place.at == Where::There)?)
}

/// What is wrong here with a thing that works there, and the same thing on the other computers, each under its name with
/// what one can do there.
pub fn others(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row) -> NodeId {
    let d = &nova.desk;
    let wrong = works::wrong_here(&page.connected, d, row);
    let accounts = works::accounts(d, row);
    let stands: Vec<(usize, _, Stands)> = works::others_in(d, row)
        .into_iter()
        .filter_map(|(at, id)| Some((at, d.server(id)?, page.connected.alone(d, Row::Server(id)))))
        .collect();
    if wrong.is_none() && accounts.is_empty() && stands.is_empty() {
        return at;
    }
    ui!(retain doc, at =>
        <div class="centre-says plug-others">
            for (computer, account) in accounts.iter(), key = *computer { <p>{format!("On {}: {account}", d.nick(*computer))}</p> }
            if let Some(it) = &wrong {
                <p>{format!("Here: {}", it.about)}</p>
                if let Some((words, does)) = it.does.clone() {
                    <div class="centre-ways"><button id={format!("mends-{}", connected::id_of(row))} class="act" on:click={press(move |n| act(n, row, &does))}>{words}</button></div>
                }
            }
            for (computer, server, stands) in stands.iter(), key = server.id.to_string() {
                <div class="centre-says" role="group" aria-label={format!("On {}", d.nick(*computer))}>
                    <b>{format!("On {}", d.nick(*computer))}</b>
                    {|doc: &mut Document, at| of_server(doc, at, d, server, stands, true, page.tools == Some(server.id))}
                </div>
            }
        </div>
    )
}

/// It is somewhere else than here, so nothing of this computer is said of it.
pub fn is_here(d: &Desk, place: Place) -> bool {
    place.at != Where::There || here(d).is_none()
}
