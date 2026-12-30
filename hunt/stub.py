import re,glob
fs=['nova-pages/src/both.rs','nova-pages/src/win/mod.rs','nova-pages/src/win/wishes.rs','nova-pages/src/win/by_hand.rs','nova-pages/src/win/extends.rs','nova-pages/src/win/ahead.rs','nova-pages/src/win/hello.rs','nova-pages/src/win/log.rs']
out=[]
for f in fs:
    t=open(f).read()
    for m in re.finditer(r'^impl Pages \{\n(.*?)^\}',t,re.S|re.M):
        for s in re.finditer(r'^    pub fn (.*?) \{',m.group(1),re.S|re.M):
            sig=s.group(1)
            if sig.startswith('new('): continue
            out.append('    pub fn '+sig.replace('crate::Doing','Doing')+' { unimplemented!() }')
open('nova-pages/src/linux.rs','w').write('''#![allow(unused, clippy::all)]
//! For measuring on Linux only: no page ever opens.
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
'''+'\n'.join(out)+'\n}\n')
p='nova-pages/src/lib.rs';t=open(p).read()
if 'mod linux' not in t:
    t=t.replace('use std::path::PathBuf;','#[cfg(not(any(windows,target_os="macos")))]\nmod linux;\n#[cfg(not(any(windows,target_os="macos")))]\npub use linux::*;\nuse std::path::PathBuf;',1)
    open(p,'w').write(t)
open('nova-windows/src/linux.rs','w').write('''#![allow(unused)]
//! For measuring on Linux only: no window is ever lent.
use std::sync::Weak;
use crate::line::Line; use crate::lend::Inner; use crate::{Open,Room,Want,WindowId,Messages,Said};
pub fn moves()->bool{true}
pub fn open()->Vec<Open>{vec![]}
pub fn picture(_:Line)->Result<Vec<u8>,String>{Err("no".into())}
pub fn lends(_:WindowId)->Result<(),String>{Err("no".into())}
pub fn may_work()->Result<(),&'static str>{Ok(())}
pub fn is_locked()->bool{false}
pub fn works(_:Line,_:&Want){}
pub struct Live(());
impl Live{pub fn new(_:WindowId,_:usize)->Option<Self>{None} pub fn size(&self)->Option<(i32,i32)>{None} pub fn place(&self,_:Room,_:Room){} pub fn hide(&self){}}
pub struct Stage(());
impl Stage{pub fn new(_:WindowId,_:usize)->Self{Self(())} pub fn goes(&mut self,_:Option<(Room,Room)>){}}
pub struct Watch(());
pub struct Ears(());
impl Ears{pub fn hears(&self)->bool{false}}
impl Watch{pub fn start(_:Weak<Inner>)->Option<Self>{None} pub fn look_again(&self){} pub fn ear(&self)->Ears{Ears(())}}
pub fn listen(_:Said)->Result<Box<dyn crate::Ear>,String>{Err("No microphone is connected.".into())}
pub fn holds()->bool{false}
pub fn messages(_:&str,then:impl Fn(Messages)+Send+'static){then(Messages::Free)}
pub fn asks_for_messages(id:&str,then:impl Fn(Messages)+Clone+Send+'static){messages(id,then)}
pub fn page_of_messages(_:&str)->String{String::new()}
''')
p='nova-windows/src/lib.rs';t=open(p).read()
if 'mod linux' not in t:
    t=t.replace('use std::time::Duration;','#[cfg(not(any(windows,target_os="macos")))]\nmod linux;\n#[cfg(not(any(windows,target_os="macos")))]\nuse linux as sys;\n#[cfg(not(any(windows,target_os="macos")))]\npub use linux::{asks_for_messages, holds, listen, messages, page_of_messages};\nuse std::time::Duration;',1)
    open(p,'w').write(t)
