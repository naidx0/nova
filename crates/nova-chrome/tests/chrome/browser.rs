//! A browser for tests alone (Chrome for Testing, as Playwright brings it), without a window, on an empty profile. Never
//! the Chrome that the person has. The test holds its strings through a pipe: it opens tabs
//! and presses the button of the extension as a person would.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, PipeWriter, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

pub struct Browser {
    child: Child,
    to: PipeWriter,
    from: Receiver<Value>,
    calls: u64,
    /// By the page in it, the tab around it: the button belongs to that one.
    tabs: HashMap<String, String>,
    pub extension: String,
}

fn program() -> PathBuf {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("a folder")).join("ms-playwright");
    let all = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let all = all.filter_map(|it| {
        let number: u32 = it.file_name().to_str()?.strip_prefix("chromium-")?.parse().ok()?;
        let program = it.path().join(r"chrome-win64\chrome.exe");
        program.is_file().then_some((number, program))
    });
    all.max().expect("these tests need the browser that `npx playwright install chromium` brings").1
}

/// Never the system's store of passwords: a Mac asks the person about a keychain when a Chrome of a test looks for one.
fn chrome() -> Command {
    let mut command = Command::new(program());
    command.args(["--use-mock-keychain", "--password-store=basic"]);
    command
}

fn private_storage(command: &Command) -> bool {
    let words = command.get_args().filter_map(|arg| arg.to_str());
    let own = |it: &&str| it.starts_with("--use-mock-keychain") || it.starts_with("--password-store");
    words.filter(own).eq(["--use-mock-keychain", "--password-store=basic"])
}

#[test]
fn chrome_has_private_storage() {
    assert!(private_storage(&chrome()));
    let mut wrong = Command::new(program());
    assert!(!private_storage(&wrong));
    assert!(!private_storage(wrong.arg("--use-mock-keychain")));
    assert!(!private_storage(chrome().arg("--password-store=keychain")));
}

impl Browser {
    pub fn new(folder: &Path, extension: &Path) -> Self {
        let (reads, to) = std::io::pipe().expect("a pipe");
        let (from, writes) = std::io::pipe().expect("a pipe");
        for end in [reads.as_raw_handle(), writes.as_raw_handle()] {
            // SAFETY: a live handle of ours, which the program below is to have.
            assert_ne!(unsafe { SetHandleInformation(end, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }, 0);
        }
        let ends = format!("{},{}", reads.as_raw_handle() as usize, writes.as_raw_handle() as usize);
        let mut child = chrome();
        child
            .args(["--headless=new", "--no-first-run", "--no-default-browser-check", "--remote-debugging-pipe"])
            .args(["--enable-unsafe-extension-debugging", "--disable-background-networking", "--disable-sync"])
            .arg(format!("--remote-debugging-io-pipes={ends}"))
            .arg(format!("--user-data-dir={}", folder.join("profile").display()))
            .arg("about:blank")
            .env("NOVA_CHROME", folder);
        assert!(private_storage(&child), "this Chrome would ask for the person's keychain");
        let child = child.spawn().expect("Chrome");
        drop((reads, writes));
        let (send, heard) = channel();
        std::thread::spawn(move || {
            for word in BufReader::new(from).split(0).map_while(Result::ok) {
                if serde_json::from_slice(&word).is_ok_and(|word: Value| send.send(word).is_err()) {
                    return;
                }
            }
        });
        let mut it = Self { child, to, from: heard, calls: 0, tabs: HashMap::new(), extension: String::new() };
        let loaded = it.call("Extensions.loadUnpacked", json!({ "path": extension }));
        it.extension = loaded["id"].as_str().expect("an id").into();
        // A press in the first moment after it was loaded is lost.
        for _ in 0..200 {
            if it.worker("chrome.action.onClicked.hasListeners()") == true {
                return it;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the extension did not start");
    }

    pub fn call(&mut self, method: &str, params: Value) -> Value {
        self.call_in(None, method, params)
    }

    pub fn call_in(&mut self, session: Option<&str>, method: &str, params: Value) -> Value {
        self.calls += 1;
        let mut word = json!({ "id": self.calls, "method": method, "params": params });
        if let Some(session) = session {
            word["sessionId"] = session.into();
        }
        self.to.write_all(format!("{word}\0").as_bytes()).expect("Chrome listens");
        loop {
            let word =
                self.from.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| panic!("no answer to {method}"));
            if word["id"] == self.calls {
                assert!(word["error"].is_null(), "{method}: {}", word["error"]);
                return word["result"].clone();
            }
        }
    }

    /// A new tab in front, and its name for DevTools.
    pub fn open(&mut self, address: &str) -> String {
        let before = self.around();
        let made = self.call("Target.createTarget", json!({ "url": address }));
        let tab = made["targetId"].as_str().expect("a tab").to_owned();
        let around = self.around().into_iter().find(|id| !before.contains(id)).expect("the tab around it");
        self.tabs.insert(tab.clone(), around);
        for _ in 0..200 {
            if self.asks(&tab, "document.readyState") == "complete" && self.asks(&tab, "location.href") != "about:blank"
            {
                return tab;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{address} did not load");
    }

    fn around(&mut self) -> Vec<String> {
        let all = self.call("Target.getTargets", json!({ "filter": [{ "type": "tab" }] }));
        let all = all["targetInfos"].as_array().expect("a list").iter();
        all.filter_map(|it| it["targetId"].as_str().map(str::to_owned)).collect()
    }

    /// What this tab says itself, past the extension.
    pub fn asks(&mut self, tab: &str, words: &str) -> Value {
        let at = self.call("Target.attachToTarget", json!({ "targetId": tab, "flatten": true }));
        let session = at["sessionId"].as_str().expect("a session").to_owned();
        let said = self.call_in(
            Some(&session),
            "Runtime.evaluate",
            json!({ "expression": words, "returnByValue": true, "awaitPromise": true }),
        );
        self.call("Target.detachFromTarget", json!({ "sessionId": session }));
        said["result"]["value"].clone()
    }

    /// The person presses the button of the extension on this tab.
    pub fn press(&mut self, tab: &str) {
        let what = json!({ "id": self.extension, "targetId": self.tabs[tab] });
        self.call("Extensions.triggerAction", what);
    }

    /// What the button says when one points at it.
    pub fn button(&mut self) -> String {
        self.worker("chrome.action.getTitle({})").as_str().expect("words").into()
    }

    fn worker(&mut self, words: &str) -> Value {
        let all = self.call("Target.getTargets", json!({ "filter": [{ "type": "service_worker" }] }));
        let mut all = all["targetInfos"].as_array().expect("a list").iter();
        let ours = all.find(|it| it["url"].as_str().is_some_and(|at| at.contains(&self.extension)));
        match ours.and_then(|it| it["targetId"].as_str()).map(str::to_owned) {
            Some(worker) => self.asks(&worker, words),
            None => Value::Null,
        }
    }

    pub fn close(&mut self, tab: &str) {
        self.call("Target.closeTarget", json!({ "targetId": tab }));
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.to.write_all(b"{\"id\":0,\"method\":\"Browser.close\"}\0");
        for _ in 0..100 {
            if self.child.try_wait().is_ok_and(|done| done.is_some()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
