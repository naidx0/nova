//! New ticket on the person's board: a sheet that opens on one describe box ("Describe the ticket"); its parse fills the
//! title, the details and the done-when for one-click Create. Create files it through `ticket_create` into the queue.
//! In scenes the button starts a thread, as the sample's pilots file tickets from one.

use gpui::{div, App, AppContext, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Window};
use nova_data::serde_json::json;
use nova_kit::controls::{dialog, Button, TextField};
use nova_kit::overlays::{self, Overlay};
use nova_kit::typeface::Role;
use nova_shell::Route;

use super::real;
use crate::pages::home::backend;

pub const ID: &str = "factory-new-ticket";

/// The New ticket button: the sheet on the person's board, a new thread on the sample.
pub fn button(id: &'static str, on_store: bool) -> impl IntoElement {
    let b = Button::primary(id, "New ticket").icon("plus");
    let b = match on_store {
        true => b.on_click(|_, w, cx| open(w, cx)),
        false => b.on_click(|_, w, cx| crate::pages::home::ui::go(Route::NewThread, w, cx)),
    };
    div().debug_selector(move || id.to_string()).child(b)
}

/// Files a ticket with `title` and `details` on the person's board and reads the board again; returns its id.
pub fn create(title: &str, details: &str, cx: &mut App) -> Result<i64, String> {
    let b = backend::back(cx).ok_or_else(|| "The board is not open.".to_string())?;
    let v = b.call("ticket_create", json!({ "title": title.trim(), "spec": details.trim() })).map_err(|e| backend::say(&e))?;
    real::reload(cx);
    v["id"].as_i64().ok_or_else(|| "The ticket was not filed.".to_string())
}

/// T33: a sentence about a ticket as its three fields: the title (the first sentence, at most 80 characters), the details
/// (the rest of the sentence before "done when") and the done-when (what follows "done when").
pub fn parse_ticket(text: &str) -> (String, String, String) {
    let text = text.trim();
    let lower = text.to_lowercase();
    let (main, done) = match lower.find("done when") {
        Some(i) => (text[..i].trim().trim_end_matches([',', ';', '.']).trim(), text[i + "done when".len()..].trim().trim_start_matches([':', ',']).trim().trim_end_matches('.').trim()),
        None => (text, ""),
    };
    let end = main.find(['.', '\n']).unwrap_or(main.len());
    let mut title: String = main[..end].trim().to_string();
    if title.chars().count() > 80 {
        title = title.chars().take(80).collect::<String>().trim_end().to_string();
    }
    let details = main[end..].trim_start_matches(['.', '\n']).trim().to_string();
    (title, details, done.to_string())
}

/// The fields of the sheet.
#[derive(Clone)]
struct Fields {
    describe: Entity<TextField>,
    title: Entity<TextField>,
    details: Entity<TextField>,
    done: Entity<TextField>,
}

impl Fields {
    fn fill(&self, cx: &mut App) {
        let (t, d, w) = parse_ticket(self.describe.read(cx).text());
        for (f, v) in [(&self.title, t), (&self.details, d), (&self.done, w)] {
            f.update(cx, |f, cx| f.set_text(v, cx));
        }
    }
}

fn submit(f: &Fields, window: &mut Window, cx: &mut App) {
    if f.title.read(cx).text().trim().is_empty() && !f.describe.read(cx).is_empty() {
        f.fill(cx);
    }
    let (t, d, w) = (f.title.read(cx).text().to_string(), f.details.read(cx).text().to_string(), f.done.read(cx).text().to_string());
    if t.trim().is_empty() {
        return window.focus(&f.describe.focus_handle(cx), cx);
    }
    let spec = match (d.trim().is_empty(), w.trim().is_empty()) {
        (_, true) => d,
        (true, false) => format!("Done when: {}", w.trim()),
        (false, false) => format!("{}\n\nDone when: {}", d.trim(), w.trim()),
    };
    match create(&t, &spec, cx) {
        Ok(_) => overlays::close(window, cx),
        Err(e) => backend::fail(e, cx),
    }
    window.refresh();
}

fn new_fields(cx: &mut App) -> Fields {
    let mk = |p: &'static str, cx: &mut App| cx.new(|cx| TextField::new(p, Role::BODY, cx));
    let f = Fields { describe: mk("Describe the ticket", cx), title: mk("Title", cx), details: mk("Details", cx), done: mk("Done when", cx) };
    let g = f.clone();
    f.describe.update(cx, |d, _| d.on_submit(move |_, _, cx| g.fill(cx)));
    for field in [&f.title, &f.details, &f.done] {
        let g = f.clone();
        field.update(cx, |d, _| d.on_submit(move |_, w, cx| submit(&g, w, cx)));
    }
    f
}

/// Opens the sheet, the describe box focused.
pub fn open(window: &mut Window, cx: &mut App) {
    let f = new_fields(cx);
    let focus = f.describe.clone();
    let g = f.clone();
    let sheet = Overlay::sheet(ID, 110., dialog::WIDTH, move |_, cx| {
        let (g1, g2) = (g.clone(), g.clone());
        let host = |field: &Entity<TextField>, sel: &'static str, cx: &App| div().debug_selector(move || sel.to_string()).child(dialog::field(field, cx));
        let body = dialog::body()
            .child(host(&g.describe, "factory-new-describe", cx))
            .child(host(&g.title, "factory-new-title", cx))
            .child(host(&g.details, "factory-new-details", cx))
            .child(host(&g.done, "factory-new-done", cx));
        let fill = nova_kit::controls::card::quiet("factory-new-fill", "Fill").on_click(move |_, _, cx| g2.fill(cx));
        let cancel = nova_kit::controls::card::quiet("factory-new-cancel", "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let create = nova_kit::controls::card::primary("factory-new-create", "Create").on_click(move |_, w, cx| submit(&g1, w, cx));
        let quiet = [("factory-new-fill".to_string(), fill), ("factory-new-cancel".to_string(), cancel)];
        dialog::shell("factory-new", "New ticket", None, body, dialog::foot("factory-new-foot", quiet, Some(("factory-new-create".to_string(), create))), cx).into_any_element()
    });
    overlays::open(sheet, window, cx);
    window.focus(&focus.focus_handle(cx), cx);
}

#[cfg(test)]
mod tests {
    use super::parse_ticket;

    #[test]
    fn a_described_ticket_fills_title_details_and_done_when() {
        let (t, d, w) = parse_ticket("Fix the cookie banner. It covers the footer on phones. Done when the banner sits above the footer.");
        assert_eq!(t, "Fix the cookie banner");
        assert_eq!(d, "It covers the footer on phones");
        assert_eq!(w, "the banner sits above the footer");
        assert_eq!(parse_ticket("Cookie banner"), ("Cookie banner".into(), String::new(), String::new()));
    }
}
