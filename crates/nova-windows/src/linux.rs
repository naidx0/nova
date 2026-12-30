#![allow(unused)]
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
