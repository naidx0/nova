//! `webview2-com`, with one thing changed: a page opens in the profile named with [`open_in`], and in none at all while
//! no profile is named. The kit makes every page the same way, whichever store it was given.
#![cfg(windows)]
#![allow(non_snake_case, reason = "the names of the crate this stands in for")]

use std::{cell::RefCell, path::PathBuf, sync::OnceLock};

use Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_4, ICoreWebView2CreateCoreWebView2ControllerCompletedHandler, ICoreWebView2Environment,
    ICoreWebView2Environment_Impl, ICoreWebView2Environment10, ICoreWebView2NewBrowserVersionAvailableEventHandler,
    ICoreWebView2WebResourceResponse,
};
pub use real::*;
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, HWND},
    System::Com::IStream,
};
use windows_core::{Error, HSTRING, Interface, PCWSTR, PWSTR, Ref, Result, implement};

/// Where a page keeps what it stores, and whether it may save files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Letters, digits and dashes.
    pub name: &'static str,
    pub downloads: bool,
}

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    static NEXT: RefCell<Option<Profile>> = const { RefCell::new(None) };
}

/// Keeps every profile in `folder`. Only the first call counts, and it comes before the first page.
pub fn keep_in(folder: PathBuf) {
    _ = FOLDER.set(folder);
}

/// The profile of the pages made from here on, on this thread.
pub fn open_in(profile: Option<Profile>) {
    NEXT.set(profile);
}

fn refused(why: &str) -> Error {
    Error::new(E_ACCESSDENIED, why)
}

pub mod Microsoft {
    pub mod Web {
        pub mod WebView2 {
            pub mod Win32 {
                pub use real::Microsoft::Web::WebView2::Win32::*;
                use windows_core::{HSTRING, PCWSTR, Result};

                /// # Safety
                /// As the function it stands in for.
                pub unsafe fn CreateCoreWebView2EnvironmentWithOptions(
                    browser: PCWSTR,
                    folder: PCWSTR,
                    options: Option<&ICoreWebView2EnvironmentOptions>,
                    done: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
                ) -> Result<()> {
                    let own = crate::FOLDER.get().map(|f| HSTRING::from(f.as_os_str()));
                    let folder = own.as_ref().map_or(folder, |f| PCWSTR(f.as_ptr()));
                    let done = done.clone();
                    let made =
                        real::CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |made, env| {
                            let made = made.and_then(|()| crate::Profiles::around(env));
                            let code = made.as_ref().err().map_or(windows_core::HRESULT(0), windows_core::Error::code);
                            // SAFETY: the kit's own handler, called once, on the thread it came from.
                            unsafe { done.Invoke(code, made.ok().as_ref()) }
                        }));
                    // SAFETY: the texts outlive the call, which copies them; the handler runs later on this thread.
                    unsafe {
                        real::Microsoft::Web::WebView2::Win32::CreateCoreWebView2EnvironmentWithOptions(
                            browser, folder, options, &made,
                        )
                    }
                }
            }
        }
    }
}

/// The environment as the kit sees it.
#[implement(ICoreWebView2Environment)]
struct Profiles(ICoreWebView2Environment10);

impl Profiles {
    /// A runtime too old for profiles opens no page: one store for all would mix the person's sign-ins with an agent's.
    fn around(env: Option<ICoreWebView2Environment>) -> Result<ICoreWebView2Environment> {
        let env = env.ok_or_else(|| refused("no environment"))?;
        Ok(Self(env.cast()?).into())
    }
}

impl ICoreWebView2Environment_Impl for Profiles_Impl {
    fn CreateCoreWebView2Controller(
        &self,
        parent: HWND,
        done: Ref<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>,
    ) -> Result<()> {
        let profile = NEXT.with_borrow(Clone::clone).ok_or_else(|| refused("no profile was named for this page"))?;
        let done = done.ok()?.clone();
        // SAFETY: a live environment on its own thread; the texts outlive the calls.
        unsafe {
            let options = self.0.CreateCoreWebView2ControllerOptions()?;
            options.SetProfileName(&HSTRING::from(profile.name))?;
            let made = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |made, page| {
                let ready = made.and_then(|()| page.ok_or_else(|| refused("no page"))).and_then(|page| {
                    if !profile.downloads {
                        refuse_downloads(&page.CoreWebView2()?.cast()?)?;
                    }
                    Ok(page)
                });
                let code = ready.as_ref().err().map_or(windows_core::HRESULT(0), Error::code);
                done.Invoke(code, ready.ok().as_ref())
            }));
            self.0.CreateCoreWebView2ControllerWithOptions(parent, &options, &made)
        }
    }

    fn CreateWebResourceResponse(
        &self,
        content: Ref<IStream>,
        status: i32,
        reason: &PCWSTR,
        headers: &PCWSTR,
    ) -> Result<ICoreWebView2WebResourceResponse> {
        // SAFETY: the caller's own arguments, passed on.
        unsafe { self.0.CreateWebResourceResponse(content.as_ref(), status, *reason, *headers) }
    }

    fn BrowserVersionString(&self, version: *mut PWSTR) -> Result<()> {
        // SAFETY: as above.
        unsafe { self.0.BrowserVersionString(version) }
    }

    fn add_NewBrowserVersionAvailable(
        &self,
        handler: Ref<ICoreWebView2NewBrowserVersionAvailableEventHandler>,
        token: *mut i64,
    ) -> Result<()> {
        // SAFETY: as above.
        unsafe { self.0.add_NewBrowserVersionAvailable(handler.as_ref(), token) }
    }

    fn remove_NewBrowserVersionAvailable(&self, token: i64) -> Result<()> {
        // SAFETY: as above.
        unsafe { self.0.remove_NewBrowserVersionAvailable(token) }
    }
}

fn refuse_downloads(page: &ICoreWebView2_4) -> Result<()> {
    let refuse = DownloadStartingEventHandler::create(Box::new(|_, download| {
        if let Some(download) = download {
            // SAFETY: the event's own argument, on its thread.
            unsafe {
                download.SetCancel(true)?;
                download.SetHandled(true)?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: a live page on its own thread.
    unsafe { page.add_DownloadStarting(&refuse, &mut token) }
}
