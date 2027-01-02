//! For tests alone: on Linux there is no engine for web pages. `Pages::new` always says so, and nothing else is ever called.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::*;

/// Nobody can make one.
pub struct Pages(Never);

enum Never {}

pub struct Was;

pub fn extends() -> bool {
    true
}

pub fn hello_there(then: impl FnOnce(Option<bool>) + Send + 'static) {
    then(Some(false));
}

impl Pages {
    pub fn new(_: isize, _: &Path, _: Hear, _: Ours) -> Result<Self, &'static str> {
        Err("Not on Linux.")
    }
}

macro_rules! never {
    ($($name:ident($($it:ident: $is:ty),*) $(-> $back:ty)?;)*) => {
        impl Pages {
            $(#[allow(unused_variables)] pub fn $name(&self, $($it: $is),*) $(-> $back)? {
                match self.0 {}
            })*
        }
    };
}

never! {
    warm();
    open(profile: Profile, address: &str) -> PageId;
    was(id: PageId) -> Option<Was>;
    open_again(profile: Profile, address: &str, was: Was) -> PageId;
    open_for(by: Uuid, person: bool, profile: Profile, address: &str) -> PageId;
    only_reads(id: PageId);
    downloads_into(folder: &Path);
    stands(id: PageId, how: Stands, tab: Option<u64>);
    has_ground();
    covered(on: bool);
    in_front(on: bool);
    is_free(id: PageId) -> bool;
    hands(id: PageId, to: &Self) -> bool;
    close(id: PageId);
    keyboard(id: Option<PageId>);
    go(id: PageId, address: &str);
    near(site: &str);
    back(id: PageId);
    forward(id: PageId);
    reload(id: PageId);
    afresh(id: PageId);
    print(id: PageId);
    save(id: PageId);
    stop(id: PageId);
    stop_download(id: PageId, file: &Path);
    gets_again(id: PageId, file: &Path);
    silence(id: PageId, on: bool);
    tells(id: PageId, told: &Told, n: u64);
    zoom(id: PageId, zoom: f64);
    find(id: PageId, words: &str);
    find_next(id: PageId, back: bool);
    gives(id: PageId);
    allow(id: PageId, yes: bool);
    starts(address: &str);
    answer(id: PageId, yes: bool, text: Option<&str>);
    last(id: PageId) -> Option<Vec<u8>>;
    shows_last(id: PageId, on: bool);
    lasts() -> (usize, usize);
    still(id: PageId, done: impl FnOnce(Option<Vec<u8>>) + 'static);
    follow(id: PageId, on: bool);
    rests_on(id: PageId, on: bool);
    weighs(id: PageId) -> Option<u64>;
    doing(id: PageId) -> Option<crate::Doing>;
    worked(id: PageId) -> Option<Duration>;
    at(id: PageId) -> Option<String>;
    is_in_the_middle(id: PageId) -> bool;
    loses_nothing(id: PageId) -> bool;
    put_away(id: PageId);
    take(id: PageId);
    give_back(id: PageId);
    leave(id: PageId, by: Uuid);
    ask_run(id: PageId, ask: Ask, done: impl FnOnce(Answer) + 'static) -> Option<u64>;
    cut_run(id: PageId, run: u64);
    logins_in(logins: Logins);
    sites(sites: Vec<(String, impl Into<Agents>)>);
    person(id: PageId, by: Uuid, yes: bool);
    may_use(by: Uuid, site: &str, yes: bool);
    freely(all: Vec<(Uuid, String)>);
    as_person(id: PageId, by: Uuid, yes: bool);
    keep(id: PageId, yes: bool) -> Result<(), String>;
    fill(id: PageId, name: &str, done: impl FnOnce(Result<(), String>) + 'static);
    sign_in(id: PageId, name: &str, done: impl FnOnce(Result<crate::SignedIn, crate::Stop>) + 'static);
    sign_in_for(id: PageId, by: Uuid, origin: &str, name: &str, done: impl FnOnce(Result<crate::SignedIn, crate::Stop>) + 'static);
    signs_in_no_more(id: PageId);
    takes_made(id: PageId, done: impl FnOnce(Option<Secret>) + 'static);
    still_signed(address: &str, marks: Vec<String>, done: impl FnOnce(Option<bool>) + 'static);
    sign_out(address: &str, gone: impl FnOnce() + 'static);
    sign_out_all(all: Vec<(String, Box<dyn FnOnce() + 'static>)>);
    lets(origin: &str, what: May, yes: bool);
    extensions(all: &[(String, PathBuf)], failed: impl Fn(&str) + 'static);
    extensions_off(all: HashMap<String, Vec<String>>);
    forget_extension(key: &str);
    press_extension(id: PageId, key: &str);
    press(id: PageId, at: (f32, f32));
    icons(dots: u32);
    anyway(id: PageId);
    under_pointer(id: Option<PageId>);
    fill_screen(on: bool);
    watch(id: PageId, watch: Option<Watch>);
    brings(id: PageId, no: u64, got: Result<Part, Lacks>);
}
