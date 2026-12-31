//! Where a thing opens and how it goes away, one line for each. A line says what is there, what is pressed and what stands then:
//! `[Shop (a.example >b.example)]` is a tab with a session and its side, `>` is in front there, `!` has the keyboard, `~` is a
//! side that the person hid, and `*` the tab one is in.
//!
//! What is opened from a session stands in the side of that session. What one asks for by itself is a tab. One thing stands in
//! one place. What an agent opens takes neither the front nor the keyboard, and never stands beside another session. Only
//! what the person asked it to show comes in front there, unless they are in something else beside it.
#![allow(clippy::unwrap_used)]

use crate::world::*;
use nova_desk::*;
use nova_model::*;

struct Stage {
    app: App,
    pc: Vec<Engine>,
    space: WorkspaceId,
    /// Shop works, Taxes rests, and Helper helps Shop.
    shop: ThingId,
    taxes: ThingId,
    helper: ThingId,
}

/// Shop is in front.
fn stage() -> Stage {
    let mut pc = vec![Engine::new("PC", 7)];
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let [shop, taxes, helper] = ["Shop", "Taxes", "Helper"].map(|name| pc[0].thread(space, name));
    pc[0].change(shop, |t| t.mark = Mark::Working { work: Work::Run });
    pc[0].change(helper, |t| (t.from, t.behind) = (Some(shop), true));
    let mut s = Stage { app: App::new(1, 7), pc, space, shop, taxes, helper };
    s.rest();
    s.desk().go(View::Thing(shop));
    s.rest();
    s
}

fn site(name: &str) -> Kind {
    Kind::Page { url: format!("https://{name}"), profile: Profile::Mine }
}

fn file(name: &str) -> Kind {
    Kind::Page { url: format!("file:///work/{name}"), profile: Profile::Mine }
}

impl Stage {
    fn rest(&mut self) {
        self.app.settle(&mut self.pc, &mut Rng(7));
    }

    fn desk(&mut self) -> &mut Desk {
        &mut self.app.desk
    }

    fn named(&self, name: &str) -> ThingId {
        let mut all = self.pc[0].things();
        all.reverse();
        all.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no {name}")).id
    }

    fn says(&self, view: View) -> String {
        match view {
            View::New(_) => "new".into(),
            View::Thing(id) => self.app.desk.thing(id).map_or("gone".into(), |t| t.name.clone()),
            View::Plan(_) => "plan".into(),
            View::Changes(_) => "changes".into(),
            View::Windows(_) => "window".into(),
            View::Helpers(_) => "helpers".into(),
            View::Inbox(_) => "Inbox beside".into(),
            View::Trace(_) => "trace".into(),
            View::Usage => "usage".into(),
            View::Allow(_) => "allow".into(),
            View::Control => "Inbox".into(),
        }
    }

    fn stands(&self) -> String {
        let (desk, mut all) = (&self.app.desk, vec![]);
        for open in desk.tabs() {
            // Every tab is looked at from in front, and only a copy of the desk could do that. Its parts are enough.
            let tab = desk.tab().filter(|t| t.id == open.id);
            let says = tab.map_or_else(|| self.says(open.main), |tab| self.inside(tab));
            all.push(if open.here { format!("*[{says}]") } else { format!("[{says}]") });
        }
        if desk.tab().is_none() {
            all.push("*Inbox".into());
        }
        if desk.over() != Over::Nothing {
            all.push(format!("under {:?}", desk.over()));
        }
        all.join(" ")
    }

    fn inside(&self, tab: &Tab) -> String {
        let desk = &self.app.desk;
        let panes: Vec<_> = tab
            .panes()
            .iter()
            .map(|pane| {
                let key = if pane.id == tab.at { "!" } else { "" };
                let tools = tab.tools(pane.id);
                if tools.is_empty() {
                    let hides = matches!(desk.aside(pane.id), Some(Aside::Hidden(_)));
                    let is_talk = desk.talk_of(pane.id).is_some_and(|it| pane.view == View::Thing(it));
                    return format!("{key}{}{}", self.says(pane.view), if hides && is_talk { " ~" } else { "" });
                }
                let one = |it: &View| format!("{}{}", if *it == pane.view { ">" } else { "" }, self.says(*it));
                format!("{key}({})", tools.iter().map(one).collect::<Vec<_>>().join(" "))
            })
            .collect();
        panes.join(" ")
    }

    // What people and agents do.

    /// With Cmd, Ctrl or the middle button. With Shift too it comes to the front.
    fn cmd(&mut self, front: bool, does: impl FnOnce(&mut Desk)) {
        let was = self.desk().opens_in_a_tab(front);
        does(self.desk());
        self.desk().opened_in_a_tab(was);
    }

    /// It opens this because the person asked to see it.
    fn asked(&mut self, name: &str) -> ThingId {
        let id = ThingId(self.pc[0].id());
        let kind = Kind::Page { url: format!("https://{name}"), profile: Profile::Agents };
        let it = Thing::new(id, self.space, kind, name.into(), self.pc[0].now);
        self.pc[0].put(Thing { from: Some(self.shop), wanted: true, ..it });
        self.rest();
        id
    }

    fn agent(&mut self, by: ThingId, kind: Kind, name: &str, behind: bool) -> ThingId {
        let id = ThingId(self.pc[0].id());
        let kind = match kind {
            Kind::Page { url, .. } => Kind::Page { url, profile: Profile::Agents },
            other => other,
        };
        let it = Thing::new(id, self.space, kind, name.into(), self.pc[0].now);
        self.pc[0].put(Thing { from: Some(by), behind, ..it });
        self.rest();
        id
    }

    fn pane(&self, view: View) -> PaneId {
        self.app.desk.tab().unwrap().pane_of(view).unwrap()
    }

    fn turns(&mut self) {
        let pane = self.pane(View::Thing(self.shop));
        self.desk().turn_side(pane);
    }

    fn command(&mut self) {
        let pane = self.app.desk.tab().unwrap().at;
        let new = self.desk().new_beside(pane).unwrap();
        self.desk().start(new, Kind::Terminal { shell: None }, "npm test");
    }
}

type Does = fn(&mut Stage);

/// Every line that is not so, all at once.
fn all_so(lines: &[(&str, Does, &str)]) {
    let mut wrong = vec![];
    for (says, does, stands) in lines {
        let mut s = stage();
        does(&mut s);
        s.rest();
        let is = s.stands();
        println!("{says}\n    {is}");
        if is != *stands {
            wrong.push(format!("{says}\n    is      {is}\n    must be {stands}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {}\n{}", wrong.len(), lines.len(), wrong.join("\n"));
}

fn link(s: &mut Stage, name: &str) {
    let shop = s.shop;
    s.desk().page_beside(shop, site(name), name);
    s.rest();
}

fn tidies(s: &mut Stage, many: usize) {
    let shop = s.shop;
    assert_eq!(s.desk().close_beside(shop, &[]), many);
    s.rest();
}

#[test]
fn everything_opens_where_the_table_says() {
    all_so(&[
        // A press in a talk.
        ("a link in a talk", |s| link(s, "a.example"), "*[Shop !(>a.example)]"),
        ("a second one", |s| (link(s, "a.example"), link(s, "b.example")).1, "*[Shop !(a.example >b.example)]"),
        (
            "one that stands there already, behind another",
            |s| (link(s, "a.example"), link(s, "b.example"), link(s, "a.example")).2,
            "*[Shop !(>a.example b.example)]",
        ),
        (
            "a link while the side is hidden",
            |s| (link(s, "a.example"), s.turns(), link(s, "b.example")).2,
            "*[Shop !(a.example >b.example)]",
        ),
        (
            "one that stands there already, in a side that is hidden",
            |s| (link(s, "a.example"), s.turns(), link(s, "a.example")).2,
            "*[Shop !(>a.example)]",
        ),
        (
            "a localhost by two of its names",
            |s| {
                let shop = s.shop;
                s.desk().follow(shop, "http://localhost:3000");
                s.rest();
                s.desk().follow(shop, "http://127.0.0.1:3000/");
            },
            "*[Shop !(>localhost:3000)]",
        ),
        ("a file", |s| _ = s.app.desk.page_beside(s.shop, file("a.md"), "a.md"), "*[Shop !(>a.md)]"),
        ("a picture", |s| _ = s.app.desk.page_beside(s.shop, file("a.png"), "a.png"), "*[Shop !(>a.png)]"),
        ("a command", |s| s.command(), "*[Shop !(>npm test)]"),
        ("a command from its side", |s| (link(s, "a.example"), s.command()).1, "*[Shop !(a.example >npm test)]"),
        ("the plan", |s| s.app.desk.go(View::Plan(s.shop)), "*[!Shop (>plan)]"),
        ("the changes", |s| s.app.desk.go(View::Changes(s.shop)), "*[Shop !(>changes)]"),
        ("a window that is lent", |s| s.app.desk.go(View::Windows(s.shop)), "*[!Shop (>window)]"),
        ("a helper", |s| s.app.desk.look_beside(s.shop, s.helper), "*[Shop !(>Helper)]"),
        (
            "a session named in a talk goes to that session",
            |s| {
                let link = format!("nova:{}", &s.taxes.0.simple().to_string());
                assert!(s.app.desk.follow(s.shop, &link));
            },
            "[Shop] *[!Taxes]",
        ),
        (
            "and one press is back",
            |s| {
                s.app.desk.go(View::Thing(s.taxes));
                s.desk().run(Command::LastTab);
            },
            "*[!Shop] [Taxes]",
        ),
        // From the side it is the same session.
        (
            "a link in a page of the side",
            |s| {
                link(s, "a.example");
                let page = s.named("a.example");
                s.desk().page_beside(page, site("b.example"), "b.example");
            },
            "*[Shop !(a.example >b.example)]",
        ),
        // In a split each session has its own side.
        (
            "a link in the second talk of a split",
            |s| {
                let at = s.pane(View::Thing(s.shop));
                s.app.desk.put_down(Hold::Thing(s.taxes), Onto::Pane(at, Side::Right));
                s.app.desk.page_beside(s.taxes, site("a.example"), "a.example");
            },
            "*[Shop Taxes !(>a.example)]",
        ),
        (
            "a link in the first talk of a split",
            |s| {
                let at = s.pane(View::Thing(s.shop));
                s.app.desk.put_down(Hold::Thing(s.taxes), Onto::Pane(at, Side::Right));
                link(s, "a.example");
            },
            "*[Shop !(>a.example) Taxes]",
        ),
        // With Cmd, Ctrl or the middle button.
        (
            "a link with Cmd",
            |s| {
                let shop = s.shop;
                s.cmd(false, |d| d.page_beside(shop, site("a.example"), "a.example"));
            },
            "*[!Shop] [a.example]",
        ),
        (
            "a file with Cmd and Shift",
            |s| {
                let shop = s.shop;
                s.cmd(true, |d| d.page_beside(shop, file("a.md"), "a.md"));
            },
            "[Shop] *[!a.md]",
        ),
        (
            "a helper with Cmd",
            |s| {
                let (shop, helper) = (s.shop, s.helper);
                s.cmd(false, |d| d.look_beside(shop, helper));
            },
            "*[!Shop] [Helper]",
        ),
        (
            "a helper with Cmd that stands in the side comes out of it",
            |s| {
                let (shop, helper) = (s.shop, s.helper);
                s.desk().look_beside(shop, helper);
                s.cmd(false, |d| d.look_beside(shop, helper));
            },
            "*[!Shop] [Helper]",
        ),
        (
            "a session of the list with Cmd",
            |s| {
                let taxes = s.taxes;
                s.cmd(false, |d| d.go(View::Thing(taxes)));
            },
            "*[!Shop] [Taxes]",
        ),
        (
            "a session with Cmd twice is there once",
            |s| {
                let taxes = s.taxes;
                (0..2).for_each(|_| s.cmd(false, |d| d.go(View::Thing(taxes))));
            },
            "*[!Shop] [Taxes]",
        ),
        // What one asks for by itself.
        ("a line of the list", |s| s.app.desk.go(View::Thing(s.taxes)), "[Shop] *[!Taxes]"),
        (
            "a line of the list from an empty new tab, which becomes it",
            |s| {
                s.desk().new_tab(Strip::Agent);
                s.app.desk.go(View::Thing(s.taxes));
            },
            "[Shop] *[!Taxes]",
        ),
        (
            "a card of the Inbox, or a note of the system",
            |s| {
                s.desk().go(View::Control);
                s.app.desk.go(View::Thing(s.taxes));
            },
            "[Shop] *[!Taxes]",
        ),
        (
            "a session found in Find",
            |s| {
                s.desk().run(Command::Find);
                s.app.desk.go_to(s.taxes, None);
            },
            "[Shop] *[!Taxes]",
        ),
        (
            "a page found in Find stands with its session",
            |s| {
                link(s, "a.example");
                s.app.desk.go(View::Thing(s.taxes));
                s.desk().run(Command::Find);
                let page = s.named("a.example");
                s.desk().go(View::Thing(page));
            },
            "*[Shop !(>a.example)] [Taxes]",
        ),
        (
            "a page found in Find whose session has no tab",
            |s| {
                link(s, "a.example");
                s.app.desk.go(View::Thing(s.taxes));
                let first = s.desk().tabs()[0].id;
                s.desk().close_tab(first);
                let page = s.named("a.example");
                s.desk().go(View::Thing(page));
            },
            "[Taxes] *[Shop !(>a.example)]",
        ),
        (
            "a link that is asked for as a tab",
            |s| s.app.desk.page_as_tab(s.shop, site("a.example"), "a.example"),
            "[Shop] *[!a.example]",
        ),
        // What an agent opens.
        (
            "a page that an agent shows in an empty side",
            |s| _ = s.agent(s.shop, site("a.example"), "a.example", false),
            "*[!Shop (>a.example)]",
        ),
        (
            "a page that an agent opens for itself",
            |s| _ = s.agent(s.shop, site("a.example"), "a.example", true),
            "*[!Shop]",
        ),
        (
            "a page of an agent while one reads another one in the side",
            |s| {
                link(s, "a.example");
                s.agent(s.shop, site("b.example"), "b.example", false);
            },
            "*[Shop !(>a.example b.example)]",
        ),
        (
            "a page of an agent while one writes and another one stands in the side",
            |s| {
                link(s, "a.example");
                let at = s.pane(View::Thing(s.shop));
                s.desk().focus_pane(at);
                s.agent(s.shop, site("b.example"), "b.example", false);
            },
            "*[!Shop (>a.example b.example)]",
        ),
        (
            "one that the person asked for, while they write",
            |s| {
                link(s, "a.example");
                let at = s.pane(View::Thing(s.shop));
                s.desk().focus_pane(at);
                s.asked("b.example");
            },
            "*[!Shop (a.example >b.example)]",
        ),
        (
            "one that the person asked for, while they are in another one there",
            |s| {
                link(s, "a.example");
                s.asked("b.example");
            },
            "*[Shop !(>a.example b.example)]",
        ),
        (
            "a page of an agent whose side is hidden",
            |s| {
                link(s, "a.example");
                s.turns();
                s.agent(s.shop, site("b.example"), "b.example", false);
            },
            "*[!Shop ~]",
        ),
        (
            "a page of an agent while one is in another session",
            |s| {
                s.app.desk.go(View::Thing(s.taxes));
                s.agent(s.shop, site("a.example"), "a.example", false);
            },
            "[Shop] *[!Taxes]",
        ),
        (
            "and it stands with its own session",
            |s| {
                s.app.desk.go(View::Thing(s.taxes));
                s.agent(s.shop, site("a.example"), "a.example", false);
                s.app.desk.go(View::Thing(s.shop));
            },
            "*[!Shop (>a.example)] [Taxes]",
        ),
        (
            "a page of an agent whose session has no tab",
            |s| {
                s.app.desk.go(View::Thing(s.taxes));
                let first = s.desk().tabs()[0].id;
                s.desk().close_tab(first);
                s.agent(s.shop, site("a.example"), "a.example", false);
            },
            "*[!Taxes]",
        ),
        (
            "a page of an agent under Find",
            |s| {
                s.desk().run(Command::Find);
                s.agent(s.shop, site("a.example"), "a.example", false);
            },
            "*[!Shop (>a.example)] under Find",
        ),
        (
            "a window that the page of an agent opens in a side that is hidden",
            |s| {
                let page = s.agent(s.shop, site("a.example"), "a.example", false);
                s.turns();
                s.desk().page_from(page, "https://b.example".into(), "b.example", false);
            },
            "*[!Shop ~]",
        ),
        (
            "a window that the page of an agent opens while one reads another one",
            |s| {
                let page = s.agent(s.shop, site("a.example"), "a.example", false);
                link(s, "c.example");
                s.desk().page_from(page, "https://b.example".into(), "b.example", false);
            },
            "*[Shop !(a.example >c.example b.example)]",
        ),
        (
            "a window that the page of an agent opens while one writes",
            |s| {
                let page = s.agent(s.shop, site("a.example"), "a.example", false);
                s.desk().page_from(page, "https://b.example".into(), "b.example", false);
            },
            "*[!Shop (>a.example b.example)]",
        ),
        (
            "a window that a page opens which one is in",
            |s| {
                link(s, "a.example");
                let page = s.named("a.example");
                s.desk().page_from(page, "https://b.example".into(), "b.example", false);
            },
            "*[Shop !(a.example >b.example)]",
        ),
        (
            "the same with Cmd",
            |s| {
                link(s, "a.example");
                let page = s.named("a.example");
                s.desk().page_from(page, "https://b.example".into(), "b.example", true);
            },
            "*[Shop !(>a.example b.example)]",
        ),
        (
            "a window that a page opens after one went to another session",
            |s| {
                link(s, "a.example");
                let page = s.named("a.example");
                s.app.desk.go(View::Thing(s.taxes));
                s.desk().page_from(page, "https://b.example".into(), "b.example", false);
            },
            "[Shop] *[!Taxes]",
        ),
        // What comes later than one waited for it.
        (
            "a file of another computer that comes after one went away",
            |s| {
                let front = s.desk().front();
                s.app.desk.go(View::Thing(s.taxes));
                s.app.desk.file_arrived(s.shop, "/work/a.md", front, None);
            },
            "[Shop] *[!Taxes]",
        ),
        // What is dragged.
        (
            "a tab of the side that is dragged up",
            |s| {
                link(s, "a.example");
                let page = s.named("a.example");
                s.desk().put_down(Hold::Thing(page), Onto::Strip(None));
            },
            "[Shop] *[!a.example]",
        ),
        (
            "a page on top that is let go on a session",
            |s| {
                s.app.desk.page_as_tab(s.shop, site("a.example"), "a.example");
                s.rest();
                let (page, shop) = (s.desk().tabs()[1].id, s.desk().tabs()[0].id);
                s.desk().put_down(Hold::Tab(page), Onto::Tab(shop));
            },
            "*[Shop !(>a.example)]",
        ),
        (
            "a session that is let go beside another",
            |s| {
                let at = s.pane(View::Thing(s.shop));
                s.app.desk.put_down(Hold::Thing(s.taxes), Onto::Pane(at, Side::Right));
            },
            "*[Shop !Taxes]",
        ),
    ]);
}

#[test]
fn everything_goes_away_and_comes_back_as_the_table_says() {
    all_so(&[
        ("Cmd+W in a session", |s| (s.app.desk.go(View::Thing(s.taxes)), s.desk().run(Command::Close)).1, "*[!Shop]"),
        (
            "and Cmd+Shift+T",
            |s| {
                s.app.desk.go(View::Thing(s.taxes));
                s.desk().run(Command::Close);
                s.desk().run(Command::Reopen);
            },
            "[Shop] *[!Taxes]",
        ),
        (
            "a session that is closed comes back with its side from the list",
            |s| {
                link(s, "a.example");
                s.desk().run(Command::Control);
                let tab = s.desk().tabs()[0].id;
                s.desk().close_tab(tab);
                s.app.desk.go(View::Thing(s.shop));
            },
            "*[!Shop (>a.example)]",
        ),
        (
            "Cmd+W in a page of the side closes only that",
            |s| (link(s, "a.example"), link(s, "b.example"), s.desk().run(Command::Close)).2,
            "*[Shop !(>a.example)]",
        ),
        ("Cmd+W in its last page", |s| (link(s, "a.example"), s.desk().run(Command::Close)).1, "*[!Shop]"),
        (
            "Cmd+Shift+T after that",
            |s| {
                link(s, "a.example");
                s.desk().run(Command::Close);
                s.rest();
                s.desk().run(Command::Reopen);
            },
            "*[Shop !(>a.example)]",
        ),
        (
            "two pages closed and opened again, the last one first",
            |s| {
                link(s, "a.example");
                link(s, "b.example");
                for _ in 0..2 {
                    s.desk().run(Command::Close);
                    s.rest();
                }
                s.desk().run(Command::Reopen);
            },
            "*[Shop !(>a.example)]",
        ),
        (
            "all tabs beside a session closed",
            |s| (link(s, "a.example"), link(s, "b.example"), tidies(s, 2)).2,
            "*[!Shop]",
        ),
        (
            "and taken back",
            |s| {
                link(s, "a.example");
                s.app.desk.go(View::Changes(s.shop));
                link(s, "b.example");
                link(s, "a.example");
                tidies(s, 3);
                s.desk().undo_close();
            },
            "*[Shop !(>a.example changes b.example)]",
        ),
        (
            "taken back when something else was opened meanwhile",
            |s| {
                link(s, "a.example");
                tidies(s, 1);
                link(s, "b.example");
                s.desk().undo_close();
            },
            "*[Shop !(>b.example a.example)]",
        ),
        (
            "Cmd+Shift+T for a page of a session that is not in front",
            |s| {
                link(s, "a.example");
                s.desk().run(Command::Close);
                s.app.desk.go(View::Thing(s.taxes));
                s.desk().run(Command::Reopen);
            },
            "*[Shop !(>a.example)] [Taxes]",
        ),
        (
            "Cmd+Shift+T for the changes",
            |s| {
                s.app.desk.go(View::Changes(s.shop));
                s.desk().run(Command::Close);
                s.desk().run(Command::Reopen);
            },
            "*[Shop !(>changes)]",
        ),
        (
            "Cmd+Shift+T for a terminal of the side",
            |s| {
                s.command();
                s.rest();
                s.desk().run(Command::Close);
                s.rest();
                s.desk().run(Command::Reopen);
            },
            "*[Shop !(>npm test)]",
        ),
        (
            "Cmd+Shift+T after its session was deleted",
            |s| {
                link(s, "a.example");
                s.desk().run(Command::Close);
                s.app.desk.go(View::Thing(s.taxes));
                s.app.desk.delete(s.shop);
                s.rest();
                s.desk().run(Command::Reopen);
            },
            "*[!Taxes]",
        ),
        (
            "Cmd+Shift+T for a page that was opened again by hand already",
            |s| {
                link(s, "a.example");
                s.desk().run(Command::Close);
                s.rest();
                let page = s.named("a.example");
                s.desk().go(View::Thing(page));
                s.app.desk.go(View::Thing(s.taxes));
                s.desk().run(Command::Close);
                s.desk().run(Command::Reopen);
            },
            "[Shop] *[!Taxes]",
        ),
        ("the cross of the side hides it", |s| (link(s, "a.example"), s.turns()).1, "*[!Shop ~]"),
        ("and it comes back as it was", |s| (link(s, "a.example"), s.turns(), s.turns()).2, "*[!Shop (>a.example)]"),
        (
            "a session that is settled goes with its side",
            |s| {
                link(s, "a.example");
                s.app.desk.go(View::Thing(s.taxes));
                s.app.desk.settle(s.shop, true);
            },
            "*[!Taxes]",
        ),
        (
            "a session that is settled in front of one",
            |s| {
                s.app.desk.go(View::Thing(s.taxes));
                s.app.desk.settle(s.taxes, true);
            },
            "*[!Shop]",
        ),
        (
            "Escape closes only what lies over it",
            |s| {
                link(s, "a.example");
                s.desk().run(Command::Find);
                s.desk().run(Command::Escape);
            },
            "*[Shop !(>a.example)]",
        ),
        (
            "Cmd+W closes what lies over it first",
            |s| (s.desk().run(Command::Find), s.desk().run(Command::Close)).1,
            "*[!Shop]",
        ),
        (
            "a helper that is closed beside its session",
            |s| {
                s.app.desk.look_beside(s.shop, s.helper);
                s.desk().run(Command::Close);
            },
            "*[!Shop]",
        ),
        (
            "all of it after a restart",
            |s| {
                link(s, "a.example");
                s.app.desk.go(View::Thing(s.taxes));
                s.rest();
                s.app.close_and_open(&mut s.pc);
                s.rest();
                s.app.desk.go(View::Thing(s.shop));
            },
            "*[!Shop (>a.example)] [Taxes]",
        ),
    ]);
}

/// The tabs beside a session are what stands there, and what one closed comes back with the key, also after a restart.
#[test]
fn what_was_closed_comes_back_the_last_first_also_after_a_restart() {
    let mut s = stage();
    let shop = s.shop;
    for name in ["a.example", "b.example", "c.example"] {
        link(&mut s, name);
    }
    s.agent(shop, site("own.example"), "own.example", true);
    let tabs = |s: &Stage| s.app.desk.tabs_beside(shop).into_iter().map(|it| s.says(it)).collect::<Vec<_>>();
    assert_eq!(tabs(&s), ["a.example", "b.example", "c.example"], "what an agent works on by itself is no tab");
    let [a, b] = ["a.example", "b.example"].map(|name| s.named(name));
    for it in [a, b] {
        s.desk().shut_tool(View::Thing(it));
        s.rest();
    }
    s.app.close_and_open(&mut s.pc);
    s.rest();
    for (it, now) in [(b, vec!["c.example", "b.example"]), (a, vec!["c.example", "b.example", "a.example"])] {
        let taxes = s.taxes;
        s.desk().go(View::Thing(taxes));
        s.desk().run(Command::Reopen);
        s.rest();
        assert_eq!((tabs(&s), s.app.desk.front()), (now.into_iter().map(String::from).collect(), View::Thing(it)));
    }
}

#[test]
fn all_tabs_beside_a_session_close_with_one_press_and_undo_has_them_back() {
    let mut s = stage();
    link(&mut s, "a.example");
    let hidden = s.agent(s.shop, site("b.example"), "b.example", true);
    let server = s.agent(s.shop, Kind::Terminal { shell: None }, "npm test", false);
    let shop = s.shop;
    let tabs = |s: &Stage| s.app.desk.tabs_beside(shop).into_iter().map(|it| s.says(it)).collect::<Vec<_>>();
    assert_eq!(tabs(&s), ["a.example", "npm test"]);
    assert_eq!(s.desk().close_beside(shop, &[View::Thing(server)]), 1);
    s.rest();
    assert_eq!(tabs(&s), ["npm test"]);
    assert_eq!(s.app.desk.behind(shop), [hidden], "what its agent works on by itself goes on");
    s.desk().undo_close();
    s.rest();
    assert_eq!(tabs(&s), ["a.example", "npm test"]);
    s.desk().undo_close();
    assert_eq!(tabs(&s).len(), 2, "a second time it does nothing");
    s.desk().run(Command::Reopen);
    assert_eq!(tabs(&s), ["a.example", "npm test"], "nothing is left closed");
}

/// Closing never stops work without a word, and never leaves it without one.
#[test]
fn what_goes_on_after_its_tab_is_closed_is_said_once_and_can_be_stopped() {
    let mut s = stage();
    let shop = s.shop;
    let page = s.agent(shop, site("b.example"), "b.example", false);
    link(&mut s, "a.example");
    let mine = s.named("a.example");
    s.desk().shut_tool(View::Thing(mine));
    assert_eq!(s.desk().take_going_on(), None, "nothing goes on in a page that one reads");
    s.desk().shut_tool(View::Thing(page));
    let it = s.desk().take_going_on().expect("its agent has it");
    assert_eq!((it.says().as_str(), s.desk().take_going_on()), ("An agent still works on b.example.", None));
    let terminal = s.agent(shop, Kind::Terminal { shell: None }, "npm run dev", false);
    let job = nova_model::Job {
        id: JobId::new(),
        thing: shop,
        kind: JobKind::Server,
        words: "npm run dev".into(),
        folder: String::new(),
        call: None,
        terminal: Some(terminal),
        ports: vec![],
        since: 1,
        state: JobState::Runs,
        settled: false,
    };
    s.app.desk.hear(&road(0), Down::Jobs(vec![job.clone()]));
    s.desk().shut_tool(View::Thing(terminal));
    let it = s.desk().take_going_on().expect("the server runs");
    assert!(it.says().ends_with(" still runs."), "{}", it.says());
    assert!(matches!(&it, GoesOn::Job { talk, job: its, .. } if (*talk, *its) == (shop, job.id)));
}

/// Nova closes what an agent opened and nobody needs. It leaves its place without a word and without taking the front.
#[test]
fn what_nova_closes_leaves_the_side_and_what_was_asked_for_again_is_in_front_there() {
    let mut s = stage();
    let first = s.asked("a.example");
    let second = s.asked("b.example");
    let before = s.stands();
    assert!(before.contains("a.example") && before.contains("b.example"), "{before}");
    s.pc[0].change(second, |t| t.settle(true));
    s.rest();
    assert_eq!(s.stands(), "*[!Shop (>a.example)]");
    s.pc[0].change(second, |t| t.settle(false));
    s.rest();
    s.app.desk.hear(&road(0), Down::Again { page: second });
    s.rest();
    assert_eq!(s.stands(), "*[!Shop (a.example >b.example)]");
    s.app.desk.hear(&road(0), Down::Again { page: first });
    s.rest();
    assert_eq!(s.stands(), "*[!Shop (>a.example b.example)]", "the keyboard stays in the box");
    // One that nobody asked for is there again, and pushes nothing aside.
    s.pc[0].change(second, |t| t.wanted = false);
    s.rest();
    s.app.desk.hear(&road(0), Down::Again { page: second });
    s.rest();
    assert_eq!(s.stands(), "*[!Shop (>a.example b.example)]");
    // One that its agent opened for itself stays behind.
    let own = s.agent(s.shop, site("c.example"), "c.example", true);
    s.app.desk.hear(&road(0), Down::Again { page: own });
    s.rest();
    assert_eq!(s.stands(), "*[!Shop (>a.example b.example)]");
}

/// What is closed is silent and gone, and nothing that runs is lost without a word.
#[test]
fn what_is_closed_is_gone_and_what_an_agent_has_in_its_hand_goes_on() {
    let mut s = stage();
    link(&mut s, "a.example");
    let page = s.named("a.example");
    s.desk().run(Command::Close);
    s.rest();
    assert!(s.app.desk.thing(page).unwrap().settled && !s.app.desk.needs_page(page), "nobody hears it any more");
    s.desk().run(Command::Reopen);
    s.rest();
    assert!(s.app.desk.needs_page(page), "it is loaded again");
    assert!(!s.app.desk.thing(page).unwrap().settled, "and it comes with its session the next time too");
    // Its agent is at work with this one.
    let shown = s.agent(s.shop, site("b.example"), "b.example", false);
    s.desk().shut_tool(View::Thing(shown));
    s.rest();
    assert_eq!(s.app.desk.behind(s.shop), [shown], "the line over the box says that it goes on");
    // The session is closed and settled, and it still works.
    s.app.desk.settle(s.shop, true);
    s.rest();
    assert!(s.app.desk.thing(s.shop).unwrap().busy());
}

/// The person watches this session's agent, so what it works in comes beside by itself.
fn watched() -> (Stage, ThingId) {
    let mut s = stage();
    let first = s.agent(s.shop, site("first.example"), "first.example", true);
    s.desk().watch(first);
    s.rest();
    let page = s.agent(s.shop, site("a.example"), "a.example", true);
    assert_eq!(s.stands(), "*[Shop !(>first.example a.example)]");
    (s, page)
}

fn rests(s: &mut Stage, mark: Mark) {
    let shop = s.shop;
    s.pc[0].change(shop, |t| t.mark = mark);
    s.rest();
}

#[test]
fn a_page_its_agent_worked_in_leaves_its_tab_when_the_work_is_over_and_its_row_opens_it_again() {
    let (mut s, page) = watched();
    let shown = s.agent(s.shop, site("b.example"), "b.example", false);
    let asked = s.asked("c.example");
    s.pc[0].change(shown, |t| t.wanted = false);
    assert_eq!(s.app.desk.done_with(), [], "its agent is at work");
    rests(&mut s, Mark::Asks);
    assert_eq!(s.app.desk.done_with(), [], "it waits for the person, and goes on then");
    rests(&mut s, Mark::Fresh);
    assert_eq!(s.app.desk.done_with(), [page], "not what they watched themselves, nor what was opened to be seen");
    s.desk().done_working(&[page]);
    s.rest();
    assert!(!s.app.desk.needs_page(page) && s.app.desk.needs_page(shown) && s.app.desk.needs_page(asked));
    assert!(!s.app.desk.thing(page).unwrap().settled, "its row stays as it was");
    // It is not there by itself with its session again, only when the person wants it, and then it stays.
    let (taxes, shop) = (s.taxes, s.shop);
    s.desk().go(View::Thing(taxes));
    s.desk().go(View::Thing(shop));
    s.rest();
    assert!(!s.app.desk.needs_page(page));
    s.desk().go(View::Thing(page));
    s.desk().go(View::Thing(taxes));
    s.rest();
    assert!(s.app.desk.needs_page(page));
    assert_eq!(s.app.desk.done_with(), []);
}

/// The session stood in no tab when its agent opened the page, and brought it along when the person looked at it.
#[test]
fn a_page_that_came_beside_its_session_later_goes_as_well() {
    let (mut s, _) = watched();
    let tab = s.app.desk.tab().unwrap().id;
    s.desk().close_tab(tab);
    s.rest();
    let (taxes, shop) = (s.taxes, s.shop);
    let page = s.agent(shop, site("b.example"), "b.example", true);
    assert!(!s.stands().contains("example"), "{}", s.stands());
    s.desk().go(View::Thing(shop));
    s.rest();
    assert!(s.stands().contains("b.example"), "{}", s.stands());
    rests(&mut s, Mark::Fresh);
    s.desk().go(View::Thing(taxes));
    s.rest();
    assert!(s.app.desk.done_with().contains(&page));
}

#[test]
fn a_page_of_an_agent_stays_when_the_person_has_it_or_did_something_with_it() {
    type Does = fn(&mut Stage, ThingId);
    let all: [(&str, Does); 6] = [
        ("pressed in it", |s, it| s.desk().takes_hold(it)),
        ("chose its tab", |s, it| s.desk().choose_tool(View::Thing(it))),
        ("went to it", |s, it| s.desk().go(View::Thing(it))),
        ("pulled it into the row", |s, it| s.desk().put_down(Hold::Thing(it), Onto::Strip(None))),
        ("pinned it", |s, it| s.pc[0].change(it, |t| t.pinned = true)),
        ("put it into a group", |s, it| s.pc[0].change(it, |t| t.group = Some("Prices".into()))),
    ];
    for (did, does) in all {
        let (mut s, page) = watched();
        does(&mut s, page);
        let taxes = s.taxes;
        s.desk().go(View::Thing(taxes));
        rests(&mut s, Mark::Fresh);
        assert_eq!(s.app.desk.done_with(), [], "{did}");
        assert!(s.app.desk.needs_page(page), "{did}");
    }
}

#[test]
fn a_page_that_stands_in_front_stays_until_the_person_goes_elsewhere_also_after_a_new_start() {
    let mut s = stage();
    let first = s.agent(s.shop, site("first.example"), "first.example", true);
    s.desk().watch(first);
    s.desk().settle(first, true);
    s.rest();
    let page = s.agent(s.shop, site("a.example"), "a.example", true);
    assert_eq!(s.stands(), "*[!Shop (>a.example)]");
    rests(&mut s, Mark::Fresh);
    assert_eq!(s.app.desk.done_with(), []);
    s.app.close_and_open(&mut s.pc);
    s.rest();
    assert_eq!(s.app.desk.done_with(), []);
    let taxes = s.taxes;
    s.desk().go(View::Thing(taxes));
    assert_eq!(s.app.desk.done_with(), [page]);
}
