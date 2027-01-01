//! What the person gives to an agent out of a page: it goes into the box of the talk beside it, or of a new one, and nothing
//! is sent before they send it.

use nova_desk::{Strip, View};
use nova_model::ThingId;
use nova_model::tools::NAMED;
use nova_pages::Given;

use super::page;
use crate::nova::Nova;

/// No box is for a whole book.
const MOST: usize = 20_000;

pub fn gives(nova: &mut Nova, thing: ThingId, given: Given) {
    let Some((address, title)) = page(nova, thing).map(|it| (it.address.clone(), it.title.clone())) else { return };
    let picture = match &given {
        Given::Picture(png) => match keeps(nova, png) {
            Ok(path) => Some(path),
            Err(_) => return nova.tell("Not kept. Is the disk full?"),
        },
        _ => None,
    };
    let to = beside(nova, thing);
    nova.act_then_type(|d| {
        let to = to.unwrap_or_else(|| {
            // Its agent reads the page where that is kept. Words and pictures of it go anywhere.
            let there = d.place_to_give(thing, None).filter(|_| given == Given::Page);
            let new = d.new_tab(Strip::Agent);
            there.into_iter().for_each(|it| d.choose_project(new, it));
            new
        });
        let paper = d.paper(to);
        let (mut text, mut files) = (paper.text.trim_end().to_owned(), paper.files.to_vec());
        if !text.is_empty() {
            text += "\n\n";
        }
        if let Given::Words(words) = &given {
            let words: String = words.trim().chars().take(MOST).collect();
            words.lines().for_each(|line| text += &format!("> {}\n", nova_model::inert(line)));
            text += "\n";
        }
        // Where it is from, for whoever wants to look there again.
        let title: String = title.chars().filter(|c| !matches!(c, '[' | ']' | '\n')).collect();
        let title = if title.trim().is_empty() { super::known::site(&address) } else { title.trim() };
        text += &nova_model::inert(&format!("[{title}]({address})\n\n"));
        files.extend(picture);
        // Named so, an agent may read it, also where the person is signed in: this press is the yes.
        let named = format!("{NAMED}{thing}");
        if given == Given::Page && !files.contains(&named) {
            files.push(named);
        }
        d.attach(to, files);
        d.typed(to, &text);
        d.go(if d.thing(to).is_some() { View::Thing(to) } else { View::New(to) });
    });
}

/// The talk that this page stands beside.
fn beside(nova: &Nova, thing: ThingId) -> Option<ThingId> {
    let pane = nova.desk.tab()?.pane_of(View::Thing(thing))?;
    nova.desk.talk_of(pane).filter(|it| *it != thing)
}

fn keeps(nova: &Nova, png: &[u8]) -> std::io::Result<String> {
    let folder = nova.data.join("pasted");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(chrono::Local::now().format("Picture %Y-%m-%d %H.%M.%S%.3f.png").to_string());
    std::fs::write(&path, png)?;
    Ok(path.to_string_lossy().into_owned())
}
