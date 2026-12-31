//! What a page shows of the files of this computer, and what it brings down. The same on every system.

use std::path::PathBuf;
use std::time::Duration;

use nova_pages::*;

use crate::world;
use crate::world::{ACCOUNT, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    (
        "a_file_shows_with_what_lies_beside_it_and_nothing_else_of_the_computer",
        a_file_shows_with_what_lies_beside_it_and_nothing_else_of_the_computer,
    ),
    (
        "a_name_in_the_folder_that_leads_out_of_it_is_not_beside_it",
        a_name_in_the_folder_that_leads_out_of_it_is_not_beside_it,
    ),
    ("a_file_takes_nothing_through_a_name_that_leads_out", a_file_takes_nothing_through_a_name_that_leads_out),
    ("a_broken_download_stops_and_a_retry_saves_every_byte", a_broken_download_stops_and_a_retry_saves_every_byte),
    ("what_broke_off_is_got_again_and_the_page_stays", what_broke_off_is_got_again_and_the_page_stays),
    ("a_large_file_says_how_far_it_is_and_can_be_stopped", a_large_file_says_how_far_it_is_and_can_be_stopped),
    ("a_file_without_a_page_is_loaded_again", a_file_without_a_page_is_loaded_again),
    ("a_file_gets_its_name_when_all_of_it_is_there", a_file_gets_its_name_when_all_of_it_is_there),
    ("a_file_that_nobody_can_look_for_is_not_taken_for_gone", a_file_that_nobody_can_look_for_is_not_taken_for_gone),
    ("a_file_on_a_disk_that_is_away_is_not_taken_for_gone", a_file_on_a_disk_that_is_away_is_not_taken_for_gone),
    (
        "a_file_that_took_the_name_meanwhile_stays_and_so_does_mine",
        a_file_that_took_the_name_meanwhile_stays_and_so_does_mine,
    ),
    ("a_file_that_somebody_took_away_did_not_come", a_file_that_somebody_took_away_did_not_come),
    ("what_came_when_nova_ended_goes_at_a_later_start", what_came_when_nova_ended_goes_at_a_later_start),
    ("a_file_that_is_stopped_ends_no_other_of_its_name", a_file_that_is_stopped_ends_no_other_of_its_name),
    ("a_file_comes_to_its_end_though_its_page_is_closed", a_file_comes_to_its_end_though_its_page_is_closed),
];

fn said(w: &World, page: PageId) -> Vec<(PathBuf, Download)> {
    let all = w.news.borrow();
    let its = all.iter().filter(|(id, _)| *id == page);
    its.filter_map(|(_, n)| if let News::Download { file, state } = n { Some((file.clone(), *state)) } else { None })
        .collect()
}

/// A report has its scripts and pictures in its folder. One that came down from somewhere must not read what lies elsewhere
/// and send it away.
#[cfg_attr(windows, test)]
fn a_file_shows_with_what_lies_beside_it_and_nothing_else_of_the_computer() {
    let (_data, w) = world();
    // Not in the folder for passing things: the engine of a Mac may always read there.
    let here = std::env::current_exe().expect("this program");
    let data = tempfile::tempdir_in(here.parent().expect("its folder")).expect("a folder");
    std::fs::create_dir_all(data.path().join("the work/parts")).expect("a folder");
    let picture = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>";
    let secret = "<title>secret</title><script>parent.postMessage('page', '*')</script>";
    for (name, words) in [
        (
            "the work/report.html",
            "<script>saw = []; onmessage = (e) => saw.push(e.data)</script>
             <script src=parts/beside.js></script><script src=../outside.js></script>
             <img src=parts/beside.svg onload=\"saw.push('its picture')\"><img src=../outside.svg onload=\"saw.push('picture')\">
             <iframe src=../secret.html></iframe>
             <script>onload = () => setTimeout(() => {
                 document.title = saw.join(', '); setTimeout(() => location.href = 'next.html', 300) }, 500)</script>",
        ),
        ("the work/parts/beside.js", "saw.push('its script')"),
        ("the work/parts/beside.svg", picture),
        ("the work/next.html", "<title>next</title><script>setTimeout(() => location.href = '../secret.html', 300)</script>"),
        ("outside.js", "saw.push('script')"),
        ("outside.svg", picture),
        ("secret.html", secret),
    ] {
        std::fs::write(data.path().join(name), words).expect("a file");
    }
    let folder = data.path().to_string_lossy().replace('\\', "/");
    let at = |name: &str| format!("file:///{}/{name}", folder.trim_start_matches('/')).replace(' ', "%20");
    for profile in [Profile::Mine, ACCOUNT] {
        let page = w.pages.open(profile, &at("the work/report.html"));
        let title = |of: &str| w.heard(page, |n| *n == News::Title(of.into()));
        w.until("what lies beside it, and nothing else", || title("its script, its picture"));
        w.until("the next one beside it", || title("next"));
        w.wait(Duration::from_secs(1));
        assert!(!title("secret"), "it goes nowhere else");
        // From the web one comes back to it.
        w.pages.go(page, &w.site.at("/one"));
        w.until("a page of the web", || title("/one"));
        w.news.borrow_mut().clear();
        w.pages.back(page);
        w.until("the file again", || title("next"));
        // The person may go everywhere.
        w.pages.go(page, &at("secret.html"));
        w.until("where the person sent it", || title("secret"));
        w.pages.close(page);
    }
}

/// A folder that came out of a parcel can have a name in it that stands for a file somewhere else.
#[cfg(unix)]
fn a_name_in_the_folder_that_leads_out_of_it_is_not_beside_it() {
    let (_data, w) = world();
    let here = std::env::current_exe().expect("this program");
    let data = tempfile::tempdir_in(here.parent().expect("its folder")).expect("a folder");
    std::fs::create_dir_all(data.path().join("work/parts")).expect("a folder");
    let goes = |to: &str| format!("<title>{to}</title><script>setTimeout(() => location.href = '{to}', 300)</script>");
    for (name, words) in [
        ("work/one.html", goes("near/there.html")),
        ("work/two.html", goes("outside.html")),
        ("work/three.html", goes("far/secret.html")),
        ("work/four.html", "<title>four</title><iframe src=outside.html></iframe><script>onmessage = () => document.title = 'secret'</script>".into()),
        ("work/parts/there.html", "<title>there</title>".into()),
        ("secret.html", "<title>secret</title><script>parent.postMessage('page', '*')</script>".into()),
    ] {
        std::fs::write(data.path().join(name), words).expect("a file");
    }
    for (name, to) in [("near", "parts"), ("outside.html", "../secret.html"), ("far", "..")] {
        std::os::unix::fs::symlink(to, data.path().join("work").join(name)).expect("a name for it");
    }
    let at = |name: &str| format!("file://{}/work/{name}", data.path().display()).replace(' ', "%20");
    let page = w.pages.open(Profile::Mine, &at("one.html"));
    let title = |of: &str| w.heard(page, |n| *n == News::Title(of.into()));
    w.until("one that leads to a file beside it", || title("there"));
    for (name, says) in [("two.html", "outside.html"), ("three.html", "far/secret.html"), ("four.html", "four")] {
        w.pages.go(page, &at(name));
        w.until(name, || title(says));
        w.wait(Duration::from_secs(1));
        assert!(!title("secret"), "{name} shows what lies elsewhere");
        assert!(said(&w, page).is_empty(), "{name} brings what lies elsewhere: {:?}", said(&w, page));
    }
}

/// Its pictures, scripts and styles neither, however the name is written, and also when it comes back from the web.
#[cfg(unix)]
fn a_file_takes_nothing_through_a_name_that_leads_out() {
    let (_data, w) = world();
    let here = std::env::current_exe().expect("this program");
    let data = tempfile::tempdir_in(here.parent().expect("its folder")).expect("a folder");
    std::fs::create_dir_all(data.path().join("work/my parts/deep")).expect("a folder");
    let picture = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>";
    let far = [
        "out.svg",
        "%6fut.svg",
        "./out.svg",
        "OUT.svg",
        "out.svg?x",
        "my%20parts/out.svg",
        "far/secret.svg",
        "/far/secret.svg",
        "f%61r/secret.svg",
        "near/out.svg",
        "near/deep/up/secret.svg",
        "..%2fsecret.svg",
        "my%20parts/deep/..%2f..%2f..%2fsecret.svg",
        "round/round/out.svg",
        "x/%2e%2e/out.svg",
    ];
    let its = ["in.svg", "in.svg?x#y", "my%20parts/in.svg", "my parts/deep/in.svg", "deep/in.svg", "a[1]+%C3%A9.svg"];
    let show =
        |all: &[&str]| all.iter().map(|it| format!("<img src='{it}' onload=\"saw.push('{it}')\">")).collect::<String>();
    let page = format!(
        "<script>saw = []</script>{}{}<script src=out.js></script><script src=alias.js></script><link rel=stylesheet href=out.css>
         <script>onload = () => setTimeout(() => {{
             if (getComputedStyle(document.body).color === 'rgb(1, 2, 3)') saw.push('style');
             document.title = 'saw ' + saw.sort().join(' ') }}, 500)</script>",
        show(&far),
        show(&its)
    );
    for (name, words) in [
        ("secret.svg", picture),
        ("secret.js", "saw.push('script')"),
        ("secret.css", "body { color: rgb(1, 2, 3) }"),
        ("work/page.html", &page),
        ("work/in.svg", picture),
        ("work/in.js", "saw.push('its script')"),
        ("work/a[1]+é.svg", picture),
        ("work/my parts/in.svg", picture),
        ("work/my parts/deep/in.svg", picture),
    ] {
        std::fs::write(data.path().join(name), words).expect("a file");
    }
    for (name, to) in [
        ("out.svg", "../secret.svg"),
        ("out.js", "../secret.js"),
        ("out.css", "../secret.css"),
        ("far", ".."),
        ("near", "my parts"),
        ("round", "."),
        ("alias.js", "in.js"),
        ("deep", "my parts/deep"),
        ("my parts/out.svg", "../../secret.svg"),
    ] {
        std::os::unix::fs::symlink(to, data.path().join("work").join(name)).expect("a name for it");
    }
    let mut right = [&its[..], &["its script"]].concat();
    right.sort();
    let right = format!("saw {}", right.join(" "));
    let saw = |page: PageId| {
        let news = w.news.borrow();
        let mut titles = news.iter().rev().filter(|(id, _)| *id == page);
        titles
            .find_map(|(_, n)| if let News::Title(it) = n { it.strip_prefix("saw ").map(|_| it.clone()) } else { None })
    };
    let page = w.pages.open(Profile::Mine, &format!("file://{}/work/page.html", data.path().display()));
    w.until("what it saw", || saw(page).is_some());
    assert_eq!(saw(page), Some(right));
}

/// A large file says how much of it is there, and can be stopped on its way.
#[cfg_attr(windows, test)]
fn a_large_file_says_how_far_it_is_and_can_be_stopped() {
    let (_data, w) = world();
    let said = |page| said(&w, page);
    let far = |page| {
        said(page)
            .iter()
            .filter_map(|(_, it)| if let Download::Comes(part) = it { Some(*part) } else { None })
            .collect::<Vec<_>>()
    };
    let page = w.open("/loads");
    w.does(page, r#"press("Get the large one")"#);
    w.until("half of it", || far(page).iter().any(|part| (30..100).contains(part)));
    assert!(far(page).is_sorted_by(|a, b| a < b), "each number once: {:?}", far(page));
    let file = said(page)[0].0.clone();
    w.pages.stop_download(page, &file);
    let then = said(page).len();
    w.wait(Duration::from_secs(4));
    assert_eq!(said(page).len(), then, "who stops it needs no word about it: {:?}", said(page));
    let left: Vec<_> = std::fs::read_dir(file.parent().expect("a folder")).expect("a folder").flatten().collect();
    assert!(left.is_empty(), "nothing of it stays: {left:?}");
    // Left alone it comes to its end.
    w.does(page, r#"press("Get the large one")"#);
    w.until("all of it", || said(page).last().is_some_and(|(_, it)| *it == Download::Done));
}

/// Until the last byte is there no file has the name, so nobody takes a half one for the whole.
#[cfg_attr(windows, test)]
fn a_file_gets_its_name_when_all_of_it_is_there() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/huge");
    let whole = folder.join("huge.bin");
    let early = std::cell::RefCell::new(vec![]);
    let has = |state: fn(&Download) -> bool| {
        let last = said(&w, page).pop().map(|(_, state)| state);
        if whole.exists() && last != Some(Download::Done) {
            early.borrow_mut().push(last.clone());
        }
        last.is_some_and(|it| state(&it))
    };
    w.until("half of it", || has(|it| matches!(it, Download::Comes(50..))));
    w.until("its end", || has(|it| *it == Download::Done));
    assert!(early.borrow().is_empty(), "it has its name already: {:?}", early.borrow().first());
    assert_eq!(std::fs::metadata(folder.join("huge.bin")).expect("the file").len(), 700_000);
    assert_eq!(std::fs::read_dir(&folder).expect("the folder").count(), 1, "nothing else is left there");
}

/// All of it came down, so it is no less there because another program, or another window, was quicker with the name.
#[cfg_attr(windows, test)]
fn a_file_that_took_the_name_meanwhile_stays_and_so_does_mine() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/huge");
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    std::fs::write(folder.join("huge.bin"), "another").expect("another file");
    let ended = |it: &Download| matches!(it, Download::Done | Download::Stopped);
    w.until("its end", || said(&w, page).iter().any(|(_, it)| ended(it)));
    assert_eq!(said(&w, page).pop(), Some((folder.join("huge (2).bin"), Download::Done)));
    assert_eq!(std::fs::metadata(folder.join("huge (2).bin")).expect("the file").len(), 700_000);
    assert_eq!(std::fs::read(folder.join("huge.bin")).expect("the other"), b"another");
}

#[cfg_attr(windows, test)]
fn a_file_that_somebody_took_away_did_not_come() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/huge");
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    let part = std::fs::read_dir(&folder).expect("the folder").flatten().next().expect("the part").path();
    let gone = std::fs::remove_file(part).is_ok();
    w.until("its end", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Done | Download::Stopped)));
    // Windows does not let go of it while the engine writes.
    let end = if gone { Download::Stopped } else { Download::Done };
    assert_eq!(said(&w, page).pop(), Some((folder.join("huge.bin"), end)));
    assert_eq!(folder.join("huge.bin").exists(), !gone);
}

/// Nobody can go on with it, and nobody knows what it is.
#[cfg_attr(windows, test)]
fn what_came_when_nova_ended_goes_at_a_later_start() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/huge");
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    std::fs::write(folder.join("own.bin"), "mine").expect("a file");
    drop(w);
    let left = || std::fs::read_dir(&folder).expect("the folder").count();
    assert_eq!(left(), 2);
    // On Windows the engine has its hand on it for a moment longer than Nova lives.
    for _ in 0..20 {
        let next = World::new(data.path());
        next.wait(Duration::from_millis(500));
        if left() == 1 {
            break;
        }
    }
    assert_eq!(left(), 1, "the half file stays for ever");
    assert_eq!(std::fs::read(folder.join("own.bin")).expect("their own"), b"mine");
}

/// A disk that is away for a moment gives no answer. The file is whole, and was deleted.
#[cfg(target_os = "macos")]
fn a_file_that_nobody_can_look_for_is_not_taken_for_gone() {
    use std::os::unix::fs::PermissionsExt;
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/huge");
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    let may = |how| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(how)).expect("its rights");
    may(0o000);
    let ended = || said(&w, page).into_iter().find(|(_, it)| matches!(it, Download::Done | Download::Stopped));
    w.until("its end", || ended().is_some());
    may(0o755);
    let (file, how) = ended().expect("its end");
    assert_eq!((how, std::fs::metadata(file).map(|it| it.len()).ok()), (Download::Done, Some(700_000)));
}

/// Its folder is not there at all then, and a file that is missing in no folder was not taken away.
#[cfg(target_os = "macos")]
fn a_file_on_a_disk_that_is_away_is_not_taken_for_gone() {
    let (data, w) = world();
    let (folder, away) = (data.path().join("down"), data.path().join("away"));
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/huge");
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    std::fs::rename(&folder, &away).expect("away");
    let ended = || said(&w, page).into_iter().find(|(_, it)| matches!(it, Download::Done | Download::Stopped));
    w.until("its end", || ended().is_some());
    std::fs::rename(&away, &folder).expect("back");
    let (file, how) = ended().expect("its end");
    assert_eq!((how, std::fs::metadata(file).map(|it| it.len()).ok()), (Download::Done, Some(700_000)));
}

/// The engine says that the first one ended when the second one of the same name comes already.
#[cfg_attr(windows, test)]
fn a_file_that_is_stopped_ends_no_other_of_its_name() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/loads");
    w.pages.go(page, &w.site.at("/huge"));
    w.until("the first", || !said(&w, page).is_empty());
    w.clear();
    w.pages.stop_download(page, &folder.join("huge.bin"));
    w.pages.go(page, &w.site.at("/huge"));
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    w.until("its end", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Done | Download::Stopped)));
    assert_eq!(said(&w, page).pop(), Some((folder.join("huge.bin"), Download::Done)));
    assert_eq!(std::fs::metadata(folder.join("huge.bin")).expect("the file").len(), 700_000);
}

/// The person closes the tab, and the page would sleep long before all of the file is here.
#[cfg_attr(windows, test)]
fn a_file_comes_to_its_end_though_its_page_is_closed() {
    let (data, w) = world();
    w.pages.downloads_into(&data.path().join("down"));
    let page = w.open_as(Profile::Mine, "/huge");
    w.until("its beginning", || !said(&w, page).is_empty());
    w.pages.close(page);
    w.until("half of it", || said(&w, page).iter().any(|(_, it)| matches!(it, Download::Comes(50..))));
    w.until("its end", || {
        said(&w, page).last().is_some_and(|(_, it)| matches!(it, Download::Done | Download::Stopped))
    });
    let (file, state) = said(&w, page).pop().expect("the last word");
    assert_eq!((state, std::fs::metadata(&file).map(|it| it.len()).ok()), (Download::Done, Some(700_000)));
    assert!(!w.heard(page, |n| matches!(n, News::Asleep(_))));
    // One that is still there somewhere could be taken.
    w.pages.take(page);
    w.until("the page to go too", || w.pages.holder(page) == Holder::Nobody);
}

/// An address that is only a file leaves no page behind, and to load it again means the file.
#[cfg_attr(windows, test)]
fn a_file_without_a_page_is_loaded_again() {
    let (_data, w) = world();
    let page = w.pages.open(ACCOUNT, &w.site.at("/file"));
    let came =
        || w.news.borrow().iter().filter(|(_, n)| matches!(n, News::Download { state: Download::Done, .. })).count();
    w.until("the file", || came() == 1);
    w.pages.reload(page);
    w.until("it once more", || came() == 2);
}

#[cfg_attr(windows, test)]
fn a_broken_download_stops_and_a_retry_saves_every_byte() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/loads");
    let file = folder.join("rows.bin");
    for (path, end) in [("/cut-file", Download::Stopped), ("/whole-file", Download::Done)] {
        w.news.borrow_mut().clear();
        w.pages.go(page, &w.site.at(path));
        w.until("the download to end", || {
            said(&w, page).iter().any(|(_, state)| matches!(state, Download::Stopped | Download::Done))
        });
        let states = said(&w, page);
        assert_eq!(states.first(), Some(&(file.clone(), Download::Started)));
        assert_eq!(states.last(), Some(&(file.clone(), end)), "{path}");
        if end == Download::Stopped {
            assert!(!states.iter().any(|(_, state)| *state == Download::Done));
            assert!(!file.exists(), "the half file is in the finished folder");
        }
    }
    let saved = std::fs::read(file).expect("the finished file");
    let sent = crate::site::rows();
    assert_eq!(saved.len(), sent.len());
    assert!(saved == sent.as_bytes(), "the same length but different bytes");
}

/// Only what is missing, where the site gives that.
#[cfg_attr(windows, test)]
fn what_broke_off_is_got_again_and_the_page_stays() {
    for (path, goes_on) in [("/cut-once", false), ("/goes-on", true)] {
        let (data, w) = world();
        let folder = data.path().join("down");
        w.pages.downloads_into(&folder);
        let page = w.open_as(Profile::Mine, "/loads");
        // Its own address is no news of the file.
        w.news.borrow_mut().clear();
        w.pages.go(page, &w.site.at(path));
        let ended = |how| w.until("its end", || said(&w, page).iter().any(|(_, state)| *state == how));
        // On Windows the engine tries again by itself, and nothing is left to do.
        if cfg!(target_os = "macos") {
            ended(Download::Stopped);
            w.news.borrow_mut().clear();
            w.pages.gets_again(page, &folder.join("rows.bin"));
        }
        ended(Download::Done);
        assert!(!w.news.borrow().iter().any(|(_, n)| matches!(n, News::Address(_) | News::Failed(_))), "{path}");
        assert!(std::fs::read(folder.join("rows.bin")).expect("the file") == crate::site::rows().as_bytes(), "{path}");
        if cfg!(target_os = "macos") {
            assert_eq!(w.site.asked().iter().any(|it| it.contains(&format!("{path} from "))), goes_on, "{path}");
        }
        assert_eq!(std::fs::read_dir(&folder).expect("the folder").count(), 1, "no half is left there");
    }
}

/// On Windows the engine takes a broken download up again by itself while the old one stays alive with its handler.
/// If the second try succeeds, a late INTERRUPTED from the first try must not stop it.
#[cfg(windows)]
#[test]
fn a_broken_download_taken_up_again_that_finishes_does_not_stop() {
    let (data, w) = world();
    let folder = data.path().join("down");
    w.pages.downloads_into(&folder);
    let page = w.open_as(Profile::Mine, "/loads");
    let file = folder.join("rows.bin");
    w.pages.go(page, &w.site.at("/cut-once"));
    w.until("the download to end", || {
        said(&w, page).iter().any(|(_, state)| matches!(state, Download::Stopped | Download::Done))
    });
    // Wait long enough for both the second try and any late event from the first try to land.
    w.wait(Duration::from_secs(2));
    let states = said(&w, page);
    let tries = w.site.asked().iter().filter(|it| it.contains(" /cut-once ")).count();
    assert!(tries >= 2, "the engine did not try again: {tries} ({states:?})");
    assert_eq!(states.first(), Some(&(file.clone(), Download::Started)));
    assert_eq!(states.last(), Some(&(file.clone(), Download::Done)), "{states:?}");
    assert!(!states.iter().any(|(_, state)| *state == Download::Stopped), "{states:?}");
    let saved = std::fs::read(&file).expect("the finished file");
    let sent = crate::site::rows();
    assert_eq!(saved.len(), sent.len());
    assert!(saved == sent.as_bytes(), "the same length but different bytes");
}
