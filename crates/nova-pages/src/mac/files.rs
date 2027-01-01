//! What a page sends down. The person's files go where the system puts them, an agent's into a folder of its own.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::*;
use objc2_web_kit::{WKDownload, WKNavigationResponse};

use super::both::{Page, Timer};
use super::view::Ear;
use crate::{Download, News};

/// Something to keep and not to show.
pub fn is_file(answer: &WKNavigationResponse) -> bool {
    // SAFETY: the engine passes a live object.
    let (shows, answer) = unsafe { (answer.canShowMIMEType(), answer.response()) };
    let says = answer.downcast_ref::<NSHTTPURLResponse>().and_then(|answer| {
        answer.valueForHTTPHeaderField(ns_string!("Content-Disposition")).map(|says| says.to_string())
    });
    !shows || says.is_some_and(|says| says.trim_start().to_ascii_lowercase().starts_with("attachment"))
}

/// The first part of a file. Nobody else knows that it lies there, so it goes with the page.
pub struct Half {
    part: PathBuf,
    rest: Retained<NSData>,
}

impl Drop for Half {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.part);
    }
}

impl Page {
    pub fn comes_down(&self, it: &WKDownload, ear: &Ear) {
        // SAFETY: a live object on its own thread; the ear lives as long as the page.
        unsafe { it.setDelegate(Some(ProtocolObject::from_ref(ear))) };
    }

    pub fn begins_again(self: &Rc<Self>, from: &str, file: &Path) {
        let (Some(view), Some(url)) = (self.roused(), NSURL::URLWithString(&NSString::from_str(from))) else { return };
        let half = self.halves.borrow_mut().remove(file);
        let (page, from, file) = (Rc::downgrade(self), from.to_owned(), file.to_owned());
        let goes_on = half.as_ref().map(|half| half.rest.clone());
        let half = Cell::new(half);
        let began = RcBlock::new(move |it: NonNull<WKDownload>| {
            let Some((page, ear)) = page.upgrade().and_then(|page| Some((page.clone(), page.ear()?))) else { return };
            // SAFETY: the engine hands over a live object.
            let it = unsafe { it.as_ref() };
            page.comes_down(it, &ear);
            // Where it goes on it may not ask where to.
            if let Some(mut half) = half.take() {
                let part = std::mem::take(&mut half.part);
                page.from.borrow_mut().insert(file.clone(), from.clone());
                page.loads.borrow_mut().push((file.clone(), (Retained::from(it), 0, part)));
                page.tell(News::Download { file: file.clone(), state: Download::Started });
                page.says_how_far();
            }
        });
        // SAFETY: a live view on its own thread, where the answer comes too.
        unsafe {
            match goes_on {
                Some(rest) => view.resumeDownloadFromResumeData_completionHandler(&rest, &began),
                None => view.startDownloadUsingRequest_completionHandler(&NSURLRequest::requestWithURL(&url), &began),
            }
        }
    }

    /// The engine tells with it how to go on, where the site allows that.
    pub fn keeps_half(&self, it: &WKDownload, rest: Option<&NSData>) {
        let Some(rest) = rest else { return };
        for (file, (one, _, part)) in &mut *self.loads.borrow_mut() {
            if **one == *it {
                let half = Half { part: std::mem::take(part), rest: rest.retain() };
                self.halves.borrow_mut().insert(file.clone(), half);
            }
        }
    }

    pub fn goes_where(
        &self,
        it: &WKDownload,
        from: &NSURLResponse,
        name: &NSString,
        say: &DynBlock<dyn Fn(*mut NSURL)>,
    ) {
        // SAFETY: a live object of the engine's.
        let address = unsafe { from.URL() }.and_then(|url| url.absoluteString()).map(|it| it.to_string());
        if !self.may_keep(&address.unwrap_or_default()) {
            return say.call((std::ptr::null_mut(),));
        }
        // One that goes on has its place.
        let part = self.loads.borrow().iter().find(|(_, (one, ..))| **one == *it).map(|(_, load)| load.2.clone());
        if let Some(part) = part {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&part.to_string_lossy()));
            return say.call((Retained::as_ptr(&url).cast_mut(),));
        }
        let folder = self.downloads().or_else(downloads);
        // Only the last part of what the site calls it.
        let name = PathBuf::from(name.to_string());
        let name = name.file_name().map_or_else(|| "download".into(), PathBuf::from);
        let file =
            folder.filter(|folder| std::fs::create_dir_all(folder).is_ok()).map(|f| self.free_name(f.join(name)));
        let Some(file) = file else { return say.call((std::ptr::null_mut(),)) };
        // WebKit leaves the bytes it got when the connection breaks.
        let Some(part) = self.part(&file, Some("download".as_ref())) else { return say.call((std::ptr::null_mut(),)) };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&part.to_string_lossy()));
        if let Some(from) = from.URL().and_then(|url| url.absoluteString()) {
            self.from.borrow_mut().insert(file.clone(), from.to_string());
        }
        self.loads.borrow_mut().push((file.clone(), (Retained::from(it), 0, part)));
        self.tell(News::Download { file, state: Download::Started });
        say.call((Retained::as_ptr(&url).cast_mut(),));
        self.says_how_far();
    }

    /// The engine tells that to nobody by itself.
    pub fn says_how_far(&self) {
        let mut news = vec![];
        for (file, (it, told, _)) in &mut *self.loads.borrow_mut() {
            // Without a size it says nothing for ever.
            let part = (it.progress().fractionCompleted() * 100.0).clamp(0.0, 99.0) as u8;
            if part > *told {
                *told = part;
                news.push(News::Download { file: file.clone(), state: Download::Comes(part) });
            }
        }
        news.into_iter().for_each(|news| self.tell(news));
        if let Some(inner) = self.up.upgrade().filter(|_| self.brings()) {
            inner.timer(self.id, Timer::Loads, Duration::from_millis(300));
        }
    }
}

pub fn downloads() -> Option<PathBuf> {
    let (what, whose) = (NSSearchPathDirectory::DownloadsDirectory, NSSearchPathDomainMask::UserDomainMask);
    let folder = NSFileManager::defaultManager().URLsForDirectory_inDomains(what, whose).firstObject()?;
    Some(PathBuf::from(folder.path()?.to_string()))
}

/// Unlike rename, this leaves a file that appeared meanwhile alone.
pub fn moved(part: &Path, file: &Path) -> bool {
    let from = NSString::from_str(&part.to_string_lossy());
    let to = NSString::from_str(&file.to_string_lossy());
    NSFileManager::defaultManager().moveItemAtPath_toPath_error(&from, &to).is_ok()
}
