//! The bookmarks of Safari: a list of the system's own kind, with lists in it. The person chose the folder in the panel of the
//! system, and with that it lets Nova read there.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSPropertyListMutabilityOptions, NSPropertyListSerialization, NSString,
};

use crate::others::Page;

fn get(it: &NSDictionary, key: &str) -> Option<Retained<AnyObject>> {
    let key = NSString::from_str(key);
    it.objectForKey(&key)
}

fn words(it: &NSDictionary, key: &str) -> String {
    let all = get(it, key).and_then(|it| it.downcast_ref::<NSString>().map(|it| it.to_string()));
    all.unwrap_or_default().trim().to_owned()
}

/// Deeper than anybody puts folders into folders.
const DEEP: usize = 64;

fn walk(it: &AnyObject, folder: &str, deep: usize, into: &mut Vec<Page>) {
    let Some(it) = it.downcast_ref::<NSDictionary>().filter(|_| deep < DEEP) else { return };
    let address = words(it, "URLString");
    if !address.is_empty() {
        let named = get(it, "URIDictionary");
        let title = named.as_ref().and_then(|it| it.downcast_ref::<NSDictionary>()).map(|it| words(it, "title"));
        let title = title.unwrap_or_default();
        return into.push(Page { address, title, folder: Some(folder.into()), ..Page::default() });
    }
    // The names of its own three say nothing about what is in them, or are none for people.
    let folder = match &*words(it, "Title") {
        "" | "BookmarksBar" | "BookmarksMenu" => String::new(),
        "com.apple.ReadingList" => "Reading List".into(),
        name => name.to_owned(),
    };
    let all = get(it, "Children");
    for it in all.iter().filter_map(|it| it.downcast_ref::<NSArray>()).flat_map(|it| it.iter()) {
        walk(&it, &folder, deep + 1, into);
    }
}

/// `None`: that is no such list.
pub fn marks(bytes: &[u8]) -> Option<Vec<Page>> {
    let data = NSData::initWithBytes(NSData::alloc(), bytes);
    let how = NSPropertyListMutabilityOptions(0);
    // SAFETY: a live piece of memory; no word on the form is asked for.
    let all = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(&data, how, std::ptr::null_mut())
    };
    let (all, mut into) = (all.ok()?, vec![]);
    walk(&all, "", 0, &mut into);
    Some(into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::others::{Closed, safari};

    const MARKS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Title</key><string></string>
        <key>Children</key><array>
        <dict><key>WebBookmarkType</key><string>WebBookmarkTypeProxy</string><key>Title</key><string>History</string></dict>
        <dict><key>Title</key><string>BookmarksBar</string><key>Children</key><array>
            <dict><key>URLString</key><string>https://bread.example/</string>
                <key>URIDictionary</key><dict><key>title</key><string>Loaf</string></dict></dict>
            <dict><key>Title</key><string>Cakes</string><key>Children</key><array>
                <dict><key>URLString</key><string>https://cake.example/</string><key>Sync</key><data>AAEC</data></dict>
                <dict><key>URLString</key><string>javascript:alert(1)</string></dict></array></dict></array></dict>
        <dict><key>Title</key><string>com.apple.ReadingList</string><key>Children</key><array>
            <dict><key>URLString</key><string>https://later.example/</string></dict></array></dict>
        </array></dict></plist>"#;

    /// A folder as Safari has it, all of it made up.
    #[test]
    fn the_folder_of_safari_gives_its_bookmarks_and_the_pages_one_was_at_most() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str| folder.path().join(name);
        assert!(safari(folder.path()).is_err(), "an empty folder is not the one of Safari");
        std::fs::write(file("Bookmarks.plist"), MARKS).unwrap();
        let all = rusqlite::Connection::open(file("History.db")).unwrap();
        all.execute_batch(
            "CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
             CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);
             INSERT INTO history_items VALUES (1, 'https://bread.example/', 7), (2, 'https://once.example/', 1), (3, 'https://news.example/', 3);
             INSERT INTO history_visits VALUES (1, 1, 10.5, 'Old'), (2, 1, 20.5, 'Bread'), (3, 2, 5, 'Once'), (4, 3, 30, NULL), (5, 3, 40, 'News');",
        )
        .unwrap();
        drop(all);
        let page = |address: &str, title: &str, folder: Option<&str>, times, last| Page {
            address: address.into(),
            title: title.into(),
            folder: folder.map(Into::into),
            times,
            last,
        };
        let since = 978_307_200_000;
        assert_eq!(
            safari(folder.path()).unwrap(),
            [
                page("https://bread.example/", "Loaf", Some(""), 7, since + 20_500),
                page("https://cake.example/", "", Some("Cakes"), 0, 0),
                page("https://later.example/", "", Some("Reading List"), 0, 0),
                page("https://news.example/", "News", None, 3, since + 40_000),
            ]
        );
        // With one of the two it is less, and with neither to be read it says the other way.
        std::fs::write(file("Bookmarks.plist"), "a letter").unwrap();
        assert_eq!(safari(folder.path()).unwrap().len(), 2);
        std::fs::write(file("History.db"), "a letter").unwrap();
        let why = safari(folder.path()).unwrap_err();
        assert!(matches!(why, Closed::Nothing(why) if why.contains("Export Browsing Data")));
    }
}
