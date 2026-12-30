#![allow(unused, clippy::all)]
//! For measuring on Linux only: no page ever opens.
use std::collections::HashMap;
use std::path::{Path,PathBuf};use std::time::Duration;use std::rc::Rc;use std::cell::RefCell;use std::sync::Arc;
use crate::*;
pub struct Pages(());
pub struct Was(());
type Hear=Box<dyn Fn(PageId,News)>;
pub fn extends()->bool{false}
pub fn hello_there(then: impl FnOnce(bool) + Send + 'static){then(false)}
pub fn hello_goes(){}
impl Pages {
    pub fn new<A,B>(_:isize,_:&Path,_:A,_:B)->Result<Self,std::io::Error>{Err(std::io::Error::other("no pages here"))}
    pub fn warm(&self) { unimplemented!() }
    pub fn open(&self, profile: Profile, address: &str) -> PageId { unimplemented!() }
    pub fn was(&self, id: PageId) -> Option<Was> { unimplemented!() }
    pub fn open_again(&self, profile: Profile, address: &str, was: Was) -> PageId { unimplemented!() }
    pub fn open_for(&self, by: Uuid, person: bool, profile: Profile, address: &str) -> PageId { unimplemented!() }
    pub fn downloads_into(&self, folder: &Path) { unimplemented!() }
    pub fn place(&self, id: PageId, place: Option<Place>) { unimplemented!() }
    pub fn has_memory(&self, says: fn() -> Memory) { unimplemented!() }
    pub fn stands(&self, id: PageId, how: Stands, tab: Option<u64>) { unimplemented!() }
    pub fn has_ground(&self) { unimplemented!() }
    pub fn covered(&self, on: bool) { unimplemented!() }
    pub fn in_front(&self, on: bool) { unimplemented!() }
    pub fn is_free(&self, id: PageId) -> bool { unimplemented!() }
    pub fn hands(&self, id: PageId, to: &Self) -> bool { unimplemented!() }
    pub fn close(&self, id: PageId) { unimplemented!() }
    pub fn keyboard(&self, id: Option<PageId>) { unimplemented!() }
    pub fn go(&self, id: PageId, address: &str) { unimplemented!() }
    pub fn near(&self, site: &str) { unimplemented!() }
    pub fn back(&self, id: PageId) { unimplemented!() }
    pub fn forward(&self, id: PageId) { unimplemented!() }
    pub fn reload(&self, id: PageId) { unimplemented!() }
    pub fn afresh(&self, id: PageId) { unimplemented!() }
    pub fn print(&self, id: PageId) { unimplemented!() }
    pub fn save(&self, id: PageId) { unimplemented!() }
    pub fn stop(&self, id: PageId) { unimplemented!() }
    pub fn stop_download(&self, id: PageId, file: &Path) { unimplemented!() }
    pub fn gets_again(&self, id: PageId, file: &Path) { unimplemented!() }
    pub fn silence(&self, id: PageId, on: bool) { unimplemented!() }
    pub fn zoom(&self, id: PageId, zoom: f64) { unimplemented!() }
    pub fn find(&self, id: PageId, words: &str) { unimplemented!() }
    pub fn find_next(&self, id: PageId, back: bool) { unimplemented!() }
    pub fn gives(&self, id: PageId) { unimplemented!() }
    pub fn allow(&self, id: PageId, yes: bool) { unimplemented!() }
    pub fn starts(&self, address: &str) { unimplemented!() }
    pub fn answer(&self, id: PageId, yes: bool, text: Option<&str>) { unimplemented!() }
    pub fn picture(&self, id: PageId, done: impl FnOnce(Option<String>) + 'static) { unimplemented!() }
    pub fn still(&self, id: PageId, done: impl FnOnce(Option<Vec<u8>>) + 'static) { unimplemented!() }
    pub fn glance(&self, id: PageId, wide: u32, done: impl FnOnce(Option<Vec<u8>>) + 'static) { unimplemented!() }
    pub fn follow(&self, id: PageId, on: bool) { unimplemented!() }
    pub fn weighs(&self, id: PageId) -> Option<u64> { unimplemented!() }
    pub fn doing(&self, id: PageId) -> Option<Doing> { unimplemented!() }
    pub fn worked(&self, id: PageId) -> Option<Duration> { unimplemented!() }
    pub fn holder(&self, id: PageId) -> Holder { unimplemented!() }
    pub fn at(&self, id: PageId) -> Option<String> { unimplemented!() }
    pub fn is_in_the_middle(&self, id: PageId) -> bool { unimplemented!() }
    pub fn take(&self, id: PageId) { unimplemented!() }
    pub fn give_back(&self, id: PageId) { unimplemented!() }
    pub fn leave(&self, id: PageId, by: Uuid) { unimplemented!() }
    pub fn ask(&self, id: PageId, ask: Ask, done: impl FnOnce(Answer) + 'static) { unimplemented!() }
    pub fn ask_run(&self, id: PageId, ask: Ask, done: impl FnOnce(Answer) + 'static) -> Option<u64> { unimplemented!() }
    pub fn cut_run(&self, id: PageId, run: u64) { unimplemented!() }
    pub fn cut(&self, id: PageId) { unimplemented!() }
    pub fn press(&self, id: PageId, at: (f32, f32)) { unimplemented!() }
    pub fn icons(&self, _: u32) { unimplemented!() }
    pub fn anyway(&self, _: PageId) { unimplemented!() }
    pub fn window(&self) -> isize { unimplemented!() }
    pub fn mouse(&self, id: PageId, mouse: Mouse) { unimplemented!() }
    pub fn under_pointer(&self, id: Option<PageId>) { unimplemented!() }
    pub fn has_less(&self, id: PageId) -> Option<bool> { unimplemented!() }
    pub fn fill_screen(&self, on: bool) { unimplemented!() }
    pub fn watch(&self, id: PageId, watch: Option<Watch>) { unimplemented!() }
    pub fn lets(&self, origin: &str, what: May, yes: bool) { unimplemented!() }
    pub fn types(&self, id: PageId, words: &str) { unimplemented!() }
    pub fn key(&self, id: PageId, name: &str) { unimplemented!() }
    pub fn extensions(&self, all: &[(String, PathBuf)], failed: impl Fn(&str) + 'static) { unimplemented!() }
    pub fn extensions_off(&self, _: HashMap<String, Vec<String>>) { unimplemented!() }
    pub fn forget_extension(&self, key: &str) { unimplemented!() }
    pub fn press_extension(&self, id: PageId, key: &str) { unimplemented!() }
    pub fn person(&self, id: PageId, by: Uuid, yes: bool) { unimplemented!() }
    pub fn takes_made(&self, id: PageId, done: impl FnOnce(Option<Secret>) + 'static) { unimplemented!() }
    pub fn logins_in(&self, logins: Logins) { unimplemented!() }
    pub fn sites(&self, sites: Vec<(String, impl Into<Agents>)>) { unimplemented!() }
    pub fn freely(&self, all: Vec<(Uuid, String)>) { unimplemented!() }
    pub fn keep(&self, id: PageId, yes: bool) -> Result<(), String> { unimplemented!() }
    pub fn still_signed(&self, address: &str, marks: Vec<String>, done: impl FnOnce(Option<bool>) + 'static) { unimplemented!() }
    pub fn may_use(&self, by: Uuid, site: &str, yes: bool) { unimplemented!() }
    pub fn as_person(&self, id: PageId, by: Uuid, yes: bool) { unimplemented!() }
    pub fn fill(&self, id: PageId, name: &str, done: impl FnOnce(Result<(), String>) + 'static) { unimplemented!() }
    pub fn sign_out(&self, address: &str) { unimplemented!() }
}
